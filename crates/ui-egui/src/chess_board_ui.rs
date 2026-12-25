//! Chess ▸ Board: an analysis board in its own panel, beside the Inspector.
//!
//! A diagram goes onto it from the page (double-click the diagram), or from Open on the board in
//! the Chess diagrams panel and its editor, which bring this panel forward. Moves are
//! played by clicking a piece and then where it goes, or by dragging it there; the arrows (or
//! the arrow keys, once the panel was clicked: see `chess_tools`) walk the game back and forth.
//! A move made at an earlier point starts a variation. The notation under the board takes the
//! panel's height left (spec §4.1) and shows each variation on a row of its own, indented by its
//! depth, with the comments and annotation glyphs; a move's menu has the rail's structure tools
//! (promote, demote, delete a variation, cut) and deletes the move. The move shown takes glyphs
//! (from the rail, or typed) and comments after and before it (`chess_annotate`), and the game
//! its details (the PGN tags). The position is also a FEN field and
//! the game a PGN field: both can be copied, or edited and loaded back; the two and the details
//! are sections, closed until opened. The right button draws on the board, as on lichess: a
//! click circles a square and a drag draws an arrow (Shift red, Alt blue, Ctrl yellow, green
//! otherwise). The drawings belong to the move shown (U7): they are the game's, each one an undo
//! step, and go into its PGN as `[%csl]`/`[%cal]` commands in the move's comment
//! (`pdfcraft_chess::game::Drawing`). A left click no longer clears them, since that would take
//! a book's drawings off as soon as a piece is moved; the Analysis section's Clear drawings does.
//! An illegal position, which has no game, keeps its drawings beside it, by its FEN.
//!
//! It is the study board too (T5c, D11 b): `chess_study_ui` adds position set-up (a rail tool),
//! engine analysis with an evaluation bar beside the board, and the material, in an Analysis
//! section under the board.
//!
//! The rules are `pdfcraft_chess::game` (L0); this file only shows them. A diagram read from a
//! book can be illegal (a misread square): it is shown as it is, and no move can be played on it
//! until it is corrected in the diagram editor.

use std::collections::{HashMap, HashSet};

use egui::{Color32, Key, PointerButton, Pos2, Rect, Stroke, TextureHandle, vec2};
use pdfcraft_engine::DocId;
use pdfcraft_engine::chess::pdfcraft_chess::draw::{BoardStyle, PieceSet, Rgb};
use pdfcraft_engine::chess::pdfcraft_chess::game::{
    DrawColor, Drawing, Game, GameError, MAX_MOVE_NUMBER, NodeId, Outcome, PgnReport, PgnStopReason, PgnWarningKind, Token,
};
use pdfcraft_engine::chess::pdfcraft_chess::pgn_style::{PgnStyle, Variations};
use pdfcraft_engine::chess::pdfcraft_chess::placement::{Color, Piece, PieceKind, Placement, Square};
use pdfcraft_engine::chess::pdfcraft_chess::texture::Texture;

use crate::chess_board_frame::BoardFrame;
use crate::chess_history::{ChessEdit, GameHistory, Snapshot};
use crate::theme::{self, Tokens};
use pdfcraft_engine::chess::collection::OpenKey;

/// The board image's side, in pixels (it is scaled to the panel).
const BOARD_PX: u32 = 640;

/// Largest board in the panels, in points: as wide as the panel is dragged, a 4K projector's
/// height included.
const MAX_BOARD_PT: f32 = 2_400.0;

/// Largest side of the board's picture in the panels, in pixels: a board dragged large stays
/// sharp.
const MAX_BOARD_PX: u32 = 2_048;

/// How large the board may be drawn, how sharp its picture is and how the panel is laid out:
/// [`Sizing::DOCKED`] in the panels, as the window's height allows in the chess board's own
/// window (`chess_window`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Sizing {
    /// Largest board side, in points (at least the smallest board, 160 pt).
    pub(crate) max_side: f32,
    /// Largest side of the board's picture, in pixels; at [`BOARD_PX`] or below it is drawn at
    /// [`BOARD_PX`] whatever the screen.
    pub(crate) max_px: u32,
    /// Two columns: the board on the left, the moves, notes and fields on the right.
    pub(crate) wide: bool,
}

impl Sizing {
    /// The panels: at most 2,400 pt, a picture of the screen's pixels within 640..=2,048, one
    /// column.
    pub(crate) const DOCKED: Sizing = Sizing { max_side: MAX_BOARD_PT, max_px: MAX_BOARD_PX, wide: false };

    /// The largest board side, never below the smallest board (160 pt) nor NaN, so `clamp`
    /// with it can't panic.
    pub(crate) fn side_limit(self) -> f32 {
        if self.max_side.is_finite() { self.max_side.max(160.0) } else { 160.0 }
    }

    /// The picture's side for a board `side` points wide at `pixels_per_point`: the screen's
    /// pixels rounded up to a multiple of 128 (so resizing a window redraws it now and then, not
    /// every frame), within [`BOARD_PX`]..=`max_px`.
    fn picture_px(self, side: f32, pixels_per_point: f32) -> u32 {
        if self.max_px <= BOARD_PX {
            return BOARD_PX;
        }
        // `as` saturates, and NaN becomes 0: any input stays within the bounds below.
        let px = (side * pixels_per_point / 128.0).ceil() as u32;
        px.saturating_mul(128).clamp(BOARD_PX, self.max_px)
    }
}

/// Most illegal positions that keep drawings; the oldest go first.
const MAX_MARKED_POSITIONS: usize = 512;

/// Most drawings on one position (as many as a move of the game keeps).
const MAX_MARKS: usize = pdfcraft_engine::chess::pdfcraft_chess::game::MAX_DRAWINGS;

/// The colours drawings come in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MarkColor {
    Green,
    Red,
    Blue,
    Yellow,
    /// The engine's best move (not drawn by hand).
    Engine,
}

impl MarkColor {
    /// The colour a right-button drawing gets from the keys held: Shift red, Alt blue, Ctrl (or
    /// Command) yellow, green otherwise.
    pub fn from_modifiers(m: egui::Modifiers) -> MarkColor {
        if m.shift {
            MarkColor::Red
        } else if m.alt {
            MarkColor::Blue
        } else if m.command || m.ctrl {
            MarkColor::Yellow
        } else {
            MarkColor::Green
        }
    }

    /// The game's colour for a hand-made drawing (`None` for the engine's arrow, which is not
    /// the game's).
    fn to_draw(self) -> Option<DrawColor> {
        match self {
            MarkColor::Green => Some(DrawColor::Green),
            MarkColor::Red => Some(DrawColor::Red),
            MarkColor::Blue => Some(DrawColor::Blue),
            MarkColor::Yellow => Some(DrawColor::Yellow),
            MarkColor::Engine => None,
        }
    }

    fn from_draw(color: DrawColor) -> MarkColor {
        match color {
            DrawColor::Green => MarkColor::Green,
            DrawColor::Red => MarkColor::Red,
            DrawColor::Blue => MarkColor::Blue,
            DrawColor::Yellow => MarkColor::Yellow,
        }
    }

    fn color32(self) -> Color32 {
        match self {
            MarkColor::Green => Color32::from_rgba_unmultiplied(21, 120, 27, 200),
            MarkColor::Red => Color32::from_rgba_unmultiplied(136, 32, 32, 200),
            MarkColor::Blue => Color32::from_rgba_unmultiplied(0, 48, 136, 200),
            MarkColor::Yellow => Color32::from_rgba_unmultiplied(230, 143, 0, 200),
            MarkColor::Engine => Color32::from_rgba_unmultiplied(0, 92, 175, 140),
        }
    }
}

/// An arrow from one square to another, or a circle when the two are the same.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Mark {
    pub from: Square,
    pub to: Square,
    pub color: MarkColor,
}

/// Where the position on the board came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Source {
    pub doc: DocId,
    /// Page (0-based) and the diagram's index on it.
    pub page: usize,
    pub index: usize,
}

/// The board an Alt+click arrow started on (plan A9-N7a2): the move shown, the game's revision and
/// whether the board is turned over.
type ArrowBoard = (NodeId, u64, bool);

/// What the board shows (plan A9-I6b): a game, or a position that cannot be played. One or the
/// other, never both, so a game with moves can't stand behind an illegal position (finding
/// A7-19): a position put in a game's place takes the game away, as loading it always did.
#[derive(Clone, Debug)]
pub enum BoardContent {
    Game(Game),
    /// A position that is not legal: shown as it is, with its FEN as given, and never played on
    /// until it is corrected in the diagram editor.
    Illegal {
        placement: Placement,
        fen: String,
        blank: Blank,
    },
}

/// What an illegal position reads as where the board's game is asked for ([`BoardState::game`]):
/// an empty game from the standard start, as the board kept beside it before plan A9-I6b. Nothing
/// can be played or written in it: it is made only here and only its revision changes, moving on
/// as a game put on the board does, so what is keyed on the revision (the fields, the autosave,
/// the list's caches) still tells one illegal position from the next.
#[derive(Clone, Debug)]
pub struct Blank(Game);

impl BoardContent {
    /// The position `placement`, not legal, with its FEN as given.
    pub fn illegal(placement: Placement, fen: String) -> BoardContent {
        BoardContent::Illegal { placement, fen, blank: Blank(Game::standard()) }
    }

    /// The game shown; for an illegal position, its [`Blank`].
    pub fn game(&self) -> &Game {
        match self {
            BoardContent::Game(game) => game,
            BoardContent::Illegal { blank, .. } => &blank.0,
        }
    }

    /// The game shown, to change; none for an illegal position, which has no game.
    pub fn game_mut(&mut self) -> Option<&mut Game> {
        match self {
            BoardContent::Game(game) => Some(game),
            BoardContent::Illegal { .. } => None,
        }
    }

    /// The FEN of an illegal position, as it was given.
    pub fn illegal_fen(&self) -> Option<&str> {
        match self {
            BoardContent::Game(_) => None,
            BoardContent::Illegal { fen, .. } => Some(fen),
        }
    }

    /// Give the game shown (an illegal position's [`Blank`] too) a revision newer than `seen`.
    fn bump_revision(&mut self, seen: u64) {
        match self {
            BoardContent::Game(game) => game.bump_revision(seen),
            BoardContent::Illegal { blank, .. } => blank.0.bump_revision(seen),
        }
    }
}

/// The board panel's state.
pub struct BoardState {
    /// The game shown, or the illegal position in its place.
    pub(crate) content: BoardContent,
    pub source: Option<Source>,
    pub flipped: bool,
    /// The piece picked up (by a click or a drag).
    pub selected: Option<Square>,
    /// A pawn move to the last rank waiting for its piece.
    pub promotion: Option<(Square, Square)>,
    /// The FEN and PGN fields, as typed.
    pub fen_text: String,
    pub pgn_text: String,
    /// What the FEN field was last filled from (the position shown), so typing in it is not
    /// overwritten.
    shown: String,
    /// The game revision the PGN field was last written from (`None`: an illegal position, which
    /// has no PGN). The PGN changes only with the revision, never with the move shown, so stepping
    /// through a long game does not write it again (plan A9-I0b, finding R8-07: 2.1 ms a key
    /// with 9,922 moves).
    pgn_shown: Option<Option<u64>>,
    /// How many times the PGN field was written from the game (the tests count it).
    pub(crate) pgn_writes: u64,
    /// The PGN field was typed in since it was last filled from the game: a step on the board
    /// leaves it as typed until it is loaded or the edit discarded (plan A8, W6).
    pub(crate) pgn_edited: bool,
    /// A FEN typed while the game has moves, waiting for New game or Replace (plan A8, W3), and
    /// whether New game takes the keyboard when it is drawn next.
    pub(crate) fen_choice: Option<String>,
    focus_fen_choice: bool,
    /// Why the last load or move did not work.
    pub message: Option<String>,
    /// The board picture, the position and view it shows, and its side in pixels.
    texture: Option<(String, u32, TextureHandle)>,
    draw_error: Option<String>,
    /// The pieces cut out of their squares, for the one following the pointer in a drag.
    sprites: Option<(u64, TextureHandle)>,
    /// A textured theme's squares (plan HC5): its id and size, and the pixels, made once for
    /// every position drawn at that size.
    background: Option<Background>,
    /// The comment or game-detail field being typed in. The game keeps comments and tags cleaned
    /// (spaces collapsed, ends trimmed), so a field re-read from it every frame would eat a space
    /// typed at the end.
    draft: Option<Draft>,
    /// The drawings on illegal positions (a legal one's are its game's), by FEN, and the order
    /// the positions got their first one.
    marks: HashMap<String, Vec<Mark>>,
    marked_order: Vec<String>,
    /// Where a right-button drag started.
    drawing: Option<Square>,
    /// The game's undo and redo steps.
    pub(crate) history: GameHistory,
    /// The move shown (and the game's revision) when the notation last scrolled to it.
    revealed: Option<(NodeId, u64)>,
    /// The move shown when it was last said to screen readers (plan A9-I17).
    announced: Option<NodeId>,
    /// The square an Alt+click started an arrow from (plan A9-N7a), and the board it was clicked
    /// on ([`BoardState::arrow_start`]).
    arrow_from: Option<(Square, ArrowBoard)>,
    /// The square the keyboard is on while the board has it (plan A9-N7b): the grid's value.
    pub(crate) cursor: Square,
    /// The boards drawn since the chess keys were last taken (their ids), and the keys taken for
    /// the one with the keyboard ([`take_grid_keys`]), done when it is drawn next.
    grid_ids: Vec<egui::Id>,
    grid_keys: Vec<Key>,
    /// The comment editor (the comment before the move too) is open.
    pub(crate) comment_open: bool,
    /// Game details opens when it is drawn next (a click on the game's header, plan HC10).
    pub(crate) open_details: bool,
    /// The move whose drawings mark the pointer is over in the list, and the frame it was seen
    /// in (plan HC12): the board shows that move's drawings while it is.
    pub(crate) hovered_drawings: Option<(NodeId, u64)>,
    /// The variations folded in the list, by their first move, and whether only the main line
    /// shows (plan A8 V3).
    pub(crate) folded: HashSet<NodeId>,
    pub(crate) main_only: bool,
    /// The move a move played just made a variation of, for the "Variation created" notice.
    pub(crate) created_variation: Option<NodeId>,
    /// The variation rules from the preferences, as of this frame (plan A8 V3).
    pub(crate) rules: crate::chess_moves_tree::VariationRules,
    /// While a step forward asks which reply (`AtFork::Ask`): the one picked, by its index among
    /// the move shown's replies.
    pub(crate) choosing: Option<usize>,
    /// The notation's tokens (each comment as its prose, plan A9-F7) and the clock and evaluation
    /// each move's comment commands give, with the game revision they are of: worked out once per
    /// change, not every frame (plan A8 V3).
    tokens_cache: Option<(u64, std::sync::Arc<Vec<Token>>, Badges)>,
    /// The previous and the next variation from the move shown (plan HC11), with the revision and
    /// the move they are for: each walks the whole game, so they are worked out once per change.
    variation_steps: Option<(u64, NodeId, Option<NodeId>, Option<NodeId>)>,
    /// The comment field takes the keyboard when it is drawn next.
    pub(crate) focus_comment: bool,
    /// Where the glyph palette types.
    pub(crate) typing: crate::chess_annotate::Typing,
    /// The moves the last capture added, tinted in the move list (T7b).
    pub fresh: crate::chess_capture::Fresh,
    /// A move whose place on the page was asked for (Show in PDF, T8), until the app shows it.
    pub(crate) show_source: Option<NodeId>,
    /// The game as it was before each step that took moves out of it, and how many went, until
    /// its collection puts them in the document's trash (plan A9-G8, A5-07): the step itself
    /// says so, whether or not a panel is drawn. At most [`MAX_PENDING_REMOVED`].
    pub(crate) removed: Vec<(Game, usize)>,
    /// The move reading the PGN this game came from stopped at, when it did (not a legal move
    /// there): the rest of that text is not in the game, so saving it as PGN writes it cut, and
    /// Save PGN… says so first (plan A9-G8, R1-02; the root fix is F3).
    pub(crate) cut: Option<String>,
}

/// Most steps that took moves out kept for the trash between two looks from the collection.
const MAX_PENDING_REMOVED: usize = crate::chess_trash::MAX_TRASHED;

/// Most moves one walk over a game looks at: a game's tree has no cycles, and the cap only keeps
/// a broken one from looping.
const MAX_WALKED: usize = 1 << 22;

/// Every move of `game` by its line from the start: a hash of the moves (SAN) that lead to it, so
/// the same move in another game has the same key wherever variations put it.
fn line_keys(game: &Game) -> Vec<u64> {
    use std::hash::{Hash, Hasher};
    let mut keys = Vec::new();
    let mut stack = vec![(0usize, 0u64)];
    while let Some((node, key)) = stack.pop() {
        if keys.len() >= MAX_WALKED {
            break;
        }
        for &child in game.replies(node) {
            let mut h = std::collections::hash_map::DefaultHasher::new();
            key.hash(&mut h);
            game.san(child).hash(&mut h);
            let child_key = h.finish();
            keys.push(child_key);
            stack.push((child, child_key));
        }
    }
    keys
}

/// How many of `before`'s moves `after` no longer has, each move named by its line from the start
/// ([`line_keys`]): a deleted variation, or the moves of a game another took the place of. Moves
/// that only changed places among the variations are not counted.
fn removed_moves(before: &Game, after: &Game) -> usize {
    let mut left: HashMap<u64, usize> = HashMap::new();
    for key in line_keys(after) {
        let n = left.entry(key).or_insert(0);
        *n = n.saturating_add(1);
    }
    line_keys(before)
        .into_iter()
        .filter(|key| match left.get_mut(key) {
            Some(n) if *n > 0 => {
                *n -= 1;
                false
            }
            _ => true,
        })
        .count()
}

/// A comment or game-detail field while it has the keyboard: its key, its text as typed, and
/// whether this editing session is an undo step yet (a session is one step, not one per key).
struct Draft {
    key: String,
    text: String,
    recorded: bool,
}

impl Default for BoardState {
    fn default() -> BoardState {
        BoardState {
            content: BoardContent::Game(Game::standard()),
            source: None,
            flipped: false,
            selected: None,
            promotion: None,
            fen_text: String::new(),
            pgn_text: String::new(),
            shown: String::new(),
            pgn_shown: None,
            pgn_writes: 0,
            pgn_edited: false,
            fen_choice: None,
            focus_fen_choice: false,
            message: None,
            texture: None,
            draw_error: None,
            sprites: None,
            background: None,
            draft: None,
            marks: HashMap::new(),
            marked_order: Vec::new(),
            drawing: None,
            history: GameHistory::default(),
            revealed: None,
            announced: None,
            arrow_from: None,
            // e2, where the first move most often starts.
            cursor: Square::from_index(12).unwrap_or(Square::H1),
            grid_ids: Vec::new(),
            grid_keys: Vec::new(),
            comment_open: false,
            open_details: false,
            hovered_drawings: None,
            folded: HashSet::new(),
            main_only: false,
            created_variation: None,
            rules: Default::default(),
            choosing: None,
            tokens_cache: None,
            variation_steps: None,
            focus_comment: false,
            typing: Default::default(),
            fresh: Default::default(),
            show_source: None,
            removed: Vec::new(),
            cut: None,
        }
    }
}

/// What the board panel asks the app for.
#[derive(Clone, Debug, PartialEq)]
pub enum BoardAction {
    CopyFen(String),
    CopyPgn(String),
    OpenLichess(String),
    /// Go to the diagram the board was loaded from.
    ShowSource(Source),
    /// A stretch of a line as text (T15: "Copy line with figurines", "Copy line (letters)").
    CopyLine(String),
    /// Pick the engine program for analysis (desktop only).
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    ChooseEngine,
    /// The title's Analyze: analysis on, with the Analysis section open, or off (plan A8, P7).
    Analyze,
    /// The PGN field's games after the first, which went on the board: add them to the
    /// document's games; `more`: the field had more than the cap.
    AddGames {
        texts: Vec<String>,
        more: bool,
    },
    /// Show the Move list beside the page, or close it while it shows.
    ToggleMoveList,
    /// Open a new game from position `fen` after the one shown, which keeps its moves (plan A8,
    /// W3 and W4: a FEN typed, or the standard start, while the game has moves).
    NewGameAt(String),
    /// Draw the boards in this theme (plan HC4).
    BoardTheme(&'static pdfcraft_engine::chess::pdfcraft_chess::theme::BoardTheme),
    /// Lay the boards out so (plan HC6).
    BoardLook(crate::chess_theme::BoardLook),
}

impl BoardState {
    /// Put the position `fen` on the board, from Black's side when `flipped`. A position that is
    /// not legal is shown but cannot be played.
    /// A FEN that cannot be read changes nothing but the message (the field keeps what was typed).
    /// One undo step: "Load diagram" with a `source`, "Load FEN" without.
    pub fn load_fen(&mut self, fen: &str, flipped: bool, source: Option<Source>) {
        let edit = if source.is_some() { ChessEdit::LoadDiagram } else { ChessEdit::LoadFen };
        self.load_fen_as(edit, fen, flipped, source);
    }

    /// [`Self::load_fen`] as the undo step `edit`.
    pub(crate) fn load_fen_as(&mut self, edit: ChessEdit, fen: &str, flipped: bool, source: Option<Source>) {
        self.edit(|s| s.put_fen(fen, flipped, source).then_some(edit));
    }

    /// The change [`Self::load_fen`] makes; whether the FEN could be read.
    fn put_fen(&mut self, fen: &str, flipped: bool, source: Option<Source>) -> bool {
        let (content, message) = match Game::from_fen(fen) {
            Ok(game) => (BoardContent::Game(game), None),
            Err(GameError::BadFen(e)) => {
                self.message = Some(crate::i18n::fmt(tl!("The FEN couldn't be read: {e}"), &[("e", &e)]));
                return false;
            }
            Err(e) => match pdfcraft_engine::chess::pdfcraft_chess::fen::parse_placement(fen) {
                Ok(placement) => (BoardContent::illegal(placement, fen.trim().to_owned()), Some(board_illegal_text(&e))),
                Err(e) => {
                    self.message = Some(crate::i18n::fmt(tl!("The FEN couldn't be read: {e}"), &[("e", &e.to_string())]));
                    return false;
                }
            },
        };
        self.content = content;
        self.message = message;
        self.fen_choice = None;
        self.selected = None;
        self.promotion = None;
        self.flipped = flipped;
        self.source = source;
        self.refresh_fields(true);
        true
    }

    /// Read the PGN field into the board (one undo step): its first game, when it holds several
    /// (split at tag lines, as Open PGN… splits a file). The same game read again (an edited
    /// comment or variation) keeps the move shown and where its moves are on the page
    /// ([`carry_place`]). Returns the games after it as texts, at
    /// most [`crate::chess_autosave::MAX_GAMES`] games in all, and whether the field had more;
    /// none when the first could not be read.
    pub(crate) fn load_pgn(&mut self) -> (Vec<String>, bool) {
        let max = crate::chess_autosave::MAX_GAMES;
        let (first, rest, more) = {
            let chunks = pdfcraft_engine::chess::collection::split_pgn(&self.pgn_text, max);
            let first = chunks.first().map_or_else(|| self.pgn_text.clone(), |c| (*c).to_owned());
            let rest: Vec<String> = chunks.iter().skip(1).take(max.saturating_sub(1)).map(|c| (*c).to_owned()).collect();
            (first, rest, chunks.len() > max)
        };
        let loaded = self.edit(|s| match Game::from_pgn_report(&first) {
            Ok((mut game, report)) => {
                carry_place(s.game(), &mut game);
                s.content = BoardContent::Game(game);
                s.selected = None;
                s.promotion = None;
                s.message = read_message(&report);
                s.cut = report.stopped.clone();
                s.refresh_fields(true);
                Some(ChessEdit::LoadPgn)
            }
            Err(e) => {
                s.message = Some(crate::i18n::fmt(tl!("The PGN couldn't be read: {e}"), &[("e", &e.to_string())]));
                None
            }
        });
        if loaded { (rest, more) } else { (Vec::new(), false) }
    }

    /// Back to the standard start position in the game's place (one undo step). With moves on
    /// the board the panel opens a new game instead ([`BoardAction::NewGameAt`]).
    fn standard_start(&mut self) {
        self.edit(|s| {
            s.content = BoardContent::Game(Game::standard());
            s.source = None;
            s.selected = None;
            s.promotion = None;
            s.message = None;
            s.refresh_fields(true);
            Some(ChessEdit::StandardStart)
        });
    }

    /// The board as an undo step keeps it.
    fn snapshot(&self) -> Snapshot {
        Snapshot { content: self.content.clone(), source: self.source, flipped: self.flipped }
    }

    /// The game shown; for an illegal position, an empty game from the standard start
    /// ([`Blank`]), which nothing can be played or written in.
    pub fn game(&self) -> &Game {
        self.content.game()
    }

    /// The game shown, to change; none for an illegal position, which has no game.
    pub fn game_mut(&mut self) -> Option<&mut Game> {
        self.content.game_mut()
    }

    /// Walk the game's moves with `to`, which shows another move (a change to the game goes
    /// through [`Self::edit`]): nothing for an illegal position, which has none.
    pub fn walk(&mut self, to: impl FnOnce(&mut Game)) {
        if let Some(game) = self.game_mut() {
            to(game);
        }
    }

    /// Put `game` on the board in place of what it shows (not an undo step).
    pub fn set_game(&mut self, game: Game) {
        self.content = BoardContent::Game(game);
    }

    /// Whether the board shows a position that is not legal, in place of a game.
    pub fn is_illegal(&self) -> bool {
        matches!(self.content, BoardContent::Illegal { .. })
    }

    /// The FEN of the illegal position shown, as it was given.
    pub fn illegal_fen(&self) -> Option<&str> {
        self.content.illegal_fen()
    }

    /// Make a change to the game as one undo step. `change` says what it did, or `None` when it
    /// did nothing; a change that left the game's revision as it was is not a step either (a
    /// move already in the game was only followed), unless it put a new game in place. Returns
    /// whether a step was recorded.
    pub(crate) fn edit(&mut self, change: impl FnOnce(&mut BoardState) -> Option<ChessEdit>) -> bool {
        let before = self.snapshot();
        let revision = self.game().revision();
        self.history.see(revision);
        let Some(edit) = change(self) else { return false };
        let replaced = edit.replaces_game();
        if !replaced && self.game().revision() == revision {
            return false;
        }
        if replaced {
            // A new game starts at revision 0: keep revisions from repeating across games.
            self.content.bump_revision(self.history.max_revision());
        }
        self.history.see(self.game().revision());
        // Moves that left the game: the game as it was goes to the trash (plan A9-G8, A5-07).
        let removed = removed_moves(before.content.game(), self.game());
        if removed > 0 {
            if self.removed.len() >= MAX_PENDING_REMOVED {
                self.removed.remove(0);
            }
            self.removed.push((before.content.game().clone(), removed));
        }
        self.history.record(edit, before);
        true
    }

    /// What this board is known by while untouched (an [`OpenKey`], plan A9-G8): the diagram it
    /// came from, the side shown, the position it starts at (or the illegal one), its tags, and
    /// every move with its glyphs, comments and where it was printed, in one pass over the game.
    /// No PGN is written for it.
    pub(crate) fn open_key(&self) -> OpenKey {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        self.source.map(|s| (s.doc, s.page, s.index)).hash(&mut h);
        self.flipped.hash(&mut h);
        if let Some(fen) = self.illegal_fen() {
            fen.hash(&mut h);
            return OpenKey(h.finish());
        }
        let game = self.game();
        game.start_fen().hash(&mut h);
        game.tags().hash(&mut h);
        // Each move with its depth, in order: the tree's shape and its moves.
        let mut stack = vec![(0usize, 0usize)];
        let mut walked = 0usize;
        while let Some((node, depth)) = stack.pop() {
            walked = walked.saturating_add(1);
            if walked > MAX_WALKED {
                break;
            }
            depth.hash(&mut h);
            game.san(node).hash(&mut h);
            game.nags(node).hash(&mut h);
            game.comment(node).hash(&mut h);
            game.comment_before(node).hash(&mut h);
            game.source(node).map(|s| (s.page, s.rect_user.map(f32::to_bits))).hash(&mut h);
            for &child in game.replies(node).iter().rev() {
                stack.push((child, depth.saturating_add(1)));
            }
        }
        OpenKey(h.finish())
    }

    /// The memory the board's game and its history take, as the history's caps count it (a game
    /// deleted from the list is kept for Undo with its history).
    pub(crate) fn bytes(&self) -> usize {
        crate::chess_history::Estimate::bytes(&self.snapshot()).saturating_add(self.history.bytes())
    }

    /// Undo the last change to the game. Whether there was one.
    pub fn undo(&mut self) -> bool {
        self.restore(true)
    }

    /// Redo the last change undone. Whether there was one.
    pub fn redo(&mut self) -> bool {
        self.restore(false)
    }

    /// What Undo would undo ("Play Nd5"), in the current language.
    pub fn undo_label(&self) -> Option<String> {
        self.history.undo_edit().map(ChessEdit::text)
    }

    /// What Redo would redo, in the current language.
    pub fn redo_label(&self) -> Option<String> {
        self.history.redo_edit().map(ChessEdit::text)
    }

    /// "Undo Play Nd5" or "Redo Play Nd5" when there is a step to undo (`undo`) or redo.
    pub(crate) fn command_text(&self, undo: bool) -> Option<String> {
        let edit = if undo { self.history.undo_edit() } else { self.history.redo_edit() };
        edit.map(|e| crate::chess_history::command_text(undo, e))
    }

    /// Put back the board a step kept. The game put back gets a revision newer than any seen, so
    /// the FEN and PGN fields (refreshed on the revision) and anything else keyed on it can't
    /// take it for the game they last saw.
    fn restore(&mut self, undo: bool) -> bool {
        let current = self.snapshot();
        let seen = self.history.max_revision().max(self.game().revision());
        let back = if undo { self.history.undo(current) } else { self.history.redo(current) };
        let Some((edit, snapshot)) = back else { return false };
        self.content = snapshot.content;
        self.content.bump_revision(seen);
        self.history.see(self.game().revision());
        self.source = snapshot.source;
        if edit.sets_side() {
            self.flipped = snapshot.flipped;
        }
        self.selected = None;
        self.promotion = None;
        self.message = None;
        self.drawing = None;
        // A field being typed in shows the game's text again, and its next key starts a new step.
        self.draft = None;
        true
    }

    /// Say the move shown to screen readers when it is another than when this board was last
    /// drawn (plan A9-I17, finding R5-02): stepped by a key, clicked in the list, played on the
    /// board or undone. A board drawn for the first time says nothing: it is not a move.
    pub(crate) fn announce_move(&mut self, ctx: &egui::Context) {
        let current = self.game().current();
        if !self.is_illegal() && self.announced.replace(current).is_some_and(|before| before != current) {
            crate::notice::announce(ctx, crate::notice::Level::Info, crate::chess_tools::move_spoken(self.game(), current));
        }
    }

    /// Fill the FEN and PGN fields from the board, when it changed (`force`: always): the FEN
    /// when the position shown did, the PGN only when the game did (its revision).
    pub(crate) fn refresh_fields(&mut self, force: bool) {
        let key = match &self.content {
            BoardContent::Illegal { fen, .. } => format!("illegal|{fen}"),
            BoardContent::Game(game) => format!("{}|{}|{}", game.start_fen(), game.revision(), game.current()),
        };
        if force || key != self.shown {
            self.fen_text = self.current_fen();
            self.shown = key;
        }
        let game = match &self.content {
            BoardContent::Game(game) => Some(game),
            BoardContent::Illegal { .. } => None,
        };
        let pgn = Some(game.map(Game::revision));
        if force || pgn != self.pgn_shown {
            // Text typed in the PGN field stays until it is loaded or discarded; a new game put on
            // the board (`force`) replaces it.
            if force || !self.pgn_edited {
                self.pgn_text = game.map(Game::pgn).unwrap_or_default();
                self.pgn_writes = self.pgn_writes.saturating_add(1);
                self.pgn_edited = false;
            }
            self.pgn_shown = pgn;
        }
    }

    /// The FEN of the board shown (an illegal position's as it was given).
    pub(crate) fn current_fen(&self) -> String {
        match &self.content {
            BoardContent::Game(game) => game.fen(),
            BoardContent::Illegal { fen, .. } => fen.clone(),
        }
    }

    /// The pieces shown.
    pub(crate) fn placement(&self) -> Placement {
        match &self.content {
            BoardContent::Game(game) => game.placement(),
            BoardContent::Illegal { placement, .. } => *placement,
        }
    }

    /// The board drawn in `board`, from the side it is shown from: where each square is (plan
    /// A9-I6, [`BoardFrame`]).
    pub(crate) fn frame(&self, board: Rect) -> BoardFrame {
        BoardFrame { rect: board, flipped: self.flipped }
    }

    /// A click (or a drop) on `square`: pick a piece of the side to move up, or move the piece
    /// picked up there.
    fn click(&mut self, square: Square) {
        if self.is_illegal() {
            return;
        }
        let own = self.game().piece_on(square).is_some_and(|p| p.color == self.game().side_to_move());
        match self.selected {
            Some(from) if from == square => self.selected = None,
            Some(from) if self.game().targets(from).contains(&square) => self.play(from, square, None),
            _ => self.selected = own.then_some(square),
        }
    }

    /// The notation's tokens of the game shown, from the cache while the game is unchanged: each
    /// comment as its prose, without its `[%clk]`/`[%eval]`/… commands (plan A9-F7, R6-01), so a
    /// comment of commands only is empty and the notation shows no comment there.
    pub(crate) fn tokens(&mut self) -> std::sync::Arc<Vec<Token>> {
        self.notation_cache().0
    }

    /// The clock and the evaluation move `node`'s comment commands give (plan A9-F7), from the
    /// cache while the game is unchanged.
    pub(crate) fn badges(&mut self, node: NodeId) -> Option<MoveBadges> {
        self.notation_cache().1.get(&node).cloned()
    }

    /// The tokens and the badges, worked out once per revision of the game.
    fn notation_cache(&mut self) -> (std::sync::Arc<Vec<Token>>, Badges) {
        let revision = self.game().revision();
        if let Some((r, tokens, badges)) = &self.tokens_cache
            && *r == revision
        {
            return (tokens.clone(), badges.clone());
        }
        let (tokens, badges) = shown_tokens(self.game());
        let (tokens, badges) = (std::sync::Arc::new(tokens), std::sync::Arc::new(badges));
        self.tokens_cache = Some((revision, tokens.clone(), badges.clone()));
        (tokens, badges)
    }

    /// The first moves of the previous and the next variation in reading order from the move
    /// shown (plan HC11), from the cache while the game and the move shown are unchanged.
    pub(crate) fn variation_steps(&mut self) -> (Option<NodeId>, Option<NodeId>) {
        let (revision, current) = (self.game().revision(), self.game().current());
        if let Some((r, c, back, next)) = self.variation_steps
            && (r, c) == (revision, current)
        {
            return (back, next);
        }
        let (back, next) = (self.game().previous_variation(current), self.game().next_variation(current));
        self.variation_steps = Some((revision, current, back, next));
        (back, next)
    }

    /// Play a move (one undo step, unless it was in the game already and is only followed).
    fn play(&mut self, from: Square, to: Square, promotion: Option<PieceKind>) {
        self.selected = None;
        let before = self.game().replies(self.game().current()).to_vec();
        self.edit(|s| match s.game_mut()?.play(from, to, promotion) {
            Ok(()) => {
                s.promotion = None;
                s.message = None;
                // A new move beside a continuation already there starts a variation (plan A8 V3).
                let now = s.game().current();
                s.created_variation = (!before.is_empty() && !before.contains(&now)).then_some(now);
                Some(ChessEdit::Play(s.game().san(s.game().current()).to_owned()))
            }
            Err(GameError::NeedsPromotion) => {
                s.promotion = Some((from, to));
                None
            }
            Err(e) => {
                s.message = Some(e.to_string());
                None
            }
        });
        // Replace the continuation (plan A8 V3): a step of its own, so the deletion is noticed
        // and undone apart.
        if self.created_variation.is_some() && self.rules.new_move == crate::chess_moves_tree::NewMove::Replace {
            self.created_variation = None;
            self.edit(|s| {
                crate::chess_moves_tree::replace_continuation(s.game_mut()?);
                Some(ChessEdit::DeleteMoves)
            });
        }
    }

    /// An Alt+click on `square` (plan A9-N7a, WCAG 2.5.7: drawing with no drag): the first
    /// square starts an arrow, the second ends it (the same square again circles it), in green.
    /// What to say.
    pub(crate) fn alt_click(&mut self, square: Square) -> String {
        let start = self.arrow_start();
        self.arrow_from = None;
        match start {
            None => {
                self.arrow_from = Some((square, self.arrow_board()));
                crate::i18n::fmt(
                    tl!("Arrow from {from}: Alt+click the square it goes to, or this one again to circle it."),
                    &[("from", &square.to_string())],
                )
            }
            Some(from) => crate::chess_move_field::draw(self, Mark { from, to: square, color: MarkColor::Green }),
        }
    }

    /// The board an Alt+click arrow starts on: the move shown, the game's revision and which way up.
    fn arrow_board(&self) -> ArrowBoard {
        (self.game().current(), self.game().revision(), self.flipped)
    }

    /// Where an Alt+click arrow starts, while it still does: a start clicked before the game changed,
    /// another move was shown or the board was turned over is forgotten (plan A9-N7a2), so the
    /// next Alt+click starts an arrow instead of ending one on a board the user no longer sees.
    pub(crate) fn arrow_start(&mut self) -> Option<Square> {
        match self.arrow_from {
            Some((square, on)) if on == self.arrow_board() => Some(square),
            _ => {
                self.arrow_from = None;
                None
            }
        }
    }

    /// Forget where an Alt+click arrow starts (a plain click, Esc).
    pub(crate) fn forget_arrow(&mut self) {
        self.arrow_from = None;
    }

    /// Play the move from `from` to `to` (a pawn becoming `promotion`) typed in the Move field
    /// (plan A9-N7a), as a click plays it: one undo step, a variation when another move follows.
    pub(crate) fn play_typed(&mut self, from: Square, to: Square, promotion: Option<PieceKind>) {
        self.play(from, to, promotion);
    }

    /// Play `moves` (UCI) from the move shown, as far as they can be played: a line the engine
    /// suggested. Moves already in the game are followed; the others continue the line or start
    /// a variation. One undo step, when a move was added.
    pub fn play_uci_line(&mut self, moves: &[String]) {
        if self.is_illegal() {
            return;
        }
        self.selected = None;
        self.promotion = None;
        self.message = None;
        self.edit(|s| {
            for mv in moves {
                if let Err(e) = s.game_mut()?.play_uci(mv) {
                    s.message = Some(e.to_string());
                    break;
                }
            }
            Some(ChessEdit::EngineLine)
        });
    }

    /// Step through the line: `Some(true)` forward, `Some(false)` back. With `AtFork::Ask`, a
    /// step forward where the move shown has more than one reply asks which (plan A8 V3) instead
    /// of taking one; a second step forward takes the one picked.
    pub(crate) fn step(&mut self, forward: bool) {
        self.selected = None;
        self.promotion = None;
        if forward {
            if crate::chess_moves_tree::choose_key(self, crate::chess_moves_tree::ChooseKey::Enter) {
                return;
            }
            let current = self.game().current();
            let replies = self.game().replies(current);
            if self.rules.at_fork == crate::chess_moves_tree::AtFork::Ask && replies.len() > 1 {
                let next = self.game().next_reply(current);
                self.choosing = Some(replies.iter().position(|&n| Some(n) == next).unwrap_or(0));
                return;
            }
            self.walk(|game| {
                game.forward();
            });
        } else {
            self.choosing = None;
            self.walk(|game| {
                game.back();
            });
        }
    }

    /// The drawings on the position shown: the move shown's, or an illegal position's.
    pub fn marks(&self) -> Vec<Mark> {
        if self.is_illegal() {
            return self.marks.get(&self.current_fen()).cloned().unwrap_or_default();
        }
        self.marks_of(self.game().current())
    }

    /// The move whose drawings the board shows in place of the move shown's, while the pointer
    /// is over its mark in the list.
    pub fn hovered_move(&self) -> Option<NodeId> {
        self.hovered_drawings.map(|(node, _)| node)
    }

    /// The drawings on move `node`'s position.
    pub(crate) fn marks_of(&self, node: NodeId) -> Vec<Mark> {
        let drawings = self.game().drawings(node);
        drawings.iter().map(|d| Mark { from: d.from, to: d.to, color: MarkColor::from_draw(d.color) }).collect()
    }

    /// Draw `mark` on the position shown, or take it off when it is there already in that
    /// colour; the same squares in another colour are recoloured. On a legal position it is a
    /// change to the move shown, one undo step; the engine's colour is never drawn.
    pub fn toggle_mark(&mut self, mark: Mark) {
        let Some(color) = mark.color.to_draw() else { return };
        if !self.is_illegal() {
            let node = self.game().current();
            let drawing = Drawing { from: mark.from, to: mark.to, color };
            self.edit(|s| s.game_mut()?.toggle_drawing(node, drawing).then_some(ChessEdit::Draw));
            return;
        }
        let key = self.current_fen();
        if !self.marks.contains_key(&key) {
            if self.marked_order.len() >= MAX_MARKED_POSITIONS && !self.marked_order.is_empty() {
                let oldest = self.marked_order.remove(0);
                self.marks.remove(&oldest);
            }
            self.marked_order.push(key.clone());
        }
        let list = self.marks.entry(key).or_default();
        match list.iter().position(|m| m.from == mark.from && m.to == mark.to) {
            Some(i) if list.get(i).is_some_and(|m| m.color == mark.color) => {
                list.remove(i);
            }
            Some(i) => {
                if let Some(m) = list.get_mut(i) {
                    m.color = mark.color;
                }
            }
            None if list.len() < MAX_MARKS => list.push(mark),
            None => {}
        }
    }

    /// Take the drawings off the position shown (on a legal position, one undo step).
    pub fn clear_marks(&mut self) {
        if !self.is_illegal() {
            let node = self.game().current();
            self.edit(|s| s.game_mut()?.clear_drawings(node).then_some(ChessEdit::ClearDrawings));
            return;
        }
        let key = self.current_fen();
        if self.marks.remove(&key).is_some() {
            self.marked_order.retain(|k| *k != key);
        }
    }

    /// The twelve pieces cut out of their squares ([`cut_sprites`]), once per piece set.
    pub(crate) fn sprites(&mut self, ctx: &egui::Context, pieces: &PieceSet) -> Option<TextureHandle> {
        let generation = crate::chess_editor::pieces_generation();
        if let Some((drawn, tex)) = &self.sprites
            && *drawn == generation
        {
            return Some(tex.clone());
        }
        let tex = cut_sprites(ctx, pieces, "chess-analysis-pieces")?;
        self.sprites = Some((generation, tex.clone()));
        Some(tex)
    }

    /// The pieces already cut out for the current piece set, if they were.
    fn sprites_cut(&self) -> Option<TextureHandle> {
        let generation = crate::chess_editor::pieces_generation();
        self.sprites.as_ref().filter(|(drawn, _)| *drawn == generation).map(|(_, tex)| tex.clone())
    }

    /// Drop the board's pictures (they are drawn again when it is shown): a game not shown keeps
    /// none.
    pub(crate) fn release_textures(&mut self) {
        self.texture = None;
        self.sprites = None;
    }

    /// The board image, at least `px` pixels wide, redrawn when the pieces or the view change
    /// or a larger one is wanted (a sharper one drawn for the chess window serves the panels).
    fn texture(&mut self, ctx: &egui::Context, pieces: &PieceSet, px: u32) -> Option<TextureHandle> {
        let placement = self.placement();
        let key = format!(
            "{}|{}|{}|{}",
            pdfcraft_engine::chess::pdfcraft_chess::fen::format_placement(&placement),
            self.flipped,
            crate::chess_editor::pieces_generation(),
            crate::chess_theme::current(ctx).id
        );
        if let Some((k, drawn, tex)) = &self.texture
            && *k == key
            && *drawn >= px
        {
            return Some(tex.clone());
        }
        let style = crate::chess_theme::style(ctx, BoardStyle { border: 0.0, coordinates: false, flipped: self.flipped, ..BoardStyle::default() });
        let palette = crate::chess_theme::current(ctx);
        let drawn = match palette.texture.filter(|t| *t != Texture::Hatched) {
            Some(kind) => textured_rgba(&placement, pieces, &style, px, kind, palette, &mut self.background),
            None => pdfcraft_engine::chess::office::diagram_rgba(&placement, pieces, &style, px),
        };
        match drawn {
            Ok((w, h, rgba)) => {
                let (w, h) = (usize::try_from(w).ok()?, usize::try_from(h).ok()?);
                if rgba.len() != w.checked_mul(h)?.checked_mul(4)? {
                    return None;
                }
                let image = egui::ColorImage::from_rgba_premultiplied([w, h], &rgba);
                let tex = ctx.load_texture("chess-analysis-board", image, egui::TextureOptions::LINEAR);
                self.texture = Some((key, px, tex.clone()));
                self.draw_error = None;
                Some(tex)
            }
            Err(e) => {
                self.draw_error = Some(e);
                None
            }
        }
    }
}

/// A textured theme's squares: the theme's id and the picture's size, and its pixels.
type Background = ((&'static str, u32, u32), Vec<u8>);

/// The pieces of `placement` over `kind`'s squares in `palette`'s colours, `px` wide: the pieces
/// drawn on white and on black give their coverage, laid over the texture. `background` keeps the
/// squares for the next position at that size.
fn textured_rgba(
    placement: &Placement,
    pieces: &PieceSet,
    style: &BoardStyle,
    px: u32,
    kind: Texture,
    palette: &pdfcraft_engine::chess::pdfcraft_chess::theme::BoardTheme,
    background: &mut Option<Background>,
) -> Result<(u32, u32, Vec<u8>), String> {
    let plain = |c: Rgb| BoardStyle { light: c, dark: c, hatched: false, ..*style };
    let (w, h, on_white) = pdfcraft_engine::chess::office::diagram_rgba(placement, pieces, &plain(Rgb(255, 255, 255)), px)?;
    let (_, _, on_black) = pdfcraft_engine::chess::office::diagram_rgba(placement, pieces, &plain(Rgb(0, 0, 0)), px)?;
    let key = (palette.id, w, h);
    if background.as_ref().is_none_or(|(k, _)| *k != key) {
        let squares = pdfcraft_engine::chess::pdfcraft_chess::texture::board_rgba(kind, palette.light, palette.dark, w, h);
        *background = Some((key, squares));
    }
    let squares = background.as_ref().map(|(_, s)| s.as_slice()).unwrap_or_default();
    if on_white.len() != on_black.len() || squares.len() != on_white.len() {
        return Err("the board's layers have different sizes".into());
    }
    let pieces = coverage(&on_white, &on_black);
    let mut out = Vec::with_capacity(squares.len());
    for (p, b) in pieces.as_chunks::<4>().0.iter().zip(squares.as_chunks::<4>().0) {
        let keep = 255 - u16::from(p[3]);
        for i in 0..3 {
            // Premultiplied over opaque: the piece's colour plus what shows through.
            out.push(u8::try_from((u16::from(p[i]) * 255 + u16::from(b[i]) * keep + 127) / 255).unwrap_or(u8::MAX));
        }
        out.push(255);
    }
    Ok((w, h, out))
}

/// The pieces of a picture drawn twice, on white and on black, as premultiplied RGBA: where the
/// two differ the picture let the ground through.
fn coverage(on_white: &[u8], on_black: &[u8]) -> Vec<u8> {
    let mut rgba = Vec::with_capacity(on_white.len());
    for (wp, bp) in on_white.as_chunks::<4>().0.iter().zip(on_black.as_chunks::<4>().0) {
        let diff: u16 = wp.iter().zip(bp).take(3).map(|(a, b)| u16::from(a.saturating_sub(*b))).sum::<u16>() / 3;
        let alpha = 255u8.saturating_sub(u8::try_from(diff).unwrap_or(255));
        // Premultiplied: the colour on black is colour × alpha, never above alpha.
        rgba.extend(bp.iter().take(3).map(|c| (*c).min(alpha)));
        rgba.push(alpha);
    }
    rgba
}

/// The pieces in the order of the sprite image's columns.
const KINDS: [PieceKind; 6] = [PieceKind::King, PieceKind::Queen, PieceKind::Rook, PieceKind::Bishop, PieceKind::Knight, PieceKind::Pawn];

/// The board's message for a position it can't play: why, when the rule broken has a name
/// (plan A8, P3b1), and where to correct it.
fn board_illegal_text(e: &GameError) -> String {
    match e {
        GameError::IllegalPosition(why) if let Some(v) = why.first() => crate::i18n::fmt(
            tl!("Not a legal position ({reason}): correct it in the diagram editor to play moves on it."),
            &[("reason", crate::chess_editor::violation_text(*v))],
        ),
        _ => tl!("Not a legal position: correct it in the diagram editor to play moves on it.").to_string(),
    }
}

/// When `new` is the game `old` was, read again (the same start, tags and main line), the move
/// shown and where its moves are printed on the page carry over to it by their paths (plan A8,
/// W6): loading the PGN field after editing a comment or a variation keeps the board where it
/// was. A different game is left as read.
fn carry_place(old: &Game, new: &mut Game) {
    let main = |g: &Game| g.main_line().into_iter().map(|n| g.san(n).to_owned()).collect::<Vec<_>>();
    if old.start_fen() != new.start_fen() || old.tags() != new.tags() || main(old) != main(new) {
        return;
    }
    // Every move of the old game, from the start; a tree, so each is seen once.
    let mut stack = vec![0];
    while let Some(node) = stack.pop() {
        stack.extend_from_slice(old.replies(node));
        if let Some(source) = old.source(node)
            && let Some(at) = old.path_of(node).and_then(|p| new.node_at(&p))
            && new.san(at) == old.san(node)
        {
            new.set_source(at, Some(source));
        }
    }
    if let Some(at) = old.path_of(old.current()).and_then(|p| new.node_at(&p)) {
        new.go_to_node(at);
    }
}

/// Where `piece` is in the sprite image (texture coordinates).
pub(crate) fn sprite_uv(piece: Piece) -> Rect {
    let col = KINDS.iter().position(|k| *k == piece.kind).unwrap_or(0) as f32;
    let row = if piece.color == Color::White { 0.0 } else { 1.0 };
    Rect::from_min_size(egui::pos2(col / 8.0, row / 8.0), vec2(1.0 / 8.0, 1.0 / 8.0))
}

/// The twelve pieces cut out of their squares, in one image (`name` is the texture's): White's
/// king, queen, rook, bishop, knight and pawn on the top row, Black's on the second (see
/// [`sprite_uv`]). Each is drawn on white and on black; where the two differ the piece is
/// see-through, so the difference is its alpha and the drawing on black its premultiplied colour.
/// The pieces' own fills are the same on both, so they stay opaque.
pub(crate) fn cut_sprites(ctx: &egui::Context, pieces: &PieceSet, name: &str) -> Option<TextureHandle> {
    let mut placement = Placement::empty();
    for (row, color) in [(7u8, Color::White), (6u8, Color::Black)] {
        for (file, kind) in (0u8..).zip(KINDS) {
            if let Some(sq) = Square::new(file, row) {
                placement.set(sq, Some(Piece { color, kind }));
            }
        }
    }
    let style = |c: Rgb| BoardStyle { border: 0.0, coordinates: false, flipped: false, light: c, dark: c, ..BoardStyle::default() };
    let draw = |c: Rgb| pdfcraft_engine::chess::office::diagram_rgba(&placement, pieces, &style(c), BOARD_PX).ok();
    let (w, h, on_white) = draw(Rgb(255, 255, 255))?;
    let (w2, h2, on_black) = draw(Rgb(0, 0, 0))?;
    let (w, h) = (usize::try_from(w).ok()?, usize::try_from(h).ok()?);
    if (w, h) != (usize::try_from(w2).ok()?, usize::try_from(h2).ok()?)
        || on_white.len() != w.checked_mul(h)?.checked_mul(4)?
        || on_black.len() != on_white.len()
    {
        return None;
    }
    let rgba = coverage(&on_white, &on_black);
    Some(ctx.load_texture(name, egui::ColorImage::from_rgba_premultiplied([w, h], &rgba), egui::TextureOptions::LINEAR))
}

/// An arrow from the centre of `mark.from` to the centre of `mark.to` (a ring when they are the
/// same square).
fn paint_mark(
    painter: &egui::Painter,
    state: &BoardState,
    board: Rect,
    mark: Mark,
    theme: &pdfcraft_engine::chess::pdfcraft_chess::theme::BoardTheme,
    look: crate::chess_theme::BoardLook,
) {
    let frame = state.frame(board);
    let (a, b) = (frame.square_rect(mark.from), frame.square_rect(mark.to));
    let cell = a.width();
    let base = mark.color.color32();
    // The hand-made drawings take the theme's opacity; the engine's arrow stays lighter.
    let color = if mark.color == MarkColor::Engine { base } else { Color32::from_rgba_unmultiplied(base.r(), base.g(), base.b(), theme.arrow_alpha) };
    if mark.from == mark.to {
        match look.squares {
            crate::chess_theme::SquareMarks::Ring => {
                painter.circle_stroke(a.center(), cell * 0.44, Stroke::new(cell * 0.07, color));
            }
            crate::chess_theme::SquareMarks::Fill => {
                painter.rect_filled(a, 0.0, color.gamma_multiply(0.55));
            }
        }
        return;
    }
    let (start, end) = (a.center(), b.center());
    let dir = (end - start).normalized();
    if !(dir.x.is_finite() && dir.y.is_finite()) {
        return;
    }
    let head = cell * 0.42;
    // The head ends a little short of the centre; the shaft stops where the head starts.
    let tip = end - dir * cell * 0.12;
    let base = tip - dir * head;
    let normal = vec2(-dir.y, dir.x);
    let weight = f32::from(theme.arrow_weight) / 100.0;
    painter.line_segment([start + dir * cell * 0.18, base], Stroke::new(cell * weight, color));
    painter.add(egui::Shape::convex_polygon(vec![tip, base + normal * head * 0.55, base - normal * head * 0.55], color, Stroke::NONE));
}

/// A dot at the edge of the side to move (plan HC6): white or black, ringed in the other.
fn turn_dot(painter: &egui::Painter, state: &BoardState, board: Rect) {
    let white = state.game().side_to_move() == Color::White;
    let bottom = white != state.flipped;
    let radius = (board.width() / 64.0).clamp(3.0, 7.0);
    let y = if bottom { board.bottom() - radius - 3.0 } else { board.top() + radius + 3.0 };
    let at = egui::pos2(board.right() - radius - 3.0, y);
    let (fill, ring) = if white { (Color32::WHITE, Color32::BLACK) } else { (Color32::BLACK, Color32::WHITE) };
    painter.circle(at, radius, fill, Stroke::new(1.5, ring));
}

/// Most boards remembered between two takings of the keys, and most keys taken a frame.
const MAX_GRIDS: usize = 4;
const MAX_GRID_KEYS: usize = 16;

/// Take the arrows, Enter and Space out of `events` while a board drawn since the last call has the
/// keyboard (plan A9-N7b), before the chess scope would step through the game with them: the board
/// moves its cursor and plays with them when it is drawn next. Only presses with no modifier.
pub(crate) fn take_grid_keys(state: &mut BoardState, ctx: &egui::Context, events: &mut Vec<egui::Event>, free: bool) {
    state.grid_keys.clear();
    let ids = std::mem::take(&mut state.grid_ids);
    if !free || !ids.iter().any(|id| ctx.memory(|m| m.has_focus(*id))) {
        return;
    }
    let keys = &mut state.grid_keys;
    events.retain(|event| match event {
        egui::Event::Key {
            key: key @ (Key::ArrowUp | Key::ArrowDown | Key::ArrowLeft | Key::ArrowRight | Key::Home | Key::End | Key::Enter | Key::Space),
            pressed: true,
            modifiers,
            ..
        } if modifiers.is_none() => {
            if keys.len() < MAX_GRID_KEYS {
                keys.push(*key);
            }
            false
        }
        _ => true,
    });
}

/// What `key` does on the board that has the keyboard: the cursor moves as the board is shown
/// (Home and End to the first and last square of its row), Enter and Space are a click on its
/// square. What to say: the piece picked up.
fn grid_key(state: &mut BoardState, key: Key) -> Option<String> {
    let frame = BoardFrame::seen_from(state.flipped);
    let (col, row) = frame.place_of(state.cursor);
    let to = match key {
        Key::ArrowUp => (col, row.saturating_sub(1)),
        Key::ArrowDown => (col, row.saturating_add(1).min(7)),
        Key::ArrowLeft => (col.saturating_sub(1), row),
        Key::ArrowRight => (col.saturating_add(1).min(7), row),
        Key::Home => (0, row),
        Key::End => (7, row),
        _ => {
            let before = state.selected;
            state.click(state.cursor);
            return state.selected.filter(|sq| before != Some(*sq)).map(|sq| {
                let piece = state.game().piece_on(sq).map(crate::chess_editor::piece_name).unwrap_or_default();
                crate::i18n::fmt(tl!("{piece} on {square} picked up"), &[("piece", piece), ("square", &sq.to_string())])
            });
        }
    };
    if let Some(sq) = frame.square_of(to.0, to.1) {
        state.cursor = sq;
    }
    None
}

/// The board `id` drawn in `rect` as screen readers find it (plan A9-N7b): a grid whose value is
/// the square the keyboard is on, and under it its 64 squares, each a cell ("e4, White knight")
/// with its row and column as shown and its place on the screen, for a magnifier that follows it.
fn grid_cells(ui: &mut egui::Ui, state: &BoardState, id: egui::Id, rect: Rect) {
    let placement = state.placement();
    let frame = state.frame(rect);
    let cell_id = |sq: Square| id.with(("square", sq.index()));
    let in_words = pdfcraft_engine::chess::pdfcraft_chess::describe::pieces(&placement, crate::chess_figurines::interface_lang());
    let here = crate::chess_diagram_keys::square_said(&placement, state.cursor);
    ui.ctx().accesskit_node_builder(id, |node| {
        node.set_role(egui::accesskit::Role::Grid);
        node.set_value(here);
        node.set_description(format!("{in_words} {}", tl!("Arrow keys pick a square; Enter or Space picks a piece up or plays it there.")));
        node.set_row_count(8);
        node.set_column_count(8);
        node.set_active_descendant(cell_id(state.cursor).accesskit_id());
    });
    ui.scope_builder(egui::UiBuilder::new().accessibility_parent(id), |ui| {
        for row in 0..8u8 {
            for col in 0..8u8 {
                let Some(sq) = frame.square_of(col, row) else { continue };
                let at = frame.square_rect(sq);
                ui.interact(at, cell_id(sq), egui::Sense::hover());
                let text = crate::chess_diagram_keys::square_said(&placement, sq);
                ui.ctx().accesskit_node_builder(cell_id(sq), |node| {
                    node.set_role(egui::accesskit::Role::GridCell);
                    node.set_bounds(egui::accesskit::Rect { x0: at.min.x.into(), y0: at.min.y.into(), x1: at.max.x.into(), y1: at.max.y.into() });
                    node.set_label(text);
                    node.set_row_index(usize::from(row));
                    node.set_column_index(usize::from(col));
                    node.set_selected(sq == state.cursor);
                });
            }
        }
    });
}

/// The board itself, `side` points square (the Board tab's regions measure it first, plan
/// A9-I0b), its picture within `sizing`'s limits, with its marks, taking clicks and drags.
/// `overlay` is drawn under the hand-made drawings (the engine's best move).
pub(crate) fn board_view_side(ui: &mut egui::Ui, t: &Tokens, state: &mut BoardState, pieces: &PieceSet, overlay: &[Mark], sizing: Sizing, side: f32) {
    let side = if side.is_finite() { side.max(1.0) } else { 160.0 };
    let px = sizing.picture_px(side, ui.ctx().pixels_per_point());
    let Some(tex) = state.texture(ui.ctx(), pieces, px) else {
        if let Some(e) = &state.draw_error {
            // What failed, as an alert (plan A9-I17, finding R4-09).
            crate::notice::callout(ui, crate::notice::Tone::Danger, &crate::i18n::fmt(tl!("The board couldn't be drawn: {e}"), &[("e", e)]));
        }
        return;
    };
    let look = crate::chess_theme::look(ui.ctx());
    let (outer, _) = ui.allocate_exact_size(vec2(side, side), egui::Sense::hover());
    let rect = look.board_rect(outer);
    let response = ui.interact(rect, ui.scope_id().with("chess-board-squares"), egui::Sense::click_and_drag());
    ui.painter().image(tex.id(), rect, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
    let board_name = board_name(state, t);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, &board_name));
    // The keys taken for it while it had the keyboard (plan A9-N7b), and what to say of them.
    for key in std::mem::take(&mut state.grid_keys) {
        if let Some(said) = grid_key(state, key) {
            crate::notice::announce(ui.ctx(), crate::notice::Level::Info, said);
        }
    }
    if state.grid_ids.len() >= MAX_GRIDS {
        state.grid_ids.remove(0);
    }
    state.grid_ids.push(response.id);
    // A grid of 64 squares (plan A9-N7b, findings A6-25 and A8-18): its value is the square the
    // keyboard is on ("e4, White knight"), each square a cell with its place on the screen. The
    // pieces in words stay its description, in the interface's letters (plan A9-I15; never the
    // FEN).
    grid_cells(ui, state, response.id, rect);
    pointer_input(ui, state, &response, rect);
    let painter = ui.painter_at(rect);
    let palette = crate::chess_theme::current(ui.ctx());
    let grid = state.frame(rect);
    if !state.is_illegal() {
        position_marks(ui, state, pieces, &painter, rect);
        dragged_piece(ui, state, pieces, &painter, &response, rect);
    }
    // The cursor, while the board has the keyboard: the focus ring is on its square.
    if response.has_focus() {
        crate::widgets::own_ring(ui.ctx(), response.id);
        let ring = grid.square_rect(state.cursor);
        painter.rect_stroke(ring.shrink(1.0), 2.0, Stroke::new(3.0, t.accent), egui::StrokeKind::Inside);
        painter.rect_stroke(ring.shrink(4.0), 1.0, Stroke::new(1.0, Color32::WHITE), egui::StrokeKind::Inside);
    }
    crate::chess_theme::paint_frame(ui, t, look, rect);
    if look.turn_dot && !state.is_illegal() {
        turn_dot(&painter, state, rect);
    }
    coordinates(ui, t, state, &painter, outer, rect);
    let at = |state: &BoardState, p: Pos2| state.frame(rect).square_at(p);
    let modifiers = ui.input(|i| i.modifiers);
    // The drawings: the overlay, the position's own (or those of a move whose mark the pointer is
    // over in the list), and the arrow being drawn.
    let frame = ui.ctx().cumulative_pass_nr();
    let shown = match state.hovered_drawings {
        Some((node, seen)) if frame.saturating_sub(seen) <= 1 && !state.is_illegal() => state.marks_of(node),
        _ => state.marks(),
    };
    for mark in overlay.iter().copied().chain(shown) {
        paint_mark(&painter, state, rect, mark, palette, look);
    }
    if response.dragged_by(PointerButton::Secondary)
        && let (Some(from), Some(to)) = (state.drawing, response.interact_pointer_pos().and_then(|p| at(state, p)))
    {
        paint_mark(&painter, state, rect, Mark { from, to, color: MarkColor::from_modifiers(modifiers) }, palette, look);
    }
    if state.is_illegal() {
        painter.rect_stroke(rect, 0.0, Stroke::new(2.0, Tokens::get(ui.ctx()).danger), egui::StrokeKind::Inside);
    }
}

/// The pointer on the board `response` drawn in `rect`: a piece picked, dragged or put down, and
/// the squares and arrows drawn.
fn pointer_input(ui: &egui::Ui, state: &mut BoardState, response: &egui::Response, rect: Rect) {
    let at = |state: &BoardState, p: Pos2| state.frame(rect).square_at(p);
    // Alt with the left button draws, a click at a time (plan A9-N7a): no piece is picked up. A
    // start left on a board that has changed since is forgotten as soon as it is drawn (plan
    // A9-N7a2), so that going back to that board does not bring it back.
    let alt = ui.input(|i| i.modifiers.alt);
    let _ = state.arrow_start();
    if !alt
        && response.drag_started_by(PointerButton::Primary)
        && let Some(sq) = response.interact_pointer_pos().and_then(|p| at(state, p))
    {
        // Dragging picks the piece up; dropping it on its own square leaves it picked.
        if state.selected != Some(sq) {
            state.click(sq);
        }
    }
    if !alt
        && response.drag_stopped_by(PointerButton::Primary)
        && let (Some(from), Some(to)) = (state.selected, response.interact_pointer_pos().and_then(|p| at(state, p)))
        && from != to
    {
        state.click(to);
    } else if response.clicked()
        && let Some(sq) = response.interact_pointer_pos().and_then(|p| at(state, p))
    {
        // The keyboard goes on from the square clicked.
        state.cursor = sq;
        if alt {
            let said = state.alt_click(sq);
            crate::notice::announce(ui.ctx(), crate::notice::Level::Info, said);
        } else {
            state.forget_arrow();
            state.click(sq);
        }
    }
    // The right button draws: a click circles a square, a drag draws an arrow.
    let modifiers = ui.input(|i| i.modifiers);
    if response.drag_started_by(PointerButton::Secondary) {
        state.drawing = response.interact_pointer_pos().and_then(|p| at(state, p));
    }
    if response.drag_stopped_by(PointerButton::Secondary) {
        if let (Some(from), Some(to)) = (state.drawing.take(), response.interact_pointer_pos().and_then(|p| at(state, p))) {
            state.toggle_mark(Mark { from, to, color: MarkColor::from_modifiers(modifiers) });
        }
    } else if response.secondary_clicked()
        && let Some(sq) = response.interact_pointer_pos().and_then(|p| at(state, p))
    {
        state.toggle_mark(Mark { from: sq, to: sq, color: MarkColor::from_modifiers(modifiers) });
    }
}

/// The marks of a legal position on the board drawn in `rect`: the last move, the piece picked and
/// where it goes, the king in check.
fn position_marks(ui: &egui::Ui, state: &mut BoardState, pieces: &PieceSet, painter: &egui::Painter, rect: Rect) {
    let look = crate::chess_theme::look(ui.ctx());
    let palette = crate::chess_theme::current(ui.ctx());
    let (picked, target) = (crate::chess_theme::tint(palette.selected), crate::chess_theme::tint(palette.target));
    let grid = state.frame(rect);
    // The marks on squares go under the pieces: the board's picture has them drawn already,
    // so the pieces on the marked squares are drawn again over the marks.
    let last_move = state.game().last_move().map(|(from, to)| (grid.square_rect(from), grid.square_rect(to)));
    if let Some((from, to)) = last_move {
        crate::chess_theme::paint_last_move(painter, palette, look, from, to);
    }
    if let Some(from) = state.selected.or(state.arrow_start()) {
        painter.rect_filled(grid.square_rect(from), 0.0, picked);
    }
    let marked: Vec<Square> = state.game().last_move().into_iter().flat_map(|(from, to)| [from, to]).chain(state.selected).collect();
    if !marked.is_empty()
        && let Some(sprites) = state.sprites(ui.ctx(), pieces)
    {
        for sq in marked {
            if let Some(piece) = state.game().piece_on(sq) {
                painter.image(sprites.id(), grid.square_rect(sq), sprite_uv(piece), Color32::WHITE);
            }
        }
    }
    if let Some((from, to)) = last_move {
        crate::chess_theme::paint_last_move_arrow(painter, palette, look, from, to);
    }
    if state.game().in_check()
        && let Some(king) = state.game().placement().king(state.game().side_to_move())
    {
        let r = grid.square_rect(king);
        painter.circle_stroke(r.center(), r.width() * 0.45, Stroke::new(3.0, crate::chess_theme::rgb(palette.check)));
    }
    if let Some(from) = state.selected {
        for to in state.game().targets(from) {
            let r = grid.square_rect(to);
            if state.game().piece_on(to).is_some() {
                painter.circle_stroke(r.center(), r.width() * 0.44, Stroke::new(r.width() * 0.08, target));
            } else {
                painter.circle_filled(r.center(), r.width() * 0.15, target);
            }
        }
    }
}

/// The square a dragged piece would land on, and the piece itself under the pointer: its square
/// shows empty meanwhile.
fn dragged_piece(ui: &egui::Ui, state: &mut BoardState, pieces: &PieceSet, painter: &egui::Painter, response: &egui::Response, rect: Rect) {
    let palette = crate::chess_theme::current(ui.ctx());
    let grid = state.frame(rect);
    let at = |state: &BoardState, p: Pos2| state.frame(rect).square_at(p);
    if response.dragged_by(PointerButton::Primary)
        && let Some(from) = state.selected
        && let Some(pointer) = response.interact_pointer_pos()
    {
        if let Some(sq) = at(state, pointer) {
            painter.rect_stroke(grid.square_rect(sq), 0.0, Stroke::new(2.0, Color32::WHITE), egui::StrokeKind::Inside);
        }
        if let (Some(piece), Some(sprites)) = (state.game().piece_on(from), state.sprites(ui.ctx(), pieces)) {
            let cell = grid.square_rect(from);
            painter.rect_filled(cell, 0.0, crate::chess_theme::rgb(palette.square(from.is_light())));
            let ghost = Rect::from_center_size(pointer, cell.size() * 1.1);
            ui.ctx().layer_painter(egui::LayerId::new(egui::Order::Tooltip, egui::Id::unique("chess-board-drag"))).image(
                sprites.id(),
                ghost,
                sprite_uv(piece),
                Color32::WHITE,
            );
        }
    }
}

/// The coordinates in the corner squares, as on an analysis board; or beside the board (in
/// `outer`, around it); or none.
fn coordinates(ui: &egui::Ui, t: &Tokens, state: &BoardState, painter: &egui::Painter, outer: Rect, rect: Rect) {
    let look = crate::chess_theme::look(ui.ctx());
    let palette = crate::chess_theme::current(ui.ctx());
    let grid = state.frame(rect);
    let font = theme::semibold((outer.width() / 40.0).clamp(8.0, 12.0));
    if look.coordinates == crate::chess_theme::Coordinates::Outside {
        let outside = ui.painter_at(outer);
        for i in 0u8..8 {
            // The bottom row's squares for the files, the right column's for the ranks.
            let (file_sq, rank_sq) = (grid.square_of(i, 7), grid.square_of(7, i));
            if let Some(sq) = file_sq {
                let r = grid.square_rect(sq);
                let letter = char::from(b'a'.saturating_add(sq.file())).to_string();
                outside.text(egui::pos2(r.center().x, outer.bottom()), egui::Align2::CENTER_BOTTOM, letter, font.clone(), t.text_muted);
            }
            if let Some(sq) = rank_sq {
                let r = grid.square_rect(sq);
                outside.text(
                    egui::pos2(outer.left(), r.center().y),
                    egui::Align2::LEFT_CENTER,
                    (sq.rank() + 1).to_string(),
                    font.clone(),
                    t.text_muted,
                );
            }
        }
    }
    for i in (0u8..8).filter(|_| look.coordinates == crate::chess_theme::Coordinates::Inside) {
        let (file_sq, rank_sq) = (grid.square_of(i, 7), grid.square_of(7, i));
        let ink = |sq: Square| crate::chess_theme::rgb(palette.coordinate_ink(sq.is_light()));
        if let Some(sq) = file_sq {
            let r = grid.square_rect(sq);
            let letter = char::from(b'a'.saturating_add(sq.file())).to_string();
            painter.text(r.left_bottom() + vec2(2.0, -1.0), egui::Align2::LEFT_BOTTOM, letter, font.clone(), ink(sq));
        }
        if let Some(sq) = rank_sq {
            let r = grid.square_rect(sq);
            painter.text(r.right_top() + vec2(-2.0, 1.0), egui::Align2::RIGHT_TOP, (sq.rank() + 1).to_string(), font.clone(), ink(sq));
        }
    }
}

/// Why a control that writes in the game is off on a position that is not legal (plan A9-I6b):
/// the board has no game to write in.
pub(crate) fn illegal_reason() -> &'static str {
    tl!("The board shows a position that is not legal: correct it in the diagram editor first.")
}

/// `r`, a control off because the board shows a position that is not legal: the reason is its
/// tooltip and its accessible description ([`illegal_reason`]).
pub(crate) fn off_on_illegal(r: egui::Response) -> egui::Response {
    let why = illegal_reason();
    r.ctx.accesskit_node_builder(r.id, |node| node.set_description(why));
    r.on_disabled_hover_text(why)
}

/// The game's status line: whose move it is, check, mate. In the text colour: a diagram state's
/// green is not the side to move's, and red is only for a position that is not legal and for
/// mate (plan A9-I15, finding R4-05).
pub(crate) fn status(state: &BoardState, t: &Tokens) -> (String, Color32) {
    let alarm = t.danger_text;
    if state.is_illegal() {
        return (tl!("Not a legal position").to_string(), alarm);
    }
    let side = state.game().side_to_move();
    let plain = t.text;
    match state.game().outcome() {
        Outcome::Checkmate => (if side == Color::White { tl!("Checkmate: Black wins") } else { tl!("Checkmate: White wins") }.to_string(), alarm),
        Outcome::Stalemate => (tl!("Stalemate").to_string(), plain),
        Outcome::FiftyMoves => (tl!("Draw by the fifty-move rule").to_string(), plain),
        Outcome::Ongoing if state.game().in_check() => {
            (if side == Color::White { tl!("White to move, in check") } else { tl!("Black to move, in check") }.to_string(), plain)
        }
        Outcome::Ongoing => (if side == Color::White { tl!("White to move") } else { tl!("Black to move") }.to_string(), plain),
    }
}

/// The analysis board's accessible name: its status and the move it stands at ("Board, White to
/// move, move 7"), not the FEN a screen reader would spell out; a position that is not legal
/// has no move (plan A9-I15).
fn board_name(state: &BoardState, t: &Tokens) -> String {
    let (said, _) = status(state, t);
    if state.is_illegal() {
        return crate::i18n::fmt(tl!("Board, {state}"), &[("state", &said)]);
    }
    // The FEN's sixth field; a game always writes one.
    let fen = state.game().fen();
    let number = fen.split(' ').nth(5).unwrap_or("1");
    crate::i18n::fmt(tl!("Board, {state}, move {n}"), &[("state", &said), ("n", number)])
}

/// What a move's menu asked for.
enum MoveEdit {
    Go(NodeId),
    /// The glyph brush (T15) clicked on a move, or a glyph chosen in its menu (U1), with its glyph
    /// (White's code): on the move, or off it.
    Brush(NodeId, u16),
    /// "Remove all glyphs" in a move's menu (U1).
    ClearGlyphs(NodeId),
    /// The move's diagram mark, put on or taken off (T15).
    Diagram(NodeId),
    /// A rail tool, on what it acts on for the move.
    Tool(crate::chess_tools::Run, crate::chess_tools::Target),
    Delete(NodeId),
}

/// Least height of the notation in the Move list beside the page, in points (spec §4.1).
pub(crate) const MIN_NOTATION: f32 = 120.0;

/// Tallest the notation grows to where it is not told how tall to be.
const SHRINK_NOTATION: f32 = 180.0;

/// How far a variation is indented per level, in points; deeper levels than [`MAX_INDENT`] are
/// indented as that one, so a deep tree still leaves room for its moves.
const INDENT: usize = 12;
const MAX_INDENT: usize = 8;

/// One row of the notation: a stretch of a line, indented by how deep in variations it is.
struct Row<'a> {
    depth: usize,
    tokens: Vec<&'a Token>,
}

/// The notation's rows: each variation starts a row of its own, one level in, and the line it
/// branched from goes on in a new row after it. A `)` with nothing before it in its row closes
/// the row before instead (`(2... Nf6 3. e5))`), rather than standing alone.
fn rows<'a>(tokens: impl IntoIterator<Item = &'a Token>) -> Vec<Row<'a>> {
    let mut rows = vec![Row { depth: 0, tokens: Vec::new() }];
    let mut depth = 0usize;
    for token in tokens {
        match token {
            Token::VariationStart => {
                depth = depth.saturating_add(1);
                rows.push(Row { depth, tokens: vec![token] });
            }
            Token::VariationEnd => {
                if rows.last().is_some_and(|r| r.tokens.is_empty()) && rows.len() > 1 {
                    rows.pop();
                }
                if let Some(row) = rows.last_mut() {
                    row.tokens.push(token);
                }
                depth = depth.saturating_sub(1);
                rows.push(Row { depth, tokens: Vec::new() });
            }
            _ => {
                if let Some(row) = rows.last_mut() {
                    row.tokens.push(token);
                }
            }
        }
    }
    rows.retain(|r| !r.tokens.is_empty());
    rows
}

/// The notation: numbered moves, the move shown highlighted (and scrolled into view when it
/// changes), each one a click away; each variation on its own row, indented by its depth, smaller
/// and muted; comments in italics, a comment before a move written before it. A move's menu
/// (right-click) has the rail's structure tools, acting on that move's variation, and deletes the
/// move with what follows. `height`: exactly this tall (the Board panel, where it takes the
/// height left), or `None` to shrink to the moves up to [`SHRINK_NOTATION`]. With `brush` (the
/// glyph brush armed, T15), a click on a move puts that glyph on it or takes it off instead of
/// going to it. A move marked for a diagram has a small board after it; its menu marks it or takes
/// the mark off, and copies its line as text. Returns what the menu asked of the app. The tree's
/// menu and trail are above the moves here, unless `trail_elsewhere` (the Board tab has a row of
/// its own for them, plan A9-I0b).
pub(crate) fn notation(
    ui: &mut egui::Ui,
    t: &Tokens,
    state: &mut BoardState,
    height: Option<f32>,
    brush: Option<u16>,
    trail_elsewhere: bool,
) -> Option<BoardAction> {
    if state.is_illegal() {
        return None;
    }
    let tokens = state.tokens();
    let width = ui.available_width();
    let above = ui.cursor().top();
    if game_header(ui, t, state.game()) {
        state.open_details = true;
    }
    if !trail_elsewhere {
        let asked = crate::chess_moves_tree::header(ui, t, state, tokens.as_slice());
        crate::chess_moves_tree::apply(state, asked);
    }
    // The moves keep their least height under the game's header and the tree's (plan A8 V3):
    // when they do not fit, the panel scrolls.
    let height = height.map(|h| (h - (ui.cursor().top() - above)).max(MIN_NOTATION.min(h)));
    // The area as one named region, for assistive technology (and the tests, which measure it).
    if let Some(h) = height {
        let region = Rect::from_min_size(ui.cursor().min, vec2(width, h));
        let r = ui.interact(region, ui.scope_id().with("chess-notation"), egui::Sense::hover());
        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Unknown, true, tl!("Moves")));
    }
    crate::widgets::solid_scroll_bar(ui);
    let mut area = egui::ScrollArea::vertical().id_salt("chess-board-moves");
    area = match height {
        Some(h) => area.min_scrolled_height(h).max_height(h).auto_shrink([false, false]),
        None => area.max_height(SHRINK_NOTATION).auto_shrink([false, true]),
    };
    let mut edit = None;
    let mut action = None;
    let current = state.game().current();
    let reveal = state.revealed != Some((current, state.game().revision()));
    let look = crate::chess_figurines::list_look(ui.ctx());
    area.show(ui, |ui| {
        if tokens.iter().all(|t| !matches!(t, Token::Move { .. })) {
            ui.label(egui::RichText::new(tl!("Play a move: click a piece, then where it goes, or drag it there.")).small().color(t.text_muted));
            return;
        }
        look.size.apply(ui.style_mut());
        ui.spacing_mut().item_spacing.y = 2.0;
        // Folded variations (plan A8 V3): never the one the move shown is in.
        let open: HashSet<NodeId> = crate::chess_moves_tree::variations_holding(state.game(), current).into_iter().collect();
        let (shown, hidden) = crate::chess_moves_tree::fold(tokens.as_slice(), &state.folded, state.main_only, &open);
        let mut cx = MoveCx { current, reveal, brush, edit: None, action: None, hidden, toggle: None };
        match look.layout {
            crate::chess_figurines::ListLayout::Flow => flow(ui, t, state, &shown, &mut cx),
            crate::chess_figurines::ListLayout::Columns => columns(ui, t, state, &shown, &mut cx),
        }
        edit = cx.edit;
        action = cx.action;
        if let Some(node) = cx.toggle
            && !state.folded.remove(&node)
        {
            state.folded.insert(node);
        }
    });
    state.revealed = Some((current, state.game().revision()));
    if let Some(e) = edit {
        state.selected = None;
        state.promotion = None;
        match e {
            MoveEdit::Go(node) => state.walk(|game| game.go_to_node(node)),
            MoveEdit::Brush(node, code) => crate::chess_annotate::brush_glyph(state, node, code),
            MoveEdit::ClearGlyphs(node) => crate::chess_annotate::clear_glyphs_at(state, node),
            MoveEdit::Diagram(node) => {
                let mut full = false;
                state.edit(|s| {
                    full = !s.game_mut()?.toggle_diagram(node);
                    (!full).then_some(ChessEdit::Diagram)
                });
                state.message = full.then(|| tl!("Not marked: this move has as many glyphs as it can take.").to_owned());
            }
            MoveEdit::Tool(run, target) => run(state, target),
            MoveEdit::Delete(node) => {
                state.edit(|s| {
                    s.game_mut()?.delete(node);
                    Some(ChessEdit::DeleteMoves)
                });
            }
        }
    }
    action
}

/// The result after the main line, named for assistive technology.
fn result_label(ui: &mut egui::Ui, t: &Tokens, game: &Game) {
    let result = result_text(game);
    let r = ui.label(egui::RichText::new(&result).monospace().strong().color(t.text));
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, crate::i18n::fmt(tl!("Result: {result}"), &[("result", &result)])));
}

/// A move's quality sign as a chip of its colour with the sign on it (plan HC12): never colour
/// alone. Its name is on hover only: the move's own name already says the sign, and a second
/// "Good move" would stand beside the glyph palette's.
fn quality_chip(ui: &mut egui::Ui, code: u16, small: bool) {
    let Some((fill, ink, sign)) = quality_colors(code) else { return };
    let font = if small { egui::FontId::monospace(10.5) } else { egui::FontId::monospace(12.0) };
    let galley = ui.painter().layout_no_wrap(sign.to_owned(), font, ink);
    let size = galley.size() + vec2(8.0, 2.0);
    let (rect, r) = ui.allocate_exact_size(size, egui::Sense::hover());
    ui.painter().rect_filled(rect, 4.0, fill);
    ui.painter().galley(rect.center() - galley.size() / 2.0, galley, ink);
    r.on_hover_text(crate::chess_annotate::nag_name(code).unwrap_or(sign));
}

/// A quality sign's chip: its fill, the sign's colour on it and the sign. Each pair reads at
/// 4.5:1 or more (tested).
pub(crate) fn quality_colors(code: u16) -> Option<(Color32, Color32, &'static str)> {
    let white = Color32::WHITE;
    let black = Color32::BLACK;
    Some(match code {
        1 => (Color32::from_rgb(25, 120, 25), white, "!"),
        3 => (Color32::from_rgb(0, 90, 0), white, "!!"),
        5 => (Color32::from_rgb(30, 90, 200), white, "!?"),
        6 => (Color32::from_rgb(230, 190, 0), black, "?!"),
        2 => (Color32::from_rgb(230, 110, 0), black, "?"),
        4 => (Color32::from_rgb(200, 30, 30), white, "??"),
        _ => return None,
    })
}

/// After a move with drawings: a dot of each of their colours (plan HC12), named by how many
/// arrows and rings they are. Whether the pointer is over it.
fn drawings_dot(ui: &mut egui::Ui, marks: &[Mark], small: bool) -> bool {
    let mut colours: Vec<Color32> = Vec::new();
    for m in marks {
        let c = m.color.color32();
        if !colours.contains(&c) {
            colours.push(c);
        }
    }
    let radius = if small { 3.0 } else { 3.5 };
    let width = colours.len().max(1) as f32 * (radius * 2.0 + 1.5) + 2.0;
    let (rect, r) = ui.allocate_exact_size(vec2(width, radius * 2.0 + 4.0), egui::Sense::hover());
    for (i, c) in colours.iter().enumerate() {
        let x = rect.left() + 1.0 + radius + i as f32 * (radius * 2.0 + 1.5);
        ui.painter().circle_filled(egui::pos2(x, rect.center().y), radius, c.to_opaque());
    }
    let arrows = marks.iter().filter(|m| m.from != m.to).count();
    let rings = marks.len() - arrows;
    let name = drawings_name(arrows, rings);
    let r = r.on_hover_text(tl!("Shown on the board while the pointer is here"));
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, &name));
    r.hovered()
}

/// "2 arrows, 1 ring".
pub(crate) fn drawings_name(arrows: usize, rings: usize) -> String {
    let mut parts = Vec::new();
    match arrows {
        0 => {}
        1 => parts.push(tl!("1 arrow").to_owned()),
        n => parts.push(crate::i18n::fmt(tl!("{n} arrows"), &[("n", &n.to_string())])),
    }
    match rings {
        0 => {}
        1 => parts.push(tl!("1 ring").to_owned()),
        n => parts.push(crate::i18n::fmt(tl!("{n} rings"), &[("n", &n.to_string())])),
    }
    parts.join(", ")
}

/// The game's result as books print it: `1-0`, `0-1`, `½-½` or `*`.
pub(crate) fn result_text(game: &Game) -> String {
    match game.result().as_str() {
        "1/2-1/2" => "½-½".to_owned(),
        other => other.to_owned(),
    }
}

/// The game's header (plan HC10): the players, each with their Elo, then the event, site, date
/// and round, each only when it is known ([`Game::header`]). No line when nothing is.
pub(crate) fn header_lines(game: &Game) -> Vec<String> {
    let header = game.header();
    let player = |name: &Option<String>, elo: &Option<String>| {
        name.as_ref().map(|name| match elo {
            Some(elo) => format!("{name} ({elo})"),
            None => name.clone(),
        })
    };
    let mut lines = Vec::new();
    match (player(&header.white, &header.white_elo), player(&header.black, &header.black_elo)) {
        (Some(w), Some(b)) => lines.push(format!("{w} – {b}")),
        (Some(one), None) | (None, Some(one)) => lines.push(one),
        (None, None) => {}
    }
    let round = header.round.as_ref().map(|r| crate::i18n::fmt(tl!("round {round}"), &[("round", r)]));
    let place: Vec<String> = [header.event, header.site, header.date].into_iter().flatten().chain(round).collect();
    if !place.is_empty() {
        lines.push(place.join(" · "));
    }
    lines
}

/// The header above the notation, when the game has one: a click opens Game details. Whether it
/// was clicked.
fn game_header(ui: &mut egui::Ui, t: &Tokens, game: &Game) -> bool {
    let lines = header_lines(game);
    if lines.is_empty() {
        return false;
    }
    // Painted, not labels: the header is one control, named once for assistive technology.
    let width = ui.available_width();
    let fonts: Vec<(egui::FontId, Color32)> =
        (0..lines.len()).map(|i| if i == 0 { (theme::semibold(13.0), t.text) } else { (egui::FontId::proportional(11.5), t.text_muted) }).collect();
    let heights: Vec<f32> = fonts.iter().map(|(f, _)| ui.fonts_mut(|fo| fo.row_height(f)) + 1.0).collect();
    let (rect, r) = ui.allocate_exact_size(vec2(width, heights.iter().sum()), egui::Sense::click());
    let mut y = rect.top();
    for ((line, (font, colour)), h) in lines.iter().zip(&fonts).zip(&heights) {
        crate::widgets::paint_left(ui, egui::pos2(rect.left(), y + h / 2.0), line, font.clone(), *colour, width);
        y += h;
    }
    let r = r.on_hover_text(tl!("Game details"));
    let spoken = format!("{}: {}", tl!("Game details"), lines.join(". "));
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &spoken));
    if r.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    ui.add_space(2.0);
    r.clicked()
}

/// What the notation's moves are drawn with and asked for this frame.
struct MoveCx {
    current: NodeId,
    reveal: bool,
    brush: Option<u16>,
    edit: Option<MoveEdit>,
    action: Option<BoardAction>,
    /// The folded variations' hidden moves, by their first move; and the variation whose fold
    /// was clicked (plan A8 V3).
    hidden: HashMap<NodeId, usize>,
    toggle: Option<NodeId>,
}

/// The notation as running text: a row per stretch of a line, variations indented by depth.
/// Rows of running text further than this from the part in view are not built (plan A8 V3), in
/// points.
const ROW_OVERSCAN: f32 = 160.0;

/// A row of running text with more moves than this is cut into rows of about this many, each
/// starting at a White move, so a long line is built only where it shows (plan A8 V3).
const ROW_MOVES: usize = 32;

/// `rows` with each one longer than [`ROW_MOVES`] moves cut before a White move once it has that
/// many; the rows after a cut keep the depth.
fn split_long(rows: Vec<Row<'_>>) -> Vec<Row<'_>> {
    let mut out = Vec::with_capacity(rows.len());
    for row in rows {
        if row.tokens.iter().filter(|t| matches!(t, Token::Move { .. })).count() <= ROW_MOVES {
            out.push(row);
            continue;
        }
        let mut part = Row { depth: row.depth, tokens: Vec::new() };
        let mut moves = 0usize;
        for token in row.tokens {
            if let Token::Move { color, .. } = token {
                if *color == Color::White && moves >= ROW_MOVES {
                    out.push(std::mem::replace(&mut part, Row { depth: row.depth, tokens: Vec::new() }));
                    moves = 0;
                }
                moves += 1;
            }
            part.tokens.push(token);
        }
        if !part.tokens.is_empty() {
            out.push(part);
        }
    }
    out
}

/// The notation as running text. Rows out of view take the height they had the frame before and
/// are not built, while the list is laid out as it was then (the same game, folds and width): a
/// 10,000-move game costs what its visible rows cost (plan A8 V3). The row holding the move shown
/// is always built, so it can scroll into view.
fn flow(ui: &mut egui::Ui, t: &Tokens, state: &mut BoardState, tokens: &[&Token], cx: &mut MoveCx) {
    let rows = split_long(rows(tokens.iter().copied()));
    let ends_main = rows.last().is_some_and(|r| r.depth == 0);
    let last = rows.len().saturating_sub(1);
    let key = {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        state.game().revision().hash(&mut h);
        let mut folded: Vec<NodeId> = state.folded.iter().copied().collect();
        folded.sort_unstable();
        folded.hash(&mut h);
        state.main_only.hash(&mut h);
        rows.len().hash(&mut h);
        ui.available_width().to_bits().hash(&mut h);
        ui.text_style_height(&egui::TextStyle::Body).to_bits().hash(&mut h);
        h.finish()
    };
    let id = ui.scope_id().with("chess-row-heights");
    let known = ui.ctx().data(|d| d.get_temp::<(u64, std::sync::Arc<Vec<f32>>)>(id)).filter(|(k, _)| *k == key).map(|(_, h)| h);
    let visible = ui.clip_rect().expand2(vec2(0.0, ROW_OVERSCAN));
    let gap = ui.spacing().item_spacing.y;
    let mut heights = Vec::with_capacity(rows.len());
    for (i, row) in rows.into_iter().enumerate() {
        let top = ui.cursor().top();
        let holds_current = row.tokens.iter().any(|t| matches!(t, Token::Move { node, .. } if *node == cx.current));
        let skip = known
            .as_ref()
            .and_then(|h| h.get(i).copied())
            .filter(|h| h.is_finite() && !holds_current && (top + h < visible.top() || top > visible.bottom()));
        if let Some(h) = skip {
            ui.allocate_space(vec2(ui.available_width(), h));
            heights.push(h);
            continue;
        }
        flow_row(ui, t, state, &row, cx, i == last && ends_main);
        heights.push((ui.cursor().top() - top - gap).max(0.0));
    }
    ui.ctx().data_mut(|d| d.insert_temp(id, (key, std::sync::Arc::new(heights))));
    // The result, after the main line (plan HC10), on a row of its own when a variation ends
    // the notation.
    if !ends_main {
        result_label(ui, t, state.game());
    }
}

/// One row of running text, indented by its depth; `result`: the game's result after it.
fn flow_row(ui: &mut egui::Ui, t: &Tokens, state: &mut BoardState, row: &Row<'_>, cx: &mut MoveCx, result: bool) {
    let indent = i8::try_from(row.depth.min(MAX_INDENT).saturating_mul(INDENT)).unwrap_or(i8::MAX);
    // A row starting a variation: its first move, which folds and unfolds it (plan A8 V3).
    let starts = match (row.tokens.first(), row.tokens.get(1)) {
        (Some(Token::VariationStart), Some(Token::Move { node, .. })) => Some(*node),
        _ => None,
    };
    let frame = egui::Frame::NONE.inner_margin(egui::Margin { left: indent, ..egui::Margin::ZERO }).show(ui, |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            let small = row.depth > 0;
            // Deeper than the indent shows: the level, written.
            if row.depth > MAX_INDENT {
                ui.label(egui::RichText::new(format!("N{}", row.depth)).small().color(t.text_faint));
            }
            for (k, token) in row.tokens.iter().enumerate() {
                if k == 0
                    && let Some(first) = starts
                {
                    let folded = cx.hidden.contains_key(&first);
                    let (icon, name) =
                        if folded { ("chevron-right", tl!("Expand this variation")) } else { ("chevron-down", tl!("Collapse this variation")) };
                    // Under the variation's own id: every chevron has the same name.
                    if ui.push_id(("chess-fold", first), |ui| crate::icons::button(ui, icon, 18.0, false, name).clicked()).inner {
                        cx.toggle = Some(first);
                    }
                }
                if matches!(token, Token::VariationEnd)
                    && let Some(n) = starts.and_then(|first| cx.hidden.get(&first))
                {
                    let text = crate::i18n::fmt(tl!("— {n} more moves"), &[("n", &n.to_string())]);
                    ui.label(egui::RichText::new(text).small().color(t.text_faint));
                }
                token_item(ui, t, state, token, small, cx);
            }
            if result {
                result_label(ui, t, state.game());
            }
        });
    });
    // A bar along each variation's rows, so its extent shows without colour.
    if row.depth > 0 {
        let r = frame.response.rect;
        let x = r.left() + f32::from(indent) - 5.0;
        ui.painter().vline(x, r.y_range(), egui::Stroke::new(2.0, t.border));
    }
}

/// One token of the notation: a move with its number when it has one, a comment, a parenthesis.
fn token_item(ui: &mut egui::Ui, t: &Tokens, state: &mut BoardState, token: &Token, small: bool, cx: &mut MoveCx) {
    match token {
        Token::Move { node, number, color, numbered, san, nags, .. } => {
            if *numbered {
                let n = if *color == Color::White { format!("{number}.") } else { format!("{number}...") };
                ui.label(egui::RichText::new(n).small().color(t.text_faint));
            }
            move_item(ui, t, state, *node, san, nags, small, cx);
        }
        // A comment with only drawings has no text to show.
        Token::Comment { text, .. } if text.is_empty() => {}
        // A comment before its move (plan HC12): set in, upright and fainter, so it reads apart
        // from the comment on the move before.
        Token::Comment { text, before: true, .. } => {
            ui.add_space(6.0);
            ui.label(egui::RichText::new(text).small().color(t.text_faint));
        }
        Token::Comment { text, .. } => {
            ui.label(egui::RichText::new(text).italics().small().color(t.text_muted));
        }
        Token::VariationStart => {
            ui.label(egui::RichText::new("(").small().color(t.text_faint));
        }
        Token::VariationEnd => {
            ui.label(egui::RichText::new(")").small().color(t.text_faint));
        }
    }
}

/// A move of the notation: its button (figurine, letters or SAN), its quality chips, its
/// drawings' dot, its other glyphs and diagram mark; a click goes to it (or brushes a glyph on
/// it), and its menu has the structure tools, glyphs, the diagram mark, copying and deleting.
#[allow(clippy::too_many_arguments)]
fn move_item(ui: &mut egui::Ui, t: &Tokens, state: &mut BoardState, node: NodeId, san: &str, nags: &[u16], small: bool, cx: &mut MoveCx) {
    let ctx = ui.ctx().clone();
    let glyph_text = glyphs(nags, |s| crate::chess_annotate::drawable(&ctx, s));
    // The move's quality signs go in chips after it (plan HC12); its name keeps them.
    let others: Vec<u16> = nags.iter().copied().filter(|c| !(1..=6).contains(c)).collect();
    let shown_glyphs = glyphs(&others, |s| crate::chess_annotate::drawable(&ctx, s));
    let tint = state.fresh.tint(state.game(), node, ui.ctx());
    // The piece as a figurine, in letters or as SAN (plan HC8).
    let r = crate::chess_figurines::move_button(ui, san, &shown_glyphs, &glyph_text, node == cx.current, small, t.text_muted, tint);
    move_preview(ui, state, node, &r);
    for &code in nags.iter().filter(|c| (1..=6).contains(*c)) {
        quality_chip(ui, code, small);
    }
    if !state.game().drawings(node).is_empty() && drawings_dot(ui, &state.marks_of(node), small) {
        state.hovered_drawings = Some((node, ui.ctx().cumulative_pass_nr()));
    }
    if node == cx.current && cx.reveal {
        r.scroll_to_me_animation(None, egui::style::ScrollAnimation::none());
    }
    glyphs_after(ui, t, nags, small);
    if crate::chess_figurines::badges(ui.ctx())
        && let Some(badges) = state.badges(node)
    {
        badges_after(ui, t, &badges);
    }
    if state.game().has_diagram(node) {
        let name = crate::i18n::fmt(tl!("Diagram after {move}"), &[("move", &crate::chess_tools::move_name(state.game(), node))]);
        let d = ui.add(crate::icons::image("grid-3x3", 12.0, t.text_muted).sense(egui::Sense::hover())).on_hover_text(&name);
        d.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, &name));
    }
    if r.clicked() {
        cx.edit = Some(match cx.brush {
            Some(code) => MoveEdit::Brush(node, code),
            None => MoveEdit::Go(node),
        });
    }
    r.context_menu(|ui| {
        if let Some((run, target)) = crate::chess_tools::move_menu(ui, state, node) {
            cx.edit = Some(MoveEdit::Tool(run, target));
            ui.close();
        }
        ui.separator();
        // The glyphs, on this move (U1).
        if let Some(code) = crate::chess_annotate::glyph_menu(ui, state, node) {
            cx.edit = Some(if code == crate::chess_annotate::CLEAR { MoveEdit::ClearGlyphs(node) } else { MoveEdit::Brush(node, code) });
            ui.close();
        }
        ui.separator();
        let marked = state.game().has_diagram(node);
        if ui.add(egui::Button::new(tl!("Diagram here")).selected(marked)).clicked() {
            cx.edit = Some(MoveEdit::Diagram(node));
            ui.close();
        }
        let item = |ui: &mut egui::Ui, label: &str| crate::widgets::menu_entry(ui, true, egui::Button::new(label)).clicked();
        if item(ui, tl!("Copy line with figurines")) {
            cx.action = Some(BoardAction::CopyLine(state.game().line_text(node, true)));
        }
        if item(ui, tl!("Copy line (letters)")) {
            cx.action = Some(BoardAction::CopyLine(state.game().line_text(node, false)));
        }
        ui.separator();
        if item(ui, tl!("Delete from this move")) {
            cx.edit = Some(MoveEdit::Delete(node));
        }
        if item(ui, tl!("New game from this position")) {
            crate::chess_collection::ask_new_game_from(ui.ctx(), node);
        }
    });
}

/// How long the pointer rests on a move before its position shows (plan HC13; on the page too,
/// A9-N1b).
pub(crate) const PREVIEW_DELAY: f64 = 0.4;
/// The preview's side, in points.
pub(crate) const PREVIEW_SIDE: f32 = 168.0;

/// Where the move whose position the keyboard closed is kept.
fn preview_closed_id() -> egui::Id {
    egui::Id::unique("chess-move-preview-closed")
}

/// Where the move whose position the keyboard shows is kept, with its window and the pass.
fn preview_shown_id() -> egui::Id {
    egui::Id::unique("chess-move-preview-shown")
}

/// Esc closes the position the keyboard shows on a move of the main window, taken out of the raw
/// `events` before the rail, which has an Esc of its own, or egui, which takes the focus away on it.
pub(crate) fn take_preview_escape(ctx: &egui::Context, events: &mut Vec<egui::Event>) {
    let Some((node, window, pass)) = ctx.data(|d| d.get_temp::<(NodeId, egui::ViewportId, u64)>(preview_shown_id())) else { return };
    if window != egui::ViewportId::ROOT || pass.saturating_add(1) < ctx.cumulative_pass_nr() {
        return;
    }
    let before = events.len();
    events.retain(|e| !matches!(e, egui::Event::Key { key: Key::Escape, pressed: true, modifiers, .. } if modifiers.is_none()));
    if events.len() != before {
        ctx.data_mut(|d| d.insert_temp(preview_closed_id(), node));
    }
}

/// The position after move `node` in a tooltip (plan HC13): once the pointer has rested on the
/// move for [`PREVIEW_DELAY`], or at once while the move has the keyboard focus; in the boards'
/// theme and pieces, its move marked, the board shown left as it is. Off in Preferences.
///
/// Esc closes the one the keyboard opened and leaves the keyboard on the move (plan A9-I10, WCAG
/// 1.4.13, finding R5-09): egui would take the focus away on Esc, so while the preview shows the
/// move keeps Esc for itself; the move keeps the preview closed until the keyboard leaves it.
fn move_preview(ui: &egui::Ui, state: &BoardState, node: NodeId, r: &egui::Response) {
    let ctx = ui.ctx();
    if !crate::chess_figurines::preview_on(ctx) {
        return;
    }
    let pass = ctx.cumulative_pass_nr();
    let closed = preview_closed_id();
    if r.has_focus() {
        if ctx.data(|d| d.get_temp::<NodeId>(closed)) == Some(node) {
            ctx.memory_mut(|m| m.set_focus_lock_filter(r.id, egui::EventFilter::default()));
            return;
        }
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
            ctx.data_mut(|d| d.insert_temp(closed, node));
            ctx.memory_mut(|m| m.set_focus_lock_filter(r.id, egui::EventFilter::default()));
            return;
        }
        let window = ctx.viewport_id();
        ctx.data_mut(|d| d.insert_temp(preview_shown_id(), (node, window, pass)));
        // The next Esc closes the preview, not the focus.
        ctx.memory_mut(|m| m.set_focus_lock_filter(r.id, egui::EventFilter { escape: true, ..Default::default() }));
    } else if ctx.data(|d| d.get_temp::<NodeId>(closed)) == Some(node) {
        ctx.data_mut(|d| d.remove::<NodeId>(closed));
    }
    let key = egui::Id::unique("chess-move-preview-hover");
    let now = ctx.input(|i| i.time);
    let hovered_since = ctx.data(|d| d.get_temp::<(NodeId, f64)>(key));
    let show = if r.hovered() {
        let since = match hovered_since {
            Some((n, t)) if n == node => t,
            _ => {
                ctx.data_mut(|d| d.insert_temp(key, (node, now)));
                now
            }
        };
        let waited = now - since;
        if waited < PREVIEW_DELAY {
            ctx.request_repaint_after(std::time::Duration::from_secs_f64((PREVIEW_DELAY - waited).max(0.0)));
        }
        waited >= PREVIEW_DELAY
    } else {
        if hovered_since.is_some_and(|(n, _)| n == node) {
            ctx.data_mut(|d| d.remove::<(NodeId, f64)>(key));
        }
        r.has_focus()
    };
    if !show {
        return;
    }
    let Some(tex) = preview_texture(ctx, state, node) else { return };
    let name = crate::i18n::fmt(tl!("Position after {move}"), &[("move", &crate::chess_tools::move_name(state.game(), node))]);
    egui::Tooltip::for_widget(r).show(|ui| {
        let resp = ui.add(egui::Image::new(&tex).fit_to_exact_size(vec2(PREVIEW_SIDE, PREVIEW_SIDE)));
        if let Some((from, to)) = state.game().move_at(node) {
            // Marked as the board marks it, the piece drawn again over the mark.
            let (palette, look, painter) = (crate::chess_theme::current(ui.ctx()), crate::chess_theme::look(ui.ctx()), ui.painter());
            let frame = state.frame(resp.rect);
            let (a, b) = (frame.square_rect(from), frame.square_rect(to));
            crate::chess_theme::paint_last_move(painter, palette, look, a, b);
            let placement = state.game().fen_at(node).map(|fen| *fen.placement());
            if let (Some(placement), Some(sprites)) = (placement, state.sprites_cut()) {
                for sq in [from, to] {
                    if let Some(piece) = placement.get(sq) {
                        painter.image(sprites.id(), frame.square_rect(sq), sprite_uv(piece), Color32::WHITE);
                    }
                }
            }
            crate::chess_theme::paint_last_move_arrow(painter, palette, look, a, b);
        }
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, &name));
    });
}

/// The preview's picture of the position after `node`, drawn once per position, theme, pieces and
/// side.
fn preview_texture(ctx: &egui::Context, state: &BoardState, node: NodeId) -> Option<TextureHandle> {
    let fen = state.game().fen_at(node)?;
    let (theme, pieces) = picture_look(ctx);
    let stamp = format!("{fen}|{theme}|{pieces}|{}", state.flipped);
    let cache = egui::Id::unique("chess-move-preview-picture");
    if let Some((s, tex)) = ctx.data(|d| d.get_temp::<(String, TextureHandle)>(cache))
        && s == stamp
    {
        return Some(tex);
    }
    let tex = position_picture(ctx, fen.placement(), state.flipped)?;
    ctx.data_mut(|d| d.insert_temp(cache, (stamp, tex.clone())));
    Some(tex)
}

/// What [`position_picture`] draws with: the boards' theme and the pieces' generation. A picture
/// kept from another look is drawn again.
pub(crate) fn picture_look(ctx: &egui::Context) -> (&'static str, u64) {
    (crate::chess_theme::current(ctx).id, crate::chess_editor::pieces_generation())
}

/// Position `placement` as a move's preview shows it (plan HC13; a move printed on the page too,
/// plan A9-N1b): [`PREVIEW_SIDE`] points a side, in the boards' theme and pieces, with no border
/// or coordinates, Black at the foot when `flipped`. `None` while the board's pieces are not
/// loaded (they are while the previews are on) and when it cannot be drawn.
pub(crate) fn position_picture(ctx: &egui::Context, placement: &Placement, flipped: bool) -> Option<TextureHandle> {
    let pieces = crate::chess_figurines::board_pieces(ctx)?;
    let palette = crate::chess_theme::current(ctx);
    let style = crate::chess_theme::style(ctx, BoardStyle { border: 0.0, coordinates: false, flipped, ..BoardStyle::default() });
    let px = (PREVIEW_SIDE * ctx.pixels_per_point()).round() as u32;
    let (w, h, rgba) = match palette.texture.filter(|t| *t != Texture::Hatched) {
        Some(kind) => textured_rgba(placement, &pieces, &style, px, kind, palette, &mut None).ok()?,
        None => pdfcraft_engine::chess::office::diagram_rgba(placement, &pieces, &style, px).ok()?,
    };
    let (w, h) = (usize::try_from(w).ok()?, usize::try_from(h).ok()?);
    (rgba.len() == w.checked_mul(h)?.checked_mul(4)?).then_some(())?;
    Some(ctx.load_texture("chess-move-preview", egui::ColorImage::from_rgba_premultiplied([w, h], &rgba), egui::TextureOptions::LINEAR))
}

/// A row of the column layout (plan HC9): a move number with White's and Black's moves, or what
/// breaks the table (comments and variations), drawn as running text across it.
enum ColItem<'a> {
    Pair { number: u32, white: Option<&'a Token>, black: Option<&'a Token> },
    Break(Vec<&'a Token>),
}

/// The main line's moves paired by number, and what comes between them as breaks: a comment on
/// the main line, or a variation with all it holds. A Black move after a break starts its own
/// pair, with no White move (shown "…").
fn column_items<'a>(tokens: &[&'a Token]) -> Vec<ColItem<'a>> {
    let mut items: Vec<ColItem<'_>> = Vec::new();
    let mut held: Vec<&Token> = Vec::new();
    let mut depth = 0usize;
    for &token in tokens {
        match token {
            Token::VariationStart => {
                depth = depth.saturating_add(1);
                held.push(token);
            }
            Token::VariationEnd => {
                held.push(token);
                depth = depth.saturating_sub(1);
            }
            Token::Comment { text, .. } if depth == 0 && text.is_empty() => {}
            Token::Move { number, color, .. } if depth == 0 => {
                if !held.is_empty() {
                    items.push(ColItem::Break(std::mem::take(&mut held)));
                }
                match (color, items.last_mut()) {
                    (Color::Black, Some(ColItem::Pair { number: n, white: Some(_), black: b @ None })) if *n == *number => *b = Some(token),
                    (Color::White, _) => items.push(ColItem::Pair { number: *number, white: Some(token), black: None }),
                    (Color::Black, _) => items.push(ColItem::Pair { number: *number, white: None, black: Some(token) }),
                }
            }
            _ => held.push(token),
        }
    }
    if !held.is_empty() {
        items.push(ColItem::Break(held));
    }
    items
}

/// Whether column item `item` holds move `node`.
fn item_holds(item: &ColItem<'_>, node: NodeId) -> bool {
    let is = |t: &&Token| matches!(t, Token::Move { node: n, .. } if *n == node);
    match item {
        ColItem::Pair { white, black, .. } => white.iter().chain(black.iter()).any(is),
        ColItem::Break(held) => held.iter().any(is),
    }
}

/// The notation in columns (plan HC9): number, White, Black; a comment or a variation breaks the
/// table and runs across it, and the table resumes after it. Items out of view take the height
/// they had the frame before and are not built, as in [`flow`] (plan A9-I0b, finding R8-07: every
/// row was built every frame); the item holding the move shown is always built.
fn columns(ui: &mut egui::Ui, t: &Tokens, state: &mut BoardState, tokens: &[&Token], cx: &mut MoveCx) {
    let items = column_items(tokens);
    let number_width = ui.text_style_height(&egui::TextStyle::Body) * 2.6;
    let cell = ((ui.available_width() - number_width) / 2.0).max(48.0);
    let key = {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        state.game().revision().hash(&mut h);
        let mut folded: Vec<NodeId> = state.folded.iter().copied().collect();
        folded.sort_unstable();
        folded.hash(&mut h);
        state.main_only.hash(&mut h);
        items.len().hash(&mut h);
        ui.available_width().to_bits().hash(&mut h);
        ui.text_style_height(&egui::TextStyle::Body).to_bits().hash(&mut h);
        h.finish()
    };
    let id = ui.scope_id().with("chess-column-heights");
    let known = ui.ctx().data(|d| d.get_temp::<(u64, std::sync::Arc<Vec<f32>>)>(id)).filter(|(k, _)| *k == key).map(|(_, h)| h);
    let visible = ui.clip_rect().expand2(vec2(0.0, ROW_OVERSCAN));
    let gap = ui.spacing().item_spacing.y;
    let mut heights = Vec::with_capacity(items.len());
    for (i, item) in items.iter().enumerate() {
        let top = ui.cursor().top();
        let skip = known
            .as_ref()
            .and_then(|h| h.get(i).copied())
            .filter(|h| h.is_finite() && (top + h < visible.top() || top > visible.bottom()) && !item_holds(item, cx.current));
        if let Some(h) = skip {
            ui.allocate_space(vec2(ui.available_width(), h));
            heights.push(h);
            continue;
        }
        match item {
            ColItem::Pair { number, white, black } => {
                let row = ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    let (r, _) = ui.allocate_exact_size(vec2(number_width, 1.0), egui::Sense::hover());
                    for side in [white, black] {
                        // Each cell exactly `cell` wide, its top on the row's top.
                        ui.allocate_ui_with_layout(vec2(cell, 0.0), egui::Layout::left_to_right(egui::Align::Min), |ui| {
                            ui.set_min_width(cell);
                            ui.set_max_width(cell);
                            ui.spacing_mut().item_spacing.x = 4.0;
                            match side {
                                Some(Token::Move { node, san, nags, .. }) => move_item(ui, t, state, *node, san, nags, false, cx),
                                _ if black.is_some() && white.is_none() => {
                                    ui.label(egui::RichText::new("…").color(t.text_faint));
                                }
                                _ => {}
                            }
                        });
                    }
                    r.left()
                });
                // The number, in the middle of the row's height once the moves are laid out.
                ui.painter().text(
                    egui::pos2(row.inner, row.response.rect.center().y),
                    egui::Align2::LEFT_CENTER,
                    format!("{number}."),
                    egui::TextStyle::Small.resolve(ui.style()),
                    t.text_faint,
                );
            }
            ColItem::Break(held) => {
                egui::Frame::NONE.inner_margin(egui::Margin { left: 6, top: 2, bottom: 2, ..egui::Margin::ZERO }).show(ui, |ui| {
                    for row in rows(held.iter().copied()) {
                        flow_row(ui, t, state, &row, cx, false);
                    }
                });
            }
        }
        heights.push((ui.cursor().top() - top - gap).max(0.0));
    }
    ui.ctx().data_mut(|d| d.insert_temp(id, (key, std::sync::Arc::new(heights))));
    // The result on a row of its own, under the table or the break that ends it.
    result_label(ui, t, state.game());
}

/// How glyph `code` is named in an undo step or a capture's chips (whatever the fonts). The
/// slight advantages (⩲ ⩱) are written `+=` and `=+`, as books set them in text: the interface
/// fonts lack the two signs. A painted sign, and an assessment without one, by its name.
pub(crate) fn nag_text(code: u16) -> String {
    match code {
        14 => "+=".to_owned(),
        15 => "=+".to_owned(),
        _ => match crate::chess_annotate::seen(code, |_| true) {
            crate::chess_annotate::Seen::Text(text) => text,
            crate::chess_annotate::Seen::Icon(_) | crate::chess_annotate::Seen::Name(_) => {
                crate::chess_annotate::nag_name(code).map_or_else(|| format!("${code}"), str::to_owned)
            }
        },
    }
}

/// How a move's glyphs read after it: `!`, `?` and the like glued on, the others after a space;
/// each as [`crate::chess_annotate::face`] shows it with the fonts `drawable` describes. The
/// diagram mark is not among them (the notation draws a small board for it), nor the glyphs
/// painted or named after the move ([`glyphs_after`]).
fn glyphs(nags: &[u16], mut drawable: impl FnMut(&str) -> bool) -> String {
    let mut out = String::new();
    for &code in nags.iter().filter(|&&c| !pdfcraft_engine::chess::pdfcraft_chess::nag::is_diagram(c)) {
        let crate::chess_annotate::Seen::Text(text) = crate::chess_annotate::seen(code, &mut drawable) else { continue };
        if !(1..=6).contains(&code) {
            out.push(' ');
        }
        out.push_str(&text);
    }
    out
}

/// After a move's label in the notation: its painted signs, then its assessments without a sign
/// by name, small and muted, each with its `$n` as the tooltip (see `chess_annotate`'s notes).
/// The badges of a game's moves, by move ([`shown_tokens`]).
type Badges = std::sync::Arc<HashMap<NodeId, MoveBadges>>;

/// The clock and the evaluation a move's comment commands give (`[%clk]` or `[%emt]`, `[%eval]`),
/// as its badges show them (plan A9-F7).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct MoveBadges {
    pub clock: Option<String>,
    pub eval: Option<String>,
}

/// `game`'s tokens as the notation shows them, each comment as its prose (plan A9-F7, R6-01: a
/// lichess game has a clock in every move's comment, and each move used to read as commented,
/// the command in italics), and the badges of the moves whose comments have a clock or an
/// evaluation. The game keeps the comments whole, and its PGN writes them back.
pub(crate) fn shown_tokens(game: &Game) -> (Vec<Token>, HashMap<NodeId, MoveBadges>) {
    use pdfcraft_engine::chess::pdfcraft_chess::pgn;
    let mut tokens = game.tokens();
    let mut badges = HashMap::new();
    for token in &mut tokens {
        let Token::Comment { node, text, before } = token else { continue };
        // Every command starts with a bracket (`[%clk …]`, ChessBase's `[#]`).
        if !text.contains('[') {
            continue;
        }
        let (prose, commands) = pgn::split_commands(text);
        if !*before {
            let found = MoveBadges { clock: pgn::shown_clock(&commands), eval: pgn::shown_eval(&commands) };
            if found != MoveBadges::default() {
                badges.insert(*node, found);
            }
        }
        *text = prose;
    }
    // A Black move is numbered after what is not a move (plan A9-F7): a comment now empty no
    // longer shows, so the move after it reads on from the White move (`1. e4 e5`, not
    // `1. e4 1... e5`), as after no comment.
    let mut after_move = false;
    for token in &mut tokens {
        match token {
            Token::Comment { text, .. } if text.is_empty() => {}
            Token::Move { color, numbered, .. } => {
                if *color == Color::Black {
                    *numbered = !after_move;
                }
                after_move = true;
            }
            _ => after_move = false,
        }
    }
    (tokens, badges)
}

/// A move's clock and evaluation (plan A9-F7), small and muted after its glyphs, when the
/// preference shows them; each named in its tooltip and for assistive technology.
fn badges_after(ui: &mut egui::Ui, t: &Tokens, badges: &MoveBadges) {
    let parts = [(badges.eval.as_deref(), tl!("Evaluation: {value}"), "value"), (badges.clock.as_deref(), tl!("Clock: {time}"), "time")];
    for (text, name, key) in parts {
        let Some(text) = text else { continue };
        let name = crate::i18n::fmt(name, &[(key, text)]);
        // One widget that never breaks, so the running text wraps it as a whole (a frame around a
        // label is laid out before the row knows it must wrap, and was painted past the list's
        // edge; a label that may break spans two lines); its border painted around it, the
        // spaces its margin.
        let label = egui::Label::new(egui::RichText::new(format!(" {text} ")).small().color(t.text_muted)).selectable(false).extend();
        let r = ui.add(label.sense(egui::Sense::hover()));
        ui.painter().rect_stroke(r.rect, 3.0, Stroke::new(1.0, t.border), egui::StrokeKind::Inside);
        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, &name));
        r.on_hover_text(name);
    }
}

fn glyphs_after(ui: &mut egui::Ui, t: &Tokens, nags: &[u16], small: bool) {
    let color = if small { t.text_muted } else { t.text };
    for &code in nags {
        match crate::chess_annotate::seen(code, |_| true) {
            crate::chess_annotate::Seen::Icon(icon) => {
                let name = crate::chess_annotate::nag_name(code).unwrap_or_default();
                crate::chess_annotate::icon_label(ui, icon, if small { 11.0 } else { 13.0 }, color, name);
            }
            crate::chess_annotate::Seen::Name(name) => {
                let r = ui.add(egui::Label::new(egui::RichText::new(name).small().color(t.text_muted)).selectable(false));
                r.on_hover_text(format!("${code}"));
            }
            crate::chess_annotate::Seen::Text(_) => {}
        }
    }
}

impl BoardState {
    /// The text of field `key` (a comment or a game detail) as typed while it has the keyboard,
    /// else `stored`; and whether its editing session is an undo step yet.
    pub(crate) fn drafted(&self, key: &str, stored: &str) -> (String, bool) {
        drafted(&self.draft, key, stored)
    }

    /// Keep field `key`'s text as typed while it has the keyboard (see [`keep_draft`]).
    pub(crate) fn keep(&mut self, key: &str, response: &egui::Response, text: String, recorded: bool) {
        keep_draft(&mut self.draft, key, response, text, recorded);
    }

    /// Whether the comment editor (the comment before the move too) is open.
    pub fn comment_editor_open(&self) -> bool {
        self.comment_open
    }

    /// Open or close the comment editor; opened, its comment field takes the keyboard.
    pub(crate) fn toggle_comment_editor(&mut self) {
        self.comment_open = !self.comment_open;
        self.focus_comment = self.comment_open;
    }

    /// A key typed in a comment or detail field: the first change of the field's editing session
    /// (`recorded` false) is an undo step, the next ones join it. Whether the session is a step.
    pub(crate) fn type_in(&mut self, recorded: bool, edit: ChessEdit, change: impl FnOnce(&mut Game)) -> bool {
        if recorded {
            if let Some(game) = self.game_mut() {
                change(game);
            }
            self.history.see(self.game().revision());
            true
        } else {
            self.edit(|s| {
                change(s.game_mut()?);
                Some(edit)
            })
        }
    }
}

/// The text a cleaned field shows: as typed while it is being typed in (`draft` holds its
/// `key`), else as the game keeps it; and whether its editing session is an undo step yet.
fn drafted(draft: &Option<Draft>, key: &str, stored: &str) -> (String, bool) {
    match draft {
        Some(d) if d.key == key => (d.text.clone(), d.recorded),
        _ => (stored.to_owned(), false),
    }
}

/// Keep a field's text as typed while it has the keyboard; once it loses it, show the game's
/// (and the next change to it is a new undo step).
fn keep_draft(draft: &mut Option<Draft>, key: &str, response: &egui::Response, text: String, recorded: bool) {
    if response.has_focus() {
        *draft = Some(Draft { key: key.to_owned(), text, recorded });
    } else if draft.as_ref().is_some_and(|d| d.key == key) {
        *draft = None;
    }
}

/// The game's details: the PGN tags people fill in. Off for a position that is not legal, which
/// has no game to keep them (plan A9-I6b), and they say why.
pub(crate) fn details(ui: &mut egui::Ui, state: &mut BoardState) {
    let legal = !state.is_illegal();
    egui::Grid::new("chess-board-tags").num_columns(2).spacing([8.0, 4.0]).show(ui, |ui| {
        for (tag, label) in [
            ("White", tl!("White")),
            ("Black", tl_ctx!("chess side", "Black")),
            ("Event", tl!("Event")),
            ("Site", tl!("Site")),
            ("Date", tl!("Date")),
            ("Round", tl!("Round")),
            ("Result", tl!("Result")),
        ] {
            ui.label(label);
            let key = format!("tag {tag}");
            let (mut value, mut recorded) = drafted(&state.draft, &key, state.game().tag(tag).unwrap_or_default());
            let r = ui.add_enabled(legal, egui::TextEdit::singleline(&mut value).desired_width(f32::INFINITY));
            let r = if legal { r } else { off_on_illegal(r) };
            if r.changed() {
                recorded = state.type_in(recorded, ChessEdit::GameDetails, |game| {
                    // The names above are valid tag names: this cannot fail.
                    let _ = game.set_tag(tag, &value);
                });
            }
            keep_draft(&mut state.draft, &key, &r, value, recorded);
            ui.end_row();
        }
    });
    // A date PGN can't read is kept as typed, and said once the field lets go (the games list's
    // editor refuses one).
    let typing = state.draft.as_ref().is_some_and(|d| d.key == "tag Date");
    if !typing && !pdfcraft_engine::chess::collection::pgn_date_ok(state.game().tag("Date").unwrap_or_default()) {
        ui.label(
            egui::RichText::new(tl!("A date is written YYYY.MM.DD, with ? for each digit not known.")).small().color(ui.visuals().error_fg_color),
        );
    }
}

/// The number of the move the game starts at, after `label`, to correct a game whose diagram was
/// read without its number (or misread): every move is renumbered with it. Typing or dragging it
/// is one undo step until the field lets go. Off for a position that is not legal. In the Board
/// tab's Game ▾ menu (plan A9-I0b, §2.8.1: "Quem joga" left the board, which says whose move it
/// is in its header).
pub(crate) fn move_number(ui: &mut egui::Ui, state: &mut BoardState, label: &str) {
    const KEY: &str = "move number";
    ui.add_enabled_ui(!state.is_illegal(), |ui| {
        ui.horizontal(|ui| {
            let mut recorded = state.draft.as_ref().is_some_and(|d| d.key == KEY && d.recorded);
            let mut number = state.game().first_move_number();
            let named = ui.label(label);
            let r = ui
                .add(egui::DragValue::new(&mut number).range(1..=MAX_MOVE_NUMBER).speed(0.2))
                .labelled_by(named.id)
                .on_hover_text(tl!("The move the game starts at, to correct it when it was not read: 35 with Black to move is 35…"));
            if number != state.game().first_move_number() {
                recorded = state.type_in(recorded, ChessEdit::MoveNumber, |game| {
                    game.set_first_move_number(number);
                });
            }
            if r.has_focus() || r.dragged() {
                state.draft = Some(Draft { key: KEY.to_owned(), text: String::new(), recorded });
            } else if state.draft.as_ref().is_some_and(|d| d.key == KEY) {
                state.draft = None;
            }
        });
    });
}

/// The pieces a pawn reaching the last rank can become, while one waits.
pub(crate) fn promotion_choice(ui: &mut egui::Ui, state: &mut BoardState) {
    let Some((from, to)) = state.promotion else { return };
    ui.horizontal(|ui| {
        ui.label(tl!("Promote to:"));
        let color = state.game().side_to_move();
        for kind in [PieceKind::Queen, PieceKind::Rook, PieceKind::Bishop, PieceKind::Knight] {
            let name = crate::chess_editor::piece_name(Piece { color, kind });
            if ui.small_button(name).clicked() {
                state.play(from, to, Some(kind));
            }
        }
        if crate::icons::button(ui, "x", 22.0, false, tl!("Cancel")).clicked() {
            state.promotion = None;
        }
    });
}

/// Start, back, forward and end, the variation before and after (plan HC11), and the board
/// turned round: the Board tab's navigation row (plan A9-I0b, §2.8.0 sketch (d)).
pub(crate) fn nav_buttons(ui: &mut egui::Ui, t: &Tokens, state: &mut BoardState) {
    let (ply, len) = (state.game().ply(), state.game().len());
    // Lucide icons, named by their tooltips (plan A8 P1b: no loose ⏮ ◀ ▶ ⏭ characters).
    let nav = |ui: &mut egui::Ui, on: bool, icon: &str, tip: &str| {
        ui.add_enabled_ui(on, |ui| crate::icons::button(ui, icon, 28.0, false, tip).clicked()).inner
    };
    if nav(ui, ply > 0, "chevrons-left", tl!("Start (Home)")) {
        state.walk(|game| game.go_to(0));
        state.selected = None;
    }
    if nav(ui, ply > 0, "chevron-left", tl!("Previous move (Left arrow)")) {
        state.step(false);
    }
    // At the end of a variation, ▶ says why it is off (plan A8 V3).
    let in_variation = !crate::chess_moves_tree::variations_holding(state.game(), state.game().current()).is_empty();
    let forward = ui.add_enabled_ui(ply < len, |ui| crate::icons::button(ui, "chevron-right", 28.0, false, tl!("Next move (Right arrow)"))).inner;
    let forward = if ply >= len && in_variation {
        forward.on_disabled_hover_text(tl!("End of this variation. Shift+End goes to the end of the main line."))
    } else {
        forward
    };
    if forward.clicked() {
        state.step(true);
    }
    // ⏭ to the end of the line shown; with Shift, of the main line (plan A8 V3).
    if nav(ui, ply < len || in_variation, "chevrons-right", tl!("End (End); with Shift, the end of the main line")) {
        if ui.input(|i| i.modifiers.shift) {
            state.walk(Game::go_to_main_end);
        } else {
            state.walk(|game| game.go_to(usize::MAX));
        }
        state.selected = None;
    }
    // Variation to variation in reading order (plan HC11).
    let (back, next) = state.variation_steps();
    for (to, icon, tip) in [(back, "chevron-up", tl!("Previous variation (Page Up)")), (next, "chevron-down", tl!("Next variation (Page Down)"))] {
        let r = ui
            .add_enabled(to.is_some(), egui::Button::image(crate::icons::image(icon, 14.0, t.icon)).min_size(vec2(28.0, 24.0)))
            .on_hover_text(tip)
            .on_disabled_hover_text(tip);
        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, to.is_some(), tip));
        if r.clicked()
            && let Some(node) = to
        {
            state.walk(|game| game.go_to_node(node));
            state.selected = None;
        }
    }
    let flip = tl!("Flip board");
    let r = crate::icons::button(ui, "arrow-up-down", 28.0, state.flipped, flip);
    r.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, state.flipped, flip));
    if r.clicked() {
        state.flipped = !state.flipped;
    }
}

/// Under the notation: the comments of the move shown (the one before it while the comment
/// editor is open). Deleting moves is a command of the move's menu, not a button beside the list
/// (plan A8, W1). The glyph palette floats (`chess_annotate`, U1).
pub(crate) fn notes(ui: &mut egui::Ui, t: &Tokens, state: &mut BoardState) {
    if state.is_illegal() {
        return;
    }
    // Before any field is drawn: which one had the keyboard, for the palette.
    state.typing.track(ui);
    let (editor, focus) = (state.comment_open, std::mem::take(&mut state.focus_comment));
    crate::chess_annotate::comments(ui, t, state, editor, focus);
}

/// The FEN field of the Board tab's FEN and PGN view (plan A9-I0b): Enter puts a changed FEN on
/// the board; with moves in the game it asks first, New game taking the keyboard (plan A8, W3).
pub(crate) fn fen_field(ui: &mut egui::Ui, state: &mut BoardState) -> Option<BoardAction> {
    let mut action = None;
    let id = ui.make_persistent_id("chess-fen-field");
    crate::chess_annotate::insert_pending(ui, &mut state.typing, crate::chess_annotate::Field::Fen, id, &mut state.fen_text);
    let r = ui.add(egui::TextEdit::singleline(&mut state.fen_text).id(id).font(egui::TextStyle::Monospace).desired_width(f32::INFINITY));
    r.ctx.accesskit_node_builder(r.id, |node| node.set_label("FEN"));
    if r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) && state.fen_text.trim() != state.current_fen() {
        let fen = state.fen_text.trim().to_owned();
        if state.game().is_empty() {
            let flipped = state.flipped;
            state.load_fen(&fen, flipped, None);
        } else {
            state.fen_choice = Some(fen);
            state.focus_fen_choice = true;
        }
    }
    if let Some(fen) = state.fen_choice.clone() {
        ui.label(egui::RichText::new(tl!("The game on the board has moves. Put this position:")).small());
        ui.horizontal_wrapped(|ui| {
            let new = ui.button(tl!("New game with this position")).on_hover_text(tl!("The game on the board keeps its moves."));
            if std::mem::take(&mut state.focus_fen_choice) {
                new.request_focus();
            }
            if new.clicked() {
                action = Some(BoardAction::NewGameAt(fen.clone()));
                state.fen_choice = None;
            }
            let tip = tl!("Its moves are deleted (Undo brings them back).");
            if ui.small_button(tl!("Replace this game")).on_hover_text(tip).clicked() {
                let flipped = state.flipped;
                state.load_fen(&fen, flipped, None);
                state.fen_choice = None;
            }
            if ui.small_button(tl!("Cancel")).clicked() {
                state.fen_choice = None;
                state.fen_text = state.current_fen();
            }
        });
    }
    action
}

/// The PGN field of the Board tab's FEN and PGN view, `rows` rows tall (plan A9-I0b: it takes
/// the moves' place): typed and not loaded yet, it says so (plan A8, W6); Load PGN puts its first
/// game on the board and hands the others back.
pub(crate) fn pgn_field(ui: &mut egui::Ui, state: &mut BoardState, rows: usize) -> Option<BoardAction> {
    let mut action = None;
    let id = ui.make_persistent_id("chess-pgn-field");
    crate::chess_annotate::insert_pending(ui, &mut state.typing, crate::chess_annotate::Field::Pgn, id, &mut state.pgn_text);
    let r = ui.add(
        egui::TextEdit::multiline(&mut state.pgn_text).id(id).font(egui::TextStyle::Monospace).desired_rows(rows.max(1)).desired_width(f32::INFINITY),
    );
    r.ctx.accesskit_node_builder(r.id, |node| node.set_label("PGN"));
    if r.changed() {
        state.pgn_edited = true;
    }
    let mut load = false;
    ui.horizontal_wrapped(|ui| {
        // Typed and not loaded yet: said, with what can be done with it (plan A8, W6).
        if state.pgn_edited {
            ui.label(egui::RichText::new(tl!("PGN edited")).small().strong());
            load = ui.small_button(tl!("Load")).clicked();
            if ui.small_button(tl!("Discard")).on_hover_text(tl!("Show the game on the board again.")).clicked() {
                state.pgn_edited = false;
                state.refresh_fields(true);
            }
        }
        let tip = tl!("Load the PGN above on the board, with its variations and comments.");
        if ui.small_button(tl!("Load PGN")).on_hover_text(tip).clicked() {
            load = true;
        }
    });
    if load {
        let (texts, more) = state.load_pgn();
        if !texts.is_empty() || more {
            action = Some(BoardAction::AddGames { texts, more });
        }
    }
    action
}

/// The Board tab's FEN/PGN ▾ menu (plan A9-I0b): Copy FEN, Copy PGN and its shorter copies for
/// programs that want less (plan A8 V4), the position on lichess, the standard start (with moves
/// on the board, a new game: plan A8, W4). `printed`: the side the board's diagram is printed
/// from, when it came from one ([`crate::chess_ui::ChessResults::printed_from`]); its lichess
/// link is seen from there, else from the side the board is shown from.
pub(crate) fn fen_pgn_items(ui: &mut egui::Ui, state: &mut BoardState, printed: Option<Color>) -> Option<BoardAction> {
    let mut action = None;
    let item = |ui: &mut egui::Ui, on: bool, label: &str| crate::widgets::menu_entry(ui, on, egui::Button::new(label));
    if item(ui, true, tl!("Copy FEN")).on_hover_text(tl!("Position code other chess programs accept.")).clicked() {
        action = Some(BoardAction::CopyFen(state.current_fen()));
    }
    let legal = !state.is_illegal();
    if item(ui, legal, tl!("Copy PGN")).clicked() {
        action = Some(BoardAction::CopyPgn(state.game().pgn()));
    }
    let styles = [
        (tl!("Copy the main line only"), PgnStyle { variations: Variations::Depth(0), ..PgnStyle::FULL }),
        (tl!("Copy without comments"), PgnStyle { comments: false, ..PgnStyle::FULL }),
        (tl!("Copy without annotation glyphs"), PgnStyle { nags: false, ..PgnStyle::FULL }),
    ];
    for (label, style) in styles {
        if item(ui, legal, label).clicked() {
            action = Some(BoardAction::CopyPgn(state.game().pgn_with(style)));
        }
    }
    ui.separator();
    // The move shown's position, from the game's board, not read again from its FEN text (plan
    // A9-T1b), through the one rule of every lichess link, from the side its diagram is printed
    // from (plan A9-G9).
    let side = printed.unwrap_or(if state.flipped { Color::Black } else { Color::White });
    if legal
        && let Some(p) = state.game().fen_at(state.game().current())
        && let Ok(url) = pdfcraft_engine::chess::pdfcraft_chess::lichess::link(&p.to_string(), side, false)
        && item(ui, true, tl!("Open in lichess")).on_hover_text(&url).clicked()
    {
        action = Some(BoardAction::OpenLichess(url));
    }
    let tip = if state.game().is_empty() {
        tl!("Start again from the standard position.")
    } else {
        tl!("A new game from the standard position; the game on the board keeps its moves.")
    };
    if item(ui, true, tl!("Standard start position")).on_hover_text(tip).clicked() {
        if state.game().is_empty() {
            state.standard_start();
        } else {
            action = Some(BoardAction::NewGameAt(Game::standard().fen()));
        }
    }
    action
}

/// The Move list beside the page (`chess_ui::moves_panel`): the glyph brush's bar while it is
/// armed, the notation in the `room` points left, and the glyphs and comment of the move shown
/// under it, measured as in [`moves_column`].
pub(crate) fn moves_list(ui: &mut egui::Ui, t: &Tokens, chess: &mut crate::chess_ui::ChessState, room: f32) -> Option<BoardAction> {
    let below_id = ui.scope_id().with("chess-moves-below");
    let below = ui.ctx().data(|d| d.get_temp::<f32>(below_id)).unwrap_or(0.0);
    let top = ui.cursor().top();
    let brush = chess.tools.brush();
    if let Some(code) = brush {
        brush_bar(ui, t, chess, code);
    }
    let height = notation_height(room, ui.cursor().top() - top, below);
    let state = chess.board_mut();
    let action = notation(ui, t, state, Some(height), brush, false);
    let below_top = ui.cursor().top();
    notes(ui, t, state);
    set_aside(ui, below_id, ui.cursor().top() - below_top, below);
    action
}

/// Keep `measured` points (what went under the notation) for the next frame under `id`, and draw
/// that frame when it differs from the `kept` ones.
fn set_aside(ui: &egui::Ui, id: egui::Id, measured: f32, kept: f32) {
    if measured.is_finite() && (measured - kept).abs() > 0.5 {
        ui.ctx().data_mut(|d| d.insert_temp(id, measured));
        ui.ctx().request_repaint();
    }
}

/// The armed glyph brush (T15), over the notation: its glyph, what a click does, and how to stop.
pub(crate) fn brush_bar(ui: &mut egui::Ui, t: &Tokens, chess: &mut crate::chess_ui::ChessState, code: u16) {
    let ctx = ui.ctx().clone();
    let seen = crate::chess_annotate::seen(code, |s| crate::chess_annotate::drawable(&ctx, s));
    let name = crate::chess_annotate::nag_name(code).unwrap_or_default();
    // A painted sign is drawn beside the brush, and the text names it only.
    let face = match &seen {
        crate::chess_annotate::Seen::Text(text) => text.clone(),
        crate::chess_annotate::Seen::Icon(_) | crate::chess_annotate::Seen::Name(_) => String::new(),
    };
    ui.horizontal_wrapped(|ui| {
        ui.add(crate::icons::image("brush", 14.0, t.icon));
        if let crate::chess_annotate::Seen::Icon(icon) = seen {
            crate::chess_annotate::icon_label(ui, icon, 14.0, t.icon, name);
        }
        let text =
            crate::i18n::fmt(tl!("Glyph brush {glyph} ({name}): click moves to put it on or take it off."), &[("glyph", &face), ("name", name)])
                .replace("  ", " ");
        ui.label(egui::RichText::new(text).small());
        if ui.small_button(tl!("Stop (Esc)")).clicked() {
            chess.tools.tool = crate::chess_tools::PgnTool::Navigate;
        }
    });
}

/// The notation's height in a panel `viewport` points tall, with `above` points drawn above it
/// and `below` to go under it: what is left, and at least [`MIN_NOTATION`].
fn notation_height(viewport: f32, above: f32, below: f32) -> f32 {
    // A little to spare, so rounding never makes the panel scroll by a point.
    let left = viewport - above - below - 4.0;
    if left.is_finite() { left.max(MIN_NOTATION) } else { MIN_NOTATION }
}

/// What Load PGN and Open PGN… say about the text they read: the move it stopped at, how many
/// variations it kept as comments where they stood instead of reading them (plan A8 V4), and how
/// many things it had to change to read it (plan A9-F3: cut, dropped, repaired or ignored; the
/// tools list each).
pub(crate) fn read_message(report: &PgnReport) -> Option<String> {
    let mut said = Vec::new();
    if let Some(m) = &report.stopped {
        said.push(stop_message(m, report.stop_reason));
    }
    let kept = report.warnings.iter().filter(|w| matches!(w.kind, PgnWarningKind::OrphanVariation | PgnWarningKind::TooDeep)).count();
    if kept > 0 {
        let n = kept.to_string();
        said.push(crate::i18n::fmt(tl!("Variations kept as comments: {n} (no move before them, or nested deeper than 32)."), &[("n", &n)]));
    }
    let changed = report.warnings.iter().filter(|w| w.kind.is_change()).count();
    if changed > 0 {
        let n = changed.to_string();
        said.push(crate::i18n::fmt(
            tl!("Read with changes: {n} (a comment, tag or glyph past its limit cut or dropped, a FEN repaired, or a result ignored)."),
            &[("n", &n)],
        ));
    }
    (!said.is_empty()).then(|| said.join(" "))
}

/// Why reading a PGN stopped at move `m`, said as the reason it stopped (plan A9-F2b, A1-15: a
/// limit is not an illegal move).
pub(crate) fn stop_message(m: &str, reason: Option<PgnStopReason>) -> String {
    let text = match reason {
        Some(PgnStopReason::Ambiguous) => tl!("Reading stopped at {move}: more than one legal move there is written so."),
        Some(PgnStopReason::TooLong) => tl!("Reading stopped at {move}: the game already holds 10,000 moves, as many as a game may."),
        Some(PgnStopReason::TooDeep) => tl!("Reading stopped at {move}: its variation would nest deeper than 32."),
        Some(PgnStopReason::Illegal) | None => tl!("Reading stopped at {move}: it is not a legal move there."),
    };
    crate::i18n::fmt(text, &[("move", m)])
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Plan A9-I15 (finding R4-05): whose move it is, in check or not, is said in the text colour,
    /// not a diagram state's green; red is only for a position that is not legal and for mate. The
    /// board's accessible name says the same and the move, never the FEN.
    #[test]
    fn the_status_is_in_the_text_colour_and_red_only_for_an_illegal_position_or_mate() {
        for kind in [crate::theme::ThemeKind::Light, crate::theme::ThemeKind::Dark] {
            let t = Tokens::for_kind(kind);
            let mut b = BoardState::default();
            assert_eq!(status(&b, &t), ("White to move".to_owned(), t.text));
            assert_eq!(board_name(&b, &t), "Board, White to move, move 1");
            b.load_fen("4k3/8/8/8/8/8/8/4R1K1 b - - 0 7", false, None);
            assert_eq!(status(&b, &t), ("Black to move, in check".to_owned(), t.text));
            assert_eq!(board_name(&b, &t), "Board, Black to move, in check, move 7");
            b.load_fen("R3k3/8/4K3/8/8/8/8/8 b - - 0 40", false, None);
            assert_eq!(status(&b, &t), ("Checkmate: White wins".to_owned(), t.danger_text));
            b.content = BoardContent::illegal(b.placement(), "8/8/8/8/8/8/8/8 w - - 0 1".to_owned());
            assert_eq!(status(&b, &t), ("Not a legal position".to_owned(), t.danger_text));
            assert_eq!(board_name(&b, &t), "Board, Not a legal position");
            assert!(!board_name(&b, &t).contains('/'), "no FEN");
        }
    }

    /// Plan A9-G8 (R1-02): a PGN whose reading stopped at a move that can't be played marks the
    /// game cut, with that move, so saving it says so first; a PGN read whole doesn't.
    #[test]
    fn a_pgn_read_only_up_to_an_impossible_move_is_marked_cut() {
        let mut b = BoardState { pgn_text: "1. e4 e5 2. Nf3 Nc6 3. Bb5 a6 4. Bxh7 Nf6 *".into(), ..BoardState::default() };
        let _ = b.load_pgn();
        // The rest of the line is a comment where it stopped (plan A9-F3): text, no longer moves.
        assert_eq!((b.game().movetext().as_str(), b.cut.as_deref()), ("1. e4 e5 2. Nf3 Nc6 3. Bb5 a6 {Bxh7 Nf6}", Some("Bxh7")));
        b.pgn_text = "1. d4 d5 *".into();
        let _ = b.load_pgn();
        assert_eq!(b.cut, None);
    }

    /// Plan HC9: the main line's moves pair by number; a comment or a variation is a break, and
    /// a Black move after one starts a pair of its own.
    #[test]
    fn columns_pair_the_main_line_and_break_for_the_rest() {
        let (game, _) = Game::from_pgn("1. e4 e5 {A comment.} 2. Nf3 (2. c3 d5) Nc6 3. Bb5 *").unwrap();
        let tokens = game.tokens();
        let refs: Vec<&Token> = tokens.iter().collect();
        let shape: Vec<String> = column_items(&refs)
            .iter()
            .map(|item| match item {
                ColItem::Pair { number, white, black } => {
                    let san = |t: &Option<&Token>| match t {
                        Some(Token::Move { san, .. }) => san.clone(),
                        _ => "-".to_owned(),
                    };
                    format!("{number}:{}:{}", san(white), san(black))
                }
                ColItem::Break(held) => format!("break({})", held.len()),
            })
            .collect();
        assert_eq!(shape, ["1:e4:e5", "break(1)", "2:Nf3:-", "break(4)", "2:-:Nc6", "3:Bb5:-"]);
        // Nothing to pair: no row.
        assert!(column_items(&[]).is_empty());
    }

    /// Plan A9-F7 (R6-01): a game downloaded from lichess has `[%eval]` and `[%clk]` in every
    /// move's comment. The notation shows no comment on those moves (the comment of commands only
    /// is empty, its prose), the columns pair them unbroken, a move's spoken name says no comment,
    /// and the badges have the clock and the evaluation; the game keeps the commands for its PGN.
    #[test]
    fn a_lichess_game_shows_no_comment_on_its_moves() {
        let pgn = "1. e4 { [%eval 0.17] [%clk 0:03:00] } 1... e5 { [%eval 0.19] [%clk 0:03:00] } \
                   2. Nf3 { [%eval 0.15] [%clk 0:02:58] } 2... Nc6 { Solid. [%eval 0.2] [%clk 0:02:57] } 3. Bb5 { [#] } *";
        let mut b = BoardState { pgn_text: pgn.into(), ..BoardState::default() };
        let _ = b.load_pgn();
        let tokens = b.tokens();
        let comments: Vec<&str> =
            tokens.iter().filter_map(|t| if let Token::Comment { text, .. } = t { Some(text.as_str()) } else { None }).collect();
        assert_eq!(comments, ["", "", "", "Solid.", ""], "the prose of each comment");
        // Black's moves after a hidden comment read on, unnumbered; after words, numbered.
        let numbered: Vec<bool> = tokens.iter().filter_map(|t| if let Token::Move { numbered, .. } = t { Some(*numbered) } else { None }).collect();
        assert_eq!(numbered, [true, false, true, false, true]);
        let refs: Vec<&Token> = tokens.iter().collect();
        let pairs: Vec<String> = column_items(&refs)
            .iter()
            .map(|item| match item {
                ColItem::Pair { number, .. } => format!("{number}"),
                ColItem::Break(held) => format!("break({})", held.len()),
            })
            .collect();
        assert_eq!(pairs, ["1", "2", "break(1)", "3"], "only Solid. breaks the columns");
        let line = b.game().main_line();
        let (e4, nc6, bb5) = (line[1], line[4], line[5]);
        let name = crate::chess_tools::move_spoken(b.game(), e4);
        assert!(!name.contains("with comment"), "{name}");
        assert!(crate::chess_tools::move_spoken(b.game(), nc6).contains("with comment"));
        assert_eq!(b.badges(e4), Some(MoveBadges { clock: Some("3:00".into()), eval: Some("+0.17".into()) }));
        assert_eq!(b.badges(nc6).and_then(|m| m.clock).as_deref(), Some("2:57"));
        assert_eq!(b.badges(bb5), None);
        assert!(b.game().has_diagram(bb5), "ChessBase's diagram mark");
        // The game keeps them, and its PGN writes them back.
        assert_eq!(b.game().comment(e4), "[%eval 0.17] [%clk 0:03:00]");
        assert!(b.game().movetext().starts_with("1. e4 {[%eval 0.17] [%clk 0:03:00]} 1... e5"), "{}", b.game().movetext());
    }

    /// Plan HC12: each quality chip's sign reads on its fill at 4.5:1, and no two chips share a
    /// fill; drawings are counted in words.
    #[test]
    fn quality_chips_read_and_drawings_are_counted() {
        use pdfcraft_engine::chess::pdfcraft_chess::theme::contrast;
        let rgb = |c: Color32| Rgb(c.r(), c.g(), c.b());
        let mut fills = Vec::new();
        for code in 1..=6u16 {
            let (fill, ink, sign) = quality_colors(code).unwrap();
            assert!(contrast(rgb(fill), rgb(ink)) >= 4.5, "{sign}: {:.2}", contrast(rgb(fill), rgb(ink)));
            assert!(!fills.contains(&fill), "{sign}");
            fills.push(fill);
        }
        assert!(quality_colors(7).is_none() && quality_colors(0).is_none());
        assert_eq!(drawings_name(2, 1), "2 arrows, 1 ring");
        assert_eq!(drawings_name(1, 0), "1 arrow");
        assert_eq!(drawings_name(0, 3), "3 rings");
    }

    /// Plan HC5: a textured theme draws its squares once per size: another position makes none;
    /// the picture keeps the texture under the pieces.
    #[test]
    fn a_textured_board_makes_its_squares_once_per_size() {
        let ctx = egui::Context::default();
        let pieces = PieceSet::geometric();
        crate::chess_theme::set(&ctx, pdfcraft_engine::chess::pdfcraft_chess::theme::by_id("wood").unwrap());
        let mut state = BoardState::default();
        // The squares' buffer: made again, it would be another allocation.
        let made = |state: &BoardState| state.background.as_ref().map(|(_, v)| v.as_ptr() as usize);
        assert!(state.texture(&ctx, &pieces, 256).is_some());
        let first = made(&state);
        assert!(first.is_some());
        state.game_mut().unwrap().play_uci("e2e4").unwrap();
        assert!(state.texture(&ctx, &pieces, 256).is_some(), "another position");
        // (Not a smaller board here: the picture's key holds the process-wide piece generation,
        // which other tests move, and a picture drawn again smaller rightly makes its squares.)
        assert_eq!(made(&state), first, "the squares were made once");
        let ((id, w, _), squares) = state.background.clone().unwrap();
        assert_eq!(id, "wood");
        // An empty square of the picture is the texture there (a6, the second square of the
        // third row: no piece on it).
        let style = BoardStyle { border: 0.0, coordinates: false, ..BoardStyle::default() };
        let palette = crate::chess_theme::current(&ctx);
        let (_, _, picture) = textured_rgba(&state.placement(), &pieces, &style, 256, Texture::Wood, palette, &mut state.background).unwrap();
        let w = w as usize;
        let at = ((w / 16) * 5 * w + (w / 16) * 3) * 4;
        assert_eq!(picture.get(at..at + 3), squares.get(at..at + 3));
    }

    /// Plan HC4: the board's picture is drawn again in the theme shown, its squares the theme's.
    #[test]
    fn the_board_is_drawn_again_in_another_theme() {
        let ctx = egui::Context::default();
        let pieces = PieceSet::geometric();
        let mut state = BoardState::default();
        state.texture(&ctx, &pieces, 64);
        let brown = state.texture.as_ref().map(|(k, _, _)| k.clone()).unwrap();
        assert!(brown.ends_with("|brown"), "{brown}");
        let blue = pdfcraft_engine::chess::pdfcraft_chess::theme::by_id("blue").unwrap();
        crate::chess_theme::set(&ctx, blue);
        state.texture(&ctx, &pieces, 64);
        let key = state.texture.as_ref().map(|(k, _, _)| k.clone()).unwrap();
        assert!(key.ends_with("|blue"), "redrawn: {key}");
        let style = crate::chess_theme::style(&ctx, BoardStyle::default());
        assert_eq!((style.light, style.dark), (blue.light, blue.dark));
    }

    #[test]
    fn the_header_says_only_what_is_known() {
        let game = |tags: &[(&str, &str)]| {
            let mut g = Game::standard();
            for (name, value) in tags {
                g.set_tag(name, value).unwrap();
            }
            g
        };
        assert!(header_lines(&game(&[])).is_empty());
        assert!(header_lines(&game(&[("White", "?"), ("Event", "?"), ("Date", "????.??.??"), ("Round", "-")])).is_empty());
        assert_eq!(header_lines(&game(&[("Black", "Polgar"), ("BlackElo", "2735")])), ["Polgar (2735)"]);
        let full = game(&[
            ("White", "Carlsen"),
            ("WhiteElo", "2882"),
            ("Black", "Caruana"),
            ("Event", "WCh"),
            ("Site", "London"),
            ("Date", "2018.11.?? "),
            ("Round", "12"),
        ]);
        assert_eq!(header_lines(&full), ["Carlsen (2882) – Caruana", "WCh · London · 2018.11 · round 12"]);
        assert_eq!(result_text(&game(&[("Result", "1/2-1/2")])), "½-½");
        assert_eq!(result_text(&game(&[("Result", "1-0")])), "1-0");
        assert_eq!(result_text(&game(&[])), "*");
    }

    /// A new piece set makes the board's pictures stale: the pieces cut out and the board itself
    /// are drawn again, and kept while nothing changes.
    #[test]
    fn a_new_piece_set_draws_the_board_again() {
        let ctx = egui::Context::default();
        let pieces = PieceSet::geometric();
        let mut s = BoardState::default();
        let sprites = s.sprites(&ctx, &pieces).unwrap().id();
        let board = s.texture(&ctx, &pieces, 64).unwrap().id();
        assert_eq!(s.sprites(&ctx, &pieces).unwrap().id(), sprites, "kept");
        assert_eq!(s.texture(&ctx, &pieces, 64).unwrap().id(), board, "kept");
        crate::chess_editor::pieces_changed();
        assert_ne!(s.sprites(&ctx, &pieces).unwrap().id(), sprites, "cut out again");
        assert_ne!(s.texture(&ctx, &pieces, 64).unwrap().id(), board, "drawn again");
    }

    fn sq(name: &str) -> Square {
        Square::parse(name).unwrap()
    }

    /// Plan A9-N7b: the keyboard's square walks the board as it is shown, from either side, and
    /// stops at its edges; Enter picks up the piece under it, then plays it.
    #[test]
    fn the_keyboard_walks_the_board_as_it_is_shown() {
        let mut s = BoardState::default();
        assert_eq!(s.cursor, sq("e2"));
        let walk = |s: &mut BoardState, keys: &[Key]| {
            for key in keys {
                assert_eq!(grid_key(s, *key), None);
            }
            s.cursor.to_string()
        };
        assert_eq!(walk(&mut s, &[Key::ArrowUp, Key::ArrowLeft]), "d3");
        assert_eq!(walk(&mut s, &[Key::Home, Key::ArrowLeft, Key::ArrowDown, Key::ArrowDown, Key::ArrowDown]), "a1", "the edges hold");
        assert_eq!(walk(&mut s, &[Key::End]), "h1");
        s.flipped = true;
        s.cursor = sq("e2");
        assert_eq!(walk(&mut s, &[Key::ArrowUp]), "e1", "from Black's side, up is towards White");
        assert_eq!(walk(&mut s, &[Key::ArrowRight]), "d1");
        assert_eq!(walk(&mut s, &[Key::End]), "a1");
        assert_eq!(walk(&mut s, &[Key::Home, Key::ArrowDown]), "h2");
        s.flipped = false;
        s.cursor = sq("g1");
        assert_eq!(grid_key(&mut s, Key::Enter).as_deref(), Some("White knight on g1 picked up"));
        s.cursor = sq("f3");
        assert_eq!(grid_key(&mut s, Key::Space), None, "played: the move shown says it");
        assert_eq!(s.game().san(s.game().current()), "Nf3");
    }

    /// The PGN field loaded with the same game (a comment and a variation added) keeps the move
    /// shown and where the moves are on the page; a different game is left as read (plan A8, W6).
    #[test]
    fn loading_the_same_game_keeps_the_move_shown_and_the_sources() {
        use pdfcraft_engine::chess::pdfcraft_chess::game::{NodePath, NodeSource};
        let mut s = BoardState { pgn_text: "1. e4 e5 2. Nf3 Nc6 *".into(), ..BoardState::default() };
        s.load_pgn();
        let e5 = s.game().node_at(&NodePath::new(vec![0, 0])).unwrap();
        let printed = NodeSource { page: 4, rect_user: [10.0, 20.0, 30.0, 40.0] };
        assert!(s.game_mut().unwrap().set_source(e5, Some(printed)));
        s.game_mut().unwrap().go_to_node(e5);
        s.pgn_text = "1. e4 e5 {Open game} (1... c5) 2. Nf3 Nc6 *".into();
        s.pgn_edited = true;
        s.load_pgn();
        assert_eq!(s.game().movetext(), "1. e4 e5 {Open game} (1... c5) 2. Nf3 Nc6");
        let e5 = s.game().node_at(&NodePath::new(vec![0, 0])).unwrap();
        assert_eq!(s.game().current(), e5, "the move shown is kept");
        assert_eq!(s.game().source(e5), Some(printed), "and where it is printed");
        assert!(!s.pgn_edited, "loaded");
        // Another main line is another game: read from its end, without the old sources.
        s.pgn_text = "1. d4 d5 *".into();
        s.load_pgn();
        assert_eq!(s.game().ply(), 2);
        assert_eq!(s.game().source(s.game().node_at(&NodePath::new(vec![0, 0])).unwrap()), None);
    }

    /// Typing in the PGN field survives a step on the board until the field is loaded or the
    /// edit discarded (plan A8, W6).
    #[test]
    fn typed_pgn_is_kept_while_the_board_moves() {
        let mut s = BoardState { pgn_text: "1. e4 e5 *".into(), ..BoardState::default() };
        s.load_pgn();
        s.refresh_fields(false);
        s.pgn_text = "1. e4 e5 2. Nf3 *".into();
        s.pgn_edited = true;
        s.game_mut().unwrap().go_to(1);
        s.refresh_fields(false);
        assert_eq!(s.pgn_text, "1. e4 e5 2. Nf3 *", "a step leaves the typed text");
        assert_ne!(s.fen_text, "", "the FEN follows the board");
        s.pgn_edited = false;
        s.refresh_fields(true);
        assert!(s.pgn_text.ends_with("1. e4 e5 *\n"), "discarded: the game again: {}", s.pgn_text);
    }

    /// Plan A9-I0b (finding R8-07): stepping through the game writes the FEN field again, never
    /// the PGN field, which changes only with the game (2.1 ms a key with 9,922 moves); a move
    /// played writes it once.
    #[test]
    fn the_pgn_field_is_written_only_when_the_game_changes() {
        let mut s = BoardState { pgn_text: "1. e4 e5 2. Nf3 Nc6 *".into(), ..BoardState::default() };
        s.load_pgn();
        s.refresh_fields(false);
        let (writes, fen) = (s.pgn_writes, s.fen_text.clone());
        for _ in 0..3 {
            s.step(false);
            s.refresh_fields(false);
        }
        assert_ne!(s.fen_text, fen, "the FEN follows the move shown");
        assert_eq!(s.pgn_writes, writes, "the PGN is the same game's");
        s.click(sq("c7"));
        s.click(sq("c5"));
        assert_eq!(s.game().movetext(), "1. e4 e5 (1... c5) 2. Nf3 Nc6", "{}", s.game().movetext());
        s.refresh_fields(false);
        s.refresh_fields(false);
        assert_eq!(s.pgn_writes, writes + 1, "a move played writes it once");
        assert!(s.pgn_text.contains("(1... c5)"), "{}", s.pgn_text);
    }

    #[test]
    fn clicks_pick_up_and_move_only_the_side_to_move() {
        let mut s = BoardState::default();
        s.click(sq("e7"));
        assert_eq!(s.selected, None, "Black's pawn is not White's to move");
        s.click(sq("e2"));
        assert_eq!(s.selected, Some(sq("e2")));
        s.click(sq("e5"));
        assert_eq!(s.game().len(), 0, "e2-e5 is not a move: the click on an empty square drops the piece");
        assert_eq!(s.selected, None);
        s.click(sq("e2"));
        s.click(sq("e4"));
        assert_eq!(s.game().movetext(), "1. e4");
        // Picking up another piece of the side to move switches to it.
        s.click(sq("g8"));
        s.click(sq("b8"));
        assert_eq!(s.selected, Some(sq("b8")));
    }

    #[test]
    fn promotion_waits_for_its_piece() {
        let mut s = BoardState::default();
        s.load_fen("8/P6k/8/8/8/8/8/K7 w - - 0 1", false, None);
        s.click(sq("a7"));
        s.click(sq("a8"));
        assert_eq!(s.promotion, Some((sq("a7"), sq("a8"))));
        s.play(sq("a7"), sq("a8"), Some(PieceKind::Rook));
        assert_eq!(s.game().movetext(), "1. a8=R");
        assert_eq!(s.promotion, None);
    }

    #[test]
    fn an_illegal_diagram_is_shown_but_not_played() {
        let mut s = BoardState::default();
        s.load_fen("K7/8/8/8/8/8/8/K6k w - - 0 1", false, None);
        assert!(s.is_illegal());
        assert_eq!(s.placement().count_color(Color::White), 2);
        s.click(sq("a8"));
        assert_eq!(s.selected, None);
        assert_eq!(s.fen_text, "K7/8/8/8/8/8/8/K6k w - - 0 1");
        // A good FEN afterwards takes over.
        s.load_fen("4k3/8/8/8/8/8/8/4K3 b - - 0 1", true, None);
        assert!(!s.is_illegal());
        assert_eq!(s.game().side_to_move(), Color::Black);
    }

    /// Plan A9-I6b (finding A7-19): the board holds a game or an illegal position, never both. An
    /// illegal FEN put on a board with moves takes the game's place (its moves leave, for the
    /// trash, as they always did); nothing can be written or walked behind it; Undo gives the
    /// game back with its moves, and Redo the position.
    #[test]
    fn an_illegal_position_takes_the_games_place_and_nothing_is_written_behind_it() {
        let mut s = BoardState::default();
        s.play_uci_line(&["e2e4".into(), "e7e5".into()]);
        assert_eq!(s.game().len(), 2);
        let illegal = "K7/8/8/8/8/8/8/K6k w - - 0 1";
        s.load_fen(illegal, false, None);
        assert!(s.is_illegal());
        assert_eq!(s.illegal_fen(), Some(illegal));
        assert!(s.game().is_empty(), "no moves behind it");
        assert_eq!(s.removed.last().map(|(game, n)| (game.len(), *n)), Some((2, 2)), "its moves went, for the trash");
        assert!(s.game_mut().is_none(), "no game to change");
        assert!(
            !s.type_in(false, ChessEdit::GameDetails, |game| {
                let _ = game.set_tag("White", "Werle");
            }),
            "a detail is no step"
        );
        assert!(s.type_in(true, ChessEdit::GameDetails, |game| {
            let _ = game.set_tag("White", "Werle");
        }));
        s.toggle_mark(Mark { from: sq("a8"), to: sq("a1"), color: MarkColor::Green });
        s.walk(|game| game.go_to(usize::MAX));
        assert_eq!(s.game().tag("White"), None, "nothing typed behind it");
        assert!(s.game().is_empty() && s.game().drawings(0).is_empty());
        assert_eq!(s.marks().len(), 1, "the drawing is the position's own");
        assert_eq!(s.pgn_text, "", "no PGN");
        // Undo gives the game back, with its moves; Redo the position.
        assert!(s.undo());
        assert!(!s.is_illegal());
        assert_eq!(s.game().movetext(), "1. e4 e5");
        assert!(s.redo());
        assert_eq!((s.illegal_fen(), s.game().len()), (Some(illegal), 0));
        assert_eq!(s.current_fen(), illegal);
    }

    #[test]
    fn a_bad_fen_keeps_the_board() {
        let mut s = BoardState::default();
        s.click(sq("d2"));
        s.click(sq("d4"));
        s.load_fen("this is not a fen", false, None);
        assert!(s.message.is_some());
        assert_eq!(s.game().movetext(), "1. d4");
    }

    #[test]
    fn variations_get_rows_of_their_own_indented_by_depth() {
        let (g, _) = Game::from_pgn("1. e4 {Open} e5 (1... c5 2. Nf3 (2. c3 d5 (2... Nf6 3. e5)) d6) 2. Nf3 *").unwrap();
        let tokens = g.tokens();
        let rows: Vec<(usize, String)> = rows(&tokens)
            .iter()
            .map(|r| {
                let words: Vec<String> = r
                    .tokens
                    .iter()
                    .map(|t| match t {
                        Token::Move { san, .. } => san.clone(),
                        Token::Comment { text, .. } => format!("{{{text}}}"),
                        Token::VariationStart => "(".to_owned(),
                        Token::VariationEnd => ")".to_owned(),
                    })
                    .collect();
                (r.depth, words.join(" "))
            })
            .collect();
        let expected = [(0, "e4 {Open} e5"), (1, "( c5 Nf3"), (2, "( c3 d5"), (3, "( Nf6 e5 ) )"), (1, "d6 )"), (0, "Nf3")];
        assert_eq!(rows, expected.map(|(d, s)| (d, s.to_owned())));
        assert!(super::rows(&[]).is_empty());
        assert_eq!(notation_height(800.0, 500.0, 100.0), 196.0);
        assert_eq!(notation_height(400.0, 500.0, 100.0), MIN_NOTATION);
        assert_eq!(notation_height(f32::INFINITY, 500.0, f32::INFINITY), MIN_NOTATION, "NaN is not a height");
    }

    #[test]
    fn glyphs_read_as_books_print_them() {
        let previous = crate::i18n::current();
        crate::i18n::set_current(crate::i18n::Lang::EN);
        // Fonts without the slight-advantage signs, as the interface's own.
        let fonts = |s: &str| !s.contains(['⩲', '⩱']);
        assert_eq!(glyphs(&[1], fonts), "!");
        assert_eq!(glyphs(&[5, 14], fonts), "!? +=");
        assert_eq!(glyphs(&[15, 18], fonts), " =+ +-");
        assert_eq!(glyphs(&[999], fonts), " $999");
        assert_eq!(glyphs(&[14], |_| true), " ⩲", "a font with the sign shows it");
        // Painted signs and assessments without one come after the label, not in it.
        assert_eq!(glyphs(&[1, 142, 24, 26], |_| true), "! ○");
        assert_eq!(nag_text(142), "Better is");
        assert_eq!(nag_text(25), "Slight space advantage");
        assert_eq!(nag_text(27), "○");
        assert_eq!(nag_text(14), "+=");
        crate::i18n::set_current(previous);
    }

    #[test]
    fn squares_follow_the_view() {
        let mut s = BoardState::default();
        let board = Rect::from_min_size(Pos2::ZERO, vec2(80.0, 80.0));
        assert_eq!(s.frame(board).square_at(Pos2::new(0.8, 79.2)), Some(sq("a1")));
        s.flipped = true;
        assert_eq!(s.frame(board).square_at(Pos2::new(0.8, 79.2)), Some(sq("h8")));
        assert_eq!(s.frame(board).square_at(Pos2::new(80.0, 40.0)), None);
        assert_eq!(s.frame(board).square_at(Pos2::new(f32::NAN, 40.0)), None);
        assert_eq!(s.frame(board).square_rect(sq("h8")).min, Pos2::new(0.0, 70.0));
    }

    /// Several games in the field: the first goes on the board, the others come back as texts
    /// for the list, capped as Open PGN… caps a file.
    #[test]
    fn the_pgn_field_loads_its_first_game_and_hands_back_the_others() {
        let three = "[Event \"A\"]\n\n1. e4 *\n\n[Event \"B\"]\n\n1. d4 *\n\n[Event \"C\"]\n\n1. c4 *\n";
        let mut s = BoardState { pgn_text: three.into(), ..BoardState::default() };
        let (rest, more) = s.load_pgn();
        assert_eq!(s.game().movetext(), "1. e4");
        assert_eq!(s.game().tag("Event"), Some("A"));
        assert_eq!(rest.len(), 2);
        assert!(rest[0].contains("1. d4") && rest[1].contains("1. c4") && !more);
        assert_eq!(s.undo_label().as_deref(), Some("Load the PGN"), "one step of the game");
        // One game: nothing more.
        s.pgn_text = "1. d4 d5 *".into();
        assert_eq!(s.load_pgn(), (Vec::new(), false));
        // Past the cap: as many as Open PGN… reads, and said.
        let max = crate::chess_autosave::MAX_GAMES;
        s.pgn_text = (0..max + 5).map(|i| format!("[Round \"{i}\"]\n\n1. e4 *\n\n")).collect();
        let (rest, more) = s.load_pgn();
        assert_eq!((rest.len(), more), (max - 1, true));
    }

    /// Plan A8 V4: a variation the PGN could not place is kept as a comment, and Load PGN says
    /// so, with the move it stopped at when there is one.
    #[test]
    fn pgn_field_says_which_variations_it_kept_as_comments() {
        let mut s = BoardState { pgn_text: "1. e4 e5 ((1... d5)) 2. Nf3 *".into(), ..BoardState::default() };
        s.load_pgn();
        // The variation holding only that text leaves it on the move it was an alternative to,
        // e5 (plan A9-F2b, A1-06).
        assert_eq!(s.game().movetext(), "1. e4 e5 {(d5)} 2. Nf3");
        assert_eq!(s.message.as_deref(), Some("Variations kept as comments: 1 (no move before them, or nested deeper than 32)."));
        s.pgn_text = "(1. d4) 1. e4 e5 2. Ke3".into();
        s.load_pgn();
        let said = s.message.clone().unwrap_or_default();
        assert!(said.contains("Ke3") && said.contains("Variations kept as comments: 1"), "{said}");
    }

    #[test]
    fn pgn_field_loads_and_reports_where_it_stopped() {
        let mut s = BoardState { pgn_text: "1. e4 e5 2. Qh5 Nc6 3. Bc4 Nf6 4. Qxf7# 1-0".into(), ..BoardState::default() };
        s.load_pgn();
        assert_eq!(s.game().outcome(), Outcome::Checkmate);
        assert!(s.message.is_none());
        s.pgn_text = "1. e4 e5 2. Ke3".into();
        s.load_pgn();
        // What could not be played is a comment where it stopped (plan A9-F3).
        assert_eq!(s.game().movetext(), "1. e4 e5 {Ke3}");
        assert!(s.message.as_deref().is_some_and(|m| m.contains("Ke3")));
    }
}
