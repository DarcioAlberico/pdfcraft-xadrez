//! Steps 2 to 4: publisher symbols, words and runs.
//!
//! A line arrives as cells (characters with boxes) split into words at the word gaps. Each word
//! is normalized ([`normalize_symbols`]), counted for the language ([`tally_word`]) and cut into
//! tokens ([`tokenize`]); [`assemble`] then turns a line's tokens into [`ChessSpan`]s, keeping
//! track of whose move it is so side-dependent annotations get the right code.

use std::ops::Range;
use std::sync::OnceLock;

use pdfcraft_chess::nag::{self, NAGS, Nag};
use pdfcraft_chess::placement::PieceKind;
use pdfcraft_chess::san::{Lang, MAX_SAN_LEN, San, SanBody, figurine_piece};

use super::glyph::Cell;
use super::lang::LangTally;
use super::{ChessLine, ChessRun, ChessSpan};
use crate::coords::ViewRect;

/// Words longer than this are prose (or noise) and are not parsed.
const MAX_WORD_CHARS: usize = 64;
/// Longest publisher alias, in characters (`+/=`, `=/∞`).
const MAX_ALIAS_CHARS: usize = 4;
/// Annotation characters allowed after a move: `+!?`, `#⩲`, `!!N`.
const MAX_TAIL_CHARS: usize = 8;
/// Digits of a move number: games end long before move 1000.
const MAX_NUMBER_DIGITS: usize = 3;

/// Punctuation that wraps a word without being part of it.
const LEADING: &[char] = &['(', '[', '{', '"', '\'', '«', '“', '‘'];
/// Closing punctuation, and footnote marks: a `¹` glued after a move is a footnote, which
/// `normalize_publisher_symbols` leaves alone there (`²` and `³` are always evaluations).
const TRAILING: &[char] = &[')', ']', '}', ',', ';', ':', '"', '\'', '»', '”', '’', '¹', '⁴', '⁵', '⁶', '⁷', '⁸', '⁹', '⁰'];

fn union(rects: impl IntoIterator<Item = [f32; 4]>) -> Option<[f32; 4]> {
    rects.into_iter().fold(None, |acc, r| {
        Some(match acc {
            None => r,
            Some(a) => [a[0].min(r[0]), a[1].min(r[1]), a[2].max(r[2]), a[3].max(r[3])],
        })
    })
}

fn rect_of(cells: &[Cell]) -> Option<[f32; 4]> {
    union(cells.iter().map(|c| c.rect))
}

/// Whether most of the cells are set in a bold font.
fn bold_of(cells: &[Cell]) -> bool {
    let bold = cells.iter().filter(|c| c.bold).count();
    bold.saturating_mul(2) > cells.len()
}

fn view(rect: [f32; 4]) -> ViewRect {
    ViewRect::new(rect[0], rect[1], rect[2], rect[3])
}

/// Split a line into words at its word gaps.
pub(crate) fn words(line: &[Cell]) -> impl Iterator<Item = &[Cell]> {
    line.split(|c| c.ch.is_whitespace()).filter(|w| !w.is_empty())
}

fn normalized(chars: &[char]) -> Vec<char> {
    let s: String = chars.iter().collect();
    nag::normalize_publisher_symbols(&s).0.chars().collect()
}

/// Step 2: `normalize_publisher_symbols` on a word, keeping each character's box. An alias of
/// several characters (`+/=`) becomes one glyph with the union of their boxes. The word is
/// still the raw extracted text (figurines aside): nothing else has normalized it.
///
/// Words longer than [`MAX_WORD_CHARS`] are prose or noise and come back as they are: aligning
/// the aliases re-normalizes the rest of the word at each one, which is quadratic in its length.
pub(crate) fn normalize_symbols(word: &[Cell]) -> Vec<Cell> {
    if word.len() > MAX_WORD_CHARS || row_of_signs(word.iter().map(|c| c.ch)) {
        return word.to_vec();
    }
    let src: Vec<char> = word.iter().map(|c| c.ch).collect();
    let out = normalized(&src);
    if out == src {
        return word.to_vec();
    }
    // The normalizer replaces aliases left to right and copies everything else, so a character
    // that differs from the source starts an alias; its length is the one after which the rest
    // of the source normalizes to the rest of the output.
    let mut cells = Vec::with_capacity(out.len());
    let (mut i, mut j) = (0, 0);
    while let (Some(s), Some(o)) = (src.get(i), out.get(j)) {
        if s == o {
            if let Some(cell) = word.get(i) {
                cells.push(*cell);
            }
            i += 1;
        } else {
            let rest_out = out.get(j + 1..).unwrap_or(&[]);
            let Some(k) = (1..=MAX_ALIAS_CHARS).find(|k| src.get(i + k..).is_some_and(|rest| normalized(rest) == rest_out)) else { break };
            let alias = word.get(i..i + k).unwrap_or(&[]);
            let rect = rect_of(alias).unwrap_or([0.0; 4]);
            cells.push(Cell { bold: bold_of(alias), ..Cell::new(*o, rect) });
            i += k;
        }
        j += 1;
    }
    if i == src.len() && j == out.len() {
        return cells;
    }
    // Not aligned (cannot happen with the normalizer as written): every character gets the
    // word's box.
    let (rect, bold) = (rect_of(word).unwrap_or([0.0; 4]), bold_of(word));
    out.into_iter().map(|c| Cell { bold, ..Cell::new(c, rect) }).collect()
}

/// A word with the sign of a capture an OCR read as a capital letter set small (`KXf7`, `QXh8`,
/// `eXd5`): an `X` between a piece, a file or a rank and a square.
pub(crate) fn small_captures(mut word: Vec<Cell>) -> Vec<Cell> {
    let at = word.windows(4).position(|w| {
        matches!(w, [from, sign, file, rank]
            if sign.ch == 'X' && matches!(file.ch, 'a'..='h') && matches!(rank.ch, '1'..='8')
                && (from.ch.is_ascii_uppercase() || matches!(from.ch, 'a'..='h' | '1'..='8') || figurine_piece(from.ch).is_some()))
    });
    if let Some(sign) = at.and_then(|k| word.get_mut(k.saturating_add(1))) {
        sign.ch = 'x';
    }
    word
}

/// Whether a word is a row of three or more `=`, `-` or `*` (`=====`, `---`, `* * *` cut into
/// words aside): a rule or a break set in text, which is prose, not assessments (`=====` was read
/// as `$144 $144 $10`; plan A9-L7, A2-12).
fn row_of_signs(chars: impl Iterator<Item = char>) -> bool {
    let mut n = 0usize;
    for c in chars {
        if !matches!(c, '=' | '-' | '*') {
            return false;
        }
        n = n.saturating_add(1);
    }
    n >= 3
}

/// One annotation symbol after a move, or a check mark.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mark {
    Check(char),
    Nag(&'static str),
}

/// The canonical annotation glyphs, longest first. `standalone`: only those that can stand alone
/// in text (not the novelty `N`, not `RR`). Aliases are not here: [`normalize_symbols`] has
/// already turned them into these glyphs, and is the one place that does.
fn symbols(standalone: bool) -> &'static [&'static str] {
    static AFTER_MOVE: OnceLock<Vec<&'static str>> = OnceLock::new();
    static STANDALONE: OnceLock<Vec<&'static str>> = OnceLock::new();
    let build = || {
        // Signs only (`read_glyph`): an assessment without one is never looked for.
        let mut v: Vec<&'static str> =
            NAGS.iter().filter(|n| n.safe_glyph || (n.suffix_only && !standalone)).filter_map(Nag::read_glyph).filter(|g| !g.is_empty()).collect();
        v.sort_by_key(|s| std::cmp::Reverse(s.chars().count()));
        v
    };
    if standalone { STANDALONE.get_or_init(build) } else { AFTER_MOVE.get_or_init(build) }
}

/// Read `chars` as annotation marks only, each with the characters it covers. After a move
/// (`standalone == false`) check and mate marks are allowed too. `None` if anything else is
/// there.
fn split_marks(chars: &[char], standalone: bool) -> Option<Vec<(Mark, Range<usize>)>> {
    let symbols = symbols(standalone);
    let s: String = chars.iter().collect();
    let mut out = Vec::new();
    let (mut byte, mut at) = (0, 0);
    while let Some(rest) = s.get(byte..).filter(|r| !r.is_empty()) {
        if let Some(sym) = symbols.iter().find(|sym| rest.starts_with(**sym)) {
            let n = sym.chars().count();
            out.push((Mark::Nag(sym), at..at + n));
            byte += sym.len();
            at += n;
        } else {
            match rest.chars().next() {
                // After a move only: `†` (and the crosses OCR reads it as) is check, `‡` mate.
                // In prose a dagger is a footnote or a date of death.
                Some(c @ ('+' | '#' | '†' | '✝' | '✞' | '‡')) if !standalone => {
                    out.push((Mark::Check(if c == '‡' || c == '#' { '#' } else { '+' }), at..at + 1));
                    byte += c.len_utf8();
                    at += 1;
                }
                _ => return None,
            }
        }
    }
    Some(out)
}

/// A move read from the start of a word.
struct MoveParse {
    san: San,
    /// Characters of the move proper (before its marks).
    head: usize,
    marks: Vec<(Mark, Range<usize>)>,
}

/// Whether a lexically valid SAN is shaped like a move a book prints: pawn captures name their
/// file (`xf6` is not a move), pawns promote exactly on the last rank, pieces never promote.
fn plausible(san: &San) -> bool {
    match san.body {
        SanBody::Castle(_) => true,
        SanBody::Null => false,
        SanBody::Move { piece: Some(_), promotion, .. } => promotion.is_none(),
        // Long algebraic (`e2-e4`, `d7:c6`): a pawn's step from its full from-square.
        SanBody::Move { piece: None, from_file: Some(ff), from_rank: Some(fr), capture, to, promotion } => {
            let last_rank = to.rank() == 0 || to.rank() == 7;
            let df = i16::from(ff).abs_diff(i16::from(to.file()));
            let dr = i16::from(fr).abs_diff(i16::from(to.rank()));
            let step = if capture { df == 1 && dr == 1 } else { df == 0 && (dr == 1 || (dr == 2 && (fr == 1 || fr == 6))) };
            step && promotion.is_some() == last_rank
        }
        SanBody::Move { piece: None, from_file, from_rank, capture, to, promotion } => {
            let last_rank = to.rank() == 0 || to.rank() == 7;
            from_rank.is_none() && capture == from_file.is_some() && promotion.is_some() == last_rank
        }
    }
}

/// Read `chars` (a whole word core) as a move followed by annotation marks. A piece's move to a
/// square whose rank an old OCR layer set as an `S` (`RgS`, `NxdS+`) is read with a 5; its text
/// keeps the `S`, and the walker settles it as a 5 or an 8 by the position
/// ([`unsettled_rank`]).
fn parse_move(chars: &[char], lang: Lang) -> Option<MoveParse> {
    if let Some(at) = unsettled_rank(chars) {
        let five: Vec<char> = chars.iter().enumerate().map(|(i, c)| if i == at { '5' } else { *c }).collect();
        return parse_printed(&five, lang).filter(|m| m.head == at.saturating_add(1) && is_piece_move(m));
    }
    parse_printed(chars, lang)
}

/// Where a word has an `S` for the rank of the square it goes to: after a file, with nothing but
/// marks after it.
pub(crate) fn unsettled_rank(chars: &[char]) -> Option<usize> {
    let at = chars.iter().position(|c| *c == 'S').filter(|at| *at >= 2)?;
    let file = chars.get(at.checked_sub(1)?).is_some_and(|c| ('a'..='h').contains(c));
    let ends = chars.get(at.checked_add(1)?..)?.iter().all(|c| !c.is_alphanumeric());
    (file && ends).then_some(at)
}

/// Read `chars` as a move followed by annotation marks, as printed.
fn parse_printed(chars: &[char], lang: Lang) -> Option<MoveParse> {
    if chars.len() < 2 || chars.len() > MAX_SAN_LEN + MAX_TAIL_CHARS {
        return None;
    }
    // The longest move first, so `e8Q` is a promotion and `Nf4N` falls back to `Nf4` + novelty.
    for head in (2..=chars.len().min(MAX_SAN_LEN)).rev() {
        let (Some(body), Some(tail)) = (chars.get(..head), chars.get(head..)) else { continue };
        if tail.len() > MAX_TAIL_CHARS || body.last().is_some_and(|c| matches!(c, '+' | '#' | '!' | '?')) {
            continue;
        }
        let Some(marks) = split_marks(tail, false) else { continue };
        let Ok(mut san) = San::read(&body.iter().collect::<String>(), lang) else { continue };
        if !san.suffix.is_empty() || !plausible(&san) {
            continue;
        }
        let checks: String = marks.iter().filter_map(|(m, _)| if let Mark::Check(c) = m { Some(*c) } else { None }).collect();
        san.suffix = if checks == "++" { "#".to_owned() } else { checks };
        return Some(MoveParse { san, head, marks });
    }
    None
}

/// Whether a word, numbered or not, reads as a move in `lang`.
fn reads_as_move(cells: &[Cell], lang: Lang) -> bool {
    let chars: Vec<char> = cells.iter().map(|c| c.ch).collect();
    let p = parts(&chars);
    chars.get(p.core).and_then(|core| parse_move(core, lang)).is_some()
}

/// A word that reads as a move once the stray marks inside its squares are dropped: a full stop
/// or comma between a file and a rank (`bxc.3`, `♔b,6`, `13.e,6`), where a scan's speck or a book
/// set from an old OCR put one. SAN never has one there. The word without the mark is read as any
/// other: a bare square in prose (`Appendix b.6`) is no move, as `b6` there is none. A word that
/// already reads as a move is left alone.
fn without_square_marks(cells: &[Cell], lang: Lang) -> Option<Vec<Cell>> {
    let stray = |i: usize| {
        let at = |k: usize| cells.get(k).map(|c| c.ch);
        i > 0
            && at(i).is_some_and(|c| c == '.' || c == ',')
            && at(i - 1).is_some_and(|c| ('a'..='h').contains(&c))
            && at(i + 1).is_some_and(|c| ('1'..='8').contains(&c))
    };
    if !(0..cells.len()).any(stray) || reads_as_move(cells, lang) {
        return None;
    }
    let kept: Vec<Cell> = cells.iter().enumerate().filter(|(i, _)| !stray(*i)).map(|(_, c)| *c).collect();
    reads_as_move(&kept, lang).then_some(kept)
}

/// A word an old OCR layer misread where a digit belongs, read again: `l` for a 1 after a file
/// (`Rfl`, `Qxel`) or for the rank a piece leaves (`Rlxd2`), as `I` is (`RcI`), `B` for an 8 (`30...KfB`), and `S` for a 5 or an 8 after one (`dxcS`, `fxeS`: a pawn reaches the last
/// rank only promoting, so it is a 5; `e8=Q` keeps its 8). SAN never has a letter there. Either
/// is read only where the word is notation whatever its last letter: it has a capture, or a move
/// number or a split number's full stop before it (`27.Rfl`, `.Kbl`), a check after it (`Nfl+`), or
/// is a piece and a square no word is spelled as ([`is_no_word`]: `Rdl`); `Tal`, `Dahl` and `del`
/// stay words, and so does a lone `bS`, which may be the square of a piece set apart (`R bS`).
/// An `S` is read here only when one digit alone makes a move of the word: a piece's `RxbS` could
/// be on either rank and keeps its `S`, which the position settles ([`parse_move`]). A word that
/// already reads as a move is left alone.
fn misread_digits(cells: &[Cell], lang: Lang) -> Option<Vec<Cell>> {
    let at = |k: usize| cells.get(k).map(|c| c.ch);
    let file = |k: Option<usize>| k.and_then(at).is_some_and(|c| ('a'..='h').contains(&c));
    let ends = |k: usize| at(k + 1).is_none_or(|c| !c.is_alphanumeric());
    let notation = cells.iter().any(|c| c.ch == 'x') || at(0).is_some_and(|c| c.is_ascii_digit() || c == '.');
    let rank = |i: usize| match at(i) {
        Some('S' | 'B') => notation && file(i.checked_sub(1)) && ends(i),
        Some('l') => file(i.checked_sub(1)) && ends(i) && (notation || matches!(at(i + 1), Some('+' | '#')) || is_no_word(cells, i)),
        // A capital after a file is no word's: `RcI`; after two small letters it may be one's own
        // misread `l` (`ReaI`).
        Some('I') => file(i.checked_sub(1)) && ends(i) && (notation || !i.checked_sub(2).and_then(at).is_some_and(char::is_lowercase)),
        _ => false,
    };
    // The rank a piece leaves, before its capture (`Rlxd2`) or its square (`Rlf3`).
    let leaves = |i: usize| {
        let square = || file(Some(i + 1)) && at(i + 2).is_some_and(|c| c.is_ascii_digit());
        matches!(at(i), Some('l' | 'I')) && (at(i + 1) == Some('x') || square()) && i.checked_sub(1).and_then(at).is_some_and(|c| c.is_uppercase())
    };
    if !(0..cells.len()).any(|i| rank(i) || leaves(i)) || reads_as_move(cells, lang) {
        return None;
    }
    let read = |s: char| -> Vec<Cell> {
        cells
            .iter()
            .enumerate()
            .map(|(i, c)| match c.ch {
                'S' if rank(i) => Cell { ch: s, ..*c },
                'B' if rank(i) => Cell { ch: '8', ..*c },
                'l' | 'I' if rank(i) || leaves(i) => Cell { ch: '1', ..*c },
                _ => *c,
            })
            .collect()
    };
    // Only an `S` has two readings: a word with none is read once.
    let digits: &[char] = if (0..cells.len()).any(|i| at(i) == Some('S') && rank(i)) { &['5', '8'] } else { &['1'] };
    let mut moves = digits.iter().map(|&s| read(s)).filter(|r| reads_as_move(r, lang));
    match (moves.next(), moves.next()) {
        (Some(only), None) => Some(only),
        _ => None,
    }
}

/// Whether the `l` at `i` of a word ends a piece and its file, alone in it, as no word is spelled:
/// the file a consonant (`Rdl`, `Qhl`), or the piece a queen (`Qel`). `Ral`, `Bel` and `Nel` may be
/// names, and `Kgl.` is short for a German word.
fn is_no_word(cells: &[Cell], i: usize) -> bool {
    let lead = cells.iter().take_while(|c| LEADING.contains(&c.ch)).count();
    let Some([piece, file]) = cells.get(lead..i) else { return false };
    match (piece.ch, file.ch) {
        ('K', 'g') => false,
        ('Q', _) => true,
        ('K' | 'R' | 'B' | 'N', f) => !matches!(f, 'a' | 'e'),
        _ => false,
    }
}

/// The 1 of a move number an old OCR layer set as an `l` or an `I`, read again where a number
/// stands: before another digit and the number's full stop (`l7.`, `l6.Qxf5`) or an ellipsis set
/// apart (`l4` `...N`), and alone between a digit and a full stop (`3` `l` `.dxc4`) or right before
/// the rest of its number (`l` `8.Nc7`, no word's space between them).
fn misread_ones(words: &mut [Vec<Cell>]) {
    let one = |c: &Cell| matches!(c.ch, 'l' | 'I');
    let digit = |c: &Cell| c.ch.is_ascii_digit();
    for i in 0..words.len() {
        let Some(word) = words.get(i).filter(|w| w.iter().any(one)) else { continue };
        let next = words.get(i + 1).map_or(&[][..], Vec::as_slice);
        let lead = word.iter().take_while(|c| LEADING.contains(&c.ch)).count();
        let run = word.iter().skip(lead).take_while(|c| one(c) || digit(c)).count();
        let number = word.get(lead..lead + run).unwrap_or(&[]);
        let after = word.get(lead + run).map(|c| c.ch);
        let is_number = if let [only] = number {
            let last = i.checked_sub(1).and_then(|p| words.get(p));
            let split = matches!(last.map(Vec::as_slice), Some([d]) if digit(d)) && next.first().is_some_and(|c| c.ch == '.');
            let rest = {
                let chars: Vec<char> = next.iter().map(|c| c.ch).collect();
                next.first().is_some_and(digit) && parts(&chars).number.is_some()
            };
            one(only) && word.len() == 1 && (split || (rest && tight(word, next)))
        } else {
            let dots = after == Some('.') || (after.is_none() && matches!(next, [a, b, ..] if a.ch == '.' && b.ch == '.'));
            number.len() <= MAX_NUMBER_DIGITS && number.iter().any(digit) && dots
        };
        if is_number && let Some(word) = words.get_mut(i) {
            word.iter_mut().skip(lead).take(run).filter(|c| one(c)).for_each(|c| c.ch = '1');
        }
    }
}

/// A move number whose last digit a scan's text layer set with a bracket (`1(9` for 19, `2()` for
/// 20), read again right before a move: a bracket never opens inside a number, and left there it
/// opens a variation.
fn bracketed_digits(words: &mut [Vec<Cell>], lang: Lang) {
    for i in 0..words.len() {
        let Some([first, open, last, stop @ ..]) = words.get(i).map(Vec::as_slice) else { continue };
        let digit = match (open.ch, last.ch) {
            ('(', '9') => '9',
            ('(', ')') => '0',
            _ => continue,
        };
        let number = matches!(first.ch, '1'..='9') && matches!(stop, [] | [Cell { ch: '.', .. }]);
        if number && words.get(i + 1).is_some_and(|next| reads_as_move(next, lang)) {
            let rect = rect_of(&[*open, *last]).unwrap_or(last.rect);
            let read = std::iter::once(*first).chain([Cell { ch: digit, rect, ..*last }]).chain(stop.iter().copied()).collect();
            if let Some(word) = words.get_mut(i) {
                *word = read;
            }
        }
    }
}

/// The move numbers of a line an old OCR layer set with an `S` for a 5 or an 8 (`2S.Rae1`,
/// `2S ...`), read again from the numbers around them on the line: the one digit that makes the
/// number the one before it or the next (`24.Qg6 dxc5 2S.Rae1`: 25; `27.Rg5 Rg8 2S.Kf1`: 28)
/// and fits the number after it too. One alone on its line is read from the
/// numbers of the lines around it (`near`, [`numbers_near`]), of which one is it or stands next to it
/// (`18.Nc7`, then `1S.Bxd5`). A number that both digits or neither fit is left alone.
fn misread_numbers(words: &mut [Vec<Cell>], near: &[u16]) {
    let number_of = |w: &[Cell]| {
        let chars: Vec<char> = w.iter().map(|c| c.ch).collect();
        parts(&chars).number.map(|(n, _, _)| n)
    };
    for i in 0..words.len() {
        let Some(word) = words.get(i) else { break };
        let run = word.iter().take_while(|c| c.ch.is_ascii_digit() || c.ch == 'S').count();
        let number = word.get(..run).unwrap_or(&[]);
        if run > MAX_NUMBER_DIGITS || !number.iter().any(|c| c.ch == 'S') || !number.first().is_some_and(|c| c.ch.is_ascii_digit()) {
            continue;
        }
        if !word.get(run).is_none_or(|c| c.ch == '.') {
            continue;
        }
        let before = words.get(..i).and_then(|w| w.iter().rev().find_map(|w| number_of(w)));
        let after = words.get(i + 1..).and_then(|w| w.iter().find_map(|w| number_of(w)));
        let alone = before.is_none() && after.is_none();
        if alone && near.is_empty() {
            continue;
        }
        let beside = |n: u16| !alone || near.iter().any(|m| m.abs_diff(n) <= 1);
        let fits = |n: u16| {
            beside(n) && before.is_none_or(|b| n == b || Some(n) == b.checked_add(1)) && after.is_none_or(|a| n == a || Some(n) == a.checked_sub(1))
        };
        let read = |s: char| -> Option<(u16, Vec<Cell>)> {
            let digits: String = number.iter().map(|c| if c.ch == 'S' { s } else { c.ch }).collect();
            let n: u16 = digits.parse().ok()?;
            let cells = word.iter().enumerate().map(|(k, c)| if k < run && c.ch == 'S' { Cell { ch: s, ..*c } } else { *c }).collect();
            fits(n).then_some((n, cells))
        };
        let mut fitting = ['5', '8'].into_iter().filter_map(read);
        if let (Some((_, cells)), None) = (fitting.next(), fitting.next())
            && let Some(slot) = words.get_mut(i)
        {
            *slot = cells;
        }
    }
}

/// How many lines before and after one are looked at for the numbers around its own.
const NEAR_LINES: usize = 3;

/// The move numbers printed in the [`NEAR_LINES`] lines before and after line `at`.
pub(crate) fn numbers_near(lines: &[Vec<u16>], at: usize) -> Vec<u16> {
    let from = at.saturating_sub(NEAR_LINES);
    lines
        .iter()
        .enumerate()
        .skip(from)
        .take(2 * NEAR_LINES + 1)
        .filter(|(i, _)| i.abs_diff(at) <= NEAR_LINES && *i != at)
        .flat_map(|(_, n)| n.iter().copied())
        .collect()
}

/// The move numbers of a line's words, as printed.
pub(crate) fn line_numbers(words: &[Vec<Cell>]) -> Vec<u16> {
    let number = |w: &Vec<Cell>| {
        let chars: Vec<char> = w.iter().map(|c| c.ch).collect();
        parts(&chars).number.map(|(n, _, _)| n)
    };
    words.iter().filter_map(number).collect()
}

/// An ellipsis an old OCR layer set with bullets (`••.`, `•..`), after a move number or alone:
/// the bullets are full stops. The run is two or three long and holds a full stop, so a bullet
/// that starts a list item stays one.
fn bullet_dots(cells: &[Cell]) -> Option<Vec<Cell>> {
    let digits = cells.iter().take_while(|c| c.ch.is_ascii_digit()).count();
    let run = cells.get(digits..)?.iter().take_while(|c| c.ch == '.' || c.ch == '•').count();
    let dots = cells.get(digits..digits + run)?;
    if !(2..=3).contains(&run) || !dots.iter().any(|c| c.ch == '•') || !dots.iter().any(|c| c.ch == '.') {
        return None;
    }
    Some(cells.iter().enumerate().map(|(i, c)| if (digits..digits + run).contains(&i) { Cell { ch: '.', ..*c } } else { *c }).collect())
}

/// A word cleaned of what an old OCR layer or a scan's speck put in it: bullets for full stops
/// ([`bullet_dots`]), a mark inside a square ([`without_square_marks`]), a capital `X`
/// ([`capital_x`]) and letters for digits ([`misread_digits`]).
fn cleaned(word: Vec<Cell>, lang: Lang) -> Vec<Cell> {
    let word = bullet_dots(&word).unwrap_or(word);
    let word = without_square_marks(&word, lang).unwrap_or(word);
    let word = capital_x(&word, lang).unwrap_or(word);
    let word = misread_digits(&word, lang).unwrap_or(word);
    misread_signs(&word, lang).unwrap_or(word)
}

/// A word a scan's text layer misread where a sign of the notation stands, read again:
/// - a dot of Black's ellipsis set as another sign (`29*..Rxe4`, `15.l.Nxe5`: [`mend_ellipsis`]);
/// - castling with its zeros or its hyphen set as others (`()-()`, `10...040`: [`mend_castling`]);
/// - specks after a figurine, or its `x` as another letter (`♗.xf3`, `♕f-3`, `♗Kg3`:
///   [`mend_figurine`]);
/// - a pawn's capture with a speck in it (`f.xe5`: [`mend_capture`]);
/// - the question mark after a move set as a `P` (`17...♘a4P`, `♗xf7+!P`: [`mend_question`]);
/// - the sign of a mate or of zugzwang a book's own font draws on a letter (`♕e5m`, `♕a5D`:
///   [`mend_sign`]).
///
/// Only a word that then reads as a move, and did not before, is read again.
fn misread_signs(cells: &[Cell], lang: Lang) -> Option<Vec<Cell>> {
    let mut mended = cells.to_vec();
    mend_ellipsis(&mut mended);
    mend_castling(&mut mended);
    mend_figurine(&mut mended);
    mend_capture(&mut mended);
    mend_question(&mut mended);
    mend_sign(&mut mended);
    let same = mended.len() == cells.len() && mended.iter().zip(cells).all(|(a, b)| a.ch == b.ch);
    (!same && !reads_as_move(cells, lang) && reads_as_move(&mended, lang)).then_some(mended)
}

/// Where a word's move number ends: its opening brackets, digits and full stops. 0 without digits.
fn number_end(cells: &[Cell]) -> usize {
    let lead = cells.iter().take_while(|c| LEADING.contains(&c.ch)).count();
    let digits = cells.iter().skip(lead).take_while(|c| c.ch.is_ascii_digit()).count();
    if digits == 0 {
        return 0;
    }
    lead + digits + cells.iter().skip(lead + digits).take_while(|c| c.ch == '.').count()
}

/// The three characters after a move number that are an ellipsis but for one sign (`29*..`,
/// `15.l.`, `21..I`) are full stops.
fn mend_ellipsis(cells: &mut [Cell]) {
    let lead = cells.iter().take_while(|c| LEADING.contains(&c.ch)).count();
    let digits = cells.iter().skip(lead).take_while(|c| c.ch.is_ascii_digit()).count();
    if digits == 0 {
        return;
    }
    let Some(dots) = cells.get_mut(lead + digits..lead + digits + 3) else { return };
    let stops = dots.iter().filter(|c| c.ch == '.').count();
    if stops == 2 && dots.iter().all(|c| matches!(c.ch, '.' | '*' | 'l' | 'I' | ',' | '\'')) {
        dots.iter_mut().for_each(|c| c.ch = '.');
    }
}

/// The last letter of a move right after its square, where a font with no name of its own draws the
/// signs on ISChess's letters or near them: `m` is mate, `D` zugzwang.
fn mend_sign(cells: &mut [Cell]) {
    let Some(at) = cells.iter().rposition(|c| c.ch.is_alphanumeric()) else { return };
    let square = at
        .checked_sub(2)
        .and_then(|k| cells.get(k..at))
        .is_some_and(|s| matches!(s, [f, r] if matches!(f.ch, 'a'..='h') && matches!(r.ch, '1'..='8')));
    if let Some(sign) = cells.get_mut(at).filter(|_| square) {
        sign.ch = match sign.ch {
            'm' => '#',
            'D' => '⨀',
            other => other,
        };
    }
}

/// Castling whose zeros are set as empty brackets or letters, or whose hyphens as full stops
/// (`()-()`, `()—O`, `0.o`; `0.0` is an evaluation) or, after Black's number, as a 4 (`10...040`).
fn mend_castling(cells: &mut Vec<Cell>) {
    let start = number_end(cells);
    let black = start.checked_sub(2).and_then(|k| cells.get(k)).is_some_and(|c| c.ch == '.');
    let at = |k: usize| cells.get(k).map(|c| c.ch);
    let mut out: Vec<Cell> = Vec::new();
    let (mut i, mut letters, mut stops) = (start, false, false);
    loop {
        let n = match (at(i), at(i + 1)) {
            (Some('('), Some(')')) => 2,
            (Some('0' | 'O' | 'o'), _) => 1,
            _ => return,
        };
        letters |= at(i) != Some('0');
        let Some(zero) = cells.get(i) else { return };
        out.push(Cell { ch: '0', rect: rect_of(cells.get(i..i + n).unwrap_or(&[])).unwrap_or(zero.rect), ..*zero });
        i += n;
        match cells.get(i) {
            Some(c) if matches!(c.ch, '-' | '–' | '—' | '.') || (c.ch == '4' && black) => {
                // A full stop that ends the sentence is no hyphen.
                if c.ch == '.' && at(i + 1).is_none() {
                    break;
                }
                stops |= c.ch == '.';
                out.push(Cell { ch: '-', ..*c });
                i += 1;
            }
            _ => break,
        }
    }
    let ends = cells.iter().skip(i).all(|c| !c.ch.is_alphanumeric());
    if ends && matches!(out.len(), 3 | 5) && (letters || !stops) {
        cells.splice(start..i, out);
    }
}

/// A figurine's move with a full stop before it that no number has (`.♗c5`, `".♗xb4`), specks
/// between the piece and what follows (`♗.xf3`, `♗+,b2`, `♘)f3`), a hyphen inside its square
/// (`♕f-3`), or its `x` set as
/// another letter (`♗Kg3`, `♘ye5`, `♗Xb4`); the figurine set twice (`♖♖e7`), an `A` of specks after it
/// (`♗A..xb4`) and a bracket inside its square (`♗e)6`).
fn mend_figurine(cells: &mut Vec<Cell>) {
    let lead = cells.iter().take_while(|c| LEADING.contains(&c.ch)).count();
    if matches!(cells.get(lead..), Some([dot, piece, ..]) if dot.ch == '.' && figurine_piece(piece.ch).is_some()) {
        cells.remove(lead);
    }
    let start = number_end(cells).max(cells.iter().take_while(|c| LEADING.contains(&c.ch)).count());
    if !cells.get(start).is_some_and(|c| figurine_piece(c.ch).is_some()) {
        return;
    }
    match cells.get(start..) {
        Some([piece, again, ..]) if piece.ch == again.ch => {
            cells.remove(start + 1);
        }
        Some([_, a, dot, ..]) if a.ch == 'A' && dot.ch == '.' => {
            cells.remove(start + 1);
        }
        Some([_, f, bracket, r, ..]) if bracket.ch == ')' && ('a'..='h').contains(&f.ch) && ('1'..='8').contains(&r.ch) => {
            cells.remove(start + 2);
        }
        _ => {}
    }
    let specks = cells.iter().skip(start + 1).take_while(|c| matches!(c.ch, '.' | ',' | '\'' | '-' | '+' | '*' | ')' | '▼')).count();
    if (1..=2).contains(&specks) {
        cells.drain(start + 1..start + 1 + specks);
    }
    let file = |c: Option<&Cell>| c.is_some_and(|c| ('a'..='h').contains(&c.ch));
    let rank = |c: Option<&Cell>| c.is_some_and(|c| ('1'..='8').contains(&c.ch));
    if let Some(hyphen) = (start + 2..cells.len()).find(|i| cells.get(*i).is_some_and(|c| c.ch == '-'))
        && file(cells.get(hyphen - 1))
        && rank(cells.get(hyphen + 1))
    {
        cells.remove(hyphen);
    }
    // Right after the piece, or after the file or rank it leaves.
    for i in [start + 1, start + 2] {
        let square = file(cells.get(i + 1)) && rank(cells.get(i + 2));
        if square && let Some(c) = cells.get_mut(i).filter(|c| matches!(c.ch, 'X' | 'K' | 'k' | 'Y' | 'y')) {
            c.ch = 'x';
        }
    }
}

/// A figurine's move with a hyphen after it, a `+` cut short (`27♗g7-`, `27 ♗g7-`, `♕h5- g6`), loses it
/// where its number lost its full stop too, or a space comes after the hyphen. In a route the next square
/// is set right after it, in the same word (`♘b3-♘c5`), or on the next line (`16.♖f3-` `h3`).
fn cut_checks(words: &mut [Vec<Cell>]) {
    for i in 0..words.len() {
        let digits = |w: &[Cell]| !w.is_empty() && w.iter().all(|c| c.ch.is_ascii_digit());
        let Some([number @ .., piece, file, rank, hyphen]) = words.get(i).map(Vec::as_slice) else { continue };
        let moved = figurine_piece(piece.ch).is_some() && ('a'..='h').contains(&file.ch) && ('1'..='8').contains(&rank.ch) && hyphen.ch == '-';
        let numbered = digits(number) || (number.is_empty() && i.checked_sub(1).and_then(|p| words.get(p)).is_some_and(|w| digits(w)));
        let spaced = number.is_empty() && i + 1 < words.len();
        if moved
            && (numbered || spaced)
            && let Some(word) = words.get_mut(i)
        {
            word.pop();
        }
    }
}

/// A pawn's capture with a speck beside its `x` (`f.xe5`, `f-xg.5`), and any capture with the file beside its
/// `x` set twice (`exff7+`, `♘ffxe5`).
fn mend_capture(cells: &mut Vec<Cell>) {
    let start = number_end(cells).max(cells.iter().take_while(|c| LEADING.contains(&c.ch)).count());
    let file = |c: &Cell| ('a'..='h').contains(&c.ch);
    if matches!(cells.get(start..), Some([from, speck, x, to, ..])
        if file(from) && matches!(speck.ch, '.' | ',' | '-' | '\'') && x.ch == 'x' && file(to))
    {
        cells.remove(start + 1);
    }
    if matches!(cells.get(start..), Some([from, x, to, speck, rank, ..])
        if file(from) && x.ch == 'x' && file(to) && matches!(speck.ch, '.' | ',') && ('1'..='8').contains(&rank.ch))
    {
        cells.remove(start + 3);
    }
    let twice =
        cells.windows(3).position(|w| matches!(w, [a, b, c] if (a.ch == 'x' && b.ch == c.ch && file(b)) || (c.ch == 'x' && a.ch == b.ch && file(a))));
    if let Some(at) = twice {
        cells.remove(at + 1);
    }
}

/// A piece's capture with its `x` set as a capital (`RXe1`, and `KXhl` with the rank misread too).
fn capital_x(cells: &[Cell], lang: Lang) -> Option<Vec<Cell>> {
    let at =
        cells.windows(3).position(|w| matches!(w, [piece, x, to] if piece.ch.is_ascii_uppercase() && x.ch == 'X' && ('a'..='h').contains(&to.ch)))?;
    let small: Vec<Cell> = cells.iter().enumerate().map(|(i, c)| if i == at + 1 { Cell { ch: 'x', ..*c } } else { *c }).collect();
    if reads_as_move(&small, lang) { Some(small) } else { misread_digits(&small, lang) }
}

/// The question marks after a move set as a `P`, or as a 2 after an exclamation mark (`a4P`,
/// `f7+!P`, `d7!2`). A bare square's (`b4P`) is left alone: it has no other sign of a move.
fn mend_question(cells: &mut [Cell]) {
    let notation = number_end(cells) > 0 || cells.iter().any(|c| matches!(c.ch, 'x' | '!') || figurine_piece(c.ch).is_some());
    let Some(at) = cells.windows(2).position(
        |w| matches!(w, [a, b] if (b.ch == 'P' && matches!(a.ch, '1'..='8' | '+' | '#' | '!' | '0' | 'O')) || (b.ch == '2' && a.ch == '!')),
    ) else {
        return;
    };
    let ends = cells.iter().skip(at + 2).all(|c| c.ch == 'P' || !c.ch.is_alphanumeric());
    if notation && ends {
        cells.iter_mut().skip(at + 1).filter(|c| matches!(c.ch, 'P' | '2')).for_each(|c| c.ch = '?');
    }
}

/// Castling after its move number with its hyphens lost, from word `i` (`8.0` `0`, `12.0` `0` `0`, `8.0` `00`):
/// the words joined, and how many. No king castles before move 4 of either side, and a word of
/// more than a zero and its marks is no castling (`4.0 0.5`).
fn split_castling(words: &[Vec<Cell>], i: usize, lang: Lang) -> Option<(Vec<Cell>, usize)> {
    let zero = |c: &Cell| matches!(c.ch, '0' | 'O');
    let word = words.get(i)?;
    let start = number_end(word);
    let number = word.iter().filter(|c| c.ch.is_ascii_digit()).count().checked_sub(1)?;
    let digits: String = word.iter().map(|c| c.ch).skip_while(|c| !c.is_ascii_digit()).take(number.max(1)).collect();
    let [last] = word.get(start..)? else { return None };
    if start == 0 || !zero(last) || !digits.parse::<u16>().is_ok_and(|n| (MIN_CASTLING_NUMBER..=u16::from(u8::MAX)).contains(&n)) {
        return None;
    }
    let mut cells = word.clone();
    let mut n = 1;
    // The last two zeros may stand together (`8.0` `00`).
    if let Some([second, third, marks @ ..]) = words.get(i + 1).map(Vec::as_slice)
        && zero(second)
        && zero(third)
        && marks.iter().all(|c| !c.ch.is_alphanumeric())
    {
        let hyphen = Cell { ch: '-', ..*second };
        cells.extend([hyphen, *second, hyphen, *third]);
        cells.extend_from_slice(marks);
        return Some((cells, 2));
    }
    while n < 3
        && let Some(next) = words.get(i + n)
        && next.first().is_some_and(zero)
        && next.iter().skip(1).all(|c| !c.ch.is_alphanumeric())
    {
        let hyphen = cells.last().map(|c| Cell { ch: '-', ..*c })?;
        cells.push(hyphen);
        cells.extend_from_slice(next);
        n += 1;
        // Marks after a zero end the move.
        if next.len() > 1 {
            break;
        }
    }
    // Black's castling with only its first zero left (`13...0 14.♘f3`): the short one, which is far
    // the more common.
    let black = word.iter().filter(|c| c.ch == '.').count() == 3;
    if n == 1 && black && words.get(i + 1).is_some_and(|w| number_end(w) > 1 || reads_as_move(w, lang)) {
        cells.extend([Cell { ch: '-', ..*last }, *last]);
        return Some((cells, 1));
    }
    (n > 1).then_some((cells, n))
}

/// Black's castling with its hyphens lost and no number before it, from word `i` (`8.♘xd4 00 9.♗xc6`,
/// `14.♔b1 00 0`): the words joined, and how many. Two zeros alone are castling where a move stands:
/// after White's numbered move, before a numbered one (when a move or nothing is before them), or
/// on a line of their own between lines of numbered moves (`near`).
fn bare_castling(words: &[Vec<Cell>], i: usize, lang: Lang, near: &[u16]) -> Option<(Vec<Cell>, usize)> {
    let zero = |c: &Cell| c.ch == '0';
    let [first, second, marks @ ..] = words.get(i)?.as_slice() else { return None };
    if !zero(first) || !zero(second) || !marks.iter().all(|c| matches!(c.ch, '!' | '?' | '+' | '#' | ',' | '.' | ')')) {
        return None;
    }
    let numbered = |w: &Vec<Cell>| {
        let digits: String = w.iter().map(|c| c.ch).take_while(char::is_ascii_digit).collect();
        digits.parse::<u16>().is_ok_and(|n| n > MIN_CASTLING_NUMBER) && number_end(w) > digits.len() && reads_as_move(w, lang)
    };
    let before = i.checked_sub(1).and_then(|k| words.get(k));
    let after = words.get(i + 1);
    let placed = before.is_some_and(numbered)
        || (before.is_none_or(|w| reads_as_move(w, lang)) && after.is_some_and(numbered))
        || (words.len() == 1 && near.iter().any(|&n| n > MIN_CASTLING_NUMBER));
    if !placed {
        return None;
    }
    let hyphen = Cell { ch: '-', ..*first };
    let mut cells = vec![*first, hyphen, *second];
    // A third zero apart is the long castling's.
    if marks.is_empty()
        && let Some([third, more @ ..]) = after.map(Vec::as_slice)
        && zero(third)
        && more.iter().all(|c| !c.ch.is_alphanumeric())
    {
        cells.extend([hyphen, *third]);
        cells.extend_from_slice(more);
        return Some((cells, 2));
    }
    cells.extend_from_slice(marks);
    Some((cells, 1))
}

/// The first move number castling with its hyphens lost is read at ([`split_castling`]).
const MIN_CASTLING_NUMBER: u16 = 4;

/// The most words Black's split move is put back from ([`split_ellipsis`]): `3 1 . ..B xg2+`.
const MAX_SPLIT_WORDS: usize = 6;

/// Black's move an old OCR layer split at its spaces, from word `i`: its number apart from the
/// ellipsis (`25` `...cxb4`), the ellipsis cut (`31..` `.Rg2`, `27` `.` `.` `.Qa5`), and maybe the
/// piece or file apart from the rest of the move (`24.` `..b` `xc5`, `28...K` `h8`). Its number may
/// be split too, not where the line starts, as in [`split_move`] (`3` `1` `.` `..B` `xg2+`). The
/// fewest words joined, and how many, that together read as Black's numbered move; the walker
/// still judges the number.
fn split_ellipsis(words: &[Vec<Cell>], i: usize, lang: Lang) -> Option<(Vec<Cell>, usize)> {
    let mut cells = words.get(i)?.clone();
    let lead = cells.iter().take_while(|c| LEADING.contains(&c.ch)).count();
    if !cells.get(lead).is_some_and(|c| c.ch.is_ascii_digit()) {
        return None;
    }
    // Where the words joined end, but for the last.
    let mut ends = Vec::new();
    for n in 1..MAX_SPLIT_WORDS {
        ends.push(cells.len());
        cells.extend_from_slice(words.get(i + n)?);
        if cells.len() > MAX_WORD_CHARS {
            return None;
        }
        let digits = cells.iter().skip(lead).take_while(|c| c.ch.is_ascii_digit()).count();
        let dots = cells.iter().skip(lead + digits).take_while(|c| c.ch == '.').count();
        let (number, ellipsis) = (lead + digits, lead + digits + dots);
        // The number is one word, or a digit and another after the line's start.
        let whole = match ends.iter().filter(|e| **e < number).count() {
            0 => true,
            1 => i > 0 && digits == 2 && ends.get(1).is_none_or(|e| *e == number),
            _ => false,
        };
        if !whole || digits > MAX_NUMBER_DIGITS || dots > 3 {
            return None;
        }
        // Nothing after the dots yet.
        if cells.len() == ellipsis {
            continue;
        }
        // The piece or file stands alone after the dots, or the ellipsis is cut. A number of one
        // digit with no full stop before a whole move glued to its dots (`1 ...Nef6`) is as often
        // a number that lost a digit as Black's move set apart.
        let letter = ends.contains(&(ellipsis + 1)) && cells.get(ellipsis).is_some_and(|c| c.ch.is_ascii_alphabetic());
        let cut = ends.iter().any(|e| (number + 1..ellipsis).contains(e));
        let apart = digits > 1 && ends.contains(&number);
        if dots < 2 || !(letter || cut || apart) {
            continue;
        }
        let read = cleaned(cells.clone(), lang);
        let black = {
            let chars: Vec<char> = read.iter().map(|c| c.ch).collect();
            parts(&chars).number.is_some_and(|(_, black, _)| black)
        };
        if black && reads_as_move(&read, lang) {
            return Some((read, n + 1));
        }
    }
    None
}

/// Widest gap, as a share of the glyphs' height, between the two digits of a split move number:
/// Chess Tactics 4's split numbers stand 0.13-0.18 apart, its words 0.20 or more (5th percentile;
/// median 0.28).
const SPLIT_NUMBER_GAP: f32 = 0.19;

/// Whether the two parts of a number stand closer than words do ([`SPLIT_NUMBER_GAP`]): a real
/// space keeps two numbers apart (`Game 1 8.Nf3`).
fn tight(word: &[Cell], next: &[Cell]) -> bool {
    let (Some(a), Some(b)) = (word.last(), next.first()) else { return false };
    let h = (a.rect[3] - a.rect[1]).max(b.rect[3] - b.rect[1]);
    let gap = b.rect[0] - a.rect[2];
    h.is_finite() && gap.is_finite() && h > 0.0 && gap <= SPLIT_NUMBER_GAP * h
}

/// A move whose number an old OCR layer split at a space, from word `i`: a digit, then the rest
/// of the number and its move in up to three words (`1` `8.Nf6+`: 18.Nf6+; `2` `1` `.fxe6`:
/// 21.fxe6; `3` `1` `...Kf6`: 31...Kf6; `1` `7` `...d` `xe5`: 17...dxe5). The fewest words
/// joined, and how many, that together read as a numbered move, when the digits stand closer
/// than words do ([`SPLIT_NUMBER_GAP`]); the walker still judges the number.
fn split_number(words: &[Vec<Cell>], i: usize, lang: Lang) -> Option<(Vec<Cell>, usize)> {
    if !matches!(words.get(i).map(Vec::as_slice), Some([c]) if c.ch.is_ascii_digit() && c.ch != '0') {
        return None;
    }
    let next = words.get(i + 1)?;
    if !tight(words.get(i)?, next) {
        return None;
    }
    if !next.first().is_some_and(|c| c.ch.is_ascii_digit()) {
        return None;
    }
    (1..=3).find_map(|n| {
        let cells: Vec<Cell> = words.get(i..=i + n)?.iter().flatten().copied().collect();
        let cells = cleaned(cells, lang);
        let numbered = {
            let chars: Vec<char> = cells.iter().map(|c| c.ch).collect();
            parts(&chars).number.is_some()
        };
        (cells.len() <= MAX_WORD_CHARS && numbered && reads_as_move(&cells, lang)).then_some((cells, n + 1))
    })
}

/// A move an old OCR layer split where no word ends, from word `i`: the number apart from its full
/// stop (`21` `.Rd7`), or the 1 of a capture's or a numbered move's square, read as a letter, from
/// its file (`Rxc` `l`, `27.Qc` `l`; `♕d` `1+` and `Qe` `1+`, with no number, where the piece is a figurine
/// or the rank has the mark of a move after it). The number may be split too (`3 1 .Qxe8` is move 31), but not where the line starts: its
/// first digit may be an exercise's. The words joined, and how many, when together they read as a
/// move.
fn split_move(words: &[Vec<Cell>], i: usize, lang: Lang) -> Option<(Vec<Cell>, usize)> {
    let digit = |i: usize| matches!(words.get(i).map(Vec::as_slice), Some([c]) if c.ch.is_ascii_digit());
    let stopped = |i: usize| matches!(words.get(i).map(Vec::as_slice), Some([a, b, ..]) if a.ch == '.' && b.ch != '.');
    let join = |count: usize| {
        let cells = cleaned(words.iter().skip(i).take(count).flatten().copied().collect(), lang);
        (cells.len() <= MAX_WORD_CHARS && reads_as_move(&cells, lang)).then_some((cells, count))
    };
    if digit(i) && digit(i + 1) && stopped(i + 2) {
        return if i > 0 { join(3) } else { None };
    }
    let (word, next) = (words.get(i)?, words.get(i + 1)?);
    let number = !word.is_empty() && word.len() <= MAX_NUMBER_DIGITS && word.iter().all(|c| c.ch.is_ascii_digit());
    // The last digit of a number split and not joined is no number.
    let whole = !i.checked_sub(1).is_some_and(digit);
    let capture = matches!(word.as_slice(), [.., x, file] if x.ch == 'x' && ('a'..='h').contains(&file.ch));
    let numbered = {
        let chars: Vec<char> = word.iter().map(|c| c.ch).collect();
        let p = parts(&chars);
        p.number.is_some() && matches!(chars.get(p.core), Some([piece, 'a'..='h']) if piece.is_uppercase() || figurine_piece(*piece).is_some())
    };
    let one = matches!(next.as_slice(), [c, marks @ ..] if matches!(c.ch, 'l' | 'I' | '1') && marks.iter().all(|m| !m.ch.is_alphanumeric()));
    // `♕d 1 -d2` is a manoeuvre told in words.
    let goes_on = words.get(i + 2).is_some_and(|w| w.first().is_some_and(|c| matches!(c.ch, '-' | '–' | '—')));
    let marked = next.iter().any(|c| matches!(c.ch, '+' | '#' | '!' | '?'));
    let lead = word.iter().take_while(|c| LEADING.contains(&c.ch)).count();
    let piece = matches!(word.get(lead..), Some([p, f]) if ('a'..='h').contains(&f.ch)
        && (figurine_piece(p.ch).is_some() || (marked && p.ch.is_ascii_uppercase())));
    if number && whole && stopped(i + 1) || (capture || numbered || (piece && !goes_on)) && one { join(2) } else { None }
}

/// A word a text layer lost a space in, cut where the space was: before Black's figurine right
/// after White's move, and before the capital of the sentence that follows it
/// (`1.♕a6!!♕c5A`: `1.♕a6!!`, `♕c5`, `A`), or before a move number right after a word
/// (`after18...♘b4`, `trouble.16.♖fe1`; `If25` before `...Rxe6`). Every part that is not that word
/// or sentence reads as a move by itself.
fn split_glued(word: &[Cell], next: Option<&Vec<Cell>>, lang: Lang) -> Option<Vec<Vec<Cell>>> {
    if word.len() > MAX_WORD_CHARS || word.len() < 3 {
        return None;
    }
    let is_move = |cells: &[Cell]| reads_as_move(&cleaned(cells.to_vec(), lang), lang);
    let cut = |at: usize| Some((word.get(..at)?, word.get(at..)?));
    // A move number after a word of two letters or more.
    let digit = word.iter().position(|c| c.ch.is_ascii_digit())?;
    let (prose, rest) = cut(digit)?;
    if prose.iter().filter(|c| c.ch.is_alphabetic()).count() >= 2 && !prose.iter().any(|c| figurine_piece(c.ch).is_some()) {
        let digits = rest.iter().take_while(|c| c.ch.is_ascii_digit()).count();
        let stopped = rest.get(digits).is_some_and(|c| matches!(c.ch, '.' | '…'));
        let alone = digits == rest.len() && next.is_some_and(|n| matches!(n.as_slice(), [a, b, ..] if a.ch == '.' && b.ch == '.'));
        return (digits <= MAX_NUMBER_DIGITS && (alone || (stopped && is_move(rest)))).then(|| vec![prose.to_vec(), rest.to_vec()]);
    }
    if let Some((mv, sentence)) = before_sentence(word, lang) {
        return Some(vec![mv.to_vec(), sentence.to_vec()]);
    }
    // Black's figurine right after White's move.
    (2..word.len()).filter(|k| word.get(*k).is_some_and(|c| figurine_piece(c.ch).is_some())).find_map(|k| {
        let (white, black) = cut(k)?;
        if !is_move(white) {
            return None;
        }
        if is_move(black) {
            return Some(vec![white.to_vec(), black.to_vec()]);
        }
        let (mv, sentence) = before_sentence(black, lang)?;
        Some(vec![white.to_vec(), mv.to_vec(), sentence.to_vec()])
    })
}

/// A move and the word glued to its end that starts a sentence, when `word` is both (`♕c5A`,
/// `f6As`): a capital that starts a word of two letters or more, or is one by itself (`A`, `O`, `E`,
/// `É`). A promotion's piece and a novelty's `N` are the move's.
fn before_sentence(word: &[Cell], lang: Lang) -> Option<(&[Cell], &[Cell])> {
    let capital = word.iter().rposition(|c| c.ch.is_uppercase() && figurine_piece(c.ch).is_none()).filter(|at| *at >= 2)?;
    let (mv, sentence) = (word.get(..capital)?, word.get(capital..)?);
    let starts = match sentence {
        [only] => matches!(only.ch, 'A' | 'O' | 'E' | 'É'),
        [_, rest @ ..] => rest.iter().all(|c| c.ch.is_lowercase()),
        [] => false,
    };
    let whole = !reads_as_move(&cleaned(word.to_vec(), lang), lang);
    let ends = mv.last().is_some_and(|c| c.ch.is_ascii_digit() || matches!(c.ch, '+' | '#' | '!' | '?'));
    (starts && whole && ends && reads_as_move(&cleaned(mv.to_vec(), lang), lang)).then_some((mv, sentence))
}

/// Step 2b: put back together a move that OCR cut with spaces. A lone figurine and the one or
/// two words after it (`♖ e1`, `♖ e 1`) join when together they read as a move; so do a move to
/// the last rank and a promotion written apart (`f1 =♕`). A figurine in prose (`the ♗ pair`)
/// joins nothing. Each word is first cleaned of an old OCR's misreadings ([`misread_ones`],
/// [`misread_numbers`], [`cleaned`]), and so are the words joined, so `bxc.3` is `bxc3`, `♕ xc.3` is `♕xc3` and
/// `Qxel` is `Qxe1`; a move number split at a space is put back ([`split_number`]: `2 1 .fxe6`),
/// and so are Black's move split from its number ([`split_ellipsis`]: `24. ..b xc5`) and White's,
/// and a capture split from its rank ([`split_move`]: `21 .Rd7`, `Rxc l`).
///
/// A word that lost a space is first cut there ([`split_glued`]).
///
/// Each word comes with what was printed when a misreading was read again in it (plan A9-L5,
/// A2-10): the printed words, a space between those joined, when the word's characters are not
/// theirs ([`printed_if_read_again`]). Joining words is no misreading.
///
/// `near` are the move numbers of the lines around this one ([`numbers_near`]).
pub(crate) fn join_split_moves(words: Vec<Vec<Cell>>, lang: Lang, near: &[u16]) -> Vec<(Vec<Cell>, Option<String>)> {
    let words: Vec<Vec<Cell>> = (0..words.len())
        .flat_map(|i| {
            let word = words.get(i).map_or(&[][..], Vec::as_slice);
            split_glued(word, words.get(i + 1), lang).unwrap_or_else(|| vec![word.to_vec()])
        })
        .collect();
    let printed: Vec<String> = words.iter().map(|w| w.iter().map(|c| c.ch).collect()).collect();
    let mut words: Vec<Vec<Cell>> = words.into_iter().map(|w| bullet_dots(&w).unwrap_or(w)).collect();
    misread_ones(&mut words);
    bracketed_digits(&mut words, lang);
    misread_numbers(&mut words, near);
    cut_checks(&mut words);
    let words: Vec<Vec<Cell>> = words.into_iter().map(|w| cleaned(w, lang)).collect();
    let mut out: Vec<(Vec<Cell>, Option<String>)> = Vec::with_capacity(words.len());
    let read_again = |cells: Vec<Cell>, from: usize, n: usize| {
        let was = printed_if_read_again(printed.get(from..from.saturating_add(n)).unwrap_or(&[]), &cells);
        (cells, was)
    };
    let mut i = 0;
    while let Some(word) = words.get(i) {
        if let Some((cells, n)) = split_number(&words, i, lang)
            .or_else(|| split_ellipsis(&words, i, lang))
            .or_else(|| split_move(&words, i, lang))
            .or_else(|| split_castling(&words, i, lang))
            .or_else(|| bare_castling(&words, i, lang, near))
        {
            out.push(read_again(cells, i, n));
            i += n;
            continue;
        }
        // A figurine with nothing after it but a speck, its move number before it or not
        // (`♖`, `15.♖`, `15♖.`, `♘,`, `♖..`).
        let lone_figurine = matches!(
            word.get(number_end(word)..).unwrap_or(&[]),
            [c, speck @ ..] if figurine_piece(c.ch).is_some() && speck.len() <= 2 && speck.iter().all(|s| matches!(s.ch, '.' | ','))
        );
        // A promotion cut off its move (`e8` `=Q`), not a row of signs after it (`=====`).
        let promotion_next =
            words.get(i + 1).is_some_and(|next| next.first().is_some_and(|c| c.ch == '=') && !row_of_signs(next.iter().map(|c| c.ch)));
        let spans: &[usize] = if lone_figurine {
            &[1, 2]
        } else if promotion_next {
            &[1]
        } else {
            &[]
        };
        let joined = spans.iter().find_map(|&n| {
            let rest = words.get(i + 1..=i + n)?;
            let cells: Vec<Cell> = std::iter::once(word).chain(rest).flatten().copied().collect();
            let cells = cleaned(cells, lang);
            (cells.len() <= MAX_WORD_CHARS && reads_as_move(&cells, lang)).then_some((cells, n))
        });
        match joined {
            Some((cells, n)) => {
                out.push(read_again(cells, i, n.saturating_add(1)));
                i += 1 + n;
            }
            None => {
                out.push(read_again(word.clone(), i, 1));
                i += 1;
            }
        }
    }
    out
}

/// The printed words `printed` (joined by a space) when `cells`, the word read from them, is not
/// their characters: a misreading was read again in it ([`join_split_moves`]). `None` when it
/// only joined them.
fn printed_if_read_again(printed: &[String], cells: &[Cell]) -> Option<String> {
    let now = cells.iter().map(|c| c.ch);
    (!printed.iter().flat_map(|w| w.chars()).eq(now)).then(|| printed.join(" "))
}

/// The printed text of a word read again ([`join_split_moves`]) and the word as read, both
/// without what they share before the move: wrapping punctuation and a move number read alike
/// (`6.Rel` and `6.Re1` are `Rel` and `Re1`; `2S.Rae1` and `25.Rae1` stay whole).
pub(crate) fn repair_texts(printed: &str, read: &[Cell]) -> (String, String) {
    let was: Vec<char> = printed.chars().collect();
    let now: Vec<char> = read.iter().map(|c| c.ch).collect();
    let (p, q) = (parts(&was), parts(&now));
    let text = |chars: &[char], r: Range<usize>| chars.get(r).unwrap_or(&[]).iter().collect::<String>();
    let start = |p: &Parts| p.lead.saturating_add(p.number.map_or(0, |(_, _, n)| n));
    let same_number = p.number.zip(q.number).is_some_and(|(a, b)| (a.0, a.1) == (b.0, b.1));
    if same_number {
        (text(&was, start(&p)..was.len()), text(&now, start(&q)..now.len()))
    } else {
        (text(&was, p.lead..was.len()), text(&now, q.lead..now.len()))
    }
}

fn is_piece_move(m: &MoveParse) -> bool {
    matches!(m.san.body, SanBody::Move { piece: Some(_), .. })
}

/// A word cut into its parts: wrapping punctuation, a move number, and the core between.
struct Parts {
    lead: usize,
    /// `(number, black, characters)`: `12.`, `7...`, `7…`.
    number: Option<(u16, bool, usize)>,
    /// The core after the number, without wrapping punctuation or a final full stop.
    core: Range<usize>,
}

fn is_ellipsis(chars: &[char]) -> bool {
    matches!(chars, ['…'] | ['.', '.'] | ['.', '.', '.'])
}

/// The characters of an ellipsis that starts `chars` and has more after it (`…Qd8`, `...Qd8`).
fn ellipsis_prefix(chars: &[char]) -> Option<usize> {
    let n = match chars {
        ['…', ..] => 1,
        ['.', '.', '.', ..] => 3,
        ['.', '.', ..] => 2,
        _ => return None,
    };
    (chars.len() > n).then_some(n)
}

/// Reading rules beyond a page's: those of a selection ([`super::from_selection`]).
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Rules {
    /// An ellipsis glued before a move (`…Qd8`, `20.…Qd8`) or after a number (`20.…`) is
    /// notation, as `20...Qd8` is.
    pub ellipsis: bool,
}

/// Whether `chars` are a whole move that starts with a figurine, or a castling where one is
/// allowed (`castling`): what follows a number is then its move, however the number ends
/// (`4,0-0`, `3♔xd5`), while a score (`10-0`) or a decimal (`4,5`) is none.
fn is_marked_move(chars: &[char], castling: bool) -> bool {
    let figurine = chars.first().is_some_and(|c| figurine_piece(*c).is_some());
    let zero = chars.first().is_some_and(|c| matches!(c, '0' | 'O'));
    let end = chars.iter().rposition(|c| *c != '.').map_or(0, |i| i.saturating_add(1));
    (figurine || (castling && zero)) && chars.get(..end).is_some_and(|m| parse_move(m, Lang::En).is_some())
}

/// The move number that starts `chars`: its number, whether it is Black's, and its characters
/// with its dots.
fn move_number(chars: &[char]) -> Option<(u16, bool, usize)> {
    let digits = chars.iter().take_while(|c| c.is_ascii_digit()).count();
    if digits == 0 || digits > MAX_NUMBER_DIGITS {
        return None;
    }
    let number: u16 = chars.get(..digits)?.iter().collect::<String>().parse().ok().filter(|n| *n > 0)?;
    let rest = chars.get(digits..)?;
    let dots = rest.iter().take_while(|c| **c == '.').count().min(3);
    match rest.first() {
        Some('…') => Some((number, true, digits + 1)),
        Some('.') => Some((number, dots >= 2, digits + dots)),
        // A comma for the dot, or no dot at all, before what can only be a move.
        Some(',') if rest.get(1..).is_some_and(|m| is_marked_move(m, true)) => Some((number, false, digits + 1)),
        Some(_) if is_marked_move(rest, false) => Some((number, false, digits)),
        _ => None,
    }
}

fn parts(chars: &[char]) -> Parts {
    let lead = chars.iter().take_while(|c| LEADING.contains(c)).count();
    let mut end = chars.len();
    while end > lead && chars.get(end - 1).is_some_and(|c| TRAILING.contains(c)) {
        end -= 1;
    }
    let number = chars.get(lead..end).and_then(move_number);
    let start = lead + number.map_or(0, |(_, _, n)| n);
    let mut core_end = end;
    // A full stop ends a sentence; a move never ends in one. An ellipsis is kept whole.
    if !chars.get(start..end).is_some_and(is_ellipsis) {
        while core_end > start && chars.get(core_end - 1) == Some(&'.') {
            core_end -= 1;
        }
    }
    Parts { lead, number, core: start..core_end.max(start) }
}

/// Step 3: count a word as language evidence ([`LangTally`]).
pub(crate) fn tally_word(word: &[Cell], tally: &mut LangTally) {
    if word.len() > MAX_WORD_CHARS {
        return;
    }
    let chars: Vec<char> = word.iter().map(|c| c.ch).collect();
    let core = chars.get(parts(&chars).core).unwrap_or(&[]);
    match core.first() {
        Some(c) if figurine_piece(*c).is_some() => {
            if parse_move(core, Lang::En).is_some() {
                tally.add(|_| true);
            }
        }
        Some(c) if c.is_alphabetic() && c.is_uppercase() => tally.add(|lang| parse_move(core, lang).is_some_and(|m| is_piece_move(&m))),
        _ => {}
    }
}

/// What a token is.
#[derive(Clone, Debug, PartialEq)]
enum Kind {
    Text,
    Number {
        number: u16,
        black: bool,
    },
    /// `...` on its own: Black's move number, split from its number (`7. ... h6`).
    Ellipsis,
    Move(San),
    Nag(&'static str),
    Figurine(PieceKind),
}

impl Kind {
    fn is_notation(&self) -> bool {
        !matches!(self, Kind::Text | Kind::Figurine(_))
    }
}

/// A piece of a word, with its text and box.
#[derive(Clone, Debug)]
pub(crate) struct Token {
    kind: Kind,
    text: String,
    rect: Option<[f32; 4]>,
    /// A bare pawn move or a number with nothing after it: notation only next to other notation.
    weak: bool,
    /// A number with no full stop (`19 Rxd5`, `15 … Rxb6`, as some books print them): a move
    /// number only when the next word is a move or an ellipsis.
    bare: bool,
    /// Set in a bold font, most of it.
    bold: bool,
    /// A move whose word was read again from a misreading: what was printed and what was read
    /// ([`repair_texts`]).
    repaired: Option<(String, String)>,
}

fn token(kind: Kind, cells: &[Cell]) -> Token {
    Token { kind, text: cells.iter().map(|c| c.ch).collect(), rect: rect_of(cells), weak: false, bare: false, bold: bold_of(cells), repaired: None }
}

/// Mark the move of a word read again ([`join_split_moves`]) with what was printed, `printed`,
/// and what was read, `word`. A word read again with no move in it gives its repair to the next
/// word's move when it is only a move number or an ellipsis (`2S.` `Rae1`), returned as pending;
/// in prose it is no move's.
pub(crate) fn mark_repaired(tokens: &mut [Token], repair: Option<(String, String)>) -> Option<(String, String)> {
    let repair = repair?;
    if let Some(mv) = tokens.iter_mut().find(|t| matches!(t.kind, Kind::Move(_))) {
        mv.repaired = Some(repair);
        return None;
    }
    let numbering = !tokens.is_empty() && tokens.iter().all(|t| matches!(t.kind, Kind::Number { .. } | Kind::Ellipsis));
    numbering.then_some(repair)
}

/// A word that is only a move number's digits (`19`).
fn bare_number(chars: &[char]) -> Option<u16> {
    if chars.is_empty() || chars.len() > MAX_NUMBER_DIGITS || !chars.iter().all(char::is_ascii_digit) {
        return None;
    }
    chars.iter().collect::<String>().parse().ok().filter(|n| *n > 0)
}

/// Step 4a: cut one word into tokens, reading moves in `lang`.
pub(crate) fn tokenize(word: &[Cell], lang: Lang, rules: Rules) -> Vec<Token> {
    if word.len() > MAX_WORD_CHARS {
        return vec![token(Kind::Text, word)];
    }
    let chars: Vec<char> = word.iter().map(|c| c.ch).collect();
    let p = parts(&chars);
    let cells = |r: Range<usize>| word.get(r).unwrap_or(&[]);
    // A bare number, maybe after an opening quote or bracket (`“57 Rh7`).
    if p.number.is_none()
        && let Some(number) = chars.get(p.lead..).and_then(bare_number)
    {
        let mut out = Vec::new();
        if p.lead > 0 {
            out.push(token(Kind::Text, cells(0..p.lead)));
        }
        out.push(Token { bare: true, ..token(Kind::Number { number, black: false }, cells(p.lead..chars.len())) });
        return out;
    }
    let mut out = Vec::new();
    let push_text = |out: &mut Vec<Token>, r: Range<usize>| {
        if !r.is_empty() {
            out.push(token(Kind::Text, cells(r)));
        }
    };
    push_text(&mut out, 0..p.lead);
    // With the selection's rules, an ellipsis glued before a move is cut off it (`…Qd8`).
    let lead_ellipsis = if rules.ellipsis { chars.get(p.core.clone()).and_then(ellipsis_prefix) } else { None };
    let core_range = p.core.start.saturating_add(lead_ellipsis.unwrap_or(0))..p.core.end;
    let core = chars.get(core_range.clone()).unwrap_or(&[]);
    let core_cells = cells(core_range.clone());
    let mut body = Vec::new();
    if let Some((number, black, n)) = p.number {
        body.push(Token { weak: core.is_empty(), ..token(Kind::Number { number, black }, cells(p.lead..p.lead + n)) });
    }
    if let Some(n) = lead_ellipsis {
        body.push(token(Kind::Ellipsis, cells(p.core.start..p.core.start.saturating_add(n))));
    }
    if core.is_empty() {
    } else if (p.number.is_none() || rules.ellipsis) && lead_ellipsis.is_none() && is_ellipsis(core) {
        body.push(token(Kind::Ellipsis, core_cells));
    } else if let Some(m) = parse_move(core, lang) {
        let head = core_cells.get(..m.head).unwrap_or(&[]);
        let tail = core_cells.get(m.head..).unwrap_or(&[]);
        let pawn_push = matches!(m.san.body, SanBody::Move { piece: None, capture: false, .. });
        let checks: Vec<Cell> = m.marks.iter().filter(|(k, _)| matches!(k, Mark::Check(_))).filter_map(|(_, r)| tail.get(r.start)).copied().collect();
        let mut mv = token(Kind::Move(m.san), &[head, &checks].concat());
        mv.weak = pawn_push && p.number.is_none() && lead_ellipsis.is_none();
        body.push(mv);
        for (mark, r) in m.marks {
            if let Mark::Nag(sym) = mark {
                body.push(token(Kind::Nag(sym), tail.get(r).unwrap_or(&[])));
            }
        }
    } else if row_of_signs(core.iter().copied()) {
        body.push(token(Kind::Text, core_cells));
    } else if let Some(marks) = split_marks(core, true) {
        body.extend(marks.into_iter().map(|(mark, r)| match mark {
            Mark::Nag(sym) => token(Kind::Nag(sym), core_cells.get(r).unwrap_or(&[])),
            Mark::Check(_) => token(Kind::Text, core_cells.get(r).unwrap_or(&[])),
        }));
    } else {
        let figurines = core.iter().take_while(|c| figurine_piece(**c).is_some()).count();
        for (i, c) in core.iter().take(figurines).enumerate() {
            if let Some(kind) = figurine_piece(*c) {
                body.push(token(Kind::Figurine(kind), core_cells.get(i..i + 1).unwrap_or(&[])));
            }
        }
        if figurines < core.len() {
            body.push(token(Kind::Text, core_cells.get(figurines..).unwrap_or(&[])));
        }
    }
    // A number followed by something that is not notation was not a move number (`3.5`).
    if p.number.is_some() && body.iter().skip(1).any(|t| t.kind == Kind::Text) {
        body = vec![token(Kind::Text, cells(p.lead..p.core.end))];
    }
    out.extend(body);
    push_text(&mut out, core_range.end..chars.len());
    out
}

/// Step 4b: settle the weak tokens of a page's words (`lines` of words of tokens). A bare pawn
/// move or a lone number is notation when a neighbouring word is notation (or another weak
/// token); otherwise it is prose. Words run on across line ends, so a move number that ends a
/// line (`… 12.`) is settled by the move that starts the next. A bare number is a move number
/// only before a word that starts with a move or an ellipsis.
pub(crate) fn settle(lines: &mut [Vec<Vec<Token>>]) {
    let mut words: Vec<&mut Vec<Token>> = lines.iter_mut().flatten().collect();
    // A word "is notation" when it holds a notation token and no word-like prose.
    let notation: Vec<bool> = words
        .iter()
        .map(|w| w.iter().any(|t| t.kind.is_notation()) && !w.iter().any(|t| t.kind == Kind::Text && t.text.chars().any(char::is_alphanumeric)))
        .collect();
    let opens_move: Vec<bool> = words.iter().map(|w| w.first().is_some_and(|t| matches!(t.kind, Kind::Move(_) | Kind::Ellipsis))).collect();
    for (i, word) in words.iter_mut().enumerate() {
        let neighbour = i.checked_sub(1).and_then(|p| notation.get(p)).copied().unwrap_or(false) || notation.get(i + 1).copied().unwrap_or(false);
        let before_move = opens_move.get(i + 1).copied().unwrap_or(false);
        for t in word.iter_mut() {
            if (t.weak && !neighbour) || (t.bare && !before_move) {
                t.kind = Kind::Text;
            }
            t.weak = false;
            t.bare = false;
        }
    }
}

/// Whose move it is, carried from line to line.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Side {
    white_next: bool,
    /// Whether White made the last move, for annotations that stand alone.
    white_moved: bool,
}

impl Default for Side {
    fn default() -> Self {
        Side { white_next: true, white_moved: true }
    }
}

fn nag_code(sym: &str, white_moved: bool) -> Option<u16> {
    nag::nags_from_suffix(sym, white_moved).first().copied()
}

/// Step 4c: a line's settled tokens as spans. `None` for a line with nothing in it.
pub(crate) fn assemble(words: Vec<Vec<Token>>, side: &mut Side) -> Option<ChessLine> {
    let mut spans: Vec<ChessSpan> = Vec::new();
    let mut boxes: Vec<[f32; 4]> = Vec::new();
    for (w, word) in words.into_iter().enumerate() {
        for (k, t) in word.into_iter().enumerate() {
            let rect = t.rect.unwrap_or([0.0; 4]);
            boxes.push(rect);
            let gap = w > 0 && k == 0;
            let run = match t.kind {
                Kind::Number { number, black } => {
                    side.white_next = !black;
                    ChessRun::MoveNumber { number, black }
                }
                Kind::Ellipsis => match spans.last_mut() {
                    Some(ChessSpan { run: ChessRun::MoveNumber { black, .. }, rect: r, .. }) => {
                        *black = true;
                        side.white_next = false;
                        *r = view(union([[r.x0, r.y0, r.x1, r.y1], rect]).unwrap_or(rect));
                        continue;
                    }
                    _ => ChessRun::Text(t.text),
                },
                Kind::Move(san) => {
                    side.white_moved = side.white_next;
                    side.white_next = !side.white_next;
                    ChessRun::Move { san, text: t.text, repaired: t.repaired }
                }
                Kind::Nag(sym) => match nag_code(sym, side.white_moved) {
                    Some(code) => ChessRun::Nag(code),
                    None => ChessRun::Text(t.text),
                },
                Kind::Figurine(kind) => ChessRun::Figurine(kind),
                Kind::Text => ChessRun::Text(t.text),
            };
            // Prose runs join, keeping single spaces at word gaps.
            if let ChessRun::Text(s) = &run
                && let Some(ChessSpan { run: ChessRun::Text(prev), rect: r, .. }) = spans.last_mut()
            {
                if gap {
                    prev.push(' ');
                }
                prev.push_str(s);
                *r = view(union([[r.x0, r.y0, r.x1, r.y1], rect]).unwrap_or(rect));
                continue;
            }
            spans.push(ChessSpan { run, rect: view(rect), bold: t.bold });
        }
    }
    let rect = view(union(boxes)?);
    Some(ChessLine { spans, rect })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_word_is_not_normalized() {
        // A line of aliases with no word gap: aligning it would be quadratic in its length.
        let word: Vec<Cell> = "+/=".repeat(MAX_WORD_CHARS).chars().map(|c| Cell::new(c, [0.0; 4])).collect();
        assert_eq!(normalize_symbols(&word), word);
        let short: Vec<Cell> = "+/=".chars().map(|c| Cell::new(c, [0.0; 4])).collect();
        assert_eq!(normalize_symbols(&short).len(), 1, "a short alias is still normalized");
    }
}
