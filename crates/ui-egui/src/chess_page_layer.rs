//! What the chess tools draw and take on the pages of the document area, as one overlay of the
//! page body: the diagrams found, the text captured into the games, the printed moves of the page
//! the Text tab read, and the clicks on them. The page body runs while the app is borrowed, so
//! the layer reports what was asked for in [`ChessOut`], which [`apply`] hands to the app after.

use craft::behavior::{Cursor, CursorIcon, CursorPriority};
use egui::{Order, Pos2, Rect, vec2};
use pdfcraft_engine::chess::capture::CaptureMode;
use pdfcraft_engine::chess::pdfcraft_chessvision::doc::ChessDoc;
use pdfcraft_engine::chess::{DiagramAt, ScanStamp};
use pdfcraft_engine::{DocId, EraseOptions};
use pdfcraft_render::DocInfo;

use crate::chess_page_moves::{self, Under};
use crate::chess_ui::{ChessResults, ChessState};
use crate::theme::Tokens;
use crate::{PdfCraftApp, QuickTool};

/// What the layer reads of the app, settled before the pages are shown.
pub(crate) struct ChessPages<'a> {
    pub id: DocId,
    pub state: &'a ChessState,
    pub stamp: Option<ScanStamp>,
    /// The diagrams found in this document, while it is as it was scanned.
    pub shown: Option<&'a ChessResults>,
    /// The page the Text tab read, whose printed moves a double-click opens (plan A9-N1).
    pub read: Option<(usize, &'a ChessDoc)>,
    pub drafts: Vec<DiagramAt>,
    /// The text already captured into the document's games, when that layer is on (T7b).
    pub captured: Option<crate::chess_capture::Layer>,
    /// A capture tool is armed: letting go of a selection captures it.
    pub armed: bool,
    /// The chess OCR area is on (T9): a drag draws the area to read.
    pub area: bool,
    /// The Eraser's choices for the selection bar's Erase; `None` when the document is not editable.
    pub erase: Option<EraseOptions>,
}

/// A primary click on the page that no part of it took.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Click {
    pub pos: Pos2,
    pub clicks: u32,
    pub alt: bool,
    /// A letter of the page's text is under it. The page's own double-click selects the nearest
    /// word, wherever the click is.
    pub on_text: bool,
}

/// What the layer asks the app for.
#[derive(Default)]
pub(crate) struct ChessOut {
    pub click: Option<Click>,
    /// A diagram clicked.
    pick: Option<DiagramAt>,
    /// A double-click on a page not scanned for diagrams: the page, the point in user space and
    /// whether it is on a word.
    board_at: Option<(usize, [f32; 2], bool)>,
    /// A printed move double-clicked or Alt+clicked: the page and the point in user space.
    move_click: Option<(usize, [f32; 2])>,
    /// The boxes of the captured layer that were drawn.
    drawn: Vec<(usize, [f32; 4])>,
    /// A selection was let go with a capture tool armed (T7a).
    pub release: bool,
    /// A selection sent to the game from its bar.
    pub send: Option<(CaptureMode, bool)>,
}

/// The pages as the layer sees them this pass.
pub(crate) struct Pages<'a> {
    pub placed: Vec<(usize, crate::canvas::PageXform)>,
    pub info: &'a DocInfo,
    pub tool: QuickTool,
    /// No dialog, prompt or palette over the pages.
    pub unobstructed: bool,
    /// A link, a field or a comment is under the pointer: the press there is its own.
    pub over_part: bool,
    /// Drawn for real, not only measured.
    pub real: bool,
    /// The area the pages are shown in.
    pub rect: Rect,
}

/// Draws the layer over the pages and reads the click on it into `out`.
pub(crate) fn show(ui: &egui::Ui, chess: &ChessPages<'_>, pages: &Pages<'_>, out: &mut ChessOut) {
    let t = Tokens::get(ui.ctx());
    let painter = &ui.painter_at(pages.rect);
    let held = ui.input(|i| i.pointer.any_down());
    // Under a window, a menu or the preview itself, the pointer is not on the pages.
    let pointer = ui
        .input(|i| i.pointer.hover_pos())
        .filter(|p| pages.unobstructed && pages.rect.contains(*p))
        .filter(|p| ui.ctx().layer_id_at(*p).is_none_or(|l| l == ui.layer_id() || l.order == Order::Background));
    let mut under: Option<Under<'_>> = None;
    let mut opened = false;
    for &(page, xf) in &pages.placed {
        crate::chess_capture::paint_captured(painter, &xf, page, pages.info, chess.captured.as_deref().map(Vec::as_slice), &mut out.drawn);
        let diagram = crate::chess_ui::paint(painter, &xf, page, pages.info, chess.shown, pointer, &chess.drafts);
        let click = out.click.filter(|c| pages.unobstructed && xf.rect.contains(c.pos));
        let picks = matches!(pages.tool, QuickTool::Select | QuickTool::Hand);
        if let Some((d, tip)) = &diagram {
            if let Some(p) = pointer.filter(|_| !pages.over_part) {
                hover_tip(ui, p, tip);
            }
            // A diagram is picked with a click: with Select, and with the Hand when the click did
            // not drag the page (plan A8, P2b), which the hand cursor says.
            if picks && !held {
                hand(ui);
            }
            if click.is_some() && picks {
                out.pick = Some(DiagramAt::new(page, *d));
            }
        }
        // A printed move of the page the Text tab read (plan A9-N1): under the pointer, a hand
        // and its underline, and its position's preview once the pointer rests (A9-N1b); a
        // double-click or an Alt+click opens its game.
        let moves_here = pages.tool == QuickTool::Select && !pages.over_part && diagram.is_none();
        let read = chess.read.filter(|(p, _)| *p == page).map(|(_, d)| d);
        if moves_here
            && !held
            && let Some(read) = read
            && let Some(p) = pointer.filter(|p| xf.rect.contains(*p))
            && let Some(point) = chess_page_moves::user_point(&xf, pages.info, page, p)
            && let Some((at, inline, rect)) = chess_page_moves::opening_at(read, page, point)
        {
            hand(ui);
            if let Some(rect) = chess_page_moves::paint_underline(painter, &xf, pages.info, page, rect, &t) {
                under = Some(Under { page, at, inline, rect });
            }
        }
        if let Some(click) = click.filter(|c| (c.clicks == 2 || c.alt) && moves_here)
            && let Some(point) = chess_page_moves::user_point(&xf, pages.info, page, click.pos)
        {
            let on_move = read.and_then(|read| chess_page_moves::opening_at(read, page, point)).is_some();
            // The move there opens (on a page not read, once it is): its preview closes.
            opened = true;
            if click.clicks == 2 && !on_move && !crate::chess_ui::page_scanned(chess.shown, page) {
                // On a page not scanned yet, a double-click scans it and puts the diagram there on
                // the board (`chess_ui::BoardAt`): no Chess tool to arm first. Where there is none,
                // it goes on to the move printed there.
                out.board_at = Some((page, point, click.on_text));
            } else if on_move || read.is_none() {
                // A move of the page read opens; on a page not read, the page is read first.
                out.move_click = Some((page, point));
            }
        }
        if chess_page_moves::reading(chess.state, chess.id, chess.stamp, page) {
            chess_page_moves::paint_reading(ui, page, xf.rect, pages.rect, &t);
        }
    }
    if pages.real {
        let allowed = pages.tool == QuickTool::Select && pages.unobstructed;
        chess_page_moves::preview(ui.ctx(), egui::Id::unique("chess-pages").with(chess.id.0), chess.id, under, allowed, opened);
    }
}

/// The hand over a diagram or a move: asked of the runtime, whose tool under it asks for its own
/// cursor and would win over egui's.
fn hand(ui: &egui::Ui) {
    craft::ui::runtime::cursor::request(ui.ctx(), Cursor::System(CursorIcon::PointingHand), CursorPriority::Hover);
}

/// The text shown beside the pointer over a diagram.
fn hover_tip(ui: &egui::Ui, at: Pos2, text: &str) {
    egui::Area::new(egui::Id::unique("canvas-hover")).order(Order::Tooltip).interactable(false).fixed_pos(at + vec2(14.0, 16.0)).show(
        ui.ctx(),
        |ui| {
            egui::Frame::popup(ui.style()).show(ui, |ui| {
                ui.set_max_width(320.0);
                ui.label(text);
            });
        },
    );
}

/// Hands what the layer asked for to the app: the diagram and the move clicked, and the selection
/// to capture. View `index` shows document `id`.
pub(crate) fn apply(app: &mut PdfCraftApp, ctx: &egui::Context, index: usize, id: DocId, out: ChessOut) {
    app.chess.capture.drawn = out.drawn;
    if let Some(pick) = out.pick {
        // A second click on the same diagram within egui's double-click delay is a double-click:
        // the diagram goes onto the chess board too. Counted here, on the clicks, because the
        // page's own count follows the text layer.
        let now = ctx.input(|i| i.time);
        let delay = ctx.options(|o| o.input_options.max_double_click_delay);
        let again = app.chess.last_pick.is_some_and(|(p, t)| p == pick && (0.0..=delay).contains(&(now - t)));
        app.chess.to_board |= again;
        app.chess.last_pick = (!again).then_some((pick, now));
        // The next poll selects it.
        app.chess.picked = Some(pick);
        ctx.request_repaint();
    }
    if let Some((page, point, on_text)) = out.board_at {
        app.chess.board_at = Some(crate::chess_ui::BoardAt { doc: id, page, point, on_text, started: false });
        ctx.request_repaint();
    }
    if let Some((page, point)) = out.move_click {
        app.chess.move_click = Some(crate::chess_page_moves::MoveClick { doc: id, page, point, say_none: false, started: false });
        // The next frame's poll opens it.
        ctx.request_repaint();
    }
    if out.release || out.send.is_some() {
        app.capture_selection(index, out.send);
    }
}
