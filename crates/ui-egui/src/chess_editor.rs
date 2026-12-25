//! Chess ▸ Diagrams ▸ Edit (blueprint S17): the selected diagram's position on an editable
//! board, with what to do with it, and the review queue.
//!
//! The board is drawn by the engine with the drawing the PDF replacement and the exports use
//! (`chess::draw`, the user's diagram font when one is installed) and shown as an image. A piece
//! from the palette goes where the board is clicked (the eraser empties the square), or where its
//! cursor is by the keyboard ([`crate::chess_diagram_keys`]); the move
//! number (read from the bold move number under the diagram when one is printed there), side to
//! move, castling and the view from Black's side complete the position, and the panel says at
//! once whether it is legal. Squares the model was unsure of are listed with its second reading,
//! one click away. From here the corrected position is redrawn over the diagram in the PDF (one
//! undo step), gets a lichess link under it, is copied as FEN or opened on lichess.
//!
//! The review queue is the diagrams whose reading did not pass the gate (repaired ones
//! included), those the model could not read, and those not read at all: the panel can list only
//! them, and Previous / Next walk them in the one reading order.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use egui::{Color32, TextureHandle};
use pdfcraft_engine::DocId;
use pdfcraft_engine::chess::pdfcraft_chess::draw::{BoardStyle, PieceSet};
use pdfcraft_engine::chess::pdfcraft_chess::fen::{Castling, Position};
use pdfcraft_engine::chess::pdfcraft_chess::lichess::NoLink;
use pdfcraft_engine::chess::pdfcraft_chess::placement::{Color, Piece, PieceKind, Placement, Square};
use pdfcraft_engine::chess::pdfcraft_chess::recognize::Uncertain;
use pdfcraft_engine::chess::pdfcraft_chess::repair::GameContext;
use pdfcraft_engine::chess::pdfcraft_chess::rules::{Violation, position_violations};
use pdfcraft_engine::chess::pdfcraft_chessvision::board::BoardReading;
use pdfcraft_engine::chess::pdfcraft_chessvision::pieces::choice::{PieceChoice, Role, resolve};

use crate::chess_board_frame::BoardFrame;
use crate::chess_history::{ChessEdit, History};
use crate::theme::Tokens;

/// The board's side on screen, in points, and the image drawn for it, in pixels.
const BOARD_PT: f32 = 248.0;
const BOARD_PX: u32 = 496;

/// Highest move number the editor takes.
pub(crate) const MAX_MOVE_NUMBER: u32 = 999;

/// What a click on the board puts there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Brush {
    Put(Piece),
    Erase,
}

/// The diagram being edited.
pub struct DiagramEditor {
    pub doc: DocId,
    /// Page (0-based) and the diagram's index in the page's reading order.
    pub page: usize,
    pub index: usize,
    pub position: Position,
    /// The FEN as read, to go back to (`None`: the diagram was not read).
    pub original: Option<String>,
    /// The position it opened on (the one kept for it, else the reading): the editor has
    /// unconfirmed changes when its position is another (plan A8, P3b3).
    pub start: String,
    pub uncertain: Vec<Uncertain>,
    /// The board seen from Black's side: the view only (the reading's side to begin with).
    pub flipped: bool,
    /// The side the diagram is printed from, as its reading says (White when it was not read): the
    /// side its lichess links are seen from, whatever the view (plan A9-G9).
    pub printed: Color,
    pub brush: Brush,
    /// The square the keyboard acts on (plan A8, P3c).
    pub cursor: Square,
    /// The board takes the keyboard when it is next drawn: the editor just opened, or its
    /// position was confirmed.
    pub focus: bool,
    /// The positions before each change, and those undone (Ctrl+Z and Ctrl+Shift+Z in the tab),
    /// in the board's own kind of history (plan A9-I6b): at most
    /// [`crate::chess_history::MAX_STEPS`] in all, each with when it was put on its side
    /// ([`crate::chess_history::next_seq`]): the tab's Undo takes the newer of the editor's change
    /// and the document's correction (plan A9-G10). Its steps are never named on screen.
    history: History<Position>,
    /// The position as the last [`DiagramEditor::track`] saw it.
    seen: Option<Position>,
    texture: Option<(String, TextureHandle)>,
    /// The palette's pieces, cut out once (`Some(None)`: they could not be).
    sprites: Option<(u64, Option<TextureHandle>)>,
    /// Why the board could not be drawn, once.
    draw_error: Option<String>,
}

impl DiagramEditor {
    /// The editor for diagram `index` of `page`, from its reading (an empty board when it was not
    /// read). Black's point of view is kept from the reading.
    pub fn new(doc: DocId, page: usize, index: usize, reading: Option<&BoardReading>) -> DiagramEditor {
        let read = reading.and_then(BoardReading::position);
        let position = read
            .and_then(|p| pdfcraft_engine::chess::pdfcraft_chess::fen::Fen::parse(&p.fen).ok())
            .map(|f| f.position().clone())
            .unwrap_or_else(|| Position { side_to_move: Some(Color::White), ..Position::from_placement(Placement::empty()) });
        let start = position.fen();
        let uncertain: Vec<Uncertain> = read.map(|p| p.uncertain.clone()).unwrap_or_default();
        let printed = read.map_or(Color::White, |p| p.printed_from());
        let flipped = printed == Color::Black;
        // The first square the model doubted, else the top left one as shown.
        let cursor = uncertain.first().map_or(if flipped { Square::H1 } else { Square::A8 }, |u| u.square);
        DiagramEditor {
            doc,
            page,
            index,
            position,
            original: read.map(|p| p.fen.clone()),
            start,
            uncertain,
            flipped,
            printed,
            brush: Brush::Put(Piece { color: Color::White, kind: PieceKind::Queen }),
            cursor,
            focus: true,
            history: History::default(),
            seen: None,
            texture: None,
            sprites: None,
            draw_error: None,
        }
    }

    /// The position as a full FEN (White to move when the side is unknown).
    pub fn fen(&self) -> String {
        self.position.fen()
    }

    /// Whether the position is legal: one king each, nothing impossible, the side not to move not
    /// in check, castling rights that fit.
    pub fn legal(&self) -> bool {
        GameContext::from_fen(&self.fen()).is_some()
    }

    /// The position's lichess analysis link, seen from the side its diagram is printed from (not
    /// the view's flip), or why it gets none: the one rule of every lichess link, which the link
    /// Add lichess link writes into the PDF goes through too (plan A9-G9).
    pub fn lichess_link(&self) -> Result<String, NoLink> {
        pdfcraft_engine::chess::pdfcraft_chess::lichess::link(&self.fen(), self.printed, false)
    }

    /// Why the position is not legal, as the panel says it ("Not a legal position: Black's king is
    /// missing"); `None` when it is legal (plan A8, P3b1).
    pub fn illegal_text(&self) -> Option<String> {
        (!self.legal()).then(|| not_legal_text(&position_violations(&self.position, Color::White)))
    }

    /// Put the brush on `square`; clicking a square that already holds the brush's piece empties it.
    pub fn paint(&mut self, square: Square) {
        let now = self.position.placement.get(square);
        let piece = match self.brush {
            Brush::Put(p) if now == Some(p) => None,
            Brush::Put(p) => Some(p),
            Brush::Erase => None,
        };
        self.put(square, piece);
    }

    /// Put `piece` on `square` (`None`: empty it); the model's doubt about it goes.
    pub fn put(&mut self, square: Square, piece: Option<Piece>) {
        self.position.placement.set(square, piece);
        self.uncertain.retain(|u| u.square != square);
    }

    /// Move the cursor `dx` columns right and `dy` rows down as the board is shown, stopping at
    /// its edges.
    pub fn move_cursor(&mut self, dx: i8, dy: i8) {
        // As shown: column 0 is the left, row 0 the top (plan A9-I6: the board's own rule).
        let frame = BoardFrame::seen_from(self.flipped);
        let (col, row) = frame.place_of(self.cursor);
        let step = |at: u8, by: i8| u8::try_from((i16::from(at) + i16::from(by)).clamp(0, 7)).ok();
        if let (Some(col), Some(row)) = (step(col, dx), step(row, dy))
            && let Some(sq) = frame.square_of(col, row)
        {
            self.cursor = sq;
        }
    }

    /// Keep the position before a change made since the last call, for Undo. Changes of the move
    /// number alone, one after another, are one step (its field changes it as it is dragged).
    pub fn track(&mut self) {
        let Some(seen) = self.seen.take() else {
            self.seen = Some(self.position.clone());
            return;
        };
        if seen != self.position {
            let number_only = |a: &Position, b: &Position| Position { fullmove_number: b.fullmove_number, ..a.clone() } == *b;
            let goes_on = number_only(&seen, &self.position) && self.history.peek(true).is_some_and(|last| number_only(last, &seen));
            if goes_on {
                // The step goes on, and is as new as its last change.
                self.history.extend_last();
            } else {
                self.history.record(ChessEdit::SetUp, seen);
            }
        }
        self.seen = Some(self.position.clone());
    }

    /// The position shown now was put there by the app (a correction undone, forgotten or
    /// restored), not by the user: it is no change of the editor's to undo.
    pub fn settle(&mut self) {
        self.seen = Some(self.position.clone());
    }

    /// When the change Undo (`undo`) or Redo would take was made or undone, if there is one.
    pub fn seq(&self, undo: bool) -> Option<u64> {
        self.history.seq(undo)
    }

    /// Whether there is a change to undo, or one undone to redo.
    pub fn can_undo(&self) -> bool {
        self.history.undo_edit().is_some()
    }
    pub fn can_redo(&self) -> bool {
        self.history.redo_edit().is_some()
    }

    /// Undo the last change (Ctrl+Z in the tab).
    pub fn undo(&mut self) {
        self.step(true);
    }

    /// Redo the last change undone (Ctrl+Shift+Z in the tab).
    pub fn redo(&mut self) {
        self.step(false);
    }

    /// Undo (`undo`) or redo: the position shown goes to the other side, and the one kept comes
    /// back.
    fn step(&mut self, undo: bool) {
        let now = self.position.clone();
        let back = if undo { self.history.undo(now) } else { self.history.redo(now) };
        if let Some((_, position)) = back {
            self.position = position;
            self.seen = Some(self.position.clone());
        }
    }

    /// Forget the changes to undo: the position is now the PDF's (redrawn), so Ctrl+Z is the
    /// document's again.
    pub fn forget_history(&mut self) {
        self.history = History::default();
        self.seen = None;
    }

    /// The board drawn in `board`, from the side it is shown from: where each square is (plan
    /// A9-I6, [`BoardFrame`], the board panel's rule too).
    pub(crate) fn frame(&self, board: egui::Rect) -> BoardFrame {
        BoardFrame { rect: board, flipped: self.flipped }
    }

    /// Show `fen`, the position the user kept for the diagram, instead of the reading (which
    /// stays what Restore the automatic reading goes back to).
    pub fn show_kept(&mut self, fen: &str) {
        if let Ok(p) = pdfcraft_engine::chess::pdfcraft_chess::fen::Fen::parse(fen) {
            self.position = p.position().clone();
            self.uncertain.clear();
            self.start = self.position.fen();
        }
    }

    /// Whether the position differs from the one it opened on: changes not confirmed yet.
    pub fn dirty(&self) -> bool {
        self.fen() != self.start
    }

    /// How many squares differ from the position it opened on.
    pub fn changed_squares(&self) -> usize {
        let Ok(start) = pdfcraft_engine::chess::pdfcraft_chess::fen::Fen::parse(&self.start) else { return 0 };
        (0..64usize).filter_map(Square::from_index).filter(|sq| start.placement().get(*sq) != self.position.placement.get(*sq)).count()
    }

    /// Show `fen` (a draft of this diagram) with the view it was edited in, keeping the
    /// position it opened on.
    pub fn show_draft(&mut self, fen: &str, flipped: bool) {
        if let Ok(p) = pdfcraft_engine::chess::pdfcraft_chess::fen::Fen::parse(fen) {
            self.position = p.position().clone();
            self.flipped = flipped;
        }
    }

    /// The position it opens on when nothing is kept for its diagram: the reading, else an empty
    /// board with White to move.
    pub fn reading_fen(&self) -> String {
        let read = self.original.as_deref().and_then(|f| pdfcraft_engine::chess::pdfcraft_chess::fen::Fen::parse(f).ok());
        read.map_or_else(|| Position { side_to_move: Some(Color::White), ..Position::from_placement(Placement::empty()) }.fen(), |f| f.to_string())
    }

    /// Show the position it opens on with nothing kept ([`Self::reading_fen`]), with nothing left
    /// to confirm: its diagram's correction was forgotten.
    pub fn show_reading(&mut self) {
        self.start = self.reading_fen();
        if let Ok(p) = pdfcraft_engine::chess::pdfcraft_chess::fen::Fen::parse(&self.start) {
            self.position = p.position().clone();
        }
    }

    /// Restore the automatic reading.
    pub fn reset(&mut self) {
        if let Some(fen) = &self.original
            && let Ok(p) = pdfcraft_engine::chess::pdfcraft_chess::fen::Fen::parse(fen)
        {
            self.position = p.position().clone();
        }
    }
}

/// What the editor asks for.
#[derive(Clone, Debug, PartialEq)]
pub enum EditorAction {
    /// Redraw in the PDF… (plan A8, P3b4).
    Redraw,
    Link,
    CopyFen(String),
    OpenLichess(String),
    Previous,
    Next,
    Close,
    /// Put the position on the chess board.
    OpenBoard,
    /// Put the position on the chess board and analyse it (plan A8, P7).
    Analyze,
    /// Keep the position for the diagram without changing the PDF (plan A8, P3b2); `next`: then
    /// open the next diagram to review.
    Confirm {
        next: bool,
    },
    /// Forget the correction kept for the diagram: its reading shows again.
    Forget,
    /// Go to the diagram on the page and outline it.
    ShowOnPage,
}

pub(crate) fn piece_letter(p: Piece) -> String {
    let c = match p.kind {
        PieceKind::King => 'K',
        PieceKind::Queen => 'Q',
        PieceKind::Rook => 'R',
        PieceKind::Bishop => 'B',
        PieceKind::Knight => 'N',
        PieceKind::Pawn => 'P',
    };
    if p.color == Color::White { c.to_string() } else { c.to_ascii_lowercase().to_string() }
}

/// What breaking rule `v` means, in the current language.
pub(crate) fn violation_text(v: Violation) -> &'static str {
    let white = |c: Color| c == Color::White;
    match v {
        Violation::Empty => tl!("the board is empty"),
        Violation::NoKing(c) if white(c) => tl!("White's king is missing"),
        Violation::NoKing(_) => tl!("Black's king is missing"),
        Violation::TooManyKings(c) if white(c) => tl!("White has more than one king"),
        Violation::TooManyKings(_) => tl!("Black has more than one king"),
        Violation::TooManyPawns(c) if white(c) => tl!("White has more than 8 pawns"),
        Violation::TooManyPawns(_) => tl!("Black has more than 8 pawns"),
        Violation::TooManyPieces(c) if white(c) => tl!("White has more than 16 pieces"),
        Violation::TooManyPieces(_) => tl!("Black has more than 16 pieces"),
        Violation::PawnOnBackRank => tl!("a pawn stands on the first or the eighth rank"),
        Violation::ImpossiblePromotions(c) if white(c) => tl!("White has more extra pieces than missing pawns to promote"),
        Violation::ImpossiblePromotions(_) => tl!("Black has more extra pieces than missing pawns to promote"),
        Violation::AdjacentKings => tl!("the kings stand next to each other"),
        Violation::NotToMoveInCheck(c) if white(c) => tl!("White is in check, but it is Black's turn"),
        Violation::NotToMoveInCheck(_) => tl!("Black is in check, but it is White's turn"),
        Violation::TooManyCheckers(c) if white(c) => tl!("White's king is in check from more than two pieces"),
        Violation::TooManyCheckers(_) => tl!("Black's king is in check from more than two pieces"),
        Violation::ImpossibleDoubleCheck(c) if white(c) => tl!("White's king is in a double check no move could give"),
        Violation::ImpossibleDoubleCheck(_) => tl!("Black's king is in a double check no move could give"),
        Violation::BadCastling(c) if white(c) => tl!("White may castle, but its king or rook has left its square"),
        Violation::BadCastling(_) => tl!("Black may castle, but its king or rook has left its square"),
        Violation::BadEnPassant => tl!("the en-passant square does not fit the pawns"),
    }
}

/// "Not a legal position: <the first rule `why` names>", or without a reason when it names none.
pub(crate) fn not_legal_text(why: &[Violation]) -> String {
    match why.first() {
        Some(v) => crate::i18n::fmt(tl!("Not a legal position: {reason}"), &[("reason", violation_text(*v))]),
        None => tl!("Not a legal position").to_string(),
    }
}

/// The castling rights written out (plan A8 §2.2): "Castling — White: short, long · Black:
/// short, long", each box named in full for screen readers ("White short castling"). The
/// caller fits the rights to the pieces.
pub(crate) fn castling_fields(ui: &mut egui::Ui, c: &mut Castling) {
    ui.label(tl!("Castling —"));
    let sides = [
        (tl!("White:"), [(&mut c.white_king_side, tl!("White short castling")), (&mut c.white_queen_side, tl!("White long castling"))]),
        (tl!("Black:"), [(&mut c.black_king_side, tl!("Black short castling")), (&mut c.black_queen_side, tl!("Black long castling"))]),
    ];
    for (k, (side, rights)) in sides.into_iter().enumerate() {
        if k > 0 {
            ui.label("·");
        }
        ui.label(side);
        for ((right, name), word) in rights.into_iter().zip([tl_ctx!("castling", "short"), tl_ctx!("castling", "long")]) {
            let r = ui.add(crate::widgets::checkbox(right, word)).on_hover_text(name);
            let on = *right;
            r.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, on, name));
        }
    }
}

pub(crate) fn piece_name(p: Piece) -> &'static str {
    match (p.color, p.kind) {
        (Color::White, PieceKind::King) => tl!("White king"),
        (Color::White, PieceKind::Queen) => tl!("White queen"),
        (Color::White, PieceKind::Rook) => tl!("White rook"),
        (Color::White, PieceKind::Bishop) => tl!("White bishop"),
        (Color::White, PieceKind::Knight) => tl!("White knight"),
        (Color::White, PieceKind::Pawn) => tl!("White pawn"),
        (Color::Black, PieceKind::King) => tl!("Black king"),
        (Color::Black, PieceKind::Queen) => tl!("Black queen"),
        (Color::Black, PieceKind::Rook) => tl!("Black rook"),
        (Color::Black, PieceKind::Bishop) => tl!("Black bishop"),
        (Color::Black, PieceKind::Knight) => tl!("Black knight"),
        (Color::Black, PieceKind::Pawn) => tl!("Black pawn"),
    }
}

pub(crate) const KINDS: [PieceKind; 6] = [PieceKind::King, PieceKind::Queen, PieceKind::Rook, PieceKind::Bishop, PieceKind::Knight, PieceKind::Pawn];

/// A palette button's side, in points, and its piece's.
const PALETTE_BUTTON: f32 = 30.0;
const PALETTE_PIECE: f32 = 24.0;

/// A palette button: the piece's picture when the pieces could be cut out, else its letter. The
/// picture sits on the board's light square, so Black's pieces show in the dark theme too; the
/// chosen piece is outlined in the accent colour.
fn palette_button(ui: &mut egui::Ui, sprites: Option<&TextureHandle>, piece: Piece, on: bool) -> egui::Response {
    let name = piece_name(piece);
    let response = match sprites {
        Some(tex) => {
            let t = Tokens::get(ui.ctx());
            let light = crate::chess_theme::current(ui.ctx()).light;
            let stroke = if on { egui::Stroke::new(2.0, t.accent) } else { egui::Stroke::new(1.0, t.border) };
            ui.add(
                egui::Button::image(
                    egui::Image::new(tex).uv(crate::chess_board_ui::sprite_uv(piece)).fit_to_exact_size(egui::Vec2::splat(PALETTE_PIECE)),
                )
                .fill(Color32::from_rgb(light.0, light.1, light.2))
                .stroke(stroke)
                .min_size(egui::Vec2::splat(PALETTE_BUTTON)),
            )
        }
        None => ui.selectable_label(on, egui::RichText::new(piece_letter(piece)).monospace().strong()),
    };
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, name));
    response.on_hover_text(name)
}

/// The space between palette buttons, in points.
const PALETTE_GAP: f32 = 2.0;

/// The upright palette's width, in points: a white and a black piece side by side.
const PALETTE_COLUMN: f32 = 2.0 * PALETTE_BUTTON + PALETTE_GAP;

/// The smallest the editor's board gets to keep the palette beside it, in points.
const MIN_BOARD_PT: f32 = 160.0;

/// The piece palette the diagram editor and the study's set-up share, each piece as it is drawn
/// on the board (`sprites`, from [`crate::chess_board_ui::cut_sprites`]; its letter when there
/// are none). `upright`: a column beside the board, a row per kind with White's piece and
/// Black's, then the eraser; else White's pieces on a row and Black's on the next with the eraser.
pub(crate) fn palette(ui: &mut egui::Ui, sprites: Option<&TextureHandle>, brush: &mut Brush, upright: bool) {
    let pick = |ui: &mut egui::Ui, brush: &mut Brush, piece: Piece| {
        if palette_button(ui, sprites, piece, *brush == Brush::Put(piece)).clicked() {
            *brush = Brush::Put(piece);
        }
    };
    if upright {
        egui::Grid::new("chess-palette").spacing(egui::Vec2::splat(PALETTE_GAP)).show(ui, |ui| {
            ui.spacing_mut().button_padding = egui::vec2(3.0, 3.0);
            for kind in KINDS {
                pick(ui, brush, Piece { color: Color::White, kind });
                pick(ui, brush, Piece { color: Color::Black, kind });
                ui.end_row();
            }
        });
        ui.add_space(PALETTE_GAP);
        if crate::icons::button(ui, "eraser", PALETTE_BUTTON, *brush == Brush::Erase, tl!("Erase")).clicked() {
            *brush = Brush::Erase;
        }
        return;
    }
    for color in [Color::White, Color::Black] {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = PALETTE_GAP;
            // Six pieces and the eraser on a row at 330 pt.
            ui.spacing_mut().button_padding = egui::vec2(3.0, 3.0);
            for kind in KINDS {
                pick(ui, brush, Piece { color, kind });
            }
            if color == Color::Black && crate::icons::button(ui, "eraser", PALETTE_BUTTON, *brush == Brush::Erase, tl!("Erase")).clicked() {
                *brush = Brush::Erase;
            }
        });
    }
}

/// The board image for the editor's position, redrawn when the position or the view changes.
fn board_texture(ui: &egui::Ui, ed: &mut DiagramEditor, pieces: &PieceSet) -> Option<TextureHandle> {
    let key = format!("{}|{}|{}|{}", ed.fen(), ed.flipped, pieces_generation(), crate::chess_theme::current(ui.ctx()).id);
    if let Some((k, tex)) = &ed.texture
        && *k == key
    {
        return Some(tex.clone());
    }
    let style = crate::chess_theme::style(ui.ctx(), BoardStyle { border: 0.0, coordinates: false, flipped: ed.flipped, ..BoardStyle::default() });
    match pdfcraft_engine::chess::office::diagram_rgba(&ed.position.placement, pieces, &style, BOARD_PX) {
        Ok((w, h, rgba)) => {
            let (w, h) = (usize::try_from(w).ok()?, usize::try_from(h).ok()?);
            if rgba.len() != w.checked_mul(h)?.checked_mul(4)? {
                return None;
            }
            let image = egui::ColorImage::from_rgba_premultiplied([w, h], &rgba);
            let tex = ui.ctx().load_texture("chess-editor-board", image, egui::TextureOptions::LINEAR);
            ed.texture = Some((key, tex.clone()));
            ed.draw_error = None;
            Some(tex)
        }
        Err(e) => {
            ed.draw_error = Some(e);
            None
        }
    }
}

/// The palette's pieces as `pieces` draws them, cut out once per piece choice.
pub(crate) fn palette_sprites(ui: &egui::Ui, ed: &mut DiagramEditor, pieces: &PieceSet) -> Option<TextureHandle> {
    let generation = pieces_generation();
    if ed.sprites.as_ref().is_some_and(|(drawn, _)| *drawn != generation) {
        ed.sprites = None;
    }
    ed.sprites.get_or_insert_with(|| (generation, crate::chess_board_ui::cut_sprites(ui.ctx(), pieces, "chess-editor-pieces"))).1.clone()
}

/// The editable board, `side` points a side: a click puts the brush on the square under it, and
/// the squares the model was unsure of are outlined. Its accessible name says which diagram it is
/// ("Diagram board, page 13, diagram 1", [`board_name`]; the FEN is Copy FEN's, never spelled out
/// to a screen reader, plan A9-I15, finding R5-07); its value is the square under the cursor,
/// and each square is a cell of its own ("e4, White knight") with its place on the screen. `tab`:
/// the Diagram tab's, else the classic editor's. `keys`: the keys the hook took for the board
/// that has the keyboard (plan A8, P3c).
#[allow(clippy::too_many_arguments)]
pub(crate) fn board_view(
    ui: &mut egui::Ui,
    t: &Tokens,
    ed: &mut DiagramEditor,
    pieces: &PieceSet,
    side: f32,
    tab: bool,
    name: &str,
    keys: Option<&crate::chess_diagram_keys::BoardKeys>,
) {
    let id = crate::chess_diagram_keys::board_id(tab);
    if let Some((_, keys)) = keys.filter(|(k, _)| *k == id) {
        crate::chess_diagram_keys::board_keys(ed, keys);
    }
    let Some(tex) = board_texture(ui, ed, pieces) else {
        if let Some(e) = &ed.draw_error {
            ui.label(egui::RichText::new(crate::i18n::fmt(tl!("The board couldn't be drawn: {e}"), &[("e", e)])).small().color(t.text_muted));
        }
        return;
    };
    let (_, rect) = ui.allocate_space(egui::vec2(side, side));
    let response = ui.interact(rect, id, egui::Sense::click());
    // The arrows walk the squares: egui does not move the keyboard with one it sees (an agent's).
    let arrows = egui::EventFilter { horizontal_arrows: true, vertical_arrows: true, ..Default::default() };
    ui.memory_mut(|m| m.set_focus_lock_filter(id, arrows));
    ui.painter().image(tex.id(), rect, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), Color32::WHITE);
    if std::mem::take(&mut ed.focus) {
        response.request_focus();
    }
    if response.clicked()
        && let Some(pos) = response.interact_pointer_pos()
        && let Some(sq) = ed.frame(rect).square_at(pos)
    {
        ed.cursor = sq;
        ed.paint(sq);
        // The keyboard goes on from the square clicked.
        response.request_focus();
    }
    let focused = response.has_focus();
    // Its ring is its cursor's, on the square (below).
    if focused {
        crate::widgets::own_ring(ui.ctx(), id);
    }
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Unknown, true, name));
    let here = crate::chess_diagram_keys::square_text(ed, ed.cursor);
    let frame = ed.frame(rect);
    // Not `id.with(n)`: egui names the board's tooltip `id.with(0)`.
    let cell_id = |sq: Square| id.with(("square", sq.index()));
    ui.ctx().accesskit_node_builder(id, |node| {
        node.set_role(egui::accesskit::Role::Grid);
        node.set_value(here);
        node.set_description(tl!("Arrow keys pick a square; a piece's letter puts it there (with Shift, Black's); Delete empties it."));
        node.set_row_count(8);
        node.set_column_count(8);
        node.set_active_descendant(cell_id(ed.cursor).accesskit_id());
    });
    // The squares, as screen readers find them, under the board.
    ui.scope_builder(egui::UiBuilder::new().accessibility_parent(id), |ui| {
        for row in 0..8u8 {
            for col in 0..8u8 {
                let Some(sq) = frame.square_of(col, row) else { continue };
                let at = frame.square_rect(sq);
                ui.interact(at, cell_id(sq), egui::Sense::hover());
                let text = crate::chess_diagram_keys::square_text(ed, sq);
                ui.ctx().accesskit_node_builder(cell_id(sq), |node| {
                    node.set_role(egui::accesskit::Role::GridCell);
                    // Where it is, for a magnifier that follows the cursor (`interact` gives none).
                    node.set_bounds(egui::accesskit::Rect { x0: at.min.x.into(), y0: at.min.y.into(), x1: at.max.x.into(), y1: at.max.y.into() });
                    node.set_label(text);
                    node.set_row_index(usize::from(row));
                    node.set_column_index(usize::from(col));
                    node.set_selected(sq == ed.cursor);
                });
            }
        }
    });
    response.on_hover_text(tl!("Click a square to put the chosen piece there; click it again to empty it."));
    let shown = |sq: Square| frame.square_rect(sq);
    // The squares the model was unsure of, outlined.
    for u in &ed.uncertain {
        ui.painter().rect_stroke(shown(u.square).shrink(1.0), 1.0, egui::Stroke::new(2.0, t.attention), egui::StrokeKind::Inside);
    }
    // The cursor, while the board has the keyboard: the focus ring is on its square.
    if focused {
        let ring = shown(ed.cursor);
        ui.painter().rect_stroke(ring.shrink(1.0), 2.0, egui::Stroke::new(3.0, t.accent), egui::StrokeKind::Inside);
        ui.painter().rect_stroke(ring.shrink(4.0), 1.0, egui::Stroke::new(1.0, Color32::WHITE), egui::StrokeKind::Inside);
    }
}

/// The editable board's accessible name: "Diagram board, page 13, diagram 1", diagram `index` (from
/// 0) of the page printed `page`.
pub(crate) fn board_name(page: &str, index: usize) -> String {
    crate::i18n::fmt(tl!("Diagram board, page {p}, diagram {n}"), &[("p", page), ("n", &index.saturating_add(1).to_string())])
}

/// The model's second readings of the squares it was unsure of, each one click away.
pub(crate) fn second_readings(ui: &mut egui::Ui, ed: &mut DiagramEditor) {
    let mut take = None;
    for (k, u) in ed.uncertain.iter().enumerate() {
        ui.horizontal(|ui| {
            let now = ed.position.placement.get(u.square).map_or_else(|| "·".to_owned(), piece_letter);
            let second = u.alternative.map_or_else(|| "·".to_owned(), piece_letter);
            ui.label(
                egui::RichText::new(format!("{}: {now} {:.0}% · {second} {:.0}%", u.square, u.confidence * 100.0, u.alternative_confidence * 100.0))
                    .small()
                    .monospace(),
            );
            // What the click does, said with the piece's name (plan A8 §2.2).
            let change = match u.alternative {
                Some(p) => crate::i18n::fmt(tl!("Change to: {piece}"), &[("piece", piece_name(p))]),
                None => tl!("Empty the square").to_owned(),
            };
            if ui.small_button(change).clicked() {
                take = Some(k);
            }
        });
    }
    if let Some(u) = take.and_then(|k| ed.uncertain.get(k).cloned()) {
        ed.position.placement.set(u.square, u.alternative);
        ed.uncertain.retain(|x| x.square != u.square);
    }
}

/// The editor: the board, the palette, the position's fields and the actions. `page` is the
/// diagram's page as printed; `queue` the number of diagrams to review (for Previous / Next);
/// `confirm`, how the main button confirms ([`crate::chess_diagram_tab::Confirm`]); `keys`, the
/// board's ([`board_view`]).
#[allow(clippy::too_many_arguments)]
pub fn editor_ui(
    ui: &mut egui::Ui,
    t: &Tokens,
    ed: &mut DiagramEditor,
    pieces: &PieceSet,
    page: &str,
    queue: usize,
    confirm: crate::chess_diagram_tab::Confirm,
    keys: Option<&crate::chess_diagram_keys::BoardKeys>,
) -> Option<EditorAction> {
    let mut action = None;
    ui.horizontal(|ui| {
        let title = crate::i18n::fmt(tl!("Diagram {n}"), &[("n", &(ed.index + 1).to_string())]);
        ui.label(egui::RichText::new(crate::i18n::fmt(tl!("Edit {d}, page {p}"), &[("d", &title), ("p", page)])).strong());
        if crate::icons::button(ui, "x", 22.0, false, tl!("Close the editor")).clicked() {
            action = Some(EditorAction::Close);
        }
    });
    // The board, and the palette beside it: the pieces as the board draws them, and the eraser.
    // In a narrow panel the board gets smaller (to `MIN_BOARD_PT`) to keep the palette there.
    let sprites = palette_sprites(ui, ed, pieces);
    ui.horizontal_top(|ui| {
        let side = (ui.available_width() - PALETTE_COLUMN - ui.spacing().item_spacing.x).clamp(MIN_BOARD_PT, BOARD_PT);
        board_view(ui, t, ed, pieces, side, false, &board_name(page, ed.index), keys);
        ui.vertical(|ui| palette(ui, sprites.as_ref(), &mut ed.brush, true));
    });
    // Confirm and whether the position is legal, right under the board, in sight without
    // scrolling at 1366 x 768: as the Diagram tab's footer, since this editor is also Read
    // mode's, which has no Diagram tab (plan A9-I15, finding R4-01).
    ui.horizontal_wrapped(|ui| {
        if let Some(a) = crate::chess_diagram_tab::confirm_button(ui, confirm) {
            action = Some(a);
        }
        let illegal = ed.illegal_text();
        let colour = if illegal.is_none() { t.success_text } else { t.danger_text };
        let status = illegal.unwrap_or_else(|| tl!("Legal position").to_string());
        ui.add(egui::Label::new(egui::RichText::new(status).small().color(colour)).wrap());
    });
    // Move number, side to move, castling, view. The side to move has a row of its own, so its
    // label and its two choices stay together when the panel is narrow.
    ui.horizontal_wrapped(|ui| {
        let named = ui.label(tl!("Move number:"));
        ui.add(egui::DragValue::new(&mut ed.position.fullmove_number).range(1..=MAX_MOVE_NUMBER).speed(0.2))
            .labelled_by(named.id)
            .on_hover_text(tl!("The move the diagram stands at: 35 with Black to move is 35…"));
    });
    ui.horizontal_wrapped(|ui| {
        crate::widgets::radio_group(ui, tl!("To move"));
        let mut side = ed.position.side_to_move.unwrap_or(Color::White);
        ui.label(tl!("To move:"));
        crate::widgets::radio_value(ui, &mut side, Color::White, tl!("White"));
        crate::widgets::radio_value(ui, &mut side, Color::Black, tl_ctx!("chess side", "Black"));
        ed.position.side_to_move = Some(side);
    });
    ui.horizontal_wrapped(|ui| {
        let c: &mut Castling = &mut ed.position.castling;
        castling_fields(ui, c);
        // A right the pieces do not allow is taken off again, as in the set-up (plan A8, P3b1).
        *c = c.fitted(&ed.position.placement);
        if ui.small_button(tl!("Flip board")).clicked() {
            ed.flipped = !ed.flipped;
        }
        if ed.original.is_some() && ui.small_button(tl!("Restore the automatic reading")).clicked() {
            ed.reset();
        }
    });
    let fen = ed.fen();
    // The one rule decides both lichess actions, and the address (plan A9-G9).
    let link = ed.lichess_link();
    ui.add(egui::Label::new(egui::RichText::new(&fen).monospace().small()).wrap());
    second_readings(ui, ed);
    ui.add_space(4.0);
    ui.horizontal_wrapped(|ui| {
        if ui
            .button(tl!("Redraw in the PDF…"))
            .on_hover_text(tl!("Draw this position over the original diagram in the PDF (one undo step)."))
            .clicked()
        {
            action = Some(EditorAction::Redraw);
        }
        if ui
            .add_enabled(link.is_ok(), egui::Button::new(tl!("Add lichess link")))
            .on_hover_text(tl!("Put a link to this position on lichess under the diagram."))
            .clicked()
        {
            action = Some(EditorAction::Link);
        }
        if ui.small_button(tl!("Copy FEN")).on_hover_text(tl!("Position code other chess programs accept.")).clicked() {
            action = Some(EditorAction::CopyFen(fen.clone()));
        }
        if let Ok(url) = &link
            && ui.small_button(tl!("Open in lichess")).on_hover_text(url).clicked()
        {
            action = Some(EditorAction::OpenLichess(url.clone()));
        }
        if ui.small_button(tl!("Open on the board")).clicked() {
            action = Some(EditorAction::OpenBoard);
        }
    });
    ui.horizontal_wrapped(|ui| {
        ui.add_enabled_ui(queue > 0, |ui| {
            if ui.small_button(tl!("◀ Previous to review")).clicked() {
                action = Some(EditorAction::Previous);
            }
            if ui.small_button(tl!("Next to review ▶")).clicked() {
                action = Some(EditorAction::Next);
            }
        });
        let left = egui::RichText::new(crate::i18n::fmt(tl!("{n} to review"), &[("n", &queue.to_string())])).small().color(t.text_muted);
        ui.add(egui::Label::new(left).wrap_mode(egui::TextWrapMode::Extend));
    });
    action
}

/// Whether a diagram belongs in the review queue: not read, not readable, or read without
/// passing the gate (repaired readings never pass).
pub fn needs_review(reading: Option<&BoardReading>) -> bool {
    !reading.is_some_and(BoardReading::accepted)
}

/// The piece set diagrams, exports and the editor draw with (the choice in Preferences), found
/// once; why the chosen set could not be used goes to `error`.
pub fn piece_set(slot: &mut Option<Arc<PieceSet>>, choice: &PieceChoice, error: &mut Option<String>) -> Arc<PieceSet> {
    found(slot, choice, Role::Diagrams, error)
}

/// The piece set the analysis board draws with (the choice in Preferences), found once.
pub fn board_piece_set(slot: &mut Option<Arc<PieceSet>>, choice: &PieceChoice, error: &mut Option<String>) -> Arc<PieceSet> {
    found(slot, choice, Role::Board, error)
}

fn found(slot: &mut Option<Arc<PieceSet>>, choice: &PieceChoice, role: Role, error: &mut Option<String>) -> Arc<PieceSet> {
    slot.get_or_insert_with(|| {
        let (set, _, why) = resolve(choice, role, pdfcraft_platform::app_dirs::AppDirs::current().install());
        *error = why.map(|e| e.to_string());
        Arc::new(set)
    })
    .clone()
}

/// How many times a piece choice has changed: every picture of pieces keeps the count it was
/// drawn at and is drawn again when it differs.
static PIECES_GENERATION: AtomicU64 = AtomicU64::new(0);

/// The pieces changed: pictures drawn with the old ones are stale.
pub(crate) fn pieces_changed() {
    PIECES_GENERATION.fetch_add(1, Ordering::Relaxed);
}

/// The count pictures of pieces are drawn at.
pub(crate) fn pieces_generation() -> u64 {
    PIECES_GENERATION.load(Ordering::Relaxed)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Plan A9-I6b: the editor's Undo is the board's kind of history ([`History`]) with the
    /// editor's rules kept: at most 200 changes (the oldest go), a change after an undo drops
    /// what was undone, and so does one more change of the move number that goes on the step
    /// before it, which becomes as new as that change.
    #[test]
    fn the_editor_keeps_two_hundred_changes_and_a_change_drops_the_redo() {
        let mut ed = DiagramEditor::new(DocId(1), 0, 0, None);
        ed.track();
        for n in 1..=250 {
            ed.position.halfmove_clock = n;
            ed.track();
        }
        let mut undone = 0;
        while ed.can_undo() {
            ed.undo();
            undone += 1;
        }
        assert_eq!((undone, ed.position.halfmove_clock), (200, 50), "the 200 newest changes are kept");
        let mut redone = 0;
        while ed.can_redo() {
            ed.redo();
            redone += 1;
        }
        assert_eq!((redone, ed.position.halfmove_clock), (200, 250));
        ed.undo();
        assert!(ed.can_redo());
        ed.position.halfmove_clock = 0;
        ed.track();
        assert!(!ed.can_redo(), "a change after an undo drops what was undone");

        let mut ed = DiagramEditor::new(DocId(1), 0, 0, None);
        ed.track();
        ed.position.fullmove_number = 2;
        ed.track();
        ed.put(Square::H1, Some(Piece { color: Color::White, kind: PieceKind::King }));
        ed.track();
        ed.undo();
        assert!(ed.can_redo());
        let before = ed.seq(true);
        ed.position.fullmove_number = 3;
        ed.track();
        assert!(!ed.can_redo(), "the move number's step goes on, and drops what was undone");
        assert!(ed.seq(true) > before, "as new as its last change");
        ed.undo();
        assert_eq!(ed.position.fullmove_number, 1);
        assert!(!ed.can_undo(), "the move number's changes were one step");
    }
}
