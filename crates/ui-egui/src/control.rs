//! The UI control channel: lets an agent see and drive the running app.
//!
//! **Opt-in only.** Nothing here runs unless the app is started with `--control <file>`, the
//! ArtCraft Launcher's AI agents switch lets agents into the window ([`crate::agents`], whose
//! requests run held to the agent folders), or a test attaches a [`ControlChannel`]. The transport
//! is the framework's `server::listen`: loopback only, and every connection must first prove it
//! holds the token.
//!
//! The channel, the injected-input queue, the screenshot queue and the access tree belong to the
//! framework (`craft::automation`). This module is the app's method table over it: the framework's
//! methods first, then the app's own (`requests`).
//!
//! Methods (JSON in, JSON out):
//! - `ui.state`: open documents, active document, page, zoom, page errors, mode, panels, dialog,
//!   notice and observed window dimensions in logical points; `chess_window`, the chess window's
//!   geometry (whether it is out and embedded, its inner size, its saved place and the place it
//!   opened at in pixels of the desktop, the monitors read, and `shown`: its outer rectangle,
//!   pixels per point, monitor scale and size as it last showed), so a check across monitors can
//!   be recorded by script.
//! - `ui.inspect {query?, role?, focused?, limit?}`: widgets in tree order with `id` (a string), `role`, `label`,
//!   `value`, `rect` (points), `enabled`, `toggled`, `selected`, `clickable`, `focusable`, `focused`, `depth`, and
//!   the `dock` workspace.
//!   A node also says `live` (`polite`, `assertive`), `modal`, `expanded`, `has_popup` and
//!   `active_descendant` (the id of the node a composite widget points at, such as the editor
//!   board's square under its cursor) when it has them.
//! - `ui.inspect` and the pointer and keyboard methods take an optional `viewport`, the name of the
//!   window they are for (`root`, the main window, by default; the others are in [`crate::viewports`]).
//! - `ui.click {id}` | `{label}` | `{x, y, button?, count?, hold?}`: click a widget (through its declared
//!   action) or a point (`button`: primary, secondary, or middle).
//! - `ui.focus {id}` | `{label}`: focus one enabled widget through its action.
//! - `ui.move {x, y}`, `ui.release`, `ui.wheel`, `ui.key`, `ui.type`: pointer and keyboard input. A drag is
//!   `ui.click {hold: true}`, `ui.move`, `ui.release`; `ui.state` reports `pages_on_screen` to aim at.
//! - `ui.dialog.*`: read and answer the open dialogs.
//! - `ui.pick {files | folder | save | cancel}`: answer the next file pick.
//! - `ui.window {maximized}`: maximize or restore the window.
//! - `ui.dock.apply {action}`: apply one dock action; `ui.dock.reset` and `ui.panel` drive the side panels.
//! - `ui.resize {width, height}`: request a native window size (320–8192 logical points per dimension).
//!   The window manager may constrain it; `ui.state.window` reports the observed result.
//! - `ui.quit {}`: normal native exit, or `quitting: false, needs_confirmation: true` and the
//!   existing save prompt when any document has unsaved edits or typing. No discard parameter.
//! - `ui.command {id}`: run a registry command (as the menu would). `ui.commands` lists them.
//! - `ui.set {key, value}`: view options (`--page`, `--zoom`, …), plus persistent preferences.
//!   `select` accepts physical page numbers and ranges such as `1,12,16-18`; blank clears the
//!   explicit selection. `ui.state.active.selected_pages` reports it.
//!   `default-mode=all|read|edit|convert|sign` applies to future PDF opens; `mode` overrides it
//!   for this session without changing the saved preference. `ui.state.default_mode` reports it.
//!   `theme=light|dark|system` changes the saved theme preference; `ui.state.theme_preference`
//!   reports the choice and `ui.state.theme` reports the resolved light/dark colours.
//!   `form-reminder=on|off` persists ordinary form reminders. `ui.state.show_form_field_reminder` reports the setting.
//!   `show_page_edge_shadows=true|false` controls page decoration app-wide.
//!   `rulers=on|off` shows or hides horizontal and vertical canvas rulers; `ui.state.rulers` reports it.
//!   `comment-tool-pinned=true|false` remembers the annotation quick bar's pin across restarts.
//!   `folder-collapsed=<folder>=on|off` folds a pinned folder on Home down to its heading or
//!   opens it again; `ui.state.pinned_folders` lists each pinned folder and whether it is.
//! - `ui.open {path}`: open a file. A file whose tab is already open focuses it
//!   (`"focused": true`) instead of adding a tab; native opens report `pending: true` until
//!   they complete and are listed in `ui.state.pending_opens`; only a failed open replies `Err`.
//! - `ui.screenshot {region?}`: PNG of the window (base64 in `base64`), optionally cropped to a rect.

use std::sync::atomic::{AtomicU64, Ordering};

use craft::automation::dialogs::dialog_method;
use craft::automation::screenshot::{DocumentId, ScreenshotParams, settle_ms};
use craft::automation::synthetic::{INPUT_METHODS, input_method};
use craft::automation::{ControlRequest, Reply, access};
use craft::ui::dialog::{FieldRefusal, dialog_id};
use craft::ui::patterns::form_dialogs::HostedParamDialog;
use craft::ui::runtime::motion;
use craft::ui::runtime::windows::WindowHost;
use egui::ViewportId;
use serde_json::Value;

use crate::PdfCraftApp;
use crate::marks_ui::{WATERMARK_DIALOG_KEY, WATERMARK_TEXT_KEY};

mod host;
mod requests;

/// The token the next `ui.screenshot` is admitted under; each differs from every pending one.
static NEXT_CAPTURE: AtomicU64 = AtomicU64::new(1);

impl PdfCraftApp {
    /// The document and dialog identity a screenshot is attributed to.
    fn capture_document(&self) -> DocumentId {
        DocumentId::new(self.capture_epoch(), 0)
    }

    /// Answers the control requests of this frame and finishes the screenshots that are due. Runs in the
    /// logic phase; the runtime and fonts are installed at creation (L-227), so every frame can answer.
    pub(crate) fn control_logic(&mut self, ctx: &egui::Context) {
        #[cfg(not(target_arch = "wasm32"))]
        crate::agents::sync(self, ctx);
        let Some(mut channel) = self.control.take() else { return };
        let host = WindowHost::of(ctx);
        let document = Some(self.capture_document());
        channel.captures.note_windows(&host, document);
        let finished = channel.captures.drain(motion::now(), document);
        channel.finish_captures(finished, &mut |_path, _png| Err("ui.screenshot writes no files; omit path".to_string()));
        // Input waiting for a separate window that closed would wait for a pass that never comes.
        if let Some(id) = self.control_window
            && !crate::viewports::is_open(ctx, id)
        {
            self.control_window = None;
            if host.cancel_injected() {
                let name = crate::viewports::name(id).unwrap_or("separate");
                channel.input_cancelled(&format!("the {name} window closed"));
            }
        }
        channel.poll_input(&host);
        // The agents link's requests run held to the agent folders; the launch options' as before.
        let guard = self.agent_guard.clone();
        while let Some(req) = channel.next_request() {
            let reply = crate::agent_scope::confine(guard.as_ref(), || self.answer(ctx, &req));
            if let Some(guard) = &guard
                && matches!(reply, Reply::AfterInput)
            {
                self.hold_agent_input(guard.clone());
            }
            let settle = settle_ms(ctx.global_style().animation_time);
            channel.settle(req, reply, document, settle);
        }
        self.control = Some(channel);
    }

    /// Counts the pass that just ran and issues the captures admitted for it. Call at the end of every UI pass.
    pub(crate) fn control_ui_pass(&mut self, ctx: &egui::Context) {
        // A discarded pass is layout work, not a frame an agent can observe.
        if ctx.will_discard() {
            return;
        }
        let document = Some(self.capture_document());
        let Some(channel) = self.control.as_mut() else { return };
        let host = WindowHost::of(ctx);
        channel.captures.note_pass();
        let finished = channel.captures.issue(&host, motion::now(), document);
        channel.finish_captures(finished, &mut |_path, _png| Err("ui.screenshot writes no files; omit path".to_string()));
    }

    /// Withdraws the queued synthetic input when its document or dialog changed since the last pass. Runs from
    /// the raw input hook, where the framework takes the withdrawal; a focus move is the framework's own to
    /// withdraw on, and a step that moved the focus keeps the rest of its request.
    pub(crate) fn control_before_input(&mut self, ctx: &egui::Context) {
        if self.control.is_none() {
            return;
        }
        let epoch = self.capture_epoch();
        if epoch != self.control_epoch {
            self.control_epoch = epoch;
            WindowHost::of(ctx).withdraw_injected(ViewportId::ROOT);
        }
    }

    /// The reply to one request: the framework's methods, then the app's.
    fn answer(&mut self, ctx: &egui::Context, req: &ControlRequest) -> Reply {
        let (method, params) = (req.method.as_str(), &req.params);
        // An agent's request bound to the agent folders it was checked against (`crate::agents`).
        #[cfg(not(target_arch = "wasm32"))]
        if method == crate::agents::BOUND_CALL {
            return match crate::agents::bound_request(self, params) {
                Ok((method, params)) => self.answer(ctx, &ControlRequest::new(method, params).0),
                Err(e) => Reply::from_result(Err(e)),
            };
        }
        // The methods aimed at a window take the window's name with their own parameters.
        let for_a_window = method == "ui.inspect" || method == "ui.screenshot" || INPUT_METHODS.contains(&method);
        let (viewport, stripped) = match if for_a_window { target(ctx, method, params) } else { Ok((ViewportId::ROOT, None)) } {
            Ok(target) => target,
            Err(e) => return Reply::from_result(Err(e)),
        };
        let params = stripped.as_ref().unwrap_or(params);
        let host = WindowHost::of(ctx);
        if let Some(queued) = input_method(method, params, &host, viewport, &|_, _| None) {
            return match queued {
                Ok(()) => {
                    self.control_window = (viewport != ViewportId::ROOT).then_some(viewport).or(self.control_window);
                    self.control_epoch = self.capture_epoch();
                    Reply::AfterInput
                }
                Err(e) => Reply::from_result(Err(e)),
            };
        }
        // The custom watermark editor still exposes a text field to automation.
        let watermark_dialog = dialog_id(WATERMARK_DIALOG_KEY);
        if method == "ui.dialog.set"
            && params.get("field").and_then(Value::as_str) == Some(WATERMARK_TEXT_KEY)
            && !params.get("value").is_some_and(Value::is_string)
            && params.as_object().is_some_and(|fields| fields.keys().all(|key| matches!(key.as_str(), "dialog" | "field" | "value")))
            && craft::automation::dialogs::dialog_id(&self.dialogs, params).ok() == Some(watermark_dialog)
            && self.dialogs.get_by_id::<HostedParamDialog>(watermark_dialog).is_some_and(|dialog| dialog.fields().text("source") == Some("text"))
        {
            let value = params.get("value").unwrap_or(&Value::Null);
            return Reply::from_result(Err(FieldRefusal::Rejects(value).message(WATERMARK_TEXT_KEY)));
        }
        if let Some(result) = dialog_method(&mut self.dialogs, ctx, method, params) {
            return Reply::from_result(result);
        }
        match method {
            "ui.inspect" => Reply::from_result(access::inspect(&host, viewport, params).map(|mut found| {
                add_reader_facts(&host, viewport, &mut found);
                if let Value::Object(fields) = &mut found {
                    fields.insert("dock".into(), crate::side_panels::dock_inspect(self));
                }
                found
            })),
            // eframe paints an immediate viewport without ever capturing it: the request would only wait.
            "ui.screenshot" if viewport != ViewportId::ROOT => {
                Reply::from_result(Err("ui.screenshot: a separate window can't be captured (dock it back, or use ui.inspect)".to_string()))
            }
            "ui.screenshot" => match ScreenshotParams::from_params(params) {
                Ok(shot) => {
                    ctx.request_repaint();
                    Reply::screenshot(NEXT_CAPTURE.fetch_add(1, Ordering::Relaxed), shot, ViewportId::ROOT)
                }
                Err(e) => Reply::from_result(Err(e)),
            },
            _ => requests::handle(self, ctx, method, params),
        }
    }
}

/// The window a request is for, and its parameters without the window: its `viewport` parameter, a
/// name from [`crate::viewports`] (`root`, the main window, when absent). A separate window must be open.
fn target(ctx: &egui::Context, method: &str, p: &Value) -> Result<(ViewportId, Option<Value>), String> {
    let known = || crate::viewports::names().collect::<Vec<_>>().join(", ");
    let name = match p.get("viewport") {
        None => return Ok((ViewportId::ROOT, None)),
        Some(Value::Null) => crate::viewports::ROOT,
        Some(Value::String(name)) => name.as_str(),
        Some(_) => return Err(format!("{method}: viewport must be a window name ({})", known())),
    };
    let id = crate::viewports::id(name).ok_or_else(|| format!("{method}: unknown viewport {name:?} ({})", known()))?;
    if !crate::viewports::is_open(ctx, id) {
        return Err(format!("{method}: the {name} window is not open"));
    }
    let mut rest = p.clone();
    if let Some(fields) = rest.as_object_mut() {
        fields.remove("viewport");
    }
    Ok((id, Some(rest)))
}

/// What a screen reader is told of the widgets `found` lists beyond the framework's own fields:
/// whether a node is a live region, a modal, expanded or opens a popup, and its active descendant.
fn add_reader_facts(host: &WindowHost, viewport: ViewportId, found: &mut Value) {
    let Some(tree) = host.access_tree(viewport) else { return };
    let update = tree.update();
    let nodes: std::collections::HashMap<u64, &egui::accesskit::Node> = update.nodes.iter().map(|(id, node)| (id.0, node)).collect();
    let Some(widgets) = found.get_mut("widgets").and_then(Value::as_array_mut) else { return };
    for widget in widgets.iter_mut().filter_map(Value::as_object_mut) {
        let id = widget.get("id").and_then(Value::as_str).and_then(|id| id.parse::<u64>().ok());
        let Some(node) = id.and_then(|id| nodes.get(&id)) else { continue };
        match node.live() {
            Some(egui::accesskit::Live::Polite) => drop(widget.insert("live".into(), "polite".into())),
            Some(egui::accesskit::Live::Assertive) => drop(widget.insert("live".into(), "assertive".into())),
            _ => {}
        }
        if node.is_modal() {
            widget.insert("modal".into(), true.into());
        }
        if let Some(expanded) = node.is_expanded() {
            widget.insert("expanded".into(), expanded.into());
        }
        if let Some(popup) = node.has_popup() {
            widget.insert("has_popup".into(), format!("{popup:?}").to_lowercase().into());
        }
        if let Some(id) = node.active_descendant() {
            widget.insert("active_descendant".into(), id.0.to_string().into());
        }
    }
}
