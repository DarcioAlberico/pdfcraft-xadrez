//! One page's blocks from its text lines, diagrams and hints.
//!
//! 0. **Columns.** Lines are read column by column ([`column_order`]): on a page whose lines
//!    leave a gutter free (a two-column book), each band between full-width lines is read down its
//!    left column, then down its right one; each side may be cut again by a gutter of its own, up
//!    to [`MAX_COLUMNS`] columns ([`columns`]). The coordinates printed around a diagram (`a b c … h`,
//!    `8 … 1`) are not text and are left out ([`is_coordinates`]).
//! 1. **Diagrams among the lines.** Lines keep their reading order and diagrams theirs; a diagram
//!    goes before the first line below it in its column, or in a column to its right, or wholly
//!    below it and not in another column ([`diagram_before`]). Diagrams are never reordered among themselves, so the n-th diagram
//!    block is diagram n of the reading order. Diagrams no line comes after go at the end.
//! 2. **Blocks.** A line belongs to the first hint whose box holds its centre, which says whether
//!    it is a heading's or a paragraph's; consecutive lines of one heading hint form one heading.
//!    Paragraph lines form one paragraph while they stand close in one column, a new one at a gap
//!    taller than [`PARAGRAPH_GAP_SHARE`] of a line or a change of column, within one hint or
//!    none, and across two hints only where the sentence goes on ([`continues`]). A diagram ends
//!    the block before it. Lines whose centre lies inside a diagram's box are that diagram's text, a
//!    paragraph of [`BlockRole::DiagramText`] never joined with lines outside it, whatever their
//!    font or hint ([`inside_diagram`]).
//! 3. **Inlines.** Runs become inlines in order; a move number is kept with the move after it.
//! 4. **Review.** Text reviews go to the inline they overlap most; what overlaps nothing, unknown
//!    chess fonts and a poor text layer go to the page.
//! 5. **Roles and games.** Each text block gets the role its page gives it ([`BlockRole`]:
//!    the page's number, a game's header, a diagram's text; [`assign_roles`]), and the blocks go
//!    through the [`Walker`] in order, but for the page's furniture and running heads
//!    ([`RunningHeads`]), which end no game.

use pdfcraft_chess::san::{FigurineSet, Lang, San, figurine};

use super::fragment::{hyphen_join, join_hyphens};
use super::games::{Key, Loc, Name, Seed, Walker, after_cue, is_unsettled, number_of, ply_of};
use super::header::{GameHeader, bare_players_line, event_line, game_label, players_line};
use super::worded::worded;
use super::{
    Block, BlockRole, ChessPage, DiagramBlock, HintKind, Inline, LangTag, MoveInline, MoveNumber, MoveStatus, PageInput, ReviewFlag, UserRect,
};
use crate::chess_text::{ChessLine, ChessRun, PoorReason, TextQuality};
use crate::coords::{PageGeometry, ViewRect};

/// A gap between two lines taller than this share of a line starts a new paragraph (when the
/// layout gave no hint). Leading in books is 0.2–0.5 of a line; a blank line is 1.
pub const PARAGRAPH_GAP_SHARE: f32 = 0.8;
/// How far outside a hint's box a line's centre may be and still belong to it, in points.
pub const HINT_TOLERANCE: f32 = 1.0;

/// A gutter must leave at least this many lines on each side.
pub const MIN_COLUMN_LINES: usize = 3;
/// At most this share of the page's lines may cross a gutter (headings, captions, wide lines).
pub const MAX_CROSSING_SHARE: f32 = 0.15;
/// A column's lines must be this wide on average, as a share of the page (narrower blocks side
/// by side are a table or a game score, not columns).
pub const MIN_COLUMN_SHARE: f32 = 0.2;
/// Or at least this many of them must be that wide each: a column that holds a game score's
/// table (`2 f4 ef`, cut at its wide gaps) beside its prose is still a column.
pub const MIN_WIDE_COLUMN_LINES: usize = 5;

/// Longest caption that may give a puzzle number without a `№` (`185. Teichmann – Lasker`).
pub const MAX_BARE_CAPTION_CHARS: usize = 80;
/// Largest puzzle number read.
pub const MAX_PUZZLE: u32 = 99_999;

/// The words that number a workbook's exercises, before the number: `Exercício 12` under the
/// diagram, `Ex. 6–12` (chapter 6, exercise 12) over its solution.
const EXERCISE_WORDS: [&str; 9] = ["Exercício", "Exercicio", "Exercise", "Exercice", "Ejercicio", "Esercizio", "Aufgabe", "Übung", "Ex."];

/// The words for an example, which some translations of a workbook set over a solution in place of
/// its exercise's (`Exemplo 1-1` for `Ex. 1-1`, [`example_name`]).
const EXAMPLE_WORDS: [&str; 5] = ["Exemplo", "Example", "Ejemplo", "Exemple", "Beispiel"];
/// How the heading over the solutions starts, in lower case ([`is_solutions`]).
const SOLUTION_WORDS: [&str; 7] = ["solutions", "soluções", "solucoes", "soluciones", "soluzioni", "lösungen", "oplossingen"];

/// Whether a heading or a line alone stands over a book's solutions (`Soluções`, `Solutions to
/// Chapter 6`).
pub(crate) fn is_solutions(text: &str) -> bool {
    let first = text.split_whitespace().next().unwrap_or_default().trim_end_matches([':', '.']).to_lowercase();
    text.chars().count() <= MAX_TITLE_CHARS && SOLUTION_WORDS.contains(&first.as_str())
}

/// The exercise an example's label names where only solutions are printed ([`Walker::solving`]):
/// as [`solution_name`].
fn example_name(text: &str) -> Option<(u32, Option<u32>)> {
    let t = text.trim_start();
    let rest = EXAMPLE_WORDS.iter().find_map(|w| t.strip_prefix(w)).filter(|r| r.starts_with(char::is_whitespace))?;
    solution_name(&format!("Ex.{rest}"))
}

/// The puzzle number a text starts with: `№185.`, `N!!185.` (how text layers extract `№`),
/// `N9191.` (how OCR reads it), `No. 12`, `Nr. 12`, `#12`, an exercise (`Exercício 12`), followed
/// by a full stop, a bracket, a colon or a space. A chapter's number before it (`Ex. 6–12`, `Ex.
/// 24-3`) is not part of it: the number is the exercise's within its chapter ([`solution_name`]
/// keeps the chapter). With `bare`, also a caption that is the number alone (`1675`) or the
/// number, a full stop and a name (`185. Teichmann`).
pub(crate) fn puzzle_label(text: &str, bare: bool) -> Option<u32> {
    label(text, bare).map(|l| l.number)
}

/// The puzzle a solution names ([`puzzle_label`], never bare). An exercise's label must stand
/// alone, with no word after its number (`Ex. 6–12`, `Exercício 3 ★△`): `Exercise 5 was hard` and
/// `Ex. 5: examples from the last chapter` are prose.
pub(crate) fn solution_label(text: &str) -> Option<u32> {
    solution_name(text).map(|(n, _)| n)
}

/// The puzzle a solution names ([`solution_label`]) and the chapter its label gives before it
/// (`Ex. 6–12`: exercise 12 of chapter 6).
pub(crate) fn solution_name(text: &str) -> Option<(u32, Option<u32>)> {
    label(text, false).filter(|l| !l.exercise || !l.after.chars().any(char::is_alphabetic)).map(|l| (l.number, l.chapter))
}

/// A puzzle label: its number, the chapter before it, whether an exercise word gave it, and the
/// text after the number.
struct Label<'a> {
    number: u32,
    chapter: Option<u32>,
    exercise: bool,
    after: &'a str,
}

/// An exercise's label by its set or chapter and its place in it, standing alone: `47.3)`.
fn set_label(text: &str) -> Option<Label<'_>> {
    let (chapter, number) = text.trim().strip_suffix(')')?.split_once('.')?;
    let figures = |s: &str| (1..=3).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_digit());
    let of = |s: &str| s.parse().ok().filter(|n| figures(s) && *n > 0);
    Some(Label { number: of(number)?, chapter: Some(of(chapter)?), exercise: true, after: "" })
}

fn label(text: &str, bare: bool) -> Option<Label<'_>> {
    if let Some(found) = set_label(text) {
        return Some(found);
    }
    let t = text.trim_start();
    let numbered = ["№", "N!!", "N°", "Nº", "No.", "Nr.", "N9", "No", "Nr", "#"].iter().map(|p| (p, false));
    let prefixed = numbered
        .chain(EXERCISE_WORDS.iter().map(|p| (p, true)))
        .find_map(|(p, exercise)| t.strip_prefix(p).map(|rest| (rest, exercise)))
        // `Exercises 1.165-1.168` is a section's title, not an exercise.
        .filter(|(rest, _)| rest.starts_with(|c: char| c.is_whitespace() || c.is_ascii_digit()))
        .map(|(rest, exercise)| (rest.trim_start(), exercise));
    let (rest, exercise) = match prefixed {
        Some(found) => found,
        None if bare && t.chars().count() <= MAX_BARE_CAPTION_CHARS => (t, false),
        None => return None,
    };
    let digits = rest.chars().take_while(char::is_ascii_digit).count();
    if digits == 0 || digits > 5 {
        return None;
    }
    // `6–12`: the exercise after the chapter. Digits and the dashes are one char each in `rest`
    // as `get` slices them, at char boundaries.
    let chapter_dash = rest.get(digits..).and_then(|r| r.strip_prefix(['–', '-']));
    let (rest, digits, chapter) = match chapter_dash {
        Some(after) if prefixed.is_some() => {
            let n = after.chars().take_while(char::is_ascii_digit).count();
            if n == 0 || n > 5 {
                return None;
            }
            let chapter = rest.get(..digits).and_then(|c| c.parse().ok()).filter(|c| *c > 0 && *c <= MAX_PUZZLE);
            (after, n, chapter)
        }
        _ => (rest, digits, None),
    };
    // Digits are ASCII, so `digits` is a char boundary.
    let after = rest.get(digits..)?;
    let ends = match (prefixed.is_some(), after.chars().next()) {
        // A bare number stands alone (`1675`) or ends in a full stop, a space and a name
        // (`185. Teichmann`): `1996 was` is prose, `6.` a mark under a diagram and `2.2
        // Combinations` a section.
        (false, _) => {
            let named = after.strip_prefix('.').is_some_and(|r| r.starts_with(char::is_whitespace) && r.chars().any(char::is_alphabetic));
            after.trim().is_empty() || named
        }
        (true, None) => true,
        (true, Some(c)) => matches!(c, '.' | ')' | ':') || c.is_whitespace(),
    };
    if !ends {
        return None;
    }
    let number = rest.get(..digits)?.parse().ok().filter(|n| *n > 0 && *n <= MAX_PUZZLE)?;
    Some(Label { number, chapter, exercise, after })
}

/// The words that name a chapter, before its number: `Chapter 6`, `CAPÍTULO 7`, `Solutions to
/// Chapter IV`.
const CHAPTER_WORDS: [&str; 9] = ["set", "chapter", "capítulo", "capitulo", "chapitre", "capitolo", "kapitel", "hoofdstuk", "rozdział"];
/// Longest heading whose words are kept as a chapter's title ([`heading_keys`]).
pub const MAX_TITLE_CHARS: usize = 80;
/// Most words of a heading looked at for a chapter's number.
const MAX_HEADING_WORDS: usize = 24;

/// A Roman numeral from I to L (`IV`, `xii`), written the usual way.
fn roman(word: &str) -> Option<u32> {
    let up = word.to_ascii_uppercase();
    if up.is_empty() || up.len() > 7 || !up.chars().all(|c| matches!(c, 'I' | 'V' | 'X' | 'L')) {
        return None;
    }
    (1..=50u32).find(|n| {
        let (tens, ones) = (n / 10, n % 10);
        let tens = ["", "X", "XX", "XXX", "XL", "L"].get(tens as usize).copied().unwrap_or("");
        let ones = ["", "I", "II", "III", "IV", "V", "VI", "VII", "VIII", "IX"].get(ones as usize).copied().unwrap_or("");
        format!("{tens}{ones}") == up
    })
}

/// The chapter a heading numbers: a chapter word ([`CHAPTER_WORDS`]) and the number after it, in
/// figures (up to 999) or Roman numerals.
pub(crate) fn chapter_number(text: &str) -> Option<u32> {
    let lower = text.to_lowercase();
    let words: Vec<&str> = lower.split_whitespace().take(MAX_HEADING_WORDS).collect();
    words.windows(2).find_map(|pair| {
        let [word, number] = pair else { return None };
        if !CHAPTER_WORDS.contains(&word.trim_end_matches(['.', ':'])) {
            return None;
        }
        let number = number.trim_end_matches(['.', ':', ',', ')', '–', '-']);
        let figures = (!number.is_empty() && number.len() <= 3 && number.chars().all(|c| c.is_ascii_digit())).then(|| number.parse().ok()).flatten();
        figures.filter(|n| *n > 0).or_else(|| roman(number))
    })
}

/// What a heading says about its chapter, for the solutions that name its exercises: its
/// chapter's number ([`chapter_number`]) and its title (its words, when it is at most
/// [`MAX_TITLE_CHARS`] long). A solution's label (`Ex. 6–12`) says nothing.
pub(crate) fn heading_keys(text: &str) -> Vec<Key> {
    if solution_label(text).is_some() {
        return Vec::new();
    }
    let mut keys: Vec<Key> = chapter_number(text).map(Key::Chapter).into_iter().collect();
    if text.chars().count() <= MAX_TITLE_CHARS {
        let title = text.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(str::to_lowercase).collect::<Vec<_>>().join(" ");
        if !title.is_empty() {
            keys.push(Key::Title(title));
        }
    }
    keys
}

/// Moves with a letter for a rank that show a page's text layer to be an old OCR's.
const MIN_MISREAD_RANKS: usize = 2;

/// Whether the moves of a page say its text layer was set by an OCR: some have an `S` or an `l`
/// where the rank goes (`NxfS`, `Rhl`), which no book's own program sets.
pub(super) fn old_ocr(blocks: &[Block]) -> bool {
    let inlines = blocks.iter().filter_map(|b| if let Block::Paragraph { inlines, .. } = b { Some(inlines) } else { None }).flatten();
    let misread =
        |text: &str| text.chars().zip(text.chars().skip(1)).any(|(file, rank)| matches!(file, 'a'..='h') && matches!(rank, 'S' | 'l' | 'I'));
    let printed = |m: &MoveInline| {
        let repaired = m.read_review.iter().any(|f| matches!(f, ReviewFlag::TextRepaired { from, .. } if misread(from)));
        repaired || misread(&m.text)
    };
    inlines.filter(|i| matches!(i, Inline::Move(m) if printed(m))).take(MIN_MISREAD_RANKS).count() == MIN_MISREAD_RANKS
}

/// A caption line's text, or `None` for a line with moves in it.
fn caption_text(line: &ChessLine) -> Option<String> {
    let mut out = String::new();
    for span in &line.spans {
        match &span.run {
            ChessRun::Text(t) => out.push_str(t),
            // Read as a move number (`1675` before a move-like word); the caption is the number.
            ChessRun::MoveNumber { number, .. } => out.push_str(&number.to_string()),
            ChessRun::Nag(code) => out.push_str(pdfcraft_chess::nag::by_code(*code).and_then(|n| n.glyph).unwrap_or("")),
            ChessRun::Figurine(_) => {}
            _ => return None,
        }
        out.push(' ');
    }
    Some(out)
}

/// The farthest a caption with no word stands from its diagram, in the diagram's heights.
const CAPTION_REACH: f32 = 0.35;
/// The same for a label (`Exercise 40`) over its diagram: the players and the event stand between.
const LABEL_REACH: f32 = 0.6;
/// The fewest diagram heights between a diagram and a label at the page's foot that is the next
/// page's: its own caption stands nearer.
const FOOT_GAP: f32 = 0.25;

/// The caption line `li` offers a diagram ([`caption_numbers`]).
struct Caption {
    /// Only a number.
    bare: bool,
    gap: f32,
    above: bool,
    number: u32,
    line: usize,
    diagram: usize,
}

/// The puzzle number of each diagram (view space): the caption just above it, or else just below
/// it, in its column, that starts with one. A caption goes to the diagram it is nearest (the line
/// between two diagrams stacked in a column is the lower one's caption, or the upper one's), and a
/// diagram takes its nearest caption; a label with its word that lost its nearest diagram to a
/// nearer caption goes to the next one in reach (`Exercise 22`, the players and the event under it,
/// stands nearer the diagram over it, which has its own).
///
/// A bare number on one of the lines `folios` lists is the page's number, not a caption; one right
/// under another line is the year of an event (`Miami` / `2009`).
///
/// A diagram left without a number between those of 21 and 23 is 22's ([`fill_holes`]).
///
/// A label with its word or `№` (not a bare number, which may be the page's number), standing alone
/// ([`solution_label`]), that went to no diagram and ends its column ([`ends_column`]) is the
/// caption of the diagram at the head of the next column, or else the page's trailing label: that
/// of the next page's first diagram (Construa Seu Xadrez sets `Exercício 7` at the foot of the page
/// and its diagram at the top of the next).
fn caption_numbers(lines: &[&ChessLine], diagrams: &[Option<ViewRect>], folios: &[usize]) -> (Vec<Option<u32>>, Option<u32>) {
    let mut offers: Vec<Caption> = Vec::new();
    // The labels with a word or `№`: (line, number).
    let mut labelled: Vec<(usize, u32)> = Vec::new();
    for (li, l) in lines.iter().enumerate() {
        let Some(text) = caption_text(l) else { continue };
        let (n, bare) = match (puzzle_label(&text, false), puzzle_label(&text, true)) {
            (Some(n), _) => (n, false),
            (None, Some(n)) => (n, true),
            (None, None) => continue,
        };
        if bare && (folios.contains(&li) || ends_a_header(lines, li, &text)) {
            continue;
        }
        // Standing alone, as a solution's label must: `Exercício 2 mostra o mate` is prose.
        let alone = !bare && solution_label(&text).is_some();
        if alone {
            labelled.push((li, n));
        }
        let foot = alone && ends_column(lines, diagrams, l);
        let offer = |diagram: usize, d: &ViewRect| {
            if !(l.rect.x0 < d.x1 && d.x0 < l.rect.x1) {
                return None;
            }
            let (gap, above) = if l.rect.y1 <= d.y0 + 2.0 {
                (d.y0 - l.rect.y1, true)
            } else if l.rect.y0 >= d.y1 - 2.0 {
                // Below counts a little farther: a caption above is the usual place.
                (l.rect.y0 - d.y1 + 1.0, false)
            } else {
                return None;
            };
            let reach = match (above, foot) {
                (true, _) if alone => LABEL_REACH,
                (false, true) => FOOT_GAP,
                _ => CAPTION_REACH,
            };
            (gap <= d.height() * reach).then_some(Caption { bare, gap, above, number: n, line: li, diagram })
        };
        let mut mine: Vec<Caption> = diagrams.iter().enumerate().filter_map(|(k, d)| offer(k, d.as_ref()?)).collect();
        mine.sort_by(|a, b| a.gap.total_cmp(&b.gap));
        // Only a label above it is worth a second diagram.
        let mut first = true;
        mine.retain(|c| std::mem::take(&mut first) || (alone && c.above));
        offers.extend(mine);
    }
    offers.sort_by(|a, b| a.bare.cmp(&b.bare).then(a.gap.total_cmp(&b.gap)));
    // The caption each diagram holds.
    let mut held: Vec<Option<&Caption>> = vec![None; diagrams.len()];
    let mut used: Vec<usize> = Vec::new();
    for c in &offers {
        if used.contains(&c.line) {
            continue;
        }
        if let Some(holder) = held.get(c.diagram).copied().flatten() {
            // It gives the diagram up when another one under it is free.
            let free = |o: &&Caption| o.line == holder.line && o.above && matches!(held.get(o.diagram), Some(None));
            let Some(moved) = offers.iter().find(free).filter(|_| !c.bare) else { continue };
            if let Some(slot) = held.get_mut(moved.diagram) {
                *slot = Some(moved);
            }
        }
        if let Some(slot) = held.get_mut(c.diagram) {
            *slot = Some(c);
            used.push(c.line);
        }
    }
    let mut numbers: Vec<Option<u32>> = held.iter().map(|c| c.map(|c| c.number)).collect();
    let mut trailing: Option<(f32, u32)> = None;
    for &(li, n) in labelled.iter().filter(|(li, _)| !used.contains(li)) {
        let Some(l) = lines.get(li).filter(|l| ends_column(lines, diagrams, l)) else { continue };
        match next_column_head(lines, diagrams, l) {
            Some(head) => {
                if let Some(slot @ None) = numbers.get_mut(head) {
                    *slot = Some(n);
                }
            }
            None if !trailing.is_some_and(|(x, _)| x > l.rect.x0) => trailing = Some((l.rect.x0, n)),
            None => {}
        }
    }
    let trailing = trailing.map(|(_, n)| n);
    fill_holes(&mut numbers, &labelled, trailing);
    (numbers, trailing)
}

/// Whether two boxes share a column: their widths overlap.
fn same_width(a: &ViewRect, b: &ViewRect) -> bool {
    a.x0 < b.x1 && b.x0 < a.x1
}

/// The most lines of a header under an exercise's label: the players, the event, the year.
const MAX_HEADER_LINES: usize = 4;

/// Whether the label `l` ends its column: no diagram below it, and no line but the page's number
/// and its own header's (the players, the event: short, no sentence).
fn ends_column(lines: &[&ChessLine], diagrams: &[Option<ViewRect>], l: &ChessLine) -> bool {
    if diagrams.iter().flatten().any(|d| d.y0 >= l.rect.y0 && same_width(d, &l.rect)) {
        return false;
    }
    let header = |o: &ChessLine| {
        caption_text(o).is_some_and(|t| {
            let t = t.trim();
            t.chars().count() <= MAX_BARE_CAPTION_CHARS && t.starts_with(char::is_uppercase) && !t.ends_with(['.', ':', '?', '!', ','])
        })
    };
    let below = || lines.iter().filter(|o| o.rect.y0 > l.rect.y0 + 1.0 && same_width(&o.rect, &l.rect) && !is_page_number(o));
    below().count() <= MAX_HEADER_LINES && below().all(|o| header(o))
}

/// The diagram at the head of the column right of the label `l`, with no line over it but the
/// page's number.
fn next_column_head(lines: &[&ChessLine], diagrams: &[Option<ViewRect>], l: &ChessLine) -> Option<usize> {
    let right = || diagrams.iter().enumerate().filter_map(|(k, d)| Some((k, d.as_ref()?))).filter(|(_, d)| d.x0 >= l.rect.x1);
    let nearest = right().min_by(|a, b| a.1.x0.total_cmp(&b.1.x0))?.1;
    let (k, head) = right().filter(|(_, d)| same_width(d, nearest)).min_by(|a, b| a.1.y0.total_cmp(&b.1.y0))?;
    let over = |o: &&&ChessLine| o.rect.y1 <= head.y0 + 2.0 && same_width(&o.rect, head) && !is_page_number(o);
    lines.iter().find(over).is_none().then_some(k)
}

/// Whether line `li`, a number alone, is the year that ends a header: the line over it is right
/// over it and is no number.
fn ends_a_header(lines: &[&ChessLine], li: usize, text: &str) -> bool {
    let Some(line) = lines.get(li) else { return false };
    let year = text.trim().parse::<u32>().is_ok_and(|n| (1800..2100).contains(&n));
    let height = line.rect.height();
    year && lines.iter().any(|o| {
        let gap = line.rect.y0 - o.rect.y1;
        o.rect.y0 < line.rect.y0 && gap < height * 0.6 && o.rect.x0 < line.rect.x1 && line.rect.x0 < o.rect.x1 && !is_page_number(o)
    })
}

/// Number the one diagram without a caption between two whose numbers leave one out (21, none,
/// 23), or before exercise 2, when no label of the page has that number. The page's trailing label stands for the next
/// page's diagram.
fn fill_holes(numbers: &mut [Option<u32>], labelled: &[(usize, u32)], trailing: Option<u32>) {
    for k in 0..numbers.len() {
        let after = if k.saturating_add(1) == numbers.len() { trailing } else { numbers.get(k.saturating_add(1)).copied().flatten() };
        // Before the page's first diagram only 2 tells its number: it is exercise 1.
        let before = if let Some(b) = k.checked_sub(1) { numbers.get(b).copied().flatten() } else { Some(0) };
        let Some(missing) = before.map(|b| b.saturating_add(1)) else { continue };
        if let Some(slot @ None) = numbers.get_mut(k)
            && after == missing.checked_add(1)
            && labelled.iter().all(|(_, n)| *n != missing)
        {
            *slot = Some(missing);
        }
    }
}

/// Whether `line` is only a number: a page's number under the text.
fn is_page_number(line: &ChessLine) -> bool {
    caption_text(line).is_some_and(|t| !t.trim().is_empty() && t.trim().chars().all(|c| c.is_ascii_digit()))
}

/// Most page-number offsets a document remembers ([`folio_offsets`]).
pub const MAX_FOLIO_OFFSETS: usize = 4;

/// The page's lines that may be its printed number (its folio): a number alone at the head or the
/// foot of the page (no line above it, or none below it). Each with the offset of its number
/// from the page's index, the same on every page of a book that numbers its pages there.
fn folio_offsets(lines: &[&ChessLine], index: u32) -> Vec<(usize, i64)> {
    let mut out = Vec::new();
    for (li, l) in lines.iter().enumerate() {
        let head = lines.iter().all(|o| o.rect.y1 > l.rect.y0 || std::ptr::eq(*o, *l));
        let foot = lines.iter().all(|o| o.rect.y0 < l.rect.y1 || std::ptr::eq(*o, *l));
        if !(head || foot) || !is_page_number(l) {
            continue;
        }
        let number = caption_text(l).and_then(|t| t.trim().parse::<u32>().ok());
        if let Some(n) = number {
            out.push((li, i64::from(n) - i64::from(index)));
        }
    }
    out
}

/// Remember the page-number `offsets` of a page ([`folio_offsets`]), newest last.
pub(crate) fn remember_folios(known: &mut Vec<i64>, offsets: &[i64]) {
    for &o in offsets {
        known.retain(|k| *k != o);
        if known.len() >= MAX_FOLIO_OFFSETS {
            known.remove(0);
        }
        known.push(o);
    }
}

/// The line's text, when it holds only text and move numbers.
fn plain_text(line: &ChessLine) -> Option<String> {
    let mut out = String::new();
    for span in &line.spans {
        match &span.run {
            ChessRun::Text(t) => out.push_str(t),
            ChessRun::MoveNumber { number, .. } => out.push_str(&number.to_string()),
            _ => return None,
        }
        out.push(' ');
    }
    Some(out)
}

/// Whether `line` is a diagram's printed coordinates: only single files (`a`–`h`) or ranks
/// (`1`–`8`), beside or under one of the diagrams (within a quarter of its side).
pub(crate) fn is_coordinates(line: &ChessLine, diagrams: &[Option<ViewRect>]) -> bool {
    let Some(text) = plain_text(line) else { return false };
    let mut tokens = text.split_whitespace().peekable();
    if tokens.peek().is_none() {
        return false;
    }
    let coordinate = |t: &str| t.chars().count() == 1 && t.chars().all(|c| ('a'..='h').contains(&c) || ('1'..='8').contains(&c));
    if !tokens.all(coordinate) {
        return false;
    }
    let r = line.rect;
    diagrams.iter().flatten().any(|d| {
        let pad = d.width().max(d.height()) * 0.25;
        r.x0 < d.x1 + pad && d.x0 - pad < r.x1 && r.y0 < d.y1 + pad && d.y0 - pad < r.y1
    })
}

/// Most columns a page is read in: a page that seems to have more is read as this many at most.
pub const MAX_COLUMNS: usize = 4;

/// The x of a gutter that splits `lines` into two columns, if there is one: the middle of the
/// widest run of positions (between 30% and 70% of the way from `lo` to `hi`) that the fewest
/// lines cross, with enough lines on both sides, wide enough on average or with enough wide ones
/// among them ([`MIN_WIDE_COLUMN_LINES`]). A column must be as wide as on the whole page
/// ([`MIN_COLUMN_SHARE`] of `page_width`) wherever it is.
fn gutter_between(lines: &[&ChessLine], page_width: f32, lo: f32, hi: f32) -> Option<f32> {
    let finite = [page_width, lo, hi].iter().all(|v| v.is_finite());
    if !finite || page_width <= 0.0 || hi <= lo || lines.len() < 2 * MIN_COLUMN_LINES {
        return None;
    }
    let max_crossing = ((lines.len() as f32) * MAX_CROSSING_SHARE).floor() as usize;
    // Candidate positions, one point apart; bounded by the page width (at most a few thousand).
    let (lo, hi) = (lo + (hi - lo) * 0.3, lo + (hi - lo) * 0.7);
    let steps = ((hi - lo).max(0.0) as usize).min(20_000);
    let mut best: Option<(usize, usize, usize)> = None; // (crossings, run length, run start)
    let mut run: Option<(usize, usize)> = None; // (start, crossings)
    let score = |x: f32| {
        let crossing = lines.iter().filter(|l| l.rect.x0 < x && x < l.rect.x1).count();
        let left: Vec<&&ChessLine> = lines.iter().filter(|l| l.rect.x1 <= x).collect();
        let right: Vec<&&ChessLine> = lines.iter().filter(|l| l.rect.x0 >= x).collect();
        let wide = |side: &[&&ChessLine]| {
            let min = MIN_COLUMN_SHARE * page_width;
            side.iter().map(|l| l.rect.width()).sum::<f32>() / side.len().max(1) as f32 >= min
                || side.iter().filter(|l| l.rect.width() >= min).count() >= MIN_WIDE_COLUMN_LINES
        };
        let ok = crossing <= max_crossing && left.len() >= MIN_COLUMN_LINES && right.len() >= MIN_COLUMN_LINES && wide(&left) && wide(&right);
        ok.then_some(crossing)
    };
    for k in 0..=steps {
        let x = lo + k as f32;
        match (score(x), run) {
            (Some(c), Some((start, rc))) if c == rc => run = Some((start, rc)),
            (now, prev) => {
                if let Some((start, rc)) = prev {
                    let len = k - start;
                    if best.is_none_or(|(bc, bl, _)| rc < bc || (rc == bc && len > bl)) {
                        best = Some((rc, len, start));
                    }
                }
                run = now.map(|c| (k, c));
            }
        }
    }
    if let Some((start, rc)) = run {
        let len = steps + 1 - start;
        if best.is_none_or(|(bc, bl, _)| rc < bc || (rc == bc && len > bl)) {
            best = Some((rc, len, start));
        }
    }
    best.map(|(_, len, start)| lo + start as f32 + len as f32 / 2.0)
}

/// How a page's lines fall into columns: one column, or two sides of a gutter, each of which may
/// be cut again (a page of three columns is a column and a pair of columns beside it).
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Columns {
    One,
    Split { x: f32, left: Box<Columns>, right: Box<Columns> },
}

impl Columns {
    /// The gutters, left to right.
    pub(crate) fn gutters(&self) -> Vec<f32> {
        let mut out = Vec::new();
        self.push_gutters(&mut out);
        out
    }

    fn push_gutters(&self, out: &mut Vec<f32>) {
        if let Columns::Split { x, left, right } = self {
            left.push_gutters(out);
            out.push(*x);
            right.push_gutters(out);
        }
    }
}

/// The page's columns: a gutter across the whole page ([`gutter_between`]), then a gutter again among the lines on
/// each side of it (found the same way, between that side's edges), and so on, up to
/// [`MAX_COLUMNS`] columns. A page with no gutter is one column; one whose sides cannot be cut
/// again is read in two, as before.
pub(crate) fn columns(lines: &[&ChessLine], page_width: f32) -> Columns {
    let mut cuts = MAX_COLUMNS.saturating_sub(1);
    split_columns(lines, page_width, 0.0, page_width, &mut cuts)
}

/// [`columns`] among `lines`, between `lo` and `hi`, with at most `cuts` gutters left to find.
/// Each call that recurses uses one of them up, so the depth is at most [`MAX_COLUMNS`].
fn split_columns(lines: &[&ChessLine], page_width: f32, lo: f32, hi: f32, cuts: &mut usize) -> Columns {
    if *cuts == 0 {
        return Columns::One;
    }
    let Some(x) = gutter_between(lines, page_width, lo, hi) else { return Columns::One };
    *cuts -= 1;
    let left: Vec<&ChessLine> = lines.iter().copied().filter(|l| l.rect.x1 <= x).collect();
    let right: Vec<&ChessLine> = lines.iter().copied().filter(|l| l.rect.x0 >= x).collect();
    let left = split_columns(&left, page_width, lo, x, cuts);
    let right = split_columns(&right, page_width, x, hi, cuts);
    Columns::Split { x, left: Box::new(left), right: Box::new(right) }
}

/// The lines in reading order, column by column: lines that cross a gutter cut the columns on
/// both sides of it into bands, and each band is read down its left side, then down its right
/// one, each side read the same way by its own gutter. On one column, the lines keep their order.
pub(crate) fn column_order<'a>(lines: &[&'a ChessLine], columns: &Columns) -> Vec<&'a ChessLine> {
    let Columns::Split { .. } = columns else { return lines.to_vec() };
    let top = |l: &&ChessLine| l.rect.y0;
    let mut sorted: Vec<&ChessLine> = lines.to_vec();
    sorted.sort_by(|a, b| top(a).total_cmp(&top(b)).then(a.rect.x0.total_cmp(&b.rect.x0)));
    let mut out = Vec::with_capacity(lines.len());
    bands(&sorted, columns, &mut out);
    out
}

/// [`column_order`] of `sorted` (top down), by `columns`, onto `out`. Each level of `columns` is
/// one level of recursion, so the depth is at most [`MAX_COLUMNS`].
fn bands<'a>(sorted: &[&'a ChessLine], columns: &Columns, out: &mut Vec<&'a ChessLine>) {
    let Columns::Split { x, left: lc, right: rc } = columns else {
        out.extend_from_slice(sorted);
        return;
    };
    let mut left: Vec<&ChessLine> = Vec::new();
    let mut right: Vec<&ChessLine> = Vec::new();
    for &line in sorted {
        if line.rect.x1 <= *x {
            left.push(line);
        } else if line.rect.x0 >= *x {
            right.push(line);
        } else {
            // A line across the gutter: what is above it is read first.
            bands(&left, lc, out);
            bands(&right, rc, out);
            left.clear();
            right.clear();
            out.push(line);
        }
    }
    bands(&left, lc, out);
    bands(&right, rc, out);
}

enum Item<'a> {
    Line(&'a ChessLine),
    Diagram(usize),
}

/// How far above a board, as a share of its height, a line to its right may end and still be the
/// board's own text (its solution starting level with the label above it): Chess Tactics' first
/// solution line ends 14 pt above a 100 pt board, the previous solution's last 52 pt above.
pub const BESIDE_ABOVE_SHARE: f32 = 0.3;

/// Whether diagram `d` comes before line `l` (view space): `l` is below `d`'s middle under it or
/// beside it in its column between the `splits` (the gutters, left to right, or the page's middle
/// on a page without them), in a column to its right, or wholly below it in a column it shares
/// ([`sides`]). A diagram or line across a split is in the columns on both sides: a short line
/// under a centred diagram is read after it, however far left it starts, while a left-column line
/// below a right-column diagram is still read before it. On a page of `one_column` (no gutter,
/// and at least half of its lines across the middle: [`one_column`]), a line wholly below a
/// diagram is read after it on either side of the middle, unless it is under another board in its
/// own column (`under_a_board`: a row of boards, each with its caption). A page of short lines
/// with no gutter may be two columns too short to find one, and keeps the sides apart. A line right of a board is its text beside it (Chess Tactics: the board on the left, the
/// solution on the right) and comes after it, except a piece of a row a scan cut at a word gap:
/// on a page with a `gutter` (columns found, not the page's middle), on the board's side of it,
/// and with another piece of its row over the board's columns (`row_over_board`), the line is in
/// the board's column and is read by its height. On a page with no gutter, a line right of a board
/// that ends more than [`BESIDE_ABOVE_SHARE`] of the board's height above its top, with no other
/// board above it in its own column (`under_a_board`), is the text before it and is read first.
fn diagram_before(d: ViewRect, l: ViewRect, splits: &[f32], gutter: bool, one_column: bool, row_over_board: bool, under_a_board: bool) -> bool {
    let (sd, sl) = (sides(d, splits), sides(l, splits));
    let same_column = d.x0 < l.x1 && l.x0 < d.x1;
    let beside = gutter && row_over_board && l.x0 >= d.x1 && sd.0 == sd.1 && sd == sl;
    if same_column || beside {
        return (l.y0 + l.y1) * 0.5 >= (d.y0 + d.y1) * 0.5;
    }
    if l.x0 >= d.x1 {
        // On a page with no columns, read top down, a line right of the board that ends well above
        // it is the text before it (Chess Tactics: the end of the previous solution at the top of
        // the page), not the board's own solution, which starts level with its label. A line under
        // another board in its own column is that board's (a grid of boards, found column by
        // column): it waits for that board, which comes after this one.
        return gutter || under_a_board || l.y1 >= d.y0 - BESIDE_ABOVE_SHARE * d.height();
    }
    // `l` is to the left of `d`. On a page of one column, read top down, a line wholly below the
    // board comes after it on either side of the middle, unless it is under another board in its
    // own column (a row of boards: it is that board's caption).
    l.y0 >= d.y1 && ((sd.0 <= sl.1 && sl.0 <= sd.1) || (one_column && !under_a_board))
}

/// The columns `r` lies in, first and last (0-based, left to right), between the gutters
/// `splits` (sorted): a box across a gutter is in the columns on both sides of it.
fn sides(r: ViewRect, splits: &[f32]) -> (usize, usize) {
    let first = splits.iter().filter(|s| **s <= r.x0).count();
    let last = splits.iter().filter(|s| **s < r.x1).count();
    (first, last.max(first))
}

/// Whether a page with no gutter is one column: at least half of its `lines` cross its middle
/// `split` (two columns too short for a gutter have none that do).
fn one_column(lines: &[&ChessLine], split: f32) -> bool {
    let across = lines.iter().filter(|l| l.rect.x0 < split && split < l.rect.x1).count();
    !lines.is_empty() && across.saturating_mul(2) >= lines.len()
}

fn interleave<'a>(lines: &[&'a ChessLine], diagrams: &[Option<ViewRect>], splits: &[f32], gutter: bool) -> Vec<Item<'a>> {
    let one_column = !gutter && splits.first().is_some_and(|s| one_column(lines, *s));
    let mut items = Vec::with_capacity(lines.len().saturating_add(diagrams.len()));
    let mut next = 0usize;
    for &line in lines {
        // Another board above this line in its own column: the line is that board's text.
        let under_a_board =
            |d: ViewRect| diagrams.iter().flatten().any(|e| *e != d && e.x0 < line.rect.x1 && line.rect.x0 < e.x1 && e.y1 <= line.rect.y0);
        while let Some(d) = diagrams.get(next) {
            // Another line of this one's row over the board's columns: a row cut into pieces.
            let row_over = |d: ViewRect| {
                let mid = (line.rect.y0 + line.rect.y1) * 0.5;
                lines.iter().any(|o| !std::ptr::eq(*o, line) && o.rect.y0 <= mid && mid <= o.rect.y1 && o.rect.x0 < d.x1 && d.x0 < o.rect.x1)
            };
            if !d.is_some_and(|d| diagram_before(d, line.rect, splits, gutter, one_column, row_over(d), under_a_board(d))) {
                break;
            }
            items.push(Item::Diagram(next));
            next += 1;
        }
        items.push(Item::Line(line));
    }
    items.extend((next..diagrams.len()).map(Item::Diagram));
    items
}

/// Whether `cur` continues the paragraph whose last line is `prev`.
fn same_paragraph(prev: ViewRect, cur: ViewRect) -> bool {
    let same_column = prev.x0 < cur.x1 && cur.x0 < prev.x1;
    let height = prev.height().max(cur.height()).max(1.0);
    let gap = cur.y0 - prev.y1;
    same_column && gap <= PARAGRAPH_GAP_SHARE * height && gap > -height
}

/// Whether `line`, in hint `k`, goes on the block whose last line is `prev`, in hint `key` (plan
/// A9-L3, A2-05): the layout's hint says what a line is, a heading's or a paragraph's, and the
/// geometry whether a paragraph goes on. A heading's lines are its hint's. Paragraph lines go on
/// when they stand close in one column ([`same_paragraph`]), within one hint or none, and across
/// two hints only when the sentence goes on ([`sentence_goes_on`]): the layout cuts a paragraph
/// mid-sentence where a line's type or weight changes (`…even nicer to have a` | `knight on f4,
/// hitting…`), and keeps apart two paragraphs set with no gap between them.
fn continues(prev: &ChessLine, line: &ChessLine, k: Option<usize>, key: Option<usize>, hints: &[(HintKind, Option<ViewRect>)]) -> bool {
    let heading = |k: Option<usize>| k.and_then(|k| hints.get(k)).is_some_and(|h| matches!(h.0, HintKind::Heading { .. }));
    match (heading(key), heading(k)) {
        (true, true) => k == key,
        (false, false) => same_paragraph(prev.rect, line.rect) && (k == key || sentence_goes_on(prev, line)),
        _ => false,
    }
}

/// Closing quotes and brackets after a sentence's last word.
const CLOSERS: [char; 7] = ['"', '\'', '\u{201d}', '\u{2019}', '\u{bb}', ')', ']'];

/// Whether the sentence `prev` ends in goes on in `next`: `prev` ends in a word or a comma, not a
/// full stop, a question or an exclamation mark, a colon, an ellipsis or a result; or `next`
/// starts with a word in small letters. A line that ends in a move says neither.
fn sentence_goes_on(prev: &ChessLine, next: &ChessLine) -> bool {
    let ends_open = match prev.spans.last().map(|s| &s.run) {
        Some(ChessRun::Text(t)) => {
            let t = t.trim_end().trim_end_matches(CLOSERS);
            let last_word = t.rsplit(char::is_whitespace).next().unwrap_or_default().trim_end_matches([',', ';']);
            !t.is_empty() && !t.ends_with(['.', '!', '?', ':', '\u{2026}']) && super::games::GameResult::from_text(last_word).is_none()
        }
        _ => false,
    };
    let starts_small =
        matches!(next.spans.first().map(|s| &s.run), Some(ChessRun::Text(t)) if t.trim_start().chars().next().is_some_and(char::is_lowercase));
    ends_open || starts_small
}

/// The first hint whose box holds the line's centre.
fn hint_of(line: &ChessLine, hints: &[(HintKind, Option<ViewRect>)]) -> Option<usize> {
    let (cx, cy) = ((line.rect.x0 + line.rect.x1) * 0.5, (line.rect.y0 + line.rect.y1) * 0.5);
    hints.iter().position(|(_, r)| {
        r.is_some_and(|r| cx >= r.x0 - HINT_TOLERANCE && cx <= r.x1 + HINT_TOLERANCE && cy >= r.y0 - HINT_TOLERANCE && cy <= r.y1 + HINT_TOLERANCE)
    })
}

fn user(rect: ViewRect, geometry: &PageGeometry) -> Option<UserRect> {
    geometry.view_to_user(rect).and_then(UserRect::new)
}

fn union(a: Option<UserRect>, b: Option<UserRect>) -> Option<UserRect> {
    match (a, b) {
        (Some(a), Some(b)) => Some(a.union(b)),
        (a, b) => a.or(b),
    }
}

/// A word that is a web address: the address to open, and the word without trailing punctuation.
fn link_of(word: &str) -> Option<(String, &str)> {
    let w = word.trim_end_matches(['.', ',', ';', ':', ')', ']', '!', '?']);
    let lower = w.to_ascii_lowercase();
    if (lower.starts_with("http://") || lower.starts_with("https://")) && w.len() > "https://".len() {
        Some((w.to_owned(), w))
    } else if lower.starts_with("www.") && w.len() > "www.".len() + 2 {
        Some((format!("https://{w}"), w))
    } else {
        None
    }
}

/// Prose as text inlines, with its web addresses as links. All take the run's box: a run's words
/// have no boxes of their own.
fn push_text(out: &mut Vec<Inline>, text: &str, rect: Option<UserRect>) {
    let plain = |t: String| Inline::Text { text: t, source_rect: rect, review: Vec::new() };
    let mut before = String::new();
    for word in text.split(' ') {
        match link_of(word) {
            Some((url, shown)) => {
                if !before.is_empty() {
                    out.push(plain(std::mem::take(&mut before)));
                }
                out.push(Inline::Link { url, text: shown.to_owned(), source_rect: rect, review: Vec::new() });
                before.push_str(word.get(shown.len()..).unwrap_or(""));
            }
            None => {
                if !before.is_empty() {
                    before.push(' ');
                }
                before.push_str(word);
            }
        }
    }
    if !before.trim().is_empty() {
        out.push(plain(before));
    }
}

/// Why a move's word was read again ([`ChessRun::Move`]'s `repaired`): the characters an old OCR
/// layer sets for others in notation, read as the ones meant.
pub const OLD_LAYER_REPAIR: &str =
    "a character an old OCR layer sets for another read as meant: l for 1, S for 5 or 8, a mark inside a square, bullets for dots";

/// A block's lines as inlines; without a geometry, they have no source boxes.
pub(crate) fn inlines(lines: &[&ChessLine], geometry: Option<&PageGeometry>) -> Vec<Inline> {
    let mut out = Vec::new();
    // A move number waiting for its move: the number, its box and its line.
    let mut number: Option<(MoveNumber, Option<UserRect>, usize)> = None;
    let flush = |out: &mut Vec<Inline>, number: &mut Option<(MoveNumber, Option<UserRect>, usize)>| {
        if let Some((n, rect, _)) = number.take() {
            out.push(Inline::Text { text: n.text(), source_rect: rect, review: Vec::new() });
        }
    };
    for (li, line) in lines.iter().enumerate() {
        for span in &line.spans {
            let rect = geometry.and_then(|g| user(span.rect, g));
            match &span.run {
                ChessRun::MoveNumber { number: n, black } => {
                    flush(&mut out, &mut number);
                    number = Some((MoveNumber { number: *n, black: *black }, rect, li));
                }
                ChessRun::Move { san, text, repaired } => {
                    let (n, source_rect) = match number.take() {
                        Some((n, r, l)) if l == li => (Some(n), union(r, rect)),
                        Some((n, _, _)) => (Some(n), rect),
                        None => (None, rect),
                    };
                    let san = san.to_english();
                    // A misreading read again is said, never made silently (plan A9-L5, A2-10).
                    let read_review = repaired
                        .iter()
                        .map(|(from, to)| ReviewFlag::TextRepaired {
                            from: from.clone(),
                            to: to.clone(),
                            why: OLD_LAYER_REPAIR.to_owned(),
                            confidence: pdfcraft_chess::repair::CONFIDENCE_ONE_SWAP,
                        })
                        .collect();
                    out.push(Inline::Move(MoveInline {
                        number: n,
                        text: text.clone(),
                        san_read: san.clone(),
                        san,
                        status: MoveStatus::Unchecked,
                        fen: None,
                        game: None,
                        source_rect,
                        bold: span.bold,
                        read_review,
                        review: Vec::new(),
                        reference: None,
                    }));
                }
                ChessRun::Nag(code) => {
                    flush(&mut out, &mut number);
                    out.push(Inline::Nag { code: *code, source_rect: rect, review: Vec::new() });
                }
                ChessRun::Figurine(kind) => {
                    flush(&mut out, &mut number);
                    out.push(Inline::Text { text: figurine(*kind, FigurineSet::Outline).to_string(), source_rect: rect, review: Vec::new() });
                }
                ChessRun::Text(text) => {
                    flush(&mut out, &mut number);
                    push_text(&mut out, text, rect);
                }
            }
        }
    }
    flush(&mut out, &mut number);
    out
}

/// A block of `lines`, with the words a hyphen cut at a line's end joined ([`join_hyphens`]):
/// `cal-` `culation` is one word in the text and in the games' comments. Lines inside a
/// diagram's box (`diagram`) are a paragraph of [`BlockRole::DiagramText`], whatever the hint.
fn text_block(kind: Option<HintKind>, lines: &[&ChessLine], geometry: &PageGeometry, diagram: bool) -> Block {
    let source_rect = lines.iter().map(|l| user(l.rect, geometry)).fold(None, union);
    let owned: Vec<ChessLine> = lines.iter().map(|l| (*l).clone()).collect();
    let joined = join_hyphens(&owned);
    let refs: Vec<&ChessLine> = joined.iter().collect();
    let inlines = inlines(&refs, Some(geometry));
    match kind {
        _ if diagram => Block::Paragraph { inlines, source_rect, role: BlockRole::DiagramText },
        Some(HintKind::Heading { level }) if titled(&inlines) => Block::Heading { level, inlines, source_rect, role: BlockRole::Content },
        _ => Block::Paragraph { inlines, source_rect, role: BlockRole::Content },
    }
}

/// The diagram whose box (view space) holds the line's centre, if one does: the line is part of
/// the diagram (its coordinates, a caption set inside it, a diagram font the catalogue does not
/// know), whatever its font (plan A9-L1, A2-06).
fn inside_diagram(line: &ChessLine, diagrams: &[Option<ViewRect>]) -> Option<usize> {
    let (cx, cy) = ((line.rect.x0 + line.rect.x1) * 0.5, (line.rect.y0 + line.rect.y1) * 0.5);
    diagrams.iter().position(|d| d.is_some_and(|d| cx >= d.x0 && cx <= d.x1 && cy >= d.y0 && cy <= d.y1))
}

/// Most moves a heading names (`The Evans Gambit: 4...Bb6 5 a4`).
pub const MAX_HEADING_MOVES: usize = 2;
/// Fewest letters of words a heading holds for each move it names.
pub const HEADING_LETTERS_PER_MOVE: usize = 12;

/// Whether a block a hint calls a heading reads as one. Books set their main lines larger and
/// bold, so a block of moves is a paragraph; a title names a move or two in its words
/// (`The Italian Regretted: White Plays 5 d3`): at most [`MAX_HEADING_MOVES`], with
/// [`HEADING_LETTERS_PER_MOVE`] letters each.
fn titled(inlines: &[Inline]) -> bool {
    let moves = inlines.iter().filter(|i| matches!(i, Inline::Move(_))).count();
    let letters: usize =
        inlines.iter().map(|i| if let Inline::Text { text, .. } = i { text.chars().filter(|c| c.is_alphabetic()).count() } else { 0 }).sum();
    moves == 0 || (moves <= MAX_HEADING_MOVES && letters >= moves.saturating_mul(HEADING_LETTERS_PER_MOVE))
}

/// The page's blocks, its trailing caption label ([`caption_numbers`]) and its page-number
/// offsets ([`folio_offsets`]). `carried` is the previous page's label, for this page's first
/// diagram when no caption numbers it. A bare number at the head or foot of the page whose offset
/// from the page's index is one of `folios` (seen on pages before) is the page's number, not a
/// caption.
fn blocks(input: &PageInput<'_>, carried: Option<u32>, folios: &[i64]) -> (Vec<Block>, Option<u32>, Vec<i64>) {
    let g = &input.geometry;
    let diagram_views: Vec<Option<ViewRect>> = input.diagrams.iter().map(|d| g.user_to_view(d.bbox_user)).collect();
    let hints: Vec<(HintKind, Option<ViewRect>)> = input.hints.iter().map(|h| (h.kind, g.user_to_view(h.rect))).collect();
    let mut blocks = Vec::new();
    let mut group: Vec<&ChessLine> = Vec::new();
    let mut key: Option<usize> = None;
    // The diagram whose box holds the group's lines: they are its text, never joined with lines
    // outside it.
    let mut inside: Option<usize> = None;
    let flush = |blocks: &mut Vec<Block>, group: &mut Vec<&ChessLine>, key: Option<usize>, inside: Option<usize>| {
        if !group.is_empty() {
            let kind = key.and_then(|k| hints.get(k)).map(|h| h.0);
            blocks.push(text_block(kind, group, g, inside.is_some()));
            group.clear();
        }
    };
    let kept: Vec<&ChessLine> = input.text.lines.iter().filter(|l| !is_coordinates(l, &diagram_views)).collect();
    let page_width = input.geometry.view_size().0;
    let columns = columns(&kept, page_width);
    let ordered = column_order(&kept, &columns);
    let gutters = columns.gutters();
    let offsets = folio_offsets(&kept, input.index);
    let folio_lines: Vec<usize> = offsets.iter().filter(|(_, o)| folios.contains(o)).map(|(li, _)| *li).collect();
    let (puzzles, trailing) = caption_numbers(&kept, &diagram_views, &folio_lines);
    // The previous page's trailing label is the first diagram's in reading order.
    let mut carried = carried;
    // Without a gutter, the page's middle stands for one.
    let splits = if gutters.is_empty() { vec![page_width * 0.5] } else { gutters.clone() };
    for item in interleave(&ordered, &diagram_views, &splits, !gutters.is_empty()) {
        match item {
            Item::Diagram(i) => {
                flush(&mut blocks, &mut group, key, inside);
                if let Some(reading) = input.diagrams.get(i) {
                    let mut block = DiagramBlock::from_reading(i, reading);
                    block.puzzle = puzzles.get(i).copied().flatten().or(carried.take());
                    carried = None;
                    blocks.push(Block::Diagram(block));
                }
            }
            Item::Line(line) => {
                let k = hint_of(line, &hints);
                let d = inside_diagram(line, &diagram_views);
                let joins = group.last().is_some_and(|prev| {
                    d == inside
                        && match d {
                            // A diagram's lines are one block, whatever their hints.
                            Some(_) => true,
                            None => continues(prev, line, k, key, &hints),
                        }
                });
                if !joins {
                    flush(&mut blocks, &mut group, key, inside);
                    key = k;
                    inside = d;
                }
                group.push(line);
            }
        }
    }
    flush(&mut blocks, &mut group, key, inside);
    join_block_hyphens(&mut blocks);
    (blocks, trailing, offsets.into_iter().map(|(_, o)| o).collect())
}

/// A word a hyphen cut at the end of one paragraph and the next goes on with (a column's foot
/// and the next column's head, read as two blocks: `cor-` `rect`) is joined into the first, as
/// within a paragraph ([`hyphen_join`]); a paragraph left empty goes.
fn join_block_hyphens(blocks: &mut Vec<Block>) {
    let mut k = 1usize;
    while k < blocks.len() {
        let Some((head, tail)) = blocks.split_at_mut_checked(k) else { break };
        if let (
            Some(Block::Paragraph { inlines: prev, role: BlockRole::Content, .. }),
            Some(Block::Paragraph { inlines: next, role: BlockRole::Content, .. }),
        ) = (head.last_mut(), tail.first_mut())
            && let Some(Inline::Text { text: end, .. }) = prev.last_mut()
            && let Some(Inline::Text { text: start, .. }) = next.first_mut()
            && let Some((joined, remainder)) = hyphen_join(end, start)
        {
            *end = joined;
            if remainder.is_empty() {
                // `next` has a first inline: it was just matched.
                next.remove(0);
            } else {
                *start = remainder;
            }
            if next.is_empty() {
                // `k < blocks.len()`, checked by the loop.
                blocks.remove(k);
                continue;
            }
        }
        k = k.saturating_add(1);
    }
}

/// The page's trailing caption label ([`caption_numbers`]) from its text and its diagrams' boxes
/// (user space), as [`blocks`] finds it. Folios do not matter: a bare number is never a trailing
/// label, and a caption with its word or `№` wins over a bare number for a diagram.
pub(crate) fn trailing_label(text: &crate::chess_text::ChessPageText, geometry: &PageGeometry, diagrams: &[crate::coords::PageRect]) -> Option<u32> {
    let views: Vec<Option<ViewRect>> = diagrams.iter().map(|d| geometry.user_to_view(*d)).collect();
    let kept: Vec<&ChessLine> = text.lines.iter().filter(|l| !is_coordinates(l, &views)).collect();
    caption_numbers(&kept, &views, &[]).1
}

/// Give each text review to the inline it overlaps most; the rest to the page.
fn attach_reviews(input: &PageInput<'_>, blocks: &mut [Block], page: &mut Vec<ReviewFlag>) {
    for review in input.reviews {
        let Some(rect) = user(review.rect, &input.geometry) else {
            page.push(review.flag.clone());
            continue;
        };
        let mut best: Option<(f32, usize, usize)> = None;
        for (bi, block) in blocks.iter().enumerate() {
            for (ii, inline) in block.inlines().iter().enumerate() {
                let overlap = inline.source_rect().map_or(0.0, |r| r.overlap(&rect));
                if overlap > 0.0 && best.is_none_or(|(b, _, _)| overlap > b) {
                    best = Some((overlap, bi, ii));
                }
            }
        }
        let target = best.and_then(|(_, bi, ii)| match blocks.get_mut(bi) {
            Some(Block::Heading { inlines, .. } | Block::Paragraph { inlines, .. }) => inlines.get_mut(ii),
            _ => None,
        });
        match target {
            Some(inline) => inline.read_review_mut().push(review.flag.clone()),
            None => page.push(review.flag.clone()),
        }
    }
}

/// How many pages back a heading is looked for ([`RunningHeads`]): two, for books whose running
/// head alternates between the left and the right page.
pub const RUNNING_HEAD_PAGES: usize = 2;
/// Most headings of one page remembered ([`RunningHeads`]); running heads come first or last.
pub const MAX_PAGE_HEADINGS: usize = 16;

/// The headings of the last [`RUNNING_HEAD_PAGES`] pages walked, to find running heads: a heading
/// whose text one of them also set as a heading at the same height (its top and bottom within
/// half its height) is the page's furniture, not a new section. A magazine sets `Issue 45` atop
/// every page of an issue; read as headings, they ended the game at every page break, and each
/// page's moves waited for a diagram to start from (Chess Evolution 2013: 1,529 of 2,354 moves
/// valid, 1,976 without them). Its first page has no page before it, so the head is a heading
/// there, where the issue starts.
///
/// An opening book's head often holds moves (`Volume 8: 1.e4 e5`) and is read as a paragraph:
/// walked, its moves began a game at every page break. Such a line ([`edge_line`]) is found the
/// same way. One without moves is left in the text: a caption under the last diagram of every
/// page (`White to move`) looks no different.
#[derive(Debug, Default, Clone)]
pub(crate) struct RunningHeads {
    /// Newest last: each page's headings, their text with its spaces collapsed and their box.
    pages: Vec<Vec<(String, UserRect)>>,
}

impl RunningHeads {
    /// The block indices of the page's running heads; the page's headings are remembered for
    /// the pages after it.
    pub(crate) fn page(&mut self, blocks: &[Block]) -> Vec<usize> {
        let mut running = Vec::new();
        let mut here = Vec::new();
        for (bi, block) in blocks.iter().enumerate() {
            let (text, rect) = match block {
                Block::Heading { inlines, source_rect: Some(rect), .. } => (heading_text(inlines), rect),
                Block::Paragraph { inlines, source_rect: Some(rect), .. } if at_edge(blocks, bi, rect) => (edge_line(inlines), rect),
                _ => continue,
            };
            if text.is_empty() {
                continue;
            }
            if self.pages.iter().flatten().any(|(t, r)| *t == text && same_height(r, rect)) {
                running.push(bi);
            }
            if here.len() < MAX_PAGE_HEADINGS {
                here.push((text, *rect));
            }
        }
        if self.pages.len() >= RUNNING_HEAD_PAGES {
            self.pages.remove(0);
        }
        self.pages.push(here);
        running
    }
}

/// A heading's words, its spaces collapsed.
fn heading_text(inlines: &[Inline]) -> String {
    let words: Vec<&str> = inlines
        .iter()
        .filter_map(|i| if let Inline::Text { text, .. } = i { Some(text.as_str()) } else { None })
        .flat_map(str::split_whitespace)
        .collect();
    words.join(" ")
}

/// Most blocks between a running head and the page's edge ([`at_edge`]): the page's number, set
/// apart, comes under a foot or over a head.
const MAX_BEYOND_HEAD: usize = 1;

/// Whether block `bi`, in box `rect`, is the page's first or last, or all but
/// [`MAX_BEYOND_HEAD`] of the others lie on one side of it.
fn at_edge(blocks: &[Block], bi: usize, rect: &UserRect) -> bool {
    let others = || blocks.iter().enumerate().filter(|(o, _)| *o != bi).filter_map(|(_, b)| b.source_rect());
    // User space: y grows upwards.
    let not_under = others().filter(|r| r.y1 > rect.y0).count();
    let not_over = others().filter(|r| r.y0 < rect.y1).count();
    not_under <= MAX_BEYOND_HEAD || not_over <= MAX_BEYOND_HEAD
}

/// The words and moves of a paragraph that begins with words and holds moves, its spaces collapsed
/// and the page's number at either end dropped; empty for any other, a diagram's caption
/// (`Position after: 14.c4`) among them.
fn edge_line(inlines: &[Inline]) -> String {
    let mut words: Vec<&str> = Vec::new();
    let mut moves = false;
    for inline in inlines {
        match inline {
            Inline::Text { text, .. } | Inline::Link { text, .. } => words.extend(text.split_whitespace()),
            Inline::Move(m) => {
                if !words.iter().any(|w| w.chars().filter(|c| c.is_alphabetic()).count() > 2) || after_cue(&words.join(" ")) {
                    return String::new();
                }
                moves = true;
                words.extend(m.text.split_whitespace());
            }
            Inline::Nag { .. } => {}
        }
    }
    let number = |w: &&&str| w.chars().all(|c| c.is_ascii_digit());
    if words.last().as_ref().is_some_and(number) {
        words.pop();
    }
    let from = usize::from(words.first().as_ref().is_some_and(number));
    if moves { words.get(from..).unwrap_or_default().join(" ") } else { String::new() }
}

/// Whether two boxes sit at the same height: top and bottom each within half the first's height.
fn same_height(a: &UserRect, b: &UserRect) -> bool {
    let tolerance = (a.y1 - a.y0).abs() * 0.5;
    (a.y0 - b.y0).abs() <= tolerance && (a.y1 - b.y1).abs() <= tolerance
}

/// Most digits of a page's printed number ([`folio_blocks`]).
pub const MAX_FOLIO_DIGITS: usize = 4;

/// The blocks that are the page's printed number: a paragraph of a bare number (at most
/// [`MAX_FOLIO_DIGITS`] digits) with no block above it or none below it. Walked, it was a comment
/// in the game the page break cut (`{10}`).
fn folio_blocks(blocks: &[Block]) -> Vec<usize> {
    let rects: Vec<(usize, UserRect)> = blocks.iter().enumerate().filter_map(|(bi, b)| Some((bi, b.source_rect()?))).collect();
    let mut out = Vec::new();
    for &(bi, rect) in &rects {
        let Some(Block::Paragraph { inlines, .. }) = blocks.get(bi) else { continue };
        let [Inline::Text { text, .. }] = inlines.as_slice() else { continue };
        let t = text.trim();
        if t.is_empty() || t.len() > MAX_FOLIO_DIGITS || !t.chars().all(|c| c.is_ascii_digit()) {
            continue;
        }
        // User space: y grows upwards. A block wholly above starts at or over the number's top.
        let others = || rects.iter().filter(|(o, _)| *o != bi).map(|(_, r)| r);
        let head = others().all(|r| r.y0 < rect.y1);
        let foot = others().all(|r| r.y1 > rect.y0);
        if head || foot {
            out.push(bi);
        }
    }
    out
}

/// Give a page's text blocks the roles the page decides alone ([`BlockRole`]): its printed number
/// ([`folio_blocks`]) and its games' headers, the players' line and the event's line after it
/// (the next text block: a diagram may come between, the page read across its columns,
/// [`super::header`]), with the game's label before it (`Game 1`, in its block or the one
/// before); the text inside a diagram's box got its role when the lines were grouped
/// ([`blocks`]) and keeps it. Returns each players' line's header as read, the event's in it.
/// The same blocks always get the same roles, so a page built and the same page walked again
/// from its JSON agree, and a page read before roles were kept walks as it did.
fn assign_roles(blocks: &mut [Block]) -> Vec<Option<GameHeader>> {
    let diagram_text = |b: &Block| b.role() == Some(BlockRole::DiagramText);
    for block in blocks.iter_mut() {
        if !diagram_text(block) {
            block.set_role(BlockRole::Content);
        }
    }
    let mut headers: Vec<Option<GameHeader>> = vec![None; blocks.len()];
    // The headers' other blocks: an event's line, a game's label.
    let mut parts: Vec<usize> = Vec::new();
    for (bi, block) in blocks.iter().enumerate() {
        if diagram_text(block) {
            continue;
        }
        let Some(lines) = block_lines(block) else { continue };
        let next = blocks.iter().enumerate().skip(bi.saturating_add(1)).find(|(_, b)| !matches!(b, Block::Diagram(_)) && !diagram_text(b));
        let next_event = |header: &mut GameHeader| match next {
            Some((next, b)) if block_lines(b).is_some_and(|l| event_line(&l.concat(), header)) => Some(next),
            _ => None,
        };
        let header = if let Some(mut header) = players_line(&lines.concat()) {
            parts.extend(next_event(&mut header));
            header
        } else {
            // The players' line without the game's number, under its label or none, is a header
            // only with the event's line under it, in its block or the next.
            let players = match lines.as_slice() {
                [label, rest @ ..] if game_label(label) => rest,
                all => all,
            };
            match players {
                [players] => {
                    let Some(mut header) = bare_players_line(players) else { continue };
                    let Some(next) = next_event(&mut header) else { continue };
                    parts.push(next);
                    header
                }
                [players, event] => {
                    let Some(mut header) = bare_players_line(players) else { continue };
                    if !event_line(event, &mut header) {
                        continue;
                    }
                    header
                }
                _ => continue,
            }
        };
        if let Some(slot) = headers.get_mut(bi) {
            *slot = Some(header);
        }
        // The game's label in the paragraph before (`Game 1`) is the header's too; one set as a
        // heading stays a heading, which the chapters and the book's outline count.
        if let Some(before) = bi.checked_sub(1)
            && let Some(b @ Block::Paragraph { .. }) = blocks.get(before)
            && block_lines(b).is_some_and(|l| matches!(l.as_slice(), [label] if game_label(label)))
        {
            parts.push(before);
        }
    }
    let folios: Vec<usize> = folio_blocks(blocks).into_iter().filter(|&bi| blocks.get(bi).is_some_and(|b| !diagram_text(b))).collect();
    // An event's line, a game's label and the page's number are no game's header of their own.
    for &bi in parts.iter().chain(&folios) {
        if let Some(slot) = headers.get_mut(bi) {
            *slot = None;
        }
    }
    for (bi, block) in blocks.iter_mut().enumerate() {
        if folios.contains(&bi) {
            block.set_role(BlockRole::Folio);
        } else if parts.contains(&bi) || headers.get(bi).is_some_and(Option::is_some) {
            block.set_role(BlockRole::GameHeader);
        }
    }
    headers
}

/// A text block's lines (its text runs, a line each), when it holds nothing but text: no move,
/// sign or figurine.
fn block_lines(block: &Block) -> Option<Vec<&str>> {
    let (Block::Heading { inlines, .. } | Block::Paragraph { inlines, .. }) = block else { return None };
    inlines.iter().map(|inline| if let Inline::Text { text, .. } = inline { Some(text.as_str()) } else { None }).collect()
}

/// Run the page's blocks through the game walker, recording what became of each move.
/// `trailing` is the page's trailing caption label ([`caption_numbers`]), the next page's first
/// diagram's.
///
/// A label is a diagram's caption, not a solution, when a diagram beside it (the block before or
/// after) has its number, or when it is the trailing label after the page's last diagram: it
/// does not count among the solutions ([`Name::caption`]).
///
/// A running head ([`RunningHeads`]) is passed over: it ends no game and names no chapter or
/// solution. So are the page's furniture ([`assign_roles`]): its printed number, a header's
/// event line and a diagram's own text. A game's header (its players' line and its event's,
/// [`super::header`]) ends the open game, and the next game takes its tags.
///
/// Returns the page's running heads, by their place among its blocks
/// ([`super::ChessPage::running_heads`]).
pub(crate) fn walk(page: u32, ocr: bool, blocks: &mut [Block], walker: &mut Walker, trailing: Option<u32>, heads: &mut RunningHeads) -> Vec<u32> {
    for block in blocks.iter_mut() {
        if let Block::Heading { inlines, .. } | Block::Paragraph { inlines, .. } = block {
            inlines.iter_mut().filter_map(|i| if let Inline::Move(m) = i { Some(m) } else { None }).for_each(unwalked);
        }
    }
    walker.read_by_ocr(ocr || old_ocr(blocks));
    mend_weights(blocks);
    let numbers: Vec<Option<u32>> = blocks.iter().map(|b| if let Block::Diagram(d) = b { d.puzzle } else { None }).collect();
    let last_diagram = blocks.iter().rposition(|b| matches!(b, Block::Diagram(_)));
    let skipped = heads.page(blocks);
    let mut headers = assign_roles(blocks);
    let bold = bold_moves(blocks, &skipped);
    let printed = printed_moves(blocks, &skipped);
    let spoken_before: Vec<bool> = (0..blocks.len()).map(|bi| speaks_of_the_move_before(blocks, bi)).collect();
    // The number that ended the paragraph before, for the move that starts the next.
    let mut left: Option<MoveNumber> = None;
    // The number of the next position in words ([`worded`]), past the page's diagrams.
    let shown = blocks.iter().filter_map(|b| if let Block::Diagram(d) = b { Some(d.number) } else { None }).max();
    let mut words_from = shown.map_or(0, |n| n.saturating_add(1));
    for (bi, block) in blocks.iter_mut().enumerate() {
        if skipped.contains(&bi) {
            continue;
        }
        if let Some(header) = headers.get_mut(bi).and_then(Option::take) {
            walker.header(header, page, block.source_rect());
            continue;
        }
        // The page's furniture: its number, a header's event line, a diagram's own text.
        if block.role().is_some_and(|r| !r.is_content()) {
            continue;
        }
        let mut left_number = left.take();
        let caption = |n: u32| {
            let beside = |j: Option<usize>| j.and_then(|j| numbers.get(j)).copied().flatten() == Some(n);
            beside(bi.checked_sub(1)) || beside(bi.checked_add(1)) || (trailing == Some(n) && last_diagram.is_none_or(|d| d < bi))
        };
        let name = |(number, chapter): (u32, Option<u32>)| Name { number, chapter, caption: caption(number) };
        match block {
            Block::Diagram(d) => {
                let r = d.reading.as_ref();
                // The position the book's PGN confirmed, else the one read (plan A9-L6b: the
                // reading stays what was printed).
                let confirmed = d.confirmed().and_then(|f| pdfcraft_chess::fen::Fen::parse(f).ok());
                let read = || r.filter(|r| r.legal()).and_then(|r| pdfcraft_chess::fen::Fen::parse(&r.fen).ok());
                walker.diagram(Seed {
                    page,
                    diagram: d.number,
                    puzzle: d.puzzle,
                    side_assumed: confirmed.is_none()
                        && r.is_some_and(|r| r.side_assumed() || (r.side_open() && !spoken_before.get(bi).copied().unwrap_or(false))),
                    fen: confirmed.or_else(|| d.told_by_moves().and_then(|f| pdfcraft_chess::fen::Fen::parse(f).ok())).or_else(read),
                    accepted: r.is_some_and(|r| r.accepted),
                    worded: false,
                });
            }
            Block::Heading { inlines, .. } => {
                let texts: Vec<&str> =
                    inlines.iter().filter_map(|i| if let Inline::Text { text, .. } = i { Some(text.as_str()) } else { None }).collect();
                let title = texts.join(" ");
                walker.heading(heading_keys(&title));
                if is_solutions(&title) {
                    walker.solutions();
                }
                // A solution's heading names its exercise (`Ex. 6–12`): its moves start from it.
                let text = texts.concat();
                if let Some(label) = solution_name(&text).or_else(|| example_name(&text).filter(|_| walker.solving())) {
                    walker.puzzle(name(label));
                }
            }
            Block::Paragraph { inlines, .. } => {
                walker.paragraph();
                // A number alone just before a first move (`1675 1.Rd3+`) names a puzzle too.
                let solutions: Vec<Option<u32>> = (0..inlines.len())
                    .map(|k| match (inlines.get(k), inlines.get(k + 1)) {
                        (Some(Inline::Text { text, .. }), Some(Inline::Move(m))) if m.number.is_some_and(|n| n.number == 1) => {
                            let t = text.trim();
                            (!t.is_empty() && t.len() <= 5 && t.chars().all(|c| c.is_ascii_digit())).then(|| t.parse().ok()).flatten()
                        }
                        _ => None,
                    })
                    .collect();
                let alone = inlines.len() == 1;
                let worded = worded(inlines);
                let listed = [squares_listed(inlines), worded.listed].concat();
                let mut positions = worded.positions.into_iter().peekable();
                for k in 0..=inlines.len() {
                    while let Some((_, position)) = positions.next_if(|(at, _)| *at <= k) {
                        walker.diagram(Seed {
                            page,
                            diagram: words_from,
                            puzzle: None,
                            fen: Some(position.fen),
                            accepted: true,
                            side_assumed: position.side_assumed,
                            worded: true,
                        });
                        words_from = words_from.saturating_add(1);
                    }
                    if listed.contains(&k) {
                        // Left as [`unwalked`] wrote it: no move to judge.
                        if let Some(Inline::Move(m)) = inlines.get(k) {
                            walker.text(&m.text);
                        }
                        continue;
                    }
                    if let Some(Inline::Move(m)) = inlines.get(k) {
                        let mut ahead = run_after(inlines, k);
                        if m.bold {
                            let line =
                                bold.binary_search_by_key(&(bi, k), |b| b.0).ok().and_then(|at| bold.get(at..)).map(bold_line).unwrap_or_default();
                            if line.len() > ahead.len() {
                                ahead = line;
                            }
                        }
                        let implied = implied_number(inlines, k);
                        walker.look_ahead(ahead, implied);
                        if let Some(number) = m.number.or(implied) {
                            let at = printed.iter().position(|(place, _)| *place == (bi, k));
                            walker.look_past(at.and_then(|at| printed.get(at..)).map(|printed| line_after(number, printed)).unwrap_or_default());
                        }
                    }
                    // Anything but space before the move, and the number is not its own.
                    let number =
                        if matches!(inlines.get(k), Some(Inline::Text { text, .. }) if text.trim().is_empty()) { None } else { left_number.take() };
                    let Some(inline) = inlines.get_mut(k) else { break };
                    match inline {
                        Inline::Text { text, .. } | Inline::Link { text, .. } => {
                            // A solution names its puzzle (`№191. Lasker – Steinitz`): its moves
                            // start from that puzzle's diagram.
                            if let Some(label) = solution_name(text).or_else(|| example_name(text).filter(|_| walker.solving())) {
                                walker.puzzle(name(label));
                            } else if let Some(n) = solutions.get(k).copied().flatten() {
                                walker.solution(name((n, None)));
                            }
                            walker.text(text);
                            if alone && is_solutions(text) {
                                walker.solutions();
                            }
                        }
                        Inline::Nag { code, .. } => walker.nag(*code),
                        Inline::Move(m) => played(m, m.number.or(number), page, walker),
                    }
                }
                if let Some(Inline::Text { text, .. }) = inlines.last() {
                    left = number_left(text);
                }
            }
        }
    }
    // A page holds far fewer than `u32::MAX` blocks; a place past it names none.
    skipped.into_iter().filter_map(|bi| u32::try_from(bi).ok()).collect()
}

/// The move number a paragraph's last text ends with, its move printed on the next line, which a
/// layout can make another paragraph: Black's (`the strength of the set-up:14...`), or White's
/// when no word comes before it (`8.`; not `on page 12.`).
pub(super) fn number_left(text: &str) -> Option<MoveNumber> {
    let text = text.trim_end();
    let (rest, black) = match text.strip_suffix("...").or_else(|| text.strip_suffix('\u{2026}')) {
        Some(rest) => (rest, true),
        None => (text.strip_suffix('.')?, false),
    };
    let before = rest.trim_end_matches(|c: char| c.is_ascii_digit());
    let digits = rest.get(before.len()..).filter(|d| (1..=3).contains(&d.len()))?;
    let number: u16 = digits.parse().ok().filter(|n| *n > 0)?;
    let last = before.trim_end().chars().next_back();
    let own = if black { !before.ends_with(['.', '-', '\u{2013}', '/']) } else { last.is_none_or(|c| matches!(c, ':' | ';' | '(' | '[')) };
    own.then_some(MoveNumber { number, black })
}

/// The number of move `k` of `inlines`, printed without one, by the first number of the moves right
/// after it ([`run_after`]): `♘f6 5.d3` is `4...♘f6`.
pub(super) fn implied_number(inlines: &[Inline], k: usize) -> Option<MoveNumber> {
    let Some(Inline::Move(first)) = inlines.get(k) else { return None };
    if first.number.is_some() {
        return None;
    }
    let mut plies = 0u32;
    for inline in inlines.iter().skip(k.saturating_add(1)) {
        match inline {
            Inline::Text { text, .. } if text.trim().is_empty() => {}
            Inline::Nag { .. } => {}
            Inline::Move(m) if m.bold == first.bold => {
                plies = plies.saturating_add(1);
                if let Some(n) = m.number {
                    return ply_of(n).checked_sub(plies).map(number_of);
                }
                if plies as usize >= MAX_AHEAD {
                    return None;
                }
            }
            _ => return None,
        }
    }
    None
}

/// The most moves looked at after one ([`run_after`]): two lines of an opening book can part ten
/// moves after a move both took.
const MAX_AHEAD: usize = 16;

/// The moves printed right after move `k` of `inlines`, nothing but spaces and signs between them
/// and in its weight: its line's next moves.
pub(super) fn run_after(inlines: &[Inline], k: usize) -> Vec<San> {
    let Some(Inline::Move(first)) = inlines.get(k) else { return Vec::new() };
    let mut next = first.number;
    let mut out = Vec::new();
    for inline in inlines.iter().skip(k.saturating_add(1)) {
        match inline {
            Inline::Text { text, .. } if text.trim().is_empty() => {}
            Inline::Nag { .. } => {}
            Inline::Move(m) if m.bold == first.bold => {
                next = next.and_then(|n| {
                    let number = if n.black { n.number.checked_add(1)? } else { n.number };
                    Some(MoveNumber { number, black: !n.black })
                });
                if m.number.is_some() && next.is_some() && m.number != next {
                    break;
                }
                next = next.or(m.number);
                // A rank not settled yet says nothing of the moves before it.
                if is_unsettled(&m.text) {
                    break;
                }
                let Ok(san) = San::read(m.read_san(), Lang::En) else { break };
                out.push(san);
                if out.len() >= MAX_AHEAD {
                    break;
                }
            }
            _ => break,
        }
    }
    out
}

/// A move in regular type between two in bold, the three printed one after another with nothing but
/// signs between them and their numbers in order, is the bold line's own: a scan's text layer gave
/// it the wrong weight (`14...b5 15.Qg4 0-0 16.Nbd2`, only `15.Qg4` regular). A book that changes
/// its type for a variation says so with a bracket or a word.
fn mend_weights(blocks: &mut [Block]) {
    for block in blocks.iter_mut() {
        let Block::Paragraph { inlines, .. } = block else { continue };
        // The moves printed right after one another, up to the last three: their places, whether
        // they are bold, and the last one's number.
        let mut run: Vec<(usize, bool)> = Vec::new();
        let mut at: Option<MoveNumber> = None;
        let mut light = Vec::new();
        for (k, inline) in inlines.iter().enumerate() {
            match inline {
                Inline::Move(m) => {
                    let next = at.and_then(move_after);
                    if m.number.is_some() && m.number != next {
                        run.clear();
                    }
                    at = m.number.or(next);
                    run.push((k, m.bold));
                    if let [.., (_, true), (light_at, false), (_, true)] = run.as_slice()
                        && at.is_some()
                    {
                        light.push(*light_at);
                    }
                }
                Inline::Nag { .. } => {}
                Inline::Text { text, .. } if text.trim().is_empty() => {}
                _ => {
                    run.clear();
                    at = None;
                }
            }
        }
        for k in light {
            if let Some(Inline::Move(m)) = inlines.get_mut(k) {
                m.bold = true;
            }
        }
    }
}

/// A move in bold of the page: its block and its place in it, its number and its SAN as read.
type BoldMove = ((usize, usize), Option<MoveNumber>, String);

/// The page's moves in bold, in the text's order, its running heads (`skipped`) passed over.
fn bold_moves(blocks: &[Block], skipped: &[usize]) -> Vec<BoldMove> {
    let mut out = Vec::new();
    for (bi, block) in blocks.iter().enumerate().filter(|(bi, _)| !skipped.contains(bi)) {
        let Block::Paragraph { inlines, .. } = block else { continue };
        for (k, inline) in inlines.iter().enumerate() {
            if let Inline::Move(m) = inline
                && m.bold
            {
                // One with its rank not settled yet ends the line looked at ([`bold_line`]).
                let san = if is_unsettled(&m.text) { String::new() } else { m.read_san().to_owned() };
                out.push(((bi, k), m.number, san));
            }
        }
    }
    out
}

/// The next moves of the line in bold that `moves` begin, whatever is printed between them: a book
/// that sets its main line in bold comments on a move before it goes on. A move with another number
/// than the next one's ends it.
fn bold_line(moves: &[BoldMove]) -> Vec<San> {
    let mut out = Vec::new();
    let Some((_, Some(first), _)) = moves.first() else { return out };
    let mut at = *first;
    for (_, number, san) in moves.iter().skip(1).take(MAX_AHEAD) {
        let Some(n) = (if at.black { at.number.checked_add(1) } else { Some(at.number) }) else { break };
        at = MoveNumber { number: n, black: !at.black };
        if number.is_some_and(|n| n != at) {
            break;
        }
        let Ok(san) = San::read(san, Lang::En) else { break };
        out.push(san);
    }
    out
}

/// What a page prints between its moves, and the moves, for the line a move goes on in.
enum Printed {
    /// A move: its number, its SAN as read (empty with its rank not settled yet) and its weight.
    Move { number: Option<MoveNumber>, san: String, bold: bool },
    /// Words: how many brackets they close of those opened before them, then how many they open, and
    /// whether they leave a sentence open (`when`, `and now`).
    Words { closed: usize, opened: usize, hanging: bool },
    /// A paragraph's start.
    Paragraph,
    /// A heading: no line goes on past it.
    Heading,
}

/// The page's moves and what is between them, in the text's order, its running heads (`skipped`)
/// and furniture passed over: each with its block and its place in it.
fn printed_moves(blocks: &[Block], skipped: &[usize]) -> Vec<((usize, usize), Printed)> {
    let mut out = Vec::new();
    for (bi, block) in blocks.iter().enumerate().filter(|(bi, b)| !skipped.contains(bi) && b.role().is_none_or(|r| r.is_content())) {
        let inlines = match block {
            Block::Paragraph { inlines, .. } => inlines,
            Block::Heading { .. } => {
                out.push(((bi, usize::MAX), Printed::Heading));
                continue;
            }
            Block::Diagram(_) => continue,
        };
        out.push(((bi, usize::MAX), Printed::Paragraph));
        for (k, inline) in inlines.iter().enumerate() {
            let item = match inline {
                Inline::Move(m) => {
                    let san = if is_unsettled(&m.text) { String::new() } else { m.read_san().to_owned() };
                    Printed::Move { number: m.number, san, bold: m.bold }
                }
                Inline::Text { text, .. } | Inline::Link { text, .. } if !text.trim().is_empty() => {
                    let (mut closed, mut opened) = (0usize, 0usize);
                    for c in text.chars() {
                        match c {
                            '(' | '[' => opened = opened.saturating_add(1),
                            ')' | ']' if opened > 0 => opened = opened.saturating_sub(1),
                            ')' | ']' => closed = closed.saturating_add(1),
                            _ => {}
                        }
                    }
                    Printed::Words { closed, opened, hanging: text.trim_end().ends_with(|c: char| c.is_alphabetic() || matches!(c, ',' | ':')) }
                }
                _ => continue,
            };
            out.push(((bi, k), item));
        }
    }
    out
}

/// The next moves of the line the move `printed` begins with, past the words, brackets and paragraphs
/// between them (`number` is that move's, printed or told by the moves after it): each printed right
/// after the one before it, or with the number that follows its. A paragraph that starts with an earlier number is an alternative's and is
/// passed over, unless it breaks off in a sentence the next move goes on with; any other number ends the
/// line, and so do a heading and the end of the bracket the move is in.
fn line_after(number: MoveNumber, printed: &[((usize, usize), Printed)]) -> Vec<San> {
    let mut out = Vec::new();
    let Some((_, Printed::Move { bold: weight, .. })) = printed.first() else { return out };
    let (mut at, mut depth) = (number, 0usize);
    // Nothing but signs since the last move; no move yet in the paragraph.
    let (mut close, mut starts) = (true, false);
    // The last move of the paragraph being passed over, or of the one just passed over that broke
    // off in a sentence.
    let (mut aside, mut passed): (Option<MoveNumber>, Option<MoveNumber>) = (None, None);
    let mut broken = false;
    for (_, item) in printed.iter().skip(1).take(MAX_LINE_ITEMS) {
        match item {
            Printed::Heading => break,
            Printed::Paragraph if depth > 0 => break,
            Printed::Paragraph => {
                passed = aside.take().filter(|_| broken).or(passed);
                (close, starts) = (false, true);
            }
            Printed::Words { closed, opened, hanging } => {
                broken = *hanging;
                let Some(left) = depth.checked_sub(*closed) else { break };
                depth = left.saturating_add(*opened);
                close = false;
            }
            Printed::Move { .. } if depth > 0 => {}
            Printed::Move { number, .. } if aside.is_some() => {
                aside = number.or_else(|| aside.filter(|_| close).and_then(move_after)).or(aside);
                (close, broken) = (true, false);
            }
            Printed::Move { bold, .. } if bold != weight => {
                if *bold {
                    break;
                }
                close = false;
            }
            Printed::Move { number, san, .. } => {
                let Some(next) = move_after(at) else { break };
                match number {
                    Some(n) if *n == next && passed.and_then(move_after) != Some(next) => {}
                    None if close => {}
                    // A square or a move only spoken of.
                    None => continue,
                    Some(n) if starts && ply_of(*n) < ply_of(next) => {
                        (aside, close, broken) = (Some(*n), true, false);
                        continue;
                    }
                    Some(_) => break,
                }
                let Ok(san) = San::read(san, Lang::En) else { break };
                out.push(san);
                if out.len() >= MAX_AHEAD {
                    break;
                }
                (at, close, starts, passed) = (next, true, false, None);
            }
        }
    }
    out
}

/// The number of the move after the one numbered `n`.
fn move_after(n: MoveNumber) -> Option<MoveNumber> {
    let number = if n.black { n.number.checked_add(1)? } else { n.number };
    Some(MoveNumber { number, black: !n.black })
}

/// The most items ([`Printed`]) looked at after a move for its line ([`line_after`]).
const MAX_LINE_ITEMS: usize = 200;

/// Move `m`'s walk part as before any walk (plan A9-L0a): unchecked, its SAN as read, no position
/// or node, its flags the reader's and then the link's it had (the link's own, which only linking
/// again replaces). Every move of a page walked starts so, played or not (a move in a heading, a
/// running head or a page number is not played), so nothing the last walk wrote stays.
fn unwalked(m: &mut MoveInline) {
    let linked: Vec<ReviewFlag> = m.review.iter().filter(|f| matches!(f, ReviewFlag::FromReference { .. })).cloned().collect();
    m.review = m.read_review.clone();
    m.review.extend(linked);
    m.san = m.read_san().to_owned();
    m.status = MoveStatus::Unchecked;
    m.fen = None;
    m.game = None;
}

/// Whether the first move printed after the diagram of block `bi` is another choice for the very move
/// that led to it (`Black should have played 14...Bb7` under a diagram where White plays move 15):
/// it is numbered just before the diagram's own move, which the line in bold then goes on with.
fn speaks_of_the_move_before(blocks: &[Block], bi: usize) -> bool {
    let Some(Block::Diagram(d)) = blocks.get(bi) else { return false };
    let Some(fen) = d.reading.as_ref().and_then(|r| pdfcraft_chess::fen::Fen::parse(&r.fen).ok()) else { return false };
    let black = fen.side() == Some(pdfcraft_chess::placement::Color::Black);
    let Ok(number) = fen.fullmove_number().try_into() else { return false };
    let own = ply_of(MoveNumber { number, black });
    let after = blocks.iter().skip(bi.saturating_add(1)).take_while(|b| !matches!(b, Block::Diagram(_)));
    let mut moves = after.flat_map(Block::inlines).filter_map(|i| if let Inline::Move(m) = i { Some(m) } else { None });
    let first = moves.next().filter(|m| !m.bold).and_then(|m| m.number);
    first.is_some_and(|n| ply_of(n).saturating_add(1) == own) && moves.find(|m| m.bold).and_then(|m| m.number).is_some_and(|n| ply_of(n) == own)
}

/// The fewest squares named one after another that are a list ([`squares_listed`]).
const MIN_LISTED: usize = 4;

/// The places in `inlines` of the squares a list names, read as moves: where the pieces of a
/// position stand (`White: ♔d2, ♘b2, ♖c1, a2`) or which pawns are weak (`b6, b7, e6 and
/// g6`). At least [`MIN_LISTED`] in a row, each a piece and a square with no number, capture or check, a
/// comma after each but the last two. A line of play has numbers, and no commas.
fn squares_listed(inlines: &[Inline]) -> Vec<usize> {
    let mut out = Vec::new();
    let mut run: Vec<usize> = Vec::new();
    let mut commas = 0usize;
    let mut close = |run: &mut Vec<usize>, commas: &mut usize| {
        if run.len() >= MIN_LISTED && commas.saturating_add(2) >= run.len() {
            out.append(run);
        }
        run.clear();
        *commas = 0;
    };
    for (k, inline) in inlines.iter().enumerate() {
        match inline {
            Inline::Move(m) if m.number.is_none() && is_square(m.read_san()) => run.push(k),
            Inline::Text { text, .. } if !run.is_empty() => {
                let word = text.trim_matches(|c: char| c.is_whitespace() || matches!(c, ',' | '\'' | '.'));
                commas = commas.saturating_add(usize::from(text.contains(',')));
                if !(word.is_empty() || LIST_WORDS.contains(&word)) {
                    close(&mut run, &mut commas);
                }
            }
            _ => close(&mut run, &mut commas),
        }
    }
    close(&mut run, &mut commas);
    out
}

/// The words for "and" before a list's last square.
const LIST_WORDS: [&str; 6] = ["and", "e", "y", "und", "et", "en"];

/// Whether an English SAN is a piece, or a pawn, and its square alone: `Nb2`, `a2`.
fn is_square(san: &str) -> bool {
    let square = san.strip_prefix(['K', 'Q', 'R', 'B', 'N']).unwrap_or(san);
    matches!(square.as_bytes(), [b'a'..=b'h', b'1'..=b'8'])
}

/// Play move `m` of page `page` from its reading alone (the SAN read, its number, text, weight
/// and box), and write what the walk decided: status, SAN, position, node, and its repair flag
/// after the reader's (before the link's).
fn played(m: &mut MoveInline, number: Option<MoveNumber>, page: u32, walker: &mut Walker) {
    // The English SAN reads back as the move it was written from.
    let Ok(san) = San::read(m.read_san(), Lang::En) else { return };
    let out = walker.play(number, &san, &m.text, m.bold, Loc { page, rect: m.source_rect });
    m.status = out.status;
    if let Some(s) = out.san {
        m.san = s;
    }
    m.fen = out.fen;
    m.game = out.node;
    for flag in [out.repaired, out.mismatch].into_iter().flatten() {
        let at = m.review.iter().position(|f| matches!(f, ReviewFlag::FromReference { .. })).unwrap_or(m.review.len());
        m.review.insert(at, flag);
    }
}

/// The language the page's prose votes for by its function words
/// ([`crate::chess_text::ChessPageText::prose`]), as a tag; empty when it says too little.
fn prose_lang(text: &crate::chess_text::ChessPageText) -> LangTag {
    text.prose().guess().map(LangTag::of).unwrap_or_default()
}

fn poor_reason(reason: &PoorReason) -> String {
    match reason {
        PoorReason::Type0WithoutUnicode { ratio } => format!("two-byte codes with no Unicode text ({:.0}% of glyphs)", ratio * 100.0),
        PoorReason::ReplacementChars { ratio } => format!("replacement characters ({:.0}% of glyphs)", ratio * 100.0),
        PoorReason::DeadMap { ratio } => format!("characters with no text ({:.0}% of glyphs)", ratio * 100.0),
        PoorReason::UnresolvedChessCodes { glyphs } => format!("{glyphs} chess-font glyphs not resolved"),
        PoorReason::GarbledPieces { words } => format!("{words} moves whose piece is a stray symbol (an earlier OCR layer)"),
        PoorReason::HiddenOcrLayer { ratio } => format!("invisible text over an image of the page ({:.0}% of glyphs)", ratio * 100.0),
    }
}

/// One page, with the caption label `carried` from the page before it and the page-number
/// offsets `folios` seen before ([`blocks`]); also the label this page leaves for the next, and
/// its own page-number offsets.
pub(crate) fn page(
    input: &PageInput<'_>,
    walker: &mut Walker,
    heads: &mut RunningHeads,
    carried: Option<u32>,
    folios: &[i64],
) -> (ChessPage, Option<u32>, Vec<i64>) {
    let (mut blocks, trailing, offsets) = blocks(input, carried, folios);
    let mut review: Vec<ReviewFlag> = input.text.unknown_chess_fonts.iter().map(|f| ReviewFlag::UnknownChessFont { font: f.to_string() }).collect();
    if let TextQuality::Poor { reason } = &input.text.quality {
        review.push(ReviewFlag::PoorTextLayer { reason: poor_reason(reason) });
    }
    attach_reviews(input, &mut blocks, &mut review);
    let running_heads = walk(input.index, input.ocr, &mut blocks, walker, trailing, heads);
    // A page of descriptive notation (plan A9-L7, R6-07): more of its words than moves read.
    let descriptive = crate::chess_text::descriptive::descriptive_words(input.text);
    let moves = blocks.iter().flat_map(Block::inlines).filter(|i| matches!(i, Inline::Move(_))).count();
    if descriptive.words >= crate::chess_text::descriptive::MIN_DESCRIPTIVE_WORDS && descriptive.words > moves {
        review.push(ReviewFlag::DescriptiveNotation { words: descriptive.words, examples: descriptive.examples });
    }
    let page = ChessPage {
        index: input.index,
        lang: LangTag::of(input.text.lang.lang),
        text_lang: prose_lang(input.text),
        text_layer: (&input.text.quality).into(),
        ocr: input.ocr,
        blocks,
        review,
        trailing,
        running_heads,
    };
    (page, trailing, offsets)
}
