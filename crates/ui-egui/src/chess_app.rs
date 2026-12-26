//! The chess tools' own part of the app: their settings, their options on the control channel, and
//! what they do each frame, called from the app's frame ([`crate::app`]) at one place each, so the
//! app's own files change little.

use pdfcraft_engine::chess::pdfcraft_chessvision::pieces::choice::{PieceChoice, Role};
use serde_json::{Map, Value};

use crate::app::settings;
use crate::{PdfCraftApp, RightPanel};

/// The keys of the settings kept here that do not start with `chess_`.
const OTHER_KEYS: [&str; 3] = ["docking_detached", "erase_prefs", "knife_prefs"];

/// Whether `key` of a settings object is one of these tools'.
fn is_key(key: &str) -> bool {
    key.starts_with("chess_") || OTHER_KEYS.contains(&key)
}

/// These tools' settings out of the last release's settings object, where they stood beside the
/// app's own; none when it holds none.
pub(crate) fn import(root: &Map<String, Value>) -> settings::Chess {
    let mut own: Map<String, Value> = root.iter().filter(|(key, _)| is_key(key)).map(|(key, value)| (key.clone(), value.clone())).collect();
    // The Chess panel was open in the old layout: it opens again.
    if root.get("docking_right").and_then(Value::as_str) == Some("Chess") {
        own.insert("chess_open".to_owned(), Value::Bool(true));
    }
    settings::Chess { prefs: (!own.is_empty()).then(|| Value::Object(own).to_string()) }
}

/// A switch of the control channel's `ui.set`: `on` or `off`.
fn on_off(option: &str, value: &str) -> Result<bool, String> {
    match value {
        "on" => Ok(true),
        "off" => Ok(false),
        _ => Err(format!("{option} must be on or off")),
    }
}

impl PdfCraftApp {
    /// The eraser's, the knife's and the chess tools' settings as this build knows them now.
    fn chess_values(&self) -> Value {
        let mut v = Value::Object(Map::new());
        v["erase_prefs"] = self.erase_prefs.to_json();
        v["knife_prefs"] = self.knife_prefs.to_json();
        // The chess board in its own window: {detached, size, position}.
        v["docking_detached"] = self.chess_window.to_json();
        v["chess_capture_on_copy"] = serde_json::Value::Bool(self.chess.capture.on_copy);
        v["chess_captured_layer"] = serde_json::Value::Bool(self.chess.capture.show_captured);
        v["chess_glyph_samples"] = self.chess.capture.samples.to_json();
        // The analysis board's engine: the program picked and the lines shown (U7).
        v["chess_engine"] = self.chess.study.to_json();
        // The chess models folder chosen (U4; the desktop).
        v["chess_models"] = self.chess.models.to_json();
        // The piece sets chosen in Preferences (HC2).
        v["chess_pieces_board"] = serde_json::Value::String(self.chess.board_piece_choice.token());
        v["chess_pieces_diagrams"] = serde_json::Value::String(self.chess.diagram_piece_choice.token());
        // The boards' theme (HC4).
        v["chess_board_theme"] = serde_json::Value::String(self.board_theme().id.to_owned());
        v["chess_board_look"] = self.chess.board_look.to_json();
        v["chess_move_pieces"] = serde_json::Value::String(self.chess.move_pieces.token().to_owned());
        v["chess_comment_focus"] = serde_json::Value::Bool(self.chess.comment_focus);
        v["chess_move_list"] = self.chess.list_look.to_json();
        v["chess_move_preview"] = serde_json::Value::Bool(!self.chess.no_move_preview);
        v["chess_move_badges"] = serde_json::Value::Bool(self.chess.move_badges);
        // The Board tab's board: null for automatic, else the side the user chose, in points.
        v["chess_board_size"] = self.chess.board_side.to_json();
        v["chess_variations"] = self.chess.variation_rules.to_json();
        // The Diagram tab or the editor in the Diagrams panel, and its main button (plan A8 P3b2).
        v["chess_classic_editor"] = serde_json::Value::Bool(self.chess.classic_editor);
        v["chess_confirm_only"] = serde_json::Value::Bool(self.chess.confirm_only);
        v["chess_diagram_hint_seen"] = serde_json::Value::Bool(self.chess.diagram_hint_seen);
        v["chess_redraw_asked"] = serde_json::Value::Bool(self.chess.redraw_asked);
        v["chess_pgn_bom"] = serde_json::Value::Bool(self.chess.games.pgn_bom);
        // The documents that said Not now to the PGN beside them (plan "Carregar PGN do livro", R6f).
        v["chess_pgn_offers_declined"] = serde_json::json!(self.chess.book_pgns.declined);
        // The chess keys (plan A9-I18): the one-key shortcuts, and how long a typed sign waits.
        v["chess_one_key_shortcuts"] = serde_json::Value::Bool(!self.chess.one_key_off);
        v["chess_typed_wait"] = self.chess.typed_wait.to_json();
        // The export dialog's format, PGN choices and descriptions (plan A9-X2).
        v["chess_export"] = self.chess.export.to_json();
        v
    }

    /// These tools' settings for the store. Those this build does not know, read by
    /// [`Self::apply_chess`], are written back as they were, so a preference a newer build saved
    /// survives this one (plan A9-I18, finding R7-05).
    pub(crate) fn chess_settings(&self) -> settings::Chess {
        let mut v = self.chess_values();
        if let Some(map) = v.as_object_mut() {
            for (key, value) in &self.settings_kept {
                if !map.contains_key(key) {
                    map.insert(key.clone(), value.clone());
                }
            }
        }
        settings::Chess { prefs: Some(v.to_string()) }
    }

    /// Applies the settings [`Self::chess_settings`] wrote. Malformed data is ignored; data this
    /// build does not know is kept to be written back, no larger than what was read.
    pub(crate) fn apply_chess(&mut self, saved: &settings::Chess) {
        let Some(v) = saved.prefs.as_deref().and_then(|text| serde_json::from_str::<Value>(text).ok()) else { return };
        let known = self.chess_values();
        self.settings_kept = v
            .as_object()
            .map(|map| {
                map.iter()
                    .filter(|(key, _)| known.get(key.as_str()).is_none() && *key != "chess_open")
                    .map(|(k, value)| (k.clone(), value.clone()))
                    .collect()
            })
            .unwrap_or_default();
        self.apply_chess_board(&v);
        self.apply_chess_reading(&v);
        self.apply_chess_tools(&v);
        if v["chess_open"].as_bool() == Some(true) {
            self.set_right(Some(RightPanel::Chess));
        }
        self.restore_chess_window(&v["docking_detached"]);
    }

    fn apply_chess_board(&mut self, v: &Value) {
        if let Some(choice) = v["chess_pieces_board"].as_str().and_then(PieceChoice::from_token) {
            self.chess.board_piece_choice = choice;
        }
        if let Some(choice) = v["chess_pieces_diagrams"].as_str().and_then(PieceChoice::from_token) {
            self.chess.diagram_piece_choice = choice;
        }
        if let Some(theme) = v["chess_board_theme"].as_str().and_then(pdfcraft_engine::chess::pdfcraft_chess::theme::by_id) {
            self.set_board_theme(theme);
        }
        if let Some(mode) = v["chess_move_pieces"].as_str().and_then(crate::chess_figurines::MovePieces::from_token) {
            self.chess.move_pieces = mode;
        }
        if let Some(on) = v["chess_comment_focus"].as_bool() {
            self.chess.comment_focus = on;
        }
        self.chess.variation_rules = crate::chess_moves_tree::VariationRules::from_json(&v["chess_variations"]);
        if let Some(on) = v["chess_move_preview"].as_bool() {
            self.chess.no_move_preview = !on;
        }
        if let Some(on) = v["chess_move_badges"].as_bool() {
            self.chess.move_badges = on;
        }
        // Absent (an older build's settings) or null: automatic. A number is kept within the
        // board's bounds.
        self.chess.board_side = crate::chess_board_tab::BoardSide::from_json(&v["chess_board_size"]);
        if v["chess_move_list"].is_object() {
            self.chess.list_look = crate::chess_figurines::ListLook::from_json(&v["chess_move_list"]);
        }
        if v["chess_board_look"].is_object() {
            self.set_board_look(crate::chess_theme::BoardLook::from_json(&v["chess_board_look"]));
        }
    }

    fn apply_chess_reading(&mut self, v: &Value) {
        if let Some(on) = v["chess_classic_editor"].as_bool() {
            self.chess.classic_editor = on;
        }
        if let Some(on) = v["chess_confirm_only"].as_bool() {
            self.chess.confirm_only = on;
        }
        if let Some(on) = v["chess_redraw_asked"].as_bool() {
            self.chess.redraw_asked = on;
        }
        if let Some(on) = v["chess_pgn_bom"].as_bool() {
            self.chess.games.pgn_bom = on;
        }
        if let Some(keys) = v["chess_pgn_offers_declined"].as_array() {
            let max = crate::chess_reference_ui::MAX_DECLINED;
            // Names a store gives its files: short, so a long string is not one.
            let names = keys.iter().filter_map(serde_json::Value::as_str).filter(|k| k.len() <= 128).map(str::to_owned);
            let mut declined: Vec<String> = names.collect();
            let over = declined.len().saturating_sub(max);
            declined.drain(..over);
            self.chess.book_pgns.declined = declined;
        }
        if let Some(on) = v["chess_diagram_hint_seen"].as_bool() {
            self.chess.diagram_hint_seen = on;
        }
    }

    fn apply_chess_tools(&mut self, v: &Value) {
        if let Some(on) = v["chess_one_key_shortcuts"].as_bool() {
            self.chess.one_key_off = !on;
        }
        if let Some(wait) = crate::chess_annotate::TypedWait::from_json(&v["chess_typed_wait"]) {
            self.chess.typed_wait = wait;
        }
        if v.get("chess_export").is_some() {
            self.chess.export = crate::chess_export_ui::ExportChoices::from_json(&v["chess_export"]);
        }
        if let Some(prefs) = crate::erase_ui::ErasePrefs::from_json(&v["erase_prefs"]) {
            self.erase_prefs = prefs;
        }
        if let Some(prefs) = crate::knife::KnifePrefs::from_json(&v["knife_prefs"]) {
            self.knife_prefs = prefs;
        }
        if let Some(on) = v["chess_capture_on_copy"].as_bool() {
            self.chess.capture.on_copy = on;
        }
        if let Some(on) = v["chess_captured_layer"].as_bool() {
            self.chess.capture.show_captured = on;
        }
        self.chess.capture.samples.restore(&v["chess_glyph_samples"]);
        self.chess.study.restore(&v["chess_engine"]);
        self.chess.models.restore(&v["chess_models"]);
    }

    /// The app's settings as one JSON text, the chess tools' among them (the tests compare it and
    /// read it back with [`Self::restore`]; the app itself uses the settings store).
    pub fn persist(&self) -> String {
        self.chess_settings().prefs.unwrap_or_default()
    }

    /// Restores what [`Self::persist`] or an older release wrote. Malformed data is ignored.
    pub fn restore(&mut self, json: &str) {
        self.apply_settings(&settings::import_json(json).0);
    }

    /// `ui.set`'s options of the chess tools: `None` when `option` is not one of them.
    pub(crate) fn set_chess_option(&mut self, option: &str, value: &str) -> Option<Result<(), String>> {
        let known = matches!(
            option,
            "board-theme"
                | "move-list-layout"
                | "move-list-size"
                | "variations-at-fork"
                | "variations-new-move"
                | "move-preview"
                | "move-badges"
                | "board-side"
                | "comment-focus"
                | "one-key-shortcuts"
                | "typed-wait"
                | "move-pieces"
                | "moves-side"
                | "chess-capture-on-copy"
        ) || matches!(
            option,
            "board-coordinates" | "board-frame" | "board-squares" | "board-turn-dot" | "board-last-move" | "board-last-move-strength"
        );
        known.then(|| self.apply_chess_option(option, value))
    }

    fn apply_chess_option(&mut self, option: &str, value: &str) -> Result<(), String> {
        match option {
            "board-theme" => {
                let theme = pdfcraft_engine::chess::pdfcraft_chess::theme::by_id(value).ok_or_else(|| {
                    let ids: Vec<&str> = pdfcraft_engine::chess::pdfcraft_chess::theme::THEMES.iter().map(|t| t.id).collect();
                    format!("board-theme must be one of {}", ids.join(", "))
                })?;
                self.set_board_theme(theme);
            }
            "move-list-layout" | "move-list-size" => {
                self.chess.list_look.set(option.trim_start_matches("move-list-"), value)?;
            }
            "variations-at-fork" | "variations-new-move" => {
                self.chess.variation_rules.set(option.trim_start_matches("variations-"), value)?;
            }
            "move-preview" => self.chess.no_move_preview = !on_off(option, value)?,
            // The clock and evaluation badges in the move list (plan A9-F7).
            "move-badges" => self.chess.move_badges = on_off(option, value)?,
            // The Board tab's board: `auto`, or a side in points (kept within the board's bounds).
            "board-side" => {
                self.chess.board_side =
                    crate::chess_board_tab::BoardSide::parse(value).ok_or("board-side must be auto, largest or a side in points")?;
            }
            "comment-focus" => self.chess.comment_focus = on_off(option, value)?,
            // The chess keys (plan A9-I18).
            "one-key-shortcuts" => self.chess.one_key_off = !on_off(option, value)?,
            "typed-wait" => {
                self.chess.typed_wait = crate::chess_annotate::TypedWait::parse(value).ok_or("typed-wait must be 0.6, 1, 1.5, 2 or enter")?;
            }
            "move-pieces" => {
                self.chess.move_pieces =
                    crate::chess_figurines::MovePieces::from_token(value).ok_or("move-pieces must be figurines, letters or english")?;
            }
            "moves-side" => crate::panels::chess_dock::settle_moves(
                self,
                crate::panels::chess_dock::MovesRequest::Side {
                    left: match value {
                        "left" => true,
                        "right" => false,
                        _ => return Err("moves-side must be left or right".into()),
                    },
                },
            )?,
            "chess-capture-on-copy" => {
                self.chess.capture.on_copy = match value {
                    "true" => true,
                    "false" => false,
                    _ => return Err("chess-capture-on-copy must be true or false".into()),
                };
            }
            // The board's looks.
            _ => {
                let mut look = self.chess.board_look;
                look.set(option.trim_start_matches("board-"), value)?;
                self.set_board_look(look);
            }
        }
        Ok(())
    }

    /// Before egui reads the frame's input. The chess key scope (§4.2): the chess panel's keys
    /// leave the input before egui and any shortcut of the app (Delete on pages or a selected
    /// annotation, the arrows) can see them. Esc closes the position of the move under the pointer
    /// first, the keyboard staying where it is (plan A9-N1b), then the error shown (plan A9-I17).
    pub(crate) fn chess_raw_input(&mut self, ctx: &egui::Context, raw: &mut egui::RawInput) {
        let blocked = self.modal_open() || self.palette_open;
        let before = crate::chess_tools::alt_presses(&raw.events);
        crate::chess_page_moves::take_escape(ctx, raw, blocked);
        crate::notice::take_escape(self, ctx, raw, blocked);
        crate::chess_tools::take_scope_keys(&mut self.chess, ctx, raw, blocked);
        self.chess.tools.alt_taken |= crate::chess_tools::alt_presses(&raw.events) < before;
    }

    /// The frame's start: what the chess widgets read from the context.
    pub(crate) fn chess_logic(&mut self, ctx: &egui::Context) {
        self.ctx = Some(ctx.clone());
        crate::chess_tools::keep_alt_from_the_menus(&mut self.chess, ctx);
        if craft::ui::runtime::windows::WindowHost::of(ctx).injected_pass() {
            let blocked = self.modal_open() || self.palette_open;
            crate::chess_tools::take_injected_keys(&mut self.chess, ctx, blocked);
        }
        let root = self.root_env(ctx).resolved(ctx);
        let kind = if root.mode == craft::theme::Mode::Dark { crate::theme::ThemeKind::Dark } else { crate::theme::ThemeKind::Light };
        crate::theme::follow(ctx, kind, self.animation_effects != craft::theme::MotionChoice::Off);
        crate::chess_theme::set(ctx, self.board_theme());
        crate::chess_theme::set_look(ctx, self.chess.board_look);
        // The figurines and the previews are the board's pieces: loaded only when the list
        // shows either.
        let wanted = self.chess.move_pieces == crate::chess_figurines::MovePieces::Figurines || !self.chess.no_move_preview;
        let figurines = wanted.then(|| self.chess.role_pieces(Role::Board));
        crate::chess_figurines::set_preview(ctx, !self.chess.no_move_preview);
        crate::chess_figurines::set_badges(ctx, self.chess.move_badges);
        crate::chess_figurines::set(ctx, self.chess.move_pieces, figurines);
        crate::chess_figurines::set_list_look(ctx, self.chess.list_look);
        // The board's game follows the variation rules of the preferences (plan A8 V3).
        let rules = self.chess.variation_rules;
        self.chess.games.board_mut().rules = rules;
        #[cfg(target_arch = "wasm32")]
        self.poll_chess_models();
    }

    /// Before the window is drawn: the Move list, what was asked of it and whether the notation is
    /// there this frame, then the chess board's own window, every frame while it is out.
    pub(crate) fn chess_before_ui(&mut self, ctx: &egui::Context) {
        // The fonts egui lays out with this pass, looked at every pass so a change undone while the
        // Text tab was hidden still counts (plan A9-I9c).
        crate::theme::fonts_generation(ctx);
        self.settle_move_list();
        crate::chess_window::frame(self, ctx);
    }

    /// After the window is drawn: the question about a chess diagram's unconfirmed changes (plan
    /// A8, P3b3), the one about chess games the autosave doesn't keep (plan A9-G8), the one before
    /// the first redraw in the PDF (P3b4), the one before keeping a protected document's chess
    /// (plan A9-I1c), the export's (P9c), the one before importing another book's review (plan
    /// A9-G5b), the book's bookmarks before they are made (plan A9-N6), the book's errata (plan A9-N19), its conflicts with its PGN, and the assistant when
    /// Analyze finds no engine (P7).
    pub(crate) fn chess_after_ui(&mut self, ctx: &egui::Context) {
        crate::chess_drafts::prompt(self, ctx);
        crate::chess_unsaved::prompt(self, ctx);
        crate::chess_collection::cut_prompt(self, ctx);
        crate::chess_redraw::prompt(self, ctx);
        crate::chess_fixes::forget_prompt(self, ctx);
        crate::chess_keep::prompt(self, ctx);
        crate::chess_export_ui::prompt(self, ctx);
        crate::chess_commands::sheet(self, ctx);
        crate::chess_review_ui::prompt(self, ctx);
        crate::chess_bookmarks_ui::prompt(self, ctx);
        crate::chess_errata_ui::prompt(self, ctx);
        crate::chess_conflicts_ui::prompt(self, ctx);
        #[cfg(not(target_arch = "wasm32"))]
        crate::chess_engine_review::prompt(self, ctx);
        // The Library (plan A9-N15c), or its build's row while it is closed.
        #[cfg(not(target_arch = "wasm32"))]
        crate::chess_library::prompt(self, ctx);
        crate::chess_study_ui::engine_assistant(self, ctx);
        // A dialog no longer shown gives the keyboard back to where it was (plan A9-I11a).
        crate::widgets::settle_dialogs(ctx);
        // What the user just did, at the foot of the page area (plan A9-G10).
        crate::notice::show(self, ctx);
        self.settle_chess_focus(ctx);
        // The keyboard's control in a chess surface, ringed on top of what was drawn (plan A9-I11b).
        crate::widgets::paint_focus_ring(ctx);
    }

    /// The end of the main window's drawing: the chess key scope follows the keyboard focus as
    /// this pass left it (plan A9-I18). Where the focused widget is comes from egui's
    /// `read_response`, which lets that widget go when a pointer button went down or up elsewhere
    /// this frame and it was not hovered yet (a text field this very click opened): on such a
    /// frame the focus is not looked at, and the click itself settles the scope (`pressed_in`).
    fn settle_chess_focus(&mut self, ctx: &egui::Context) {
        if self.modal_open() || self.palette_open {
            self.chess.settle_covered(ctx);
            return;
        }
        let look = !ctx.input(|i| i.pointer.any_pressed() || i.pointer.any_released());
        self.chess.settle_focus(ctx, look, false);
    }

    /// Undo (`undo`) or Redo goes to the shown document's corrections right after one was kept or
    /// forgotten (plan A9-G10), or to the chess game when the last action was in the chess panels
    /// (D12). Whether it did.
    pub(crate) fn undo_chess(&mut self, undo: bool) -> bool {
        use crate::chess_history::UndoTarget;
        match self.chess.undo_target(undo) {
            UndoTarget::Corrections => {
                if let Some(id) = self.chess.shown {
                    self.chess_fix_step(id, undo);
                }
                true
            }
            UndoTarget::Game => {
                self.chess_history_step(undo);
                true
            }
            UndoTarget::Document => false,
        }
    }

    /// Undo or redo a change to the chess game, or a change to its list of games, whichever is
    /// the newer. With nothing to undo, nothing happens: Undo does not fall through to the
    /// document, whose change the user may not even see from the chess panels (the command is
    /// disabled then, see `command_enabled`). What the step left to say (a changed game kept in
    /// the trash) follows the step's name.
    fn chess_history_step(&mut self, undo: bool) {
        let Some(label) = self.chess.history_step(undo) else { return };
        let mut text = crate::i18n::fmt(if undo { tl!("Undid {label}") } else { tl!("Redid {label}") }, &[("label", &label)]);
        let notes = self.chess.games.take_notes();
        if !notes.is_empty() {
            text = format!("{text} · {}", notes.join(" · "));
        }
        self.inform(text);
    }

    /// Edit ▸ Eraser: the tool, its options in the Edit panel; a text selection made first is
    /// erased right away, on every page it covers, in one undo step.
    pub(crate) fn start_eraser(&mut self, ctx: &egui::Context) {
        self.quick_tool = crate::QuickTool::Erase;
        self.left = crate::LeftPanel::Tool("edit");
        self.reveal_tools();
        let options = self.erase_prefs.options;
        let selection = self.active_ids().and_then(|(i, id)| {
            let doc = self.session.get(id)?;
            Some((i, self.views.get_mut(i)?.tool_marks(crate::QuickTool::Erase, true, None, true, &doc.info)))
        });
        match selection {
            Some((i, crate::canvas::ToolMarks::Marks(marks, head))) => {
                let edits = marks.into_iter().map(|(page, quads)| crate::erase_ui::erase_edit(page, &quads, options)).collect();
                if let Some(view) = self.views.get_mut(i)
                    && let Some(edit) = view.selection_marks_edit(edits, head)
                {
                    view.clear_selection();
                    self.apply_edit(ctx, edit);
                }
            }
            Some((_, crate::canvas::ToolMarks::Unreadable)) => {
                self.inform(tl!(
                    "Part of the selected text is on a page whose text could not be read, so nothing was erased. Erase it with a box instead."
                ));
            }
            _ => self.inform(tl!("Drag across text or draw a box to erase what lies under it")),
        }
    }

    /// Autosave the chess games under `instances`' lock: in the folder [`Self::use_chess_data`]
    /// gave first (plan A9-G3b), else in `chess/games` beside the locks.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn enable_chess_autosave(&mut self, instances: crate::ChessInstances) {
        instances.claim();
        self.chess.games.autosave_to_files(&instances);
    }

    /// Keep the diagram corrections, the books' PGNs and the documents' games in `dir` (the app's
    /// `chess` folder: its `corrections`, `reference` and `games`, plans A9-G5a and A9-G3b,
    /// decision D17, the folder the command line uses too), made open to its owner alone, after
    /// merging in what earlier builds kept in `earlier` (the recovery folder's `chess`, and its
    /// `<id>.games` files): by each kind's rule, never copied over, `earlier` only read, so a build
    /// that still writes there keeps working and what it changes since is brought in at the next
    /// start (said for the corrections and the PGNs; the games show in their lists).
    #[cfg(not(target_arch = "wasm32"))]
    pub fn use_chess_data(&mut self, dir: std::path::PathBuf, earlier: Option<std::path::PathBuf>) {
        if let Err(e) = pdfcraft_platform::app_dirs::create_private_dir(&dir) {
            log::warn!("chess folder {} can't be made: {e}", dir.display());
        }
        let (corrections, reference) = (dir.join("corrections"), dir.join("reference"));
        if let Some(earlier) = &earlier {
            let changed = [
                pdfcraft_engine::chess::corrections::DirStore::new(&corrections)
                    .migrate_from(&earlier.join("corrections"))
                    .map(|m| m.changed)
                    .map_err(|e| e.to_string()),
                pdfcraft_engine::chess::reference_store::DirStore::new(&reference)
                    .migrate_from(&earlier.join("reference"))
                    .map(|m| m.changed)
                    .map_err(|e| e.to_string()),
            ];
            let mut brought = 0usize;
            for c in changed {
                match c {
                    Ok(n) => brought = brought.saturating_add(n),
                    Err(e) => log::warn!("chess stores of an earlier build not brought in: {e}"),
                }
            }
            if brought > 0 {
                self.inform(tl!("Diagram corrections or books' PGNs an earlier PdfCraft changed were brought in.").to_string());
            }
        }
        self.chess.corrections.use_folder(corrections);
        self.chess.book_pgns.use_folder(reference);
        // The books' ciphers beside them (plan A9-G3c).
        self.chess.ciphers.use_folder(dir.join("cipher"));
        // The engine's evaluations beside them (plan A9-N8), where `chess_evals` reads them.
        #[cfg(not(target_arch = "wasm32"))]
        self.chess.evals.use_folder(dir.join("evals"));
        self.chess.games.use_games_folder(dir.join("games"), earlier.as_deref());
        // The books' readings beside them (plan A9-N5b), which stop below a free gigabyte.
        pdfcraft_engine::chess::reading::set_free_space(std::sync::Arc::new(pdfcraft_platform::app_dirs::free_space));
        self.chess.reading_dir = Some(dir.join(pdfcraft_engine::chess::reading::KIND));
        // The Library beside them, in its own space (plan A9-N15c, D31 C).
        self.chess.library.use_folder(&dir);
    }

    /// [`PdfCraftApp::use_chess_data`] with the app's own folders: `chess` in its data folder, and
    /// the recovery folder's `chess` to bring in, wherever the recovery folder stands now; then
    /// the games' autosave. Nothing without a data folder.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn use_default_chess_data(&mut self) {
        let dirs = pdfcraft_platform::app_dirs::AppDirs::current();
        let Some(chess) = dirs.chess() else { return };
        let moved = self.recovery.as_ref().map(|store| store.dir().join("chess"));
        let earlier = dirs.recovery().map(|r| r.join("chess")).filter(|d| d.is_dir()).or(moved);
        self.use_chess_data(chess.clone(), earlier);
        self.enable_chess_autosave(crate::ChessInstances::new(chess));
    }

    /// Whether the Move list stands in the dock, beside the page.
    pub fn chess_moves_docked(&self) -> bool {
        self.dock.layout().contains(&crate::side_panels::PanelId::Moves)
    }

    /// Whether the Move list stands against the page's left edge, or opens there.
    pub fn chess_moves_on_left(&self) -> bool {
        crate::panels::chess_dock::moves_on_left(self)
    }
}
