//! Classifying boxes: the 32 × 32 cell, batched calls to a [`GlyphClassifier`], and the two
//! arbiters that let the classifier decide segmentation (glued glyphs split, broken ones merged).

use std::cell::RefCell;
use std::collections::HashMap;

use super::seg::{Bin, Bx, Gray, valley};
use super::{GlyphClassifier, GlyphError};
use crate::models::{GLYPH_SIDE, MAX_BATCH};

/// Values in one cell.
pub(crate) const CELL_VALUES: usize = GLYPH_SIDE * GLYPH_SIDE;
/// Least confidence gain for an arbiter to change the segmentation (the trunk's `colados`).
const ARBITER_GAIN: f32 = 0.05;
/// Glued boxes at least this wide, in scales, are tried as two glyphs.
const GLUED_MIN_WIDTH: f64 = 1.35;
/// A broken glyph's union is at most this tall and this wide, in scales.
const BROKEN_MAX_HEIGHT: f64 = 1.5;
const BROKEN_MAX_WIDTH: f64 = 1.6;
/// Neighbours this close, in scales, are also tried as one broken letter: a scan's hairlines lost
/// to the threshold cut `d` into `(` and `1`, `b` into `l` and `)`, `o` into `(` and `)`, about
/// 0.05 scales apart, where two letters of a word stand 0.1 or more apart.
const BROKEN_MAX_GAP: f64 = 0.07;
/// A letter rejoined across a gap is at most this wide, in scales: one letter, not two.
const BROKEN_LETTER_WIDTH: f64 = 0.9;
/// Least share of the shorter part's height the two parts of a letter share: the same line.
const BROKEN_MIN_ROWS: f64 = 0.5;
/// A `(` and a `)` side by side this close, in scales, are a round letter cut in two: a scan that
/// lost the hairlines at the top and bottom of an `o` or a `0` leaves its two arcs 0.03-0.17
/// scales apart (Pinski 2005), each read as a bracket at full confidence. Print never sets an
/// empty pair of brackets.
const BRACKETS_MAX_GAP: f64 = 0.25;
/// A box whose best class is below this is read a second time ([`Reader::second_look`]).
const SECOND_LOOK_P: f32 = 0.98;
/// Least confidence for the union of two arcs to be taken as the letter it reads as.
const BRACKETS_MIN_P: f32 = 0.5;
/// A fragment of its neighbour's letter lies in at least this share of its own columns over the
/// neighbour's, is at most this share of the neighbour's height, and stays within the
/// neighbour's rows give or take this many scales: the ear of a `g` that a scan cut off (Pinski
/// 2005: 10 of its 11 columns over the `g`'s, half its height, read `y` at 0.96, so `g5` read
/// `gy5`), a piece of an `e`'s eye (read `)`). A letter of its own stands beside its neighbour,
/// not over it.
const FRAGMENT_MIN_COLUMNS: f64 = 0.75;
const FRAGMENT_MAX_HEIGHT: f64 = 0.7;
const FRAGMENT_ROW_SLACK: f64 = 0.1;

/// One classified box: the chosen class, its probability and the whole row.
#[derive(Clone, Debug)]
pub(crate) struct Read {
    pub class: usize,
    pub p: f32,
    pub probs: Vec<f32>,
}

impl Read {
    /// Choose `class` instead, with its own probability.
    pub fn set(&mut self, class: usize) {
        self.class = class;
        self.p = self.probs.get(class).copied().unwrap_or(0.0);
    }
}

/// The classifier's class names with a lookup by name.
pub(crate) struct Classes<'a> {
    pub names: &'a [String],
    index: HashMap<&'a str, usize>,
}

impl<'a> Classes<'a> {
    pub fn new(names: &'a [String]) -> Self {
        let mut index = HashMap::with_capacity(names.len());
        for (i, n) in names.iter().enumerate() {
            index.entry(n.as_str()).or_insert(i);
        }
        Classes { names, index }
    }

    pub fn of(&self, name: &str) -> Option<usize> {
        self.index.get(name).copied()
    }

    /// The class's text, without the stray whitespace some class names carry.
    pub fn text(&self, class: usize) -> &str {
        self.names.get(class).map_or("", |s| s.trim())
    }
}

/// OpenCV's `resize(INTER_LINEAR)` of the gray crop `b` to 32 × 32, rounded to 8 bits like
/// OpenCV on a `uint8` image, as values in 0..1 (dark ink on light paper). Outside the image
/// is paper.
pub(crate) fn cell(g: &Gray, b: &Bx) -> Vec<f32> {
    cell_of(&|x, y| g.at(x, y), b)
}

/// [`cell`] of the pixels `at` gives.
fn cell_of(at: &dyn Fn(usize, usize) -> u8, b: &Bx) -> Vec<f32> {
    let n = GLYPH_SIDE;
    let bw = usize::try_from(b.w().max(1)).unwrap_or(1);
    let bh = usize::try_from(b.h().max(1)).unwrap_or(1);
    let (sx, sy) = (bw as f64 / n as f64, bh as f64 / n as f64);
    let px = |x: usize, y: usize| -> f64 {
        let gx = b.x0.saturating_add(x.min(bw - 1) as i64);
        let gy = b.y0.saturating_add(y.min(bh - 1) as i64);
        match (usize::try_from(gx), usize::try_from(gy)) {
            (Ok(x), Ok(y)) => f64::from(at(x, y)),
            _ => 255.0,
        }
    };
    let coord = |d: usize, s: f64, len: usize| -> (usize, f64) {
        let f = (d as f64 + 0.5) * s - 0.5;
        let (i, a) = if f < 0.0 { (0.0, 0.0) } else { (f.floor(), f - f.floor()) };
        // `i` is a finite, non-negative float below `len` (at most the box size).
        let i = i as usize;
        if i + 1 >= len { (len - 1, 0.0) } else { (i, a) }
    };
    let mut out = Vec::with_capacity(CELL_VALUES);
    for y in 0..n {
        let (y0, ay) = coord(y, sy, bh);
        let y1 = (y0 + 1).min(bh - 1);
        for x in 0..n {
            let (x0, ax) = coord(x, sx, bw);
            let x1 = (x0 + 1).min(bw - 1);
            let v = (1.0 - ay) * ((1.0 - ax) * px(x0, y0) + ax * px(x1, y0)) + ay * ((1.0 - ax) * px(x0, y1) + ax * px(x1, y1));
            out.push((v.round().clamp(0.0, 255.0) as f32) / 255.0);
        }
    }
    out
}

/// A line's boxes and their readings, in order.
pub(crate) type ReadLine = (Vec<Bx>, Vec<Read>);

/// Classifies boxes of one image.
pub(crate) struct Reader<'a> {
    pub model: &'a dyn GlyphClassifier,
    pub classes: Classes<'a>,
    pub gray: Gray<'a>,
    /// Every box read on this page, and its reading: a box is read once, whatever asks for it
    /// (plan A9-V3: a neighbour pair, a line and a union asked for the same boxes again).
    seen: RefCell<HashMap<Bx, Read>>,
}

impl<'a> Reader<'a> {
    pub fn new(model: &'a dyn GlyphClassifier, classes: Classes<'a>, gray: Gray<'a>) -> Self {
        Reader { model, classes, gray, seen: RefCell::new(HashMap::new()) }
    }

    /// One [`Read`] per box, in order. The boxes not read before on this page are read in
    /// batches of at most the model's `max_batch`, each once.
    pub fn read(&self, boxes: &[Bx]) -> Result<Vec<Read>, GlyphError> {
        let k = self.classes.names.len();
        let batch = self.model.max_batch().clamp(1, MAX_BATCH);
        let mut fresh: Vec<Bx> = Vec::new();
        {
            let seen = self.seen.borrow();
            let mut asked = std::collections::HashSet::new();
            fresh.extend(boxes.iter().filter(|b| !seen.contains_key(b) && asked.insert(**b)));
        }
        for chunk in fresh.chunks(batch) {
            let mut data = Vec::with_capacity(chunk.len() * CELL_VALUES);
            for b in chunk {
                data.extend(cell(&self.gray, b));
            }
            let mut probs = self.model.classify(&data, chunk.len())?;
            if probs.len() != chunk.len().saturating_mul(k) {
                return Err(GlyphError::Output { expected: chunk.len().saturating_mul(k), got: probs.len() });
            }
            self.second_look(chunk, &mut probs)?;
            let mut seen = self.seen.borrow_mut();
            for (b, row) in chunk.iter().zip(probs.chunks(k.max(1))) {
                let row: Vec<f32> = row.iter().map(|v| if v.is_finite() { *v } else { 0.0 }).collect();
                let (class, p) = row.iter().enumerate().fold((0usize, f32::MIN), |acc, (i, &v)| if v > acc.1 { (i, v) } else { acc });
                seen.insert(*b, Read { class, p, probs: row });
            }
        }
        let seen = self.seen.borrow();
        Ok(boxes.iter().filter_map(|b| seen.get(b).cloned()).collect())
    }

    /// The boxes whose class is in doubt ([`SECOND_LOOK_P`]) read again with their strokes a pixel
    /// thicker ([`Gray::thick`]), and the two readings averaged. A scan loses the hairlines of a
    /// light font, and the model, trained on whole letters, then has only half an opinion. The
    /// segmentation stays the page's own: thickened, neighbours would touch.
    fn second_look(&self, boxes: &[Bx], probs: &mut [f32]) -> Result<(), GlyphError> {
        let k = self.classes.names.len().max(1);
        let doubted: Vec<usize> = probs.chunks(k).enumerate().filter(|(_, row)| row.iter().all(|p| *p < SECOND_LOOK_P)).map(|(i, _)| i).collect();
        let again: Vec<Bx> = doubted.iter().filter_map(|&i| boxes.get(i)).copied().collect();
        if again.is_empty() {
            return Ok(());
        }
        let mut data = Vec::with_capacity(again.len() * CELL_VALUES);
        for b in &again {
            let b = Bx { x1: b.x1.saturating_add(1), y1: b.y1.saturating_add(1), ..*b };
            data.extend(cell_of(&|x, y| self.gray.thick(x, y), &b));
        }
        let more = self.model.classify(&data, again.len())?;
        let expected = again.len().saturating_mul(k);
        if more.len() != expected {
            return Err(GlyphError::Output { expected, got: more.len() });
        }
        for (&i, seen) in doubted.iter().zip(more.chunks(k)) {
            let row = i.checked_mul(k).and_then(|a| probs.get_mut(a..a.saturating_add(k)));
            for (p, q) in row.into_iter().flatten().zip(seen) {
                *p = (*p + q) / 2.0;
            }
        }
        Ok(())
    }

    /// Mean winning confidence of two parts: the trunk's arbiter.
    fn confidence(a: &Read, b: &Read) -> f32 {
        (a.p + b.p) / 2.0
    }

    /// `colados.separar(auto)`: a box at least 1.35 scales wide is cut at its ink valley when
    /// the classifier reads the halves better than the whole, unless they read as a letter and an
    /// opening bracket ([`Self::bracket_after_letter`]). One model call for all of them.
    pub fn split_glued(&self, bin: &Bin, boxes: &[Bx], scale: i64) -> Result<Vec<Bx>, GlyphError> {
        let floor = GLUED_MIN_WIDTH * scale as f64;
        let cuts: Vec<Option<i64>> =
            boxes.iter().map(|b| if (b.w() as f64) < floor { None } else { valley(bin, b).filter(|&c| c > b.x0 && c < b.x1) }).collect();
        let mut trial = Vec::new();
        for (b, c) in boxes.iter().zip(&cuts) {
            if let Some(c) = c {
                trial.extend([*b, Bx { x1: *c, ..*b }, Bx { x0: *c, ..*b }]);
            }
        }
        let reads = self.read(&trial)?;
        let mut tried = reads.chunks(3);
        let mut out = Vec::with_capacity(boxes.len());
        for (b, c) in boxes.iter().zip(&cuts) {
            let Some(c) = c else {
                out.push(*b);
                continue;
            };
            let split = match tried.next() {
                Some([whole, left, right]) => Self::confidence(left, right) > whole.p + ARBITER_GAIN && !self.bracket_after_letter(left, right),
                _ => false,
            };
            if split {
                out.extend([Bx { x1: *c, ..*b }, Bx { x0: *c, ..*b }]);
            } else {
                out.push(*b);
            }
        }
        Ok(out)
    }

    /// Whether `left` reads as a letter or a digit and `right` as an opening bracket: no glued
    /// pair, as a bracket opens after a space. A wide `w` cut at its middle valley reads `M` and
    /// `(` better than whole on some scans (Ulf the Attacker: `who` read `M(ho`), and the open
    /// bracket then made the moves after it a variation.
    fn bracket_after_letter(&self, left: &Read, right: &Read) -> bool {
        let opening = matches!(self.classes.text(right.class), "(" | "[");
        let letter = {
            let t = self.classes.text(left.class);
            !t.is_empty() && t.chars().all(char::is_alphanumeric)
        };
        opening && letter
    }

    /// The opposite of [`Self::split_glued`]: neighbours in reading order merge when the
    /// classifier reads the union better than the parts. Tried for neighbours whose columns
    /// overlap (outlined figurines whose inner strokes came apart) and for neighbours on one line
    /// no more than [`BROKEN_MAX_GAP`] apart whose union is one letter wide (a scan's letters cut
    /// at their hairlines).
    ///
    /// Read in rounds, not a call a pair (plan A9-V3, A3-03: 1,960 calls on an italic page):
    /// from every box, the union of the boxes merged into it so far is tried with the next box,
    /// all such tries of a round read in one batch, until no try merges; the groups are then
    /// taken from the first box on. A try is the one pair-by-pair reading made from that box, so
    /// the merges are the same; the tries from boxes a group swallows are read for nothing (a few
    /// cells a box: a union is at most a letter wide).
    pub fn merge_broken(&self, boxes: &[Bx], scale: i64) -> Result<Vec<Bx>, GlyphError> {
        let s = scale as f64;
        let candidate = |last: &Bx, b: &Bx| {
            let u = last.union(b);
            let rows = (last.y1.min(b.y1) - last.y0.max(b.y0)) as f64;
            let shorter = last.h().min(b.h()).max(1) as f64;
            let cut_letter = last.common_x(b) <= 0
                && (-last.common_x(b) as f64) <= BROKEN_MAX_GAP * s
                && (u.w() as f64) <= BROKEN_LETTER_WIDTH * s
                && rows >= BROKEN_MIN_ROWS * shorter;
            let overlapping = last.common_x(b) > 0 && (u.w() as f64) <= BROKEN_MAX_WIDTH * s;
            (overlapping || cut_letter) && (u.h() as f64) <= BROKEN_MAX_HEIGHT * s
        };
        let merges = |reads: &[Read]| matches!(reads, [l, r, whole] if whole.p > Self::confidence(l, r) + ARBITER_GAIN);
        // From each box `i`: the union of the boxes merged into it, and the last of them.
        let mut grown: Vec<(Bx, usize)> = boxes.iter().enumerate().map(|(i, b)| (*b, i)).collect();
        let mut growing: Vec<usize> = (0..boxes.len()).collect();
        while !growing.is_empty() {
            let tries: Vec<(usize, Bx, Bx)> = growing
                .iter()
                .filter_map(|&i| {
                    let &(u, last) = grown.get(i)?;
                    let next = *boxes.get(last + 1)?;
                    candidate(&u, &next).then_some((i, u, next))
                })
                .collect();
            let cells: Vec<Bx> = tries.iter().flat_map(|&(_, u, next)| [u, next, u.union(&next)]).collect();
            let reads = self.read(&cells)?;
            growing.clear();
            for (&(i, u, next), three) in tries.iter().zip(reads.chunks(3)) {
                if merges(three)
                    && let Some(g) = grown.get_mut(i)
                {
                    *g = (u.union(&next), g.1 + 1);
                    growing.push(i);
                }
            }
        }
        let mut out = Vec::new();
        let mut i = 0;
        while let Some(&(u, last)) = grown.get(i) {
            out.push(u);
            i = last + 1;
        }
        Ok(out)
    }

    /// Each line's boxes with their [`Read`]s, all the page's read in batches (plan A9-V3: a call
    /// a line before).
    pub fn read_lines(&self, lines: Vec<Vec<Bx>>) -> Result<Vec<ReadLine>, GlyphError> {
        let all: Vec<Bx> = lines.iter().flatten().copied().collect();
        let mut reads = self.read(&all)?.into_iter();
        Ok(lines
            .into_iter()
            .map(|line| {
                let mine: Vec<Read> = reads.by_ref().take(line.len()).collect();
                (line, mine)
            })
            .collect())
    }

    /// [`Self::join_bracket_pairs_in`] on one line.
    #[cfg(test)]
    pub fn join_bracket_pairs(&self, line: Vec<Bx>, reads: Vec<Read>, scale: i64) -> Result<(Vec<Bx>, Vec<Read>), GlyphError> {
        Ok(self.join_bracket_pairs_in(vec![(line, reads)], scale)?.pop().unwrap_or_default())
    }

    /// The pair-by-pair [`Self::merge_broken`] before plan A9-V3, one model call a candidate: the
    /// reference the batched one is held to.
    #[cfg(test)]
    pub fn merge_broken_one_by_one(&self, boxes: &[Bx], scale: i64) -> Result<Vec<Bx>, GlyphError> {
        let s = scale as f64;
        let mut out: Vec<Bx> = Vec::with_capacity(boxes.len());
        for b in boxes {
            if let Some(last) = out.last_mut() {
                let u = last.union(b);
                let rows = (last.y1.min(b.y1) - last.y0.max(b.y0)) as f64;
                let shorter = last.h().min(b.h()).max(1) as f64;
                let cut_letter = last.common_x(b) <= 0
                    && (-last.common_x(b) as f64) <= BROKEN_MAX_GAP * s
                    && (u.w() as f64) <= BROKEN_LETTER_WIDTH * s
                    && rows >= BROKEN_MIN_ROWS * shorter;
                let overlapping = last.common_x(b) > 0 && (u.w() as f64) <= BROKEN_MAX_WIDTH * s;
                if (overlapping || cut_letter) && (u.h() as f64) <= BROKEN_MAX_HEIGHT * s {
                    let reads = self.read(&[*last, *b, u])?;
                    if let [l, r, whole] = reads.as_slice()
                        && whole.p > Self::confidence(l, r) + ARBITER_GAIN
                    {
                        *last = u;
                        continue;
                    }
                }
            }
            out.push(*b);
        }
        Ok(out)
    }

    /// The pair-by-pair [`Self::join_fragments`] before plan A9-V3: the batched one's reference.
    #[cfg(test)]
    pub fn join_fragments_one_by_one(&self, line: Vec<Bx>, reads: Vec<Read>, scale: i64) -> Result<(Vec<Bx>, Vec<Read>), GlyphError> {
        let slack = FRAGMENT_ROW_SLACK * scale as f64;
        let fragment_of = |f: &Bx, host: &Bx| {
            f.w() < host.w()
                && (f.h() as f64) <= FRAGMENT_MAX_HEIGHT * host.h() as f64
                && (f.common_x(host) as f64) >= FRAGMENT_MIN_COLUMNS * f.w() as f64
                && (f.y0 as f64) >= host.y0 as f64 - slack
                && (f.y1 as f64) <= host.y1 as f64 + slack
        };
        let mut boxes = Vec::with_capacity(line.len());
        let mut out = Vec::with_capacity(reads.len());
        let mut i = 0;
        while let (Some(b), Some(r)) = (line.get(i), reads.get(i)) {
            if let Some(next) = line.get(i + 1)
                && (fragment_of(next, b) || fragment_of(b, next))
                && let Some(whole) = self.read(&[b.union(next)])?.pop()
                && whole.p >= BRACKETS_MIN_P
                && self.classes.names.get(whole.class).is_some_and(|n| n.chars().all(char::is_alphanumeric) && !n.is_empty())
            {
                boxes.push(b.union(next));
                out.push(whole);
                i += 2;
                continue;
            }
            boxes.push(*b);
            out.push(r.clone());
            i += 1;
        }
        Ok((boxes, out))
    }

    /// Each line's classified boxes with each empty pair of brackets read again as the letter it
    /// was before the scan cut it in two (`()` for `o` or `0`, see [`BRACKETS_MAX_GAP`]): a `(`
    /// with a `)` straight after it, at most a letter wide, on the same rows, whose union the
    /// classifier reads as a letter or a digit. The arcs each read as a bracket at full
    /// confidence, so [`Reader::merge_broken`] (which asks the union to read better) keeps them
    /// apart. Every line of a page at once, the unions read in one batch (plan A9-V3: a call a
    /// pair before).
    pub fn join_bracket_pairs_in(&self, lines: Vec<ReadLine>, scale: i64) -> Result<Vec<ReadLine>, GlyphError> {
        let s = scale as f64;
        let is = |r: &Read, name: &str| self.classes.names.get(r.class).is_some_and(|n| n == name);
        let candidate = |line: &[Bx], reads: &[Read], i: usize| -> Option<Bx> {
            let (b, next, r, nr) = (line.get(i)?, line.get(i + 1)?, reads.get(i)?, reads.get(i + 1)?);
            let u = b.union(next);
            let rows = (b.y1.min(next.y1) - b.y0.max(next.y0)) as f64;
            let shorter = b.h().min(next.h()).max(1) as f64;
            let close = (-b.common_x(next) as f64) <= BRACKETS_MAX_GAP * s;
            // `(]` and `[)` are a `d` and a `b` cut the same way (`♕(]8`); a bracket that all but
            // touches its neighbour (`l)` for `b`, `(1` for `d`) is a part of it.
            let bracket = |r: &Read| ["(", ")", "[", "]"].iter().any(|n| is(r, n));
            let pair = (is(r, "(") || is(r, "[")) && (is(nr, ")") || is(nr, "]"));
            let touching = (bracket(r) || bracket(nr)) && (-b.common_x(next) as f64) <= BROKEN_MAX_GAP * s;
            (((pair && close) || touching)
                && (u.w() as f64) <= BROKEN_LETTER_WIDTH * s
                && (u.h() as f64) <= BROKEN_MAX_HEIGHT * s
                && rows >= BROKEN_MIN_ROWS * shorter)
                .then_some(u)
        };
        // A bracket and a whole letter are read apart (`(if` is no `Gf`): the joined letter is one
        // moves and numbers are written with, or the two were an empty pair.
        let empty = |r: &Read, nr: &Read| is(r, "(") && is(nr, ")");
        self.join_read_unions(
            lines,
            |line, reads, i| candidate(line, reads, i),
            |r, nr, whole| empty(r, nr) || matches!(self.classes.text(whole.class).as_bytes(), [b'a'..=b'h' | b'0'..=b'9']),
        )
    }

    /// Each line's pairs (`i`, `i + 1`) whose union `candidate` gives, the unions read in one
    /// batch, joined left to right where the union reads as a letter or a digit at
    /// [`BRACKETS_MIN_P`] or more (a joined pair's right box joins nothing else).
    fn join_read_unions(
        &self,
        lines: Vec<ReadLine>,
        candidate: impl Fn(&[Bx], &[Read], usize) -> Option<Bx>,
        wanted: impl Fn(&Read, &Read, &Read) -> bool,
    ) -> Result<Vec<ReadLine>, GlyphError> {
        // (line, i) of each candidate, and its union.
        let mut at: Vec<(usize, usize)> = Vec::new();
        let mut unions: Vec<Bx> = Vec::new();
        for (l, (line, reads)) in lines.iter().enumerate() {
            for i in 0..line.len().saturating_sub(1) {
                if let Some(u) = candidate(line, reads, i) {
                    at.push((l, i));
                    unions.push(u);
                }
            }
        }
        let wholes = self.read(&unions)?;
        let joins = |whole: &Read| {
            whole.p >= BRACKETS_MIN_P && self.classes.names.get(whole.class).is_some_and(|n| n.chars().all(char::is_alphanumeric) && !n.is_empty())
        };
        let mut found = at.into_iter().zip(unions.into_iter().zip(wholes)).peekable();
        let mut out = Vec::with_capacity(lines.len());
        for (l, (line, reads)) in lines.into_iter().enumerate() {
            let mut boxes = Vec::with_capacity(line.len());
            let mut kept = Vec::with_capacity(reads.len());
            let mut i = 0;
            while let (Some(b), Some(r)) = (line.get(i), reads.get(i)) {
                // The candidates of this line before `i` were passed over by a join.
                while found.peek().is_some_and(|((fl, fi), _)| (*fl, *fi) < (l, i)) {
                    found.next();
                }
                if let Some(((_, _), (u, whole))) = found.next_if(|((fl, fi), _)| (*fl, *fi) == (l, i))
                    && joins(&whole)
                    && reads.get(i + 1).is_some_and(|next| wanted(r, next, &whole))
                {
                    boxes.push(u);
                    kept.push(whole);
                    i += 2;
                    continue;
                }
                boxes.push(*b);
                kept.push(r.clone());
                i += 1;
            }
            out.push((boxes, kept));
        }
        Ok(out)
    }

    /// [`Self::join_fragments_in`] on one line.
    #[cfg(test)]
    pub fn join_fragments(&self, line: Vec<Bx>, reads: Vec<Read>, scale: i64) -> Result<(Vec<Bx>, Vec<Read>), GlyphError> {
        Ok(self.join_fragments_in(vec![(line, reads)], scale)?.pop().unwrap_or_default())
    }

    /// Each line's classified boxes with each fragment of a neighbour's letter
    /// ([`FRAGMENT_MIN_COLUMNS`]) joined to it, when their union reads as a letter or a digit at
    /// [`BRACKETS_MIN_P`] or more: the union is then read as the one glyph. Both parts read at full
    /// confidence (the `g` and its ear as `y`), so [`Reader::merge_broken`], which asks the union to
    /// read better than the parts, keeps them apart. Every line of a page at once, the unions read
    /// in one batch (plan A9-V3: a call a pair before).
    pub fn join_fragments_in(&self, lines: Vec<ReadLine>, scale: i64) -> Result<Vec<ReadLine>, GlyphError> {
        let slack = FRAGMENT_ROW_SLACK * scale as f64;
        let fragment_of = |f: &Bx, host: &Bx| {
            f.w() < host.w()
                && (f.h() as f64) <= FRAGMENT_MAX_HEIGHT * host.h() as f64
                && (f.common_x(host) as f64) >= FRAGMENT_MIN_COLUMNS * f.w() as f64
                && (f.y0 as f64) >= host.y0 as f64 - slack
                && (f.y1 as f64) <= host.y1 as f64 + slack
        };
        self.join_read_unions(
            lines,
            |line, _, i| {
                let (b, next) = (line.get(i)?, line.get(i + 1)?);
                (fragment_of(next, b) || fragment_of(b, next)).then(|| b.union(next))
            },
            |_, _, _| true,
        )
    }
}
