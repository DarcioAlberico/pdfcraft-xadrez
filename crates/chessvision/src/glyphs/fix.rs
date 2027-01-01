//! Corrections after classification (the trunk's `empilhados.corrigir`, `caixa_alta.decidir`,
//! `numero.corrigir`), the word rule, the move-number join and the capture's `x`. A 32 × 32 cell
//! has lost the glyph's size and proportion; these put back what geometry and context still know.

use super::classify::{Classes, Read};
use super::notation::{fold, has_move, is_figurine};
use super::seg::{Bin, Bx, SHORT_BOX};
use super::{GlyphWord, union_rect};

/// Letters whose capital is the small letter drawn bigger.
const CASE_BY_HEIGHT: &str = "cosuvwxzCOSUVWXZ";
/// A case-ambiguous glyph this many times the line's median height is a capital.
const CAPITAL_HEIGHT: f64 = 1.25;
/// Small letters drawn at the x-height whose capitals differ in shape, so the classifier tells
/// their case: their height is the line's x-height.
const X_HEIGHT_LETTERS: &str = "aemnr";
/// Fewest of them on a line to measure its x-height by.
const MIN_X_HEIGHT_LETTERS: usize = 2;
/// A box read as a dash but narrower than this many heights is a dot.
const SQUARE_DOT_ASPECT: f64 = 1.5;
/// A box ending this close above the baseline, against the median height, sits on it.
const BASELINE_SLACK: f64 = 0.12;
/// A gap wider than this share of the median glyph width is a space.
const WORD_GAP: f64 = 0.42;
/// Marks that always stick to the previous word.
const STICKY_MARKS: &str = ".!?+#,;:";
/// Most digits in a move number the join makes.
const MAX_MOVE_NUMBER_DIGITS: usize = 3;

/// The single character a read stands for, if its class is one character.
fn single(classes: &Classes, r: &Read) -> Option<char> {
    let mut cs = classes.text(r.class).chars();
    match (cs.next(), cs.next()) {
        (Some(c), None) => Some(c),
        _ => None,
    }
}

/// `empilhados.corrigir`: a stacked glyph wider than tall is `=`, else `:`.
pub(crate) fn stacked(reads: &mut [Read], boxes: &[Bx], classes: &Classes) {
    let (Some(eq), Some(colon)) = (classes.of("="), classes.of(":")) else { return };
    for (r, b) in reads.iter_mut().zip(boxes) {
        if !matches!(classes.text(r.class), "=" | ":" | ";") {
            continue;
        }
        let wide = b.w() as f64 / (b.h().max(1) as f64) >= 1.0;
        if wide && r.class != eq {
            r.set(eq);
        } else if !wide && r.class == eq {
            r.set(colon);
        }
    }
}

/// The rows of a letter in which an `e`'s bar leaves its right end, as shares of its height.
const BAR_ROWS: (f64, f64) = (0.2, 0.6);
/// What is left of an `e`'s bar is at least this share of the letter's width.
const BAR_MIN_WIDTH: f64 = 0.25;
/// It is this much wider than the arch's stroke above it, in shares of the letter's width.
const BAR_MIN_GROWTH: f64 = 0.1;

/// An `e` whose thin bar a scan lost is an `e`: the model reads a `c` (Garamond in Pinski 2005:
/// `thc`, `♘xc5`, `♖c8`), and the right end of the bar is still there. The two probabilities
/// change places, so that what follows sees an `e` as sure as the `c` was.
pub(crate) fn lost_bars(reads: &mut [Read], boxes: &[Bx], bin: &Bin, classes: &Classes) {
    let (Some(c), Some(e)) = (classes.of("c"), classes.of("e")) else { return };
    for (r, b) in reads.iter_mut().zip(boxes) {
        if r.class == c && bar_end(bin, b) {
            if c < r.probs.len() && e < r.probs.len() {
                r.probs.swap(c, e);
            }
            r.set(e);
        }
    }
}

/// Whether the stroke that comes down the right of `b` in its upper half ends in its widest row,
/// grown to the left: the end of an `e`'s bar. A `c`'s ends in a ball or a cut that narrows.
fn bar_end(bin: &Bin, b: &Bx) -> bool {
    let (w, h) = (b.w() as f64, b.h() as f64);
    // The last run of ink of a row, when it stands apart in the right half: its width.
    let run = |y: i64| -> Option<i64> {
        let right = (b.x0..b.x1).rev().find(|&x| bin.at(x, y))?;
        let left = (b.x0..right).rev().find(|&x| !bin.at(x, y))?;
        ((left + 1 - b.x0) as f64 >= 0.4 * w).then_some(right - left)
    };
    let mut widths: Vec<i64> = Vec::new();
    for y in b.y0..b.y1 {
        match run(y) {
            Some(n) => widths.push(n),
            // Rows before the two sides of the arch part.
            None if widths.len() < 3 => widths.clear(),
            None => {
                let at = (y - b.y0) as f64 / h.max(1.0);
                let Some((last, above)) = widths.split_last() else { return false };
                let thin = above.iter().copied().min().unwrap_or(*last);
                return at >= BAR_ROWS.0
                    && at <= BAR_ROWS.1
                    && above.iter().all(|n| n <= last)
                    && *last as f64 >= BAR_MIN_WIDTH * w
                    && (last - thin) as f64 >= BAR_MIN_GROWTH * w;
            }
        }
    }
    false
}

/// A dash floats at mid height and is wider than tall; a box read as a dash that sits on the
/// baseline and is not wide is a square dot stretched to the 32 × 32 cell (DejaVu's `...` read
/// `. —.`), so it is `.`. Some books' hyphens are as square, which is why the baseline decides.
pub(crate) fn square_dots(reads: &mut [Read], boxes: &[Bx], classes: &Classes) {
    let Some(dot) = classes.of(".") else { return };
    let mut hs: Vec<i64> = boxes.iter().map(Bx::h).collect();
    hs.sort_unstable();
    let med = hs.get(hs.len() / 2).copied().unwrap_or(0) as f64;
    let mut bottoms: Vec<i64> = boxes.iter().filter(|b| b.h() as f64 >= SHORT_BOX * med).map(|b| b.y1).collect();
    bottoms.sort_unstable();
    let Some(&baseline) = bottoms.get(bottoms.len() / 2) else { return };
    for (r, b) in reads.iter_mut().zip(boxes) {
        let on_baseline = (baseline - b.y1) as f64 <= BASELINE_SLACK * med;
        if matches!(classes.text(r.class), "-" | "–" | "—") && on_baseline && (b.w() as f64) < SQUARE_DOT_ASPECT * b.h() as f64 {
            r.set(dot);
        }
    }
}

/// `caixa_alta.decidir`: the case of `c o s u v w x z` from the box height against the line's
/// median height.
pub(crate) fn case_by_height(reads: &mut [Read], boxes: &[Bx], classes: &Classes) {
    // The x-height: the median height of the letters drawn only at it, when the line has a few;
    // else of all its boxes. A line of ascenders and descenders (`anything as White and still be`)
    // has its median box as tall as a capital, which then read as a small letter.
    let small: Vec<f64> = reads
        .iter()
        .zip(boxes)
        .filter(|(r, _)| single(classes, r).is_some_and(|c| X_HEIGHT_LETTERS.contains(c)))
        .map(|(_, b)| b.h() as f64)
        .collect();
    let mut hs: Vec<f64> = if small.len() >= MIN_X_HEIGHT_LETTERS { small } else { boxes.iter().map(|b| b.h() as f64).collect() };
    hs.sort_by(f64::total_cmp);
    let n = hs.len();
    let xh = match (hs.get(n / 2), n.checked_sub(1).and_then(|m| hs.get(m / 2))) {
        (Some(hi), Some(lo)) if n.is_multiple_of(2) => (hi + lo) / 2.0,
        (Some(hi), _) => *hi,
        _ => return,
    };
    if xh <= 0.0 {
        return;
    }
    for (r, b) in reads.iter_mut().zip(boxes) {
        let Some(c) = single(classes, r) else { continue };
        if !CASE_BY_HEIGHT.contains(c) {
            continue;
        }
        let tall = b.h() as f64 / xh >= CAPITAL_HEIGHT;
        if c.is_uppercase() != tall {
            let other: String = if tall { c.to_uppercase().collect() } else { c.to_lowercase().collect() };
            if let Some(i) = classes.of(&other) {
                r.set(i);
            }
        }
    }
}

/// The Caïssa `words_from_glyphs` rule: a gap wider than 0.42 of the median glyph width is a
/// space, but a lone mark (`.!?+#,;:`) always sticks to the word before it. Between two figures
/// the gap is measured as if each were as wide as the line's figures (a book's figures share one
/// advance, and a narrow `1` stands apart by what it lacks), unless a letter stands before the
/// first: a square's rank. Ranges into `boxes`.
pub(crate) fn words(boxes: &[Bx], reads: &[Read], classes: &Classes) -> Vec<(usize, usize)> {
    if boxes.is_empty() {
        return Vec::new();
    }
    let mut ws: Vec<i64> = boxes.iter().map(Bx::w).collect();
    ws.sort_unstable();
    let med = ws.get(ws.len() / 2).copied().unwrap_or(0) as f64;
    let limit = WORD_GAP * if med == 0.0 { 1.0 } else { med };
    let text = |i: usize| reads.get(i).map_or("", |r| classes.text(r.class));
    let digit = |i: usize| matches!(text(i).as_bytes(), [b'0'..=b'9']);
    // A bar or an oval beside a digit is one, whatever it read as: [`numbers`] comes after this.
    let shaped = |i: usize| digit(i) || matches!(text(i), "l" | "I" | "o" | "O");
    // A figure's advance: the median width of the line's digits other than `1`.
    let mut figures: Vec<i64> = boxes.iter().enumerate().filter(|&(i, _)| digit(i) && text(i) != "1").map(|(_, b)| b.w()).collect();
    figures.sort_unstable();
    let figure = figures.get(figures.len() / 2).copied();
    let mut out = Vec::new();
    let mut start = 0;
    for (i, pair) in boxes.windows(2).enumerate() {
        let [prev, cur] = pair else { continue };
        let t = text(i + 1);
        let lone_mark = !t.is_empty() && t.chars().all(|c| STICKY_MARKS.contains(c));
        let mut gap = (cur.x0 - prev.x1) as f64;
        // Figures share one advance, so a narrow one (`1`) stands apart from its neighbours by
        // half of what it lacks of a figure's width on each side (`1 970`, `Game 1 8`): inside a
        // number, not after a letter, where a square's rank stands before a space (`♖d1 0-0`).
        let in_number = i == start || !text(i.wrapping_sub(1)).chars().any(char::is_alphabetic);
        if (digit(i) && shaped(i + 1) || shaped(i) && digit(i + 1)) && in_number {
            let figure = figure.unwrap_or_else(|| prev.w().max(cur.w())) as f64;
            gap -= (figure - prev.w() as f64).max(0.0) / 2.0 + (figure - cur.w() as f64).max(0.0) / 2.0;
        }
        if gap > limit && !lone_mark {
            out.push((start, i + 1));
            start = i + 1;
        }
    }
    out.push((start, boxes.len()));
    out
}

/// `numero.corrigir`: an oval inside a number is `0`, and `O.O` / `o-o-o` is castling.
pub(crate) fn numbers(reads: &mut [Read], words: &[(usize, usize)], classes: &Classes) {
    let Some(zero) = classes.of("0") else { return };
    let dash = classes.of("-");
    for &(s, e) in words {
        let Some(piece) = reads.get_mut(s..e) else { continue };
        let tok: Vec<char> = piece.iter().filter_map(|r| single(classes, r)).collect();
        if tok.len() != piece.len() {
            continue;
        }
        let spans = number_spans(&tok);
        if !spans.is_empty() {
            for (a, b) in spans {
                for (r, c) in piece.iter_mut().zip(&tok).take(b).skip(a) {
                    if matches!(c, 'o' | 'O') {
                        r.set(zero);
                    }
                }
            }
            continue;
        }
        if let Some((a, b)) = castle_core(&tok) {
            for (r, c) in piece.iter_mut().zip(&tok).take(b).skip(a) {
                if matches!(c, 'o' | 'O' | '0') {
                    r.set(zero);
                } else if let Some(d) = dash {
                    r.set(d);
                }
            }
        }
    }
}

/// Runs of digits and ovals with at least one of each and no letter on either side.
fn number_spans(t: &[char]) -> Vec<(usize, usize)> {
    let part = |c: &char| c.is_ascii_digit() || *c == 'o' || *c == 'O';
    let mut out = Vec::new();
    let mut i = 0;
    while i < t.len() {
        if !t.get(i).is_some_and(part) {
            i += 1;
            continue;
        }
        let mut j = i;
        while t.get(j).is_some_and(part) {
            j += 1;
        }
        let before = i > 0 && t.get(i - 1).is_some_and(|c| c.is_alphabetic());
        let after = t.get(j).is_some_and(|c| c.is_alphabetic());
        let seg = t.get(i..j).unwrap_or(&[]);
        if !before && !after && seg.iter().any(char::is_ascii_digit) && seg.iter().any(|&c| c == 'o' || c == 'O') {
            out.push((i, j));
        }
        i = j;
    }
    out
}

/// Most digits of a move number before castling in one token (`19.0-0`).
const CASTLE_NUMBER_DIGITS: usize = 3;

/// The castling core of a token (without surrounding punctuation, nor a move number before it:
/// `19.0.0`, where the scan's dash read as a full stop): oval, separator, oval, and optionally
/// separator, oval.
fn castle_core(t: &[char]) -> Option<(usize, usize)> {
    let punct = ".,;:!?()[]";
    let (mut a, mut b) = (0, t.len());
    while a < b && t.get(a).is_some_and(|c| punct.contains(*c)) {
        a += 1;
    }
    let digits = t.iter().skip(a).take_while(|c| c.is_ascii_digit()).count();
    let dots = t.iter().skip(a + digits).take_while(|c| matches!(c, '.' | '…')).count();
    if (1..=CASTLE_NUMBER_DIGITS).contains(&digits) && dots > 0 {
        a += digits + dots;
    }
    while b > a && t.get(b - 1).is_some_and(|c| punct.contains(*c)) {
        b -= 1;
    }
    let core = t.get(a..b)?;
    let oval = |c: &char| matches!(c, 'O' | 'o' | '0');
    let sep = |c: &char| matches!(c, '.' | '-' | '–' | '—' | '_');
    let ok = match core {
        [o1, s1, o2] => oval(o1) && sep(s1) && oval(o2),
        [o1, s1, o2, s2, o3] => oval(o1) && sep(s1) && oval(o2) && sep(s2) && oval(o3),
        _ => false,
    };
    ok.then_some((a, b))
}

/// A `u` or an `X` between a file, a rank or a figurine and a square (`guf6`, `♘uf3`, `♘Xh1`) is
/// a capture's `x`: notation never sets either there, nor does a word of prose put a square
/// straight after one. A scan's `x` glued to the `g` before it reads as the model's `gu` pair
/// (Pinski 2005: `gxf6` read `guf6`), an `x` alone may read `u` as well, and an `x` with a speck
/// over it stands as tall as a capital, so the case by height makes it `X` (Hawkins 2012 p. 98).
/// For the same reason a `C` between a figurine, a piece letter or a capture's `x` and a rank is
/// the file `c` (*Meu Sistema*: `1...♔C7`).
pub(crate) fn capture_x(words: &mut [GlyphWord]) {
    let before = |c: &char| matches!(c, 'a'..='h' | '1'..='8') || is_figurine(*c);
    let piece = |c: &char| matches!(c, 'x' | 'K' | 'Q' | 'R' | 'B' | 'N') || is_figurine(*c);
    let rank = |c: &char| matches!(c, '1'..='8');
    for w in words.iter_mut() {
        let chars: Vec<char> = w.glyphs.iter().flat_map(|g| g.text.chars()).collect();
        let at: Vec<(usize, char)> = (1..chars.len())
            .filter_map(|i| {
                let (prev, here) = (chars.get(i - 1)?, chars.get(i)?);
                let capture = matches!(here, 'u' | 'X')
                    && before(prev)
                    && chars.get(i + 1).is_some_and(|c| matches!(c, 'a'..='h'))
                    && chars.get(i + 2).is_some_and(rank);
                let file = *here == 'C' && piece(prev) && chars.get(i + 1).is_some_and(rank);
                if capture {
                    Some((i, 'x'))
                } else if file {
                    Some((i, 'c'))
                } else {
                    None
                }
            })
            .collect();
        if at.is_empty() {
            continue;
        }
        let mut i = 0;
        for g in &mut w.glyphs {
            g.text = g
                .text
                .chars()
                .map(|c| {
                    let x = at.iter().find(|(j, _)| *j == i).map_or(c, |&(_, r)| r);
                    i += 1;
                    x
                })
                .collect();
        }
        w.text = w.glyphs.iter().map(|g| g.text.as_str()).collect();
    }
}

/// The glyphs of a piece's move whose square a scan broke, put back together: after a figurine, or
/// the capture after one, `(1` `(l` `(]` before a rank is a `d` cut in two (`♘(14`), `1)` `l)` a
/// `b` (`♗1)6`) and `:1` an `a` (`♘:15`); and a speck read as a mark between the figurine, the file
/// and the rank goes (`♗,d.3`), as does one inside the move's number (`1.3♗d3`). No notation writes
/// any of these.
pub(crate) fn broken_squares(words: &mut [GlyphWord]) {
    for w in words.iter_mut() {
        let Some(chars) = w.glyphs.iter().map(|g| one_char(&g.text)).collect::<Option<Vec<char>>>() else { continue };
        let parts = mended_parts(&chars);
        if parts.len() == chars.len() && parts.iter().all(|(_, _, c)| c.is_none()) {
            continue;
        }
        let mut glyphs = Vec::with_capacity(parts.len());
        for (from, to, meant) in parts {
            let Some((first, rest)) = w.glyphs.get(from..to).and_then(|g| g.split_first()) else { continue };
            let mut g = first.clone();
            g.rect = rest.iter().fold(g.rect, |r, o| union_rect(r, o.rect));
            if let Some(c) = meant {
                g.text = c.to_string();
            }
            glyphs.push(g);
        }
        w.glyphs = glyphs;
        w.text = w.glyphs.iter().map(|g| g.text.as_str()).collect();
    }
}

/// The character `text` is, when it is one.
fn one_char(text: &str) -> Option<char> {
    let mut cs = text.chars();
    cs.next().filter(|_| cs.next().is_none())
}

/// The parts [`broken_squares`] makes of a word: each its first glyph, the one past its last, and
/// the letter they are together when it is not the first's own. A speck is in no part.
fn mended_parts(chars: &[char]) -> Vec<(usize, usize, Option<char>)> {
    let speck = |c: &char| matches!(c, '.' | ',' | '\'' | '‘' | '’');
    let file = |c: &char| matches!(c, 'a'..='h');
    let rank = |c: &char| matches!(c, '1'..='8');
    let bar = |c: &char| matches!(c, '1' | 'l' | 'I');
    let mut out: Vec<(usize, usize, Option<char>)> = Vec::with_capacity(chars.len());
    // After a figurine or its capture; after the file that follows.
    let (mut piece, mut square) = (false, false);
    let mut i = 0;
    while let Some(c) = chars.get(i) {
        let rest = chars.get(i..).unwrap_or(&[]);
        let whole = match rest {
            ['(', b, r, ..] if piece && (bar(b) || *b == ']') && rank(r) => Some('d'),
            [b, ')', r, ..] if piece && bar(b) && rank(r) => Some('b'),
            [':', b, r, ..] if piece && bar(b) && rank(r) => Some('a'),
            _ => None,
        };
        if whole.is_some() {
            out.push((i, i + 2, whole));
            (piece, square) = (false, true);
            i += 2;
            continue;
        }
        let dust = match rest {
            [s, f, ..] if piece && speck(s) && (file(f) || *f == 'x') => true,
            [s, r, ..] if square && speck(s) && rank(r) => true,
            [s, d, f, ..] if i == 1 && *s == '.' && chars.first().is_some_and(char::is_ascii_digit) && d.is_ascii_digit() => is_figurine(*f),
            _ => false,
        };
        if !dust {
            out.push((i, i + 1, None));
            square = piece && file(c);
            piece = is_figurine(*c) || (piece && *c == 'x');
        }
        i += 1;
    }
    out
}

/// Letters a move is written with: a word of no others may be one (`R1e2`, `b1c3`).
const MOVE_LETTERS: &str = "abcdefghxKQRBNSTLDCAFWO";
/// Least length of a word whose first letter is read back from a `1` (`1oses`; `1st` is none).
const MIN_LED_WORD: usize = 4;

/// A lone `1` or `0` among the letters of a word of prose is an `l` or an `o` (`simu1taneous`,
/// `Dub0v`): the shapes are the same in many fonts. At the head of a word only a `1` before a
/// vowel is (`1oses`).
pub(crate) fn digits_in_words(words: &mut [GlyphWord]) {
    for w in words.iter_mut() {
        let mut chars: Vec<char> = w.glyphs.iter().flat_map(|g| g.text.chars()).collect();
        // Each run of letters, ones and zeros on its own (`B1ack's`, `1oses,`).
        let mut mended = false;
        for run in chars.split_mut(|c| !c.is_alphabetic() && !matches!(c, '1' | '0')) {
            mended |= mend_run(run);
        }
        if !mended {
            continue;
        }
        let mut next = chars.into_iter();
        for g in &mut w.glyphs {
            g.text = g.text.chars().map(|c| next.next().unwrap_or(c)).collect();
        }
        w.text = w.glyphs.iter().map(|g| g.text.as_str()).collect();
    }
}

/// [`digits_in_words`] on one run of letters, ones and zeros: whether it changed.
fn mend_run(run: &mut [char]) -> bool {
    let prose = run.iter().any(|c| c.is_alphabetic() && !is_figurine(*c) && !MOVE_LETTERS.contains(*c));
    let apart = run.windows(2).all(|p| !p.iter().all(char::is_ascii_digit));
    if !prose || !apart {
        return false;
    }
    let leads = run.len() >= MIN_LED_WORD && run.get(1).is_some_and(|c| "aeiouy".contains(*c));
    let mut mended = false;
    for (k, c) in run.iter_mut().enumerate() {
        let meant = match c {
            '1' if k > 0 || leads => 'l',
            '0' if k > 0 => 'o',
            _ => continue,
        };
        *c = meant;
        mended = true;
    }
    mended
}

/// The trunk's `juntar_numero_de_lance`, as the spike simplified it: on a line that carries
/// notation, a lone digit (or one after an opening bracket: `(1 7...`) followed by a word that starts with digits (at most three in all) and
/// goes on with nothing or dots is one move number the segmentation split (`1 9...` → `19...`).
/// The word after the digit may start with an oval instead, a `0` read as a letter once it stood
/// apart (`1 O...♕e7` → `10...♕e7`, where a scan cut the `0` and a book's wide figures set it
/// off): joined to the digit, it is the digit it is.
pub(crate) fn join_move_numbers(words: &mut Vec<GlyphWord>) {
    let line: String = words.iter().map(|w| w.text.as_str()).collect::<Vec<_>>().join(" ");
    if !line.chars().any(is_figurine) && !has_move(&fold(&line)) {
        return;
    }
    let mut i = 0;
    while i + 1 < words.len() {
        let (Some(a), Some(b)) = (words.get(i), words.get(i + 1)) else { break };
        let lead = b.text.chars().take_while(|c| c.is_ascii_digit() || *c == 'O' || *c == 'o').count();
        // `lead` ASCII digits and ovals are `lead` bytes, so this is a char boundary.
        let rest = b.text.get(lead..).unwrap_or("").to_owned();
        // The digit may follow an opening bracket: `(1 7...♘xd5` is `(17...♘xd5`.
        let digit = a.text.strip_prefix(['(', '[']).unwrap_or(&a.text);
        let ok = digit.chars().count() == 1
            && digit.chars().all(|c| c.is_ascii_digit())
            && lead > 0
            && lead < MAX_MOVE_NUMBER_DIGITS
            && (rest.is_empty() || rest.starts_with('.') || rest.starts_with('…'));
        if ok {
            let mut b = words.remove(i + 1);
            let zero = |t: &str| t.chars().map(|c| if c == 'O' || c == 'o' { '0' } else { c }).collect::<String>();
            b.text = format!("{}{rest}", zero(b.text.get(..lead).unwrap_or("")));
            for g in b.glyphs.iter_mut().take(lead) {
                g.text = zero(&g.text);
            }
            if let Some(a) = words.get_mut(i) {
                a.text.push_str(&b.text);
                a.rect = union_rect(a.rect, b.rect);
                a.glyphs.extend(b.glyphs);
            }
        } else {
            i += 1;
        }
    }
}
