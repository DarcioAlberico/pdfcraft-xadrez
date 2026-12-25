//! The chess surfaces' icons, drawn as egui images: the page's marks, the lists and the chess
//! windows paint their own faces, where the framework's `IconSpec` needs its own components.
//! Lucide documents (ISC licence, see assets/icons/LICENSE-lucide.txt), recoloured to white and
//! tinted per use. The framework's own surfaces take theirs from its catalogue and the set of
//! [`super`].

use std::collections::BTreeMap;
use std::sync::OnceLock;

use egui::{Color32, Rect, Response, Sense, Stroke, Vec2};

use crate::theme::{self, Tokens};

/// One icon document of `assets/icons/`, named as its file.
macro_rules! icon {
    ($name:literal) => {
        ($name, include_str!(concat!("../../../../assets/icons/", $name, ".svg")))
    };
}

const DRAWN: &[(&str, &str)] = &[
    icon!("app-window"),
    icon!("arrow-up-down"),
    icon!("badge-check"),
    icon!("book-open"),
    icon!("brush"),
    icon!("check"),
    icon!("chevron-down"),
    icon!("chevron-left"),
    icon!("chevron-right"),
    icon!("chevron-up"),
    icon!("chevrons-left"),
    icon!("chevrons-right"),
    icon!("circle"),
    icon!("circle-check"),
    icon!("circle-dashed"),
    icon!("circle-stop"),
    icon!("circle-x"),
    icon!("cloud"),
    icon!("copy-plus"),
    icon!("ellipsis"),
    icon!("eraser"),
    icon!("file-output"),
    icon!("file-search"),
    icon!("file-text"),
    icon!("folder"),
    icon!("gauge"),
    icon!("git-compare"),
    icon!("grid-3x3"),
    icon!("layout-grid"),
    icon!("list"),
    icon!("list-ordered"),
    icon!("lock"),
    icon!("message-square"),
    icon!("message-square-quote"),
    icon!("message-square-text"),
    icon!("minus"),
    icon!("monitor"),
    icon!("mouse-pointer-2"),
    icon!("move"),
    icon!("navigation"),
    icon!("palette"),
    icon!("panel-left"),
    icon!("panel-right"),
    icon!("pencil"),
    icon!("plus"),
    icon!("redo-2"),
    icon!("replace"),
    icon!("reply"),
    icon!("rows-3"),
    icon!("scan"),
    icon!("scan-text"),
    icon!("scissors"),
    icon!("search"),
    icon!("spline"),
    icon!("square"),
    icon!("square-dashed-mouse-pointer"),
    icon!("text-cursor-input"),
    icon!("trash-2"),
    icon!("triangle-alert"),
    icon!("type"),
    icon!("undo-2"),
    icon!("wand-sparkles"),
    icon!("x"),
];

/// What an unknown name shows.
const FALLBACK: &str = "square";

/// Each document in white with the stroke of the interface, by name.
fn white_icons() -> &'static BTreeMap<&'static str, egui::load::Bytes> {
    static MAP: OnceLock<BTreeMap<&'static str, egui::load::Bytes>> = OnceLock::new();
    MAP.get_or_init(|| {
        let white = |svg: &str| svg.replace("currentColor", "#ffffff").replace("stroke-width=\"2\"", "stroke-width=\"1.75\"");
        DRAWN.iter().map(|(name, svg)| (*name, white(svg).into_bytes().into())).collect()
    })
}

/// Whether the set has `name`.
#[cfg(test)]
pub fn exists(name: &str) -> bool {
    white_icons().contains_key(name)
}

fn source(name: &str) -> egui::ImageSource<'static> {
    let icons = white_icons();
    let (name, bytes) = match icons.get(name) {
        Some(bytes) => (name, bytes.clone()),
        None => (FALLBACK, icons.get(FALLBACK).cloned().unwrap_or(egui::load::Bytes::Static(b""))),
    };
    egui::ImageSource::Bytes { uri: format!("bytes://chess-icons/{name}.svg").into(), bytes }
}

pub fn image(name: &str, size: f32, tint: Color32) -> egui::Image<'static> {
    egui::Image::new(source(name)).fit_to_exact_size(Vec2::splat(size)).tint(tint)
}

pub fn paint(ui: &egui::Ui, rect: Rect, name: &str, size: f32, tint: Color32) {
    image(name, size, tint).paint_at(ui, Rect::from_center_size(rect.center(), Vec2::splat(size)));
}

/// [`paint`] with only a painter (the page's marks have no `Ui`): nothing while the icon is still
/// being loaded, which takes a frame or two.
pub(crate) fn paint_with(painter: &egui::Painter, rect: Rect, name: &str, size: f32, tint: Color32) {
    if let Ok(egui::load::TexturePoll::Ready { texture }) = image(name, size, tint).load_for_size(painter.ctx(), Vec2::splat(size)) {
        let uv = Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
        painter.image(texture.id, Rect::from_center_size(rect.center(), Vec2::splat(size)), uv, tint);
    }
}

/// Square icon button: transparent until hovered; `selected` gets the accent treatment.
pub fn button(ui: &mut egui::Ui, name: &str, box_size: f32, selected: bool, tooltip: &str) -> Response {
    let label = if tooltip.is_empty() { name } else { tooltip };
    let resp = framed(ui, label, box_size, selected, |ui, rect, size, tint| paint(ui, rect, name, size, tint));
    if tooltip.is_empty() { resp } else { resp.on_hover_text(tooltip) }
}

/// [`button`] showing `text` (a chess glyph such as `!?` or `±`) instead of an icon. `name` is
/// what it is called (assistive technology reads it, never the text) and its tooltip.
pub fn text_button(ui: &mut egui::Ui, text: &str, box_size: f32, selected: bool, name: &str) -> Response {
    let chars = text.chars().count().max(1) as f32;
    let resp = framed(ui, name, box_size, selected, |ui, rect, size, tint| {
        // Wide signs (`+/-`, `$142`) get smaller to stay inside the button.
        let font = egui::FontId::monospace(size.min(box_size * 0.8 / (0.6 * chars)).max(6.0));
        ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, text, font, tint);
    });
    resp.on_hover_text(name)
}

/// [`button`] with a face `paint` draws (painter, the face's square, colour): a chess sign no
/// font has. `name` is what it is called and its tooltip.
pub fn painted_button(ui: &mut egui::Ui, box_size: f32, selected: bool, name: &str, paint: impl FnOnce(&egui::Painter, Rect, Color32)) -> Response {
    let resp = framed(ui, name, box_size, selected, |ui, rect, size, tint| {
        paint(ui.painter(), Rect::from_center_size(rect.center(), Vec2::splat(size * 1.3)), tint);
    });
    resp.on_hover_text(name)
}

/// The square button the three share: `face` paints its middle (rect, size, colour).
fn framed(ui: &mut egui::Ui, label: &str, box_size: f32, selected: bool, face: impl FnOnce(&egui::Ui, Rect, f32, Color32)) -> Response {
    let t = Tokens::get(ui.ctx());
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(box_size), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, ui.is_enabled(), selected, label));
    if ui.is_rect_visible(rect) {
        let press = theme::Press::track(ui, &resp);
        press.wash(ui, rect, t.radius, selected);
        let painter = ui.painter();
        if selected {
            painter.rect_stroke(rect.shrink(0.5), t.radius, Stroke::new(1.0, t.accent.gamma_multiply(0.45)), egui::StrokeKind::Inside);
        }
        if resp.has_focus() {
            painter.rect_stroke(rect.shrink(0.5), t.radius, Stroke::new(1.0, t.accent), egui::StrokeKind::Inside);
        }
        // The glyph shrinks a little and drops a pixel while the pointer is down.
        let size = (box_size * 0.5).round() * (1.0 - 0.08 * press.down);
        let tint = if selected { t.accent_text } else { t.icon };
        let tint = if ui.is_enabled() { tint } else { ui.visuals().disable(tint) };
        face(ui, rect.translate(press.offset()), size, tint);
    }
    theme::hand(resp)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_drawn_icon_is_white_and_has_a_document() {
        assert!(exists(FALLBACK));
        for (name, svg) in DRAWN {
            assert!(svg.contains("currentColor"), "{name} is not a Lucide document");
            let egui::load::Bytes::Shared(bytes) = &white_icons()[name] else { panic!("{name}: not recoloured") };
            assert!(!String::from_utf8_lossy(bytes).contains("currentColor"), "{name}");
        }
        assert_eq!(white_icons().len(), DRAWN.len(), "a name twice");
    }
}
