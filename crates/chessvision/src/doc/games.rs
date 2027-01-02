//! Games found in a document's text: move trees replayed with `cozy-chess`.
//!
//! **The tree.** A [`GameScore`] holds what PGN holds: the tag roster, the starting position (a FEN,
//! or the initial position), a comment, the moves and the result. Moves are [`Node`]s in an arena:
//! each knows its parent and its children, the first child continuing the line and the others its
//! alternatives (variations). Every node was played on a board, so its SAN is canonical and its
//! FEN is the position after it. Nodes are kept in PGN order ([`GameScore::canonical_order`]), so a
//! game written as PGN and read back is equal to itself.
//!
//! **The walk** ([`Walker`]) turns a document's blocks, in order, into games:
//!
//! - **Where a game starts.** At the first move after a diagram, from the diagram's FEN; or, with
//!   no diagram before it, at a move numbered `1.`, from the initial position. Moves anywhere else
//!   (prose such as "after 23.Nf5") have no position and stay [`MoveStatus::Unchecked`].
//! - **Which diagram.** Books print two diagrams side by side and their texts after both, so the
//!   diagram just before a first move is not always its own. When the first move is not legal
//!   there but is from a diagram nearby (this page or the one before) that no game started from,
//!   the game starts from that one, flagged [`ReviewFlag::DiagramMatchedByMove`]. A White `1.`
//!   that none of them can play and the initial position can starts from the initial position: a
//!   game collection prints a chapter's exercises before its first game. A `1.` the open
//!   game cannot play, or would take as another first move, starts a new game the same way. A move
//!   of the other side one ply before the game's start (`1.f5+` after a game from `1...f5`) that
//!   is a first move from the game's own diagram starts a second game from it: books give the
//!   solution for each side to move.
//! - **The diagram's FEN.** The first move's number fixes the full-move number, and the side to
//!   move when the reading only assumed it (`1...Kd7` under a diagram read as White to move, if the
//!   position allows Black to move; flagged [`ReviewFlag::SideFromMoveNumber`]). A reading that
//!   disagrees otherwise is kept and flagged [`ReviewFlag::SideConflict`].
//! - **"Position after" captions.** Books caption a diagram with the move that led to it
//!   (`Position after: 11...Ba6`, `Posição após 23.Nf5`). After a diagram whose next words say so,
//!   a numbered move that cannot be played from it and whose piece already stands on its square
//!   is that caption: it is not played again but gives the diagram its side to move and number
//!   (White to move at 12 after `11...Ba6`), and is [`MoveStatus::Caption`]. A reading whose side
//!   was not assumed and says otherwise keeps its side, and the move is read as any other; so is
//!   one the open game can play (a diagram reprinting the game's position names its next move).
//!   When the diagram shows a move the open game already has, and the caption names it, the game
//!   goes on from that move, whichever line was read last ([`shown_move`]): the diagram says which
//!   of the lines the caption repeats the move of.
//! - **Labelled lines.** Books name their lines `A)`, `B)`, `A1)`, `B2.1)`, `A2221)`: the lines of
//!   one group are alternatives to one another, so `A2) 11...Qc7` starts where `A1)` did, whatever
//!   line was read last, and a line named in a list starts there again under its own heading
//!   ([`label_group`]). A group's first line goes on from what was read, as any move does. Words
//!   may stand between the label and its first numbered move (`B) Nevertheless, there is a third
//!   option. 16.g3`).
//! - **Back to a game.** Books set a diagram inside a line of analysis and go on from it, which
//!   starts a game, then return to the line the analysis left. The games a diagram ended wait, up
//!   to [`MAX_PARKED`] of them, until a heading, a result or a new game longer than an opening the
//!   text quotes ([`Open::overtaken_by`]): a numbered move the open
//!   game has no place for goes back to the one that has, for its bold line's next move, for a
//!   labelled line, or for the move a diagram shows and its caption names ([`Walker::go_back`]).
//! - **The moves that follow tell the line.** A numbered move can often be played in more than one
//!   of the lines read, or not where the rules put it. The moves printed right after it, nothing
//!   between them ([`Walker::look_ahead`]), are tried too, and the line goes on from the place that
//!   plays the most of them ([`place_for`]); failing those, from one that plays all the moves its
//!   line goes on with past words, brackets and paragraphs ([`Walker::look_past`]). On a page read by OCR they also tell which piece an
//!   illegal move was ([`told_by_next`]), and a move without a number in a lost line has the one
//!   their numbers give it.
//! - **A move the line already has.** A numbered move that the line being read has at that number is
//!   no alternative to itself: it answers the move the line was an alternative to, when that one has
//!   no reply yet ([`rule_own_move`]).
//! - **Moves only spoken of.** A move without a number, in regular type, right after words, may be
//!   one the text only mentions (`9...♕d5 stops ♘e5, but 10.♖e1`). It is played when it can be,
//!   and the next move of its number is its alternative; when it cannot, and the page's text is the
//!   book's own, it stays unchecked and is no error.
//! - **Trust.** Only an accepted reading is trusted (blueprint §2). A legal reading that did not
//!   pass the gate (including one the decoder repaired) still seeds its game, so its moves are
//!   checked against the best position there is, but the game is marked untrusted and flagged
//!   [`ReviewFlag::UntrustedStart`]: replaying cleanly is evidence for the reading, not proof. An
//!   unreadable or illegal reading seeds nothing: the moves after it stay unchecked and the diagram
//!   is flagged [`ReviewFlag::NoStartPosition`].
//! - **Lines.** A move continues its line. A numbered move that points back into the line (`1...Ke8`
//!   after `1.Qh5 Kd7 2.Qf7+`) starts an alternative to the move with that number, as books write
//!   second solutions. `(` and `[` open a variation, an alternative to the last move, and `)` and `]`
//!   close it (PGN's rule). A variation whose first move is numbered as the move after the last
//!   one holds replies to it instead (`1.Kb1 (1...b3 2.Kb2; 1...a3 2.Ka2)`); the main line's own
//!   reply, when it comes, still goes first.
//! - **Failures.** A move that is illegal, ambiguous or numbered out of sequence is flagged, and its
//!   line stops: every later move of that line is [`MoveStatus::NotReached`] until a numbered move
//!   finds its place again. A numbered move that cannot be played where the reading is, outside
//!   brackets, is tried on the main line: books go back to it after an alternative written as
//!   prose. So is one that could only be an alternative to a move of the digression it follows
//!   while it is exactly the main line's next move (`2...Kd7? 3.Kf4 … 9.Kf5` and then
//!   `3.Kd4 Kf6!`): the book is back on its main line. Nothing is dropped: the printed text of a
//!   move that was not played goes into the game's comments, so the PGN still carries it.
//! - **Weight.** Annotated books print the main line in bold and their analysis in regular type.
//!   In a game with moves of both weights, a bold move after regular ones goes on from the last
//!   bold move when it can be played there (an unnumbered one only when that bold move was
//!   played), and a bold move played on the bold line makes it the main line, so analysis printed
//!   first or going on from the main line's last move stays a variation. A diagram after such
//!   analysis that shows the bold line's position is the game's: the game goes on past it. A
//!   bold move that only fits inside the analysis changes nothing. Moves all of one weight (OCR
//!   text, documents read before the weight was kept) are read as above.
//! - **Comments and NAGs.** Prose inside a game is the comment of the move before it; after that
//!   move's variations, the comment before the next move (`1.e4 {A} (1.d4 d5) {B} 1...e5`). An
//!   annotation glyph belongs to the move it follows.
//! - **Puzzles.** A diagram whose caption gives a number (`№185.`, `Exercício 12`) is remembered
//!   by it. A solution that names it (`№185. Teichmann – Lasker 1...Qh4`, a heading `Ex. 6–12`),
//!   however many pages on, closes the open game and starts its moves from that diagram (tagged
//!   `PdfPuzzle`); headings between the name and the first move (the players, the event) keep
//!   it. When several chapters number their exercises from 1, the solution's chapter is found
//!   from the structure: the chapter its label gives, a heading over it that numbers or names
//!   one chapter, or else the chapters' order ([`puzzles`]).
//! - **Where a game ends.** At the next diagram, at a heading (not a running head: one of the two
//!   pages before set the same words as a heading at the same height), at a result (`1-0`,
//!   `0-1`, `½-½`, `1/2-1/2`) outside variations, and at a new `1.` when the game started from the initial
//!   position. A result with the players after it (`1-0 Karjakin-Tomashevsky, Wijk aan Zee 2016`)
//!   is a cited game's, and the analysis goes on ([`cites_players`]); after the game's own, a
//!   numbered move that can be played on its line, with those right after it, is said of it (`1-0`,
//!   then `Because of 29.h7`; [`Open::ended`]).
//!   A diagram's game that no move started yet starts at the first one that can start it
//!   ([`Walker::start_again`]), and a move `just played` led to the diagram ([`just_played`]).
//!   The game a new `1.` stops waits while the new one may be an opening the text only quotes
//!   ([`Open::overtaken_by`]).
//!   Paragraphs and page breaks do not end a game. A diagram does not end it when it
//!   shows the position the main line reached (a book reprinting the game's position, often on
//!   the next page), or when the next move continues the main line and is not a first move from
//!   the diagram (flagged [`ReviewFlag::ContinuedPastDiagram`]).
//! - **Text after a diagram.** What is printed between a diagram and the move that settles it is
//!   held until that move: when the open game goes on past the diagram, it is read where it
//!   stands (its brackets close the variations the diagram came in, a result ends the game);
//!   when a game starts from the diagram, it is that game's first comment, less a "position
//!   after" caption whose move was read. Only when no game takes the diagram does it go to none.
//!
//! - **Rules for selections.** [`WalkRules`] adds rules first written for a selection of the page
//!   (an assumed lost bracket, moves in prose, sibling separators, more results, a lone
//!   ellipsis); a whole book reads with [`WalkRules::BOOK`], and [`Walker::fragment`] reads one
//!   game from a given position with all of them ([`super::fragment`]).
//! - **On the chess board.** [`to_game`] makes a score the chess board's game, and
//!   [`super::ChessDoc::board_game`] does it with each move's place on its page.
//!
//! Everything is bounded: [`MAX_GAME_NODES`] moves a game, [`MAX_VARIATION_DEPTH`] nested
//! variations, [`MAX_COMMENT_BYTES`] a comment, [`MAX_GAMES`] games a document.

use cozy_chess::{Board, Color};
use pdfcraft_chess::fen::{Castling, Fen, Position};
use pdfcraft_chess::origin::PgnOrigin;
use pdfcraft_chess::placement::{PieceKind, Square};
use pdfcraft_chess::repair::{CONFIDENCE_ONE_SWAP, GameContext};
use pdfcraft_chess::san::{San, SanBody, SanError};
use serde::{Deserialize, Serialize};

use super::header::GameHeader;
use super::{MoveNumber, MoveStatus, ReviewFlag, UserRect};
use crate::chess_text::unsettled_rank;

mod board;
mod puzzles;

pub use board::{BoardGame, to_game};
pub(crate) use puzzles::{Key, Name};

/// Most moves in one game, variations included.
pub const MAX_GAME_NODES: usize = 4096;
/// Most nested variations.
pub const MAX_VARIATION_DEPTH: usize = 32;
/// Longest comment, in bytes: the board's own cap (`pdfcraft_chess::game::MAX_COMMENT_LEN`), so a
/// comment the document holds is never cut on the board (plan A9-F3, A2-18: one cap, in bytes, in
/// both crates).
pub const MAX_COMMENT_BYTES: usize = pdfcraft_chess::game::MAX_COMMENT_LEN;
/// Most NAGs on one move.
pub const MAX_NAGS: usize = 8;
/// Most games in one document: as many as the numbered puzzles a document remembers
/// ([`MAX_PUZZLES`]), so a book of exercises keeps all its solutions (plan A9-L7, A2-07: at 4,096
/// the Polgár would have lost about 1,200). Past it a page says so ([`ReviewFlag::TooManyGames`]).
pub const MAX_GAMES: usize = 20_000;
/// Most legal moves listed for a reviewer.
pub const MAX_LISTED_MOVES: usize = 8;
/// Most diagrams kept that no game started from, to be matched by a later first move.
pub const MAX_SPARE_DIAGRAMS: usize = 6;
/// Most diagrams a game remembers as reprinting its position ([`Game::shown`]).
pub const MAX_SHOWN_DIAGRAMS: usize = 256;
/// Headings between a solution's label and its first move that keep the diagram it named: the
/// players' line and the event's, in books that set them as headings.
pub const MAX_NAMED_HEADINGS: u8 = 2;

/// Most numbered puzzle diagrams remembered for their solutions.
pub const MAX_PUZZLES: usize = 20_000;

/// How a game ended.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum GameResult {
    #[serde(rename = "1-0")]
    WhiteWins,
    #[serde(rename = "0-1")]
    BlackWins,
    #[serde(rename = "1/2-1/2")]
    Draw,
    #[default]
    #[serde(rename = "*")]
    Unknown,
}

impl GameResult {
    /// The PGN termination marker.
    pub fn as_pgn(self) -> &'static str {
        match self {
            GameResult::WhiteWins => "1-0",
            GameResult::BlackWins => "0-1",
            GameResult::Draw => "1/2-1/2",
            GameResult::Unknown => "*",
        }
    }

    /// A result as books and PGN print it (`*` only as PGN's own token, see [`GameResult::from_pgn`]).
    pub fn from_text(token: &str) -> Option<GameResult> {
        match token {
            "1-0" => Some(GameResult::WhiteWins),
            "0-1" => Some(GameResult::BlackWins),
            "1/2-1/2" | "½-½" => Some(GameResult::Draw),
            _ => None,
        }
    }

    pub fn from_pgn(token: &str) -> Option<GameResult> {
        if token == "*" { Some(GameResult::Unknown) } else { GameResult::from_text(token) }
    }
}

/// PGN's seven-tag roster, less the result (kept in [`GameScore::result`]).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Roster {
    pub event: String,
    pub site: String,
    pub date: String,
    pub round: String,
    pub white: String,
    pub black: String,
}

impl Default for Roster {
    fn default() -> Roster {
        let q = || "?".to_owned();
        Roster { event: q(), site: q(), date: "????.??.??".to_owned(), round: q(), white: q(), black: q() }
    }
}

/// A PGN tag outside the roster.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tag {
    pub name: String,
    pub value: String,
}

/// One move of a game.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Node {
    /// Canonical English SAN, with the check or mate mark the position gives it.
    pub san: String,
    /// Half-moves from White's first move: 0 is `1.`, 1 is `1...`.
    pub ply: u32,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub nags: Vec<u16>,
    /// A comment printed before the move: a variation's first move's, or one printed after the
    /// variations of the move before it. Other text before a move is the comment of the move
    /// before it.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub comment_before: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub comment: String,
    /// The position after the move.
    pub fen: String,
    /// The move before it (`None` for a first move).
    pub parent: Option<usize>,
    /// The moves after it: the first continues the line, the others are its alternatives.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub children: Vec<usize>,
}

/// What PGN carries of a game.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GameScore {
    pub roster: Roster,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub extra_tags: Vec<Tag>,
    /// The starting position; `None` for the initial position.
    pub start_fen: Option<String>,
    /// The comment before the first move.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub comment: String,
    pub nodes: Vec<Node>,
    /// The first moves: the main one first, then its alternatives.
    pub roots: Vec<usize>,
    pub result: GameResult,
}

/// Why a move could not be added.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum PlayError {
    /// No legal move matches; the nearest legal moves, for the reviewer.
    Illegal(Vec<String>),
    /// Several legal moves match.
    Ambiguous(Vec<String>),
    /// [`MAX_GAME_NODES`] or [`MAX_VARIATION_DEPTH`] reached.
    TooLarge,
    /// The position to play from is missing or not legal.
    NoPosition,
}

/// The ply of a move number: `1.` is 0, `1...` is 1.
pub(crate) fn ply_of(number: MoveNumber) -> u32 {
    (u32::from(number.number).saturating_sub(1)).saturating_mul(2).saturating_add(u32::from(number.black))
}

/// The move number a ply is printed with.
pub(crate) fn number_of(ply: u32) -> MoveNumber {
    MoveNumber { number: u16::try_from(ply / 2 + 1).unwrap_or(u16::MAX), black: ply % 2 == 1 }
}

fn ply_of_board(board: &Board) -> u32 {
    (u32::from(board.fullmove_number()).saturating_sub(1)).saturating_mul(2).saturating_add(u32::from(board.side_to_move() == Color::Black))
}

/// The legal moves `san` could mean when its disambiguation does not single one out.
fn fitting(board: &Board, san: &San) -> Vec<String> {
    let SanBody::Move { piece, from_file, from_rank, to, promotion, .. } = san.body else { return Vec::new() };
    pdfcraft_chess::legal_moves(board)
        .into_iter()
        .filter(|mv| from_file.is_none_or(|f| f == mv.from.file() as u8) && from_rank.is_none_or(|r| r == mv.from.rank() as u8))
        .filter_map(|mv| San::from_move(board, mv).ok())
        .filter(|s| matches!(s.body, SanBody::Move { piece: p, to: t, promotion: pr, .. } if p == piece && t == to && (promotion.is_none() || pr == promotion)))
        .map(|s| s.to_english())
        .take(MAX_LISTED_MOVES)
        .collect()
}

/// Legal moves to the square `san` names, for a reviewer looking at an illegal move.
fn near(board: &Board, san: &San) -> Vec<String> {
    let SanBody::Move { to, .. } = san.body else { return Vec::new() };
    pdfcraft_chess::legal_moves(board)
        .into_iter()
        .filter_map(|mv| San::from_move(board, mv).ok())
        .filter(|s| matches!(s.body, SanBody::Move { to: t, .. } if t == to))
        .map(|s| s.to_english())
        .take(MAX_LISTED_MOVES)
        .collect()
}

/// Why a move whose rank was printed as an `S` was played as it was ([`Walker::play`]).
const WHY_RANK: &str = "an S an old OCR layer sets for a 5 or an 8: the position and the moves after it take only this one";

/// Whether the move printed as `text` has an `S` for its rank ([`unsettled_rank`]).
pub(super) fn is_unsettled(text: &str) -> bool {
    unsettled_rank(&text.chars().collect::<Vec<_>>()).is_some()
}

/// The other reading of `san`, a piece's move whose rank `text` has as an `S`
/// ([`unsettled_rank`]) and that was read with a 5: the same move to the 8th rank.
fn to_the_eighth(text: &str, san: &San) -> Option<San> {
    if !is_unsettled(text) {
        return None;
    }
    let SanBody::Move { piece: Some(piece), from_file, from_rank, capture, to, promotion: None } = san.body else { return None };
    let to = pdfcraft_chess::placement::Square::new(to.file(), 7)?;
    Some(San { body: SanBody::Move { piece: Some(piece), from_file, from_rank, capture, to, promotion: None }, suffix: san.suffix.clone() })
}

/// File letters an OCR reads for each other: a scan loses the bar of an `e`, and the `c` left
/// takes it back (`cxf4` for `exf4`); 0-based, `c` is 2 and `e` is 4.
const MISREAD_FILES: [(u8, u8); 2] = [(2, 4), (4, 2)];

/// The one reading of an illegal `san` that is legal after `at` with one file letter an OCR
/// mixes up read as the other ([`MISREAD_FILES`]): `None` when no reading is legal, or several
/// readings fit (a legal move each, or one that several moves fit).
fn misread(score: &GameScore, at: Option<usize>, san: &San) -> Option<San> {
    use pdfcraft_chess::placement::Square;
    use pdfcraft_chess::san::Castle;
    // Castling that lost a zero in the scan, where only the other one can be played.
    if let SanBody::Castle(side) = san.body {
        let other = if side == Castle::Short { Castle::Long } else { Castle::Short };
        let castled = San { body: SanBody::Castle(other), suffix: san.suffix.clone() };
        return score.board_after(at).filter(|b| castled.to_move(b).is_ok()).map(|_| castled);
    }
    let SanBody::Move { piece, from_file, from_rank, capture, to, promotion } = san.body else { return None };
    let other = |file: u8| MISREAD_FILES.iter().find(|(a, _)| *a == file).map(|(_, b)| *b);
    let mut readings = Vec::new();
    if let Some(from) = from_file.and_then(other) {
        readings.push(SanBody::Move { piece, from_file: Some(from), from_rank, capture, to, promotion });
    }
    if let Some(to) = other(to.file()).and_then(|file| Square::new(file, to.rank())) {
        readings.push(SanBody::Move { piece, from_file, from_rank, capture, to, promotion });
    }
    let board = score.board_after(at)?;
    let mut fitting = readings
        .into_iter()
        .map(|body| San { body, suffix: san.suffix.clone() })
        .filter(|s| matches!(s.to_move(&board), Ok(_) | Err(SanError::Ambiguous(_))));
    let first = fitting.next()?;
    (fitting.next().is_none() && first.to_move(&board).is_ok()).then_some(first)
}

/// The fewest moves after an illegal one that must play for them to say what it was
/// ([`told_by_next`]).
const MIN_TOLD_BY: usize = 3;

/// What the illegal piece's move `san` of a page read by OCR was, told by the moves right after it
/// (`ahead`): the one other piece that can go to its square after `at` and from which the most of
/// them can be played, [`MIN_TOLD_BY`] at least. A figurine is often read as another (`♔a3` for
/// `♕a3`), and its line was lost there. `None` when two pieces play as many, or when they play as
/// well without the move, which then is no move of this line. A pawn's move or a square read
/// otherwise was tried and left out: mostly the position was wrong, not the print.
///
/// A king printed on a square it is not beside is no king wherever the line is (`3.♗c4 ♔c5`): when
/// only one other piece can go there, fewer moves after it are enough, when all of them play.
fn told_by_next(score: &GameScore, at: Option<usize>, san: &San, ahead: &[San]) -> Option<San> {
    let SanBody::Move { piece, to, capture, .. } = san.body else { return None };
    let board = score.board_after(at)?;
    let king = Square::from_index(board.king(board.side_to_move()) as usize)?;
    let beside = king.file().abs_diff(to.file()) <= 1 && king.rank().abs_diff(to.rank()) <= 1;
    let no_king = piece == Some(PieceKind::King) && !beside;
    let fewest = if no_king { 1 } else { MIN_TOLD_BY };
    if piece.is_none() || ahead.len() < fewest {
        return None;
    }
    let least = fewest.saturating_add(1);
    if let Some((next, rest)) = ahead.split_first()
        && run_length(board.clone(), next, rest) >= fewest
    {
        return None;
    }
    let mut best: Option<(usize, San)> = None;
    let mut tied = false;
    let mut readings = 0usize;
    for mv in pdfcraft_chess::legal_moves(&board) {
        let Ok(reading) = San::from_move(&board, mv) else { continue };
        let SanBody::Move { piece: p, to: t, capture: c, .. } = reading.body else { continue };
        if t != to || c != capture || p.is_none() || p == piece {
            continue;
        }
        readings = readings.saturating_add(1);
        let plays = run_length(board.clone(), &reading, ahead);
        match best.as_ref().map_or(0, |(most, _)| *most) {
            most if plays > most => {
                best = Some((plays, reading));
                tied = false;
            }
            most => tied |= plays == most,
        }
    }
    let enough = |plays: usize| plays > MIN_TOLD_BY || (plays >= least && plays > ahead.len() && readings == 1);
    best.filter(|(plays, _)| !tied && enough(*plays)).map(|(_, reading)| San { body: reading.body, suffix: san.suffix.clone() })
}

/// The fewest moves after an illegal one that must play for them to say it was another with one
/// sign changed ([`told_by_many`]), and how many more than after any other such move.
const MIN_TOLD_BY_MANY: usize = 5;
const TOLD_BY_MANY_LEAD: usize = 3;

/// What the illegal `san`, misread or misprinted (`60.♗f2` where a book means `60.♗f3`), was, told by a
/// long run of the moves after it (`ahead`): the one legal move a sign or two from it (another to its square, whatever the piece and the
/// capture: `b4` for `♗b4`; else the same piece to a square with its file or its rank changed:
/// `♕h2` for `♕b2`) after which [`MIN_TOLD_BY_MANY`] of them can be played, and
/// [`TOLD_BY_MANY_LEAD`] more than after any other.
fn told_by_many(score: &GameScore, at: Option<usize>, san: &San, ahead: &[San]) -> Option<San> {
    let SanBody::Move { piece, to, capture, .. } = san.body else { return None };
    if ahead.len() < MIN_TOLD_BY_MANY {
        return None;
    }
    let board = score.board_after(at)?;
    let legal: Vec<(San, usize, bool)> = pdfcraft_chess::legal_moves(&board)
        .into_iter()
        .filter_map(|mv| San::from_move(&board, mv).ok())
        .filter_map(|s| {
            let SanBody::Move { piece: p, to: t, capture: c, .. } = s.body else { return None };
            let near = p == piece && c == capture && (t.file() == to.file()) != (t.rank() == to.rank());
            (t == to || near).then(|| (t == to, s))
        })
        .map(|(same, s)| {
            let plays = run_length(board.clone(), &s, ahead).saturating_sub(1);
            (s, plays, same)
        })
        .collect();
    // A move to the printed square first: fewer signs have to be wrong.
    [true, false].into_iter().find_map(|square| {
        let (best, plays, _) = legal.iter().filter(|(_, _, same)| *same == square).max_by_key(|(_, plays, _)| *plays)?;
        let others = legal.iter().filter(|(s, _, same)| *same == square && s.body != best.body).map(|(_, plays, _)| *plays).max().unwrap_or(0);
        (*plays >= MIN_TOLD_BY_MANY && *plays >= others.saturating_add(TOLD_BY_MANY_LEAD))
            .then(|| San { body: best.body, suffix: san.suffix.clone() })
    })
}

/// Why an illegal move was played as another reading of it.
#[derive(Clone, Copy, Debug)]
enum Told {
    /// One misread file letter explains it ([`misread`]).
    File,
    /// The moves after it do ([`told_by_next`]).
    Next,
}

impl Told {
    fn why(self) -> &'static str {
        match self {
            Told::File => "a file letter an OCR mixes up (c for e) read as the other: only that move is legal here",
            Told::Next => "the printed move is illegal here, and only this reading of it lets the moves after it be played",
        }
    }
}

/// Play `san` after `at` ([`GameScore::play`]); an illegal move is played as the reading that one
/// misread file letter explains or the next moves tell (with `misreads`: [`misread`],
/// [`told_by_next`]), or a long run of the moves after it tells, misread or misprinted
/// ([`told_by_many`]), which is returned with its node.
fn play_read(
    score: &mut GameScore,
    at: Option<usize>,
    san: &San,
    misreads: bool,
    ahead: &[San],
    far: &[San],
) -> Result<(usize, Option<(San, Told)>), PlayError> {
    match score.play(at, san, true) {
        Err(PlayError::Illegal(near)) => {
            let of_ocr = || {
                let by_file = misread(score, at, san).map(|reading| (reading, Told::File));
                by_file.or_else(|| told_by_next(score, at, san, ahead).map(|reading| (reading, Told::Next)))
            };
            let told = misreads.then(of_ocr).flatten().or_else(|| told_by_many(score, at, san, far).map(|reading| (reading, Told::Next)));
            if let Some((reading, told)) = told
                && let Ok(node) = score.play(at, &reading, true)
            {
                return Ok((node, Some((reading, told))));
            }
            Err(PlayError::Illegal(near))
        }
        played => played.map(|node| (node, None)),
    }
}

/// Append `text` to a comment: whitespace collapsed to single spaces, `}` (which would end a PGN
/// comment) written `)`, at most [`MAX_COMMENT_BYTES`] bytes, cut between words. Returns
/// whether anything was cut. Idempotent, so the builder and the PGN reader agree.
pub fn append_comment(target: &mut String, text: &str) -> bool {
    let mut count = target.len();
    for word in text.split_whitespace() {
        // `}` and `)` are one byte each, so the word keeps its length.
        let need = word.len().saturating_add(usize::from(!target.is_empty()));
        if count.saturating_add(need) > MAX_COMMENT_BYTES {
            return true;
        }
        if !target.is_empty() {
            target.push(' ');
        }
        target.extend(word.chars().map(|c| if c == '}' { ')' } else { c }));
        count = count.saturating_add(need);
    }
    false
}

impl GameScore {
    /// An empty game from `start_fen` (`None`: the initial position). The FEN is not checked here;
    /// moves cannot be added to a game whose FEN is not a legal position.
    pub fn new(start_fen: Option<String>) -> GameScore {
        GameScore {
            roster: Roster::default(),
            extra_tags: Vec::new(),
            start_fen,
            comment: String::new(),
            nodes: Vec::new(),
            roots: Vec::new(),
            result: GameResult::Unknown,
        }
    }

    /// The starting position, when it is legal.
    pub fn start_board(&self) -> Option<Board> {
        match &self.start_fen {
            None => Some(Board::default()),
            Some(fen) => pdfcraft_chess::fen::board_from_fen(fen.trim()).ok(),
        }
    }

    /// The position after node `at` (`None`: the starting position).
    pub fn board_after(&self, at: Option<usize>) -> Option<Board> {
        match at {
            None => self.start_board(),
            Some(n) => pdfcraft_chess::fen::board_from_fen(&self.nodes.get(n)?.fen).ok(),
        }
    }

    /// The ply of the first move.
    pub fn start_ply(&self) -> Option<u32> {
        self.start_board().map(|b| ply_of_board(&b))
    }

    /// The ply of the move after node `at`.
    fn next_ply(&self, at: Option<usize>) -> Option<u32> {
        match at {
            None => self.start_ply(),
            Some(n) => Some(self.nodes.get(n)?.ply.saturating_add(1)),
        }
    }

    /// The moves after node `at` (`None`: the first moves).
    pub fn children(&self, at: Option<usize>) -> &[usize] {
        match at {
            None => &self.roots,
            Some(n) => self.nodes.get(n).map_or(&[], |node| &node.children),
        }
    }

    /// The main line's nodes.
    pub fn mainline(&self) -> Vec<usize> {
        let mut out = Vec::new();
        let mut next = self.roots.first().copied();
        while let Some(n) = next {
            if out.len() >= self.nodes.len() {
                break;
            }
            out.push(n);
            next = self.nodes.get(n).and_then(|node| node.children.first().copied());
        }
        out
    }

    /// Whether node `n` starts a variation: it is not the first of its siblings.
    pub fn starts_variation(&self, n: usize) -> bool {
        self.nodes.get(n).is_some_and(|node| self.children(node.parent).first() != Some(&n))
    }

    /// How many variations deep node `n` is.
    fn depth(&self, n: usize) -> usize {
        let mut depth = 0usize;
        let mut cur = Some(n);
        for _ in 0..=self.nodes.len() {
            let Some(c) = cur else { break };
            let Some(node) = self.nodes.get(c) else { break };
            depth = depth.saturating_add(usize::from(self.starts_variation(c)));
            cur = node.parent;
        }
        depth
    }

    /// Where the move numbered `ply` is on the path from node `at` back to the start: the node
    /// before it (`Some(None)` for a first move). `None` when the path has no such move.
    fn before_ply(&self, at: Option<usize>, ply: u32) -> Option<Option<usize>> {
        let mut cur = at;
        for _ in 0..=self.nodes.len() {
            let node = self.nodes.get(cur?)?;
            if node.ply == ply {
                return Some(node.parent);
            }
            cur = node.parent;
        }
        None
    }

    /// Play `san` after node `at`. With `reuse`, a move already there is returned instead of
    /// added twice. Returns the move's node.
    pub(crate) fn play(&mut self, at: Option<usize>, san: &San, reuse: bool) -> Result<usize, PlayError> {
        let board = self.board_after(at).ok_or(PlayError::NoPosition)?;
        let ply = self.next_ply(at).ok_or(PlayError::NoPosition)?;
        let mv = match san.to_move(&board) {
            Ok(mv) => mv,
            Err(SanError::Ambiguous(_)) => return Err(PlayError::Ambiguous(fitting(&board, san))),
            Err(_) => return Err(PlayError::Illegal(near(&board, san))),
        };
        let canonical = San::from_move(&board, mv).map_err(|_| PlayError::Illegal(Vec::new()))?.to_english();
        if reuse && let Some(&n) = self.children(at).iter().find(|&&c| self.nodes.get(c).is_some_and(|node| node.san == canonical)) {
            return Ok(n);
        }
        let alternative = !self.children(at).is_empty();
        let depth = at.map_or(0, |a| self.depth(a)).saturating_add(usize::from(alternative));
        if self.nodes.len() >= MAX_GAME_NODES || depth > MAX_VARIATION_DEPTH {
            return Err(PlayError::TooLarge);
        }
        let mut after = board;
        after.try_play(mv).map_err(|_| PlayError::Illegal(Vec::new()))?;
        let id = self.nodes.len();
        self.nodes.push(Node {
            san: canonical,
            ply,
            nags: Vec::new(),
            comment_before: String::new(),
            comment: String::new(),
            fen: after.to_string(),
            parent: at,
            children: Vec::new(),
        });
        match at.and_then(|a| self.nodes.get_mut(a)) {
            Some(parent) => parent.children.push(id),
            None => self.roots.push(id),
        }
        Ok(id)
    }

    /// The nodes in PGN order: a move, then each of its alternatives with their lines, then the
    /// move after it. Nodes the tree does not reach (or reaches deeper than
    /// [`MAX_VARIATION_DEPTH`], or a second time) are left out.
    pub fn canonical_order(&self) -> Vec<usize> {
        let mut out = Vec::with_capacity(self.nodes.len());
        let mut seen = vec![false; self.nodes.len()];
        if let Some((&first, alternatives)) = self.roots.split_first() {
            self.order_line(first, alternatives, 0, &mut out, &mut seen);
        }
        out
    }

    fn order_line(&self, start: usize, alternatives: &[usize], depth: usize, out: &mut Vec<usize>, seen: &mut [bool]) {
        let (mut current, mut alternatives) = (start, alternatives);
        loop {
            match seen.get_mut(current) {
                Some(s) if !*s => *s = true,
                _ => return,
            }
            out.push(current);
            if depth < MAX_VARIATION_DEPTH {
                for &alt in alternatives {
                    self.order_line(alt, &[], depth + 1, out, seen);
                }
            }
            let Some((&next, rest)) = self.nodes.get(current).and_then(|n| n.children.split_first()) else { return };
            (current, alternatives) = (next, rest);
        }
    }

    /// Put the nodes in [`GameScore::canonical_order`]. Returns where each old node went.
    pub(crate) fn reorder_canonical(&mut self) -> Vec<Option<usize>> {
        let order = self.canonical_order();
        let mut map = vec![None; self.nodes.len()];
        for (new, &old) in order.iter().enumerate() {
            if let Some(m) = map.get_mut(old) {
                *m = Some(new);
            }
        }
        let remap = |i: usize| map.get(i).copied().flatten();
        let nodes = order
            .iter()
            .filter_map(|&old| self.nodes.get(old))
            .map(|n| Node { parent: n.parent.and_then(remap), children: n.children.iter().filter_map(|&c| remap(c)).collect(), ..n.clone() })
            .collect();
        self.roots = self.roots.iter().filter_map(|&r| remap(r)).collect();
        self.nodes = nodes;
        map
    }

    /// Make node `n` the first of its siblings: the line its parent goes on with.
    pub(crate) fn put_first(&mut self, n: usize) {
        let parent = self.nodes.get(n).and_then(|node| node.parent);
        let siblings = match parent {
            None => &mut self.roots,
            Some(p) => match self.nodes.get_mut(p) {
                Some(node) => &mut node.children,
                None => return,
            },
        };
        if let Some(i) = siblings.iter().position(|&c| c == n) {
            let node = siblings.remove(i);
            siblings.insert(0, node);
        }
    }

    /// Whether the line to node `to` goes through node `at` (`None`: the starting position, which
    /// every line goes through).
    fn leads_to(&self, at: Option<usize>, to: Option<usize>) -> bool {
        let Some(at) = at else { return true };
        let mut cur = to;
        for _ in 0..=self.nodes.len() {
            let Some(c) = cur else { return false };
            if c == at {
                return true;
            }
            cur = self.nodes.get(c).and_then(|node| node.parent);
        }
        false
    }

    /// Make the line through node `n` the main line: `n` and each move before it go first.
    fn put_line_first(&mut self, n: usize) {
        let mut cur = Some(n);
        for _ in 0..=self.nodes.len() {
            let Some(c) = cur else { break };
            self.put_first(c);
            cur = self.nodes.get(c).and_then(|node| node.parent);
        }
    }

    /// Put text that came after the variations of the move before node `n` into `n`'s own
    /// `comment_before` (`1.e4 {A} (1.d4 d5) {B} 1...e5`: `B` is `e5`'s). Where PGN has no place
    /// for it when the game is done, [`GameScore::settle_comments_before`] moves it. Returns
    /// whether anything was cut.
    pub(crate) fn put_before(&mut self, n: usize, text: &str) -> bool {
        self.nodes.get_mut(n).is_some_and(|node| append_comment(&mut node.comment_before, text))
    }

    /// Whether PGN holds a comment before node `n` as `n`'s own: after the `(` of the variation
    /// `n` starts, or after the `)` of the variations of the move before it (that move is the
    /// first of its siblings, and has others).
    fn holds_before(&self, n: usize) -> bool {
        if self.starts_variation(n) {
            return true;
        }
        let Some(p) = self.nodes.get(n).and_then(|node| node.parent) else { return false };
        let siblings = self.children(self.nodes.get(p).and_then(|node| node.parent));
        siblings.len() > 1 && siblings.first() == Some(&p)
    }

    /// A comment before a move where PGN has no place for one (the variations it came after
    /// were not played, or the lines were put in another order since) goes where PGN reads it:
    /// to the move before's comment, or the game's. So the game reads back from its PGN as it
    /// is. Returns whether anything was cut.
    pub(crate) fn settle_comments_before(&mut self) -> bool {
        let mut cut = false;
        for n in 0..self.nodes.len() {
            if self.nodes.get(n).is_some_and(|node| !node.comment_before.is_empty()) && !self.holds_before(n) {
                let text = self.nodes.get_mut(n).map(|node| std::mem::take(&mut node.comment_before)).unwrap_or_default();
                cut |= self.comment_before(n, &text);
            }
        }
        cut
    }

    /// Put text that came before node `n`: its own `comment_before` when it starts a variation,
    /// else the comment of the move before it (or of the game).
    pub(crate) fn comment_before(&mut self, n: usize, text: &str) -> bool {
        let starts = self.starts_variation(n);
        let parent = self.nodes.get(n).and_then(|node| node.parent);
        let target = if starts {
            self.nodes.get_mut(n).map(|node| &mut node.comment_before)
        } else {
            match parent {
                Some(p) => self.nodes.get_mut(p).map(|node| &mut node.comment),
                None => Some(&mut self.comment),
            }
        };
        target.is_some_and(|t| append_comment(t, text))
    }
}

/// A move's node: [`super::ChessDoc::games`]`[game].score.nodes[node]`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NodeRef {
    pub game: usize,
    pub node: usize,
}

/// Where a game's starting position came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum GameOrigin {
    /// The moves started at `1.` with no diagram before them.
    Initial,
    /// The diagram before the moves: page index and the diagram's number on it.
    Diagram { page: u32, diagram: usize, accepted: bool },
    /// The position the text before the moves gives in words, on that page (`White: ♔e4, a4; Black: …`).
    Words { page: u32 },
}

/// A review flag of a game, and where on the page it was raised.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct GameFlag {
    pub page: u32,
    pub source_rect: Option<UserRect>,
    pub flag: ReviewFlag,
}

/// A game found in the document.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Game {
    pub origin: GameOrigin,
    /// Starts from the initial position or from an accepted reading.
    pub trusted: bool,
    /// The page its first move is on.
    pub page: u32,
    pub score: GameScore,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub flags: Vec<GameFlag>,
    /// The diagrams that came while it was read and show the position its main line had reached
    /// (a book reprinting the game's position), at most [`MAX_SHOWN_DIAGRAMS`]: the PGN marks the
    /// move with `$220` and gives them no game of their own (plan A8 P8b).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub shown: Vec<DiagramAt>,
}

/// A diagram of the document: the one address of a diagram ([`super::DiagramAt`], plan A9-T2b).
pub use super::DiagramAt;

impl Game {
    /// The starting position as a repair context (`pdfcraft_chess::repair`), for repairing this
    /// game's text against it. `None` when it is not a legal position.
    pub fn context(&self) -> Option<GameContext> {
        match &self.score.start_fen {
            None => Some(GameContext::game_start()),
            Some(fen) => GameContext::from_fen(fen),
        }
    }
}

/// A diagram as the start of the moves after it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Seed {
    pub page: u32,
    pub diagram: usize,
    /// The puzzle number its caption gives.
    pub puzzle: Option<u32>,
    /// The reading's position, when it is legal with its side to move.
    pub fen: Option<Fen>,
    pub accepted: bool,
    pub side_assumed: bool,
    /// The text gave it in words: `diagram` is no diagram of the page, only a number of its own.
    pub worded: bool,
}

/// Where an event is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Loc {
    pub page: u32,
    pub rect: Option<UserRect>,
}

/// What became of a move.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct MoveOutcome {
    pub status: MoveStatus,
    pub node: Option<NodeRef>,
    pub san: Option<String>,
    pub fen: Option<String>,
    /// The position an illegal or ambiguous move was tried in, as a FEN (PGN toolbar T10: where
    /// the legal moves near it are looked for).
    pub tried: Option<String>,
    /// The move was played as another reading of it ([`WalkRules::misread_files`]): the flag
    /// saying so, for the move's own review list, which a walk of the page read before keeps
    /// (its SAN is then the reading's, and nothing is read again).
    pub repaired: Option<ReviewFlag>,
    /// The move was played but its printed marks say otherwise ([`ReviewFlag::NotationMismatch`]).
    pub mismatch: Option<ReviewFlag>,
}

impl MoveOutcome {
    fn status(status: MoveStatus) -> MoveOutcome {
        MoveOutcome { status, node: None, san: None, fen: None, tried: None, repaired: None, mismatch: None }
    }
}

#[derive(Clone, Debug, Default)]
enum Anchor {
    /// No diagram waits for its moves.
    #[default]
    None,
    Seed(Seed),
    /// The last diagram could not seed its moves: they stay unchecked until the next diagram or
    /// heading.
    Blocked,
}

/// One line being read: the main line, or a variation.
#[derive(Clone, Debug, Default)]
struct Line {
    /// The last move played in it (`None`: its starting position).
    cursor: Option<usize>,
    /// A move was played in it.
    moved: bool,
    /// Printed moves since the last one played (0: the line is going). Starts at 2 for a variation
    /// whose starting position is not known.
    skipped: u32,
    /// The last printed move was played, so an annotation after it is its own.
    last_ok: bool,
    /// Its last move was read without a number after prose, in regular type: as likely a move the
    /// text only speaks of (`stops ♘e5 because of the mate`) as one it plays.
    spoken: bool,
    /// Text before the line's first move, or, after its last move's variations, before its next
    /// move ([`Line::after_variations`]).
    pending: String,
    /// A variation not yet moved in: the move it was opened after. Its first move may be a reply
    /// to that move instead of an alternative to it.
    after: Option<usize>,
    /// A variation of this line closed since its last move: text from here on comes after those
    /// variations, so it is the next move's comment before (`1.e4 {A} (1.d4 d5) {B} 1...e5`),
    /// not the last move's (plan A9-L2, A2-02).
    after_variations: bool,
    /// Opened by `[`, not `(`: a variation with no move goes back to the text in its own brackets
    /// (plan A9-L7, A2-12).
    square: bool,
}

#[derive(Clone, Debug)]
struct Open {
    game: usize,
    /// `[0]` is the main line; the rest are the open variations, innermost last.
    lines: Vec<Line>,
    /// Brackets opened beyond [`MAX_VARIATION_DEPTH`], only counted.
    overflow: usize,
    truncated: bool,
    too_large: bool,
    /// Moves whose first reply was read inside brackets: the main line's own reply goes first.
    replies: Vec<usize>,
    /// The diagram the game started from.
    seed: Option<Seed>,
    /// The last move a bold move put on the main level (`None`: none yet, the starting position).
    /// Books print their main line in bold and their analysis in regular type.
    bold_tip: Option<usize>,
    /// A regular move was read on the main level since the last bold one (or since the start):
    /// the reading may have left the bold line.
    strayed: bool,
    /// A regular move was read in this game: with bold ones, the book marks its main line by
    /// weight.
    regular_seen: bool,
    /// The last bold move read on the main level could not be played.
    bold_failed: bool,
    /// A bold move was read in the brackets open now ([`Walker::leave_unclosed`]).
    bold_inside: bool,
    /// The game's result is of a game the text cites ([`cites_players`]), or its own: a move
    /// after it says it was the other's.
    cited: bool,
    /// The game's own result was read: the book may still speak of its moves (`1-0`, then `Because
    /// of 29.h7`), and nothing else goes back to it ([`Walker::go_back`]).
    ended: bool,
    /// The game from the initial position that began while this one was read. When it is only an
    /// opening the text quotes, at most [`MAX_QUOTED`] moves, the text may go back to this one.
    overtaken_by: Option<usize>,
    /// It is an opening quoted in brackets (`(1.d4 ♘f6 2.c4 e6)`): their end is its own
    /// ([`Walker::close_variation`]).
    quoted: bool,
    /// The alternative the line being read left the one it goes back to for.
    aside: Option<Aside>,
}

/// An alternative to a move of the line, on the main level ([`rule_aside`]).
#[derive(Clone, Copy, Debug)]
struct Aside {
    /// The last move of the line it left.
    back: usize,
    /// The paragraph it is in ([`Walker::paragraph`]).
    paragraph: u32,
    /// A sentence ended that paragraph after its last move: it only spoke of the alternative.
    said: bool,
}

impl Open {
    fn new(game: usize, seed: Option<Seed>) -> Open {
        Open {
            game,
            lines: vec![Line::default()],
            overflow: 0,
            truncated: false,
            too_large: false,
            replies: Vec::new(),
            seed,
            bold_tip: None,
            strayed: false,
            regular_seen: false,
            bold_failed: false,
            bold_inside: false,
            cited: false,
            ended: false,
            overtaken_by: None,
            quoted: false,
            aside: None,
        }
    }
}

/// The finished walk.
#[derive(Debug, Default)]
pub(crate) struct Done {
    pub games: Vec<Game>,
    remaps: Vec<Vec<Option<usize>>>,
    /// Diagrams `(page, number)` that had moves after them but could not seed a game.
    pub blocked: Vec<(u32, usize)>,
    /// Diagrams `(page, number)` a game started from at a printed move number it believed
    /// (`1.e4`, `23...Rd4`): the number says who is to move there (plan A9-L6b).
    pub numbered: Vec<(u32, usize)>,
    /// The first page where a game could not start because the document holds [`MAX_GAMES`].
    pub capped: Option<u32>,
}

impl Done {
    /// A node reference made while its game was open, as it is in the finished game.
    pub fn remap(&self, r: NodeRef) -> Option<NodeRef> {
        let node = (*self.remaps.get(r.game)?.get(r.node)?)?;
        Some(NodeRef { game: r.game, node })
    }
}

/// Finds games in a document's events, in reading order.
#[derive(Debug, Default)]
pub(crate) struct Walker {
    games: Vec<Game>,
    remaps: Vec<Vec<Option<usize>>>,
    anchor: Anchor,
    open: Option<Open>,
    /// The games a diagram ended, the latest last, at most [`MAX_PARKED`]: the text may go back
    /// to one ([`Walker::go_back`]).
    parked: Vec<Open>,
    /// A diagram came while a game was open: whether the game goes on past it is decided by the
    /// next move. Only set while `open` is.
    held: bool,
    /// Diagrams no game started from yet, oldest first, at most [`MAX_SPARE_DIAGRAMS`].
    spare: Vec<Seed>,
    /// The next game starts from a spare diagram its first move matched.
    matched: bool,
    /// Numbered puzzle diagrams, by chapter, for the solutions that name them; at most
    /// [`MAX_PUZZLES`].
    puzzles: puzzles::Puzzles,
    blocked: Vec<(u32, usize)>,
    /// See [`Done::numbered`]; one per game at most.
    numbered: Vec<(u32, usize)>,
    /// See [`Done::capped`].
    capped: Option<u32>,
    /// The reading rules beyond the walker's own.
    rules: WalkRules,
    /// Fragment mode ([`Walker::fragment`]): one game from a given position, never split.
    fragment: bool,
    /// The page being read was read from its picture ([`Walker::read_by_ocr`]).
    ocr: bool,
    /// A variation was opened by two brackets set together (`((9...exd4`), read as one: two that
    /// close it together are one too.
    doubled: bool,
    /// A heading over the solutions was read, and no diagram since ([`Walker::solving`]).
    solving: bool,
    /// Prose words were read since the last move or bracket ([`WalkRules::prose_moves`]).
    prose_seen: bool,
    /// The last word of the prose read since the last move or bracket, in lower case and without
    /// the punctuation around it ([`WalkRules::prose_squares`]).
    prose_word: Option<String>,
    /// The text since the last move ends in an ellipsis standing alone ([`WalkRules::ellipsis`]).
    ellipsis: bool,
    /// A separator was read inside brackets ([`WalkRules::separators`]).
    separator: Separator,
    /// In fragment mode, the text after the result that ended the game.
    rest: Option<String>,
    /// The words just before the move about to be read, after a diagram no move has settled yet,
    /// end in a "position after" cue ([`after_cue`]).
    caption: bool,
    /// The words just before the move about to be read end in such a cue, diagram or not.
    cued: bool,
    /// The line label the text before the next move ends in ([`ending_label`]).
    label: Option<LineLabel>,
    /// The moves printed right after the move about to be read, nothing between them
    /// ([`Walker::look_ahead`]).
    ahead: Vec<San>,
    /// The moves the line of the move about to be read goes on with, past the words between them
    /// ([`Walker::look_past`]).
    past: Vec<San>,
    /// The number the next move has by the ones after it, when it is printed without one
    /// ([`Walker::look_ahead`]).
    implied: Option<MoveNumber>,
    /// The two readings of the move being read when its rank was printed as an `S` and nothing
    /// says which of them it is ([`Walker::play`]).
    unsettled: Option<Vec<String>>,
    /// The labelled lines of the games read, by their latest use.
    labels: Vec<LabelledLine>,
    /// The diagram (page, index) a solution named ([`Walker::puzzle`]) while it waits for its
    /// first move, and how many headings kept it since: the players and the event before that
    /// move keep it, up to [`MAX_NAMED_HEADINGS`].
    named: Option<(u32, usize, u8)>,
    /// Headers no game took yet ([`Walker::header`]), oldest first, at most
    /// [`MAX_PENDING_HEADERS`]: each with its page and its box.
    headers: Vec<(u32, Option<UserRect>, GameHeader)>,
    /// What was printed between a diagram and the move that settles it ([`Held`]).
    held_text: Held,
    /// The words just read say that the next move comes after another ([`follows_another`]).
    follows: bool,
    /// The paragraph being read, counted from the walk's start; whether nothing of it was read yet, and
    /// whether words that end a sentence were read since the last move.
    paragraph: u32,
    starts: bool,
    said: bool,
    /// The game about to start is an opening quoted in brackets ([`Open::quoted`]).
    quoting: bool,
}

/// A piece of what was printed between a diagram and the move that settles it.
#[derive(Clone, Debug, PartialEq)]
enum HeldItem {
    Text(String),
    Nag(u16),
}

/// What was printed between a diagram and the move that settles it (plan A9-L2, A2-01): prose,
/// brackets and signs. When the open game goes on past the diagram it is read then, in its place
/// (its brackets and a result count); a game that starts from the diagram takes the part after
/// that diagram as its first comment; and when no game takes the diagram, nobody does. At most
/// [`MAX_COMMENT_BYTES`] bytes are kept, and the game that takes them is flagged
/// [`ReviewFlag::CommentTruncated`] past that.
#[derive(Clone, Debug, Default, PartialEq)]
struct Held {
    items: Vec<HeldItem>,
    /// Where the part after the last diagram starts in `items` (a game open before an earlier
    /// diagram that goes on past this one takes all of it).
    since_diagram: usize,
    bytes: usize,
    /// Something past [`MAX_COMMENT_BYTES`] was not kept.
    cut: bool,
}

impl HeldItem {
    /// The bytes it counts for against the cap: a sign one.
    fn size(&self) -> usize {
        match self {
            HeldItem::Text(t) => t.len().max(1),
            HeldItem::Nag(_) => 1,
        }
    }
}

impl Held {
    /// Keep `item`, or of a text the words that fit under the cap.
    fn push(&mut self, item: HeldItem) {
        let room = MAX_COMMENT_BYTES.saturating_sub(self.bytes);
        let item = match item {
            item if item.size() <= room => item,
            HeldItem::Text(text) => {
                self.cut = true;
                let mut end = room.min(text.len());
                while end > 0 && !text.is_char_boundary(end) {
                    end = end.saturating_sub(1);
                }
                let head = text.get(..end).unwrap_or_default();
                // Between words, as a comment is cut.
                let head = head.rfind(char::is_whitespace).map_or(head, |i| head.get(..i).unwrap_or_default());
                if head.trim().is_empty() {
                    return;
                }
                HeldItem::Text(head.to_owned())
            }
            HeldItem::Nag(_) => {
                self.cut = true;
                return;
            }
        };
        self.bytes = self.bytes.saturating_add(item.size());
        self.items.push(item);
    }

    /// Forget all of it: no game takes it.
    fn clear(&mut self) {
        *self = Held::default();
    }

    /// A diagram came: what was held so far stays only for a game that goes on past it.
    fn mark_diagram(&mut self) {
        self.since_diagram = self.items.len();
    }

    /// Keep only the part after the last diagram: the game open before it has ended.
    fn keep_since_diagram(&mut self) {
        let keep = self.items.split_off(self.since_diagram.min(self.items.len()));
        let bytes = keep.iter().map(HeldItem::size).sum();
        *self = Held { items: keep, since_diagram: 0, bytes, cut: self.cut };
    }

    /// A "position after" caption's move was read: the words that announced it are the
    /// diagram's caption, not the game's text (`Position after:` in `A sharp line. Position
    /// after: 2...Nc6`).
    fn drop_caption_cue(&mut self) {
        let Some(HeldItem::Text(last)) = self.items.last_mut() else { return };
        let Some(start) = cue_start(last) else { return };
        let before = last.get(..start).unwrap_or_default();
        // The cue's sentence: from the end of the sentence before it, an ASCII sign, so `keep`
        // is a char boundary.
        let keep = before.rfind(['.', '!', '?', ';']).map_or(0, |i| i.saturating_add(1));
        let kept = last.get(..keep).unwrap_or_default().to_owned();
        self.bytes = self.bytes.saturating_sub(last.len().saturating_sub(kept.len()));
        *last = kept;
        if last.trim().is_empty() {
            self.items.pop();
            self.since_diagram = self.since_diagram.min(self.items.len());
        }
    }
}

/// Most headers waiting for their games ([`Walker::header`]): a page of puzzles sets one over
/// each of its diagrams.
pub const MAX_PENDING_HEADERS: usize = 8;

/// Whether two boxes share some of their width (one column), or either is not known.
fn same_column(a: Option<&UserRect>, b: Option<&UserRect>) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => a.x0 < b.x1 && b.x0 < a.x1,
        _ => true,
    }
}

/// A separator between sibling variations, waiting for the move after it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Separator {
    #[default]
    None,
    /// `;`: taken by a move that can be played as a sibling, numbered or with no prose before it.
    Weak,
    /// `a)`, `b)`: taken by the next move.
    Strong,
}

/// Reading rules the walker can apply beyond its own (PGN toolbar spec, step T2a). Fragment mode
/// ([`Walker::fragment`]) applies them all; reading a whole book applies [`WalkRules::BOOK`],
/// those `examples/walk_bench.rs` showed do not make it worse.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WalkRules {
    /// A numbered move that cannot be played in the variation being read but can on a line
    /// outside it closes the variations in between: their bracket was lost (OCR drops them).
    /// Flagged [`ReviewFlag::ImpliedClose`].
    pub implied_close: bool,
    /// A move without a number after prose words (since the last move or bracket) is prose and
    /// stays in the comment (`the break …f5`), unless it is set in bold.
    pub prose_moves: bool,
    /// Inside brackets, `;` before a move that can start a sibling variation (numbered, or
    /// right after it with no prose between), and a label `a)`, `(b)` before any move, close the
    /// variation and open its sibling. A label is never a bracket.
    pub separators: bool,
    /// `1:0`, `0:1`, `½:½`, `1/2:1/2` and a result in brackets (`(1-0)`) end the game too.
    pub results: bool,
    /// A move without a number after an ellipsis standing alone (`… Rc7`; the fragment's text
    /// reader splits `…Rc7` so) is Black's.
    pub ellipsis: bool,
    /// On a page read by OCR ([`Walker::read_by_ocr`]), an illegal move that only one reading
    /// with a file letter an OCR mixes up makes legal (`cxf4` for `exf4`: a scan loses the bar
    /// of an `e`) is played as that reading. Flagged [`ReviewFlag::TextRepaired`].
    pub misread_files: bool,
    /// A bare square without a number (`d3`) right after a preposition or a determiner that ends
    /// prose (`…does not come to d3`, `the knight goes on h5`) is prose and stays in the comment,
    /// unless it is set in bold (plan A9-L4, A2-03; [`PROSE_WORDS`]).
    pub prose_squares: bool,
    /// A move without a number that is not a bare square (`♘xf5`, `Rd1`) right after a
    /// preposition or a determiner that ends prose (`Stops any ♘xf5`) is prose and stays in the
    /// comment, unless it is set in bold (plan A9-L4).
    pub prose_pieces: bool,
}

/// The words after which a move without a number is prose when the prose ends with one of them
/// ([`WalkRules::prose_squares`], [`WalkRules::prose_pieces`]): the prepositions and determiners
/// R6 counted on the Harikrishna book (`R6/prose_classes.py`), English only, but for `with`, `via`
/// and `by`, which introduce a move rather than a square or a piece (`continue with ♘f3`, `via h6`,
/// `by 0-0-0`: there the book's own PGN plays the move).
pub const PROSE_WORDS: [&str; 22] = [
    "to", "on", "at", "the", "of", "from", "into", "towards", "toward", "for", "a", "an", "any", "our", "his", "their", "its", "this", "that",
    "against", "about", "over",
];

impl WalkRules {
    /// None of the rules: the walker's own reading.
    pub const NONE: WalkRules = WalkRules {
        implied_close: false,
        prose_moves: false,
        separators: false,
        results: false,
        ellipsis: false,
        misread_files: false,
        prose_squares: false,
        prose_pieces: false,
    };
    /// Every rule: fragment mode.
    pub const ALL: WalkRules = WalkRules {
        implied_close: true,
        prose_moves: true,
        separators: true,
        results: true,
        ellipsis: true,
        misread_files: true,
        prose_squares: true,
        prose_pieces: true,
    };
    /// The rules a whole book is read with: those that made no move of ten earlier documents
    /// worse (`walk_bench --rules=`, 2,304 -> 2,327 valid moves, 23 better and none worse, all
    /// from `ellipsis`; the other two changed nothing there). `prose_moves` made 88 worse (books go
    /// on after prose without numbers), and `results` 3, all played into the wrong game before a
    /// result it now reads (`0:1`) ended the right one; both stay for fragments only.
    ///
    /// Plan A9-L4, measured by the book's PGN (`walk_bench --reference`, Harikrishna 60 pp.) and on
    /// the gate's 39 documents: `prose_squares` reads 12 bare squares after prose as prose (all
    /// absent from the book's PGN) and keeps every confirmed move; on the other documents it turns
    /// 7 valid moves into prose, each a square in a sentence (`a nasty check on h5`). The book's
    /// PGN "recovers" one more (`attacked on d5`): a move its game plays from there, not this
    /// text's. `prose_pieces` is right word by word too (`the problem of the ♗c4`, `the idea of
    /// ♘g5`), but where the reading had missed a move, such a mention had stood in for it: 30
    /// valid moves lost and 16 gained, 15 of them one line of one book. It stays for fragments.
    pub const BOOK: WalkRules = WalkRules {
        implied_close: true,
        prose_moves: false,
        separators: true,
        results: false,
        ellipsis: true,
        misread_files: true,
        prose_squares: PROSE_SQUARES_IN_BOOKS,
        prose_pieces: PROSE_PIECES_IN_BOOKS,
    };
}

/// Whether a whole book is read with [`WalkRules::prose_squares`] (plan A9-L4: measured alone).
const PROSE_SQUARES_IN_BOOKS: bool = true;
/// Whether a whole book is read with [`WalkRules::prose_pieces`] (plan A9-L4: measured alone).
const PROSE_PIECES_IN_BOOKS: bool = false;

/// Whether the printed move `text` is a bare square (`d3`): a pawn's step, no capture, no mark.
fn bare_square(text: &str) -> bool {
    matches!(text.as_bytes(), [b'a'..=b'h', b'1'..=b'8'])
}

impl Default for WalkRules {
    fn default() -> WalkRules {
        WalkRules::BOOK
    }
}

/// Append text to the comment the current line is at: after the line's variations, the next
/// move's comment before.
fn comment(game: &mut Game, open: &mut Open, text: &str) {
    let depth = open.lines.len().saturating_sub(1);
    let Some(line) = open.lines.last_mut() else { return };
    let cut = match (line.moved, line.cursor) {
        (true, Some(_)) if line.after_variations => append_comment(&mut line.pending, text),
        (true, Some(c)) => game.score.nodes.get_mut(c).is_some_and(|node| append_comment(&mut node.comment, text)),
        _ if depth == 0 => append_comment(&mut game.score.comment, text),
        _ => append_comment(&mut line.pending, text),
    };
    open.truncated |= cut;
}

/// The text a line that moved holds after its variations, with no move after it to take it (the
/// line or the game ended): its last move's comment, so it stays in the game.
fn flush_after_variations(game: &mut Game, line: &mut Line) -> bool {
    if !line.moved || line.pending.is_empty() {
        return false;
    }
    let text = std::mem::take(&mut line.pending);
    line.after_variations = false;
    match line.cursor.and_then(|c| game.score.nodes.get_mut(c)) {
        Some(node) => append_comment(&mut node.comment, &text),
        None => append_comment(&mut game.score.comment, &text),
    }
}

/// A variation opened in `parent`: an alternative to its last move.
fn variation_line(score: &GameScore, parent: &Line) -> Line {
    let (cursor, skipped, after) = match (parent.moved, parent.skipped) {
        // An alternative to the last move: from the position before it.
        (true, 0) => match parent.cursor.and_then(|c| score.nodes.get(c)) {
            Some(last) => (last.parent, 0, parent.cursor),
            None => (parent.cursor, 2, None),
        },
        // An alternative to the one printed move that could not be played.
        (_, 1) => (parent.cursor, 0, None),
        // Nothing to be an alternative to, or the position is lost.
        _ => (parent.cursor, 2, None),
    };
    Line { cursor, moved: false, skipped, after, ..Line::default() }
}

/// Whether `san`, numbered `number`, can be played as the first move of `line`, a variation just
/// opened: as a reply to the move it was opened after (see [`Walker::play`]) or in it.
fn opens_with(score: &GameScore, line: &Line, number: Option<MoveNumber>, san: &San) -> bool {
    let reply = number.is_some_and(|n| {
        line.after.is_some_and(|a| score.nodes.get(a).is_some_and(|m| ply_of(n) == m.ply.saturating_add(1)))
            && playable(score, &Line { cursor: line.after, ..Line::default() }, number, san)
    });
    reply || playable(score, line, number, san)
}

/// Close the innermost variation. Text it held before any move went in goes to the line around
/// it, in brackets; text after its own variations, to its last move. The line around it is then
/// after a variation: its next text is its next move's ([`Line::after_variations`]).
fn pop_line(game: &mut Game, open: &mut Open) {
    if open.lines.len() <= 1 {
        return;
    }
    if let Some(mut line) = open.lines.pop() {
        if line.moved {
            open.truncated |= flush_after_variations(game, &mut line);
        } else if !line.pending.is_empty() {
            let (o, c) = if line.square { ('[', ']') } else { ('(', ')') };
            comment(game, open, &format!("{o}{}{c}", line.pending));
        }
    }
    if let Some(parent) = open.lines.last_mut() {
        parent.after_variations = parent.moved;
    }
}

enum Decision {
    Play(Option<usize>),
    NotReached,
    OutOfSequence(MoveNumber),
}

fn decide(score: &GameScore, line: &Line, number: Option<MoveNumber>) -> Decision {
    let Some(next) = score.next_ply(line.cursor) else { return Decision::NotReached };
    let lost = || if line.skipped > 0 { Decision::NotReached } else { Decision::OutOfSequence(number_of(next)) };
    match number {
        None if line.skipped > 0 => Decision::NotReached,
        None => Decision::Play(line.cursor),
        Some(n) => {
            let q = ply_of(n);
            if q == next {
                Decision::Play(line.cursor)
            } else if q < next {
                score.before_ply(line.cursor, q).map_or_else(lost, Decision::Play)
            } else {
                lost()
            }
        }
    }
}

/// Whether `san`, numbered `number`, can be played in `line`: it has its place there and is legal.
fn playable(score: &GameScore, line: &Line, number: Option<MoveNumber>, san: &San) -> bool {
    match decide(score, line, number) {
        Decision::Play(at) => score.board_after(at).is_some_and(|b| san.to_move(&b).is_ok()),
        _ => false,
    }
}

/// The moves right after one that most rules weigh.
const NEAR: usize = 4;

/// The first [`NEAR`] of the moves after one: evidence enough of what it was or of the game it is
/// of. Only where a line goes on in the open game ([`Walker::go_elsewhere`]) are all of them
/// tried: two lines of an opening book can part ten moves after a move both took.
fn near_ahead(ahead: &[San]) -> &[San] {
    ahead.get(..NEAR).unwrap_or(ahead)
}

/// How many of `san` and then `ahead` can be played on `board`, one after the other.
fn run_length(mut board: Board, san: &San, ahead: &[San]) -> usize {
    let mut played = 0usize;
    for san in std::iter::once(san).chain(ahead) {
        let Ok(mv) = san.to_move(&board) else { break };
        board.play_unchecked(mv);
        played = played.saturating_add(1);
    }
    played
}

/// The move of `score` (`None`: its start) from which the most of `san`, numbered `number`, and the
/// moves right after it (`ahead`) can be played, more than the `here` that can where the reading
/// is; `None` when there is none. A book goes back to a line without saying so (`14.d4 Bxb3` after
/// another line's `13...a5`), and only the reply shows that the first line to take `14.d4` is not
/// the one meant. Past [`NEAR`] moves only a place that plays them
/// all is better than another. Among equals the latest read; for a move in bold, one on the main line.
#[expect(clippy::option_option, reason = "the start of the game is a place too")]
fn place_for(score: &GameScore, number: MoveNumber, san: &San, bold: bool, ahead: &[San], here: usize) -> Option<Option<usize>> {
    let whole = ahead.len().saturating_add(1);
    if here >= whole {
        return None;
    }
    // Past the near moves, one or two more may be chance: only a place that plays them all is better.
    let more = |than: usize| if than > NEAR { whole } else { than.saturating_add(1) };
    let ply = ply_of(number);
    let main = if bold { score.mainline() } else { Vec::new() };
    let read = (0..score.nodes.len()).rev().take(MAX_LOOKED_BACK);
    let places = main.into_iter().rev().chain(read).map(Some).chain([None]);
    let mut best: Option<(usize, Option<usize>)> = None;
    for at in places.filter(|&at| score.next_ply(at) == Some(ply)) {
        let plays = score.board_after(at).map_or(0, |board| run_length(board, san, ahead));
        if plays >= more(best.map_or(here, |(most, _)| most)) {
            best = Some((plays, at));
        }
        if plays >= whole {
            break;
        }
    }
    best.map(|(_, at)| at)
}

/// The place before `san`, numbered `number`, in the main line of `score`, when that is the move the
/// line plays there: a summary speaks of the game's own moves (`In the game, after 6.♕b3`).
#[expect(clippy::option_option, reason = "the start of the game is a place too")]
fn own_move(score: &GameScore, number: MoveNumber, san: &San) -> Option<Option<usize>> {
    if number.number < MIN_RECALLED {
        return None;
    }
    let ply = ply_of(number);
    let mut at = None;
    for node in score.mainline() {
        if score.next_ply(at) == Some(ply) {
            let board = score.board_after(at)?;
            let played = score.nodes.get(node)?.san.as_str();
            return san.to_move(&board).ok().and_then(|mv| San::from_move(&board, mv).ok()).is_some_and(|s| s.to_english() == played).then_some(at);
        }
        at = Some(node);
    }
    None
}

/// Whether `score` has a place for a move numbered `number`, whatever the move.
fn numbers_reach(score: &GameScore, number: MoveNumber) -> bool {
    (0..score.nodes.len()).map(Some).chain([None]).any(|at| score.next_ply(at) == Some(ply_of(number)))
}

/// Whether the main line takes `san`, numbered `number`, while the reading is elsewhere in the
/// game (one line open, not at the main line's last move): the move cannot be played where the
/// reading is, or only as an alternative to a move of that line (its number is earlier than the
/// line's next), while it is the main line's very next move. Books go back to the main line after
/// an alternative written as prose.
fn main_takes(score: &GameScore, lines: &[Line], number: Option<MoveNumber>, san: &San) -> bool {
    let ([line], Some(n)) = (lines, number) else { return false };
    let Some(tip) = score.mainline().last().copied() else { return false };
    if line.cursor == Some(tip) || !playable(score, &Line { cursor: Some(tip), moved: true, ..Line::default() }, number, san) {
        return false;
    }
    let q = ply_of(n);
    !playable(score, line, number, san) || (score.next_ply(Some(tip)) == Some(q) && score.next_ply(line.cursor).is_some_and(|next| q < next))
}

/// Whether `san` is the first move of a game from `seed`, numbered `number`: the number is
/// believed and the move is legal there, its printed marks true to it. A move whose capture or
/// check mark the position does not bear out ([`San::to_move_checked`]) is weak evidence (plan
/// A9-L5, R6-02): it settles no choice of diagram, though the diagram before it still takes it
/// when no other does.
fn seed_fits(seed: &Seed, number: Option<MoveNumber>, san: &San) -> bool {
    seed_score(seed, number)
        .is_some_and(|(score, _, honour)| honour && score.start_board().is_some_and(|b| matches!(san.to_move_checked(&b), Ok((_, None)))))
}

/// Whether `san`, without a number, can be played from `seed` as it is.
fn plays_from(seed: &Seed, san: &San) -> bool {
    seed_score(seed, None).and_then(|(score, ..)| score.start_board()).is_some_and(|b| san.to_move(&b).is_ok())
}

/// `seed` with the other side to move.
fn other_side(seed: &Seed) -> Seed {
    let fen = seed.fen.as_ref().and_then(|fen| board_of(&moving(fen.position(), !black_to_move(fen)))).and_then(|b| Fen::parse(&b.to_string()).ok());
    Seed { fen, ..seed.clone() }
}

/// Whether `score` has a place for `san`, numbered `number`, and all the moves right after it
/// (`ahead`, [`MIN_AHEAD`] or more), which `seed` cannot play: a book can print another position's
/// diagram in a line (the page before's again), and the line goes on past it.
fn goes_on_past(score: &GameScore, seed: &Seed, number: MoveNumber, san: &San, bold: bool, ahead: &[San]) -> bool {
    let from_seed = seed_score(seed, Some(number)).and_then(|(s, _, _)| s.start_board()).map_or(0, |b| run_length(b, san, ahead));
    ahead.len() >= MIN_AHEAD && from_seed <= ahead.len() && place_for(score, number, san, bold, ahead, ahead.len()).is_some()
}

/// Whether the reading strayed from the bold line into analysis on the main level and `shows` the
/// position the bold line stands at: a diagram printed after the analysis shows the game's
/// position, not the analysis's (Huschenbeth: `36...Kh8?`, then `36...exd5 37.exd5 cxd5` in
/// regular type, then the diagram after `36...Kh8`).
fn at_bold_tip(open: &Open, shows: impl Fn(Option<usize>) -> bool) -> bool {
    open.strayed && open.bold_tip.is_some() && !open.bold_failed && shows(open.bold_tip)
}

/// Whether `san` is a legal first move from the initial position.
fn fits_initial(san: &San) -> bool {
    san.to_move(&Board::default()).is_ok()
}

/// Whether a FEN says Black is to move (one that does not say is White's, as FEN writes it).
fn black_to_move(fen: &Fen) -> bool {
    fen.side() == Some(pdfcraft_chess::placement::Color::Black)
}

/// `position` with Black to move when `black`, else White.
fn moving(position: &Position, black: bool) -> Position {
    use pdfcraft_chess::placement::Color as Side;
    Position { side_to_move: Some(if black { Side::Black } else { Side::White }), ..position.clone() }
}

/// The board of `position` with its side to move written out; `None` when not legal.
fn board_of(position: &Position) -> Option<Board> {
    pdfcraft_chess::fen::board_from_fen(&position.fen()).ok()
}

/// The starting position for a diagram's moves, the flags it raised, and whether the first
/// move's number is to be believed. `None` when the reading has no legal position.
fn seed_score(seed: &Seed, number: Option<MoveNumber>) -> Option<(GameScore, Vec<ReviewFlag>, bool)> {
    let fen = seed.fen.as_ref()?;
    let read = moving(fen.position(), black_to_move(fen));
    let original = board_of(&read)?;
    let mut flags = Vec::new();
    let mut honour = true;
    let mut board = original.clone();
    if let Some(n) = number {
        let mut black = black_to_move(fen);
        let mut ep = read.en_passant;
        if n.black != black {
            let flipped = Position { en_passant: None, fullmove_number: 1, ..moving(&read, n.black) };
            if seed.side_assumed && board_of(&flipped).is_some() {
                black = n.black;
                ep = None;
                flags.push(ReviewFlag::SideFromMoveNumber);
            } else {
                flags.push(ReviewFlag::SideConflict);
                honour = false;
            }
        }
        // A number for the other side is a move before the diagram, so the diagram's own number
        // follows from it: after Black's `7...d3`, White plays move 8; after White's `8.Nxe4`,
        // Black plays move 8.
        let fullmove = if n.black && !black { n.number.saturating_add(1) } else { n.number };
        if let Some(b) = board_of(&Position { en_passant: ep, fullmove_number: u32::from(fullmove), ..moving(&read, black) }) {
            board = b;
        }
    }
    let mut score = GameScore::new(Some(board.to_string()));
    let diagram = (!seed.worded).then(|| seed.diagram.saturating_add(1));
    let origin = PgnOrigin { page_index: seed.page, diagram, puzzle: seed.puzzle, ..PgnOrigin::default() };
    score.extra_tags.extend(origin.tags().into_iter().map(|(name, value)| Tag { name, value }));
    Some((score, flags, honour))
}

/// A word that is a result: `1-0`, `0-1`, `½-½`, `1/2-1/2`, before a full stop or comma. With
/// `extended` ([`WalkRules::results`]) also with a colon (`1:0`) or a dash (`1–0`).
fn result_word(word: &str, extended: bool) -> Option<GameResult> {
    let core = word.trim_end_matches(['.', ',', ';', ':']);
    GameResult::from_text(core).or_else(|| {
        if !extended {
            return None;
        }
        let plain: String = core.chars().map(|c| if matches!(c, ':' | '–' | '—') { '-' } else { c }).collect();
        GameResult::from_text(&plain)
    })
}

/// Whether the text after a result starts with two players, a dash between their names
/// (`Karjakin-Tomashevsky, Wijk aan Zee 2016`, `Hou Yifan-Ilincic`): the result is of the game an
/// analysis cites.
pub(super) fn cites_players(rest: &str) -> bool {
    let name = |w: &str| w.chars().next().is_some_and(char::is_uppercase) && w.chars().filter(|c| c.is_alphabetic()).count() > 1;
    rest.split_whitespace()
        .take(MAX_CITED_NAMES)
        .take_while(|w| w.chars().next().is_some_and(char::is_uppercase))
        .any(|w| w.split_once(['-', '\u{2013}']).is_some_and(|(white, black)| name(white) && name(black)))
}

/// The words the players' names are looked for among ([`cites_players`]).
const MAX_CITED_NAMES: usize = 4;

/// A result closed by a bracket at the start of `text` (the text after an opening bracket):
/// the result and the bytes up to and including the bracket.
fn bracketed_result(text: &str) -> Option<(GameResult, usize)> {
    let end = text.find([')', ']'])?;
    // The longest result, `1/2-1/2`, with a space on each side.
    if end > 12 {
        return None;
    }
    let result = result_word(text.get(..end)?.trim(), true)?;
    Some((result, end.saturating_add(1)))
}

/// Most letters of a word's optional ending in brackets (`move(s)`, `piece(s)`).
const MAX_OPTIONAL_ENDING: usize = 3;

/// The bytes of `rest` (the text after a word's `(`) through its `)` when it is a word's optional
/// ending: at most [`MAX_OPTIONAL_ENDING`] small letters and the `)`.
fn optional_ending(rest: &str) -> Option<usize> {
    let letters = rest.chars().take_while(|c| c.is_lowercase()).take(MAX_OPTIONAL_ENDING.saturating_add(1)).collect::<Vec<_>>();
    if letters.len() > MAX_OPTIONAL_ENDING {
        return None;
    }
    let len: usize = letters.iter().map(|c| c.len_utf8()).sum();
    (rest.get(len..)?.starts_with(')')).then_some(len.saturating_add(1))
}

/// The smileys an annotator writes in prose (`it usually works! :)`), whose bracket opens or closes
/// no variation.
const EMOTICONS: [&str; 6] = [":-)", ":-(", ";-)", ":)", ":(", ";)"];

/// The bytes of the smiley `rest` starts with ([`EMOTICONS`]), when it stands as a word of its
/// own: `before` (the text before it) is empty or ends in a space, and the smiley is followed by
/// the end, a space or a sign, not by more of a word.
fn emoticon(before: &str, rest: &str) -> Option<usize> {
    if before.chars().next_back().is_some_and(|c| !c.is_whitespace()) {
        return None;
    }
    let smiley = EMOTICONS.iter().find(|e| rest.starts_with(**e))?;
    rest.get(smiley.len()..)?.chars().next().is_none_or(|c| !c.is_alphanumeric()).then_some(smiley.len())
}

/// Whether `text` (the text before a `)`) ends in a label standing alone: one letter `a` to `h`
/// (`a)`), or a capital with numbers after it, maybe joined by dots (`A)`, `B2)`, `B2.1)`; plan
/// A9-L7, A2-12): books number their lines so, and such a `)` closes no variation.
fn is_label(text: &str) -> bool {
    let word = text.rsplit(char::is_whitespace).next().unwrap_or_default();
    let mut chars = word.chars();
    match chars.next() {
        Some('a'..='h') => word.len() == 1,
        Some('A'..='Z') => {
            let rest = chars.as_str();
            rest.is_empty()
                || (!rest.starts_with('.') && !rest.ends_with('.') && !rest.contains("..") && rest.chars().all(|c| c.is_ascii_digit() || c == '.'))
                || lettered_levels(word)
        }
        _ => false,
    }
}

/// Whether `word` is a capital with its levels in figures and small letters, a letter only after a
/// figure: `D2a`, `M2b833`. Not a move that says its piece's rank (`R1a3`).
fn lettered_levels(word: &str) -> bool {
    let mut after_figure = false;
    let levels = word.chars().skip(1).all(|c| {
        let ok = c.is_ascii_digit() || (after_figure && matches!(c, 'a'..='h'));
        after_figure = c.is_ascii_digit();
        ok
    });
    levels && !(word.len() == 4 && word.starts_with(['K', 'Q', 'R', 'B', 'N']) && San::read(word, pdfcraft_chess::san::Lang::En).is_ok())
}

/// The label `text` (the words before a move) ends in, its `)` last: `A2)`, `In short: B)`.
pub(super) fn ending_label(text: &str) -> Option<&str> {
    let before = text.trim_end().strip_suffix(')')?;
    let word = before.rsplit(char::is_whitespace).next()?;
    let word = word.strip_prefix('(').unwrap_or(word);
    (word.len() <= MAX_LABEL_BYTES && is_label(word)).then_some(word)
}

/// The longest line label kept ([`LabelledLine`]); books number theirs `B2.1`, `A1.2.3`.
const MAX_LABEL_BYTES: usize = 12;
/// The most games kept to go back to ([`Walker::go_back`]): a book's line, and the diagrams of the
/// analysis inside it.
const MAX_PARKED: usize = 8;
/// How many moves right after one, all playable there, send the text back to a waiting game that is
/// not said by its bold line, a label or a caption ([`Walker::go_back`]).
const MIN_AHEAD: usize = 2;
/// The most moves of a game begun by a `1.` inside another's analysis that can be an opening the
/// text only quotes ([`Open::overtaken_by`]). A longer one is a game of its own: moves of the one
/// before it are likelier of the new game's lines.
const MAX_QUOTED: usize = 8;
/// The same when the move that goes back is one of that game's own main line, number and all
/// ([`own_move`]).
const MAX_RECALLED: usize = 16;
/// The first move number that says a move is a game's own: before it, games share their moves.
const MIN_RECALLED: u16 = 4;
/// The most moves a line is looked for among ([`place_for`]).
const MAX_LOOKED_BACK: usize = 2_000;
/// The most line labels kept at once.
const MAX_LABELS: usize = 256;

/// The labels `label` ([`is_label`]) is one of, by what they start with, and whether it is their
/// first: `B2.1` is the first of `B2`'s, `A2` one of `A`'s, `B` one of the capitals. Without dots
/// each figure is a level, as books write them (`A222`, then `A2221` and `A2222`), but for a 0,
/// which no level starts with (`B10` is one of `B`'s). A level can be a small letter (`D2a`, `D2b`).
pub(super) fn label_group(label: &str) -> (&str, bool) {
    if let Some((group, last)) = label.rsplit_once('.') {
        return (group, last == "1");
    }
    let mut chars = label.char_indices();
    let letter = chars.next().map_or("", |(_, c)| label.get(..c.len_utf8()).unwrap_or(label));
    match chars.next_back() {
        Some((_, '0')) => (letter, false),
        Some((last, figure)) => (label.get(..last).unwrap_or(letter), matches!(figure, '1' | 'a')),
        None if label.starts_with(char::is_lowercase) => ("(a)", label == "a"),
        None => ("(A)", label == "A"),
    }
}

/// The label the text before a move gives it.
#[derive(Clone, Debug, PartialEq, Eq)]
struct LineLabel {
    label: String,
    /// Words stand between the label and the move (`B) Nevertheless, there is a third option.
    /// 16.g3`): only a numbered move takes it.
    apart: bool,
}

/// The label `text` starts with, words after it: `B) Nevertheless, there is`.
pub(super) fn starting_label(text: &str) -> Option<&str> {
    let (word, rest) = text.trim_start().split_once(')')?;
    let word = word.strip_prefix('(').unwrap_or(word);
    (word.len() <= MAX_LABEL_BYTES && !word.contains(char::is_whitespace) && is_label(word) && rest.starts_with(char::is_whitespace)).then_some(word)
}

/// A line a book names with a label (`A2) 11...Qc7`) on a game's main level, once its first move
/// is played. The lines of one group are alternatives to one another ([`label_group`]).
#[derive(Clone, Debug)]
struct LabelledLine {
    label: String,
    game: usize,
    /// The line's first move.
    node: usize,
}

/// Where the line `label` names starts in game `game`, for its first move `san` numbered `number`:
/// its own place when the book named it before, or else where the others of its group start; not
/// for a group's first.
fn labelled_at(score: &GameScore, labels: &[LabelledLine], game: usize, label: &str, number: MoveNumber, san: &San) -> Option<Option<usize>> {
    let ply = ply_of(number);
    let (group, first) = label_group(label);
    let start = |of: &LabelledLine| {
        let node = score.nodes.get(of.node).filter(|node| of.game == game && node.ply == ply)?;
        let board = score.board_after(node.parent)?;
        let mv = san.to_move(&board).ok()?;
        let again = || San::from_move(&board, mv).is_ok_and(|played| played.to_english() == node.san);
        (if of.label == label { again() } else { !first && label_group(&of.label).0 == group }).then_some(node.parent)
    };
    labels.iter().filter(|l| l.label == label).find_map(start).or_else(|| labels.iter().rev().find_map(start))
}

/// The bytes of the label in brackets that `rest`, the text after a `(`, starts with: a label
/// ([`is_label`]: `a`, `B`, `A1`, `B2.1`), its `)`, then the end or a space (`(a) 6.Nf3`, `(B2)
/// With …`; plan A9-L7, A2-12). Books number their lines so, and such brackets hold no variation:
/// read as one, `(A)` once its `)` became a label left the variation open.
fn bracketed_label(rest: &str) -> Option<usize> {
    let close = rest.find(')')?;
    let word = rest.get(..close)?;
    if word.is_empty() || word.contains(char::is_whitespace) || !is_label(word) {
        return None;
    }
    let len = close.saturating_add(1);
    rest.get(len..)?.chars().next().is_none_or(char::is_whitespace).then_some(len)
}

/// The words a caption puts before the move that led to its diagram, lower case, in the languages
/// books are read in. `after` alone is enough: the move must also be the one the diagram shows
/// played ([`led_to`]), which a move still to come never is.
const AFTER_CUES: [&str; 12] = ["after", "após", "apos", "depois de", "nach", "après", "apres", "después de", "despues de", "tras", "dopo", "na"];

/// Whether `text` (the words before a move) ends in a "position after" cue: `Position after:`,
/// `Posição após`, `Stellung nach`, with or without a colon.
pub(crate) fn after_cue(text: &str) -> bool {
    cue_start(text).is_some()
}

/// Whether `text` (the words before a move) says it comes after another: `a good plan would be
/// ♔g2-f3-e2, followed by ♖d1`.
fn follows_another(text: &str) -> bool {
    let text = text.trim_end().to_lowercase();
    ["followed by", "seguido de", "seguida de", "seguido por", "gefolgt von", "suivi de", "seguito da"].iter().any(|cue| text.ends_with(cue))
}

/// Whether `text` (the words before a move) says the move was just made: `White has just played`.
/// A line's end may have lost the space (`hasjust played`).
fn just_played(text: &str) -> bool {
    let text = text.trim_end().to_lowercase();
    let said = |cues: &[(&str, &str)]| {
        cues.iter().any(|(last, before)| {
            text.strip_suffix(last).is_some_and(|rest| rest.ends_with(char::is_whitespace) && rest.trim_end().ends_with(before))
        })
    };
    said(&[("played", "just"), ("moved", "just"), ("de jogar", "acaba"), ("de jogar", "acabam"), ("de jogar", "acabou"), ("de jogar", "acabaram")])
}

/// Where the "position after" cue that `text` ends in starts, a byte offset ([`after_cue`]).
fn cue_start(text: &str) -> Option<usize> {
    let trimmed = text.trim_end().trim_end_matches([':', '\u{a0}']).trim_end();
    AFTER_CUES.iter().find_map(|cue| {
        // The cue's letters from the end, each matched by the text's letter in lower case.
        let mut start = trimmed.len();
        let mut chars = trimmed.char_indices().rev();
        for want in cue.chars().rev() {
            let (i, c) = chars.next()?;
            if !c.to_lowercase().eq(std::iter::once(want)) {
                return None;
            }
            start = i;
        }
        let before = trimmed.get(..start)?;
        (before.is_empty() || before.ends_with(|c: char| c.is_whitespace() || c == '(' || c == '[')).then_some(start)
    })
}

/// Whether `san`, played by Black when `black`, is the move that led to the position `fen`: the
/// piece it moves stands on its square (after castling, the king and the rook on theirs). A move
/// still to be played never is: no move ends on a square its own side holds.
fn led_to(fen: &Fen, san: &San, black: bool) -> bool {
    use pdfcraft_chess::placement::{Color as Side, Piece, PieceKind, Square};
    use pdfcraft_chess::san::Castle;
    let placement = fen.placement();
    let color = if black { Side::Black } else { Side::White };
    let holds = |file: u8, rank: u8, kind: PieceKind| Square::new(file, rank).and_then(|sq| placement.get(sq)) == Some(Piece { color, kind });
    let home = if black { 7 } else { 0 };
    match &san.body {
        SanBody::Castle(Castle::Short) => holds(6, home, PieceKind::King) && holds(5, home, PieceKind::Rook),
        SanBody::Castle(Castle::Long) => holds(2, home, PieceKind::King) && holds(3, home, PieceKind::Rook),
        SanBody::Move { piece, to, promotion, .. } => holds(to.file(), to.rank(), promotion.or(*piece).unwrap_or(PieceKind::Pawn)),
        SanBody::Null => false,
    }
}

/// The castling rights `castling` without those the caption move `san` (Black's when `black`)
/// took away: castling or a king move takes both of its side's, a rook arriving on its own corner
/// that corner's (it was away from it).
fn rights_after(castling: Castling, san: &San, black: bool) -> Castling {
    use pdfcraft_chess::placement::PieceKind;
    let home = if black { 7 } else { 0 };
    let (short, long) = match &san.body {
        SanBody::Castle(_) | SanBody::Move { piece: Some(PieceKind::King), .. } => (true, true),
        SanBody::Move { piece: Some(PieceKind::Rook), to, .. } if to.rank() == home && to.file() == 7 => (true, false),
        SanBody::Move { piece: Some(PieceKind::Rook), to, .. } if to.rank() == home && to.file() == 0 => (false, true),
        _ => (false, false),
    };
    let mut kept = castling;
    let (king_side, queen_side) =
        if black { (&mut kept.black_king_side, &mut kept.black_queen_side) } else { (&mut kept.white_king_side, &mut kept.white_queen_side) };
    *king_side &= !short;
    *queen_side &= !long;
    kept
}

/// The en passant square the caption move `san` (Black's when `black`) leaves in `placement`, when
/// it is a pawn's step to its fourth rank that could have been a two-square step (the square it
/// passed and the one it left are empty). A one-square step looks the same; the square only
/// matters to a capture en passant printed next, which a one-square step would not allow.
fn passed_square(placement: &pdfcraft_chess::placement::Placement, san: &San, black: bool) -> Option<pdfcraft_chess::placement::Square> {
    use pdfcraft_chess::placement::Square;
    let SanBody::Move { piece: None, capture: false, to, promotion: None, .. } = &san.body else { return None };
    let (fourth, passed, start) = if black { (4, 5, 6) } else { (3, 2, 1) };
    let empty = |rank: u8| Square::new(to.file(), rank).is_some_and(|sq| placement.get(sq).is_none());
    (to.rank() == fourth && empty(passed) && empty(start)).then(|| Square::new(to.file(), passed)).flatten()
}

/// `seed` as it stands after its caption `san`, numbered `number` ([`led_to`]): the other side to
/// move, at the move after it, without the castling rights the move took away and with the en
/// passant square a two-square pawn step leaves. `None` when the caption does not fit: the move is
/// not the one the diagram shows played, the reading says the side and it is not the one after the
/// caption, or the position is not legal with that side to move.
fn after_caption(seed: &Seed, number: MoveNumber, san: &San) -> Option<Seed> {
    let fen = seed.fen.as_ref()?;
    let next = number_of(ply_of(number).checked_add(1)?);
    if !led_to(fen, san, number.black) || (!seed.side_assumed && black_to_move(fen) != next.black) {
        return None;
    }
    let read = fen.position();
    let rights = rights_after(read.castling, san, !next.black);
    let ep = passed_square(&read.placement, san, !next.black);
    // Rights the reading guessed from the placement can still be wrong for the other side, and
    // an en passant square needs a pawn to take it: the most that makes a legal FEN is kept.
    let after = [(rights, ep), (rights, None), (Castling::default(), None)]
        .into_iter()
        .map(|(castling, en_passant)| Position { castling, en_passant, fullmove_number: u32::from(next.number), ..moving(read, next.black) })
        .find(|p| board_of(p).is_some())?;
    Some(Seed { fen: Some(Fen::from(after)), side_assumed: false, ..seed.clone() })
}

/// The move of `score` that `fen` shows just played and a caption names as `san`, numbered
/// `number`. When it was read more than once, the one played where `line` reads the caption, else
/// the last one read. `None` when the game does not have the move yet.
fn shown_move(score: &GameScore, line: &Line, fen: &Fen, number: MoveNumber, san: &San) -> Option<usize> {
    let shown = fen.placement_key();
    let shows = |b: &Board| Fen::from_board(b).placement_key() == shown;
    // The position after `san` played after move `at` is the diagram's.
    let leads = |at: Option<usize>| {
        score.board_after(at).is_some_and(|mut b| {
            let Ok(mv) = san.to_move(&b) else { return false };
            b.try_play(mv).is_ok() && shows(&b)
        })
    };
    let ply = ply_of(number);
    let is_it = |i: &usize| {
        score.nodes.get(*i).is_some_and(|node| node.ply == ply && score.board_after(Some(*i)).is_some_and(|b| shows(&b)) && leads(node.parent))
    };
    let here = match decide(score, line, Some(number)) {
        Decision::Play(at) => score.children(at).iter().copied().find(is_it),
        _ => None,
    };
    here.or_else(|| (0..score.nodes.len()).rev().find(is_it))
}

/// A printed move as the walker's rules see it (plan A9-L9): the move, and what the text before
/// it left (prose words and the last of them, a lone ellipsis, a separator).
struct MoveSeen<'a> {
    number: Option<MoveNumber>,
    san: &'a San,
    text: &'a str,
    bold: bool,
    /// The move as printed, its number included.
    printed: String,
    prose_seen: bool,
    prose_word: Option<String>,
    /// The text before it ends in a "position after" cue ([`after_cue`]).
    cued: bool,
    ellipsis: bool,
    separator: Separator,
    /// A rule put the move on the bold line ([`Placement::BoldLine`]).
    on_bold_line: bool,
    /// It is a caption's, and names the move its diagram shows ([`Walker::go_to_shown`]).
    captioned: bool,
    /// It is printed without a number, and has the one that the moves after it tell.
    implied: bool,
    /// A label (`A2)`) took the line to where the move is played ([`Walker::go_to_labelled`]).
    labelled: bool,
    /// It opens its paragraph.
    starts: bool,
    /// The words before it say it comes after another move ([`follows_another`]).
    follows: bool,
}

impl<'a> MoveSeen<'a> {
    fn new(san: &'a San) -> MoveSeen<'a> {
        MoveSeen {
            number: None,
            san,
            text: "",
            bold: false,
            printed: String::new(),
            prose_seen: false,
            prose_word: None,
            cued: false,
            ellipsis: false,
            separator: Separator::None,
            on_bold_line: false,
            captioned: false,
            implied: false,
            labelled: false,
            starts: false,
            follows: false,
        }
    }

    /// Whether the text may only speak of it (`stops ♘e5 because of the mate`): no number, regular
    /// type, right after prose.
    fn spoken(&self) -> bool {
        self.number.is_none() && !self.bold && self.prose_seen
    }
}

/// What a rule of [`MOVE_RULES`] decides for a move of the open game, before it is played
/// ([`Walker::place`] does it).
#[derive(Debug)]
enum Placement {
    /// It stays in the comment, unchecked; the move is read no further.
    Comment,
    /// It is numbered so (after a lone ellipsis: Black's move).
    Numbered(Option<MoveNumber>),
    /// The variation being read ends, and this sibling of it starts.
    Sibling(Line),
    /// A regular move read in this game, or a bold one: the book may mark its main line by weight.
    Weight,
    /// The one line goes on from the bold line, as this line.
    BoldLine(Line),
    /// The one line goes back to the main line's last move.
    MainTip(usize),
    /// The one line goes back to this move, whose reply was not printed yet.
    Back(usize),
    /// The bracket being read holds the replies to this move: the move is played after it.
    Reply(usize),
    /// The variations past line `k` close: their brackets were lost.
    CloseTo(usize),
}

/// What a rule looks at: the rules on, the game and the reading of it, the move.
struct RuleInput<'a, 'b> {
    rules: WalkRules,
    fragment: bool,
    score: &'a GameScore,
    open: &'a Open,
    seen: &'a MoveSeen<'b>,
    /// The moves its line goes on with, past the words between them ([`Walker::look_past`]).
    past: &'a [San],
}

/// A rule of the walker: a pure function of the open game and the move.
type MoveRule = fn(&RuleInput) -> Option<Placement>;

/// The walker's rules, in the order they are tried; each may decide, and every one is tried
/// unless one reads the move no further ([`Placement::Comment`]).
const MOVE_RULES: [MoveRule; 10] = [
    rule_in_prose,
    rule_after_ellipsis,
    rule_separator,
    rule_weight,
    rule_own_move,
    rule_bold_line,
    rule_aside,
    rule_main_line,
    rule_reply,
    rule_implied_close,
];

/// A move in prose stays in the comment: in a fragment, one numbered before the fragment's start,
/// which no line of it can hold (`as after 1.e4`); one without a number, not in bold, right after
/// a preposition or a determiner ending prose (`…does not come to d3`, `Stops any ♘xf5`; plan
/// A9-L4); and with [`WalkRules::prose_moves`], any without a number after prose words.
fn rule_in_prose(input: &RuleInput) -> Option<Placement> {
    let (rules, seen) = (input.rules, input.seen);
    let citation = input.fragment && seen.number.is_some_and(|n| input.score.start_ply().is_some_and(|s| ply_of(n) < s));
    let unnumbered_prose = seen.number.is_none() && !seen.bold && seen.prose_seen;
    let in_sentence = unnumbered_prose
        && seen.prose_word.as_deref().is_some_and(|w| PROSE_WORDS.contains(&w))
        && if bare_square(seen.text) { rules.prose_squares } else { rules.prose_pieces };
    (citation || in_sentence || (rules.prose_moves && unnumbered_prose)).then_some(Placement::Comment)
}

/// A move after a lone ellipsis is Black's ([`WalkRules::ellipsis`]): the next Black move of the
/// line, or the reply to the move a fresh variation was opened after, or else an alternative to
/// the line's last Black move.
fn rule_after_ellipsis(input: &RuleInput) -> Option<Placement> {
    let seen = input.seen;
    if !(input.rules.ellipsis && seen.ellipsis && seen.number.is_none()) {
        return None;
    }
    let line = input.open.lines.last()?;
    let next = input.score.next_ply(line.cursor)?;
    let ply = if next % 2 == 1 {
        Some(next)
    } else if !line.moved && line.after.is_some() {
        next.checked_add(1)
    } else {
        next.checked_sub(1)
    };
    Some(Placement::Numbered(ply.map(number_of)))
}

/// A separator inside brackets ([`WalkRules::separators`]): the variation ends and its sibling
/// starts, when the move can start it (`;`, before a numbered move or one right after it) or
/// whatever the move (`b)`).
fn rule_separator(input: &RuleInput) -> Option<Placement> {
    let (seen, lines) = (input.seen, &input.open.lines);
    let strong = seen.separator == Separator::Strong;
    let weak = seen.separator == Separator::Weak && (seen.number.is_some() || !seen.prose_seen);
    if !(input.rules.separators && (strong || weak)) {
        return None;
    }
    let parent = lines.len().checked_sub(2).and_then(|k| lines.get(k))?;
    let sibling = variation_line(input.score, parent);
    (strong || opens_with(input.score, &sibling, seen.number, seen.san)).then_some(Placement::Sibling(sibling))
}

/// Every move read is weighed ([`Open::regular_seen`]).
fn rule_weight(_: &RuleInput) -> Option<Placement> {
    Some(Placement::Weight)
}

/// A numbered move the line being read already has at that number is no alternative to itself: it
/// is the reply to the move the line was an alternative to (`10.♘c4`, then `10.♖e1 ♕f6 11.♘f1`,
/// then the game's own `10...♕f6`), when that move still has none and the reply is legal there.
/// One that words lead to, in regular type, is that move spoken of (`the 3...♗b4 set-up`).
/// The line's last move printed again is that move: the text takes it up (`14.♗xd5` … `carried on a
/// bit: 14.♗xd5 ♗xd5 15.e3`).
fn rule_own_move(input: &RuleInput) -> Option<Placement> {
    let (score, open, seen) = (input.score, input.open, input.seen);
    let ([line], Some(n)) = (open.lines.as_slice(), seen.number) else { return None };
    if seen.cued || line.spoken || line.skipped > 0 || (seen.prose_seen && !seen.bold) {
        return None;
    }
    let from = if seen.bold && open.strayed { open.bold_tip } else { line.cursor };
    let ply = ply_of(n);
    let before = score.before_ply(from, ply)?;
    let canonical = |at: Option<usize>| {
        let board = score.board_after(at)?;
        San::from_move(&board, seen.san.to_move(&board).ok()?).ok().map(|s| s.to_english())
    };
    let own = canonical(before)?;
    let has_it =
        score.children(before).iter().any(|&c| score.nodes.get(c).is_some_and(|m| m.san == own) && Some(c) != from && score.leads_to(Some(c), from));
    if !has_it {
        return None;
    }
    let waits = |&at: &usize| {
        score.next_ply(Some(at)) == Some(ply)
            && score.children(Some(at)).is_empty()
            && score.nodes.get(at).is_some_and(|m| score.leads_to(m.parent, from))
            && canonical(Some(at)).is_some()
    };
    (0..score.nodes.len()).rev().take(MAX_LOOKED_BACK).find(waits).map(Placement::Back)
}

/// A bold move after regular ones goes on the bold line, when it can be played there: the regular
/// moves were analysis (`1...Be6+ 2.Kg6`, then the game's `1...Bxg7?`), even when they came first
/// or went on from the bold line's last move. An unnumbered one only goes on from a bold move that
/// was played: after one that failed (`20.exd5`, then `e5`), it would be read a ply early.
fn rule_bold_line(input: &RuleInput) -> Option<Placement> {
    let (open, seen) = (input.open, input.seen);
    let numbered_or_after_bold = seen.number.is_some() || (open.bold_tip.is_some() && !open.bold_failed);
    if !(seen.bold && open.strayed && numbered_or_after_bold && open.lines.len() == 1) {
        return None;
    }
    let base = Line { cursor: open.bold_tip, moved: open.bold_tip.is_some(), ..Line::default() };
    playable(input.score, &base, seen.number, seen.san).then_some(Placement::BoldLine(base))
}

/// What a paragraph ends with when the next one goes on with its moves.
const EXAMPLE_WORDS: [&str; 5] = ["e.g.", "i.e.", "z.B.", "p.ex.", "p. ex."];

/// A numbered move that opens a paragraph, after one that only spoke of an alternative (`5.d3 é mais
/// seguro.`, then `5...0-0` for the game's `5.♖e1`), goes on from the line the alternative left, when it
/// has its place there and the moves its line goes on with play as well from it. Not after a colon,
/// which leads to the alternative's own moves (`what I ended up doing:`). In a book that prints its
/// main line in bold, a bold move has its own rule.
fn rule_aside(input: &RuleInput) -> Option<Placement> {
    let (open, seen) = (input.open, input.seen);
    let aside = open.aside.filter(|a| a.said && seen.starts && !seen.bold && !seen.cued && open.lines.len() == 1)?;
    let n = seen.number.filter(|&n| input.score.next_ply(Some(aside.back)) == Some(ply_of(n)))?;
    let line = Line { cursor: Some(aside.back), moved: true, ..Line::default() };
    let plays = |line: &Line| match decide(input.score, line, Some(n)) {
        Decision::Play(at) => input.score.board_after(at).map_or(0, |board| run_length(board, seen.san, input.past)),
        _ => 0,
    };
    let back = plays(&line);
    (back > 0 && back >= open.lines.first().map_or(0, plays)).then_some(Placement::Back(aside.back))
}

/// Whether `seen` has the place of `line`'s last move: that move again, named by a caption whose
/// diagram was not read, or the move the text plays after one it only spoke of (`9...♕d5 stops
/// ♘e5, but 10.♖e1`), which is an alternative to that one and not the main line's.
fn at_last_move(score: &GameScore, line: &Line, seen: &MoveSeen) -> bool {
    let Some(n) = seen.number else { return false };
    let Some(last) = line.cursor.and_then(|c| score.nodes.get(c)).filter(|last| last.ply == ply_of(n)) else { return false };
    let Some(board) = score.board_after(last.parent) else { return false };
    let Ok(mv) = seen.san.to_move(&board) else { return false };
    line.spoken || (seen.cued && San::from_move(&board, mv).is_ok_and(|played| played.to_english() == last.san))
}

/// A numbered move that the main line takes ([`main_takes`]): the text went back to the main line
/// after an alternative written as prose (`2.Kg7 ... The premature 2.h4+ loses to 2...Kxh4 ...
/// 2...c5`). Not after [`rule_bold_line`] placed the move, nor for one that belongs at the line's
/// last move ([`at_last_move`]).
fn rule_main_line(input: &RuleInput) -> Option<Placement> {
    let seen = input.seen;
    if input.open.lines.last().is_some_and(|line| at_last_move(input.score, line, seen)) {
        return None;
    }
    if seen.on_bold_line || input.open.lines.len() != 1 || !main_takes(input.score, &input.open.lines, seen.number, seen.san) {
        return None;
    }
    input.score.mainline().last().copied().map(Placement::MainTip)
}

/// A bracket opened after a move can hold the replies to it (`1.Kb1 (1...b3 2.Kb2; 1...a3)`): a
/// first move numbered as the move after it is played after it.
fn rule_reply(input: &RuleInput) -> Option<Placement> {
    let (score, seen) = (input.score, input.seen);
    let n = seen.number?;
    let line = input.open.lines.last()?;
    let after = line.after.filter(|_| !line.moved)?;
    let numbered_after = score.nodes.get(after).is_some_and(|m| ply_of(n) == m.ply.saturating_add(1));
    (numbered_after && playable(score, &Line { cursor: Some(after), ..Line::default() }, seen.number, seen.san)).then_some(Placement::Reply(after))
}

/// A numbered move that only a line outside the variation being read can take
/// ([`WalkRules::implied_close`]): the variation's closing bracket was lost.
fn rule_implied_close(input: &RuleInput) -> Option<Placement> {
    let (score, seen, lines) = (input.score, input.seen, &input.open.lines);
    if !input.rules.implied_close || seen.number.is_none() || lines.last().is_none_or(|l| playable(score, l, seen.number, seen.san)) {
        return None;
    }
    (0..lines.len().saturating_sub(1))
        .rev()
        .find(|&k| lines.get(k).is_some_and(|l| playable(score, l, seen.number, seen.san)))
        .map(Placement::CloseTo)
}

/// The move `seen` played as `node` after `at` (its reading `reading` when an OCR's letter was
/// read as another): its marks checked, the text before it given to it, the line moved on, and in
/// a book that marks its main line by weight, the bold line made the main line.
fn played(game: &mut Game, open: &mut Open, gi: usize, seen: &MoveSeen, at: Option<usize>, node: usize, reading: Option<(San, Told)>) -> MoveOutcome {
    let (number, san, bold, printed) = (seen.number, seen.san, seen.bold, &seen.printed);
    // The marks printed on the move as played, against the position it was played in.
    let mismatch = game
        .score
        .board_after(at)
        .and_then(|b| reading.as_ref().map_or(san, |(r, _)| r).to_move_checked(&b).ok())
        .and_then(|(_, m)| m)
        .map(|m| ReviewFlag::NotationMismatch { text: printed.clone(), capture: m.capture, check: m.check, mate: m.mate });
    // The move as played, canonical: the printed check mark may not fit it.
    let played = |reading: San| game.score.nodes.get(node).map_or_else(|| reading.to_english(), |n| n.san.clone());
    let repaired = reading.map(|(reading, told)| ReviewFlag::TextRepaired {
        from: printed.clone(),
        to: format!("{}{}", number.map(|n| n.text()).unwrap_or_default(), played(reading)),
        why: told.why().to_owned(),
        confidence: CONFIDENCE_ONE_SWAP,
    });
    // The game went on after a result: it was the cited game's.
    if std::mem::take(&mut open.cited) {
        game.score.result = GameResult::Unknown;
    }
    let (pending, own) = open.lines.last_mut().map(|l| (std::mem::take(&mut l.pending), l.after_variations)).unwrap_or_default();
    if !pending.is_empty() {
        // After the variations of the move before, the text is this move's own.
        open.truncated |= if own { game.score.put_before(node, &pending) } else { game.score.comment_before(node, &pending) };
    }
    if let Some(line) = open.lines.last_mut() {
        *line = Line { cursor: Some(node), moved: true, last_ok: true, spoken: seen.spoken(), ..Line::default() };
    }
    if seen.captioned {
        // Read before: the caption's weight is the caption's, not the book's main line.
        open.strayed = open.bold_tip != Some(node);
    } else if open.lines.len() == 1 {
        weigh_main_line(game, open, node, bold, seen.labelled);
    } else {
        open.bold_inside |= bold;
    }
    let n = game.score.nodes.get(node);
    MoveOutcome {
        status: MoveStatus::Valid,
        node: Some(NodeRef { game: gi, node }),
        san: n.map(|n| n.san.clone()),
        fen: n.map(|n| n.fen.clone()),
        tried: None,
        repaired,
        mismatch,
    }
}

/// A move played on the main level: in a book that marks its main line by weight, the bold line
/// is the main line. A bold move played on it (after its last move, or as an alternative to one
/// of its moves) puts its own line first; one that could only be read inside a line of analysis
/// does not, and a book that sets everything in one weight says nothing: its first line stays the
/// main one, and so do lines the book labels (`A)`, `B)`; `labelled`), printed in their order.
/// And the main line's reply to a move whose replies came first in brackets goes first.
fn weigh_main_line(game: &mut Game, open: &mut Open, node: usize, bold: bool, labelled: bool) {
    let parent = game.score.nodes.get(node).and_then(|n| n.parent);
    if bold && !labelled && open.regular_seen && game.score.leads_to(parent, open.bold_tip) {
        game.score.put_line_first(node);
    }
    if bold {
        open.bold_tip = Some(node);
        open.bold_failed = false;
    }
    open.strayed = !bold;
    if let Some(parent) = parent
        && let Some(i) = open.replies.iter().position(|&r| r == parent)
    {
        open.replies.swap_remove(i);
        game.score.put_first(node);
    }
}

/// The move `seen` not played (`status`, flagged `flag`; `tried`: the position it was tried in):
/// the line skips it, the bold line's reading notes it, and it stays in the text as a comment.
fn not_played(
    game: &mut Game,
    open: &mut Open,
    seen: &MoveSeen,
    loc: Loc,
    status: MoveStatus,
    flag: Option<ReviewFlag>,
    tried: Option<String>,
) -> MoveOutcome {
    if let Some(flag) = flag {
        game.flags.push(GameFlag { page: loc.page, source_rect: loc.rect, flag });
    }
    if let Some(line) = open.lines.last_mut() {
        line.skipped = line.skipped.saturating_add(1);
        line.last_ok = false;
    }
    if open.lines.len() == 1 {
        open.strayed |= !seen.bold;
        open.bold_failed |= seen.bold;
    } else {
        open.bold_inside |= seen.bold;
    }
    comment(game, open, &seen.printed);
    MoveOutcome { tried, ..MoveOutcome::status(status) }
}

impl Walker {
    /// Whether the page whose moves come next was read from its picture: only then is a letter
    /// taken for another ([`WalkRules::misread_files`]). A text layer set by the book's own
    /// program prints what was meant, and a reading that makes its illegal move legal would be a
    /// move nobody printed.
    pub fn read_by_ocr(&mut self, ocr: bool) {
        self.ocr = ocr;
    }

    pub fn rules(&self) -> WalkRules {
        self.rules
    }

    /// A walker for a whole document that reads with `rules`.
    pub fn with_rules(rules: WalkRules) -> Walker {
        Walker { rules, ..Walker::default() }
    }

    /// A walker in fragment mode: one game from `start_fen`, with every [`WalkRules`] rule. A
    /// numbered `1.` does not start another game, and nothing starts one after its result.
    /// `None` when the FEN is not a legal position.
    pub fn fragment(start_fen: &str) -> Option<Walker> {
        let score = GameScore::new(Some(start_fen.trim().to_owned()));
        score.start_board()?;
        let mut walker = Walker { rules: WalkRules::ALL, fragment: true, ..Walker::default() };
        walker.open = Some(Open::new(0, None));
        walker.games.push(Game { origin: GameOrigin::Initial, trusted: true, page: 0, score, flags: Vec::new(), shown: Vec::new() });
        walker.remaps.push(Vec::new());
        Some(walker)
    }

    /// Whether the open game can play `san`, numbered `number`, on the line being read: a
    /// diagram that reprints the game's position names the game's next move as its caption, and
    /// that move is the game's.
    fn open_plays(&self, number: Option<MoveNumber>, san: &San) -> bool {
        self.open.as_ref().is_some_and(|open| {
            self.games.get(open.game).is_some_and(|game| open.lines.last().is_some_and(|line| playable(&game.score, line, number, san)))
        })
    }

    /// Take the line being read to the move the waiting diagram shows and its caption names,
    /// numbered `number` ([`shown_move`]), when the open game has it. Whether it does.
    /// Not inside a bracket: what follows there is that variation's.
    fn go_to_shown(&mut self, number: Option<MoveNumber>, san: &San) -> bool {
        let (Anchor::Seed(seed), Some(n)) = (&self.anchor, number) else { return false };
        let (Some(fen), Some(open)) = (seed.fen.as_ref(), self.open.as_mut()) else { return false };
        let Some(game) = self.games.get(open.game) else { return false };
        let [line] = open.lines.as_mut_slice() else { return false };
        let Some(node) = shown_move(&game.score, line, fen, n, san) else { return false };
        *line = Line {
            cursor: Some(node),
            moved: true,
            pending: std::mem::take(&mut line.pending),
            after_variations: line.after_variations,
            ..Line::default()
        };
        true
    }

    /// Take the line being read to where the line `label` names starts, for its first move `san`
    /// numbered `number`: where the group's other lines start (`A2)` where `A1)` did), or its own
    /// place when the book named it before (a list of the lines, then each under its heading).
    /// Whether it did: the first line of a group goes on from what was read, and so does one that
    /// cannot be played there. Not inside a bracket, whose labels are [`rule_separator`]'s.
    fn go_to_labelled(&mut self, label: &str, number: Option<MoveNumber>, san: &San) -> bool {
        let (Some(n), Some(open)) = (number, self.open.as_mut()) else { return false };
        let Some(game) = self.games.get(open.game) else { return false };
        let [line] = open.lines.as_mut_slice() else { return false };
        let Some(base) = labelled_at(&game.score, &self.labels, open.game, label, n, san) else { return false };
        *line = Line {
            cursor: base,
            moved: base.is_some(),
            pending: std::mem::take(&mut line.pending),
            after_variations: line.after_variations,
            ..Line::default()
        };
        true
    }

    /// The line `label` names starts with move `at`: its place is kept for the others of its
    /// group. A label used before for another line (the next chapter's `A)`) names this one from
    /// now on, and the lines numbered under it are forgotten, with its group's when it is the first
    /// and those of the games before.
    fn keep_label(&mut self, label: String, at: NodeRef) {
        let (group, first) = label_group(&label);
        let known = self.labels.iter().any(|l| l.label == label && l.game == at.game && l.node == at.node);
        if known {
            return;
        }
        let read = |game: usize| game == at.game || self.parked.iter().any(|open| open.game == game);
        self.labels.retain(|l| {
            let of = label_group(&l.label).0;
            read(l.game) && l.label != label && !of.starts_with(label.as_str()) && !(first && of == group)
        });
        if self.labels.len() < MAX_LABELS {
            self.labels.push(LabelledLine { label, game: at.game, node: at.node });
        }
    }

    /// Go back to a game a diagram ended, when the open one cannot take the move and that one can.
    /// Books set a diagram inside a line of analysis and go on from it, then return to the line the
    /// analysis left: to the main line in bold (`14.h4` under its diagram, then the game's
    /// `11.h4` in bold), to the next labelled line (`B)`, after the diagrams of `A)`), or to a move the
    /// diagram being read shows and its caption names; or where it can be played with the moves right
    /// after it (`ahead`), as nowhere in the open game.
    fn go_back(&mut self, number: Option<MoveNumber>, san: &San, bold: bool, label: Option<&str>, ahead: &[San]) {
        let Some(n) = number.filter(|_| !self.fragment && !self.parked.is_empty()) else { return };
        let seed = match &self.anchor {
            Anchor::Seed(seed) => Some(seed),
            _ => None,
        };
        let captioned = seed.filter(|_| self.caption).and_then(|s| s.fen.as_ref());
        if seed.is_some_and(|s| seed_fits(s, number, san)) || self.open_takes(number, san, bold) {
            return;
        }
        // A label inside a bracket is one of that variation's ([`rule_separator`]).
        let label = label.filter(|_| self.open.is_none() || self.main_level());
        let in_open = self.open.as_ref().and_then(|o| self.games.get(o.game)).is_some_and(|g| place_for(&g.score, n, san, bold, ahead, 0).is_some());
        // The open game has no move of that number: for the game read just before it, one move after
        // this one is evidence enough, unless an OCR may have misread them.
        let out_of_reach = self.open.as_ref().and_then(|o| self.games.get(o.game)).is_some_and(|g| !numbers_reach(&g.score, n));
        let last = self.parked.last().filter(|_| out_of_reach && !self.ocr).map(|open| open.game);
        // Where in `open` the move goes on from, and whether the diagram waiting shows it.
        let takes = |open: &Open| -> Option<(Option<usize>, bool)> {
            let quoted = |most: usize| open.overtaken_by.is_none_or(|by| self.games.get(by).is_some_and(|g| g.score.nodes.len() <= most));
            if (open.ended || open.overtaken_by.is_some())
                && quoted(MAX_RECALLED)
                && let Some(at) = own_move(&self.games.get(open.game)?.score, n, san)
            {
                return Some((at, false));
            }
            let score = &self.games.get(open.game)?.score;
            // However long the game after it: the label says which one is meant.
            if !quoted(MAX_QUOTED) {
                return label.and_then(|label| labelled_at(score, &self.labels, open.game, label, n, san)).map(|at| (at, false));
            }
            if let Some(node) = captioned.and_then(|fen| shown_move(score, open.lines.first()?, fen, n, san)) {
                return Some((Some(node), true));
            }
            if let Some(at) = label.and_then(|label| labelled_at(score, &self.labels, open.game, label, n, san)) {
                return Some((at, false));
            }
            if open.ended {
                // Its last move's place, or one before it on its line; every move after it plays too.
                // A first move is the next game's.
                let line = open.lines.first().filter(|_| self.open.is_none() && n.number > 1)?;
                let Decision::Play(at) = decide(score, line, number) else { return None };
                let plays = score.board_after(at).map_or(0, |board| run_length(board, san, ahead));
                return (plays > ahead.len()).then_some((at, false));
            }
            let base = Line { cursor: open.bold_tip, moved: true, ..Line::default() };
            let bold_line = bold && open.regular_seen && open.bold_tip.is_some() && !open.bold_failed;
            if bold_line && playable(score, &base, number, san) {
                return Some((open.bold_tip, false));
            }
            // The moves right after it say that game is the one meant, and no place in the open one.
            if in_open || ahead.len() < if last == Some(open.game) { 1 } else { MIN_AHEAD } {
                return None;
            }
            place_for(score, n, san, bold, ahead, ahead.len()).map(|at| (at, false))
        };
        let found = self.parked.iter().enumerate().rev().find_map(|(i, open)| Some((i, takes(open)?)));
        let Some((i, (cursor, shown))) = found else { return };
        // A diagram the move does not start from waits as a spare, and what was printed after it is
        // the open game's; the one that shows the move is settled by it ([`Walker::resolve_held`]).
        if !shown {
            let held = std::mem::take(&mut self.held_text);
            if let Anchor::Seed(seed) = std::mem::take(&mut self.anchor) {
                self.keep_spare(seed);
            }
            if std::mem::take(&mut self.held) {
                self.replay(held);
            }
        }
        let mut back = self.parked.remove(i);
        // The result stays the game's own: what follows is said of it.
        back.ended = false;
        back.overtaken_by = None;
        if let [line] = back.lines.as_mut_slice() {
            *line = Line {
                cursor,
                moved: cursor.is_some(),
                pending: std::mem::take(&mut line.pending),
                after_variations: line.after_variations,
                ..Line::default()
            };
        }
        self.park();
        self.open = Some(back);
        self.held = shown;
    }

    /// Whether the open game has a place for `san`, numbered `number`: on the line being read or
    /// one around it, its bold line or its main line.
    fn open_takes(&self, number: Option<MoveNumber>, san: &San, bold: bool) -> bool {
        let Some(open) = &self.open else { return false };
        let Some(game) = self.games.get(open.game) else { return false };
        let on = |cursor: Option<usize>| playable(&game.score, &Line { cursor, moved: cursor.is_some(), ..Line::default() }, number, san);
        open.lines.iter().any(|line| playable(&game.score, line, number, san))
            || (bold && on(open.bold_tip))
            || game.score.mainline().last().is_some_and(|&tip| on(Some(tip)))
    }

    /// Whether a game is being read.
    pub fn is_open(&self) -> bool {
        self.open.is_some()
    }

    /// In fragment mode, the text after the result that ended the game.
    pub fn take_rest(&mut self) -> Option<String> {
        self.rest.take()
    }

    /// A diagram: the next moves start from it, unless they continue the open game (see
    /// [`Walker::resolve_held`]). A diagram before it that no game started from is kept spare.
    pub fn diagram(&mut self, seed: Seed) {
        self.solving = false;
        self.puzzles.keep(&seed);
        self.note_shown(&seed);
        if let Anchor::Seed(old) = std::mem::take(&mut self.anchor) {
            self.keep_spare(old);
        }
        self.held = self.open.is_some();
        // What was held after an earlier diagram stays for the open game, if it goes on past
        // this one; with no game open, no game took that diagram, nor its text.
        if self.held {
            self.held_text.mark_diagram();
        } else {
            self.held_text.clear();
        }
        self.anchor = Anchor::Seed(seed);
        self.caption = false;
    }

    /// Whether what is read now waits for the move that settles a diagram ([`Held`]): a diagram
    /// came while a game was open, or one waits for its first move with no game open.
    fn holds(&self) -> bool {
        !self.fragment && (self.held || (self.open.is_none() && matches!(self.anchor, Anchor::Seed(_))))
    }

    /// Read what was held ([`Held`]) where it stands, the open game going on past its diagram:
    /// its prose is the comment there, its brackets open and close variations, a result ends the
    /// game.
    fn replay(&mut self, held: Held) {
        if held.cut
            && let Some(open) = self.open.as_mut()
        {
            open.truncated = true;
        }
        for item in held.items {
            match item {
                HeldItem::Text(text) => self.text(&text),
                HeldItem::Nag(code) => self.nag(code),
            }
        }
    }

    /// A diagram showing the position the open game's main line has reached is remembered by
    /// that game ([`Game::shown`]), whatever the moves after it make of the game.
    fn note_shown(&mut self, seed: &Seed) {
        let Some(fen) = seed.fen.as_ref().filter(|_| !seed.worded) else { return };
        let Some((open, game)) = self.open.as_ref().and_then(|o| Some((o, self.games.get(o.game)?))) else { return };
        let Some(main) = open.lines.first() else { return };
        let shows =
            |cursor: Option<usize>| game.score.board_after(cursor).is_some_and(|b| Fen::from_board(&b).placement_key() == fen.placement_key());
        let same = shows(main.cursor) || at_bold_tip(open, shows);
        let at = DiagramAt::on(seed.page, seed.diagram);
        if same
            && let Some(game) = self.games.get_mut(open.game)
            && game.shown.len() < MAX_SHOWN_DIAGRAMS
            && !game.shown.contains(&at)
        {
            game.shown.push(at);
        }
    }

    /// A solution names a puzzle: the open game ends and the next moves start from that
    /// puzzle's diagram, however far back it was, in the chapter the structure gives
    /// ([`puzzles`]). Nothing happens for a number no diagram gave, or when that diagram's moves
    /// are being read already (a caption under it).
    pub fn puzzle(&mut self, name: Name) {
        let Some(seed) = self.puzzles.find(name) else { return };
        let same = |s: &Seed| s.page == seed.page && s.diagram == seed.diagram;
        let waiting = matches!(&self.anchor, Anchor::Seed(s) if same(s));
        let playing = self.open.as_ref().is_some_and(|o| o.seed.as_ref().is_some_and(same));
        if waiting || playing {
            return;
        }
        self.close();
        self.held_text.clear();
        self.named = Some((seed.page, seed.diagram, 0));
        self.anchor = Anchor::Seed(seed);
    }

    /// A solution whose number stands alone before its first move (`1675 1.Rd3+`): as
    /// [`Walker::puzzle`], and for a number no diagram gave, the open game still ends and the
    /// moves stay unchecked, rather than being read into whatever game was open.
    pub fn solution(&mut self, name: Name) {
        if self.puzzles.has(name.number) {
            self.puzzle(name);
        } else {
            self.close();
            self.held_text.clear();
            self.anchor = Anchor::Blocked;
        }
    }

    /// A heading stands over the book's solutions (`Soluções`).
    pub fn solutions(&mut self) {
        self.solving = true;
    }

    /// Whether what is read is a list of solutions with no diagrams of its own: a label there,
    /// whatever its word, names an exercise printed before.
    pub fn solving(&self) -> bool {
        self.solving
    }

    /// A heading, with what it says about its chapter ([`Key`]): the open game ends, and no
    /// diagram waits, except the one a solution named while no move has been read from it yet
    /// (`Ex. 6–12`, then `A. Yusupov — D. Shapiro` set as a heading), for [`MAX_NAMED_HEADINGS`]
    /// headings: a third is a new section's.
    pub fn heading(&mut self, keys: Vec<Key>) {
        self.puzzles.heading(keys);
        if self.open.is_none()
            && let Anchor::Seed(seed) = &self.anchor
            && let Some((page, diagram, kept)) = self.named
            && (page, diagram) == (seed.page, seed.diagram)
            && kept < MAX_NAMED_HEADINGS
        {
            self.named = Some((page, diagram, kept.saturating_add(1)));
            return;
        }
        self.named = None;
        self.close();
        self.held_text.clear();
        self.anchor = Anchor::None;
        self.spare.clear();
        self.headers.clear();
    }

    /// The next page read is not the one after the last (plan A9-G7b, A2-16): the open game ends
    /// there, and no diagram, header or text before it waits for a move after it. The numbered
    /// puzzles stay: a solution names its exercise from anywhere in the book.
    pub fn gap(&mut self) {
        self.named = None;
        self.close();
        self.held_text.clear();
        self.anchor = Anchor::None;
        self.spare.clear();
        self.matched = false;
        self.headers.clear();
    }

    /// A game's header, its players and its event ([`super::header`]), set on `page` in `rect`:
    /// the open game ends, with the diagram that came while it was open and no move settled, and
    /// the next game to start in the header's column, on that page or the next, takes its tags.
    /// A diagram before the header that no move has started from is no more the header's game's
    /// than the open game is (a chapter's exercises printed before its first game): it waits as a
    /// spare, and the game's `1.` starts from the initial position when that can play it, even
    /// when the diagram could (`1.Nf3` and a knight on e5).
    /// A page of puzzles sets a header over each diagram, in two columns read across, so the
    /// other diagrams waiting stay, and a header waits for its own column's game; a newer header
    /// in the same column takes the place of one no game took. A game with no header in its
    /// column takes the one header waiting, if only one does (a header at a column's foot, its
    /// moves atop the next).
    pub fn header(&mut self, header: GameHeader, page: u32, rect: Option<UserRect>) {
        if self.held {
            self.anchor = Anchor::None;
            self.held_text.clear();
        } else if self.open.is_none() {
            // An unreadable diagram before it blocks the header's game no more.
            if let Anchor::Seed(seed) = std::mem::take(&mut self.anchor) {
                self.keep_spare(seed);
            }
        }
        self.close();
        self.headers.retain(|(p, r, _)| p.saturating_add(1) >= page && !same_column(r.as_ref(), rect.as_ref()));
        if self.headers.len() >= MAX_PENDING_HEADERS {
            self.headers.remove(0);
        }
        self.headers.push((page, rect, header));
    }

    /// The oldest header waiting for a game that starts at `loc` ([`Walker::header`]).
    fn take_header(&mut self, loc: Loc) -> Option<GameHeader> {
        self.headers.retain(|(p, _, _)| p.saturating_add(1) >= loc.page);
        let column = self.headers.iter().position(|(_, r, _)| same_column(r.as_ref(), loc.rect.as_ref()));
        let i = column.or((self.headers.len() == 1).then_some(0))?;
        Some(self.headers.remove(i).2)
    }

    fn keep_spare(&mut self, seed: Seed) {
        // A position in words is for the text right after it.
        if seed.fen.is_none() || seed.worded {
            return;
        }
        if self.spare.len() >= MAX_SPARE_DIAGRAMS {
            self.spare.remove(0);
        }
        self.spare.push(seed);
    }

    /// The most recent spare diagram, on this page or the one before, that `san` is a first move
    /// from; taken out of the spares.
    fn take_spare(&mut self, number: Option<MoveNumber>, san: &San, page: u32) -> Option<Seed> {
        let i = self.spare.iter().rposition(|s| s.page <= page && s.page.saturating_add(1) >= page && seed_fits(s, number, san))?;
        Some(self.spare.remove(i))
    }

    /// The first move after a diagram that came while a game was open. The game goes on when the
    /// diagram shows the position one of the open lines reached: the innermost such line goes on,
    /// and the lines inside it close (a magazine sets a diagram inside a variation, after the move
    /// it shows). So it does, from the bold line, when the diagram shows where the bold line
    /// stands after analysis in regular type ([`at_bold_tip`]). It also goes on when the move
    /// continues the main line (its number is the next one, and it is legal there) and is not a
    /// first move from the diagram; or when only the game takes the move with those right after it
    /// ([`goes_on_past`]). Otherwise the game ends and the move starts from the diagram.
    fn resolve_held(&mut self, number: Option<MoveNumber>, san: &San, bold: bool) {
        self.held = false;
        let seed = match &self.anchor {
            Anchor::Seed(s) => Some(s),
            _ => None,
        };
        let fen = seed.and_then(|s| s.fen.as_ref());
        let (shown, fits, past, at_bold) = match self.open.as_ref().and_then(|o| Some((o, o.lines.first()?, self.games.get(o.game)?))) {
            Some((open, main, game)) => {
                let shows = |cursor: Option<usize>| {
                    let board = game.score.board_after(cursor);
                    fen.zip(board).is_some_and(|(f, b)| f.placement_key() == Fen::from_board(&b).placement_key())
                };
                let shown = open.lines.iter().rposition(|line| shows(line.cursor));
                let board = game.score.board_after(main.cursor);
                let next = number.is_some_and(|n| game.score.next_ply(main.cursor) == Some(ply_of(n)));
                let fits = main.moved && main.skipped == 0 && next && board.is_some_and(|b| san.to_move(&b).is_ok());
                let past = seed.zip(number).is_some_and(|(s, n)| goes_on_past(&game.score, s, n, san, bold, near_ahead(&self.ahead)));
                (shown, fits && !seed.is_some_and(|s| seed_fits(s, number, san)), past, shown.is_none() && at_bold_tip(open, shows))
            }
            None => (None, false, false, false),
        };
        if shown.is_none() && !fits && !past && !at_bold {
            self.park();
            // The text after the diagram is the first comment of the game that starts from it.
            self.held_text.keep_since_diagram();
            return;
        }
        let same = shown.is_some() || at_bold;
        // The lines up to the one the diagram shows stay open; without one, the main line.
        let keep = shown.unwrap_or(0).saturating_add(1);
        let anchor = std::mem::take(&mut self.anchor);
        if let Some(open) = self.open.as_mut()
            && let Some(game) = self.games.get_mut(open.game)
        {
            while open.lines.len() > keep {
                pop_line(game, open);
            }
            // The diagram shows where the bold line stands: the reading goes back to it from the
            // analysis it strayed into.
            if at_bold && let [line] = open.lines.as_mut_slice() {
                *line = Line {
                    pending: std::mem::take(&mut line.pending),
                    after_variations: line.after_variations,
                    cursor: open.bold_tip,
                    moved: true,
                    ..Line::default()
                };
            }
            if !same
                && let Anchor::Seed(s) = &anchor
                && !s.worded
            {
                game.flags.push(GameFlag {
                    page: s.page,
                    source_rect: None,
                    flag: ReviewFlag::ContinuedPastDiagram { page: s.page, diagram: s.diagram },
                });
            }
        }
        // One the line's moves go past is not theirs: no move near it starts from it.
        if !same
            && !past
            && let Anchor::Seed(s) = anchor
        {
            self.keep_spare(s);
        }
        // What was printed between the diagram and this move is the game's, read where it stands.
        let held = std::mem::take(&mut self.held_text);
        self.replay(held);
    }

    /// The open game ends, and so do those the text could have gone back to.
    fn close(&mut self) {
        self.held = false;
        let open = self.open.take();
        for open in std::mem::take(&mut self.parked).into_iter().chain(open) {
            self.settle(open);
        }
    }

    /// The open game ends at its result; it alone waits for the text to speak of its moves again
    /// ([`Open::ended`]).
    fn close_ended(&mut self) {
        let ended = self.open.take();
        self.close();
        if let Some(mut open) = ended {
            open.ended = true;
            self.open = Some(open);
            self.park();
        }
    }

    /// The open game stops at a `1.` that starts another, about to be opened; it and those waiting
    /// wait for the text to come back from an opening it only quotes ([`Open::overtaken_by`]).
    fn overtaken(&mut self) {
        self.park();
        let by = self.games.len();
        for open in &mut self.parked {
            open.overtaken_by.get_or_insert(by);
        }
    }

    /// The open game stops at a diagram another starts from: the text may still go back to it
    /// ([`Walker::go_back`]).
    fn park(&mut self) {
        self.held = false;
        let Some(mut open) = self.open.take() else { return };
        if let Some(game) = self.games.get_mut(open.game) {
            while open.lines.len() > 1 {
                pop_line(game, &mut open);
            }
            open.overflow = 0;
        }
        if self.parked.len() >= MAX_PARKED {
            let oldest = self.parked.remove(0);
            self.settle(oldest);
        }
        self.parked.push(open);
    }

    /// Finish a game read to its end: its lines closed, its moves in PGN order.
    fn settle(&mut self, mut open: Open) {
        let Some(game) = self.games.get_mut(open.game) else { return };
        while open.lines.len() > 1 {
            pop_line(game, &mut open);
        }
        if let Some(main) = open.lines.first_mut() {
            let cut = flush_after_variations(game, main);
            open.truncated |= cut;
        }
        open.truncated |= game.score.settle_comments_before();
        if open.truncated {
            game.flags.push(GameFlag { page: game.page, source_rect: None, flag: ReviewFlag::CommentTruncated });
        }
        let map = game.score.reorder_canonical();
        if let Some(slot) = self.remaps.get_mut(open.game) {
            *slot = map;
        }
    }

    /// Open a game for the move about to be read. Returns whether one is open, and whether the
    /// move's number is to be believed.
    fn start(&mut self, number: Option<MoveNumber>, san: &San, loc: Loc) -> Option<bool> {
        // What was printed since the diagram: the first comment of a game from a diagram, and
        // nobody's otherwise.
        let held = std::mem::take(&mut self.held_text);
        if self.games.len() >= MAX_GAMES {
            // Said once, on the first page it happens (plan A9-L7, A2-07).
            self.capped.get_or_insert(loc.page);
            return None;
        }
        // A first move that does not fit where it stands may fit a spare diagram nearby.
        let mut matched = std::mem::take(&mut self.matched);
        let first = MoveNumber { number: 1, black: false };
        let anchor = match std::mem::take(&mut self.anchor) {
            Anchor::Seed(seed) if !seed_fits(&seed, number, san) => match self.take_spare(number, san, loc.page) {
                Some(spare) => {
                    matched = true;
                    self.keep_spare(seed);
                    Anchor::Seed(spare)
                }
                // A `1.` that neither diagram can play and the initial position can: a game
                // collection's game from its first move, after diagrams that are not its own (a
                // chapter's exercises printed before its first game).
                None if number == Some(first) && fits_initial(san) => {
                    self.keep_spare(seed);
                    Anchor::None
                }
                None => Anchor::Seed(seed),
            },
            Anchor::Blocked => match self.take_spare(number, san, loc.page) {
                Some(spare) => {
                    matched = true;
                    Anchor::Seed(spare)
                }
                None => Anchor::Blocked,
            },
            Anchor::None if number.is_some_and(|n| n.number == 1) && !(number == Some(first) && fits_initial(san)) => {
                match self.take_spare(number, san, loc.page) {
                    Some(spare) => {
                        matched = true;
                        Anchor::Seed(spare)
                    }
                    None => Anchor::None,
                }
            }
            other => other,
        };
        let mut started_from = None;
        let (origin, mut score, mut flags, honour) = match anchor {
            Anchor::Seed(seed) => match seed_score(&seed, number) {
                Some((score, flags, honour)) => {
                    if honour && number.is_some() {
                        self.numbered.push((seed.page, seed.diagram));
                    }
                    let origin = if seed.worded {
                        GameOrigin::Words { page: seed.page }
                    } else {
                        GameOrigin::Diagram { page: seed.page, diagram: seed.diagram, accepted: seed.accepted }
                    };
                    started_from = Some(seed);
                    (origin, score, flags, honour)
                }
                None => {
                    self.blocked.push((seed.page, seed.diagram));
                    self.anchor = Anchor::Blocked;
                    return None;
                }
            },
            Anchor::Blocked => {
                self.anchor = Anchor::Blocked;
                return None;
            }
            Anchor::None if number == Some(MoveNumber { number: 1, black: false }) => {
                let mut score = GameScore::new(None);
                let origin = PgnOrigin { page_index: loc.page, ..PgnOrigin::default() };
                score.extra_tags.extend(origin.tags().into_iter().map(|(name, value)| Tag { name, value }));
                (GameOrigin::Initial, score, Vec::new(), true)
            }
            Anchor::None => return None,
        };
        if matched {
            flags.push(ReviewFlag::DiagramMatchedByMove);
        }
        if let Some(header) = self.take_header(loc) {
            header.apply(&mut score);
        }
        let trusted = match origin {
            GameOrigin::Initial | GameOrigin::Words { .. } => true,
            GameOrigin::Diagram { page, diagram, accepted } => {
                if !accepted {
                    flags.push(ReviewFlag::UntrustedStart { page, diagram });
                }
                accepted
            }
        };
        let mut cut = false;
        if !matches!(origin, GameOrigin::Initial) {
            cut = held.cut;
            for item in &held.items {
                let text = match item {
                    HeldItem::Text(text) => text.clone(),
                    HeldItem::Nag(code) => pdfcraft_chess::nag::shown(*code),
                };
                cut |= append_comment(&mut score.comment, &text);
            }
        }
        let flags = flags.into_iter().map(|flag| GameFlag { page: loc.page, source_rect: loc.rect, flag }).collect();
        let mut open = Open::new(self.games.len(), started_from);
        open.truncated = cut;
        open.quoted = std::mem::take(&mut self.quoting);
        self.open = Some(open);
        self.games.push(Game { origin, trusted, page: loc.page, score, flags, shown: Vec::new() });
        self.remaps.push(Vec::new());
        Some(honour)
    }

    /// A diagram's game whose first moves could not be played from it starts at `san` instead,
    /// when that one can, with all the moves right after it: the text spoke of a move before it
    /// (`often by the move order 7...h6`, then `10.Bxe6`) or of the other side's idea (`19.Bxh6 is
    /// a threat`, then `18...Nd5`). After words, at least [`MIN_AHEAD`] moves after it say
    /// so; or its own number, no later than the one that failed; or its weight, the first in bold
    /// (not on a page read by OCR, whose numbers may be misread). Any other later move may be the
    /// failed line's own.
    fn start_again(&mut self, number: Option<MoveNumber>, san: &San, bold: bool) {
        let Some(n) = number.filter(|_| !self.fragment && matches!(self.anchor, Anchor::None)) else { return };
        let Some(open) = self.open.as_mut() else { return };
        let (Some(seed), [line]) = (&open.seed, open.lines.as_mut_slice()) else { return };
        let Some(game) = self.games.get_mut(open.game) else { return };
        if line.skipped == 0 || line.cursor.is_some() || !game.score.nodes.is_empty() || !seed_fits(seed, number, san) {
            return;
        }
        let Some((score, flags, _)) = seed_score(seed, number) else { return };
        let plays = score.start_board().map_or(0, |board| run_length(board, san, near_ahead(&self.ahead)));
        let not_later = game.score.start_ply().is_some_and(|start| ply_of(n) <= start);
        let main_line = bold && !open.bold_failed && !self.ocr;
        let run = self.prose_seen && self.ahead.len() >= MIN_AHEAD;
        if plays <= near_ahead(&self.ahead).len() || !(run || not_later || main_line) {
            return;
        }
        game.score.start_fen = score.start_fen;
        let (page, source_rect) = (game.page, None);
        game.flags.retain(|f| !matches!(f.flag, ReviewFlag::SideConflict | ReviewFlag::SideFromMoveNumber));
        game.flags.extend(flags.into_iter().map(|flag| GameFlag { page, source_rect, flag }));
        let place = (seed.page, seed.diagram);
        if self.numbered.last() != Some(&place) {
            self.numbered.push(place);
        }
        *line = Line { pending: std::mem::take(&mut line.pending), ..Line::default() };
        (open.strayed, open.bold_failed) = (false, false);
    }

    /// Where the move about to be read ends the open game and starts another (whole-book reading
    /// only; see [`Walker::play`]).
    fn split(&mut self, number: Option<MoveNumber>, san: &San, bold: bool, loc: Loc) {
        if self.held {
            self.resolve_held(number, san, bold);
        }
        // A `1.` that a spare diagram nearby starts, when the open game cannot play it or would
        // take it as another first move: a new example. A diagram with no text yet is likelier
        // its own than a second solution is.
        // A spare that shows the open game's own diagram is no other example's: the exercise's page
        // printed it, and the solution's again.
        let own = self.open.as_ref().and_then(|o| o.seed.as_ref()?.fen.as_ref()).map(Fen::placement_key);
        if own.is_some() {
            self.spare.retain(|s| s.fen.as_ref().map(Fen::placement_key) != own);
        }
        if let Some(n) = number
            && n.number == 1
            && let Some(open) = &self.open
            && let [main] = open.lines.as_slice()
            && main.moved
            && let Some(game) = self.games.get(open.game)
            && (game.score.start_ply() == Some(ply_of(n)) || !playable(&game.score, main, number, san))
            && let Some(spare) = self.take_spare(number, san, loc.page)
        {
            self.close();
            self.anchor = Anchor::Seed(spare);
            self.matched = true;
        }
        // The other side's move of the game's first move number, a first move from the game's own
        // diagram: the text gave one side's solution, then the other's (`Black, if on move, holds
        // by 1...f5`, then `1.f5+`). It starts a second game from the diagram.
        if let Some(n) = number
            && let Some(open) = &self.open
            && open.lines.len() == 1
            && let Some(seed) = &open.seed
            && let Some(game) = self.games.get(open.game)
            && game.score.start_ply() == Some(ply_of(n).saturating_add(1))
            && seed_fits(seed, number, san)
        {
            let seed = seed.clone();
            self.close();
            self.anchor = Anchor::Seed(seed);
        }
        // A new `1.` after a game from the initial position has moved on is a new game. So is a
        // `1.` that a game from a later move's diagram cannot play and the initial position can:
        // a game collection's next game, after the diagrams of the last one, though no move after
        // the diagram was played from it. And so is one whose next moves play from the initial
        // position, and not where the open game, a diagram's, is or starts: an opening quoted
        // under a diagram (`com as pretas, após 1.e4 c5 2.♘f3 ♘c6`), or the next annotated game.
        let first = MoveNumber { number: 1, black: false };
        let opening = || {
            let ahead = near_ahead(&self.ahead);
            let plays = run_length(Board::default(), san, ahead);
            plays > MIN_AHEAD && plays > self.plays(number, san)
        };
        // So is one in brackets (`this reminds me of the Nimzo with colours reversed (1.d4 ♘f6 2.c4
        // e6)`), up to the bracket's end.
        let in_bracket = self.open.as_ref().is_some_and(|o| o.lines.len() > 1 && o.lines.last().is_some_and(|l| !l.moved && l.skipped == 0));
        if number == Some(first) && in_bracket && opening() {
            self.overtaken();
            self.anchor = Anchor::None;
            self.quoting = true;
            return;
        }
        if number == Some(first)
            && let Some(open) = &self.open
            && let [main] = open.lines.as_slice()
            && (main.moved || main.skipped > 0)
            && let Some(game) = self.games.get(open.game)
            && (game.origin == GameOrigin::Initial
                || (game.score.start_ply().is_some_and(|p| p > ply_of(first).saturating_add(1))
                    && !playable(&game.score, main, number, san)
                    && fits_initial(san))
                || opening())
        {
            self.overtaken();
            self.anchor = Anchor::None;
        }
    }

    /// A printed move; `bold` when it is set in bold (the book's main line).
    ///
    /// Plan A9-L9 (A7-10): three steps. [`Walker::opening`] settles the game the move belongs to
    /// (a heading's solution, a caption's move, a new game); then each of [`MOVE_RULES`], in
    /// order, looks at the open game and the move ([`MoveSeen`]) and may decide where it goes
    /// ([`Placement`]), which [`Walker::place`] does; then the move is decided and played on the
    /// line being read ([`Walker::play_on_line`]).
    pub fn play(&mut self, number: Option<MoveNumber>, san: &San, text: &str, bold: bool, loc: Loc) -> MoveOutcome {
        let Some(eighth) = to_the_eighth(text, san) else { return self.play_read(number, san, text, bold, loc) };
        let (five, eight) = (self.plays(number, san), self.plays(number, &eighth));
        let reading = if eight > five { &eighth } else { san };
        self.unsettled = (five == eight && five > 0).then(|| vec![san.to_english(), eighth.to_english()]);
        let mut outcome = self.play_read(number, reading, text, bold, loc);
        self.unsettled = None;
        if let (Some(_), Some(played)) = (outcome.node, &outcome.san) {
            let to = played.clone();
            outcome.repaired.get_or_insert(ReviewFlag::TextRepaired {
                from: text.to_owned(),
                to,
                why: WHY_RANK.to_owned(),
                confidence: CONFIDENCE_ONE_SWAP,
            });
        }
        outcome
    }

    /// How many of `san`, numbered `number`, and the moves right after it can be played where the
    /// reading is: the most from the diagram waiting, the lines being read and the bold line.
    fn plays(&self, number: Option<MoveNumber>, san: &San) -> usize {
        let from = |board: Option<Board>| board.map_or(0, |board| run_length(board, san, &self.ahead));
        let seed = match &self.anchor {
            Anchor::Seed(seed) => from(seed_score(seed, number).and_then(|(score, _, _)| score.start_board())),
            _ => 0,
        };
        let Some((open, game)) = self.open.as_ref().and_then(|open| Some((open, self.games.get(open.game)?))) else { return seed };
        let on = |line: &Line| match decide(&game.score, line, number) {
            Decision::Play(at) => from(game.score.board_after(at)),
            _ => 0,
        };
        let bold = Line { cursor: open.bold_tip, moved: open.bold_tip.is_some(), ..Line::default() };
        open.lines.iter().chain([&bold]).map(on).fold(seed, usize::max)
    }

    /// [`Walker::play`], the move's rank settled.
    fn play_read(&mut self, number: Option<MoveNumber>, san: &San, text: &str, bold: bool, loc: Loc) -> MoveOutcome {
        let label = self.label.take().filter(|l| !self.fragment && (!l.apart || number.is_some())).map(|l| l.label);
        // Its place is taken before the move settles a diagram waiting ([`Walker::resolve_held`]).
        let ahead = std::mem::take(&mut self.ahead);
        let implied = self.implied.take();
        // A diagram's game that played nothing leaves the text to the one before it.
        let unplayed = self.open.as_ref().and_then(|open| open.lines.last()).is_none_or(|line| line.cursor.is_none());
        let numbered = number.or(implied.filter(|_| unplayed && self.lost()));
        self.go_back(numbered, san, bold, label.as_deref(), near_ahead(&ahead));
        self.ahead = ahead;
        self.implied = implied;
        let labelled = label.as_deref().is_some_and(|label| self.go_to_labelled(label, number, san));
        let outcome = self.play_labelled(number, san, text, bold, loc, labelled);
        // A line the book labels (`A) 7...♗e7 Now White takes`) goes on in the paragraphs after it.
        if label.is_some()
            && let Some(open) = self.open.as_mut()
        {
            open.aside = None;
        }
        // Text held for a diagram is read in the move's course: the label in it is this move's.
        self.label = None;
        if let (Some(label), Some(at)) = (label, outcome.node)
            && self.main_level()
        {
            self.keep_label(label, at);
        }
        outcome
    }

    /// [`Walker::play`]; `labelled` when a label took the line to where the move is played.
    fn play_labelled(&mut self, number: Option<MoveNumber>, san: &San, text: &str, bold: bool, loc: Loc, labelled: bool) -> MoveOutcome {
        let printed = format!("{}{}", number.map(|n| n.text()).unwrap_or_default(), text);
        let starts = std::mem::take(&mut self.starts);
        self.said = false;
        let follows = std::mem::take(&mut self.follows);
        let mut seen = MoveSeen { number, san, text, bold, printed, labelled, starts, follows, ..MoveSeen::new(san) };
        if let Some(outcome) = self.opening(&mut seen, loc) {
            return outcome;
        }
        let ahead = std::mem::take(&mut self.ahead);
        // The longest run known of the moves after this one, for a move misread ([`told_by_many`]).
        let far = if self.past.len() > ahead.len() { self.past.clone() } else { ahead.clone() };
        let implied = self.implied.take();
        self.leave_unclosed(&seen);
        // A line lost at a move that is none of it (a running head's, a slip) goes on at the move
        // the next number says is its own.
        if seen.number.is_none() && !self.fragment && self.lost() {
            seen.number = implied;
            seen.implied = implied.is_some();
        }
        // What the text before the move left, taken once.
        seen.prose_seen = std::mem::take(&mut self.prose_seen);
        seen.cued = std::mem::take(&mut self.cued);
        seen.prose_word = self.prose_word.take();
        seen.ellipsis = std::mem::take(&mut self.ellipsis);
        seen.separator = std::mem::take(&mut self.separator);
        // The diagram or the label said where the move is: no rule moves the line elsewhere.
        let rules: &[MoveRule] = match (seen.captioned, seen.labelled) {
            (true, _) => &[],
            (false, true) => &[rule_weight],
            (false, false) => &MOVE_RULES,
        };
        let from = self.main_cursor();
        for rule in rules {
            let placement = match self.open.as_ref().and_then(|open| Some((open, self.games.get(open.game)?))) {
                Some((open, game)) => {
                    rule(&RuleInput { rules: self.rules, fragment: self.fragment, score: &game.score, open, seen: &seen, past: &self.past })
                }
                None => return MoveOutcome::status(MoveStatus::Unchecked),
            };
            if let Some(outcome) = placement.and_then(|p| self.place(p, &mut seen, loc)) {
                return outcome;
            }
        }
        if !seen.captioned && !seen.labelled {
            self.go_elsewhere(&seen, &ahead);
        }
        let outcome = self.play_on_line(&seen, near_ahead(&ahead), &far, loc);
        self.note_aside(from, &seen, outcome.node.map(|n| n.node));
        outcome
    }

    /// The last move of the line being read on the main level; `None` inside brackets.
    fn main_cursor(&self) -> Option<usize> {
        self.open.as_ref().filter(|o| o.lines.len() == 1)?.lines.first()?.cursor
    }

    /// Note whether the move `seen`, played as `node` when the line stood at `from`, starts an
    /// alternative to a move of that line ([`Aside`]), goes on with one, or ends it.
    fn note_aside(&mut self, from: Option<usize>, seen: &MoveSeen, node: Option<usize>) {
        let paragraph = self.paragraph;
        let Some(open) = self.open.as_mut().filter(|o| o.lines.len() == 1) else { return };
        let Some(score) = self.games.get(open.game).map(|g| &g.score) else { return };
        let (Some(from), Some(node)) = (from, node) else { return };
        let parent = score.nodes.get(node).and_then(|n| n.parent);
        let alternative = parent != Some(from) && node != from && score.leads_to(parent, Some(from));
        if alternative {
            let back = open.aside.map_or(from, |a| a.back);
            open.aside = Some(Aside { back, paragraph, said: false });
        } else if seen.starts || open.aside.is_some_and(|a| a.back == from) {
            open.aside = None;
        }
    }

    /// A paragraph starts.
    pub fn paragraph(&mut self) {
        let (ended, said) = (self.paragraph, std::mem::take(&mut self.said));
        if let Some(aside) = self.open.as_mut().and_then(|o| o.aside.as_mut()).filter(|a| a.paragraph == ended) {
            aside.said = said;
        }
        (self.paragraph, self.starts) = (ended.saturating_add(1), true);
    }

    /// Whether no game is open, or the line being read is lost: its last printed move did not play.
    fn lost(&self) -> bool {
        self.open.as_ref().and_then(|open| open.lines.last()).is_none_or(|line| line.skipped > 0)
    }

    /// The moves printed right after the next one, nothing between them: where the next move could
    /// be played in more than one line, they tell which. `implied`: the next move's number by
    /// theirs, when it is printed without one.
    pub fn look_ahead(&mut self, moves: Vec<San>, implied: Option<MoveNumber>) {
        self.ahead = moves;
        self.implied = implied;
        self.past.clear();
    }

    /// The moves the next move's line goes on with, past the words, brackets and paragraphs between
    /// them: weaker evidence than [`Walker::look_ahead`]'s, they move the line only to a place that
    /// plays them all.
    pub fn look_past(&mut self, moves: Vec<San>) {
        self.past = moves;
    }

    /// Take the line being read to the move of the game from which `seen` and the moves right after
    /// it (`ahead`) can be played, when they cannot from where the rules put it ([`place_for`]).
    fn go_elsewhere(&mut self, seen: &MoveSeen, ahead: &[San]) {
        let Some(n) = seen.number.filter(|_| !self.fragment) else { return };
        let Some(open) = self.open.as_mut() else { return };
        let Some(score) = self.games.get(open.game).map(|g| &g.score) else { return };
        let Some(line) = open.lines.last_mut() else { return };
        let here = match decide(score, line, seen.number) {
            Decision::Play(at) => score.board_after(at).map_or(0, |board| run_length(board, seen.san, ahead)),
            _ => 0,
        };
        // A number that is not printed is weaker evidence of another place.
        let here = if seen.implied { here.max(MIN_AHEAD) } else { here };
        let past = std::mem::take(&mut self.past);
        let further = || {
            let all = match decide(score, line, seen.number) {
                Decision::Play(at) => score.board_after(at).is_some_and(|board| run_length(board, seen.san, &past) > past.len()),
                _ => false,
            };
            let more = past.len() > ahead.len().max(MIN_AHEAD) && !all;
            more.then(|| place_for(score, n, seen.san, seen.bold, &past, past.len())).flatten()
        };
        if let Some(cursor) = place_for(score, n, seen.san, seen.bold, ahead, here).or_else(further) {
            *line = Line {
                cursor,
                moved: cursor.is_some(),
                pending: std::mem::take(&mut line.pending),
                after_variations: line.after_variations,
                ..Line::default()
            };
        }
    }

    /// The first step of [`Walker::play`]: the game `seen` belongs to. A heading's solution whose
    /// first move does not start from its exercise is read from no diagram; a move a "position
    /// after" caption names settles the diagram (`Some`: [`MoveStatus::Caption`]); the move may
    /// end the open game and start another ([`Walker::split`], [`Walker::start`]; a move that
    /// starts a game but whose number the diagram's side denies loses its number). `Some` when
    /// the move is read no further.
    fn opening(&mut self, seen: &mut MoveSeen, loc: Loc) -> Option<MoveOutcome> {
        let (number, san) = (seen.number, seen.san);
        // The solution's moves have begun: a heading after them ends it. When its first move does
        // not start from the exercise it named (the game from move 1, printed before it reaches
        // the exercise's position), it is read as the heading left it: from no diagram.
        if let Some((page, diagram, _)) = self.named.take()
            && self.open.is_none()
            && let Anchor::Seed(seed) = &self.anchor
            && (seed.page, seed.diagram) == (page, diagram)
            && !seed_fits(seed, number, san)
        {
            self.anchor = Anchor::None;
            self.spare.clear();
        }
        // The move a "position after" caption names: not played, it settles the diagram's side
        // and number. Its cue is the diagram's caption, not text of a game.
        let cued = std::mem::take(&mut self.caption) && !self.fragment;
        seen.captioned = cued && self.go_to_shown(number, san);
        let open_plays = cued && self.open_plays(number, san);
        if cued
            && !open_plays
            && let (Anchor::Seed(seed), Some(n)) = (&self.anchor, number)
            && !seed_fits(seed, number, san)
            && let Some(settled) = after_caption(seed, n, san)
        {
            self.anchor = Anchor::Seed(settled);
            self.held_text.drop_caption_cue();
            // `White has just played 22.d4-d5` is the author's sentence, not a caption.
            if self.held_text.items.last().is_some_and(|i| matches!(i, HeldItem::Text(t) if just_played(t))) {
                self.held_text.push(HeldItem::Text(seen.printed.clone()));
            }
            return Some(MoveOutcome::status(MoveStatus::Caption));
        }
        // A caption that names the open game's next move (a diagram reprinting the game's
        // position): the move is played, and its cue is the diagram's too.
        if open_plays && self.held {
            self.held_text.drop_caption_cue();
        }
        if !self.fragment {
            self.split(number, san, seen.bold, loc);
        }
        self.start_again(number, san, seen.bold);
        if self.open.is_some() {
            return None;
        }
        // A fragment is one game: after its result nothing starts another.
        if self.fragment {
            return Some(MoveOutcome::status(MoveStatus::Unchecked));
        }
        // `White has no answer to the threat of ♖h2#` under a diagram: an idea, not the move the
        // diagram's game starts with. A scan's may be a move misread, so it stays for review.
        if number.is_none()
            && !seen.bold
            && !self.ocr
            && let Anchor::Seed(seed) = &self.anchor
            // Nor one that comes after another, which was not read: it is not the first.
            && (seen.follows
                || (!plays_from(seed, san)
                    && !self.spare.iter().any(|s| plays_from(s, san))
                    // The other side's first move, where the side is only assumed: a line, unless it
                    // mates and nothing can follow it.
                    && (san.suffix.contains('#') || !seed.side_assumed || !plays_from(&other_side(seed), san))))
        {
            if self.holds() {
                self.held_text.push(HeldItem::Text(seen.printed.clone()));
            }
            return Some(MoveOutcome::status(MoveStatus::Unchecked));
        }
        match self.start(number, san, loc) {
            Some(true) => None,
            Some(false) => {
                seen.number = None;
                None
            }
            None => Some(MoveOutcome::status(MoveStatus::Unchecked)),
        }
    }

    /// Do what a rule decided ([`Placement`]) to the open game; `Some` when the move is read no
    /// further.
    fn place(&mut self, placement: Placement, seen: &mut MoveSeen, loc: Loc) -> Option<MoveOutcome> {
        let open = self.open.as_mut()?;
        let game = self.games.get_mut(open.game)?;
        match placement {
            Placement::Comment => {
                comment(game, open, &seen.printed);
                self.prose_seen = true;
                return Some(MoveOutcome::status(MoveStatus::Unchecked));
            }
            Placement::Numbered(number) => seen.number = number,
            Placement::Sibling(sibling) => {
                pop_line(game, open);
                open.lines.push(sibling);
            }
            Placement::Weight => open.regular_seen |= !seen.bold,
            Placement::BoldLine(base) => {
                seen.on_bold_line = true;
                if let [line] = open.lines.as_mut_slice() {
                    // Text after variations still comes before this move.
                    *line = Line { pending: std::mem::take(&mut line.pending), after_variations: line.after_variations, ..base };
                }
            }
            Placement::MainTip(tip) | Placement::Back(tip) => {
                if matches!(placement, Placement::Back(_)) && seen.bold {
                    (open.bold_tip, open.strayed) = (Some(tip), false);
                }
                if let [line] = open.lines.as_mut_slice() {
                    *line = Line {
                        cursor: Some(tip),
                        moved: true,
                        pending: std::mem::take(&mut line.pending),
                        after_variations: line.after_variations,
                        ..Line::default()
                    };
                }
            }
            Placement::Reply(after) => {
                if let Some(line) = open.lines.last_mut() {
                    line.cursor = Some(after);
                    line.after = None;
                }
                if game.score.children(Some(after)).is_empty() && !open.replies.contains(&after) {
                    open.replies.push(after);
                }
            }
            Placement::CloseTo(k) => {
                while open.lines.len() > k.saturating_add(1) {
                    pop_line(game, open);
                }
                game.flags.push(GameFlag { page: loc.page, source_rect: loc.rect, flag: ReviewFlag::ImpliedClose { text: seen.printed.clone() } });
            }
        }
        None
    }

    /// The last step of [`Walker::play`]: the move decided and played on the line being read,
    /// or kept as text with why it was not ([`Walker::played`], [`Walker::not_played`]).
    fn play_on_line(&mut self, seen: &MoveSeen, ahead: &[San], far: &[San], loc: Loc) -> MoveOutcome {
        let misreads = self.rules.misread_files && self.ocr;
        let Some(open) = self.open.as_mut() else { return MoveOutcome::status(MoveStatus::Unchecked) };
        let gi = open.game;
        let Some(game) = self.games.get_mut(gi) else { return MoveOutcome::status(MoveStatus::Unchecked) };
        let Some(line) = open.lines.last() else { return MoveOutcome::status(MoveStatus::Unchecked) };
        let at = match decide(&game.score, line, seen.number) {
            Decision::NotReached => return not_played(game, open, seen, loc, MoveStatus::NotReached, None, None),
            Decision::OutOfSequence(expected) => {
                let flag = ReviewFlag::OutOfSequence { text: seen.printed.clone(), expected: expected.text() };
                return not_played(game, open, seen, loc, MoveStatus::OutOfSequence, Some(flag), None);
            }
            Decision::Play(at) => at,
        };
        if let Some(candidates) = self.unsettled.take() {
            let tried = game.score.board_after(at).map(|b| b.to_string());
            let flag = ReviewFlag::AmbiguousMove { text: seen.printed.clone(), candidates };
            return not_played(game, open, seen, loc, MoveStatus::Ambiguous, Some(flag), tried);
        }
        match play_read(&mut game.score, at, seen.san, misreads, ahead, far) {
            Ok((node, reading)) => played(game, open, gi, seen, at, node, reading),
            Err(PlayError::Illegal(near)) => {
                // An idea the text speaks of (`threatens ♘h5-g3`), printed as the book meant it, is no
                // error; one an OCR read may be a move misread, so it stays for review.
                if seen.spoken() && !self.ocr {
                    return not_played(game, open, seen, loc, MoveStatus::Unchecked, None, None);
                }
                let tried = game.score.board_after(at).map(|b| b.to_string());
                let flag = ReviewFlag::IllegalMove { text: seen.printed.clone(), near };
                not_played(game, open, seen, loc, MoveStatus::Illegal, Some(flag), tried)
            }
            Err(PlayError::Ambiguous(candidates)) => {
                let tried = game.score.board_after(at).map(|b| b.to_string());
                let flag = ReviewFlag::AmbiguousMove { text: seen.printed.clone(), candidates };
                not_played(game, open, seen, loc, MoveStatus::Ambiguous, Some(flag), tried)
            }
            Err(PlayError::NoPosition) => not_played(game, open, seen, loc, MoveStatus::NotReached, None, None),
            Err(PlayError::TooLarge) => {
                let first = !open.too_large;
                open.too_large = true;
                not_played(game, open, seen, loc, MoveStatus::NotReached, first.then_some(ReviewFlag::GameTooLarge), None)
            }
        }
    }

    /// An annotation glyph: the last move's, when it was played; else part of the comment.
    pub fn nag(&mut self, code: u16) {
        if self.holds() {
            self.held_text.push(HeldItem::Nag(code));
            return;
        }
        let Some(open) = self.open.as_mut() else { return };
        let Some(game) = self.games.get_mut(open.game) else { return };
        let Some(line) = open.lines.last() else { return };
        if line.last_ok
            && let Some(node) = line.cursor.and_then(|c| game.score.nodes.get_mut(c))
            && (node.nags.contains(&code) || node.nags.len() < MAX_NAGS)
        {
            if !node.nags.contains(&code) {
                node.nags.push(code);
            }
            return;
        }
        let glyph = pdfcraft_chess::nag::shown(code);
        comment(game, open, &glyph);
    }

    /// Prose, punctuation and brackets between moves.
    pub fn text(&mut self, text: &str) {
        if text.chars().any(char::is_alphabetic) {
            self.starts = false;
            let end = text.trim_end();
            self.said = end.ends_with(['.', '!', '?', ')']) && !EXAMPLE_WORDS.iter().any(|w| end.ends_with(w));
        }
        if !text.trim().is_empty() {
            self.cued = after_cue(text);
            self.follows = follows_another(text);
            self.label = match (ending_label(text), starting_label(text)) {
                (Some(label), _) => Some(LineLabel { label: label.to_owned(), apart: false }),
                (None, Some(label)) => Some(LineLabel { label: label.to_owned(), apart: true }),
                (None, None) => None,
            };
        }
        // Words between a diagram and the move that settles it: a "position after" cue names the
        // move that led to the diagram.
        if matches!(self.anchor, Anchor::Seed(_)) && !text.trim().is_empty() {
            self.caption = after_cue(text) || just_played(text);
        }
        // Prose and brackets between a diagram and the move that settles it wait for that move:
        // they are the open game's when it goes on past the diagram, else the first comment of
        // the game that starts from it.
        if self.holds() {
            if !text.trim().is_empty() {
                self.held_text.push(HeldItem::Text(text.to_owned()));
            }
            return;
        }
        let mut start = 0usize;
        // The end of a label in brackets (`(a)`) read whole.
        let mut skip_to = 0usize;
        for (i, ch) in text.char_indices() {
            if self.open.is_none() {
                return;
            }
            if i < skip_to {
                continue;
            }
            let after = i.saturating_add(ch.len_utf8());
            // A smiley is prose: its bracket is no variation's, and its `;` separates nothing.
            if matches!(ch, ':' | ';')
                && let Some(len) = text.get(i..).and_then(|rest| emoticon(text.get(..i).unwrap_or_default(), rest))
            {
                skip_to = i.saturating_add(len);
                continue;
            }
            // A bracket between two small letters is part of a word, not of the notation: an
            // OCR's reading of a broken letter (`m(nre` for `move`, `ourc)d` for `oured`), or a
            // word's optional ending (`move(s)`), read whole. No move ends in a small letter, and
            // print sets a space before a variation's bracket.
            if matches!(ch, '(' | ')' | '[' | ']')
                && text.get(..i).and_then(|t| t.chars().next_back()).is_some_and(char::is_lowercase)
                && let Some(rest) = text.get(after..)
                && rest.chars().next().is_some_and(char::is_lowercase)
            {
                if ch == '('
                    && let Some(end) = optional_ending(rest)
                {
                    skip_to = after.saturating_add(end);
                }
                continue;
            }
            match ch {
                '(' | '[' => {
                    if self.prose_until(text, start, i) {
                        return;
                    }
                    // A label in brackets (`(a)`, `(b)`, `(A)`, `(B2)`) opens no variation.
                    if ch == '('
                        && self.rules.separators
                        && let Some(len) = text.get(after..).and_then(bracketed_label)
                    {
                        skip_to = after.saturating_add(len);
                        if self.prose_until(text, i, skip_to) {
                            return;
                        }
                        self.prose_seen = false;
                        self.mark_separator(Separator::Strong);
                        start = skip_to;
                        continue;
                    }
                    // A result in brackets ends the game as a bare one does (`(1-0)`).
                    if self.rules.results
                        && self.main_level()
                        && let Some((result, len)) = text.get(after..).and_then(bracketed_result)
                    {
                        self.end(result, text.get(after.saturating_add(len)..).unwrap_or_default());
                        return;
                    }
                    // Two brackets together are one a scan's text layer set twice: no variation
                    // starts with another.
                    self.doubled = text.get(after..).is_some_and(|rest| rest.starts_with(ch));
                    if self.doubled {
                        skip_to = after.saturating_add(ch.len_utf8());
                    }
                    self.open_variation(ch == '[');
                    (self.prose_seen, self.ellipsis, self.separator) = (false, false, Separator::None);
                    start = after.max(skip_to);
                }
                ')' | ']' => {
                    if std::mem::take(&mut self.doubled) && text.get(after..).is_some_and(|rest| rest.starts_with(ch)) {
                        skip_to = after.saturating_add(ch.len_utf8());
                    }
                    // A label (`a)`, `b)`) is not a bracket: it separates sibling variations.
                    let label = ch == ')'
                        && self.rules.separators
                        && is_label(text.get(start..i).unwrap_or_default())
                        && text.get(after..).is_some_and(|t| t.trim().is_empty());
                    if label {
                        if self.prose_until(text, start, after) {
                            return;
                        }
                        self.prose_seen = false;
                        self.mark_separator(Separator::Strong);
                    } else {
                        if self.prose_until(text, start, i) {
                            return;
                        }
                        self.close_variation();
                        (self.prose_seen, self.ellipsis, self.separator) = (false, false, Separator::None);
                    }
                    start = after.max(skip_to);
                }
                ';' if self.rules.separators && !self.main_level() => {
                    // The `;` ends the prose before it (`is good;`); standing alone it is no comment.
                    let alone = text.get(start..i).is_some_and(|t| t.trim().is_empty());
                    if self.prose_until(text, start, if alone { i } else { after }) {
                        return;
                    }
                    self.prose_seen = false;
                    self.mark_separator(Separator::Weak);
                    start = after;
                }
                _ => {}
            }
        }
        self.prose_until(text, start, text.len());
    }

    /// Whether the reading is on the game's main level (no variation open).
    fn main_level(&self) -> bool {
        self.open.as_ref().is_some_and(|o| o.lines.len() == 1)
    }

    /// Remember a separator, when the reading is in a variation that has had a move.
    fn mark_separator(&mut self, kind: Separator) {
        if self.open.as_ref().is_some_and(|o| o.lines.len() > 1 && o.lines.last().is_some_and(|l| l.moved || l.skipped > 0)) {
            self.separator = kind;
        }
    }

    /// The prose `text[start..end]`. Returns whether a result in it ended the game; in fragment
    /// mode the text after the result is kept ([`Walker::take_rest`]).
    fn prose_until(&mut self, text: &str, start: usize, end: usize) -> bool {
        match self.prose(text.get(start..end).unwrap_or_default()) {
            Some(off) => {
                if self.fragment {
                    self.rest = Some(text.get(start.saturating_add(off)..).unwrap_or_default().to_owned());
                }
                true
            }
            None => false,
        }
    }

    /// The game ends with `result`; in fragment mode, `rest` is the text after it.
    fn end(&mut self, result: GameResult, rest: &str) {
        if let Some(game) = self.open.as_ref().and_then(|o| self.games.get_mut(o.game)) {
            game.score.result = result;
        }
        self.close_ended();
        self.held_text.clear();
        self.anchor = Anchor::None;
        if self.fragment {
            self.rest = Some(rest.to_owned());
        }
    }

    /// Prose; returns where in it a result that ended the game stops (a byte offset), if one did.
    fn prose(&mut self, text: &str) -> Option<usize> {
        if text.trim().is_empty() {
            return None;
        }
        // Words, not numbers or signs: `64.` before a move is no prose.
        if text.chars().any(char::is_alphabetic) {
            (self.prose_seen, self.ellipsis) = (true, false);
        } else if text.trim_end().ends_with('…') || text.trim_end().ends_with("...") {
            self.ellipsis = true;
        }
        self.prose_word = text.split_whitespace().last().map(|w| w.trim_matches(|c: char| matches!(c, ',' | ';' | ':' | '(')).to_lowercase());
        let extended = self.rules.results;
        let open = self.open.as_mut()?;
        let game = self.games.get_mut(open.game)?;
        if open.lines.len() == 1 {
            let mut before = String::new();
            let mut pos = 0usize;
            for word in text.split_whitespace() {
                // Words are found in order, so each is in the text after the one before.
                let at = text.get(pos..).and_then(|t| t.find(word)).map_or(pos, |k| pos.saturating_add(k));
                pos = at.saturating_add(word.len());
                if let Some(result) = result_word(word, extended) {
                    game.score.result = result;
                    if !self.fragment && cites_players(text.get(pos..).unwrap_or_default()) {
                        open.cited = true;
                        break;
                    }
                    comment(game, open, &before);
                    self.close_ended();
                    self.held_text.clear();
                    self.anchor = Anchor::None;
                    return Some(pos);
                }
                before.push_str(word);
                before.push(' ');
            }
        }
        comment(game, open, text);
        None
    }

    /// A bold move that goes on the bold line by its number, read inside a bracket whose moves are
    /// all in regular type, is the game's: the bracket's end was lost (a scan's stray `(`), and
    /// the bold line would be read as part of the variation from there on.
    fn leave_unclosed(&mut self, seen: &MoveSeen) {
        if !seen.bold || seen.number.is_none() || seen.labelled || seen.captioned || self.fragment {
            return;
        }
        let Some(open) = self.open.as_mut().filter(|o| o.lines.len() > 1 && !o.bold_inside && !o.bold_failed && o.bold_tip.is_some()) else { return };
        let Some(game) = self.games.get_mut(open.game) else { return };
        let base = Line { cursor: open.bold_tip, moved: true, ..Line::default() };
        if !playable(&game.score, &base, seen.number, seen.san) {
            return;
        }
        while open.lines.len() > 1 {
            pop_line(game, open);
        }
        open.overflow = 0;
        if let Some(line) = open.lines.last_mut() {
            (line.cursor, line.moved) = (open.bold_tip, true);
        }
    }

    /// Open a variation, by `[` when `square`.
    fn open_variation(&mut self, square: bool) {
        let Some(open) = self.open.as_mut() else { return };
        if open.lines.len() > MAX_VARIATION_DEPTH {
            open.overflow = open.overflow.saturating_add(1);
            return;
        }
        let Some(game) = self.games.get(open.game) else { return };
        let Some(parent) = open.lines.last() else { return };
        let line = Line { square, ..variation_line(&game.score, parent) };
        open.bold_inside &= open.lines.len() > 1;
        open.lines.push(line);
    }

    fn close_variation(&mut self) {
        let Some(open) = self.open.as_mut() else { return };
        if open.overflow > 0 {
            open.overflow -= 1;
            return;
        }
        // The brackets of an opening quoted end: the text is back in the game it was quoted in.
        let by = Some(open.game);
        if open.quoted && open.lines.len() == 1 && self.parked.last().is_some_and(|p| p.overtaken_by == by) {
            let quote = self.open.take();
            self.open = self.parked.pop();
            for open in self.parked.iter_mut().chain(self.open.as_mut()).filter(|o| o.overtaken_by == by) {
                open.overtaken_by = None;
            }
            if let Some(quote) = quote {
                self.settle(quote);
            }
            return;
        }
        if let Some(game) = self.games.get_mut(open.game) {
            pop_line(game, open);
        }
    }

    /// Close the open game and hand the games over.
    pub fn finish(mut self) -> Done {
        self.close();
        Done { games: self.games, remaps: self.remaps, blocked: self.blocked, numbered: self.numbered, capped: self.capped }
    }
}
