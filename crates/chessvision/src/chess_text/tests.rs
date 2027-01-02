//! Synthetic text layers: glyphs built directly, as `render` would hand them over.

use std::sync::Arc;

use pdfcraft_chess::placement::PieceKind;
use pdfcraft_chess::san::{Lang, San};
use pdfcraft_render::text::{PageText, TextGlyph};

use super::*;
use crate::coords::{PageGeometry, PageRect, Rotation};

/// Advance of one glyph, in points.
const W: f32 = 5.0;
/// Line pitch, in points.
const LINE: f32 = 12.0;
/// The body font of the synthetic pages.
const BODY: &str = "Times-Roman";

/// Builds a laid-out page glyph by glyph: lines, word gaps and fonts are explicit, so the tests
/// do not depend on the layout heuristics.
#[derive(Default)]
struct Page {
    text: PageText,
    x: f32,
    line: u32,
    space: bool,
}

impl Page {
    fn new() -> Self {
        Self::default()
    }

    /// One glyph with its own text, font and code.
    fn glyph(mut self, text: &str, font: &str, code: Option<u32>) -> Self {
        let y = self.line as f32 * LINE;
        let rect = [self.x, y, self.x + W, y + 10.0];
        let quad = [[rect[0], rect[3]], [rect[2], rect[3]], [rect[2], rect[1]], [rect[0], rect[1]]];
        let font: Option<Arc<str>> = Some(Arc::from(font));
        self.text.glyphs.push(TextGlyph::new(text, rect, quad, [1.0, 0.0]).with_source(font, code));
        self.text.line_of.push(self.line);
        self.text.space_before.push(std::mem::take(&mut self.space));
        self.x += W;
        self
    }

    /// Text in `font`, one glyph per character, each with its character as code. A space is a
    /// word gap, not a glyph.
    fn text_in(mut self, s: &str, font: &str) -> Self {
        for c in s.chars() {
            if c == ' ' {
                self.space = true;
                self.x += W;
            } else {
                let code = u32::from(c);
                self = self.glyph(&c.to_string(), font, (code <= 0xFF).then_some(code));
            }
        }
        self
    }

    fn text(self, s: &str) -> Self {
        self.text_in(s, BODY)
    }

    /// A word gap tighter than a space (0.15 of a glyph's height): an old OCR's split inside a
    /// number.
    fn split(mut self) -> Self {
        self.space = true;
        self.x += 1.5;
        self
    }

    fn newline(mut self) -> Self {
        self.line += 1;
        self.x = 0.0;
        self.space = false;
        self
    }

    fn read(&self, hint: Option<Lang>) -> ChessPageText {
        from_page_text(&self.text, hint)
    }
}

fn runs(page: &ChessPageText) -> Vec<Vec<ChessRun>> {
    page.lines.iter().map(|l| l.spans.iter().map(|s| s.run.clone()).collect()).collect()
}

fn mv(english: &str, text: &str) -> ChessRun {
    ChessRun::Move { san: San::read(english, Lang::En).unwrap(), text: text.to_owned(), repaired: None }
}

fn white(number: u16) -> ChessRun {
    ChessRun::MoveNumber { number, black: false }
}

fn black(number: u16) -> ChessRun {
    ChessRun::MoveNumber { number, black: true }
}

fn text(s: &str) -> ChessRun {
    ChessRun::Text(s.to_owned())
}

/// The assumed figurine layout: SemFig, a catalogued figurine family, draws its knight under code
/// 0x4E (`N`), as the catalogue's figurine layout says. The test's `ToUnicode` map is broken and
/// extracts that glyph as the two characters `l0`. The code, not the text, says what it is.
#[test]
fn figurine_font_code_reads_as_a_knight() {
    let page = Page::new().text("2.").glyph("l0", "SemFig", Some(0x4E)).text("xd4");
    let read = page.read(None);
    assert_eq!(runs(&read), vec![vec![white(2), mv("Nxd4", "♘xd4")]]);
    assert_eq!(read.quality, TextQuality::Good);
    // The move's box starts at the figurine glyph, the third glyph of the line.
    let span = read.lines[0].spans.get(1).unwrap();
    assert_eq!(span.rect, ViewRect::new(2.0 * W, 0.0, 6.0 * W, 10.0));
}

/// The weight of each run: a move set in a bold font is bold, a figurine in a regular figurine
/// font inside it does not change that, and a move in the body font is not.
#[test]
fn moves_in_a_bold_font_are_bold() {
    let read = Page::new()
        .text_in("17.Qf3", "ABCDEF+Times-Bold")
        .text(" ")
        .glyph("N", "SemFig", Some(0x4E))
        .text_in("e6", "Times-Bold")
        .text(" Not 17...h5 18.Nd5")
        .read(None);
    let weights: Vec<(ChessRun, bool)> = read.lines[0].spans.iter().map(|s| (s.run.clone(), s.bold)).collect();
    assert_eq!(
        weights,
        vec![
            (white(17), true),
            (mv("Qf3", "Qf3"), true),
            (mv("Ne6", "♘e6"), true),
            (text("Not"), false),
            (black(17), false),
            (mv("h5", "h5"), false),
            (white(18), false),
            (mv("Nd5", "Nd5"), false),
        ]
    );
}

/// The same codes in a figurine font, in a sentence: no notation follows, so they stay letters.
#[test]
fn figurine_font_prose_stays_text() {
    let read = Page::new().text_in("Black's threat", "SemFig").read(None);
    assert_eq!(runs(&read), vec![vec![text("Black's threat")]]);
    // A lone figurine-font letter is a piece.
    let read = Page::new().text("the ").text_in("B", "SemFig").text(" pair").read(None);
    assert_eq!(runs(&read), vec![vec![text("the"), ChessRun::Figurine(PieceKind::Bishop), text("pair")]]);
}

/// A figurine font with its symbol cmap: the codes come in the Windows symbol range.
#[test]
fn figurine_codes_in_the_symbol_range_are_folded() {
    let page = Page::new().glyph("\u{F051}", "FigurineCB-Time", Some(0xF051)).text("h5+");
    assert_eq!(runs(&page.read(None)), vec![vec![mv("Qh5+", "♕h5+")]]);
    // With a dead map only the code is left, still in the symbol range.
    let page = Page::new().glyph("", "FigurineCB-Time", Some(0xF04E)).text("f3");
    assert_eq!(runs(&page.read(None)), vec![vec![mv("Nf3", "♘f3")]]);
}

/// A subset figurine font renumbers its glyphs (Dvoretsky's SemFig draws `K` under code 46, `.`):
/// the code names no piece, so the extracted letter decides, and the page stays Good instead of
/// being handed to OCR.
#[test]
fn subset_figurine_code_falls_back_to_the_text() {
    let read = Page::new().text("1.").glyph("K", "SemFigBold", Some(46)).text("g8!! ").glyph("K", "SemFigNormal", Some(46)).text("xf5").read(None);
    assert_eq!(runs(&read), vec![vec![white(1), mv("Kg8", "♔g8"), ChessRun::Nag(3), mv("Kxf5", "♔xf5")]]);
    assert_eq!(read.quality, TextQuality::Good);
}

/// Move numbers with no full stop, as some books print them (`19 Rxd5`, Black's `15 … Rxb6`); a
/// number in prose is not one.
#[test]
fn bare_move_numbers_before_moves() {
    let read = Page::new().text("15 … Rxb6 16 Nd5 Nxd5").read(Some(Lang::En));
    assert_eq!(runs(&read), vec![vec![black(15), mv("Rxb6", "Rxb6"), white(16), mv("Nd5", "Nd5"), mv("Nxd5", "Nxd5")]]);
    // After an opening quote.
    let read = Page::new().text("line: “57 Rh7 c6").read(Some(Lang::En));
    assert_eq!(runs(&read), vec![vec![text("line: “"), white(57), mv("Rh7", "Rh7"), mv("c6", "c6")]]);
    let read = Page::new().text("in 1968 he won 20 games").read(Some(Lang::En));
    assert_eq!(runs(&read), vec![vec![text("in 1968 he won 20 games")]]);
    // A number after a move, before prose, is not one either.
    let read = Page::new().text("he played Nf3 2 times").read(Some(Lang::En));
    assert_eq!(runs(&read), vec![vec![text("he played"), mv("Nf3", "Nf3"), text("2 times")]]);
}

/// An earlier OCR program's layer over a scanned book, its figurines read as stray symbols:
/// the layer is poor, so chess OCR reads the page again. Ordinary prose and moves are not.
#[test]
fn stray_symbols_for_pieces_make_the_layer_poor() {
    let read = Page::new().text("49...f6 50.&xe5 ®f7 51.^d5 §fl and the extra material decides.").read(Some(Lang::En));
    assert_eq!(read.quality, TextQuality::Poor { reason: PoorReason::GarbledPieces { words: 4 } });
    // Two are not enough, and moves, quotes, ellipses and brackets are not stray symbols.
    let read = Page::new().text("50.&xe5 ®f7 then 51.Nd5 …e5 (e4) “Qf3” –e5 ×d5 +f7 and 52.Kxd5 – a draw.").read(Some(Lang::En));
    assert_eq!(read.quality, TextQuality::Good);
}

/// A figurine read as a few signs is lost too, and beside two of them so is a rook read as `H`.
/// In a Hungarian book `H` is the knight, and evaluation signs stand before no square.
#[test]
fn a_few_signs_for_a_piece_make_the_layer_poor() {
    let poor = |text: &str| matches!(Page::new().text(text).read(Some(Lang::En)).quality, TextQuality::Poor { .. });
    assert!(poor("25.4>xe5 then £}f3-g5 and 26.<£>c5 wins"));
    assert!(poor("39...Hd8 40.4>g6 Hfc8 41.<4>f5 wins"));
    assert!(!poor("25.4>xe5 then £}f3-g5 wins"));
    assert!(!poor("39...Hd8 40.4>g6 Hfc8 41.Hxf5 wins"));
    assert!(!poor("1.e4 e5 2.Hf3 Hc6 3.Hc3 Hf6 4.d4"));
    assert!(!poor("25.4>xe5 then £}f3-g5, Halifax and Hamburg"));
    assert!(!poor("10.Nd5 (±) 11.e4 a4-a5 12.(e4) 13.-e5 14.1-0 15.+f7"));
}

/// An OCR reads the sign of a capture as a capital letter where the font's has its height.
#[test]
fn a_capital_x_before_a_square_is_a_capture() {
    let read = Page::new().text("25.NXf7 KXf7 26.eXd5 RaXd8 XXb2 XIV Xa3").read(Some(Lang::En));
    let sans: Vec<String> =
        read.lines[0].spans.iter().filter_map(|s| if let ChessRun::Move { san, .. } = &s.run { Some(san.to_english()) } else { None }).collect();
    assert_eq!(sans, ["Nxf7", "Kxf7", "exd5", "Raxd8"]);
}

/// A letter where the rank goes is an OCR's: two such moves, and the page is read again. Words
/// (`Nel`, `Bel`), names and the moves of a book's own program are not.
#[test]
fn letters_for_ranks_make_the_layer_poor() {
    let poor = |text: &str| matches!(Page::new().text(text).read(Some(Lang::En)).quality, TextQuality::Poor { .. });
    assert!(poor("24.Kfl Qe5 and then KfS wins"));
    assert!(poor("32...RfB (33.Rael) wins"));
    assert!(poor("18.Nxfi Rbxel+ wins"));
    assert!(poor("18.Nx\u{FB01} ReI wins"));
    assert!(!poor("24.Kfl Qe5 25.Kg2 wins"));
    assert!(!poor("Nel 1990 Bel e Kal, Rbel; 24.Kf1 Qe8 25.Rael"));
    assert!(!poor("24.Kf1 Qe8 25.Rae1 Nxf1 B, S and Bell"));
}

/// Books (and OCR, which reads it as a cross) print check as `†` and mate as `‡`.
#[test]
fn a_dagger_after_a_move_is_check() {
    let read = Page::new().text("47...f6✝!! 48.Kxf6 Qa1† 49.Qh7‡").read(Some(Lang::En));
    let sans: Vec<String> =
        read.lines[0].spans.iter().filter_map(|s| if let ChessRun::Move { san, .. } = &s.run { Some(san.to_english()) } else { None }).collect();
    assert_eq!(sans, ["f6+", "Kxf6", "Qa1+", "Qh7#"]);
    // In prose it stays a dagger.
    let read = Page::new().text("Rubinstein † 1961").read(Some(Lang::En));
    assert_eq!(runs(&read), vec![vec![text("Rubinstein † 1961")]]);
}

/// OCR cuts moves with spaces: `♖ e 1`, `♖ h1`, `f1 =♕`. They are put back together; a
/// figurine in prose is not joined to the next word.
#[test]
fn moves_cut_by_spaces_are_joined() {
    let read = Page::new().text("45.Nh5 ♖ e 1 46.Kf5 ♖ h1 47.h8=♕ f1 =♕ and the ♗ pair").read(Some(Lang::En));
    let sans: Vec<String> =
        read.lines[0].spans.iter().filter_map(|s| if let ChessRun::Move { san, .. } = &s.run { Some(san.to_english()) } else { None }).collect();
    assert_eq!(sans, ["Nh5", "Re1", "Kf5", "Rh1", "h8=Q", "f1=Q"]);
    assert!(read.lines[0].spans.iter().any(|s| s.run == ChessRun::Figurine(PieceKind::Bishop)));
}

/// A scan's speck, or a book set from an old OCR, puts a full stop or comma inside a square:
/// `bxc.3`, `♕ xc.3`, `♔b,6`. It is dropped when the word then reads as a move; prose and
/// abbreviations (`e.g.`, `a.m.`), numbers (`1.e4`) and a bare square in a reference
/// (`Appendix b.6`, `see c.4`) keep theirs.
#[test]
fn a_stray_mark_inside_a_square_is_dropped() {
    let read = Page::new().text("20 bxc.3 ♕ xc.3 21.♔b,6 e.g. a.m. 1.e4 Appendix b.6 see c.4").read(Some(Lang::En));
    let sans: Vec<String> =
        read.lines[0].spans.iter().filter_map(|s| if let ChessRun::Move { san, .. } = &s.run { Some(san.to_english()) } else { None }).collect();
    assert_eq!(sans, ["bxc3", "Qxc3", "Kb6", "e4"]);
    assert!(read.lines[0].spans.iter().any(|s| s.run == ChessRun::Text("e.g. a.m.".into())), "{:?}", read.lines[0].spans);
}

/// An old OCR layer (Chess Tactics 4) splits a move's number at a space: `2 1 .fxe6` for
/// 21.fxe6, `1 8.Nf6+` for 18.Nf6+, `3 1 ...Kf6` for 31...Kf6. The digits join when together they
/// read as a numbered move and stand closer than words do; `Game 1 8.Nf3`, with a space between,
/// keeps its game number apart.
#[test]
fn a_move_number_split_by_ocr_is_joined() {
    let read = Page::new()
        .text("after 2")
        .split()
        .text("1 .fxe6 Rxf6 1")
        .split()
        .text("8.Nf6+ and 3")
        .split()
        .text("1 ...Kf6 Game 1 8.Nf3")
        .read(Some(Lang::En));
    let numbers: Vec<(u16, bool)> = read.lines[0]
        .spans
        .iter()
        .filter_map(|s| if let ChessRun::MoveNumber { number, black } = s.run { Some((number, black)) } else { None })
        .collect();
    assert_eq!(numbers, [(21, false), (18, false), (31, true), (8, false)], "{:?}", read.lines[0].spans);
}

/// The moves of a page's first line, as read.
fn moves_of(read: &ChessPageText) -> Vec<String> {
    read.lines[0].spans.iter().filter_map(|s| if let ChessRun::Move { text, .. } = &s.run { Some(text.clone()) } else { None }).collect()
}

/// The move numbers of a page's first line, and whether each is Black's.
fn numbers_of(read: &ChessPageText) -> Vec<(u16, bool)> {
    read.lines[0].spans.iter().filter_map(|s| if let ChessRun::MoveNumber { number, black } = s.run { Some((number, black)) } else { None }).collect()
}

#[test]
fn an_old_ocr_layers_letters_for_digits_are_read_again() {
    let read = Page::new().text("27.Rg5 Kh7 2S.Kh2 dxcS 29.Rfl Qxel 17.Rdel e8=Q 3").split().text("1 .Kbl").read(Some(Lang::En));
    assert_eq!(moves_of(&read), ["Rg5", "Kh7", "Kh2", "dxc5", "Rf1", "Qxe1", "Rde1", "e8=Q", "Kb1"], "{:?}", read.lines[0].spans);
    // `2S` between 27 and 29 can only be 28; a pawn's `S` is a 5, for it reaches the 8th rank
    // only promoting.
    let numbers: Vec<u16> = numbers_of(&read).into_iter().map(|(n, _)| n).collect();
    assert_eq!(numbers, [27, 28, 29, 17, 31]);
    let read = Page::new().text("24.Qg6 Kh8 2S.Rae1 Re8 26.Rxe8").read(Some(Lang::En));
    assert_eq!(numbers_of(&read), [(24, false), (25, false), (26, false)], "{:?}", read.lines[0].spans);
    // A number with no other beside it could have either digit.
    let read = Page::new().text("2S.Qg4").read(Some(Lang::En));
    assert!(moves_of(&read).is_empty(), "{:?}", read.lines[0].spans);
    // So could a piece's `S`: the move keeps it, for the position to settle.
    let read = Page::new().text("RbS Nxd4 26.NxdS+").read(Some(Lang::En));
    assert_eq!(runs(&read).concat(), vec![mv("Rb5", "RbS"), mv("Nxd4", "Nxd4"), white(26), mv("Nxd5+", "NxdS+")]);
    let read = Page::new().text("the BbSc and KS NSA or eS").read(Some(Lang::En));
    assert!(moves_of(&read).is_empty(), "{:?}", read.lines[0].spans);
    // An `l` with nothing else saying the word is notation stays a letter: German `Tal`, `Dahl`.
    let read = Page::new().text("im Tal Dahl Del").read(Some(Lang::De));
    assert!(moves_of(&read).is_empty(), "{:?}", read.lines[0].spans);
    // An `S` after a capital is an abbreviation's (`BS`, `HS`), not a rank.
    let read = Page::new().text("a BS and HS").read(Some(Lang::En));
    assert!(moves_of(&read).is_empty(), "{:?}", read.lines[0].spans);
}

/// Plan A9-L5 (A2-10): a misreading read again is said, on the move, with what was printed
/// (`6.Rel` is the move `Re1`, printed `Rel`); a move number read again is said on the move after
/// it, and a word only joined from pieces (`♖ e1`) or printed right is no repair.
#[test]
fn a_misreading_read_again_is_said_on_its_move() {
    let repairs = |read: &ChessPageText| -> Vec<Option<(String, String)>> {
        read.lines[0].spans.iter().filter_map(|s| if let ChessRun::Move { repaired, .. } = &s.run { Some(repaired.clone()) } else { None }).collect()
    };
    let pair = |a: &str, b: &str| Some((a.to_owned(), b.to_owned()));
    let read = Page::new().text("6.Rel Kh7 7.Rg1 Kg8").read(Some(Lang::En));
    assert_eq!(moves_of(&read), ["Re1", "Kh7", "Rg1", "Kg8"], "{:?}", read.lines[0].spans);
    assert_eq!(repairs(&read), [pair("Rel", "Re1"), None, None, None]);
    let read = Page::new().text("27.Rg5 Kh7 2S.Kh2").read(Some(Lang::En));
    assert_eq!(repairs(&read), [None, None, pair("2S.Kh2", "28.Kh2")], "{:?}", read.lines[0].spans);
    let read = Page::new().text("24.Qg6 Kh8 2S. Rae1").read(Some(Lang::En));
    assert_eq!(repairs(&read), [None, None, pair("2S.", "25.")], "{:?}", read.lines[0].spans);
    let read = Page::new().text("12.Kh7 ♖ e1").read(Some(Lang::En));
    assert_eq!(repairs(&read), [None, None], "{:?}", read.lines[0].spans);
}

#[test]
fn a_move_an_old_ocr_split_or_misread_where_no_word_ends_is_read() {
    let read = Page::new().text("21 .Rd7 Rxc l 22.Qxe l+ RcI 26.RedI 28.Rlxd2").read(Some(Lang::En));
    assert_eq!(moves_of(&read), ["Rd7", "Rxc1", "Qxe1+", "Rc1", "Red1", "R1xd2"], "{:?}", read.lines[0].spans);
    assert_eq!(numbers_of(&read), [(21, false), (22, false), (26, false), (28, false)]);
    let read = Page::new().text("30.Bxh7 Rge8 3 1 .Qxe8").read(Some(Lang::En));
    assert_eq!(numbers_of(&read), [(30, false), (31, false)], "{:?}", read.lines[0].spans);
    // At the line's start the 3 may be an exercise's: neither is guessed.
    let read = Page::new().text("3 1 .Qxe8 Rxe8").read(Some(Lang::En));
    assert_eq!((moves_of(&read), numbers_of(&read)), (vec!["Rxe8".to_owned()], vec![]), "{:?}", read.lines[0].spans);
    for prose in ["in 2021 .Then came", "chapter 4 .5 of", "a l and I", "el Ixth Ilxi", "Mancha ReaI 2000", "game 12 .and so"] {
        let read = Page::new().text(prose).read(Some(Lang::En));
        assert!(moves_of(&read).is_empty(), "{prose}: {:?}", read.lines[0].spans);
    }
}

#[test]
fn blacks_move_split_from_its_number_by_an_old_ocr_is_joined() {
    let read = Page::new().text("24. ..b xc5 25 ...c xb4 31.. .R g2 36. ..Q xb3 32 ••.R b8 1").split().text("7 ...d xe5").read(Some(Lang::En));
    assert_eq!(moves_of(&read), ["bxc5", "cxb4", "Rg2", "Qxb3", "Rb8", "dxe5"], "{:?}", read.lines[0].spans);
    assert_eq!(numbers_of(&read), [(24, true), (25, true), (31, true), (36, true), (32, true), (17, true)]);
    // A square with an `S` set apart from its piece, on either rank: the position settles it.
    let read = Page::new().text("32 ••.R bS").read(Some(Lang::En));
    assert_eq!((moves_of(&read), numbers_of(&read)), (vec!["RbS".to_owned()], vec![(32, true)]));
    assert!(matches!(&read.lines[0].spans[1].run, ChessRun::Move { text, .. } if text == "RbS"), "{:?}", read.lines[0].spans);
    // A number with no full stop before a whole move is as often a number that lost a digit.
    let read = Page::new().text("1 ...Nef6").read(Some(Lang::En));
    assert!(moves_of(&read).is_empty(), "{:?}", read.lines[0].spans);
    // A bullet that starts a list item stays one.
    let read = Page::new().text("• Rb8 wins").read(Some(Lang::En));
    assert_eq!(read.lines[0].spans.first().map(|s| s.run.clone()), Some(ChessRun::Text("•".into())), "{:?}", read.lines[0].spans);
}

/// Scans of the 1990s-2020s with an OCR layer (Chess Tactics 4) set the piece apart from its square,
/// cut the ellipsis at its dots and print an `l` for a 1 in numbers and squares.
#[test]
fn a_piece_apart_from_its_square_and_a_cut_ellipsis_are_blacks_move() {
    let read = Page::new().text("28...K h8 (23 ...R f8 27 . . .Q a5 21 ...Ba6 30.Rd1 3 1 . ..B xg2+").read(Some(Lang::En));
    assert_eq!(moves_of(&read), ["Kh8", "Rf8", "Qa5", "Ba6", "Rd1", "Bxg2+"], "{:?}", read.lines[0].spans);
    assert_eq!(numbers_of(&read), [(28, true), (23, true), (27, true), (21, true), (30, false), (31, true)]);
    let read = Page::new().text("33.. .Rg2 34 . ..Kf8").read(Some(Lang::En));
    assert_eq!((moves_of(&read), numbers_of(&read)), (vec!["Rg2".to_owned(), "Kf8".to_owned()], vec![(33, true), (34, true)]));
    // At the line's start the 3 may be an exercise's.
    let read = Page::new().text("3 1 . ..B xg2+").read(Some(Lang::En));
    assert!(!numbers_of(&read).contains(&(31, true)), "{:?}", read.lines[0].spans);
    for prose in ["1 ...Nef6", "in 27 ... a5 holds", "27 . . . and a5", "28...K and h8", "2021 ...R f8"] {
        let read = Page::new().text(prose).read(Some(Lang::En));
        assert!(numbers_of(&read).iter().all(|n| ![(11, true), (21, true)].contains(n)), "{prose}: {:?}", read.lines[0].spans);
        assert!(moves_of(&read).iter().all(|m| m == "a5"), "{prose}: {:?}", read.lines[0].spans);
    }
}

#[test]
fn an_l_for_a_1_is_read_in_numbers_and_in_squares_no_word_ends_in() {
    let read = Page::new().text("l6.Qxf5 l7. ..K f8 l").split().text("8.Nc7 (l4 ...N e6 30.Kh2 3 l .dxc4 27.Qc l").read(Some(Lang::En));
    assert_eq!(moves_of(&read), ["Qxf5", "Kf8", "Nc7", "Ne6", "Kh2", "dxc4", "Qc1"], "{:?}", read.lines[0].spans);
    assert_eq!(numbers_of(&read), [(16, false), (17, true), (18, false), (14, true), (30, false), (31, false), (27, false)]);
    let read = Page::new().text("Rdl Nfl+! Rel+ (Qel Rgl#. 36.Rlf3").read(Some(Lang::En));
    assert_eq!(moves_of(&read), ["Rd1", "Nf1+", "Re1+", "Qe1", "Rg1#", "R1f3"], "{:?}", read.lines[0].spans);
    for prose in ["Ral Bel Nel Kal Kgl. Bibliothek", "l and I am", "l 8 pieces", "all. In", "Il. 7", "at l 8.5 cm", "fl Rlf"] {
        let read = Page::new().text(prose).read(Some(Lang::En));
        assert!(
            moves_of(&read).is_empty() && runs(&read).concat().iter().all(|r| !matches!(r, ChessRun::Text(t) if t.contains('1'))),
            "{prose}: {:?}",
            read.lines[0].spans
        );
    }
}

#[test]
fn a_number_misread_alone_on_its_line_is_read_from_the_lines_around_it() {
    let numbers = |read: &ChessPageText, line: usize| -> Vec<u16> {
        read.lines[line].spans.iter().filter_map(|s| if let ChessRun::MoveNumber { number, .. } = s.run { Some(number) } else { None }).collect()
    };
    let read = Page::new().text("17.Nd5+ exd5 18.Nc7").newline().text("no number here").newline().text("1S.Bxd5 NfdS").read(Some(Lang::En));
    assert_eq!(numbers(&read, 2), [18], "{:?}", read.lines[2].spans);
    let read = Page::new().text("1S.Bxd5 Nfd8").newline().text("After 15...Bb7 16.Nc7").read(Some(Lang::En));
    assert_eq!(numbers(&read, 0), [15], "{:?}", read.lines[0].spans);
    // Neither digit is beside 30, both are beside 16 and 17, and lines further than three say nothing.
    let far = Page::new().text("1S.Bxd5").newline().text("a").newline().text("b").newline().text("c").newline().text("15.Nc7");
    for page in [Page::new().text("1S.Bxd5").newline().text("30.Nc7"), Page::new().text("1S.Bxd5").newline().text("16.Nc7 17.Nd5"), far] {
        let read = page.read(Some(Lang::En));
        assert_eq!(numbers(&read, 0), Vec::<u16>::new(), "{:?}", read.lines[0].spans);
    }
}

#[test]
fn signs_a_scan_misread_are_read_again() {
    // (printed, the moves read)
    let cases: [(&str, &[&str]); 23] = [
        ("2.♕e5m ♔xe5m; 3.♖h8m", &["Qe5#", "Kxe5#", "Rh8#"]),
        ("8.0 00 ♘xe4 9.0 00! ♘f6", &["0-0-0", "Nxe4", "0-0-0", "Nf6"]),
        ("13...0 14.♘f3 ♗d6", &["0-0", "Nf3", "Bd6"]),
        ("1(9 ♘f4 ♕f6 2(). ♘c3", &["Nf4", "Qf6", "Nc3"]),
        ("29*..♖xe4 15.l.♘cxe5 21..I♕e7 6..l♘f6", &["Rxe4", "Ncxe5", "Qe7", "Nf6"]),
        ("9.()-() 10...()—O 15.0.o 10...040 11.O-()-0!", &["0-0", "0-0", "0-0", "0-0", "0-0-0"]),
        ("♗.xf3 ♗+,b2 16.♗-h5 ♕f-3 (♗.Xb4", &["Bxf3", "Bb2", "Bh5", "Qf3", "Bxb4"]),
        ("♗Kg3 8♘ye5 ♖aKd8 ♖ad8", &["Bxg3", "Nxe5", "Raxd8", "Rad8"]),
        ("17...♘a4P ♗xf7+!P 9...exd4P! 14...♗d7!2 bxc3P", &["Na4", "Bxf7+", "exd4", "Bd7", "bxc3"]),
        ("8.0 0 f6", &["0-0", "f6"]),
        ("12.0 0 0! ♗d6", &["0-0-0", "Bd6"]),
        ("15♖. d1 ♕c7 16.♖ e 1", &["Rd1", "Qc7", "Re1"]),
        ("(11...0 0) 12.♖e1", &["0-0", "Re1"]),
        ("2♘)f3 .♗c5 \".♗xb4 ♗▼h3 27♗g7- .♗.xc5 ♘, xd4 ♖.. e8", &["Nf3", "Bc5", "Bxb4", "Bh3", "Bg7", "Bxc5", "Nxd4", "Re8"]),
        ("♕d 1+ ♖e 1 Qe 1+ Rb l+ 9 f.xe5 f-xg.5", &["Qd1+", "Re1", "Qe1+", "Rb1+", "fxe5", "fxg5"]),
        ("usually ♕d 1 -d2 or ♖g1-g6- ♖xf6", &["Rxf6"]),
        // A `+` cut short.
        ("26...♔f8 27 ♗g7-", &["Kf8", "Bg7"]),
        ("♕h5- g6 12.♘xg6", &["Qh5", "g6", "Nxg6"]),
        // A piece's route, whole or broken at the line's end.
        ("opens the way for ♘b3-♘c5, too", &[]),
        ("White has just played 16.♖f3-", &[]),
        ("25.♖♖e7 ♗A..xb4 17...♗e)6 17 exff7+ ♘ffxe5", &["Re7", "Bxb4", "Be6", "exf7+", "Nfxe5"]),
        ("30...KfB 31.Na7 NbB", &["Kf8", "Na7"]),
        ("27.RXel KXhl 12.e4 ♗f8-g7", &["Rxe1", "Kxh1", "e4", "Bf8-g7"]),
    ];
    for (printed, want) in cases {
        let read = Page::new().text(printed).read(Some(Lang::En));
        let letters = |m: String| -> String {
            m.chars().map(|c| pdfcraft_chess::san::figurine_piece(c).map_or(c.to_string(), |k| Lang::En.letter(k).to_owned())).collect()
        };
        let moves: Vec<String> = moves_of(&read).into_iter().map(letters).collect();
        assert_eq!(moves, want, "{printed}: {:?}", read.lines[0].spans);
    }
    // Black's castling with no hyphen and no number: only where a move stands.
    for (printed, want) in [
        ("8.♘xd4 00 9.♗xc6 bxc6", &["♘xd4", "0-0", "♗xc6", "bxc6"][..]),
        ("00 14.f4 dxc4", &["0-0", "f4", "dxc4"]),
        ("14.♔b1 00 0 Dr. Perlis", &["♔b1", "0-0-0"]),
        ("8.♘f3 00! Depois", &["♘f3", "0-0"]),
        ("♕c2 00 resulta", &["♕c2"]),
        ("at 00 14.f4", &["f4"]),
        ("2.♘xd4 00 3.f4", &["♘xd4", "f4"]),
    ] {
        let read = Page::new().text(printed).read(Some(Lang::En));
        assert_eq!(moves_of(&read), want, "{printed}: {:?}", read.lines[0].spans);
    }
    // Alone on a line, between lines of numbered moves; two zeros in a line of prose stay text.
    let between = |line: &str, next: &str| {
        let read = Page::new().text("7.♕c4 ♗d7 8.♘f3").newline().text(line).newline().text(next).read(Some(Lang::En));
        read.lines[1].spans.iter().any(|s| matches!(&s.run, ChessRun::Move { text, .. } if text == "0-0"))
    };
    assert!(between("00", "9.♖e1 ♖e8"));
    assert!(!between("at 00 hours", "9.♖e1 ♖e8"));
    let read = Page::new().text("1(9 ♘f4 ♕f6 2(). ♘c3 1(9 pages").read(Some(Lang::En));
    assert_eq!(numbers_of(&read), [(19, false), (20, false)]);
    // Zugzwang, as ISChess draws it; a queen's letter after a pawn's last square is a promotion.
    let read = Page::new().text("1.♕a5D ♗d7").read(Some(Lang::En));
    assert_eq!(moves_of(&read), ["♕a5", "♗d7"]);
    assert!(runs(&read).concat().contains(&ChessRun::Nag(23)), "{:?}", read.lines[0].spans);
    let read = Page::new().text("29*..♖xe4 ♗xf7+!P").read(Some(Lang::En));
    assert_eq!(numbers_of(&read), [(29, true)]);
    assert!(runs(&read).concat().contains(&ChessRun::Nag(5)), "{:?}", read.lines[0].spans);
}

#[test]
fn a_word_that_lost_a_space_is_cut_where_it_was() {
    // (printed, the moves read, their numbers)
    type Case = (&'static str, &'static [&'static str], &'static [(u16, bool)]);
    let cases: [Case; 8] = [
        ("8.0 0 f6As pretas", &["0-0", "f6"], &[(8, false)]),
        ("♕g5+O rei 12.bxc3Black", &["♕g5+", "bxc3"], &[(12, false)]),
        ("1.♕a6!!♕c5A única maneira", &["♕a6", "♕c5"], &[(1, false)]),
        ("10.♗xg7♖g8 11.♘xd7♕xd7", &["♗xg7", "♖g8", "♘xd7", "♕xd7"], &[(10, false), (11, false)]),
        ("after18...♘b4P Black", &["♘b4"], &[(18, true)]),
        ("trouble.16.♖fe1 (not16...cxd5", &["♖fe1", "cxd5"], &[(16, false), (16, true)]),
        ("If25 ...♖xe6, then", &["♖xe6"], &[(25, true)]),
        ("isso;10...♖f2+", &["♖f2+"], &[(10, true)]),
    ];
    for (printed, moves, numbers) in cases {
        let read = Page::new().text(printed).read(Some(Lang::En));
        assert_eq!(moves_of(&read), moves, "{printed}: {:?}", read.lines[0].spans);
        assert_eq!(numbers_of(&read), numbers, "{printed}");
    }
    for prose in [
        "Table12.5 shows",
        "If25 men",
        "C1.e4",
        "mp3.a",
        "www.site2.e4x",
        "covid19 ...",
        "site2♘e4",
        "covid19♘b4",
        "the ♗♘ pair",
        "b4Pawn",
        "A4Sheet",
    ] {
        let read = Page::new().text(prose).read(Some(Lang::En));
        assert!(moves_of(&read).is_empty(), "{prose}: {:?}", read.lines[0].spans);
    }
    // The boxes stay each part's own.
    let read = Page::new().text("1.♕a6♕c5").read(Some(Lang::En));
    assert_eq!(read.lines[0].spans.last().map(|s| s.rect), Some(ViewRect::new(5.0 * W, 0.0, 8.0 * W, 10.0)));
}

#[test]
fn signs_that_are_no_misread_notation_stay_text() {
    for prose in [
        "b4P",
        "0.0",
        "0.00 (0.0)",
        "()",
        "040",
        "1.0 0",
        "8.0 0.5",
        "8.0 02",
        "3.0 0",
        "the ♗. pair",
        "♗, king",
        "1.P",
        "15.l. Then",
        "4.0",
        "2.0.0",
        "version 12.0.0",
        "12...0 men",
        "12.0 14.5",
        "8.0 001",
        "the 5m line",
    ] {
        let read = Page::new().text(prose).read(Some(Lang::En));
        assert!(moves_of(&read).is_empty(), "{prose}: {:?}", read.lines[0].spans);
    }
    // Nor is its text changed.
    for prose in ["b4P", "1(9 pages", "2(). pages"] {
        let read = Page::new().text(prose).read(Some(Lang::En));
        assert_eq!(runs(&read), vec![vec![text(prose)]], "{prose}");
    }
}

#[test]
fn novelty_after_a_move_is_nag_146() {
    let read = Page::new().text("12.Nf4N").read(None);
    assert_eq!(runs(&read), vec![vec![white(12), mv("Nf4", "Nf4"), ChessRun::Nag(146)]]);
}

#[test]
fn publisher_superscript_three_is_nag_15() {
    let read = Page::new().text("Rad8³").read(None);
    assert_eq!(runs(&read), vec![vec![mv("Rad8", "Rad8"), ChessRun::Nag(15)]]);
    // The NAG's box is the superscript's glyph, the move's the four before it.
    let spans = &read.lines[0].spans;
    assert_eq!(spans[0].rect, ViewRect::new(0.0, 0.0, 4.0 * W, 10.0));
    assert_eq!(spans[1].rect, ViewRect::new(4.0 * W, 0.0, 5.0 * W, 10.0));
    // A three-character alias is one NAG over its three glyphs; `¹` glued to a move is a footnote.
    let read = Page::new().text("Nf3¹ +/=").read(None);
    assert_eq!(runs(&read), vec![vec![mv("Nf3", "Nf3"), text("¹"), ChessRun::Nag(14)]]);
    assert_eq!(read.lines[0].spans[2].rect, ViewRect::new(5.0 * W, 0.0, 8.0 * W, 10.0));
}

#[test]
fn informator_symbol_font_signs_are_mapped() {
    // `¢` in an Informator font is ⩲, White slightly better ($14).
    let page = Page::new().text("Nf3").text_in("¢", "Informator-Symbols");
    assert_eq!(runs(&page.read(None)), vec![vec![mv("Nf3", "Nf3"), ChessRun::Nag(14)]]);
}

#[test]
fn ischess_signs_and_coloured_pieces_are_read() {
    // ISChess draws its signs on letters: O is ±, Q is +-, a is !?.
    let page = Page::new().text("23.Rxe8").text_in("a", "ABCDEF+ISChess").text(" Kxe8 24.Qh5").text_in("O", "ISChess");
    assert_eq!(
        runs(&page.read(None)),
        vec![vec![white(23), mv("Rxe8", "Rxe8"), ChessRun::Nag(5), mv("Kxe8", "Kxe8"), white(24), mv("Qh5", "Qh5"), ChessRun::Nag(16)]]
    );
    let winning = Page::new().text("31.Rd7").text_in("Q", "ISChess");
    assert_eq!(runs(&winning.read(None)), vec![vec![white(31), mv("Rd7", "Rd7"), ChessRun::Nag(18)]]);
    // The pieces sit on A–L in White/Black pairs: C is a white knight, J a black queen.
    let pieces = Page::new().text("12.").text_in("C", "ISChess").text("f3 ").text_in("J", "ISChess").text("d6");
    assert_eq!(runs(&pieces.read(None)), vec![vec![white(12), mv("Nf3", "♘f3"), mv("Qd6", "♛d6")]]);
    // A symbol-cmap ISChess (codes at U+F0xx) reads the same.
    let symbol = Page::new().text("Nf3").text_in("\u{F04F}", "ISChess");
    assert_eq!(runs(&symbol.read(None)), vec![vec![mv("Nf3", "Nf3"), ChessRun::Nag(16)]]);
}

#[test]
fn ischess_draws_the_chesspad_signs() {
    // Checked against the font's drawings. The ring (`W`) is space, by the side that moved; the
    // ringed dot (`[`) zugzwang, of the side to move after it: Black after 8.Kf1 (plan A9-F5,
    // A1-07; it was White's $22).
    let page = Page::new().text("7.Nf3").text_in("W", "ISChess").text(" h6").text_in("W", "ISChess").text(" 8.Kf1").text_in("[", "ISChess");
    assert_eq!(
        runs(&page.read(None)),
        vec![vec![white(7), mv("Nf3", "Nf3"), ChessRun::Nag(26), mv("h6", "h6"), ChessRun::Nag(27), white(8), mv("Kf1", "Kf1"), ChessRun::Nag(23)]]
    );
    // The cross `k` is a weak point, and the capture before it stays a capture.
    let page = Page::new().text("19.Nxe5").text_in("k", "ISChess");
    assert_eq!(runs(&page.read(None)), vec![vec![white(19), mv("Nxe5", "Nxe5"), ChessRun::Nag(244)]]);
    // `!` draws `∞` over `=`: compensation by the side that moved, never "good move".
    let page = Page::new().text("9.Rd1").text_in("!", "ISChess").text(" Qxa2").text_in("!", "ISChess");
    assert_eq!(runs(&page.read(None)), vec![vec![white(9), mv("Rd1", "Rd1"), ChessRun::Nag(44), mv("Qxa2", "Qxa2"), ChessRun::Nag(45)]]);
    // The pawn signs, without (`w`, the partner of `v` with) and a bishop sign.
    for (letter, code) in [('p', 249), ('q', 250), ('r', 251), ('s', 252), ('v', 254), ('w', 255), ('m', 246), ('n', 247), ('o', 248)] {
        let page = Page::new().text("20.b4").text_in(&letter.to_string(), "ISChess");
        assert_eq!(runs(&page.read(None)), vec![vec![white(20), mv("b4", "b4"), ChessRun::Nag(code)]], "{letter}");
    }
}

#[test]
fn annotations_and_checks_split() {
    let read = Page::new().text("23.Rxe8+! Kxe8?? 24.Qh5+- ±").read(None);
    assert_eq!(
        runs(&read),
        vec![vec![
            white(23),
            mv("Rxe8+", "Rxe8+"),
            ChessRun::Nag(1),
            mv("Kxe8", "Kxe8"),
            ChessRun::Nag(4),
            white(24),
            mv("Qh5", "Qh5"),
            ChessRun::Nag(18),
            ChessRun::Nag(16),
        ]]
    );
}

#[test]
fn chesspad_and_space_signs_are_read_and_kept_apart() {
    // The space ring by the side that moved; ChessPad's signs, glued on or alone.
    let read = Page::new().text("14.Nf3○ c5○ 15.Rd1⇔ ⊞ ✕").read(None);
    assert_eq!(
        runs(&read),
        vec![vec![
            white(14),
            mv("Nf3", "Nf3"),
            ChessRun::Nag(26),
            mv("c5", "c5"),
            ChessRun::Nag(27),
            white(15),
            mv("Rd1", "Rd1"),
            ChessRun::Nag(239),
            ChessRun::Nag(241),
            ChessRun::Nag(244)
        ]]
    );
    // The bishop stand-ins, glued after a move: `□■` is one sign, not the only move.
    let read = Page::new().text("16.Bb2□■").read(None);
    assert_eq!(runs(&read), vec![vec![white(16), mv("Bb2", "Bb2"), ChessRun::Nag(247)]]);
    // `==` is one sign; `=` stays equality and a promotion stays the move's.
    let read = Page::new().text("17.e8=Q == 18.Kh2 =").read(None);
    assert_eq!(runs(&read), vec![vec![white(17), mv("e8=Q", "e8=Q"), ChessRun::Nag(144), white(18), mv("Kh2", "Kh2"), ChessRun::Nag(10)]]);
    // The capture sign is the move's; the weak point's cross is a sign.
    let read = Page::new().text("19.N×e5 ✕").read(None);
    assert_eq!(runs(&read), vec![vec![white(19), mv("Nxe5", "N×e5"), ChessRun::Nag(244)]]);
    // A file is not counterplay.
    let read = Page::new().text("20.Rc1⇄").read(None);
    assert_eq!(runs(&read), vec![vec![white(20), mv("Rc1", "Rc1"), ChessRun::Nag(132)]]);
}

#[test]
fn portuguese_letters_are_detected() {
    let read = Page::new().text("1.e4 e5 2.Cf3 Cc6").read(None);
    assert_eq!(read.lang.lang, Lang::Pt);
    assert!(read.lang.confidence > 0.0);
    assert_eq!(runs(&read), vec![vec![white(1), mv("e4", "e4"), mv("e5", "e5"), white(2), mv("Nf3", "Cf3"), mv("Nc6", "Cc6")]]);
}

#[test]
fn german_letters_are_detected() {
    let read = Page::new().text("1.e4 e5 2.Sf3 Sc6 3.Lb5").read(None);
    assert_eq!(read.lang.lang, Lang::De);
    assert_eq!(runs(&read)[0].get(4), Some(&mv("Nf3", "Sf3")));
    assert_eq!(runs(&read)[0].get(7), Some(&mv("Bb5", "Lb5")));
    // English letters stay English, and the bishop tells it from Romanian (`B` is not theirs).
    let read = Page::new().text("1.e4 e5 2.Nf3 Nc6 3.Bb5").read(None);
    assert_eq!(read.lang.lang, Lang::En);
}

#[test]
fn a_hint_wins_only_without_contrary_evidence() {
    // Two words are too few to overrule the document's language.
    let read = Page::new().text("2.Cf3 Cc6").read(Some(Lang::Es));
    assert_eq!(read.lang.lang, Lang::Es);
    // Many German moves overrule an English hint.
    let read = Page::new().text("1.Sf3 Sf6 2.Sc3 Sc6 3.Sd5").read(Some(Lang::En));
    assert_eq!(read.lang.lang, Lang::De);
}

#[test]
fn figurines_count_for_every_language() {
    let mut tally = LangTally::default();
    tally.merge(&Page::new().text("1.♘f3 ♞f6").read(None).lang_tally);
    tally.merge(&Page::new().text("2.Cc3 Cc6").read(None).lang_tally);
    assert_eq!(tally.candidates(), 4);
    assert_eq!(tally.guess(None).lang, Lang::Pt);
    assert_eq!(tally.guess(Some(Lang::Fr)).lang, Lang::Fr);
}

#[test]
fn black_move_numbers() {
    for line in ["7...h6", "7…h6", "7... h6", "7. ... h6"] {
        let read = Page::new().text(line).read(None);
        assert_eq!(runs(&read), vec![vec![black(7), mv("h6", "h6")]], "{line}");
    }
    // The move after a black number is Black's: the compensation sign is $45, not $44.
    let read = Page::new().text("7...h6© 8.Nf3©").read(None);
    assert_eq!(runs(&read)[0].get(2), Some(&ChessRun::Nag(45)));
    assert_eq!(runs(&read)[0].get(5), Some(&ChessRun::Nag(44)));
}

#[test]
fn a_number_with_a_comma_or_no_dot_before_a_whole_move_is_its_number() {
    let read = |s: &str| runs(&Page::new().text(s).read(None)).concat();
    assert_eq!(read("4,0-0 Nf6"), vec![white(4), mv("O-O", "0-0"), mv("Nf6", "Nf6")]);
    assert_eq!(read("5,0-0-0"), vec![white(5), mv("O-O-O", "0-0-0")]);
    assert_eq!(read("2,\u{2654}g2 perde"), vec![white(2), mv("Kg2", "\u{2654}g2"), text("perde")]);
    assert_eq!(read("3\u{2654}xd5 \u{2654}xh7"), vec![white(3), mv("Kxd5", "\u{2654}xd5"), mv("Kxh7", "\u{2654}xh7")]);
    // A score, a decimal, a list of squares, a count of pieces.
    for s in ["won 10-0 there", "won 40-0 there", "about 4,5 pawns", "the 3\u{2654} here", "rows 4,0-1 then"] {
        assert!(read(s).iter().all(|r| !matches!(r, ChessRun::MoveNumber { .. } | ChessRun::Move { .. })), "{s}: {:?}", read(s));
    }
}

#[test]
fn prose_stays_text() {
    let read = Page::new().text("The knight on f3 is strong.").read(None);
    assert_eq!(runs(&read), vec![vec![text("The knight on f3 is strong.")]]);
    // Prose around moves keeps its words; a pawn move next to notation is a move.
    let read = Page::new().text("After 5.e4 d5 Black is fine, 1-0").read(None);
    assert_eq!(runs(&read), vec![vec![text("After"), white(5), mv("e4", "e4"), mv("d5", "d5"), text("Black is fine, 1-0")]]);
    // A capture with nothing before the `x` is not a move.
    let read = Page::new().text("xf6").read(None);
    assert_eq!(runs(&read), vec![vec![text("xf6")]]);
    // A decimal is not a move number, nor is a lone number in prose.
    let read = Page::new().text("He scored 3.5 points in Chapter 3. Then").read(None);
    assert_eq!(runs(&read), vec![vec![text("He scored 3.5 points in Chapter 3. Then")]]);
}

#[test]
fn castling_and_promotion() {
    let read = Page::new().text("12.O-O-O e8=Q+ 0-0").read(None);
    assert_eq!(runs(&read), vec![vec![white(12), mv("O-O-O", "O-O-O"), mv("e8=Q+", "e8=Q+"), mv("O-O", "0-0")]]);
}

#[test]
fn lines_keep_their_order_and_boxes() {
    let read = Page::new().text("1.e4 e5").newline().text("2.Nf3").read(None);
    assert_eq!(runs(&read), vec![vec![white(1), mv("e4", "e4"), mv("e5", "e5")], vec![white(2), mv("Nf3", "Nf3")]]);
    // A move number at the end of a line belongs to the move that starts the next.
    let wrapped = Page::new().text("the main line is 2.").newline().text("Nf3 Nc6").read(None);
    assert_eq!(runs(&wrapped), vec![vec![text("the main line is"), white(2)], vec![mv("Nf3", "Nf3"), mv("Nc6", "Nc6")]]);
    assert_eq!(read.lines[1].rect, ViewRect::new(0.0, LINE, 5.0 * W, LINE + 10.0));
    // User space through `coords`: a 612x792 page, view y down from the top.
    let geometry = PageGeometry::new(PageRect::new(0.0, 0.0, 612.0, 792.0), Rotation::R0).unwrap();
    let user = read.lines[1].spans[0].user_rect(&geometry).unwrap();
    assert_eq!(user, PageRect::new(0.0, 792.0 - LINE - 10.0, 2.0 * W, 792.0 - LINE));
}

#[test]
fn replacement_characters_make_a_poor_layer() {
    let read = Page::new().text("\u{FFFD}\u{FFFD}\u{FFFD} \u{FFFD}\u{FFFD}.").read(None);
    match read.quality {
        TextQuality::Poor { reason: PoorReason::ReplacementChars { ratio } } => assert!(ratio > 0.8, "{ratio}"),
        other => panic!("{other:?}"),
    }
    // A clean line is good, and an empty page is missing.
    assert_eq!(Page::new().text("1.e4 e5").read(None).quality, TextQuality::Good);
    assert_eq!(Page::new().read(None).quality, TextQuality::Missing);
}

#[test]
fn an_invisible_layer_over_a_picture_is_a_hidden_ocr_layer() {
    // FineReader's layer over a scan: plain text, all of it drawn with `3 Tr`.
    let mut page = Page::new().text("1.e4 e5 2.Nf3 Nc6");
    for g in &mut page.text.glyphs {
        g.invisible = true;
    }
    let mut read = page.read(None);
    // The layer alone reads well; only a picture under it makes it another program's OCR.
    assert_eq!(read.quality, TextQuality::Good);
    assert_eq!(read.hidden, 1.0);
    read.over_page_image();
    assert_eq!(read.quality, TextQuality::Poor { reason: PoorReason::HiddenOcrLayer { ratio: 1.0 } });

    // Visible text over a picture (a photographed page with a caption set as text) is believed.
    let mut visible = Page::new().text("1.e4 e5 2.Nf3 Nc6").read(None);
    visible.over_page_image();
    assert_eq!(visible.quality, TextQuality::Good);

    // A few invisible glyphs among visible ones are not a layer of their own.
    let mut mixed = Page::new().text("1.e4 e5 2.Nf3 Nc6");
    for g in mixed.text.glyphs.iter_mut().take(3) {
        g.invisible = true;
    }
    let mut mixed = mixed.read(None);
    mixed.over_page_image();
    assert_eq!(mixed.quality, TextQuality::Good, "hidden {}", mixed.hidden);

    // A layer already poor keeps the reason found first, and a page without one stays missing.
    let mut dead = Page::new();
    for code in 0x41..0x48u32 {
        dead = dead.glyph("\u{0}", "SomeSerif", Some(code));
    }
    for g in &mut dead.text.glyphs {
        g.invisible = true;
    }
    let mut dead = dead.read(None);
    dead.over_page_image();
    assert!(matches!(dead.quality, TextQuality::Poor { reason: PoorReason::DeadMap { .. } }), "{:?}", dead.quality);
    let mut missing = Page::new().read(None);
    missing.over_page_image();
    assert_eq!(missing.quality, TextQuality::Missing);
}

#[test]
fn dead_two_byte_codes_are_type0_without_unicode() {
    let mut page = Page::new();
    for gid in 3..12u32 {
        page = page.glyph("", "ABCDEF+SomeSerif", Some(gid + 0x0100));
    }
    match page.read(None).quality {
        TextQuality::Poor { reason: PoorReason::Type0WithoutUnicode { ratio } } => assert!(ratio > 0.9, "{ratio}"),
        other => panic!("{other:?}"),
    }
    // One-byte codes with U+0000 text are a dead map.
    let mut page = Page::new();
    for code in 0x41..0x48u32 {
        page = page.glyph("\u{0}", "SomeSerif", Some(code));
    }
    assert!(matches!(page.read(None).quality, TextQuality::Poor { reason: PoorReason::DeadMap { .. } }));
}

#[test]
fn unknown_chess_fonts_are_flagged_not_guessed() {
    let read = Page::new().text("1.").text_in("N", "ChessFancyFigures").text("f3 ").text_in("NB", "ChessFancyFigures").read(None);
    assert_eq!(read.unknown_chess_fonts, vec![Arc::<str>::from("ChessFancyFigures")]);
    assert_eq!(read.quality, TextQuality::Poor { reason: PoorReason::UnresolvedChessCodes { glyphs: 3 } });
    // A figurine-font code that is not a piece letter, where a piece belongs, is unresolved too.
    let read =
        Page::new().text("1.").text_in("l", "SemFig").text("f3 2.").text_in("l", "SemFig").text("c3 3.").text_in("l", "SemFig").text("e2").read(None);
    assert_eq!(read.quality, TextQuality::Poor { reason: PoorReason::UnresolvedChessCodes { glyphs: 3 } });
}

/// Nimzowitsch's Meu Sistema sets whole games in its figurine font: the full stop before `e4` is no
/// piece the font lost, and the page is read from its text.
#[test]
fn the_signs_of_games_set_in_a_figurine_font_are_no_lost_pieces() {
    let read = Page::new().text_in("1.e4 e5 2.Nf3 ...d6 (d4 3.d4-d5 4.c4 0–0", "FigurineSolis").read(None);
    assert_eq!(read.quality, TextQuality::Good);
    assert_eq!(moves_of(&read), ["e4", "e5", "♘f3", "d4", "d4-d5", "c4", "0–0"]);
    // Each sign alone, as often as makes a page poor.
    for sign in [".", "…", "-", "–", "—", "(", "[", "="] {
        let read = Page::new().text_in(&format!("{sign}d4 {sign}e5 {sign}c5"), "FigurineSolis").read(None);
        assert_eq!(read.quality, TextQuality::Good, "{sign}");
    }
}

#[test]
fn diagram_font_glyphs_are_not_text() {
    let read = Page::new().text_in("rnbqkbnr", "ChessMerida").newline().text("Diagram 1").read(None);
    assert_eq!(runs(&read), vec![vec![text("Diagram 1")]]);
    assert_eq!(read.quality, TextQuality::Good);
    // They are not judged either: one bad glyph in five is poor, however large the diagram.
    let read = Page::new().text_in("rnbqkbnr", "ChessMerida").newline().text("Fig.\u{FFFD}").read(None);
    assert!(matches!(read.quality, TextQuality::Poor { reason: PoorReason::ReplacementChars { .. } }), "{:?}", read.quality);
}

#[test]
fn from_glyphs_lays_the_glyphs_out() {
    let page = Page::new().text("1.e4 e5");
    let read = from_glyphs(&page.text.glyphs, None);
    assert_eq!(runs(&read), vec![vec![white(1), mv("e4", "e4"), mv("e5", "e5")]]);
}

mod soup {
    use proptest::prelude::*;

    use super::*;

    const FONTS: &[&str] = &["Times-Roman", "SemFig", "ChessMerida", "Informator", "ChessUnknown", "", "FigurineCB-Time", "ISChess"];
    const CHARS: &str = "KQRBNPkqrbnpxabcdefgh12345678.…-+#!?=²³¹µ()[]{} ,;:♔♕♖♗♘♙♚♛♜♝♞♟⩲⩱±∓∞©N0Oo\u{FFFD}\u{0}\u{E000}\u{F04E}é中";

    fn glyph_strategy() -> impl Strategy<Value = (String, usize, Option<u32>, [f32; 4], u32, bool)> {
        let chars: Vec<char> = CHARS.chars().collect();
        (
            proptest::collection::vec(proptest::sample::select(chars), 0..4).prop_map(|v| v.into_iter().collect::<String>()),
            0..FONTS.len(),
            proptest::option::of(prop_oneof![0u32..0x200, 0xF000u32..0xF100, any::<u32>()]),
            prop_oneof![
                Just([0.0f32, 0.0, 5.0, 10.0]),
                (any::<f32>(), any::<f32>(), any::<f32>(), any::<f32>()).prop_map(|(a, b, c, d)| [a, b, c, d]),
                (0.0f32..600.0, 0.0f32..800.0).prop_map(|(x, y)| [x, y, x + 5.0, y + 10.0]),
            ],
            0u32..4,
            any::<bool>(),
        )
    }

    proptest! {
        #[test]
        fn glyph_soup_never_panics(
            soup in proptest::collection::vec(glyph_strategy(), 0..80),
            hint in proptest::option::of(proptest::sample::select(Lang::ALL.to_vec())),
            truncate in 0usize..90,
        ) {
            let mut text = PageText::default();
            for (s, font, code, rect, line, space) in soup {
                let quad = [[rect[0], rect[3]], [rect[2], rect[3]], [rect[2], rect[1]], [rect[0], rect[1]]];
                let font: Option<Arc<str>> = FONTS.get(font).map(|f| Arc::from(*f));
                text.glyphs.push(TextGlyph::new(s, rect, quad, [1.0, 0.0]).with_source(font, code));
                text.line_of.push(line);
                text.space_before.push(space);
            }
            let read = from_page_text(&text, hint);
            prop_assert!(read.lang.confidence >= 0.0 && read.lang.confidence <= 1.0);
            let _ = from_glyphs(&text.glyphs, hint);
            // Line structure that disagrees with the glyphs must not panic either.
            text.line_of.truncate(truncate);
            text.space_before.truncate(truncate / 2);
            let _ = from_page_text(&text, hint);
        }
    }
}

/// Long algebraic, as German books print it, reads as moves.
#[test]
fn long_algebraic_moves_are_moves() {
    let read = Page::new().text("1.e2-e4 e7–e5 2.Sg1-f3 Sb8-c6 3.Lf1:c6 d7:c6").read(Some(Lang::De));
    let moves: Vec<String> = read
        .lines
        .iter()
        .flat_map(|l| &l.spans)
        .filter_map(|s| if let ChessRun::Move { san, .. } = &s.run { Some(san.to_english()) } else { None })
        .collect();
    assert_eq!(moves, ["e2e4", "e7e5", "Ng1f3", "Nb8c6", "Bf1xc6", "d7xc6"], "{:?}", runs(&read));
}

/// Plan A9-L7 (A2-12): a row of three or more `=`, `-` or `*` is a rule or a break set in text,
/// a word of prose: `=====` was read as three assessments (`$144 $144 $10`). `=` and `==` alone
/// stay signs.
#[test]
fn a_row_of_signs_is_prose() {
    for row in ["=====", "---", "***", "=-=-="] {
        let read = Page::new().text(&format!("Nf3 {row} Nc6")).read(None);
        assert_eq!(runs(&read), vec![vec![mv("Nf3", "Nf3"), text(row), mv("Nc6", "Nc6")]], "{row}");
    }
    let read = Page::new().text("Nf3 = Nc6").read(None);
    assert!(runs(&read)[0].iter().any(|r| matches!(r, ChessRun::Nag(_))), "{:?}", runs(&read));
}
