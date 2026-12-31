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
//!   is of another position of the game, not of the same diagram ([`moved`]).
//! - **Which is kept.** The board that plays the most moves, at least [`MIN_GAIN`] more than the
//!   reading does; among equals the one that changes the fewest squares. When that leaves two,
//!   none is kept: the moves do not say.
//!
//! No piece is guessed: a square changed freely until the moves can be played was tried on 40
//! books, and was as often wrong as right.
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

use super::build::{implied_number, run_after};
use super::games::{Loc, Seed, Walker};
use super::{Block, ChessPage, DiagramAt, DiagramBlock, DiagramSource, Inline, MoveNumber, MoveStatus, SquareChange, WalkRules};

/// How many more moves another reading of the diagram must play than this one does to be kept.
const MIN_GAIN: usize = 2;
/// The most moves after a diagram tried on a board.
const MAX_MOVES: usize = 60;
/// The most squares in which two readings of one diagram differ.
const MAX_APART: usize = 6;
/// The most moves played for a document, all its diagrams together.
const MAX_PLAYED: usize = 400_000;
/// The most boards tried for one diagram.
const MAX_BOARDS: usize = 512;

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
            if read.stopped.is_none() || !trial.any_move() {
                continue;
            }
            let readings = readings.get_or_insert_with(|| all_readings(pages));
            if let Some(found) = trial.search(&position, read, readings) {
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
    fn any_move(&self) -> bool {
        self.events.iter().filter(|e| matches!(e, Event::Move { .. })).count() >= MIN_GAIN
    }

    /// Play the moves from `position`. `past`: give up at a move stopped there or before.
    fn play(&mut self, position: &Position, past: Option<usize>) -> Played {
        let reading = self.diagram.reading.as_ref();
        let legal = check_position(&position.placement).allows(position.side_to_move.unwrap_or(Color::White));
        let mut walker = Walker::with_rules(self.rules);
        walker.read_by_ocr(self.page.ocr);
        walker.diagram(Seed {
            page: self.page.index,
            diagram: self.diagram.number,
            puzzle: None,
            side_assumed: reading.is_some_and(|r| r.side_assumed()),
            fen: legal.then(|| Fen::from(position.clone())),
            accepted: false,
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
                    if past.is_some_and(|past| out.stopped.is_some_and(|s| s <= past)) {
                        return out;
                    }
                    at = at.saturating_add(1);
                }
            }
        }
        out
    }

    /// The board among those the other `readings` give that plays the most moves, from the one read,
    /// which did as `read` says; `None` when none plays enough more or two are as good.
    fn search(&mut self, position: &Position, read: Played, readings: &[Placement]) -> Option<Mended> {
        let mut best: Option<(usize, Reverse<usize>, Position)> = None;
        let mut tied = false;
        for placement in read_again(&position.placement, readings) {
            if *self.left == 0 {
                return None;
            }
            if matches!(check_position(&placement), Legality::Illegal(_)) {
                continue;
            }
            let board = Position { placement, castling: position.castling.fitted(&placement), ..position.clone() };
            let valid = self.play(&board, read.stopped).valid;
            if valid < read.valid.saturating_add(MIN_GAIN) {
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

/// The boards other readings of the same diagram give: `read` with some or all of the squares in
/// which each differs taken from it, at most [`MAX_APART`] of them.
fn read_again(read: &Placement, readings: &[Placement]) -> Vec<Placement> {
    let mut out: Vec<Placement> = Vec::new();
    for other in readings {
        let squares = apart(read, other);
        if squares.is_empty() || squares.len() > MAX_APART || moved(read, other, &squares) {
            continue;
        }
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

/// Whether a piece of `a` stands on a square empty there in `b`, and left its own: a move was
/// played, and `b` is a later or earlier position of the game, not another reading of `a`.
fn moved(a: &Placement, b: &Placement, squares: &[Square]) -> bool {
    let came = |p: &Placement, q: &Placement| {
        squares.iter().filter(|&&s| p.get(s).is_none()).filter_map(|&s| q.get(s)).any(|piece| squares.iter().any(|&s| p.get(s) == Some(piece)))
    };
    came(a, b) || came(b, a)
}
