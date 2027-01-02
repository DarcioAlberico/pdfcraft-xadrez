//! A diagram read with a piece wrong, told by the moves printed after it.
//!
//! A reading that did not pass the gate still starts the game after it, and one wrong piece (a
//! queen read as a king) stops that game at its first move: everything the book plays from the
//! diagram is lost. Books print an exercise again with its solution, and the two readings of one
//! diagram seldom fail alike: where they differ, the moves say which is right ([`from_moves`]).
//!
//! - **Which diagrams.** Those whose reading was not accepted and whose moves stop. An accepted
//!   reading, one a person set and one the book's PGN confirmed are never touched.
//! - **Which boards.** The reading with some or all of the squares in which another of the
//!   document differs taken from it, at most [`MAX_APART`]. A reading in which a piece only moved
//!   is of another position of the game, not of the same diagram ([`moved`]). When none of them is
//!   kept, one of the squares in which they differ, or that the reading itself was not sure of,
//!   with any other piece on it, or none ([`doubted`]): both readings may be wrong there (a queen
//!   read as a bishop once and as a rook once). Such a board must play three moves in four.
//! - **Which is kept.** The board that plays the most moves, at least [`MIN_GAIN`] more than the
//!   reading does; among equals the one that changes the fewest squares. When that leaves two,
//!   none is kept: the moves do not say.
//!
//! No piece is guessed on a square no reading doubts: squares changed freely until the moves
//! can be played were tried on 40 books, and were as often wrong as right. One piece changed on any
//! square, kept only when it alone lets every move be played, was right in 99 of 100 diagrams
//! spoiled for the trial, and found nothing in 70 documents.
//!
//! The reading stays as read: the board found is written beside it
//! ([`ReviewFlag::BoardFromMoves`]), the game starts from it untrusted, as from any reading that
//! did not pass the gate, and the review lists the squares.

use std::cmp::{Ordering, Reverse};
use std::collections::BTreeMap;

use pdfcraft_chess::fen::{Fen, Position};
use pdfcraft_chess::placement::{Color, Piece, Placement, Square};
use pdfcraft_chess::rules::{Legality, check_position};
use pdfcraft_chess::san::{Lang, San};

use super::build::{implied_number, old_ocr, run_after};
use super::games::{Loc, Seed, Walker};
use super::{Block, ChessPage, DiagramAt, DiagramBlock, DiagramSource, Inline, MoveNumber, MoveStatus, ReviewFlag, SquareChange, WalkRules};

/// How many more moves another reading of the diagram must play than this one does to be kept.
const MIN_GAIN: usize = 2;
/// The same for a board with a piece that no reading gives.
const MIN_GAIN_DOUBTED: usize = 6;
/// The most moves after a diagram tried on a board.
const MAX_MOVES: usize = 60;
/// The most squares in which two readings of one diagram differ.
const MAX_APART: usize = 6;
/// The most moves played for a document, all its diagrams together.
const MAX_PLAYED: usize = 400_000;
/// The most boards tried for one diagram.
const MAX_BOARDS: usize = 512;
/// The most boards with a piece no reading gives tried for one diagram.
const MAX_DOUBTED: usize = 2048;

/// What the text after a diagram gives the walker.
enum Event<'a> {
    Text(&'a str),
    Nag(u16),
    Move { number: Option<MoveNumber>, san: San, text: &'a str, bold: bool, ahead: Vec<San>, implied: Option<MoveNumber> },
}

/// The board a diagram's moves can be played on, and the squares that differ from its reading.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Mended {
    pub fen: String,
    pub changes: Vec<SquareChange>,
}

/// The boards the moves after `pages`' diagrams tell, by diagram (see the module documentation).
pub(super) fn from_moves(pages: &[ChessPage], rules: WalkRules) -> BTreeMap<DiagramAt, Mended> {
    let mut out = BTreeMap::new();
    let mut left = MAX_PLAYED;
    let mut readings: Option<Vec<Placement>> = None;
    for (p, page) in pages.iter().enumerate() {
        for (b, block) in page.blocks.iter().enumerate() {
            let Block::Diagram(d) = block else { continue };
            let Some(position) = unsure(d) else { continue };
            let events = events_after(pages, p, b);
            let mut trial = Trial { page, diagram: d, events: &events, rules, left: &mut left };
            let read = trial.play(&position, None);
            if read.stopped.is_none() || trial.moves() < MIN_GAIN {
                continue;
            }
            let readings = readings.get_or_insert_with(|| all_readings(pages));
            let found = trial.search(&position, read, read_again(&position.placement, readings), MIN_GAIN).or_else(|| {
                // A piece no reading gives is told by nearly all the moves, not by a few more.
                let most = trial.moves().saturating_mul(3).div_ceil(4).saturating_sub(read.valid);
                let boards = doubted(&position.placement, readings, &unsure_squares(d));
                trial.search(&position, read, boards, MIN_GAIN_DOUBTED.max(most))
            });
            if let Some(found) = found {
                out.insert(DiagramAt::on(page.index, d.number), found);
            }
        }
    }
    out
}

/// The position read from `d` when it may be mended: read, not accepted, and not a person's or the
/// book's PGN's.
fn unsure(d: &DiagramBlock) -> Option<Position> {
    let reading = d.reading.as_ref().filter(|r| !r.accepted)?;
    if d.source == DiagramSource::User || d.confirmed().is_some() {
        return None;
    }
    Some(Fen::parse(&reading.fen).ok()?.position().clone())
}

/// The pieces of every diagram read.
fn all_readings(pages: &[ChessPage]) -> Vec<Placement> {
    let diagrams = pages.iter().flat_map(|p| &p.blocks).filter_map(|b| if let Block::Diagram(d) = b { d.reading.as_ref() } else { None });
    diagrams.filter_map(|r| Fen::parse(&r.fen).ok()).map(|f| *f.placement()).collect()
}

/// The text after block `block` of page `page`, up to the next diagram or heading, onto the page
/// after when it runs to the page's end.
fn events_after(pages: &[ChessPage], page: usize, block: usize) -> Vec<Event<'_>> {
    let mut out = Vec::new();
    let mut moves = 0usize;
    let index = pages.get(page).map(|p| p.index);
    let here = pages.get(page).into_iter().flat_map(|p| p.blocks.iter().skip(block.saturating_add(1)));
    let next = pages.get(page.saturating_add(1)).filter(|n| index.and_then(|i| i.checked_add(1)) == Some(n.index));
    for b in here.chain(next.into_iter().flat_map(|p| p.blocks.iter())) {
        if b.role().is_some_and(|r| !r.is_content()) {
            continue;
        }
        let Block::Paragraph { inlines, .. } = b else { break };
        for (k, inline) in inlines.iter().enumerate() {
            match inline {
                Inline::Text { text, .. } | Inline::Link { text, .. } => out.push(Event::Text(text)),
                Inline::Nag { code, .. } => out.push(Event::Nag(*code)),
                Inline::Move(m) => {
                    let Ok(san) = San::read(m.read_san(), Lang::En) else { continue };
                    out.push(Event::Move {
                        number: m.number,
                        san,
                        text: &m.text,
                        bold: m.bold,
                        ahead: run_after(inlines, k),
                        implied: implied_number(inlines, k),
                    });
                    moves = moves.saturating_add(1);
                    if moves >= MAX_MOVES {
                        return out;
                    }
                }
            }
        }
    }
    out
}

/// What became of the moves on a board: how many were played, and which one stopped first.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Played {
    valid: usize,
    stopped: Option<usize>,
}

struct Trial<'a> {
    page: &'a ChessPage,
    diagram: &'a DiagramBlock,
    events: &'a [Event<'a>],
    rules: WalkRules,
    left: &'a mut usize,
}

impl Trial<'_> {
    fn moves(&self) -> usize {
        self.events.iter().filter(|e| matches!(e, Event::Move { .. })).count()
    }

    /// Play the moves from `position`. `past`: give up at a move stopped before it.
    fn play(&mut self, position: &Position, past: Option<usize>) -> Played {
        let reading = self.diagram.reading.as_ref();
        let legal = check_position(&position.placement).allows(position.side_to_move.unwrap_or(Color::White));
        let mut walker = Walker::with_rules(self.rules);
        walker.read_by_ocr(self.page.ocr || old_ocr(&self.page.blocks));
        walker.diagram(Seed {
            page: self.page.index,
            diagram: self.diagram.number,
            puzzle: None,
            side_assumed: reading.is_some_and(|r| r.side_assumed()),
            fen: legal.then(|| Fen::from(position.clone())),
            accepted: false,
            worded: false,
        });
        let mut out = Played::default();
        let mut at = 0usize;
        for event in self.events {
            match event {
                Event::Text(text) => walker.text(text),
                Event::Nag(code) => walker.nag(*code),
                Event::Move { number, san, text, bold, ahead, implied } => {
                    if number.is_some() {
                        walker.look_ahead(ahead.clone(), *implied);
                    }
                    *self.left = self.left.saturating_sub(1);
                    let status = walker.play(*number, san, text, *bold, Loc { page: self.page.index, rect: None }).status;
                    match status {
                        MoveStatus::Valid | MoveStatus::Caption => out.valid = out.valid.saturating_add(1),
                        MoveStatus::Unchecked if number.is_none() => {}
                        _ if out.stopped.is_none() => out.stopped = Some(at),
                        _ => {}
                    }
                    if past.is_some_and(|past| out.stopped.is_some_and(|s| s < past)) {
                        return out;
                    }
                    at = at.saturating_add(1);
                }
            }
        }
        out
    }

    /// The board among `boards` that plays the most moves, from the one read, which did as `read`
    /// says; `None` when none plays at least `gain` more or two are as good.
    fn search(&mut self, position: &Position, read: Played, boards: Vec<Placement>, gain: usize) -> Option<Mended> {
        let mut best: Option<(usize, Reverse<usize>, Position)> = None;
        let mut tied = false;
        for placement in boards {
            if *self.left == 0 {
                return None;
            }
            if matches!(check_position(&placement), Legality::Illegal(_)) {
                continue;
            }
            let board = Position { placement, castling: position.castling.fitted(&placement), ..position.clone() };
            let valid = self.play(&board, read.stopped).valid;
            if valid < read.valid.saturating_add(gain) {
                continue;
            }
            let few = Reverse(apart(&position.placement, &placement).len());
            match best.as_ref().map(|(v, f, _)| (valid, few).cmp(&(*v, *f))) {
                Some(Ordering::Less) => {}
                Some(Ordering::Equal) => tied = true,
                Some(Ordering::Greater) | None => {
                    best = Some((valid, few, board));
                    tied = false;
                }
            }
        }
        let (_, _, board) = best.filter(|_| !tied)?;
        Some(Mended { fen: board.fen(), changes: changes(&position.placement, &board.placement) })
    }
}

/// The squares in which `b` differs from `a`.
fn apart(a: &Placement, b: &Placement) -> Vec<Square> {
    (0..64).filter_map(Square::from_index).filter(|&s| a.get(s) != b.get(s)).collect()
}

fn changes(from: &Placement, to: &Placement) -> Vec<SquareChange> {
    let letter = |p: &Placement, s: Square| p.get(s).map(Piece::fen_char);
    apart(from, to).into_iter().map(|s| SquareChange { square: s.to_string(), from: letter(from, s), to: letter(to, s) }).collect()
}

/// The squares of `d` the model was not sure of, with its second reading of each.
fn unsure_squares(d: &DiagramBlock) -> Vec<(Square, Option<Piece>)> {
    let squares = d.review.iter().filter_map(|f| if let ReviewFlag::UncertainSquares { squares } = f { Some(squares) } else { None });
    squares.flatten().filter_map(|u| Some((Square::parse(&u.square)?, u.alternative.and_then(Piece::from_fen_char)))).collect()
}

/// The other readings of the diagram read as `read`, and the squares in which each differs.
fn same_diagram<'a>(read: &'a Placement, readings: &'a [Placement]) -> impl Iterator<Item = (&'a Placement, Vec<Square>)> {
    readings
        .iter()
        .map(|other| (other, apart(read, other)))
        .filter(|(other, squares)| !squares.is_empty() && squares.len() <= MAX_APART && !moved(read, other, squares))
}

/// The boards with a piece no reading gives: `read`, and each board its other readings give
/// ([`read_again`]), with any piece but a pawn, or none, on one of the squares in which the readings differ.
/// `unsure` are the squares the reading itself was not sure of, each with its second reading.
fn doubted(read: &Placement, readings: &[Placement], unsure: &[(Square, Option<Piece>)]) -> Vec<Placement> {
    let differ = same_diagram(read, readings).flat_map(|(_, squares)| squares);
    let mut squares: Vec<Square> = differ.chain(unsure.iter().map(|(square, _)| *square)).collect();
    squares.sort_unstable();
    squares.dedup();
    let given: Vec<Placement> = std::iter::once(*read).chain(read_again(read, readings)).collect();
    let mut out: Vec<Placement> = Vec::new();
    for base in &given {
        for &square in &squares {
            let second = unsure.iter().filter(|(s, _)| *s == square).map(|(_, piece)| *piece);
            for piece in "KQRBNkqrbn".chars().map(Piece::from_fen_char).chain(second).chain([None]) {
                let mut board = *base;
                board.set(square, piece);
                if out.len() >= MAX_DOUBTED {
                    return out;
                }
                if !given.contains(&board) && !out.contains(&board) {
                    out.push(board);
                }
            }
        }
    }
    out
}

/// The boards other readings of the same diagram give: `read` with some or all of the squares in
/// which each differs taken from it, at most [`MAX_APART`] of them.
fn read_again(read: &Placement, readings: &[Placement]) -> Vec<Placement> {
    let mut out: Vec<Placement> = Vec::new();
    for (other, squares) in same_diagram(read, readings) {
        for mask in 1u32..(1u32 << squares.len()) {
            let mut board = *read;
            for (_, &square) in squares.iter().enumerate().filter(|(k, _)| mask & (1u32 << k) != 0) {
                board.set(square, other.get(square));
            }
            if out.len() >= MAX_BOARDS {
                return out;
            }
            if !out.contains(&board) {
                out.push(board);
            }
        }
    }
    out
}

/// Whether a piece of `a` stands on a square empty there in `b`, and left its own empty: a move
/// was played, and `b` is a later or earlier position of the game, not another reading of `a`.
/// Where the square it left holds another piece (a king lost, and the queen read as one: `e8`
/// empty and a king on d8 for the king on e8 and the queen on d8), no move did that.
fn moved(a: &Placement, b: &Placement, squares: &[Square]) -> bool {
    let came = |p: &Placement, q: &Placement| {
        let left = |piece: Piece| squares.iter().any(|&s| p.get(s) == Some(piece) && q.get(s).is_none());
        squares.iter().filter(|&&s| p.get(s).is_none()).filter_map(|&s| q.get(s)).any(left)
    };
    came(a, b) || came(b, a)
}
