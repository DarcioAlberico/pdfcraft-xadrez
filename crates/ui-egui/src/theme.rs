//! The chess surfaces' design tokens and egui's own style: neutral chrome, white panels, one blue
//! accent; Dark Gray keeps pages white. The framework (`craft::ui`) draws the rest of the window
//! from its theme and leaves egui's style to the app (`EguiStyle::App`); the chess panels, lists
//! and dialogs are egui widgets, which read it and `Tokens::get`. [`follow`] keeps both on the
//! mode the framework shows.

use std::sync::Arc;

use egui::{Color32, CornerRadius, FontData, FontFamily, FontId, Rect, Response, Stroke, Vec2, Visuals};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub enum ThemeKind {
    #[default]
    Light,
    Dark,
}

#[derive(Clone, Copy, Debug)]
pub struct Tokens {
    pub kind: ThemeKind,
    /// Title/tab strip.
    pub titlebar: Color32,
    /// Mode bar, panels.
    pub chrome: Color32,
    pub panel: Color32,
    /// Document area behind pages.
    pub pasteboard: Color32,
    pub card: Color32,
    pub border: Color32,
    /// The outline of a control whose edge is all that shows it (a check box, a radio button):
    /// 3:1 or more on every surface, as WCAG 1.4.11 asks (plan A9-I11a, finding A6-17).
    pub border_strong: Color32,
    pub divider: Color32,
    pub text: Color32,
    pub text_muted: Color32,
    pub text_faint: Color32,
    pub icon: Color32,
    pub hover: Color32,
    pub pressed: Color32,
    pub selected: Color32,
    pub accent: Color32,
    pub accent_text: Color32,
    pub accent_soft: Color32,
    pub field: Color32,
    pub badge_new: Color32,
    pub page_shadow: Color32,
    /// States (plan A8 P1a): the mark (icons, bars, strokes), text in that colour (4.5:1 on the
    /// panels and on its soft fill) and a soft fill behind it. Read, verified, corrected.
    pub success: Color32,
    pub success_text: Color32,
    pub success_soft: Color32,
    /// To review, a draft.
    pub warning: Color32,
    pub warning_text: Color32,
    pub warning_soft: Color32,
    /// An error, an illegal position.
    pub danger: Color32,
    pub danger_text: Color32,
    pub danger_soft: Color32,
    /// Squares the reading doubted.
    pub attention: Color32,
    pub radius: u8,
}

impl Tokens {
    pub fn for_kind(kind: ThemeKind) -> Self {
        match kind {
            ThemeKind::Light => Self {
                kind,
                titlebar: Color32::from_rgb(0xE9, 0xE9, 0xEB),
                chrome: Color32::from_rgb(0xFF, 0xFF, 0xFF),
                panel: Color32::from_rgb(0xFF, 0xFF, 0xFF),
                pasteboard: Color32::from_rgb(0xF1, 0xF1, 0xF3),
                card: Color32::from_rgb(0xFF, 0xFF, 0xFF),
                border: Color32::from_rgb(0xDA, 0xDA, 0xDE),
                border_strong: Color32::from_rgb(0x84, 0x84, 0x8C),
                divider: Color32::from_rgb(0xE8, 0xE8, 0xEB),
                text: Color32::from_rgb(0x22, 0x22, 0x26),
                text_muted: Color32::from_rgb(0x5E, 0x5E, 0x66),
                text_faint: Color32::from_rgb(0x6B, 0x6B, 0x73),
                icon: Color32::from_rgb(0x44, 0x44, 0x4B),
                hover: Color32::from_rgb(0xF0, 0xF0, 0xF3),
                pressed: Color32::from_rgb(0xE4, 0xE4, 0xE9),
                selected: Color32::from_rgb(0xE6, 0xEE, 0xFD),
                accent: Color32::from_rgb(0x1B, 0x63, 0xE0),
                accent_text: Color32::from_rgb(0x17, 0x55, 0xC4),
                accent_soft: Color32::from_rgb(0xE3, 0xEC, 0xFD),
                field: Color32::from_rgb(0xFF, 0xFF, 0xFF),
                badge_new: Color32::from_rgb(0x1B, 0x63, 0xE0),
                page_shadow: Color32::from_black_alpha(34),
                success: Color32::from_rgb(0x2D, 0x9D, 0x5B),
                success_text: Color32::from_rgb(0x1E, 0x7A, 0x43),
                success_soft: Color32::from_rgb(0xE3, 0xF4, 0xEA),
                warning: Color32::from_rgb(0xE0, 0x8A, 0x1A),
                warning_text: Color32::from_rgb(0x9A, 0x5B, 0x00),
                warning_soft: Color32::from_rgb(0xFD, 0xF0, 0xDC),
                danger: Color32::from_rgb(0xE0, 0x3E, 0x3E),
                danger_text: Color32::from_rgb(0xC4, 0x2B, 0x2B),
                danger_soft: Color32::from_rgb(0xFC, 0xE5, 0xE5),
                attention: Color32::from_rgb(0x7C, 0x3A, 0xED),
                radius: 6,
            },
            ThemeKind::Dark => Self {
                kind,
                titlebar: Color32::from_rgb(0x1B, 0x1B, 0x1E),
                chrome: Color32::from_rgb(0x26, 0x26, 0x2A),
                panel: Color32::from_rgb(0x26, 0x26, 0x2A),
                pasteboard: Color32::from_rgb(0x19, 0x19, 0x1C),
                card: Color32::from_rgb(0x2E, 0x2E, 0x33),
                border: Color32::from_rgb(0x3C, 0x3C, 0x43),
                border_strong: Color32::from_rgb(0x8A, 0x8A, 0x93),
                divider: Color32::from_rgb(0x33, 0x33, 0x39),
                text: Color32::from_rgb(0xEC, 0xEC, 0xEF),
                text_muted: Color32::from_rgb(0xAE, 0xAE, 0xB6),
                text_faint: Color32::from_rgb(0x97, 0x97, 0x9E),
                icon: Color32::from_rgb(0xD4, 0xD4, 0xDA),
                hover: Color32::from_rgb(0x34, 0x34, 0x3A),
                pressed: Color32::from_rgb(0x3E, 0x3E, 0x45),
                selected: Color32::from_rgb(0x23, 0x3A, 0x63),
                accent: Color32::from_rgb(0x4B, 0x8B, 0xF5),
                accent_text: Color32::from_rgb(0x8C, 0xB6, 0xFA),
                accent_soft: Color32::from_rgb(0x24, 0x36, 0x57),
                field: Color32::from_rgb(0x1E, 0x1E, 0x22),
                badge_new: Color32::from_rgb(0x3D, 0x7D, 0xEE),
                page_shadow: Color32::from_black_alpha(120),
                success: Color32::from_rgb(0x3F, 0xB8, 0x71),
                success_text: Color32::from_rgb(0x6B, 0xD3, 0x9A),
                success_soft: Color32::from_rgb(0x1F, 0x3A, 0x2B),
                warning: Color32::from_rgb(0xF0, 0xA0, 0x40),
                warning_text: Color32::from_rgb(0xF5, 0xB9, 0x69),
                warning_soft: Color32::from_rgb(0x3D, 0x2E, 0x17),
                danger: Color32::from_rgb(0xF0, 0x64, 0x64),
                danger_text: Color32::from_rgb(0xF5, 0x8C, 0x8C),
                danger_soft: Color32::from_rgb(0x43, 0x23, 0x2A),
                attention: Color32::from_rgb(0xA7, 0x8B, 0xFA),
                radius: 6,
            },
        }
    }

    pub fn get(ctx: &egui::Context) -> Self {
        ctx.data(|d| d.get_temp::<Tokens>(egui::Id::unique("pdfcraft-theme"))).unwrap_or_else(|| Self::for_kind(ThemeKind::Light))
    }

    pub fn dark(&self) -> bool {
        self.kind == ThemeKind::Dark
    }
}

/// Hover and press amounts for chrome controls. The wash eases in; holding the pointer
/// darkens it and drops the content one pixel, so a click reads as a key settling.
#[derive(Clone, Copy, Debug)]
pub struct Press {
    pub hover: f32,
    pub down: f32,
}

impl Press {
    pub fn track(ui: &egui::Ui, resp: &Response) -> Self {
        let hot = resp.hovered() || resp.is_pointer_button_down_on();
        let ease = egui::emath::easing::quadratic_out;
        // With animation effects off the wash and the press are simply there.
        let (hover, down) = if ui.ctx().global_style().animation_time > 0.0 { (0.12, 0.06) } else { (0.0, 0.0) };
        Self {
            hover: ui.ctx().animate_bool_with_time_and_easing(resp.id.with("chrome-hover"), hot, hover, ease),
            down: ui.ctx().animate_bool_with_time_and_easing(resp.id.with("chrome-down"), resp.is_pointer_button_down_on(), down, ease),
        }
    }

    pub fn fill(self, rest: Color32, hover: Color32, pressed: Color32) -> Color32 {
        rest.lerp_to_gamma(hover, self.hover).lerp_to_gamma(pressed, self.down)
    }

    /// One pixel down at a full press.
    pub fn offset(self) -> Vec2 {
        Vec2::new(0.0, self.down)
    }

    /// The colour [`Self::wash`] paints.
    pub fn wash_color(self, t: &Tokens, selected: bool) -> Color32 {
        if selected {
            self.fill(t.accent_soft, t.accent_soft.lerp_to_gamma(t.accent, 0.16), t.selected)
        } else {
            self.fill(Color32::TRANSPARENT, t.hover, t.pressed)
        }
    }

    /// Soft wash behind a control. `selected` keeps the accent fill.
    pub fn wash(self, ui: &egui::Ui, rect: Rect, radius: impl Into<CornerRadius>, selected: bool) {
        let fill = self.wash_color(&Tokens::get(ui.ctx()), selected);
        if fill.a() > 0 {
            ui.painter().rect_filled(rect, radius, fill);
        }
    }
}

/// Pointing hand, the cursor for a control that clicks.
pub fn hand(resp: Response) -> Response {
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// The fonts egui laid text out with when [`fonts_generation`] last looked (plan A9-I9c).
struct FontsSeen {
    /// Each face by name, its `Arc` held: a face installed since is another `Arc`, never at the
    /// address of one still held, so fonts installed anew are never taken for the ones seen.
    faces: Vec<(String, Arc<FontData>)>,
    families: std::collections::BTreeMap<FontFamily, Vec<String>>,
    options: egui::epaint::text::TextOptions,
    generation: u64,
}

impl FontsSeen {
    fn of(fonts: &egui::epaint::text::FontsView<'_>, generation: u64) -> Self {
        let defs = fonts.definitions();
        Self {
            faces: defs.font_data.iter().map(|(name, data)| (name.clone(), Arc::clone(data))).collect(),
            families: defs.families.clone(),
            options: *fonts.options(),
            generation,
        }
    }

    /// Whether egui lays text out with these faces, in this order, with these options.
    fn is(&self, fonts: &egui::epaint::text::FontsView<'_>) -> bool {
        let defs = fonts.definitions();
        self.options == *fonts.options()
            && self.families == defs.families
            && self.faces.len() == defs.font_data.len()
            && self.faces.iter().zip(&defs.font_data).all(|((name, data), (now_name, now))| name == now_name && Arc::ptr_eq(data, now))
    }
}

/// Which fonts egui lays text out with in this pass, as a number that changes when they do (plan
/// A9-I9c): other faces or another order of them (a language's fonts, `set_fonts` anywhere), other
/// text options (the theme's) or a new atlas (egui starts one when the old one is 80 % full, and
/// an atlas only grows while it lives). A galley kept from an earlier pass draws its glyphs from
/// the atlas it was laid out with, so it is right only while this number holds. It is read from
/// egui's fonts, not from the call that asks for new ones, so it changes on the very pass the new
/// fonts are used. The app looks every pass, so fonts changed and changed back while nothing else
/// asked (dark, light, dark again) still count.
pub(crate) fn fonts_generation(ctx: &egui::Context) -> u64 {
    let id = egui::Id::unique("pdfcraft fonts seen");
    let height_id = id.with("atlas height");
    let seen = ctx.data(|d| d.get_temp::<Arc<FontsSeen>>(id));
    let last_height = ctx.data(|d| d.get_temp::<usize>(height_id)).unwrap_or(0);
    let (same, height) = ctx.fonts(|f| {
        let height = f.font_image_size()[1];
        (height >= last_height && seen.as_ref().is_some_and(|s| s.is(f)), height)
    });
    let generation = match seen {
        Some(s) if same => s.generation,
        other => {
            let generation = other.map_or(0, |s| s.generation.wrapping_add(1));
            let now = ctx.fonts(|f| FontsSeen::of(f, generation));
            ctx.data_mut(|d| d.insert_temp(id, Arc::new(now)));
            generation
        }
    };
    ctx.data_mut(|d| d.insert_temp(height_id, height));
    generation
}

pub fn regular(size: f32) -> FontId {
    FontId::proportional(size)
}
pub fn medium(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("medium".into()))
}
pub fn semibold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("semibold".into()))
}

/// The interface's fonts as one set of definitions, without the faces found on demand: for a test's
/// context.
#[cfg(test)]
pub fn font_definitions() -> egui::FontDefinitions {
    crate::fonts::ui_fonts(crate::i18n::Lang::EN).stack().flat_definitions()
}

/// Puts the chess surfaces' colours and egui's style on `kind`, the mode the framework shows,
/// when it changed. `animated` is whether anything in the window eases (Preferences ▸ Animation
/// effects): egui's own fades take no time without it.
pub(crate) fn follow(ctx: &egui::Context, kind: ThemeKind, animated: bool) {
    let id = egui::Id::unique("pdfcraft-theme-shown");
    if ctx.data(|d| d.get_temp::<(ThemeKind, bool)>(id)) == Some((kind, animated)) {
        return;
    }
    // The chess icons and piece sets are drawn as egui images; a second call does nothing.
    egui_extras::install_image_loaders(ctx);
    apply(ctx, kind);
    let time = if animated { egui::Style::default().animation_time } else { 0.0 };
    ctx.all_styles_mut(|s| s.animation_time = time);
    ctx.data_mut(|d| d.insert_temp(id, (kind, animated)));
}

pub(crate) fn apply(ctx: &egui::Context, kind: ThemeKind) {
    // Both egui styles receive the palette below: which one egui shows is the framework's concern.
    let t = Tokens::for_kind(kind);
    ctx.data_mut(|d| d.insert_temp(egui::Id::unique("pdfcraft-theme"), t));
    let mut v = if t.dark() { Visuals::dark() } else { Visuals::light() };
    v.panel_fill = t.panel;
    v.window_fill = t.card;
    v.window_stroke = Stroke::new(1.0, t.border);
    v.extreme_bg_color = t.field;
    v.faint_bg_color = t.hover;
    v.selection.bg_fill = t.accent_soft;
    v.selection.stroke = Stroke::new(1.0, t.accent);
    v.hyperlink_color = t.accent_text;
    v.override_text_color = Some(t.text);
    v.window_corner_radius = CornerRadius::same(10);
    v.menu_corner_radius = CornerRadius::same(8);
    v.window_shadow = egui::Shadow { offset: [0, 8], blur: 28, spread: 0, color: Color32::from_black_alpha(if t.dark() { 110 } else { 38 }) };
    v.popup_shadow = egui::Shadow { offset: [0, 4], blur: 16, spread: 0, color: Color32::from_black_alpha(if t.dark() { 90 } else { 30 }) };
    for w in [&mut v.widgets.noninteractive, &mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active, &mut v.widgets.open] {
        w.corner_radius = CornerRadius::same(t.radius);
        w.fg_stroke.color = t.text;
    }
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, t.divider);
    v.widgets.inactive.weak_bg_fill = Color32::TRANSPARENT;
    v.widgets.inactive.bg_fill = t.field;
    v.widgets.inactive.bg_stroke = Stroke::NONE;
    v.widgets.hovered.weak_bg_fill = t.hover;
    v.widgets.hovered.bg_fill = t.hover;
    v.widgets.hovered.bg_stroke = Stroke::NONE;
    v.widgets.active.weak_bg_fill = t.pressed;
    v.widgets.active.bg_fill = t.pressed;
    // Stock buttons (menus, dialogs) use the same pointing hand as the custom chrome.
    v.interact_cursor = Some(egui::CursorIcon::PointingHand);
    v.widgets.open.weak_bg_fill = t.hover;
    // Crisper text at 100–150 % scaling (#76): glyphs sit on whole pixels instead of being
    // rendered at quarter-pixel offsets, which egui notes blurs them. In the light theme, a mild
    // gamma darkens the antialiased edges of dark text (egui's default is linear, which reads thin
    // and grey next to the system's text); the dark theme keeps egui's own curve. At 200 % both
    // make little difference.
    v.text_options.subpixel_binning = false;
    if !t.dark() {
        v.text_options.color_transfer_function = egui::epaint::FontColorTransferFunction::Gamma(0.75);
    }
    ctx.set_visuals(v);
    ctx.global_style_mut(|s| {
        s.spacing.item_spacing = egui::vec2(8.0, 6.0);
        s.spacing.button_padding = egui::vec2(10.0, 5.0);
        s.spacing.menu_margin = egui::Margin::same(6);
        s.spacing.scroll.bar_width = 8.0;
        s.spacing.scroll.floating = true;
        s.spacing.scroll.floating_width = 3.0;
        s.spacing.scroll.foreground_color = true;
        s.text_styles.insert(egui::TextStyle::Body, regular(13.0));
        s.text_styles.insert(egui::TextStyle::Button, regular(13.0));
        s.text_styles.insert(egui::TextStyle::Small, regular(11.0));
        s.text_styles.insert(egui::TextStyle::Heading, semibold(17.0));
        s.interaction.tooltip_delay = 0.35;
    });
    let style = ctx.global_style();
    ctx.set_style_of(egui::Theme::Light, style.clone());
    ctx.set_style_of(egui::Theme::Dark, style);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// WCAG 2 contrast ratio between two opaque colours.
    fn contrast(a: Color32, b: Color32) -> f32 {
        let lum = |c: Color32| {
            let lin = |v: u8| {
                let s = v as f32 / 255.0;
                if s <= 0.04045 { s / 12.92 } else { ((s + 0.055) / 1.055).powf(2.4) }
            };
            0.2126 * lin(c.r()) + 0.7152 * lin(c.g()) + 0.0722 * lin(c.b())
        };
        let (x, y) = (lum(a) + 0.05, lum(b) + 0.05);
        x.max(y) / x.min(y)
    }

    #[test]
    /// Plan A8 P1a: a state's text reads at 4.5:1 on every panel and on its own soft fill. Its
    /// mark is at least 2.3:1 (the plan's warning orange is 2.5:1 on white): a state is never
    /// colour alone, its icon and words carry it. The doubted squares' colour is at 3:1.
    fn state_colours_read_on_every_surface() {
        for kind in [ThemeKind::Light, ThemeKind::Dark] {
            let t = Tokens::for_kind(kind);
            for (name, mark, text, soft) in [
                ("success", t.success, t.success_text, t.success_soft),
                ("warning", t.warning, t.warning_text, t.warning_soft),
                ("danger", t.danger, t.danger_text, t.danger_soft),
            ] {
                for bg in [t.chrome, t.panel, t.card, soft] {
                    let r = contrast(text, bg);
                    assert!(r >= 4.5, "{kind:?} {name}_text on {bg:?}: {r:.2}:1");
                }
                for bg in [t.chrome, t.panel, t.card] {
                    let r = contrast(mark, bg);
                    assert!(r >= 2.3, "{kind:?} {name} on {bg:?}: {r:.2}:1");
                }
            }
            for bg in [t.chrome, t.panel, t.card] {
                let r = contrast(t.attention, bg);
                assert!(r >= 3.0, "{kind:?} attention on {bg:?}: {r:.2}:1");
            }
        }
    }

    #[test]
    /// Plan A9-I11a (WCAG 1.4.11, finding A6-17: an unchecked box's edge was 1.39:1): a control
    /// shown by its outline alone, and the focus ring, read at 3:1 on every surface they sit on.
    fn control_outlines_and_the_focus_ring_read_at_three_to_one() {
        for kind in [ThemeKind::Light, ThemeKind::Dark] {
            let t = Tokens::for_kind(kind);
            for (name, fg) in [("border_strong", t.border_strong), ("accent (focus ring)", t.accent)] {
                for bg in [t.chrome, t.panel, t.card, t.field, t.hover] {
                    let r = contrast(fg, bg);
                    assert!(r >= 3.0, "{kind:?} {name} on {bg:?}: {r:.2}:1, WCAG 1.4.11 needs 3:1");
                }
            }
        }
    }

    /// Plan A9-I8 (WCAG 1.4.11, finding A6-17: egui's progress bar was 1.19:1): the part of
    /// `widgets::progress` done reads at 3:1 against its track and every surface the bar sits on.
    #[test]
    fn the_progress_bar_reads_at_three_to_one() {
        for kind in [ThemeKind::Light, ThemeKind::Dark] {
            let t = Tokens::for_kind(kind);
            let (done, track) = crate::widgets::progress_colours(&t);
            for bg in [track, t.chrome, t.panel, t.card] {
                let r = contrast(done, bg);
                assert!(r >= 3.0, "{kind:?} {done:?} on {bg:?}: {r:.2}:1");
            }
        }
    }

    #[test]
    fn text_is_readable_on_every_surface() {
        // #76: the faintest text (hints, zoom level, captions) was 3.3:1 in the light theme.
        for kind in [ThemeKind::Light, ThemeKind::Dark] {
            let t = Tokens::for_kind(kind);
            for (name, fg) in [("text", t.text), ("text_muted", t.text_muted), ("text_faint", t.text_faint)] {
                for bg in [t.chrome, t.panel, t.card, t.pasteboard] {
                    let r = contrast(fg, bg);
                    assert!(r >= 4.5, "{kind:?} {name} on {bg:?}: {r:.2}:1, WCAG AA needs 4.5:1");
                }
            }
        }
    }
}
