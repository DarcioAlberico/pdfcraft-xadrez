//! Chess ▸ Undo: the chess board's game history, and which history Undo goes to.
//!
//! Every change to the board's game (a move played, moves deleted, a line promoted, a glyph, a
//! comment, a drawing on the board, the game's details, a position or a PGN loaded) is one step. A step keeps the whole
//! board as it was before it ([`Snapshot`]: the game with its move shown, the illegal position
//! shown in its place, where it came from and the board's side), so undoing it puts that back
//! exactly. Typing in a comment or a detail field is one step per editing session of the field,
//! not one per key. Walking the moves is not a change and is never undone.
//!
//! The history is capped twice: at [`MAX_STEPS`] steps and at [`MAX_BYTES`] of estimated memory
//! ([`Snapshot::bytes`]); the oldest steps go first. The same [`History`] keeps the document's
//! corrections (`chess_fixes`) and the diagram editor's positions (`chess_editor`, plan A9-I6b).
//!
//! **Which history Undo goes to** (D12, the scope of the last action): a click in the chess
//! panels or a change to the game puts Undo and Redo on the game; a click on the page or in
//! another panel, or a change to the document, puts them back on the document. Since plan
//! A9-I18 the keyboard focus decides first: on a chess board's surface it puts them on the game,
//! anywhere else on the document. See [`ChessState::in_scope`].

use std::collections::VecDeque;
use std::sync::atomic::{AtomicU64, Ordering};

use pdfcraft_engine::chess::pdfcraft_chess::fen::Position;
use pdfcraft_engine::chess::pdfcraft_chess::game::Token;

use crate::chess_board_ui::{BoardContent, Source};
use crate::chess_ui::ChessState;

/// Most steps kept (undo and redo together).
pub(crate) const MAX_STEPS: usize = 200;

/// Most memory the steps may take, as [`Estimate::bytes`] counts it (undo and redo together).
pub(crate) const MAX_BYTES: usize = 64 << 20;

/// Most chess surfaces kept from one pass (there are five kinds; a few windows' worth more).
const MAX_SURFACES: usize = 16;

/// Bytes a move of a game takes in memory, besides its text: its board (bitboards and state,
/// about 100 bytes), the node's links, glyph and comment fields and its place on the page. A
/// little more than a 64-bit build's `Node`, so the estimate errs high.
const NODE_BYTES: usize = 384;

/// What a step did, as Undo and Redo name it ("Undo Play Nd5").
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ChessEdit {
    /// A move played on the board (its SAN).
    Play(String),
    /// A line the engine suggested, played from the move shown.
    EngineLine,
    /// The moves after a move, or a move and what follows it, deleted.
    DeleteMoves,
    /// A variation made the main line.
    MakeMainLine,
    /// A variation promoted one level (it continues its move; the old line is its first variation).
    PromoteOne,
    /// A line demoted: its first variation continues its move instead.
    Demote,
    /// A variation deleted, with the moves after it.
    DeleteVariation,
    /// A variation moved one place among the others at its fork (T15).
    MoveVariation,
    /// A null move played: the side to move passes, to show the other side's threat (T15).
    NullMove,
    /// A move marked for a diagram, or the mark taken off (T15).
    Diagram,
    /// A glyph put on or taken off a move (as it is shown).
    Glyph(String),
    /// A move's comment typed in.
    Comment,
    /// The comment before a move typed in.
    CommentBefore,
    /// Every glyph taken off a move (typed `0`).
    ClearGlyphs,
    /// A square coloured or an arrow drawn on the position shown, or taken off (U7).
    Draw,
    /// Every drawing taken off the position shown (U7).
    ClearDrawings,
    /// The game's details (its PGN tags) typed in.
    GameDetails,
    /// The number of the move the game starts at, corrected.
    MoveNumber,
    /// A FEN typed in the FEN field.
    LoadFen,
    /// The PGN field read into the board; as a step of the list of games, the games of a PGN
    /// (Open PGN…, or the PGN field's games after its first) added to it.
    LoadPgn,
    /// A diagram of the document put on the board; as a step of the list of games, a diagram
    /// opened on the board as a new game (double-click, Open on the board).
    LoadDiagram,
    /// A position set up on the study board; also each change of the diagram editor's position
    /// (`chess_editor`, plan A9-I6b), whose steps are never named on screen.
    SetUp,
    /// Back to the standard start position.
    StandardStart,
    /// Text from the page or the clipboard captured into the game (T7a).
    Capture(crate::chess_capture::Captured),
    /// A game deleted from the document's list of games (a step of the list, wave 10 U2).
    DeleteGame,
    /// A game moved in the document's list of games (a step of the list).
    MoveGame,
    /// A blank game added to the list of games (a step of the list).
    NewGame,
    /// A copy of a game put after it in the list (a step of the list).
    DuplicateGame,
    /// A game started at a move's position, or at a position set up (a step of the list).
    NewGameFromHere,
    /// A game of the trash (deleted moves kept) opened as a new game (a step of the list).
    RestoreGame,
    /// A game of the book, read in the Text tab, opened on the board as a new game (a step of the
    /// list).
    OpenBookGame,
    /// A diagram's position kept as its correction (Confirm in the Diagram tab, or Confirm
    /// correction asked about a draft): a step of the document's corrections (plan A9-G10).
    ConfirmCorrection,
    /// A diagram's correction forgotten (a step of the document's corrections).
    ForgetCorrection,
    /// The diagrams of a page read with confidence kept as checked (a step of the document's
    /// corrections).
    CheckPage,
}

impl ChessEdit {
    /// The step's name in the current language, as it reads after "Undo" and "Redo".
    pub fn text(&self) -> String {
        match self {
            ChessEdit::Play(san) => crate::i18n::fmt(tl!("Play {san}"), &[("san", san)]),
            ChessEdit::EngineLine => tl!("Play the engine's line").to_string(),
            ChessEdit::DeleteMoves => tl!("Delete moves").to_string(),
            ChessEdit::MakeMainLine => tl!("Make main line").to_string(),
            ChessEdit::PromoteOne => tl!("Promote a variation").to_string(),
            ChessEdit::Demote => tl!("Demote a line").to_string(),
            ChessEdit::DeleteVariation => tl!("Delete a variation").to_string(),
            ChessEdit::MoveVariation => tl!("Move a variation").to_string(),
            ChessEdit::NullMove => tl!("Play a null move").to_string(),
            ChessEdit::Diagram => tl!("Diagram mark").to_string(),
            ChessEdit::Glyph(glyph) => crate::i18n::fmt(tl!("Glyph {glyph}"), &[("glyph", glyph)]),
            ChessEdit::Comment => tl!("Edit move comment").to_string(),
            ChessEdit::CommentBefore => tl!("Edit the comment before a move").to_string(),
            ChessEdit::ClearGlyphs => tl!("Clear glyphs").to_string(),
            ChessEdit::Draw => tl!("Draw on the board").to_string(),
            // The button says it as a command; as a step it is named like the others.
            ChessEdit::ClearDrawings => tl_ctx!("chess undo step", "Clear drawings").to_string(),
            ChessEdit::GameDetails => tl!("Edit game details").to_string(),
            ChessEdit::MoveNumber => tl!("Change the move number").to_string(),
            ChessEdit::LoadFen => tl!("Load the FEN").to_string(),
            ChessEdit::LoadPgn => tl!("Load the PGN").to_string(),
            ChessEdit::LoadDiagram => tl!("Load the diagram").to_string(),
            ChessEdit::SetUp => tl!("Position set-up").to_string(),
            ChessEdit::StandardStart => tl!("Reset to the start position").to_string(),
            ChessEdit::Capture(kind) => kind.text().to_string(),
            ChessEdit::DeleteGame => tl!("Delete game").to_string(),
            ChessEdit::MoveGame => tl!("Move game").to_string(),
            ChessEdit::NewGame => tl!("New game").to_string(),
            ChessEdit::DuplicateGame => tl!("Duplicate game").to_string(),
            ChessEdit::NewGameFromHere => tl!("New game from this position").to_string(),
            ChessEdit::RestoreGame => tl!("Open as a new game").to_string(),
            ChessEdit::OpenBookGame => tl!("Open this game on the board").to_string(),
            ChessEdit::ConfirmCorrection => tl!("Confirm correction").to_string(),
            ChessEdit::ForgetCorrection => tl!("Forget the correction").to_string(),
            ChessEdit::CheckPage => tl!("Mark the page as checked").to_string(),
        }
    }

    /// Whether the step puts a new game in place of the old one. Such a step counts even when the
    /// new game's revision happens to equal the old one's.
    pub(crate) fn replaces_game(&self) -> bool {
        matches!(self, ChessEdit::LoadFen | ChessEdit::LoadPgn | ChessEdit::LoadDiagram | ChessEdit::SetUp | ChessEdit::StandardStart)
    }

    /// Whether the step also chose the board's side (loading a position does): only then does
    /// undoing it turn the board back. Flipping the board by hand is not a step of its own, and
    /// undoing a move must not undo it.
    pub(crate) fn sets_side(&self) -> bool {
        matches!(self, ChessEdit::LoadFen | ChessEdit::LoadDiagram | ChessEdit::SetUp)
    }
}

/// "Undo Play Nd5" (`undo`) or "Redo Play Nd5", in the current language: the same composition as
/// the document's history labels (`i18n::command_label`), the verb before the step's name.
pub fn command_text(undo: bool, edit: &ChessEdit) -> String {
    let verb = if undo { tl!("Undo") } else { tl!("Redo") };
    format!("{verb} {}", edit.text())
}

/// How much memory a kept state takes, as the caps count it.
pub(crate) trait Estimate {
    fn bytes(&self) -> usize;
}

/// The board as a step found it.
#[derive(Clone)]
pub(crate) struct Snapshot {
    /// The game, or the illegal position in its place.
    pub content: BoardContent,
    pub source: Option<Source>,
    pub flipped: bool,
}

impl Estimate for Snapshot {
    /// The game's PGN text (its moves, comments and tags, which the game keeps as strings) plus
    /// [`NODE_BYTES`] for each move, variations included, and one for the start. Counting the PGN
    /// text costs a pass over the game, once per step.
    fn bytes(&self) -> usize {
        let game = self.content.game();
        let moves = game.tokens().iter().filter(|t| matches!(t, Token::Move { .. })).count();
        let text = game.pgn().len().saturating_add(self.content.illegal_fen().map_or(0, str::len));
        moves.saturating_add(1).saturating_mul(NODE_BYTES).saturating_add(text)
    }
}

/// A position of the diagram editor (plan A9-I6b): its own size, which holds the 64 squares, the
/// side to move, castling, en passant and the move numbers inline.
impl Estimate for Position {
    fn bytes(&self) -> usize {
        std::mem::size_of::<Position>()
    }
}

/// A number for a step put on either side of a history, larger than any before it in the process:
/// when Undo has a step of the game shown and one of the document's list of games, it takes the
/// newer ([`crate::chess_collection`]).
pub(crate) fn next_seq() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

/// One step: what it did, the state on the far side of it (before it on the undo side, after it
/// on the redo side), and when it was put on its side ([`next_seq`]).
struct Step<S> {
    edit: ChessEdit,
    state: S,
    bytes: usize,
    seq: u64,
}

impl<S: Estimate> Step<S> {
    fn new(edit: ChessEdit, state: S) -> Step<S> {
        let bytes = state.bytes();
        Step { edit, state, bytes, seq: next_seq() }
    }
}

/// The steps that can be undone (oldest first) and redone (next one last).
pub(crate) struct History<S> {
    past: VecDeque<Step<S>>,
    future: Vec<Step<S>>,
    /// The bytes of every step kept, undo and redo.
    bytes: usize,
    /// The newest game revision seen: a game put back gets a newer one, so a revision never
    /// names two different games (the FEN and PGN fields refresh on it).
    max_revision: u64,
    /// Steps recorded so far, so the app can tell the game was changed.
    edits: u64,
}

impl<S> Default for History<S> {
    fn default() -> History<S> {
        History { past: VecDeque::new(), future: Vec::new(), bytes: 0, max_revision: 0, edits: 0 }
    }
}

/// The board's history.
pub(crate) type GameHistory = History<Snapshot>;

impl<S: Estimate> History<S> {
    /// Keep `before`, the state before a change named `edit`. Whatever could be redone goes.
    pub(crate) fn record(&mut self, edit: ChessEdit, before: S) {
        self.future.clear();
        let step = Step::new(edit, before);
        self.bytes = self.past.iter().map(|s| s.bytes).fold(step.bytes, usize::saturating_add);
        self.past.push_back(step);
        self.edits = self.edits.wrapping_add(1);
        self.fit();
    }

    /// The last step goes on (one more change of the same run, as the diagram editor's move
    /// number while it is dragged): it is as new as now ([`next_seq`]) and, as a new step would,
    /// drops whatever could be redone. Nothing when there is no step to undo.
    pub(crate) fn extend_last(&mut self) {
        let Some(last) = self.past.back_mut() else { return };
        last.seq = next_seq();
        self.future.clear();
        self.bytes = self.past.iter().map(|s| s.bytes).fold(0, usize::saturating_add);
    }

    /// Step back: `current` goes to the redo side and the state before the last step comes back,
    /// with that step's name. `None` (and `current` dropped) when there is nothing to undo.
    pub(crate) fn undo(&mut self, current: S) -> Option<(ChessEdit, S)> {
        let step = self.past.pop_back()?;
        self.bytes = self.bytes.saturating_sub(step.bytes);
        let back = Step::new(step.edit.clone(), current);
        self.bytes = self.bytes.saturating_add(back.bytes);
        self.future.push(back);
        self.fit();
        Some((step.edit, step.state))
    }

    /// Step forward again: the mirror of [`Self::undo`].
    pub(crate) fn redo(&mut self, current: S) -> Option<(ChessEdit, S)> {
        let step = self.future.pop()?;
        self.bytes = self.bytes.saturating_sub(step.bytes);
        let back = Step::new(step.edit.clone(), current);
        self.bytes = self.bytes.saturating_add(back.bytes);
        self.past.push_back(back);
        self.fit();
        Some((step.edit, step.state))
    }

    /// Drop the oldest steps until both caps hold. Redo steps go only when no undo step is left
    /// to drop (the farthest redo first), so the next Undo and Redo always stay.
    fn fit(&mut self) {
        while self.past.len().saturating_add(self.future.len()) > MAX_STEPS || self.bytes > MAX_BYTES {
            let dropped = match self.past.pop_front() {
                Some(step) => step,
                None if !self.future.is_empty() => self.future.remove(0),
                None => break,
            };
            self.bytes = self.bytes.saturating_sub(dropped.bytes);
        }
    }
}

impl<S> History<S> {
    /// What Undo would undo.
    pub(crate) fn undo_edit(&self) -> Option<&ChessEdit> {
        self.past.back().map(|s| &s.edit)
    }

    /// The state Undo (`undo`) or Redo would bring back, without taking the step: for a history
    /// whose step is kept elsewhere first, and taken only once that worked (plan A9-G10).
    pub(crate) fn peek(&self, undo: bool) -> Option<&S> {
        if undo { self.past.back() } else { self.future.last() }.map(|s| &s.state)
    }

    /// What Redo would redo.
    pub(crate) fn redo_edit(&self) -> Option<&ChessEdit> {
        self.future.last().map(|s| &s.edit)
    }

    /// When the step Undo (`undo`) or Redo would take was put on its side ([`next_seq`]).
    pub(crate) fn seq(&self, undo: bool) -> Option<u64> {
        if undo { self.past.back().map(|s| s.seq) } else { self.future.last().map(|s| s.seq) }
    }

    /// The memory every step kept takes, as the caps count it.
    pub(crate) fn bytes(&self) -> usize {
        self.bytes
    }

    /// Note a game revision shown.
    pub(crate) fn see(&mut self, revision: u64) {
        self.max_revision = self.max_revision.max(revision);
    }

    /// The newest game revision seen.
    pub(crate) fn max_revision(&self) -> u64 {
        self.max_revision
    }

    /// How many steps were recorded so far (wrapping).
    pub(crate) fn edits(&self) -> u64 {
        self.edits
    }

    #[cfg(test)]
    fn lens(&self) -> (usize, usize) {
        (self.past.len(), self.future.len())
    }
}

impl ChessState {
    /// Whether Undo and Redo, and the chess keys, go to the chess game: the keyboard focus is on
    /// one of the chess board's surfaces, or the last action was a click there or a change to the
    /// game (counted by the game's history) and the focus has not gone elsewhere since; not a
    /// click on the page or in another panel, nor a change to the document (plan A9-I18).
    ///
    /// The changes counted are the game shown's: showing another game (another document's, or
    /// another of the list) is not a change to it. Before the scope was ever settled, any change
    /// counts.
    pub fn in_scope(&self) -> bool {
        let (game, edits) = self.games.scope_stamp();
        let (settled_game, settled_edits) = self.scope_edits;
        !self.focus_out && (self.scope || ((game == settled_game || settled_game == 0) && edits != settled_edits))
    }

    /// `ui`'s area, as far as it shows, is one of the chess board's surfaces this pass: the Board
    /// panel, the Move list, the Chess panel, the chess window or the glyph palette. A widget
    /// there with the keyboard focus puts the scope on ([`ChessState::settle_focus`]).
    pub(crate) fn mark_surface(&mut self, ui: &egui::Ui) {
        if self.surfaces.len() < MAX_SURFACES {
            self.surfaces.push((ui.ctx().viewport_id(), ui.layer_id(), ui.max_rect().intersect(ui.clip_rect())));
        }
    }

    /// The end of the main window's pass (plan A9-I18): the scope follows the keyboard focus. A
    /// widget of a chess board's surface with the focus puts the scope on, and keeps it on once
    /// the focus goes, as a click there does; a widget anywhere else (`chrome`: one of the docking
    /// workspace's own, a divider or a tab) takes it off, so Tab out of the panel gives the keys
    /// back; with no focus the last click decides. The focus in a popup, a menu or a dialog over
    /// the window changes nothing: they come and go over whatever had it.
    ///
    /// Nothing is looked at unless `look` (a frame without a pointer press or release: see
    /// `PdfCraftApp::settle_chess_focus`); the surfaces are forgotten either way.
    pub(crate) fn settle_focus(&mut self, ctx: &egui::Context, look: bool, chrome: bool) {
        let surfaces = std::mem::take(&mut self.surfaces);
        let focused = ctx.memory(|m| m.focused());
        let moved = self.focus.settled(focused);
        let pressed = ctx.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Key { pressed: true, .. })) || i.pointer.any_pressed());
        self.document_last = self.document_last.settled(pressed);
        if !look {
            return;
        }
        self.focus.moved = false;
        let Some(widget) = focused.and_then(|id| ctx.read_response(id)) else {
            self.focus_out = false;
            return;
        };
        // The chess window's own surfaces are in another viewport, whose layers may have the same ids.
        let (viewport, at) = (ctx.viewport_id(), widget.rect.center());
        let inside = !chrome && surfaces.iter().any(|(v, layer, rect)| *v == viewport && *layer == widget.layer_id && rect.contains(at));
        if inside {
            self.focus_out = false;
            if !self.scope && self.document_last == DocumentLast::No {
                self.enter_scope();
                self.focus.scope_entered = false;
            }
        } else if moved && (chrome || widget.layer_id.order < egui::Order::Foreground) {
            if !self.focus_out {
                self.leave_scope();
            }
            self.focus_out = true;
        }
    }

    /// [`Self::settle_focus`] of a pass with a dialog or the command search over the window: the
    /// keyboard is theirs, and where it goes back to when they close is not a move of the user's.
    pub(crate) fn settle_covered(&mut self, ctx: &egui::Context) {
        self.surfaces.clear();
        self.focus = FocusSeen { covered: true, id: ctx.memory(|m| m.focused()), ..FocusSeen::default() };
    }

    /// Undo and Redo go to the chess game.
    pub(crate) fn enter_scope(&mut self) {
        self.scope = true;
        self.scope_edits = self.games.scope_stamp();
        self.fix_scope = false;
        self.focus_out = false;
        self.focus.scope_entered = true;
    }

    /// Undo and Redo go to the document again, unless the last action was a correction kept or
    /// forgotten ([`ChessState::fix_scope`]): a click in the Diagram tab, or the keyboard focus
    /// there, keeps them on the corrections (plan A9-G10).
    pub(crate) fn leave_scope(&mut self) {
        self.scope = false;
        self.scope_edits = self.games.scope_stamp();
    }

    /// Undo and Redo go to the document, whatever was done last in chess: a click on the page, a
    /// change to the document, the keyboard taken to the page (plan A9-G10).
    pub(crate) fn leave_for_document(&mut self) {
        self.leave_scope();
        self.fix_scope = false;
    }

    /// Where Undo (`undo`) or Redo goes (D12, plan A9-G10): to the shown document's corrections
    /// when the last action was one kept or forgotten (or one of theirs undone or redone) and no
    /// change to the chess game came after it; to the chess game in its scope ([`Self::in_scope`]);
    /// else to the document. With the corrections in scope and nothing of theirs left to take, it
    /// is off rather than reaching for the document's history, as the chess scope is.
    pub(crate) fn undo_target(&self, undo: bool) -> UndoTarget {
        let game = self.in_scope();
        if self.fix_scope {
            let fix = self.shown.and_then(|id| self.docs.get(&id)).and_then(|d| d.fixes.seq(undo));
            let chess = if game { self.games.step_seq(undo) } else { None };
            if !game || (fix.is_some() && fix > chess) {
                return UndoTarget::Corrections;
            }
        }
        if game { UndoTarget::Game } else { UndoTarget::Document }
    }

    /// What Undo (`undo`) or Redo would take back of the shown document's corrections.
    pub(crate) fn fix_edit(&self, undo: bool) -> Option<ChessEdit> {
        let fixes = &self.docs.get(&self.shown?)?.fixes;
        if undo { fixes.undo_edit() } else { fixes.redo_edit() }.cloned()
    }
}

/// The keyboard focus as the scope follows it ([`ChessState::settle_focus`]): only a focus the user
/// moved after the scope was put on takes it off. The page takes the keyboard on the click that
/// opens a diagram or a move from it, and that focus does not take back the scope the opening put on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct FocusSeen {
    /// The widget with the focus at the last pass's end.
    id: Option<egui::Id>,
    /// The focus moved since the scope was last settled by it.
    moved: bool,
    /// The scope was put on in this pass.
    scope_entered: bool,
    /// A dialog or the command search was over the window in the last pass.
    covered: bool,
}

impl FocusSeen {
    /// The focus at a pass's end is `now`: whether it moved with the scope still to settle.
    fn settled(&mut self, now: Option<egui::Id>) -> bool {
        let moved = std::mem::replace(&mut self.id, now) != now;
        let covered = std::mem::take(&mut self.covered);
        if std::mem::take(&mut self.scope_entered) || covered {
            self.moved = false;
        } else {
            self.moved |= moved;
        }
        self.moved
    }
}

/// Whether the last action was a change to the document ([`ChessState::document_last`]).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum DocumentLast {
    #[default]
    No,
    /// Changed in this pass: the key or the click of this pass made the change.
    Now,
    /// Changed in a pass before, with nothing pressed since.
    Before,
}

impl DocumentLast {
    /// At a pass's end, in which something was `pressed` or not.
    fn settled(self, pressed: bool) -> Self {
        match self {
            Self::Now => Self::Before,
            Self::Before if !pressed => Self::Before,
            _ => Self::No,
        }
    }
}

/// Where Undo and Redo go ([`ChessState::undo_target`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum UndoTarget {
    /// The document's corrections (plan A9-G10).
    Corrections,
    /// The chess game shown, or its list of games (D12).
    Game,
    /// The document.
    Document,
}

/// Whether a pointer button went down this frame inside `ui`'s area, on `ui`'s own layer (not on
/// a menu or a window over it).
pub(crate) fn pressed_in(ui: &egui::Ui) -> bool {
    let area = ui.max_rect().intersect(ui.clip_rect());
    let Some(at) = ui.input(|i| if i.pointer.any_pressed() { i.pointer.interact_pos() } else { None }) else { return false };
    area.contains(at) && ui.ctx().layer_id_at(at) == Some(ui.layer_id())
}

#[cfg(test)]
mod tests {
    use super::*;
    use pdfcraft_engine::chess::pdfcraft_chess::game::Game;

    /// A state that only says how big it is.
    #[derive(Debug, PartialEq)]
    struct Weighed(usize);

    impl Estimate for Weighed {
        fn bytes(&self) -> usize {
            self.0
        }
    }

    #[test]
    fn undo_and_redo_swap_states_and_keep_their_names() {
        let mut h = History::default();
        h.record(ChessEdit::Play("e4".into()), Weighed(1));
        h.record(ChessEdit::Comment, Weighed(2));
        assert_eq!(h.undo_edit(), Some(&ChessEdit::Comment));
        assert_eq!(h.undo(Weighed(3)), Some((ChessEdit::Comment, Weighed(2))));
        assert_eq!(h.redo_edit(), Some(&ChessEdit::Comment));
        assert_eq!(h.undo_edit(), Some(&ChessEdit::Play("e4".into())));
        assert_eq!(h.redo(Weighed(2)), Some((ChessEdit::Comment, Weighed(3))));
        assert_eq!(h.redo(Weighed(9)), None);
        // A new step drops what could be redone.
        assert_eq!(h.undo(Weighed(3)).map(|(e, _)| e), Some(ChessEdit::Comment));
        h.record(ChessEdit::DeleteMoves, Weighed(2));
        assert_eq!(h.redo_edit(), None);
        assert_eq!(h.lens(), (2, 0));
        assert_eq!(h.edits(), 3);
        let mut empty: History<Weighed> = History::default();
        assert_eq!(empty.undo(Weighed(0)), None);
        assert_eq!(empty.redo(Weighed(0)), None);
    }

    #[test]
    fn at_most_two_hundred_steps_the_oldest_dropped() {
        let mut h = History::default();
        for i in 0..250 {
            h.record(ChessEdit::Play(format!("m{i}")), Weighed(i));
        }
        assert_eq!(h.lens(), (MAX_STEPS, 0));
        // The newest are kept: undoing all of them ends at the 51st state.
        let mut last = None;
        while let Some((_, s)) = h.undo(Weighed(0)) {
            last = Some(s);
        }
        assert_eq!(last, Some(Weighed(50)));
        // Undo and redo together stay within the cap.
        assert_eq!(h.lens(), (0, MAX_STEPS));
    }

    #[test]
    fn the_byte_cap_drops_the_oldest() {
        let mut h = History::default();
        let big = MAX_BYTES / 4;
        for i in 0..4 {
            h.record(ChessEdit::Play(format!("m{i}")), Weighed(big));
        }
        assert_eq!(h.lens(), (4, 0), "exactly at the cap: all kept");
        h.record(ChessEdit::Comment, Weighed(1));
        assert_eq!(h.lens(), (4, 0), "one more byte drops the oldest");
        assert!(h.bytes <= MAX_BYTES);
        // The oldest went: the first undo state left is m1's.
        let names: Vec<_> = std::iter::from_fn(|| h.undo(Weighed(0)).map(|(e, _)| e)).collect();
        assert_eq!(names.last(), Some(&ChessEdit::Play("m1".into())));
        // A step bigger than the cap on its own does not stay, and goes too (after the older ones).
        let mut h = History::default();
        h.record(ChessEdit::Comment, Weighed(10));
        h.record(ChessEdit::Comment, Weighed(usize::MAX));
        assert_eq!(h.lens(), (0, 0));
        assert_eq!(h.bytes, 0);
    }

    #[test]
    fn a_games_estimate_grows_with_its_moves_and_text() {
        let mut game = Game::standard();
        let snap = |game: &Game| Snapshot { content: BoardContent::Game(game.clone()), source: None, flipped: false };
        let empty = snap(&game).bytes();
        assert!(empty >= NODE_BYTES);
        for mv in ["e2e4", "e7e5", "g1f3"] {
            game.play_uci(mv).unwrap();
        }
        let three = snap(&game).bytes();
        assert!(three >= empty + 3 * NODE_BYTES, "{three} vs {empty}");
        game.set_comment(game.current(), &"x".repeat(1000)).unwrap();
        assert!(snap(&game).bytes() >= three + 1000);
    }
}
