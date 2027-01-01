//! Glyph reader and fusion tests. Glyphs are drawn here with rectangles, strokes and discs; the
//! classifier is a nearest-template stand-in built from the same drawings, whose confidence
//! falls off with the distance to its nearest template. The aim is the plumbing (segmentation,
//! arbiters, corrections, routing, limits), not accuracy.

use pdfcraft_chess::san::{Lang, San};
use proptest::prelude::*;

use super::classify::{CELL_VALUES, Classes, Read, Reader, cell};
use super::fuse::{FusedLine, FusedWord, OcrWord, WordSource, fuse_line, glyphs_only, to_chess_text, to_page_text};
use super::seg::{self, Bin, Bx, Gray};
use super::*;
use crate::chess_text::ChessRun;
use crate::coords::ViewRect;

/// A white canvas to draw glyphs on.
#[derive(Clone)]
struct Canvas {
    w: usize,
    h: usize,
    px: Vec<u8>,
}

impl Canvas {
    fn new(w: usize, h: usize) -> Self {
        Canvas { w, h, px: vec![255; w * h] }
    }
    fn ink(&mut self, x: i64, y: i64) {
        if x >= 0 && y >= 0 && (x as usize) < self.w && (y as usize) < self.h {
            self.px[y as usize * self.w + x as usize] = 0;
        }
    }
    fn rect(&mut self, x0: i64, y0: i64, x1: i64, y1: i64) -> &mut Self {
        for y in y0..y1 {
            for x in x0..x1 {
                self.ink(x, y);
            }
        }
        self
    }
    /// A stroke of half-width `r` from `(x0, y0)` to `(x1, y1)`.
    fn stroke(&mut self, x0: f64, y0: f64, x1: f64, y1: f64, r: f64) -> &mut Self {
        let (dx, dy) = (x1 - x0, y1 - y0);
        let len2 = (dx * dx + dy * dy).max(1e-9);
        for y in 0..self.h as i64 {
            for x in 0..self.w as i64 {
                let (px, py) = (x as f64 + 0.5, y as f64 + 0.5);
                let t = (((px - x0) * dx + (py - y0) * dy) / len2).clamp(0.0, 1.0);
                let (qx, qy) = (x0 + t * dx - px, y0 + t * dy - py);
                if qx * qx + qy * qy <= r * r {
                    self.ink(x, y);
                }
            }
        }
        self
    }
    fn disc(&mut self, cx: f64, cy: f64, r: f64) -> &mut Self {
        self.stroke(cx, cy, cx, cy, r)
    }
    fn gray(&self) -> Gray<'_> {
        Gray { w: self.w, h: self.h, px: &self.px }
    }
    fn image(&self) -> GrayImage {
        GrayImage::new(self.w as u32, self.h as u32, self.px.clone()).unwrap()
    }
    fn bin(&self) -> Bin {
        seg::binarize(&self.gray())
    }
    /// Character boxes and bars at `scale`.
    fn boxes(&self, scale: i64) -> (Vec<Bx>, Vec<Bx>) {
        let comps = seg::components(&self.bin(), MAX_COMPONENTS).unwrap();
        seg::char_boxes(&comps, scale)
    }
}

/// `n` x-height letters (14 × 20 blocks, baseline 60) from `x`, so medians are those of text.
fn letters(c: &mut Canvas, x: i64, n: i64) {
    for i in 0..n {
        c.rect(x + i * 18, 40, x + i * 18 + 14, 60);
    }
}

const SCALE: i64 = 20;

// ---------------------------------------------------------------- stand-in classifier

/// Nearest template: `p_k ∝ exp(−d_k / τ)` over the classes plus a reject mass `exp(−D0 / τ)`
/// that belongs to no class, so a cell far from every template is read with low confidence.
struct Templates {
    names: Vec<String>,
    cells: Vec<(usize, Vec<f32>)>,
    calls: std::cell::Cell<usize>,
}

impl Templates {
    fn new(names: &[&str]) -> Self {
        Templates { names: names.iter().map(|s| (*s).to_owned()).collect(), cells: Vec::new(), calls: std::cell::Cell::new(0) }
    }
    /// Learn class `name` from the ink of `c` (its tight box).
    fn learn(mut self, name: &str, c: &Canvas) -> Self {
        let bin = c.bin();
        let b = seg::tighten(&bin, &Bx { x0: 0, y0: 0, x1: c.w as i64, y1: c.h as i64 });
        let k = self.names.iter().position(|n| n == name).unwrap();
        self.cells.push((k, cell(&c.gray(), &b)));
        self
    }
}

impl GlyphClassifier for Templates {
    fn classes(&self) -> &[String] {
        &self.names
    }
    fn classify(&self, cells: &[f32], count: usize) -> Result<Vec<f32>, ModelError> {
        self.calls.set(self.calls.get() + 1);
        assert_eq!(cells.len(), count * CELL_VALUES);
        let (tau, d0) = (0.01f32, 0.045f32);
        let mut out = Vec::new();
        for c in cells.chunks(CELL_VALUES) {
            let mut best = vec![f32::INFINITY; self.names.len()];
            for (k, t) in &self.cells {
                let d = c.iter().zip(t).map(|(a, b)| (a - b) * (a - b)).sum::<f32>() / CELL_VALUES as f32;
                best[*k] = best[*k].min(d);
            }
            let e: Vec<f32> = best.iter().map(|d| (-d / tau).exp()).collect();
            let z = e.iter().sum::<f32>() + (-d0 / tau).exp();
            out.extend(e.iter().map(|v| v / z));
        }
        Ok(out)
    }
}

/// A classifier that answers with whatever it was given.
struct Fixed {
    names: Vec<String>,
    answer: fn(usize, usize) -> Vec<f32>,
}

impl GlyphClassifier for Fixed {
    fn classes(&self) -> &[String] {
        &self.names
    }
    fn classify(&self, _cells: &[f32], count: usize) -> Result<Vec<f32>, ModelError> {
        Ok((self.answer)(count, self.names.len()))
    }
}

fn uniform(count: usize, k: usize) -> Vec<f32> {
    vec![1.0 / k as f32; count * k]
}

fn names(v: &[&str]) -> Vec<String> {
    v.iter().map(|s| (*s).to_owned()).collect()
}

// ---------------------------------------------------------------- segmentation

#[test]
fn the_dots_of_i_and_j_rejoin_their_stems() {
    let mut c = Canvas::new(260, 90);
    letters(&mut c, 10, 5);
    c.rect(100, 40, 106, 60).disc(103.0, 33.0, 3.0); // i
    c.rect(130, 40, 136, 70).disc(133.0, 33.0, 3.0); // j
    c.rect(160, 56, 164, 60); // a full stop beside the last letter: not a dot of anything
    letters(&mut c, 170, 2);
    let (boxes, _) = c.boxes(SCALE);
    assert_eq!(boxes.len(), 5 + 2 + 2 + 1 + 2);
    let joined = seg::join_dots(&boxes, &c.bin());
    assert_eq!(joined.len(), 5 + 2 + 1 + 2, "two dots absorbed, the stop kept");
    assert!(joined.iter().any(|b| b.x0 == 100 && b.y0 == 30 && b.y1 == 60), "i: {joined:?}");
    assert!(joined.iter().any(|b| b.x0 == 130 && b.y0 == 30 && b.y1 == 70), "j: {joined:?}");
    assert!(joined.contains(&Bx { x0: 160, y0: 56, x1: 164, y1: 60 }), "the stop stays alone");
}

/// The italic `i`: the dot sits right of the slanted stem's box, overlapping it by half its
/// width, under the 0.55 the upright rule asks. Projected back by the stem's slant it overlaps
/// by more, and joins. (Fails with the shift set to zero: the dot reads as a full stop.)
#[test]
fn the_dot_of_an_italic_i_rejoins_its_slanted_stem() {
    let mut c = Canvas::new(300, 90);
    letters(&mut c, 10, 5);
    // Stem from (200..206, y 60) up to (209..215, y 30): slant 0.3.
    for y in 30..60 {
        let x = 200 + ((60 - y) as f64 * 0.3).round() as i64;
        c.rect(x, y, x + 6, y + 1);
    }
    c.disc(215.0, 21.0, 3.0);
    let (boxes, _) = c.boxes(SCALE);
    let stem = *boxes.iter().find(|b| b.x0 == 200).unwrap();
    let dot = *boxes.iter().find(|b| b.y1 <= 25).unwrap();
    let plain = stem.common_x(&dot) as f64 / dot.w() as f64;
    assert!(plain < 0.55, "the upright rule alone must miss it: {plain}");
    let joined = seg::join_dots(&boxes, &c.bin());
    assert_eq!(joined.len(), boxes.len() - 1, "{joined:?}");
    assert!(joined.iter().any(|b| b.x0 == 200 && b.y0 == dot.y0), "{joined:?}");
}

#[test]
fn colon_and_equals_halves_fuse() {
    let mut c = Canvas::new(260, 90);
    letters(&mut c, 10, 5);
    c.disc(120.0, 45.0, 2.5).disc(120.0, 57.0, 2.5); // :
    c.rect(140, 46, 160, 49).rect(140, 53, 160, 56); // = (two bars, flatter than 6:1)
    let (boxes, bars) = c.boxes(SCALE);
    assert_eq!(bars.len(), 2, "the bars of = are set aside: {bars:?}");
    let (parts, left) = seg::join_stacked(&boxes, &bars, SCALE);
    assert!(left.is_empty());
    assert!(parts.iter().any(|p| p.b == Bx { x0: 118, y0: 43, x1: 122, y1: 59 } && !p.flat), "{parts:?}");
    assert!(parts.iter().any(|p| p.b == Bx { x0: 140, y0: 46, x1: 160, y1: 56 } && p.flat), "{parts:?}");
    assert_eq!(parts.len(), 5 + 2);
}

/// Draws a `+` of side `side` whose top-left corner is `(x, y)`.
fn plus(c: &mut Canvas, x: i64, y: i64, side: i64) {
    let mid = side / 2;
    c.rect(x, y + mid - 2, x + side, y + mid + 2).rect(x + mid - 2, y, x + mid + 2, y + side);
}

/// `±` `∓` `⩲` `⩱`: the `+` is too tall to be half of a stacked glyph, so the trunk dropped the
/// bar (`∓` read `+`). (Fails with `join_signs` reduced to dropping the bars.)
#[test]
fn the_two_parts_of_informator_signs_fuse() {
    let mut c = Canvas::new(420, 90);
    letters(&mut c, 10, 5);
    plus(&mut c, 110, 33, 18);
    c.rect(110, 55, 128, 57); // ±: bar under
    c.rect(150, 30, 168, 32);
    plus(&mut c, 150, 37, 18); // ∓: bar over
    plus(&mut c, 190, 34, 14);
    c.rect(190, 52, 204, 54).rect(190, 57, 204, 59); // ⩲: = under
    c.rect(230, 28, 244, 30).rect(230, 33, 244, 35);
    plus(&mut c, 230, 39, 14); // ⩱: = over
    let (boxes, bars) = c.boxes(SCALE);
    let (parts, left) = seg::join_stacked(&boxes, &bars, SCALE);
    let signs = seg::join_signs(parts, &left, SCALE);
    for want in [
        Bx { x0: 110, y0: 33, x1: 128, y1: 57 },
        Bx { x0: 150, y0: 30, x1: 168, y1: 55 },
        Bx { x0: 190, y0: 34, x1: 204, y1: 59 },
        Bx { x0: 230, y0: 28, x1: 244, y1: 53 },
    ] {
        assert!(signs.contains(&want), "{want:?} not in {signs:?}");
    }
    assert_eq!(signs.len(), 5 + 4);
}

#[test]
fn a_lone_bar_stays_out_of_the_text() {
    let mut c = Canvas::new(200, 90);
    letters(&mut c, 10, 5);
    c.rect(110, 50, 128, 52); // a rule beside the letters, over and under nothing
    let (boxes, bars) = c.boxes(SCALE);
    assert_eq!(bars.len(), 1);
    let (parts, left) = seg::join_stacked(&boxes, &bars, SCALE);
    assert_eq!(seg::join_signs(parts, &left, SCALE).len(), 5);
}

/// On a crop of one short line every letter is more than 1% of the image, and the trunk's rule
/// measured the dots that were left. (Fails without the ink-share fallback: scale 4.)
#[test]
fn the_scale_of_a_short_line_is_its_letters() {
    let mut c = Canvas::new(80, 50);
    c.rect(5, 10, 21, 40).rect(25, 10, 41, 40).rect(45, 10, 61, 40);
    c.rect(65, 36, 69, 40).rect(72, 36, 76, 40);
    let comps = seg::components(&c.bin(), MAX_COMPONENTS).unwrap();
    assert_eq!(seg::scale(&comps, c.w * c.h), 30);
}

#[test]
fn lines_break_and_order_left_to_right() {
    let mut c = Canvas::new(200, 140);
    letters(&mut c, 100, 3);
    letters(&mut c, 10, 3);
    for x in [10, 28, 46] {
        c.rect(x, 100, x + 14, 120);
    }
    let (boxes, _) = c.boxes(SCALE);
    let lines = seg::break_lines(&seg::order_in_strip(&boxes), SCALE);
    assert_eq!(lines.len(), 2);
    assert_eq!(lines[0].iter().map(|b| b.x0).collect::<Vec<_>>(), vec![10, 28, 46, 100, 118, 136]);
    assert!(lines[1].iter().all(|b| b.y0 == 100));
}

/// `lines` lines of five letters (20 × 20, 30 apart) and a full stop at the baseline, the first
/// line's top at `top`, 40 apart, from `x`.
fn column(x: i64, top: i64, lines: i64) -> Vec<Bx> {
    let mut out = Vec::new();
    for k in 0..lines {
        let y = top + 40 * k;
        out.extend((0..5).map(|i| bx(x + 30 * i, y, x + 30 * i + 20, y + 20)));
        out.push(bx(x + 150, y + 16, x + 154, y + 20));
    }
    out
}

/// Two columns whose baselines are a little apart (Ulf the Attacker's pages: 18 px at 300 dpi),
/// the right one opening each line with a figurine standing higher: each line is one column's,
/// with its own full stop. Banded across the page, both columns' lines fell into one band, which
/// came out as one line across the gutter (and, on the page, dots and figurines in the other
/// column's lines). (Fails with the lines broken across the page.)
#[test]
fn columns_off_one_grid_are_broken_apart() {
    let mut boxes = column(0, 100, 10);
    let mut right = column(420, 92, 10);
    for k in 0..10 {
        let y = 92 + 40 * k;
        right.push(bx(400, y - 6, 416, y + 20));
    }
    boxes.extend(right);
    let lines = seg::lines(&boxes, SCALE);
    assert_eq!(lines.len(), 20);
    for line in &lines {
        let left = line.iter().all(|b| b.x1 <= 160);
        let right = line.iter().all(|b| b.x0 >= 400);
        assert!(left || right, "a line across the gutter: {line:?}");
        assert_eq!(line.len(), if left { 6 } else { 7 }, "{line:?}");
        let top = line.iter().filter(|b| b.h() == 20).map(|b| b.y0).min().unwrap();
        assert!(line.iter().filter(|b| b.h() == 4).all(|d| d.y0 == top + 16), "a stop from another line: {line:?}");
    }
    assert_eq!(seg::column_cuts(&boxes, SCALE).len(), 1);
}

/// A descender (`g3`) does not set a line's baseline: a column's line whose `g` reaches the
/// other column's baseline is still its own line (Ulf the Attacker, p. 100: `♘b8 19.0—0 … 21.g3`
/// joined to the prose beside it, where the castling dash was read as a full stop). (Fails with
/// the lowest bottom taken as the baseline.)
#[test]
fn a_descender_does_not_join_columns() {
    let mut boxes = column(0, 100, 10);
    let mut right = column(400, 92, 10);
    for k in 0..10 {
        let y = 92 + 40 * k;
        right.push(bx(560, y, 580, y + 28));
    }
    boxes.extend(right);
    let lines = seg::lines(&boxes, SCALE);
    assert_eq!(lines.len(), 20);
    assert!(lines.iter().all(|l| l.iter().all(|b| b.x1 <= 160) || l.iter().all(|b| b.x0 >= 400)), "{lines:?}");
}

/// Columns on one grid (a table's rows, a page set on one baseline grid) come out as they did:
/// each row one line, left to right. A title across the gutter does not hide it, and stays one
/// line. (Fails without joining the columns' lines again.)
#[test]
fn columns_on_one_grid_stay_rows() {
    let mut boxes = column(0, 100, 10);
    boxes.extend(column(400, 100, 10));
    boxes.extend((0..12).map(|i| bx(100 + 40 * i, 40, 130 + 40 * i, 70)));
    assert_eq!(seg::column_cuts(&boxes, SCALE).len(), 1);
    let lines = seg::lines(&boxes, SCALE);
    assert_eq!(lines, seg::break_lines(&seg::order_in_strip(&boxes), SCALE));
    assert_eq!(lines.len(), 11);
    assert_eq!(lines[0].len(), 12);
}

/// Columns on one grid are banded across the page as before, where the other column's lines
/// steady the bands: a speck where the left column has no line (a frame stands there, Pinski
/// p. 49) beside a line of the right column would, banded in its own column, take the next line's
/// full stop away with it. (Fails with the columns of a grid broken one by one.)
#[test]
fn a_speck_beside_the_other_columns_line_cuts_nothing() {
    let mut boxes: Vec<Bx> = column(0, 100, 10).into_iter().filter(|b| !(300..320).contains(&b.y0)).collect();
    boxes.push(bx(145, 302, 148, 304));
    boxes.extend(column(400, 100, 10));
    let lines = seg::lines(&boxes, SCALE);
    assert_eq!(lines, seg::break_lines(&seg::order_in_strip(&boxes), SCALE));
    let next = lines.iter().find(|l| l.iter().any(|b| b.y0 == 340 && b.x0 == 0)).unwrap();
    assert!(next.contains(&bx(150, 356, 154, 360)), "{next:?}");
}

/// One column has no gutter: word spaces do not line up, and a few aligned ones are crossed by
/// the other lines. Too little text on one side is no column either.
#[test]
fn one_column_has_no_gutter() {
    let mut boxes = Vec::new();
    for k in 0..12 {
        let y = 100 + 40 * k;
        // A wider space (170..250) on every third line only.
        let gap = if k % 3 == 0 { 60 } else { 0 };
        boxes.extend((0..6).map(|i| bx(30 * i, y, 30 * i + 20, y + 20)));
        boxes.extend((0..6).map(|i| bx(190 + gap + 30 * i, y, 210 + gap + 30 * i, y + 20)));
    }
    assert!(seg::column_cuts(&boxes, SCALE).is_empty());
    let mut margin = column(0, 100, 10);
    margin.extend((0..3).map(|i| bx(400 + 30 * i, 100, 420 + 30 * i, 120)));
    assert!(seg::column_cuts(&margin, SCALE).is_empty());
}

// ---------------------------------------------------------------- arbiters

/// A solid figurine-like blob, 20 × 24, at `x`.
fn blob(c: &mut Canvas, x: i64) {
    c.rect(x, 36, x + 20, 60).rect(x + 4, 30, x + 12, 36);
}

/// An `x` of the blob's height, 16 wide, at `x`.
fn ex(c: &mut Canvas, x: i64) {
    let x = x as f64;
    c.stroke(x + 1.5, 31.5, x + 14.5, 58.5, 1.6).stroke(x + 14.5, 31.5, x + 1.5, 58.5, 1.6);
}

fn reader<'a>(model: &'a Templates, c: &'a Canvas) -> Reader<'a> {
    Reader::new(model, Classes::new(&model.names), c.gray())
}

fn blob_and_x() -> Templates {
    let mut b = Canvas::new(40, 90);
    blob(&mut b, 10);
    let mut x = Canvas::new(40, 90);
    ex(&mut x, 10);
    Templates::new(&["F", "x"]).learn("F", &b).learn("x", &x)
}

/// An `x` glued to the figurine before it by a hairline reads badly as one box and well as two;
/// the arbiter cuts it at the hairline. (Fails with the arbiter's verdict inverted.)
#[test]
fn a_glued_x_is_split_off_its_figurine() {
    let model = blob_and_x();
    let mut c = Canvas::new(120, 90);
    blob(&mut c, 20);
    ex(&mut c, 43);
    c.rect(40, 57, 46, 58); // the hairline
    let (boxes, _) = c.boxes(SCALE);
    assert_eq!(boxes.len(), 1, "glued: {boxes:?}");
    let split = reader(&model, &c).split_glued(&c.bin(), &boxes, SCALE).unwrap();
    assert_eq!(split.len(), 2, "{split:?}");
    let reads = reader(&model, &c).read(&split).unwrap();
    assert_eq!(reads.iter().map(|r| r.class).collect::<Vec<_>>(), vec![0, 1]);
    // A lone figurine is not cut: no halves read better than the whole.
    let mut alone = Canvas::new(120, 90);
    blob(&mut alone, 20);
    let (boxes, _) = alone.boxes(SCALE);
    assert_eq!(reader(&model, &alone).split_glued(&alone.bin(), &boxes, SCALE).unwrap(), boxes);
}

/// The same glued pair is left whole when its halves would read as a letter and an opening
/// bracket: a bracket opens after a space (Ulf the Attacker: `who` cut into `M(ho`). (Fails
/// without the veto.)
#[test]
fn a_letter_is_not_cut_into_an_opening_bracket() {
    let mut b = Canvas::new(40, 90);
    blob(&mut b, 10);
    let mut x = Canvas::new(40, 90);
    ex(&mut x, 10);
    let model = Templates::new(&["M", "("]).learn("M", &b).learn("(", &x);
    let mut c = Canvas::new(120, 90);
    blob(&mut c, 20);
    ex(&mut c, 43);
    c.rect(40, 57, 46, 58);
    let (boxes, _) = c.boxes(SCALE);
    assert_eq!(reader(&model, &c).split_glued(&c.bin(), &boxes, SCALE).unwrap(), boxes);
}

/// An outlined figurine whose stroke broke in two pieces that overlap in columns: the union
/// reads well, the pieces do not, so they merge. Two letters side by side do not.
#[test]
fn a_broken_outlined_figurine_is_merged() {
    let outline = |c: &mut Canvas, x: i64, gap: bool| {
        c.rect(x, 30, x + 20, 33).rect(x, 57, x + 20, 60).rect(x, 30, x + 3, 60).rect(x + 17, 30, x + 20, 60);
        c.rect(x + 8, 38, x + 12, 52);
        if gap {
            // Break both sides: a top piece and a bottom piece.
            for y in 44..46 {
                for dx in 0..20 {
                    c.px[y as usize * c.w + (x + dx) as usize] = 255;
                }
            }
        }
    };
    let mut whole = Canvas::new(40, 90);
    outline(&mut whole, 10, false);
    let model = Templates::new(&["F", "x"]).learn("F", &whole);
    let mut c = Canvas::new(120, 90);
    outline(&mut c, 20, true);
    let (boxes, _) = c.boxes(SCALE);
    let ordered = seg::order_in_strip(&boxes);
    assert!(ordered.len() >= 2, "broken: {ordered:?}");
    let merged = reader(&model, &c).merge_broken(&ordered, SCALE).unwrap();
    assert_eq!(merged, vec![Bx { x0: 20, y0: 30, x1: 40, y1: 60 }]);
    // Neighbours that do not overlap in columns are never offered to the arbiter, even when their
    // union would read well: the figurine cut down the middle stays two boxes.
    let mut halves = Canvas::new(120, 90);
    outline(&mut halves, 20, false);
    for y in 0..90 {
        halves.px[y * halves.w + 30] = 255;
    }
    let (boxes, _) = halves.boxes(SCALE);
    let ordered = seg::order_in_strip(&boxes);
    assert_eq!(ordered.len(), 2, "{ordered:?}");
    assert_eq!(reader(&model, &halves).merge_broken(&ordered, SCALE).unwrap(), ordered);
}

/// An `o` or `0` whose hairlines a scan lost: two arcs 3 px apart (0.15 scales), each read as a
/// bracket at full confidence, so `merge_broken` keeps them; read as one letter here. The same
/// arcs 6 px apart (0.3 scales) are two glyphs, and real brackets around a letter are left alone.
#[test]
fn an_empty_pair_of_brackets_is_a_round_letter_cut_in_two() {
    let arcs = |c: &mut Canvas, x: i64, gap: i64| {
        c.rect(x, 30, x + 3, 60).rect(x, 30, x + 6, 33).rect(x, 57, x + 6, 60);
        let r = x + 6 + gap;
        c.rect(r + 3, 30, r + 6, 60).rect(r, 30, r + 6, 33).rect(r, 57, r + 6, 60);
    };
    let (mut left, mut right, mut oval) = (Canvas::new(40, 90), Canvas::new(40, 90), Canvas::new(40, 90));
    left.rect(10, 30, 13, 60).rect(10, 30, 16, 33).rect(10, 57, 16, 60);
    right.rect(13, 30, 16, 60).rect(10, 30, 16, 33).rect(10, 57, 16, 60);
    arcs(&mut oval, 10, 3);
    let mut x = Canvas::new(40, 90);
    x.rect(10, 40, 22, 60);
    let model = Templates::new(&["(", ")", "O", "x"]).learn("(", &left).learn(")", &right).learn("O", &oval).learn("x", &x);
    for (gap, joined) in [(3, true), (6, false)] {
        let mut c = Canvas::new(120, 90);
        arcs(&mut c, 20, gap);
        let (boxes, _) = c.boxes(SCALE);
        let ordered = seg::order_in_strip(&boxes);
        assert_eq!(ordered.len(), 2, "gap {gap}: {ordered:?}");
        let r = reader(&model, &c);
        assert_eq!(r.merge_broken(&ordered, SCALE).unwrap(), ordered, "gap {gap}: the arcs read as brackets");
        let reads = r.read(&ordered).unwrap();
        let (line, reads) = r.join_bracket_pairs(ordered.clone(), reads, SCALE).unwrap();
        let names: Vec<&str> = reads.iter().map(|r| model.names[r.class].as_str()).collect();
        if joined {
            assert_eq!(line, vec![Bx { x0: 20, y0: 30, x1: 35, y1: 60 }], "gap {gap}");
            assert_eq!(names, ["O"]);
        } else {
            assert_eq!(line, ordered, "gap {gap}");
            assert_eq!(names, ["(", ")"]);
        }
    }
    // `(x)`: the brackets hold a letter, so no pair stands side by side.
    let mut c = Canvas::new(160, 90);
    c.rect(20, 30, 23, 60).rect(20, 30, 26, 33).rect(20, 57, 26, 60);
    c.rect(32, 40, 44, 60);
    c.rect(53, 30, 56, 60).rect(50, 30, 56, 33).rect(50, 57, 56, 60);
    let (boxes, _) = c.boxes(SCALE);
    let ordered = seg::order_in_strip(&boxes);
    let r = reader(&model, &c);
    let reads = r.read(&ordered).unwrap();
    let (line, _) = r.join_bracket_pairs(ordered.clone(), reads, SCALE).unwrap();
    assert_eq!(line, ordered);
}

/// A letter a scan cut beside what reads as a bracket: `(]` 4 px apart and a `(` that all but
/// touches a bar are a `d`, where their union reads as a letter of a square. A whole capital's
/// shape (`(if` is no `Gf`) is no such letter, and a bracket farther from its neighbour stands alone.
#[test]
fn a_letter_cut_beside_a_bracket_is_joined() {
    let arc = |c: &mut Canvas, x: i64| {
        c.rect(x, 30, x + 3, 60).rect(x, 30, x + 6, 33).rect(x, 57, x + 6, 60);
    };
    let back = |c: &mut Canvas, x: i64| {
        c.rect(x + 3, 30, x + 6, 60).rect(x, 30, x + 6, 33).rect(x, 57, x + 6, 60);
    };
    let bar = |c: &mut Canvas, x: i64| {
        c.rect(x, 30, x + 4, 60);
    };
    let draw = |left: &dyn Fn(&mut Canvas, i64), right: &dyn Fn(&mut Canvas, i64), gap: i64| {
        let mut c = Canvas::new(120, 90);
        left(&mut c, 20);
        right(&mut c, 26 + gap);
        c
    };
    let one = |part: &dyn Fn(&mut Canvas, i64)| {
        let mut c = Canvas::new(40, 90);
        part(&mut c, 10);
        c
    };
    let read = |right: &dyn Fn(&mut Canvas, i64), sign: &str, gap: i64, whole: &str| {
        let c = draw(&arc, right, gap);
        let model = Templates::new(&["(", sign, whole]).learn("(", &one(&arc)).learn(sign, &one(right)).learn(whole, &c);
        let (boxes, _) = c.boxes(SCALE);
        let ordered = seg::order_in_strip(&boxes);
        assert_eq!(ordered.len(), 2, "{sign} {gap}: {ordered:?}");
        let r = reader(&model, &c);
        let reads = r.read(&ordered).unwrap();
        let (_, reads) = r.join_bracket_pairs(ordered, reads, SCALE).unwrap();
        reads.iter().map(|r| model.names[r.class].clone()).collect::<Vec<_>>().join("")
    };
    assert_eq!(read(&back, "]", 4, "d"), "d");
    assert_eq!(read(&bar, "l", 1, "d"), "d");
    assert_eq!(read(&bar, "l", 1, "4"), "4");
    assert_eq!(read(&bar, "l", 1, "G"), "(l");
    assert_eq!(read(&bar, "l", 6, "d"), "(l");
}

/// Two boxes read at `first` the first time, and all of the second time at `again`.
struct Twice {
    names: Vec<String>,
    first: [f32; 4],
    seen: std::cell::RefCell<Vec<Vec<f32>>>,
}

impl GlyphClassifier for Twice {
    fn classes(&self) -> &[String] {
        &self.names
    }
    fn classify(&self, cells: &[f32], count: usize) -> Result<Vec<f32>, ModelError> {
        let mut seen = self.seen.borrow_mut();
        seen.push(cells.to_vec());
        Ok(if seen.len() == 1 { self.first.to_vec() } else { [0.1, 0.9].repeat(count) })
    }
}

/// A dot thickened is a square of two by two, down and to the right, and the page's edge is paper.
#[test]
fn a_stroke_is_thickened_by_a_pixel_each_way() {
    let mut c = Canvas::new(6, 6);
    c.ink(0, 0);
    c.ink(3, 2);
    let g = c.gray();
    let dark: Vec<(usize, usize)> = (0..6).flat_map(|y| (0..6).map(move |x| (x, y))).filter(|&(x, y)| g.thick(x, y) < 128).collect();
    assert_eq!(dark, [(0, 0), (1, 0), (0, 1), (1, 1), (3, 2), (4, 2), (3, 3), (4, 3)]);
}

/// A box in doubt is read again with its strokes thicker and the two readings averaged; a sure one
/// is not. (Fails with the second look off, and with every box read twice.)
#[test]
fn a_box_in_doubt_is_read_again_with_thicker_strokes() {
    let mut c = Canvas::new(90, 90);
    c.stroke(12.0, 30.0, 28.0, 58.0, 1.2).stroke(52.0, 58.0, 68.0, 30.0, 1.2);
    let boxes = [bx(10, 28, 30, 60), bx(50, 28, 70, 60)];
    let read = |first: [f32; 4]| {
        let model = Twice { names: names(&["a", "b"]), first, seen: Default::default() };
        let reads = Reader::new(&model, Classes::new(&model.names), c.gray()).read(&boxes).unwrap();
        (reads.iter().map(|r| (r.class, (r.p * 100.0).round() as i32)).collect::<Vec<_>>(), model.seen.into_inner())
    };
    let (reads, seen) = read([0.6, 0.4, 0.99, 0.01]);
    assert_eq!(reads, [(1, 65), (0, 99)]);
    let ink = |cells: &[f32]| cells.iter().map(|v| 1.0 - v).sum::<f32>();
    assert_eq!(seen.iter().map(Vec::len).collect::<Vec<_>>(), [2 * CELL_VALUES, CELL_VALUES]);
    assert!(ink(&seen[1]) > 1.2 * ink(&seen[0][..CELL_VALUES]), "{} {}", ink(&seen[1]), ink(&seen[0][..CELL_VALUES]));
    assert_eq!(read([0.99, 0.01, 0.99, 0.01]).1.len(), 1);
}

/// A `g` whose ear a scan cut off: the ear (6 × 6 px) stands over the `g`'s columns but one, and
/// reads `y` at full confidence, so `merge_broken` keeps it; joined to the `g` here. The same ear
/// beside the `g`, or a stroke 23 px tall over its columns, is a glyph of its own, even where
/// their union reads `g`. (Fails with the join, its column rule or its height rule off.)
#[test]
fn a_fragment_over_its_letter_is_joined_to_it() {
    let g = |c: &mut Canvas, x: i64| {
        c.rect(x, 40, x + 8, 70).rect(x, 66, x + 16, 70);
    };
    let ear = |c: &mut Canvas, x: i64| {
        c.rect(x, 40, x + 6, 46);
    };
    let stem = |c: &mut Canvas, x: i64| {
        c.rect(x, 40, x + 6, 63);
    };
    let (mut whole, mut alone, mut beside, mut tall) = (Canvas::new(60, 90), Canvas::new(40, 90), Canvas::new(60, 90), Canvas::new(60, 90));
    g(&mut whole, 10);
    ear(&mut whole, 21);
    ear(&mut alone, 10);
    g(&mut beside, 10);
    ear(&mut beside, 28);
    g(&mut tall, 10);
    stem(&mut tall, 21);
    let model = Templates::new(&["g", "y"]).learn("g", &whole).learn("y", &alone).learn("g", &beside).learn("g", &tall);
    let mut c = Canvas::new(120, 90);
    g(&mut c, 20);
    ear(&mut c, 31);
    let (boxes, _) = c.boxes(SCALE);
    let ordered = seg::order_in_strip(&boxes);
    assert_eq!(ordered, vec![bx(20, 40, 36, 70), bx(31, 40, 37, 46)]);
    let r = reader(&model, &c);
    let reads = r.read(&ordered).unwrap();
    assert_eq!(reads.iter().map(|r| model.names[r.class].as_str()).collect::<Vec<_>>(), ["g", "y"]);
    let (line, reads) = r.join_fragments(ordered, reads, SCALE).unwrap();
    assert_eq!(line, vec![bx(20, 40, 37, 70)]);
    assert_eq!(reads.iter().map(|r| model.names[r.class].as_str()).collect::<Vec<_>>(), ["g"]);
    // The ear set beside the `g`, and a stem too tall to be a piece of it over its columns.
    for (other, tall) in [(38, false), (31, true)] {
        let mut c = Canvas::new(120, 90);
        g(&mut c, 20);
        if tall {
            stem(&mut c, other);
        } else {
            ear(&mut c, other);
        }
        let (boxes, _) = c.boxes(SCALE);
        let ordered = seg::order_in_strip(&boxes);
        assert_eq!(ordered.len(), 2, "{ordered:?}");
        let r = reader(&model, &c);
        let reads = r.read(&ordered).unwrap();
        let (line, _) = r.join_fragments(ordered.clone(), reads, SCALE).unwrap();
        assert_eq!(line, ordered, "at {other}, tall {tall}");
    }
}

/// A frame's side left on a scan (2 × 60 px at a 20 px scale) is no character, and it would join
/// every line beside it; an `l` (3 × 20 px), as thin but one scale tall, stays, and so does a
/// tall bracket (5 × 50 px, ten times taller than wide).
#[test]
fn an_upright_rule_is_not_a_character() {
    let mut c = Canvas::new(120, 100);
    c.rect(10, 20, 12, 80).rect(40, 40, 43, 60).rect(70, 30, 75, 80);
    let (mut boxes, _) = c.boxes(SCALE);
    boxes.sort_by_key(|b| b.x0);
    assert_eq!(boxes, vec![Bx { x0: 40, y0: 40, x1: 43, y1: 60 }, Bx { x0: 70, y0: 30, x1: 75, y1: 80 }]);
}

/// A frame drawn around a header (8 × 4 scales, a 2 px outline) is no glyph, and the letter it
/// holds is read, not dropped as the frame's inner detail. An outlined figurine, as hollow but one
/// scale across, is still one glyph with its inner strokes dropped.
#[test]
fn a_frame_around_text_is_no_glyph_and_its_text_is_read() {
    let mut c = Canvas::new(240, 120);
    c.rect(20, 20, 180, 22).rect(20, 98, 180, 100).rect(20, 20, 22, 100).rect(178, 20, 180, 100);
    c.rect(60, 50, 74, 70);
    // An outlined figurine: a 20 px square ring with a stroke inside.
    c.rect(200, 50, 220, 53).rect(200, 67, 220, 70).rect(200, 50, 203, 70).rect(217, 50, 220, 70).rect(208, 56, 212, 64);
    let (mut boxes, _) = c.boxes(SCALE);
    boxes.sort_by_key(|b| b.x0);
    assert_eq!(boxes, vec![Bx { x0: 60, y0: 50, x1: 74, y1: 70 }, Bx { x0: 200, y0: 50, x1: 220, y1: 70 }]);
    let frames = crate::glyphs::frames(&c.image(), None, Some(SCALE as u32)).unwrap();
    assert_eq!(frames, vec![PixelRect { x0: 20, y0: 20, x1: 180, y1: 100 }]);
}

/// A box with a drop shadow (Pinski's `CHAPTER FOUR`: a 2 px outline, an 8 px edge offset under
/// it and right of it) is inked on 19% of its box, more than a plain frame, and is a frame all
/// the same: no glyph, and the letter it holds is read. A display letter as large and as inked
/// that is no closed box, an `L` (sides open) or an `O` (its bowl inside the band at its
/// diagonals), stays a glyph. (Fails without the ring rule: the box is one glyph and the letter
/// inside it its inner detail.)
#[test]
fn a_box_with_a_drop_shadow_is_a_frame_and_its_text_is_read() {
    let mut c = Canvas::new(480, 140);
    c.rect(20, 20, 180, 22).rect(20, 98, 180, 100).rect(20, 20, 22, 100).rect(178, 20, 180, 100);
    c.rect(28, 100, 188, 108).rect(180, 28, 188, 108);
    c.rect(60, 50, 74, 70);
    // An `L`, 90 px with 10 px strokes: 21% inked.
    c.rect(220, 20, 230, 110).rect(220, 100, 310, 110);
    // An `O`, 90 px across with a 7 px stroke: 22% inked.
    for y in 20..110i64 {
        for x in 340..430i64 {
            let (dx, dy) = (x as f64 + 0.5 - 385.0, y as f64 + 0.5 - 65.0);
            if (38.0..=45.0).contains(&dx.hypot(dy)) {
                c.ink(x, y);
            }
        }
    }
    let (mut boxes, _) = c.boxes(SCALE);
    boxes.sort_by_key(|b| b.x0);
    assert_eq!(
        boxes,
        vec![Bx { x0: 60, y0: 50, x1: 74, y1: 70 }, Bx { x0: 220, y0: 20, x1: 310, y1: 110 }, Bx { x0: 340, y0: 20, x1: 430, y1: 110 }]
    );
    let frames = crate::glyphs::frames(&c.image(), None, Some(SCALE as u32)).unwrap();
    assert_eq!(frames, vec![PixelRect { x0: 20, y0: 20, x1: 188, y1: 108 }]);
}

/// A scan's letter cut at its hairline: the bowl and the stem of a `d`, 1 px apart (0.05 scales),
/// are read as one when the union reads well and the pieces do not. The same pieces at the
/// distance of two letters of a word (3 px, 0.15 scales) are never offered to the arbiter.
#[test]
fn a_letter_cut_at_its_hairline_is_merged() {
    let letter = |c: &mut Canvas, x: i64, gap: i64| {
        c.rect(x, 40, x + 6, 60).rect(x + 6 + gap, 30, x + 9 + gap, 60);
    };
    let mut whole = Canvas::new(40, 90);
    letter(&mut whole, 10, 0);
    let model = Templates::new(&["d", "x"]).learn("d", &whole);
    for (gap, merged) in [(1, true), (3, false)] {
        let mut c = Canvas::new(120, 90);
        letter(&mut c, 20, gap);
        let (boxes, _) = c.boxes(SCALE);
        let ordered = seg::order_in_strip(&boxes);
        assert_eq!(ordered.len(), 2, "cut {gap}: {ordered:?}");
        let out = reader(&model, &c).merge_broken(&ordered, SCALE).unwrap();
        if merged {
            assert_eq!(out, vec![Bx { x0: 20, y0: 30, x1: 30, y1: 60 }], "cut {gap}");
        } else {
            assert_eq!(out, ordered, "cut {gap}");
        }
    }
}

// ---------------------------------------------------------------- corrections

fn read_of(classes: &Classes, text: &str) -> Read {
    let k = classes.names.len();
    let class = classes.of(text).unwrap();
    let mut probs = vec![0.0; k];
    probs[class] = 0.9;
    Read { class, p: 0.9, probs }
}

fn bx(x0: i64, y0: i64, x1: i64, y1: i64) -> Bx {
    Bx { x0, y0, x1, y1 }
}

/// `o` drawn tall is `O`, `O` drawn small is `o`; letters outside `cosuvwxz` keep their case.
/// (Fails with the correction off.)
#[test]
fn case_follows_height() {
    let names = names(&["o", "O", "n", "x", "X", "P"]);
    let classes = Classes::new(&names);
    let texts = ["n", "o", "O", "n", "P", "x"];
    let boxes = [bx(0, 40, 14, 60), bx(18, 30, 32, 60), bx(36, 40, 50, 60), bx(54, 40, 68, 60), bx(72, 40, 86, 60), bx(90, 40, 104, 60)];
    let mut reads: Vec<Read> = texts.iter().map(|t| read_of(&classes, t)).collect();
    fix::case_by_height(&mut reads, &boxes, &classes);
    let got: Vec<&str> = reads.iter().map(|r| classes.text(r.class)).collect();
    assert_eq!(got, vec!["n", "O", "o", "n", "P", "x"]);
}

/// On a line of ascenders (`the White hill`) the median box is as tall as a capital; the x-height
/// is the height of the letters only drawn at it (`e`), so a capital `W` stays one (Ulf the
/// Attacker: `as white`, `ulf`, which the side-to-move words then missed). (Fails with the median
/// of all boxes as the x-height.)
#[test]
fn a_capital_among_ascenders_stays_one() {
    let names = names(&["t", "h", "e", "W", "w", "i", "l"]);
    let classes = Classes::new(&names);
    let texts = ["t", "h", "e", "W", "h", "i", "t", "e", "h", "i", "l", "l"];
    let tall = |x: i64| bx(x, 30, x + 14, 60);
    let short = |x: i64| bx(x, 40, x + 14, 60);
    let boxes = [tall(0), tall(16), short(32), tall(54), tall(70), tall(86), tall(102), short(118), tall(140), tall(156), tall(172), tall(188)];
    let mut reads: Vec<Read> = texts.iter().map(|t| read_of(&classes, t)).collect();
    fix::case_by_height(&mut reads, &boxes, &classes);
    assert_eq!(classes.text(reads[3].class), "W");
}

#[test]
fn stacked_glyphs_take_their_shape_and_square_dots_their_place() {
    let names = names(&["=", ":", ".", "—", "-", "a"]);
    let classes = Classes::new(&names);
    let mut reads: Vec<Read> = ["=", ":", "a"].iter().map(|t| read_of(&classes, t)).collect();
    fix::stacked(&mut reads, &[bx(0, 40, 6, 60), bx(10, 46, 28, 56), bx(30, 40, 44, 60)], &classes);
    assert_eq!(reads.iter().map(|r| classes.text(r.class)).collect::<Vec<_>>(), vec![":", "=", "a"]);
    // A square box on the baseline read as a dash is a dot; a dash at mid height stays.
    let boxes = [bx(0, 40, 14, 60), bx(18, 54, 24, 60), bx(28, 48, 34, 53), bx(38, 40, 52, 60)];
    let mut reads: Vec<Read> = ["a", "—", "-", "a"].iter().map(|t| read_of(&classes, t)).collect();
    fix::square_dots(&mut reads, &boxes, &classes);
    assert_eq!(reads.iter().map(|r| classes.text(r.class)).collect::<Vec<_>>(), vec!["a", ".", "-", "a"]);
}

#[test]
fn ovals_in_numbers_are_zeros_and_castling_is_read() {
    let names = names(&["1", "o", "O", "0", "-", ".", "a", "!"]);
    let classes = Classes::new(&names);
    let word = |s: &str| s.chars().map(|c| read_of(&classes, &c.to_string())).collect::<Vec<_>>();
    let mut reads = [word("1o"), word("o-o!"), word("ao"), word("O.O.O")].concat();
    let ranges = [(0, 2), (2, 6), (6, 8), (8, 13)];
    fix::numbers(&mut reads, &ranges, &classes);
    let text: String = reads.iter().map(|r| classes.text(r.class)).collect();
    assert_eq!(text, "100-0!ao0-0-0");
}

/// Castling after its move number in one token is read too: `19.0.0` (Ulf the Attacker, p. 100,
/// the dash read as a full stop) is `19.0-0`, and `20...0.0.0` is `20...0-0-0`. A number of
/// four digits before it is no move number. (Fails with the number not skipped.)
#[test]
fn castling_after_its_move_number_is_read() {
    let names = names(&["1", "2", "9", "0", "o", "-", "."]);
    let classes = Classes::new(&names);
    let word = |s: &str| s.chars().map(|c| read_of(&classes, &c.to_string())).collect::<Vec<_>>();
    let mut reads = [word("19.0.0"), word("20...o.0.0"), word("1990.0.0")].concat();
    let ranges = [(0, 6), (6, 16), (16, 24)];
    fix::numbers(&mut reads, &ranges, &classes);
    let text: String = reads.iter().map(|r| classes.text(r.class)).collect();
    assert_eq!(text, "19.0-020...0-0-01990.0.0");
}

#[test]
fn words_split_at_wide_gaps_but_marks_stick() {
    let names = names(&["a", "!", "?"]);
    let classes = Classes::new(&names);
    let boxes = [bx(0, 40, 10, 60), bx(12, 40, 22, 60), bx(40, 40, 50, 60), bx(58, 40, 62, 60)];
    let reads: Vec<Read> = ["a", "a", "a", "!"].iter().map(|t| read_of(&classes, t)).collect();
    assert_eq!(fix::words(&boxes, &reads, &classes), vec![(0, 2), (2, 4)]);
    assert!(fix::words(&[], &[], &classes).is_empty());
}

/// A narrow `1` among figures of one advance is no word gap (`1970`, `Game 18`, read `1 970` and
/// `Game 1 8` on Ulf the Attacker's pages), while a space between figures still is. (Fails with
/// the gap between figures measured on their ink.)
#[test]
fn a_narrow_one_stays_in_its_number() {
    let names = names(&["1", "9", "7", "0", "a"]);
    let classes = Classes::new(&names);
    // `a 1970 a 1 0`: figures 25 wide and 6 apart, the `1` 15 wide set 12 from the next figure
    // (its 5 of sidebearing beside the figure's), a space of 25; the word gap limit is 10.5.
    let boxes = [
        bx(0, 40, 25, 60),
        bx(50, 40, 65, 60),
        bx(77, 40, 102, 60),
        bx(108, 40, 133, 60),
        bx(139, 40, 164, 60),
        bx(189, 40, 214, 60),
        bx(239, 40, 254, 60),
        bx(287, 40, 312, 60),
    ];
    let reads: Vec<Read> = ["a", "1", "9", "7", "0", "a", "1", "0"].iter().map(|t| read_of(&classes, t)).collect();
    assert_eq!(fix::words(&boxes, &reads, &classes), vec![(0, 1), (1, 5), (5, 6), (6, 7), (7, 8)]);
    // An oval and a bar beside a figure are figures, whatever they read as (`105` read `1o5`).
    let (names, figures) = (self::names(&["1", "9", "7", "0", "a", "o", "l"]), ["a", "l", "9", "o", "7", "a", "1", "0"]);
    let shaped = Classes::new(&names);
    let reads: Vec<Read> = figures.iter().map(|t| read_of(&shaped, t)).collect();
    assert_eq!(fix::words(&boxes, &reads, &shaped), vec![(0, 1), (1, 5), (5, 6), (6, 7), (7, 8)]);
    // A square's rank before a space stays apart: `d1 0-0` (Hawkins 2012 p. 98 read `d10-0`).
    let reads: Vec<Read> = ["a", "1", "9", "7", "0", "a", "1", "0"].iter().map(|t| read_of(&classes, t)).collect();
    let mut square = boxes;
    square[6] = bx(220, 40, 235, 60);
    square[7] = bx(247, 40, 272, 60);
    assert_eq!(fix::words(&square, &reads, &classes), vec![(0, 1), (1, 5), (5, 7), (7, 8)]);
}

fn gw(text: &str, x0: u32, x1: u32) -> GlyphWord {
    let rect = PixelRect { x0, y0: 40, x1, y1: 60 };
    let glyphs = text.chars().map(|c| Glyph { rect, text: c.to_string(), p: 0.9, alternatives: Vec::new(), margin: 0.5 }).collect();
    GlyphWord { text: text.to_owned(), rect, glyphs }
}

/// `1 9...♕xf4` is move 19 split by the segmentation; prose (`In 1 9`) is never joined.
/// (Fails with the join off.)
#[test]
fn a_split_move_number_is_joined_on_notation_lines_only() {
    let mut words = vec![gw("1", 0, 10), gw("9...♕xf4", 14, 90), gw("e5", 100, 120)];
    fix::join_move_numbers(&mut words);
    assert_eq!(words.iter().map(|w| w.text.as_str()).collect::<Vec<_>>(), vec!["19...♕xf4", "e5"]);
    assert_eq!(words[0].rect, PixelRect { x0: 0, y0: 40, x1: 90, y1: 60 });
    assert_eq!(words[0].glyphs.len(), 9);
    let mut prose = vec![gw("In", 0, 20), gw("1", 30, 40), gw("9", 44, 54), gw("games", 60, 120)];
    fix::join_move_numbers(&mut prose);
    assert_eq!(prose.len(), 4);
    // The `0` of `10` read as a letter once a scan cut it and the book's wide figures set it off.
    let mut oval = vec![gw("1", 0, 10), gw("O...♕e7", 16, 90), gw("1", 100, 110), gw("O", 116, 126), gw("♘xc4", 130, 160)];
    fix::join_move_numbers(&mut oval);
    assert_eq!(oval.iter().map(|w| w.text.as_str()).collect::<Vec<_>>(), vec!["10...♕e7", "10", "♘xc4"]);
    assert_eq!(oval[0].glyphs.iter().map(|g| g.text.as_str()).collect::<String>(), "10...♕e7");
    // Castling after a number stays apart: `5 O-O` is move 5.
    let mut castle = vec![gw("5", 0, 10), gw("O-O", 16, 50), gw("♘f6", 60, 90)];
    fix::join_move_numbers(&mut castle);
    assert_eq!(castle.len(), 3);
    // Four digits are a year, not a move number.
    let mut year = vec![gw("1", 0, 10), gw("984", 14, 50), gw("♘f3", 60, 90)];
    fix::join_move_numbers(&mut year);
    assert_eq!(year.len(), 3);
}

/// A move number opening a bracket splits the same way: `(1 7...♘xd5` is `(17...♘xd5` (Ulf the
/// Attacker, p. 104). A bracket with more than one digit before the space is left alone. (Fails
/// with only a lone digit joined.)
#[test]
fn a_split_move_number_after_a_bracket_is_joined() {
    let mut words = vec![gw("17...c6", 0, 60), gw("(1", 70, 84), gw("7...♘xd5", 88, 150), gw("18.exd5", 160, 220)];
    fix::join_move_numbers(&mut words);
    assert_eq!(words.iter().map(|w| w.text.as_str()).collect::<Vec<_>>(), vec!["17...c6", "(17...♘xd5", "18.exd5"]);
    let mut two = vec![gw("(12", 0, 30), gw("3...♘xd5", 34, 90)];
    fix::join_move_numbers(&mut two);
    assert_eq!(two.len(), 2);
}

/// A `u` between a file, a rank or a figurine and a square is the capture's `x`, in a pair class
/// (`gu` for a glued `gx`) as alone; prose and a `u` before no square keep theirs. (Fails with
/// the correction off.)
#[test]
fn a_u_before_a_square_is_the_captures_x() {
    let mut glued = gw("f6", 30, 50);
    glued.glyphs.insert(0, Glyph { text: "gu".into(), ..glued.glyphs[0].clone() });
    glued.text = "guf6".into();
    let mut words = vec![glued, gw("♘uf3", 60, 100), gw("15", 110, 130), gw("guf4!", 140, 190), gw("Nbud2", 200, 260)];
    let prose = ["gume", "Bauhaus", "guf", "u5", "plug4"];
    words.extend(prose.iter().enumerate().map(|(i, t)| gw(t, 300 + i as u32 * 60, 340 + i as u32 * 60)));
    fix::capture_x(&mut words);
    let texts: Vec<&str> = words.iter().map(|w| w.text.as_str()).collect();
    assert_eq!(texts[..5], ["gxf6", "♘xf3", "15", "gxf4!", "Nbxd2"]);
    assert_eq!(texts[5..], prose);
    assert_eq!(words[0].glyphs.iter().map(|g| g.text.as_str()).collect::<Vec<_>>(), ["gx", "f", "6"]);
    assert!(words.iter().all(|w| w.text == w.glyphs.iter().map(|g| g.text.as_str()).collect::<String>()));
}

/// The texts `rule` makes of `words`.
fn mended(rule: fn(&mut [GlyphWord]), words: &[&str]) -> Vec<String> {
    let mut words: Vec<GlyphWord> = words.iter().map(|w| gw(w, 0, 90)).collect();
    rule(&mut words);
    for w in &words {
        assert_eq!(w.text, w.glyphs.iter().map(|g| g.text.as_str()).collect::<String>(), "the word and its glyphs agree");
    }
    words.into_iter().map(|w| w.text).collect()
}

/// A lone `1` or `0` in a word of prose is the letter of its shape; numbers, moves, ordinals and
/// results keep theirs. (Fails with the rule off.)
#[test]
fn a_digit_among_the_letters_of_a_word_is_a_letter() {
    let prose = ["simu1taneous", "Dub0v", "B1ack.s", "1oses,", "wil1"];
    assert_eq!(mended(fix::digits_in_words, &prose), ["simultaneous", "Dubov", "Black.s", "loses,", "will"]);
    let kept = ["R1e2", "b1c3", "1st", "1.e4", "1-0", "♘1d2", "10th", "x11yz", "1rst", "0pen", "♖1xe2"];
    assert_eq!(mended(fix::digits_in_words, &kept), kept);
}

/// A piece's move whose square a scan broke is put back together, its glyph over both parts; words
/// without a figurine and whole moves stay. (Fails with any of its cases off.)
#[test]
fn a_square_a_scan_broke_is_put_together() {
    let broken = ["♘(14", "♗x(l5", "♕(]8+", "♗1)6", "♖l)8", "♘:15", "♗,d3", "♗d.3", "♘.xe5", "1.3♗d3"];
    let whole = ["♘d4", "♗xd5", "♕d8+", "♗b6", "♖b8", "♘a5", "♗d3", "♗d3", "♘xe5", "13♗d3"];
    assert_eq!(mended(fix::broken_squares, &broken), whole);
    let kept = ["(14", "1)6", "♘e5.", "1.♘f3", "1...♘f6", "♗d3,", "♘(a4)", "♘e5.3", "10.♗d3", "b.3♗", "12.3♗d3"];
    assert_eq!(mended(fix::broken_squares, &kept), kept);
    let mut words = vec![gw("♘(14", 0, 40)];
    if let Some(w) = words.first_mut() {
        for (i, g) in w.glyphs.iter_mut().enumerate() {
            (g.rect.x0, g.rect.x1) = (i as u32 * 10, i as u32 * 10 + 8);
        }
    }
    fix::broken_squares(&mut words);
    assert_eq!(words[0].glyphs.iter().map(|g| (g.rect.x0, g.rect.x1)).collect::<Vec<_>>(), [(0, 8), (10, 28), (30, 38)]);
}

/// A `c` with the right end of an `e`'s bar still under its arch is an `e`; a plain `c`, one that
/// ends in a ball, and one whose widest row is at its foot are not. (Fails with the rule off.)
#[test]
fn a_c_with_the_end_of_a_bar_is_an_e() {
    let names = names(&["c", "e", "o"]);
    let classes = Classes::new(&names);
    let b = bx(20, 30, 44, 60);
    let read = |parts: &[(i64, i64, i64, i64)], text: &str| {
        let mut c = Canvas::new(80, 90);
        c.rect(20, 30, 24, 60).rect(20, 30, 44, 33).rect(20, 57, 44, 60);
        for &(x0, y0, x1, y1) in parts {
            c.rect(x0, y0, x1, y1);
        }
        let mut reads = vec![read_of(&classes, text)];
        fix::lost_bars(&mut reads, &[b], &c.bin(), &classes);
        (classes.text(reads[0].class).to_owned(), reads[0].p)
    };
    let (stroke, bar) = ((41, 33, 44, 40), (34, 40, 44, 42));
    assert_eq!(read(&[stroke, bar], "c"), ("e".to_owned(), 0.9));
    assert_eq!(read(&[stroke, bar], "o").0, "o");
    assert_eq!(read(&[stroke], "c").0, "c");
    // A ball: the widest rows are above the last.
    assert_eq!(read(&[(37, 33, 44, 40), (41, 40, 44, 42)], "c").0, "c");
    // Too low for a bar, and too little of one.
    assert_eq!(read(&[(41, 33, 44, 52), (34, 52, 44, 54)], "c").0, "c");
    assert_eq!(read(&[stroke, (39, 40, 44, 42)], "c").0, "c");
    assert_eq!(read(&[(42, 33, 44, 40), (39, 40, 44, 42)], "c").0, "c");
    // A ball that narrows.
    assert_eq!(read(&[(42, 33, 44, 35), (36, 35, 44, 38), (37, 38, 44, 41)], "c").0, "c");
}

/// An `x` with a speck over it stands as tall as a capital and the case by height makes it `X`
/// (Hawkins 2012 p. 98: `♘Xh1`); between a figurine or a file and a square it is the capture's
/// `x` too. A capital `X` elsewhere stays. (Fails with only `u` read so.)
#[test]
fn a_capital_x_before_a_square_is_the_captures_x() {
    let mut words = vec![gw("♘Xh1", 0, 40), gw("eXd5", 50, 90), gw("XIV", 100, 130), gw("Xa", 140, 160)];
    fix::capture_x(&mut words);
    assert_eq!(words.iter().map(|w| w.text.as_str()).collect::<Vec<_>>(), ["♘xh1", "exd5", "XIV", "Xa"]);
}

/// A `C` between a figurine, a piece letter or a capture's `x` and a rank is the file `c`
/// (*Meu Sistema*: `1...♔C7`); a capital `C` in prose or before no rank stays. (Fails without the
/// rule.)
#[test]
fn a_capital_c_before_a_rank_is_the_file() {
    let mut words = vec![gw("1...♔C7", 0, 60), gw("NxC3", 70, 110), gw("RC1", 120, 150), gw("C3PO", 160, 200), gw("♔Ca", 210, 240)];
    fix::capture_x(&mut words);
    assert_eq!(words.iter().map(|w| w.text.as_str()).collect::<Vec<_>>(), ["1...♔c7", "Nxc3", "Rc1", "C3PO", "♔Ca"]);
}

#[test]
fn notation_is_told_from_prose() {
    for w in ["♘f3", "exd5", "O-O", "0-0-0", "24", "24...", "19.", "!?", "+-", "±", "e8=Q+", "Nf3"] {
        assert!(notation::is_notation(w), "{w}");
    }
    for w in ["the", "If", "Hübner", "1984a", "", "(and", "x", "wins"] {
        assert!(!notation::is_notation(w), "{w}");
    }
    // A figurine after a letter is a misread prose digraph (German `ch` as `♔`), not a piece.
    for w in ["g1ei♔e", "s♔wierig", "M♘lich", "Lãufer"] {
        assert!(!notation::is_notation(w), "{w}");
    }
    // A figurine after a move number, a bracket or at the start still is.
    for w in ["12.♘f3", "(♖d1", "♔g2", "e8♕"] {
        assert!(notation::is_notation(w), "{w}");
    }
}

// ---------------------------------------------------------------- whole reader

#[test]
fn reads_a_drawn_line_into_words_with_alternatives() {
    let model = blob_and_x();
    let mut c = Canvas::new(200, 90);
    blob(&mut c, 10);
    ex(&mut c, 34);
    blob(&mut c, 90);
    let lines = read(&c.image(), None, None, &model, &GlyphOptions::default()).unwrap();
    assert_eq!(lines.len(), 1);
    assert_eq!(lines[0].text(), "Fx F");
    let g = &lines[0].words[0].glyphs[0];
    assert_eq!(g.text, "F");
    assert_eq!(g.alternatives.first().map(|a| a.text.as_str()), Some("F"));
    assert!(g.alternatives.len() <= MAX_ALTERNATIVES && g.alternatives.iter().all(|a| a.p >= MIN_ALTERNATIVE_P));
    assert!((0.0..=1.0).contains(&g.margin) && g.margin > 0.5, "{}", g.margin);
    // A region reads only what it covers, with boxes in the image's pixels.
    let region = PixelRect { x0: 80, y0: 0, x1: 200, y1: 90 };
    let lines = read(&c.image(), Some(region), Some(30), &model, &GlyphOptions::default()).unwrap();
    assert_eq!(lines[0].text(), "F");
    assert_eq!(lines[0].words[0].rect, PixelRect { x0: 90, y0: 30, x1: 110, y1: 60 });
}

#[test]
fn empty_blank_and_huge_inputs_are_values_not_panics() {
    let model = blob_and_x();
    let opts = GlyphOptions::default();
    let blank = GrayImage::new(50, 20, vec![255; 1000]).unwrap();
    assert!(read(&blank, None, None, &model, &opts).unwrap().is_empty());
    let black = GrayImage::new(50, 20, vec![0; 1000]).unwrap();
    assert!(read(&black, None, None, &model, &opts).is_ok());
    let dot = GrayImage::new(1, 1, vec![0]).unwrap();
    assert!(read(&dot, None, None, &model, &opts).is_ok());
    let outside = PixelRect { x0: 500, y0: 500, x1: 900, y1: 900 };
    assert!(read(&blank, Some(outside), None, &model, &opts).unwrap().is_empty());
    let inverted = PixelRect { x0: 40, y0: 10, x1: 10, y1: 5 };
    assert!(read(&blank, Some(inverted), None, &model, &opts).unwrap().is_empty());
    assert_eq!(text_scale(&blank, &[]).unwrap(), None);
    // Larger than the cap: refused before any work, for a whole image or a region of it.
    let huge = GrayImage::new(8000, 5001, vec![255; 8000 * 5001]).unwrap();
    assert!(matches!(read(&huge, None, None, &model, &opts), Err(GlyphError::TooLarge { .. })));
    assert!(matches!(text_scale(&huge, &[]), Err(GlyphError::TooLarge { .. })));
    assert!(read(&huge, Some(PixelRect { x0: 0, y0: 0, x1: 100, y1: 100 }), None, &model, &opts).unwrap().is_empty());
    // Speckle of single pixels: dust, left out without counting (plan A9-V2); no text in it.
    let side = 320usize;
    let speckle: Vec<u8> = (0..side * side).map(|i| if (i % side).is_multiple_of(2) && (i / side).is_multiple_of(2) { 0 } else { 255 }).collect();
    let speckle = GrayImage::new(side as u32, side as u32, speckle).unwrap();
    assert!(read(&speckle, None, None, &model, &opts).unwrap().is_empty());
    // More components above the dust floor than any text region holds: no text at all.
    let side = 2200usize;
    let coarse: Vec<u8> = (0..side * side).map(|i| if (i % side) % 3 < 2 && (i / side) % 3 < 2 { 0 } else { 255 }).collect();
    let coarse = GrayImage::new(side as u32, side as u32, coarse).unwrap();
    assert!(matches!(read(&coarse, None, None, &model, &opts), Err(GlyphError::TooManyComponents { .. })));
}

#[test]
fn a_misbehaving_classifier_is_an_error() {
    let mut c = Canvas::new(100, 90);
    blob(&mut c, 10);
    let image = c.image();
    let opts = GlyphOptions::default();
    let none = Fixed { names: Vec::new(), answer: uniform };
    assert!(matches!(read(&image, None, None, &none, &opts), Err(GlyphError::NoClasses)));
    let short = Fixed { names: names(&["a", "b"]), answer: |count, _| vec![0.5; count] };
    assert!(matches!(read(&image, None, None, &short, &opts), Err(GlyphError::Output { .. })));
    // Not-a-number probabilities read as zero rather than poisoning the choice.
    let nan = Fixed { names: names(&["a", "b"]), answer: |count, k| vec![f32::NAN; count * k] };
    let lines = read(&image, None, None, &nan, &opts).unwrap();
    assert!(lines.iter().flat_map(|l| &l.words).flat_map(|w| &w.glyphs).all(|g| g.p == 0.0 && g.margin == 0.0));
}

#[test]
fn the_glyph_model_is_a_classifier() {
    let Some(dir) = crate::models::test_models().unwrap() else { return };
    let models = crate::models::ChessModels::load_from(std::path::Path::new(&dir));
    let model = models.glyphs.loaded().expect("glyph model");
    let mut c = Canvas::new(120, 90);
    plus(&mut c, 20, 33, 18);
    c.rect(20, 55, 38, 58);
    let lines = read(&c.image(), None, Some(25), model, &GlyphOptions::default()).unwrap();
    assert_eq!(lines.len(), 1);
}

// ---------------------------------------------------------------- fusion

fn ow(text: &str, x0: u32, x1: u32) -> OcrWord {
    OcrWord { text: text.to_owned(), rect: PixelRect { x0, y0: 40, x1, y1: 60 } }
}

fn line(words: Vec<GlyphWord>) -> GlyphLine {
    let rect = words.iter().map(|w| w.rect).reduce(union_rect).unwrap_or_default();
    GlyphLine { words, rect }
}

/// Prose goes to the OCR, notation to the glyph reader, a number both read alike keeps the OCR's spacing,
/// and an accent the OCR could not read comes from the glyphs. (Fails with routing inverted.)
#[test]
fn fusion_routes_notation_to_glyphs_and_prose_to_the_ocr() {
    let ocr = [ow("If", 0, 20), ow("37", 30, 50), ow("Bb7+", 60, 110), ow("there", 120, 170), ow("1984", 180, 230), ow("H?bner", 240, 300)];
    let glyphs = line(vec![
        gw("lf", 0, 20),
        gw("37", 30, 50),
        gw("♖b7+", 60, 110),
        gw("thero", 120, 170),
        gw("1", 180, 190),
        gw("984", 196, 230),
        gw("Hübner", 240, 300),
    ]);
    let fused = fuse_line(&ocr, std::slice::from_ref(&glyphs));
    assert_eq!(fused.text(), "If 37 ♖b7+ there 1984 Hübner");
    let src: Vec<WordSource> = fused.words.iter().map(|w| w.source).collect();
    use WordSource::{Glyphs as G, Ocr as O};
    assert_eq!(src, vec![O, O, G, O, O, G]);
    assert_eq!(fused.words[2].other.as_deref(), Some("Bb7+"));
    assert_eq!(fused.words[3].other.as_deref(), Some("thero"));
    assert!(!fused.words[2].glyphs.is_empty() && fused.words[0].glyphs.is_empty());
    assert_eq!(fused.rect, PixelRect { x0: 0, y0: 40, x1: 300, y1: 60 });
    // A word only one reader saw is kept from it.
    let fused = fuse_line(&[ow("prose", 0, 40)], &[line(vec![gw("♘", 100, 110)])]);
    assert_eq!(fused.text(), "prose ♘");
    assert!(fuse_line(&[], &[]).words.is_empty());
}

#[test]
fn fused_lines_read_as_chess_text_like_a_text_layer() {
    let glyphs = line(vec![gw("12.♘f3", 0, 60), gw("e5!", 70, 100)]);
    let fused = fuse_line(&[ow("12.Bf3", 0, 60), ow("e5!", 70, 100), ow("wins", 110, 150)], &[glyphs]);
    let text = to_chess_text(std::slice::from_ref(&fused), 72.0, Some(Lang::En));
    let runs: Vec<ChessRun> = text.lines[0].spans.iter().map(|s| s.run.clone()).collect();
    let mv = |s: &str, t: &str| ChessRun::Move { san: San::read(s, Lang::En).unwrap(), text: t.to_owned(), repaired: None };
    assert_eq!(runs[..3], [ChessRun::MoveNumber { number: 12, black: false }, mv("Nf3", "♘f3"), mv("e5", "e5")]);
    // At 72 DPI a pixel is a point: the boxes carry over.
    let page = to_page_text(&[fused], 72.0);
    assert_eq!(page.glyphs.len(), 6 + 3 + 4);
    assert_eq!(page.glyphs[0].rect, [0.0, 40.0, 60.0, 60.0]);
    assert_eq!(page.space_before.iter().filter(|s| **s).count(), 2);
    // The OCR word's box is shared among its letters, the last one taking the remainder.
    assert_eq!(page.glyphs[9].rect[0], 110.0);
    assert_eq!(page.glyphs[12].rect[2], 150.0);
    assert_eq!((page.glyphs[10].rect[0], page.glyphs[10].rect[2]), (120.0, 130.0));
    // A DPI that cannot convert gives no glyphs, not a panic.
    let bad = FusedLine {
        words: vec![FusedWord { text: "a".into(), rect: PixelRect::default(), source: WordSource::Ocr, glyphs: Vec::new(), other: None }],
        rect: PixelRect::default(),
    };
    assert!(to_page_text(&[bad], 0.0).glyphs.is_empty());
}

/// A run is bold where a word measured bold lies under at least half of it at its height: the
/// glyph reader's bold `e5` makes the move bold, the number and the prose beside it stay regular.
/// (Fails with the runs left as the text reads them.)
#[test]
fn runs_under_bold_words_are_bold() {
    let glyphs = line(vec![gw("12.♘f3", 0, 60), gw("e5", 70, 100), gw("wins", 110, 150)]);
    let mut text = to_chess_text(&glyphs_only(&[glyphs]), 72.0, Some(Lang::En));
    let bold = [ViewRect { x0: 70.0, y0: 40.0, x1: 100.0, y1: 60.0 }];
    crate::glyphs::fuse::set_bold(&mut text, &bold);
    let weights: Vec<(String, bool)> = text.lines[0].spans.iter().map(|s| (format!("{:?}", s.run), s.bold)).collect();
    assert!(weights.iter().any(|(r, b)| r.contains("e5") && *b), "{weights:?}");
    assert!(weights.iter().filter(|(r, _)| !r.contains("e5")).all(|(_, b)| !b), "{weights:?}");
    // A box above the line, or none, marks nothing.
    let mut again = to_chess_text(&glyphs_only(&[line(vec![gw("e5", 70, 100)])]), 72.0, Some(Lang::En));
    crate::glyphs::fuse::set_bold(&mut again, &[ViewRect { x0: 70.0, y0: 0.0, x1: 100.0, y1: 20.0 }]);
    crate::glyphs::fuse::set_bold(&mut again, &[]);
    assert!(again.lines.iter().flat_map(|l| &l.spans).all(|s| !s.bold));
}

/// A recognised glyph's box is its ink (`a` half the height of `h`), but on the page text every
/// glyph spans its line, as a text layer's glyphs span the font: the layout measures word gaps
/// and gutters against glyph height.
#[test]
fn page_text_glyphs_span_their_line() {
    let glyph = |c: &str, x0: u32, y0: u32| Glyph {
        rect: PixelRect { x0, y0, x1: x0 + 8, y1: 60 },
        text: c.into(),
        p: 0.9,
        alternatives: Vec::new(),
        margin: 0.5,
    };
    let word = FusedWord {
        text: "ah".into(),
        rect: PixelRect { x0: 0, y0: 40, x1: 16, y1: 60 },
        source: WordSource::Glyphs,
        glyphs: vec![glyph("a", 0, 50), glyph("h", 8, 40)],
        other: None,
    };
    let fused = FusedLine { words: vec![word], rect: PixelRect { x0: 0, y0: 38, x1: 16, y1: 62 } };
    let page = to_page_text(&[fused], 72.0);
    assert!(page.glyphs.iter().all(|g| g.rect[1] == 38.0 && g.rect[3] == 62.0), "{:?}", page.glyphs.iter().map(|g| g.rect).collect::<Vec<_>>());
    assert_eq!((page.glyphs[0].rect[0], page.glyphs[0].rect[2]), (0.0, 8.0), "the horizontal box is the glyph's");
}

// ---------------------------------------------------------------- properties

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// Breaking any boxes into lines never panics, and gives back only boxes it was given, each
    /// at most once.
    #[test]
    fn lines_of_arbitrary_boxes_are_the_boxes(
        raw in proptest::collection::vec((-50i64..3000, -50i64..3000, 0i64..120, 0i64..120), 0..300),
        scale in -5i64..60,
    ) {
        let boxes: Vec<Bx> = raw.iter().map(|&(x, y, w, h)| bx(x, y, x + w, y + h)).collect();
        let lines = seg::lines(&boxes, scale);
        let mut left = boxes.clone();
        for b in lines.iter().flatten() {
            let at = left.iter().position(|o| o == b);
            prop_assert!(at.is_some(), "{b:?} was not given, or came back twice");
            if let Some(i) = at {
                left.swap_remove(i);
            }
        }
    }

    /// No image, region or scale makes the reader panic.
    #[test]
    fn reading_random_images_never_panics(
        w in 1u32..48, h in 1u32..48,
        seed in proptest::collection::vec(any::<u8>(), 48 * 48),
        region in proptest::option::of((0u32..60, 0u32..60, 0u32..60, 0u32..60)),
        scale in proptest::option::of(0u32..80),
        sparse in any::<bool>(),
    ) {
        let n = (w * h) as usize;
        let px: Vec<u8> = seed.iter().take(n).map(|v| if sparse { if *v < 40 { 0 } else { 255 } } else { *v }).collect();
        let image = GrayImage::new(w, h, px).unwrap();
        let region = region.map(|(x0, y0, x1, y1)| PixelRect { x0, y0, x1, y1 });
        let model = Fixed { names: names(&["a", "0", "o", "O", "=", ":", "-", ".", "♘"]), answer: |count, k| (0..count * k).map(|i| ((i * 7919) % 97) as f32 / 97.0).collect() };
        let lines = read(&image, region, scale, &model, &GlyphOptions::default()).unwrap();
        for l in &lines {
            for word in &l.words {
                for g in &word.glyphs {
                    prop_assert!(g.rect.x1 <= w && g.rect.y1 <= h && g.rect.x0 <= g.rect.x1);
                }
            }
        }
        let _ = text_scale(&image, &[PixelRect { x0: 0, y0: 0, x1: w / 2, y1: h }]);
    }

    /// No pair of word lists makes the fusion panic, and it keeps every word one reader saw.
    #[test]
    fn fusing_random_words_never_panics(
        ocr in proptest::collection::vec(("[a-z?0-9♘]{0,6}", 0u32..400, 0u32..60), 0..8),
        glyph in proptest::collection::vec(("[a-z0-9♘.!?+-]{1,6}", 0u32..400, 0u32..60), 0..8),
    ) {
        let ocr: Vec<OcrWord> = ocr.into_iter().map(|(t, x, w)| ow(&t, x, x + w)).collect();
        let glyphs = line(glyph.into_iter().map(|(t, x, w)| gw(&t, x, x + w)).collect());
        let fused = fuse_line(&ocr, std::slice::from_ref(&glyphs));
        prop_assert!(fused.words.len() <= ocr.len() + glyphs.words.len());
        let _ = to_chess_text(&[fused], 300.0, None);
    }

    #[test]
    fn notation_rules_never_panic(s in "\\PC{0,24}") {
        for rule in [fix::broken_squares, fix::digits_in_words] {
            rule(&mut [gw(&s, 0, 40)]);
        }
        let _ = notation::is_notation(&s);
        let _ = notation::has_move(&notation::fold(&s));
    }
}

/// A line of `(height, count)` glyphs, each its own word.
fn line_of(heights: &[(u32, usize)]) -> GlyphLine {
    let words: Vec<GlyphWord> = heights
        .iter()
        .flat_map(|&(h, n)| std::iter::repeat_n(h, n))
        .enumerate()
        .map(|(i, h)| {
            let x0 = u32::try_from(i).unwrap() * 20;
            let rect = PixelRect { x0, y0: 100 - h, x1: x0 + 12, y1: 100 };
            GlyphWord { text: "a".into(), rect, glyphs: vec![Glyph { rect, text: "a".into(), p: 0.9, alternatives: Vec::new(), margin: 0.5 }] }
        })
        .collect();
    GlyphLine { words, rect: PixelRect { x0: 0, y0: 60, x1: 400, y1: 100 } }
}

/// A line's height is its capitals' and ascenders': a line of prose (mostly x-height letters, a
/// few ascenders, a comma) and a line of moves (digits and figurines, all capital height) of one
/// size measure alike; a title set larger measures larger; an empty line has none. (Fails with
/// the median: the prose line measures its x-height, 20 against 30.)
#[test]
fn a_lines_height_is_its_capitals_whatever_it_holds() {
    let prose = line_of(&[(6, 2), (20, 22), (30, 9), (38, 1)]);
    let moves = line_of(&[(30, 14), (8, 3)]);
    let title = line_of(&[(30, 10), (45, 6)]);
    assert_eq!(prose.height(), Some(30));
    assert_eq!(moves.height(), Some(30));
    assert_eq!(title.height(), Some(45));
    assert_eq!(line_of(&[]).height(), None);
    assert_eq!(line_of(&[(0, 3)]).height(), None, "glyphs without height");
}

/// `n` letters drawn on `c` from `x`, top `y`, each two upright stems `stem` px wide and 20 px
/// tall, every 16 px; and the glyph reader's word for them.
fn stems(c: &mut Canvas, x: u32, y: u32, n: u32, stem: u32) -> GlyphWord {
    let glyphs: Vec<Glyph> = (0..n)
        .map(|i| {
            let x0 = x + i * 16;
            let (a, b) = (i64::from(x0), i64::from(x0 + stem + 3));
            c.rect(a, i64::from(y), a + i64::from(stem), i64::from(y + 20)).rect(b, i64::from(y), b + i64::from(stem), i64::from(y + 20));
            let rect = PixelRect { x0, y0: y, x1: x0 + 2 * stem + 3, y1: y + 20 };
            Glyph { rect, text: "n".into(), p: 0.9, alternatives: Vec::new(), margin: 0.5 }
        })
        .collect();
    let rect = glyphs.iter().map(|g| g.rect).reduce(union_rect).unwrap();
    GlyphWord { text: "n".repeat(n as usize), rect, glyphs }
}

fn line_of_words(words: Vec<GlyphWord>) -> GlyphLine {
    let rect = words.iter().map(|w| w.rect).reduce(union_rect).unwrap();
    GlyphLine { words, rect }
}

/// Words set in bold among the body's: stems 4 px wide against the body's 3 (1.27 times its
/// stroke: a short bold move on Ulf the Attacker's pages measured 1.25 to 1.3) and 5 px (1.5) are
/// found. A lone bold glyph says too little, and figurines are not measured (an outline figurine
/// is thin in a bold line too). (Fails with the headings' ratio: the 4 px word.)
#[test]
fn words_set_in_bold_are_found() {
    let mut c = Canvas::new(700, 120);
    let mut words: Vec<GlyphWord> = (0..6).map(|i| stems(&mut c, 10 + i * 70, 10, 4, 3)).collect();
    let short_bold = stems(&mut c, 10, 50, 2, 4);
    let bold = stems(&mut c, 80, 50, 3, 5);
    let lone = stems(&mut c, 160, 50, 1, 5);
    let mut figurines = stems(&mut c, 200, 50, 3, 5);
    for g in &mut figurines.glyphs {
        g.text = "♘".into();
    }
    words.extend([short_bold.clone(), bold.clone(), lone, figurines]);
    let lines = vec![line_of_words(words)];
    let found = crate::glyphs::bold_words(&c.image(), &lines).unwrap();
    assert_eq!(found, vec![short_bold.rect, bold.rect]);
    assert!(crate::glyphs::bold_words(&c.image(), &[]).unwrap().is_empty());
}

/// A heading set at the body's size in bold (stems 5 px wide against the body's 3: 1.5 times the
/// stroke) with a blank line above it is found, as its own run when a line of the other column
/// stands beside it. A bold line inside a paragraph (at the leading under the line before), the
/// last line of the column and the first one (a running head) are none, nor is a bold run of two
/// glyphs. Two bold lines one under the other at the leading are one heading, and four are a
/// paragraph set in bold. (Fails with the gap above not asked for: the bold line in the
/// paragraph; without the runs: the heading, measured with the other column's line beside it.)
#[test]
fn a_bolder_line_standing_alone_is_a_heading() {
    let mut c = Canvas::new(500, 640);
    let mut lines = Vec::new();
    let body = |c: &mut Canvas, y: u32| line_of_words(vec![stems(c, 20, y, 15, 3)]);
    lines.push(line_of_words(vec![stems(&mut c, 20, 10, 8, 5)]));
    for y in [50, 80] {
        lines.push(body(&mut c, y));
    }
    // The heading, with the other column's line beside it.
    lines.push(line_of_words(vec![stems(&mut c, 20, 140, 6, 5), stems(&mut c, 300, 140, 10, 3)]));
    for y in [170, 200] {
        lines.push(body(&mut c, y));
    }
    // Bold at the leading: a main line in a paragraph.
    lines.push(line_of_words(vec![stems(&mut c, 20, 230, 6, 5)]));
    lines.push(body(&mut c, 260));
    // A bold pair of glyphs alone.
    lines.push(line_of_words(vec![stems(&mut c, 20, 320, 2, 5)]));
    lines.push(body(&mut c, 350));
    // A title on two lines.
    lines.push(line_of_words(vec![stems(&mut c, 20, 410, 6, 5)]));
    lines.push(line_of_words(vec![stems(&mut c, 20, 440, 4, 5)]));
    lines.push(body(&mut c, 470));
    // Bold alone at the column's foot.
    lines.push(line_of_words(vec![stems(&mut c, 20, 560, 6, 5)]));
    let found = crate::glyphs::bolder_lines(&c.image(), &lines, &[]).unwrap();
    assert_eq!(
        found,
        vec![PixelRect { x0: 20, y0: 140, x1: 20 + 5 * 16 + 13, y1: 160 }, PixelRect { x0: 20, y0: 410, x1: 20 + 5 * 16 + 13, y1: 460 }]
    );

    // Four bold lines at the leading are a paragraph set in bold.
    let mut c = Canvas::new(500, 400);
    let mut lines = vec![body(&mut c, 20)];
    lines.extend([80, 110, 140, 170].map(|y| line_of_words(vec![stems(&mut c, 20, y, 6, 5)])));
    lines.push(body(&mut c, 200));
    assert!(crate::glyphs::bolder_lines(&c.image(), &lines, &[]).unwrap().is_empty());
    assert!(crate::glyphs::bolder_lines(&c.image(), &[], &[]).unwrap().is_empty());

    // A bold caption under a board and one over another, each with a blank space on its other
    // side: the board's captions, not headings, with a speck between the first and its board.
    // (Fails without the boards: both; with the speck a line: the first.)
    let mut c = Canvas::new(500, 600);
    let mut lines = vec![body(&mut c, 20)];
    // A speck between the board and its caption is no line.
    lines.push(line_of_words(vec![stems(&mut c, 100, 196, 1, 3)]));
    lines.push(line_of_words(vec![stems(&mut c, 20, 250, 6, 5)]));
    lines.push(body(&mut c, 300));
    lines.push(line_of_words(vec![stems(&mut c, 20, 360, 6, 5)]));
    lines.push(body(&mut c, 560));
    let boards = [PixelRect { x0: 20, y0: 50, x1: 200, y1: 190 }, PixelRect { x0: 20, y0: 390, x1: 200, y1: 530 }];
    assert_eq!(crate::glyphs::bolder_lines(&c.image(), &lines, &[]).unwrap().len(), 2);
    assert!(crate::glyphs::bolder_lines(&c.image(), &lines, &boards).unwrap().is_empty());
}

/// A page of `lines` lines of ten letter blocks (14 × 20, every 30 rows from row 40, from x 20)
/// and a halftone of `dot` × `dot` dots every `pitch` pixels over `[x0, x1) × [y0, y1)`.
fn page_with_a_picture(lines: i64, (x0, y0, x1, y1): (i64, i64, i64, i64), dot: i64, pitch: i64) -> Canvas {
    let mut c = Canvas::new(1400, (40 + lines * 30 + 40) as usize);
    for l in 0..lines {
        for k in 0..10 {
            c.rect(20 + k * 18, 40 + l * 30, 20 + k * 18 + 14, 60 + l * 30);
        }
    }
    let mut y = y0;
    while y < y1 {
        let mut x = x0;
        while x < x1 {
            c.rect(x, y, x + dot, y + dot);
            x += pitch;
        }
        y += pitch;
    }
    c
}

/// Plan A9-V2 (A3-02, A3's probe c06): a picture's fine dots beside the text, 22,500 of them,
/// no longer make the page "not text" (it was refused past 20,000 components): they are dust,
/// left out without counting, and the 40 lines are read.
#[test]
fn a_halftone_of_fine_dots_leaves_the_text_read() {
    let model = blob_and_x();
    let c = page_with_a_picture(40, (500, 100, 950, 550), 1, 3);
    let lines = read(&c.image(), None, None, &model, &GlyphOptions::default()).unwrap();
    assert_eq!(lines.len(), 40);
    let ink = PageInk::new(&c.image(), None, None, &[]).unwrap().unwrap();
    assert_eq!((ink.scale(), ink.skipped().len()), (Some(SCALE as u32), 0));
}

/// Plan A9-V2: coarser dots (2 × 2, every 3 pixels, more than [`MAX_COMPONENTS`] of them) are no
/// dust: the strip of the page they fill is left out, and said, and the lines above and below it
/// are read; a line beside the picture goes with it.
#[test]
fn a_halftone_of_coarse_dots_leaves_out_its_strip_only() {
    let model = blob_and_x();
    let (y0, y1) = (400, 880);
    let c = page_with_a_picture(40, (500, y0, 1380, y1), 2, 3);
    let image = c.image();
    let ink = PageInk::new(&image, None, None, &[]).unwrap().unwrap();
    let skipped = ink.skipped().to_vec();
    assert_eq!(skipped.len(), 1, "{skipped:?}");
    let strip = skipped[0];
    assert!(strip.y0 <= y0 as u32 && strip.y1 >= y1 as u32 && strip.y1 <= y1 as u32 + 30, "{strip:?}");
    let lines = read_ink(&ink, &model, &GlyphOptions::default()).unwrap();
    let beside = (0..40).filter(|l| {
        let (top, bottom) = (40 + l * 30, 60 + l * 30);
        bottom > i64::from(strip.y0) && top < i64::from(strip.y1)
    });
    assert_eq!(lines.len(), 40 - beside.count());
    assert!(lines.iter().all(|l| l.rect.y1 <= strip.y0 || l.rect.y0 >= strip.y1), "no line read inside the strip");
    assert_eq!(read(&image, None, None, &model, &GlyphOptions::default()).unwrap().len(), lines.len());
}

/// Plan A9-V2: the strips left out are the fewest, densest ones that bring the components under
/// the cap, and every component outside them is kept.
#[test]
fn dense_strips_are_left_out_until_the_cap_holds() {
    let comp = |y0: i64, y1: i64| seg::Comp { b: Bx { x0: 0, y0, x1: 4, y1 }, area: 8, ring: false };
    // Strips: rows 0-9 (3 comps), 20-29 (6), 40-49 (2), with gaps of 10 rows.
    let mut comps: Vec<seg::Comp> = Vec::new();
    for (y, n) in [(0, 3), (20, 6), (40, 2)] {
        for _ in 0..n {
            comps.push(comp(y, y + 10));
        }
    }
    let mut kept = comps.clone();
    assert!(seg::drop_dense_strips(&mut kept, 60, 11, 2).is_empty(), "under the cap");
    assert_eq!(seg::drop_dense_strips(&mut kept, 60, 5, 2), [(20, 30)]);
    assert_eq!(kept.len(), 5);
    // Over the cap alone (6), then the densest left (3) until the cap holds.
    let mut kept = comps.clone();
    assert_eq!(seg::drop_dense_strips(&mut kept, 60, 4, 2), [(0, 10), (20, 30)]);
    assert_eq!(kept.iter().map(|c| c.b.y0).collect::<Vec<_>>(), [40, 40]);
    // Every strip over the cap: none kept.
    let mut kept = comps.clone();
    assert_eq!(seg::drop_dense_strips(&mut kept, 60, 1, 2), [(0, 10), (20, 30), (40, 50)]);
    assert!(kept.is_empty());
    // Gaps of at most `bridge` rows join strips.
    let mut kept = comps.clone();
    assert_eq!(seg::drop_dense_strips(&mut kept, 60, 5, 10), [(0, 50)]);
    assert!(kept.is_empty());
}

/// A classifier whose reading of a cell is a hash of its pixels: deterministic, the same in any
/// batch, and as likely to merge two boxes as not. Counts its calls.
struct Hashed {
    names: Vec<String>,
    calls: std::cell::Cell<usize>,
}

impl Hashed {
    fn new() -> Self {
        Hashed { names: ["a", "b", "(", ")", "-"].iter().map(|s| (*s).to_owned()).collect(), calls: std::cell::Cell::new(0) }
    }
}

impl GlyphClassifier for Hashed {
    fn classes(&self) -> &[String] {
        &self.names
    }
    fn classify(&self, cells: &[f32], count: usize) -> Result<Vec<f32>, crate::models::ModelError> {
        self.calls.set(self.calls.get() + 1);
        let k = self.names.len();
        let mut out = Vec::with_capacity(count * k);
        for cell in cells.chunks(CELL_VALUES).take(count) {
            let mut h: u64 = 0xcbf2_9ce4_8422_2325;
            for v in cell {
                h ^= (v * 255.0).round() as u64;
                h = h.wrapping_mul(0x0000_0100_0000_01b3);
            }
            // Skewed (a fourth power), so a reading is often confident enough to join a pair.
            let raw: Vec<f32> = (0..k).map(|i| (((h >> (i * 7)) & 0x7f) as f32 + 1.0).powi(4)).collect();
            let sum: f32 = raw.iter().sum();
            out.extend(raw.iter().map(|v| v / sum));
        }
        Ok(out)
    }
}

/// A reader of `c` with the hashed classifier.
fn hashed_reader<'a>(model: &'a Hashed, c: &'a Canvas) -> Reader<'a> {
    Reader::new(model, Classes::new(&model.names), c.gray())
}

/// A page of `lines` lines of `per_line` italic strokes (3 pixels wide, slanting a third of a
/// pixel a row over 20 rows) every 8 pixels: each stroke's box overlaps its neighbour's by two
/// columns, as italic letters' do, and no stroke touches another.
fn italic_page(lines: usize, per_line: usize) -> Canvas {
    let mut c = Canvas::new(40 + per_line * 8, 40 + lines * 30 + 20);
    for l in 0..lines {
        let top = 40 + (l * 30) as i64;
        for k in 0..per_line {
            let x0 = 20 + (k * 8) as i64;
            for y in top..top + 20 {
                let o = (top + 20 - y) / 3;
                c.rect(x0 + o, y, x0 + o + 3, y + 1);
            }
        }
    }
    c
}

/// Plan A9-V3 (A3-03): an italic page is read in a handful of model calls, not one for each
/// pair of neighbouring boxes and each line (1,960 calls on A3's page of 40 lines of 60); and
/// what is read is what pair-by-pair reading read.
#[test]
fn an_italic_page_is_read_in_a_handful_of_calls() {
    let model = Hashed::new();
    let c = italic_page(40, 60);
    let lines = read(&c.image(), None, None, &model, &GlyphOptions::default()).unwrap();
    assert!(!lines.is_empty());
    // Each batch and, for its boxes in doubt (the hash is sure of few), a second look.
    assert!(model.calls.get() <= 2 * 10, "{} calls", model.calls.get());
    // The merges are the pair-by-pair ones.
    let r = hashed_reader(&model, &c);
    let comps = seg::components(&c.bin(), MAX_COMPONENTS).unwrap();
    let (boxes, _) = seg::char_boxes(&comps, SCALE);
    let ordered = seg::order_in_strip(&boxes);
    assert_eq!(r.merge_broken(&ordered, SCALE).unwrap(), r.merge_broken_one_by_one(&ordered, SCALE).unwrap());
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    /// Plan A9-V3: on boxes anywhere on a page of random ink, batched merging and joining make
    /// what pair-by-pair reading made (a deterministic classifier reads a cell the same in any
    /// batch).
    #[test]
    fn batched_reading_merges_as_pair_by_pair_did(
        ink in proptest::collection::vec((0i64..200, 0i64..60, 1i64..14, 1i64..24), 1..60),
        scale in 8i64..30,
    ) {
        let mut c = Canvas::new(220, 90);
        for &(x, y, w, h) in &ink {
            c.rect(x, y, (x + w).min(219), (y + h).min(89));
        }
        let model = Hashed::new();
        let r = hashed_reader(&model, &c);
        let mut boxes: Vec<Bx> = ink.iter().map(|&(x, y, w, h)| Bx { x0: x, y0: y, x1: x + w, y1: y + h }).collect();
        boxes.sort_by_key(|b| (b.x0, b.y0));
        prop_assert_eq!(r.merge_broken(&boxes, scale).unwrap(), r.merge_broken_one_by_one(&boxes, scale).unwrap());
        let reads = r.read(&boxes).unwrap();
        let batched = r.join_fragments_in(vec![(boxes.clone(), reads.clone())], scale).unwrap().pop().unwrap();
        let single = r.join_fragments_one_by_one(boxes.clone(), reads, scale).unwrap();
        prop_assert_eq!(batched.0, single.0);
        prop_assert_eq!(batched.1.iter().map(|x| x.class).collect::<Vec<_>>(), single.1.iter().map(|x| x.class).collect::<Vec<_>>());
    }
}
