//! Whether a page's text layer can be believed, or the page needs OCR.
//!
//! A text layer can be confidently wrong: a subset font with a missing or empty `ToUnicode` map
//! draws correctly on screen and extracts as garbage. The checks run in a fixed order and the
//! first that fails names the reason, so the same page always gets the same verdict:
//!
//! 1. **Missing**: not one visible glyph. The page is a scan.
//! 2. **Type0 without usable Unicode**: more than [`MAX_BAD_RATIO`] of the glyphs extract as
//!    nothing usable, and at least half of those were shown with two-byte codes. Those codes are glyph
//!    indices of a Type0 (CID) font, which mean nothing without a `ToUnicode` map.
//! 3. **Replacement characters** or a **dead map**: the same share, of U+FFFD, or of empty,
//!    U+0000, control and private-use text.
//! 4. **Unresolved chess codes**: at least [`MIN_UNRESOLVED`] glyphs are set in a chess font
//!    the catalogue does not know, or stand where a piece belongs under a figurine-font code that
//!    is not a piece letter. Their letters would be read as the wrong pieces.
//! 5. **Garbled pieces**: at least [`MIN_GARBLED`] words are a stray symbol and a square (`&xe5`,
//!    `®f7`, `^d5`), or a few signs for one figurine (`<£>c5`, `4>g6`): an earlier OCR program's
//!    invisible layer over a scanned book, which read the figurines as whatever symbol looked
//!    closest. Beside [`MIN_SIGNS`] of them an `H` and a square (`Hf7`) is a rook lost the same way
//!    ([`is_h_rook`]). So do [`MIN_OCR_RANKS`] moves with a letter for the rank (`KfS`, `22.Rael`,
//!    `Nxfi`), which no book's own program sets. The page is to be read again with chess OCR.
//! 6. **Hidden OCR layer**: more than [`MAX_HIDDEN_RATIO`] of the glyphs are drawn invisibly
//!    (`3 Tr`) on a page that is a picture. That is the layer FineReader, Acrobat or Tesseract
//!    write over a scan, and a general OCR guesses at figurines and annotation symbols. The text
//!    layer cannot tell whether images cover the page, so this check is the caller's
//!    ([`over_page_image`]), made once it knows.
//!
//! Glyphs of chess diagram fonts are left out of the ratios: they are a position, which the
//! diagram detector reads from their codes, not language.

/// Above this share of unusable glyphs the layer is poor (the reference measured 15% as the
/// limit of "implausible characters" before a page falls through to OCR).
pub const MAX_BAD_RATIO: f32 = 0.15;

/// This many unresolved chess glyphs make the layer poor. One stray glyph in an unknown chess
/// font is not worth an OCR pass; a few mean a whole font's moves are unreadable.
pub const MIN_UNRESOLVED: usize = 3;

/// This many garbled piece words make the layer poor: one `&e4` can be a typo, a few are a
/// figurine the layer lost every time.
pub const MIN_GARBLED: usize = 3;

/// The garbled piece words that make an `H` before a square a lost rook too. Alone it is a
/// Hungarian knight.
pub const MIN_SIGNS: usize = 2;

/// The moves with a letter for the rank ([`is_ocr_rank`]) that show a page's layer to be an OCR's.
/// One can be a typo.
pub const MIN_OCR_RANKS: usize = 2;

/// The most characters a lost figurine was read as (`<£>`, `£}`).
const MAX_SIGN_CHARS: usize = 4;

/// Above this share of invisible glyphs, a layer over a picture of the page is another program's
/// OCR: "mostly invisible". Born-digital text has none; a scan's OCR layer has nothing else.
pub const MAX_HIDDEN_RATIO: f32 = 0.5;

/// The verdict on one page's text layer.
#[derive(Clone, Debug, PartialEq)]
pub enum TextQuality {
    /// The layer can be read as it is.
    Good,
    /// The layer exists but cannot be trusted; read the page with OCR instead.
    Poor { reason: PoorReason },
    /// The page has no text layer: it is a scan.
    Missing,
}

/// Why a text layer was judged poor. Ratios are shares (0 to 1) of the page's judged glyphs.
#[derive(Clone, Debug, PartialEq)]
pub enum PoorReason {
    /// Two-byte codes (a Type0 font) with no usable Unicode text.
    Type0WithoutUnicode { ratio: f32 },
    /// Glyphs that extract as U+FFFD.
    ReplacementChars { ratio: f32 },
    /// Glyphs whose Unicode map is dead: empty, U+0000, control or private-use text.
    DeadMap { ratio: f32 },
    /// Glyphs in chess fonts whose codes could not be resolved to what they draw.
    UnresolvedChessCodes { glyphs: usize },
    /// Words that are a stray symbol and a square, where a figurine was lost.
    GarbledPieces { words: usize },
    /// Glyphs drawn invisibly over a picture of the page: another program's OCR of a scan.
    HiddenOcrLayer { ratio: f32 },
}

/// Counts gathered while mapping a page's glyphs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct GlyphStats {
    /// Visible glyphs of any font, diagram fonts included.
    pub visible: usize,
    /// Visible glyphs outside diagram fonts: the ones judged.
    pub judged: usize,
    /// Judged glyphs whose text is U+FFFD.
    pub replacement: usize,
    /// Judged glyphs whose text is dead (empty, U+0000, control, private use).
    pub dead: usize,
    /// Of `replacement + dead`, those shown with a two-byte code.
    pub wide_bad: usize,
    /// Chess-font glyphs whose meaning is unknown.
    pub unresolved: usize,
    /// Judged glyphs drawn invisibly (`3 Tr`).
    pub invisible: usize,
    /// Words that are a stray symbol and a square (`&xe5`).
    pub garbled: usize,
    /// Words that are an `H` and a square (`Hf7`), a rook's figurine when others are garbled.
    pub h_rooks: usize,
    /// Words that are a move with a letter for its rank (`KfS`, `22.Rael`).
    pub ocr_ranks: usize,
}

/// Whether a word is a stray symbol where a figurine belongs, then a square: `&xe5`, `®f7`,
/// `^d5`, `§fl` (an OCR'd `1`), or a few signs of which one is such a symbol: `<£>c5`, `£}f3`,
/// `34.4>d3`. The symbol is no letter, digit, figurine or punctuation a move is written with.
pub(crate) fn is_garbled_piece(word: &[char]) -> bool {
    const MOVE_PUNCTUATION: &str = ".…-–—,;:()[]{}\"'«»“”‘’!?+#=/×";
    let signs = after_number(word);
    let mut stray = false;
    for (k, &c) in signs.iter().take(MAX_SIGN_CHARS).enumerate() {
        if c.is_alphabetic() || c.is_whitespace() || pdfcraft_chess::san::figurine_piece(c).is_some() {
            return false;
        }
        stray |= !c.is_numeric() && !MOVE_PUNCTUATION.contains(c);
        if stray && signs.get(k.saturating_add(1)..).is_some_and(starts_with_square) {
            return true;
        }
    }
    false
}

/// Whether a word is an `H` and a square (`Hf7`, `39...Hd8`, `Hfc8`, `H3c7`, `Hxc2+`): what
/// another program's OCR makes of a rook's figurine.
pub(crate) fn is_h_rook(word: &[char]) -> bool {
    let ['H', rest @ ..] = after_number(word) else { return false };
    let from = matches!(rest, ['a'..='h' | '1'..='8', ..]).then(|| rest.get(1..)).flatten();
    let exact = |rest: &[char]| matches!(rest, ['x' | ':', 'a'..='h', '1'..='8', ..] | ['a'..='h', '1'..='8', ..]);
    exact(rest) || from.is_some_and(exact)
}

/// Whether a word is a piece's move with a letter for the rank: an `S` or a `B` for the 8
/// (`KfS`, `RfB`), or an `I`, an `l` or an `i`, its ligature too, for the 1 (`ReI`, `22.Rael`,
/// `Nxfi`). The last two need a move
/// number or a capture, as `Nel` and `Bel` are words.
pub(crate) fn is_ocr_rank(word: &[char]) -> bool {
    let signs = after_number(word);
    let numbered = signs.len() < word.len() && word.iter().any(char::is_ascii_digit);
    let end = signs.iter().rposition(|c| !"+#!?,.;:)]".contains(*c)).map_or(0, |k| k.saturating_add(1));
    let Some(['K' | 'Q' | 'R' | 'B' | 'N', rest @ ..]) = signs.get(..end) else { return false };
    let (before, rank) = match rest {
        [before @ .., '\u{FB01}'] => (before, 'i'),
        [before @ .., 'a'..='h', rank] => (before, *rank),
        _ => return false,
    };
    let (from, capture) = match before {
        [from @ .., 'x'] => (from, true),
        from => (from, false),
    };
    matches!(from, [] | ['a'..='h' | '1'..='8']) && (matches!(rank, 'S' | 'B' | 'I') || (matches!(rank, 'l' | 'i') && (numbered || capture)))
}

/// A word without its opening bracket or quote and its move number (`50.&xe5`).
fn after_number(word: &[char]) -> &[char] {
    let opened = word.iter().position(|c| !"([{\"'«“‘".contains(*c)).unwrap_or(word.len());
    let word = word.get(opened..).unwrap_or_default();
    let digits = word.iter().position(|c| !c.is_ascii_digit()).unwrap_or(word.len());
    let dots = word.iter().skip(digits).take_while(|c| matches!(c, '.' | '…')).count();
    word.get(digits.saturating_add(dots)..).unwrap_or_default()
}

/// Whether characters start with a square, perhaps after a capture, an OCR'd `1` among its ranks.
fn starts_with_square(rest: &[char]) -> bool {
    matches!(rest, ['x' | ':', 'a'..='h', '1'..='8' | 'l' | 'I' | '|', ..] | ['a'..='h', '1'..='8' | 'l' | 'I' | '|', ..])
}

fn ratio(part: usize, whole: usize) -> f32 {
    if whole == 0 { 0.0 } else { (part as f32 / whole as f32).clamp(0.0, 1.0) }
}

/// The verdict for a page with these counts.
pub(crate) fn verdict(stats: &GlyphStats) -> TextQuality {
    if stats.visible == 0 {
        return TextQuality::Missing;
    }
    let bad = stats.replacement.saturating_add(stats.dead);
    let bad_ratio = ratio(bad, stats.judged);
    if bad_ratio > MAX_BAD_RATIO {
        let reason = if stats.wide_bad.saturating_mul(2) >= bad {
            PoorReason::Type0WithoutUnicode { ratio: ratio(stats.wide_bad, stats.judged) }
        } else if stats.replacement >= stats.dead {
            PoorReason::ReplacementChars { ratio: ratio(stats.replacement, stats.judged) }
        } else {
            PoorReason::DeadMap { ratio: ratio(stats.dead, stats.judged) }
        };
        return TextQuality::Poor { reason };
    }
    if stats.unresolved >= MIN_UNRESOLVED {
        return TextQuality::Poor { reason: PoorReason::UnresolvedChessCodes { glyphs: stats.unresolved } };
    }
    let words = if stats.garbled >= MIN_SIGNS { stats.garbled.saturating_add(stats.h_rooks) } else { stats.garbled };
    let words = words.saturating_add(stats.ocr_ranks);
    if words >= MIN_GARBLED || stats.ocr_ranks >= MIN_OCR_RANKS {
        return TextQuality::Poor { reason: PoorReason::GarbledPieces { words } };
    }
    TextQuality::Good
}

/// The share of the judged glyphs drawn invisibly.
pub(crate) fn hidden_ratio(stats: &GlyphStats) -> f32 {
    ratio(stats.invisible, stats.judged)
}

/// The verdict on a page that is a picture (images cover most of it), from the verdict on its
/// text layer alone and the share `hidden` of the layer's judged glyphs drawn invisibly. A layer
/// already poor or missing keeps its reason, as the checks before this one come first.
pub fn over_page_image(quality: &TextQuality, hidden: f32) -> TextQuality {
    match quality {
        TextQuality::Good if hidden > MAX_HIDDEN_RATIO => TextQuality::Poor { reason: PoorReason::HiddenOcrLayer { ratio: hidden } },
        other => other.clone(),
    }
}
