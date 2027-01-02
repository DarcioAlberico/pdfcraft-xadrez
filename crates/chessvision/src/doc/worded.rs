//! Positions a paragraph gives in words: `White: ♔e4, a4, c4, h2; Black: ♔d6, a5, e5, g7`.
//!
//! A book sets a small example without printing its diagram: each side named, a dash or a colon,
//! and its pieces with their squares. The moves after the list start from that position, as they do
//! from a diagram's. The squares themselves are no moves.

use pdfcraft_chess::fen::{Fen, Position};
use pdfcraft_chess::placement::{Color, Piece, PieceKind, Placement};
use pdfcraft_chess::rules::check_position;
use pdfcraft_chess::san::{Lang, San, SanBody, figurine_piece};

use super::Inline;

/// The words for each side, lower case, in the languages books are read in.
const WHITE: [&str; 9] = ["white", "brancas", "blancas", "weiß", "weiss", "blancs", "bianco", "bianchi", "wit"];
const BLACK: [&str; 8] = ["black", "pretas", "negras", "schwarz", "noirs", "nero", "neri", "zwart"];
/// The words for "and" in a list.
const AND: [&str; 6] = ["and", "e", "y", "und", "et", "en"];

/// What the paragraphs' words give.
#[derive(Debug, Default, PartialEq)]
pub(super) struct Worded {
    /// The places in the paragraph of the squares listed, read as moves.
    pub listed: Vec<usize>,
    /// The legal positions, each with the place its text starts at: the one after the list.
    pub positions: Vec<(usize, WordedPosition)>,
}

/// A position given in words.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct WordedPosition {
    pub fen: Fen,
    /// Nothing says who is to move: both sides can be.
    pub side_assumed: bool,
}

/// The list being read.
#[derive(Default)]
struct List {
    side: Option<Color>,
    white: usize,
    black: usize,
    placement: Placement,
    /// Two pieces on one square: misread.
    spoiled: bool,
    places: Vec<usize>,
}

impl List {
    fn put(&mut self, kind: PieceKind, square: pdfcraft_chess::placement::Square) -> bool {
        let Some(color) = self.side else { return false };
        self.spoiled |= self.placement.get(square).is_some();
        self.placement.set(square, Some(Piece::new(color, kind)));
        let count = if color == Color::White { &mut self.white } else { &mut self.black };
        *count = count.saturating_add(1);
        true
    }

    /// The list ends before place `at`: kept when it names pieces of both sides.
    fn close(&mut self, at: usize, out: &mut Worded) {
        let list = std::mem::take(self);
        if list.white == 0 || list.black == 0 {
            return;
        }
        out.listed.extend(list.places);
        if let Some(position) = (!list.spoiled).then(|| position(list.placement)).flatten() {
            out.positions.push((at, position));
        }
    }

    /// A side is named: its pieces follow. One named again starts another list.
    fn name(&mut self, color: Color, at: usize, out: &mut Worded) {
        if (if color == Color::White { self.white } else { self.black }) > 0 {
            self.close(at, out);
        }
        self.side = Some(color);
    }
}

/// The position of `placement`, when it is legal with one side to move at least.
fn position(placement: Placement) -> Option<WordedPosition> {
    let legality = check_position(&placement);
    let (white, black) = (legality.allows(Color::White), legality.allows(Color::Black));
    let side = if white { Color::White } else { Color::Black };
    if !white && !black {
        return None;
    }
    let fen = Fen::parse(&Position { side_to_move: Some(side), ..Position::from_placement(placement) }.fen()).ok()?;
    Some(WordedPosition { fen, side_assumed: white && black })
}

/// The piece and square `san` is, when it is no more than that (`Nb2`, `a2`).
fn piece_at(san: &San) -> Option<(PieceKind, pdfcraft_chess::placement::Square)> {
    match &san.body {
        SanBody::Move { piece, from_file: None, from_rank: None, capture: false, to, promotion: None } if san.suffix.is_empty() => {
            Some((piece.unwrap_or(PieceKind::Pawn), *to))
        }
        _ => None,
    }
}

/// The piece and square a word of the text is: a figurine and its square, a pawn's too (`♙a5`), or a
/// square alone.
fn word_piece(word: &str) -> Option<(PieceKind, pdfcraft_chess::placement::Square)> {
    let kind = word.chars().next().and_then(figurine_piece);
    let square = if kind.is_some() { word.trim_start_matches(|c| figurine_piece(c).is_some()) } else { word };
    let (_, to) = piece_at(&San::read(square, Lang::En).ok()?).filter(|(kind, _)| *kind == PieceKind::Pawn)?;
    Some((kind.unwrap_or(PieceKind::Pawn), to))
}

/// Read the positions the words of `inlines` give ([`Worded`]).
pub(super) fn worded(inlines: &[Inline]) -> Worded {
    let mut out = Worded::default();
    let mut list = List::default();
    for (k, inline) in inlines.iter().enumerate() {
        match inline {
            Inline::Move(m) => {
                let piece = if m.number.is_none() { San::read(m.read_san(), Lang::En).ok().and_then(|san| piece_at(&san)) } else { None };
                if piece.is_some_and(|(kind, square)| list.put(kind, square)) {
                    list.places.push(k);
                } else {
                    list.close(k, &mut out);
                }
            }
            Inline::Text { text, .. } => read_text(text, k, &mut list, &mut out),
            _ => list.close(k, &mut out),
        }
    }
    list.close(inlines.len(), &mut out);
    out
}

/// Read the words of the text at place `k`.
fn read_text(text: &str, k: usize, list: &mut List, out: &mut Worded) {
    let sign = |c: char| c.is_whitespace() || matches!(c, ',' | ';' | ':' | '.' | '-' | '\u{2013}' | '\u{2014}');
    let mut rest = text.trim_start_matches(sign);
    while !rest.is_empty() {
        let end = rest.find(sign).unwrap_or(rest.len());
        let (word, after) = rest.split_at(end);
        let lower = word.to_lowercase();
        // A side is named before a dash or a colon: `as pretas jogam` tells of it.
        let named = after.trim_start().starts_with([':', '-', '\u{2013}', '\u{2014}']);
        if named && WHITE.contains(&lower.as_str()) {
            list.name(Color::White, k, out);
        } else if named && BLACK.contains(&lower.as_str()) {
            list.name(Color::Black, k, out);
        } else if !AND.contains(&lower.as_str()) && !word_piece(word).is_some_and(|(kind, square)| list.put(kind, square)) {
            list.close(k, out);
        }
        rest = after.trim_start_matches(sign);
    }
}
