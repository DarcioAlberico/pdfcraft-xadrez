//! Chess ▸ Export (blueprint S15, one entry point for the tools and the interface): the
//! recognised document as HTML, EPUB, Word, RTF, Markdown or PGN.
//!
//! [`Session::chess_export`] reads the pages ([`Session::chess_document_with`], chess OCR as
//! asked) and writes the file's bytes, plus, for Markdown, the diagram images it refers to
//! (paths relative to the Markdown file). Writing them to disk is the caller's: the tools confine
//! them to `--root`, the interface asks where.

use std::path::Path;
use std::sync::Arc;

use pdfcraft_chess::draw::{BoardStyle, PieceSet};
use pdfcraft_chess::game::Game;
use pdfcraft_chess::san::Lang;
use pdfcraft_chessvision::doc::from_games::{FromGames, from_games};
use pdfcraft_chessvision::doc::html::{self, DiagramMode, Figurines, HtmlOptions};
use pdfcraft_chessvision::doc::reference::{self, ReferenceIndex};
use pdfcraft_chessvision::doc::{Block, ChessDoc, LangTag, PageLabel, markdown};
use pdfcraft_chessvision::text_font::TextFont;

use super::ChessScanSettings;
use super::document::{ChessDocument, OcrMode, OcrOptions};
use crate::{DocId, Session};

/// The files Chess ▸ Export writes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChessFormat {
    Html,
    Epub,
    Docx,
    Rtf,
    Markdown,
    Pgn,
}

impl ChessFormat {
    pub const ALL: [ChessFormat; 6] =
        [ChessFormat::Html, ChessFormat::Epub, ChessFormat::Docx, ChessFormat::Rtf, ChessFormat::Markdown, ChessFormat::Pgn];

    /// The file extension.
    pub fn extension(self) -> &'static str {
        match self {
            ChessFormat::Html => "html",
            ChessFormat::Epub => "epub",
            ChessFormat::Docx => "docx",
            ChessFormat::Rtf => "rtf",
            ChessFormat::Markdown => "md",
            ChessFormat::Pgn => "pgn",
        }
    }

    /// The format's name, as menus show it.
    pub fn name(self) -> &'static str {
        match self {
            ChessFormat::Html => "HTML",
            ChessFormat::Epub => "EPUB",
            ChessFormat::Docx => "Word",
            ChessFormat::Rtf => "RTF",
            ChessFormat::Markdown => "Markdown",
            ChessFormat::Pgn => "PGN",
        }
    }
}

/// How to export: [`ChessExportOptions::new`], then the fields.
/// Built outside the engine by its constructor and its fields, never by a literal (plan A9-Q1b,
/// A7-14): a field added here then breaks no caller (the cause of #185).
#[non_exhaustive]
#[derive(Clone, Debug)]
pub struct ChessExportOptions {
    /// Pages (0-based); empty: all.
    pub pages: Vec<usize>,
    pub scan: ChessScanSettings,
    /// The piece letters' language of the moves in the PDF; `None`: chosen from the pages.
    pub lang: Option<Lang>,
    /// The book's language as the user says it (plan A9-X2, A2-08), in place of the one the
    /// reading decided (the PDF's `/Lang`, else what its prose says): the export's own language
    /// (`<html lang>`, `dc:language`, `w:lang`) and the one its diagrams and notes are said in.
    /// `None` (or an empty tag): the reading's.
    pub text_lang: Option<LangTag>,
    /// How the diagrams' text alternatives name the pieces: by the language's letters (the
    /// default) or in words, for speech (plan A9-X2).
    pub naming: pdfcraft_chess::describe::Naming,
    pub ocr: OcrMode,
    pub diagrams: DiagramMode,
    pub figurines: Figurines,
    pub links: bool,
    pub link_text: String,
    pub pieces: Arc<PieceSet>,
    /// HTML and EPUB: the user's figurine font, if any (`chessvision::text_font::find_fonts`).
    pub text_font: Option<Arc<TextFont>>,
    /// HTML and EPUB: the user's sign font (ISChess), if any.
    pub sign_font: Option<Arc<TextFont>>,
    pub title: String,
    /// Word, RTF, Markdown and Anki's cards: the diagram images' side in pixels. `None`: each
    /// format's own, [`super::office::WORD_DIAGRAM_PX`] for Word (the fallback of its SVG; plan
    /// A9-X1b), [`super::office::DEFAULT_DIAGRAM_PX`] for the others.
    pub diagram_px: Option<u32>,
    /// Markdown: the images' folder, relative to the Markdown file.
    pub image_dir: String,
    /// The book's cipher so far: chess OCR starts from it ([`ChessExport::read`] carries it on).
    pub book: Option<pdfcraft_chessvision::cipher::BookCipher>,
    /// How the diagrams are drawn: their squares' colours (a board theme's, plan HC7), hatched or
    /// not. The default is the boards' brown.
    pub style: BoardStyle,
    /// PGN: which diagrams get a game of their own (plan A8 P8b). The default is those no game
    /// starts from or reprints.
    pub positions: markdown::PgnPositions,
    /// PGN: what the moves leave out (plan A8 V4). The default keeps everything.
    pub pgn_style: pdfcraft_chess::pgn_style::PgnStyle,
    /// HTML and EPUB: highlight what the reading flagged for review. `None`: on in HTML (a file
    /// to check), off in EPUB (a book to read; plan A8 P9b).
    pub review_marks: Option<bool>,
    /// The book's own PGN (plan "Carregar PGN do livro", R4; every format since plan A9-N2). The
    /// pages read are linked to it, after [`ChessExportOptions::games`] ([`reference::link_all`]):
    /// a diagram it confirms shows its position, the moves are walked again from it, and a move
    /// the reader did not play and it did is shown with its position, marked (HTML, EPUB). PGN:
    /// the PGN written is that PGN's games with the book's text as their comments, in place of the
    /// games read.
    pub reference: Option<Arc<ReferenceIndex>>,
    /// The user's own games for the book (the document's game collection as a PGN; plan A9-N2,
    /// §2.9): linked first, so they outrank [`ChessExportOptions::reference`], and the reading
    /// comes last. PGN: without `reference`, the PGN written is these games with the book's text.
    pub games: Option<Arc<ReferenceIndex>>,
    /// PGN: the book's exercises alone, as a standard problem PGN (plan A9-N10,
    /// [`pdfcraft_chessvision::doc::exercises::exercises_pgn`]): `SetUp`/`FEN`, the solution as
    /// the main line, the statement before it; in place of the games, the positions and a
    /// reference's annotated PGN (the references still link the pages first).
    pub exercises: bool,
    /// With [`ChessExportOptions::exercises`]: the exercises as Anki's cards instead (plan
    /// A9-N10b, [`pdfcraft_chessvision::doc::anki`]): the bytes are the text file Anki imports,
    /// and [`ChessExport::images`] the diagrams' pictures, `diagram_px` wide, in
    /// [`ChessExportOptions::image_dir`], each drawn from the side the book prints it.
    pub anki: bool,
    /// PGN: the evaluations kept for the document and the limits to hold the book's signs to (plan
    /// A9-N17a, decision C): a move of the games read that the engine disagrees with gets the
    /// engine's comment after the book's ([`super::review::annotate`]; in the Lichess dialect of
    /// [`ChessExportOptions::pgn_style`], `[%eval …]`, plan A9-F7). The book's PGN's games and the
    /// exercises are written as before.
    pub engine: Option<Arc<super::review::EngineReview>>,
}

impl ChessExportOptions {
    /// The defaults for a document titled `title`: every page, OCR where the layer is poor,
    /// redrawn diagrams, Unicode figurines, lichess links, the user's pieces and fonts as found in
    /// `install` (the folder the app is installed in, which the frontend resolves; `None` on the
    /// web) and the environment.
    pub fn new(title: &str, install: Option<&Path>) -> ChessExportOptions {
        let fonts = pdfcraft_chessvision::text_font::find_fonts(install);
        ChessExportOptions {
            pages: Vec::new(),
            scan: ChessScanSettings::default(),
            lang: None,
            text_lang: None,
            naming: pdfcraft_chess::describe::Naming::Letters,
            ocr: OcrMode::Auto,
            diagrams: DiagramMode::Svg,
            figurines: Figurines::Unicode,
            links: true,
            link_text: super::links::DEFAULT_TEXT.into(),
            pieces: Arc::new(pdfcraft_chessvision::pieces::find(install).0),
            text_font: fonts.figurines.map(Arc::new),
            sign_font: fonts.signs.map(Arc::new),
            title: title.into(),
            diagram_px: None,
            image_dir: markdown::image_folder(title),
            book: None,
            style: BoardStyle::default(),
            positions: markdown::PgnPositions::default(),
            pgn_style: pdfcraft_chess::pgn_style::PgnStyle::FULL,
            review_marks: None,
            reference: None,
            games: None,
            exercises: false,
            anki: false,
            engine: None,
        }
    }
}

/// What [`Session::chess_export`] made.
#[derive(Clone, Debug)]
pub struct ChessExport {
    pub bytes: Vec<u8>,
    /// Markdown and Anki's cards: the images, as (path relative to the file written, PNG bytes).
    pub images: Vec<(String, Vec<u8>)>,
    pub read: ChessDocument,
    /// Diagrams drawn (SVG boards or images).
    pub drawn: usize,
    /// PGN: games with no moves added for positions (with a reference too, plan A9-F4).
    pub position_games: Option<usize>,
    /// PGN: the diagrams that were to get a game of their own and did not, and why.
    pub positions_skipped: Vec<markdown::SkippedPosition>,
    /// PGN: what writing left out of the games, by game in the order written (plan A9-F4).
    pub pgn_warnings: Vec<pdfcraft_chessvision::doc::pgn::GameWarning>,
    /// PGN with [`ChessExportOptions::reference`] (else [`ChessExportOptions::games`]): what that
    /// PGN was given.
    /// Boxed: the export's result travels in the interface's job messages, which it would make large.
    pub annotated: Option<Box<pdfcraft_chessvision::doc::reference::annotate::AnnotatedPgn>>,
    /// PGN with [`ChessExportOptions::exercises`]: the exercises written and the numbered
    /// diagrams left out (with [`ChessExportOptions::anki`], the cards, and an empty `pgn`: the
    /// bytes are Anki's file). Boxed, as [`ChessExport::annotated`].
    pub exercises: Option<Box<pdfcraft_chessvision::doc::exercises::ExercisesPgn>>,
    /// What the writers noted (a diagram that could not be drawn, say).
    pub notes: Vec<String>,
    /// The links to [`ChessExportOptions::games`] and [`ChessExportOptions::reference`], in that
    /// order, those given (plan A9-N2).
    pub linked: Vec<reference::Linked>,
    /// PGN with [`ChessExportOptions::engine`]: how many moves got the engine's comment.
    pub engine_comments: Option<usize>,
}

impl ChessExport {
    /// How many diagram blocks there are, and how many of them have a position.
    pub fn diagram_counts(&self) -> (usize, usize) {
        self.read
            .doc
            .pages
            .iter()
            .flat_map(|p| &p.blocks)
            .filter_map(|b| if let Block::Diagram(d) = b { Some(d) } else { None })
            .fold((0, 0), |(n, p), d| (n + 1, p + usize::from(d.reading.is_some())))
    }
}

/// What page `index` (0-based) of `doc` is called (plan A9-T2a, R3-08): the label its
/// `/PageLabels` prints, else its number from 1 ([`PageLabel`]). The exports say every page by
/// this one rule, and so does the interface everywhere it names a page (plan A9-T2b,
/// [`page_label_of`]).
pub fn page_label(doc: &crate::Document, index: u32) -> PageLabel {
    page_label_of(&doc.info, usize::try_from(index).unwrap_or(usize::MAX))
}

/// [`page_label`] of a document's `info`, page `index` (0-based; a page past `u32::MAX`, which no
/// document has, as `u32::MAX`).
pub fn page_label_of(info: &pdfcraft_render::DocInfo, index: usize) -> PageLabel {
    PageLabel::new(info.pages.get(index).map(|p| p.label.as_str()), u32::try_from(index).unwrap_or(u32::MAX))
}

/// What [`write_doc`] writes besides the options: the book's language (a BCP 47 tag), the
/// number printed on each page, and, for EPUB, the package's metadata with the labels its pages
/// are titled by.
struct WriteContext<'a> {
    lang: &'a str,
    labels: &'a [String],
    epub: Option<(super::epub::EpubMeta, Vec<String>)>,
}

/// What [`write_doc`] made: the file's bytes, Markdown's images, and how many diagrams were drawn.
struct Written {
    bytes: Vec<u8>,
    images: Vec<(String, Vec<u8>)>,
    drawn: usize,
}

/// `doc` written as `format` (HTML, EPUB, Word, RTF or Markdown: the one writer of each, for a
/// book read from a PDF and for one made of games, plan A9-N9), what the writers noted pushed
/// to `notes`. PGN is not written here: [`Session::chess_export`] writes it from the games read.
fn write_doc(doc: &ChessDoc, format: ChessFormat, o: &ChessExportOptions, w: WriteContext<'_>, notes: &mut Vec<String>) -> Result<Written, String> {
    let options = HtmlOptions {
        title: &o.title,
        pieces: &o.pieces,
        style: o.style,
        diagrams: o.diagrams,
        figurines: o.figurines,
        links: o.links,
        link_text: &o.link_text,
        text_font: o.text_font.as_deref(),
        sign_font: o.sign_font.as_deref(),
        lang: w.lang,
        page_labels: w.labels,
        review_marks: o.review_marks.unwrap_or(format != ChessFormat::Epub),
        naming: o.naming,
    };
    let mut images = Vec::new();
    // HTML and EPUB draw every diagram that has a position, as SVG, unless asked for FENs.
    let with_position = doc.pages.iter().flat_map(|p| &p.blocks).filter(|b| matches!(b, Block::Diagram(d) if d.reading.is_some())).count();
    let mut drawn = if o.diagrams == DiagramMode::Svg { with_position } else { 0 };
    let bytes = match format {
        ChessFormat::Html => html::write(doc, &options).into_bytes(),
        ChessFormat::Epub => {
            let (meta, printed) = w.epub.ok_or("an EPUB needs its package's metadata")?;
            super::epub::epub(doc, &HtmlOptions { page_labels: &printed, ..options.clone() }, &meta)?
        }
        ChessFormat::Pgn => return Err("PGN is written from the games read".into()),
        ChessFormat::Markdown => {
            let with_images = o.diagrams == DiagramMode::Svg;
            drawn = 0;
            if with_images {
                for page in &doc.pages {
                    for block in &page.blocks {
                        let Block::Diagram(d) = block else { continue };
                        let Some(shown) = d.shown() else { continue };
                        let png = pdfcraft_chess::fen::Fen::parse(shown.fen).map_err(|e| e.to_string()).and_then(|f| {
                            super::office::diagram_png(f.placement(), &o.pieces, &o.style, o.diagram_px.unwrap_or(super::office::DEFAULT_DIAGRAM_PX))
                        });
                        match png {
                            Ok(png) => {
                                images.push((format!("{}/{}", o.image_dir, markdown::image_name(page.index, d.number)), png));
                                drawn += 1;
                            }
                            Err(e) => notes.push(format!("page {}, diagram {}: {e}", PageLabel::of(w.labels, page.index), d.number + 1)),
                        }
                    }
                }
            }
            let md = markdown::MarkdownOptions {
                title: &o.title,
                figurines: o.figurines,
                diagrams: if with_images { markdown::MarkdownDiagrams::Images } else { markdown::MarkdownDiagrams::Fen },
                links: o.links,
                link_text: &o.link_text,
                image_dir: &o.image_dir,
                lang: w.lang,
                page_labels: w.labels,
                naming: o.naming,
            };
            markdown::write(doc, &md).into_bytes()
        }
        ChessFormat::Docx | ChessFormat::Rtf => {
            // Word's picture is its SVG's fallback (plan A9-X1b); RTF's stands alone.
            let word = format == ChessFormat::Docx;
            let own_px = if word { super::office::WORD_DIAGRAM_PX } else { super::office::DEFAULT_DIAGRAM_PX };
            let office = super::office::OfficeOptions {
                title: &o.title,
                pieces: &o.pieces,
                style: o.style,
                figurines: o.figurines,
                links: o.links,
                link_text: &o.link_text,
                diagram_px: o.diagram_px.unwrap_or(own_px),
                svg: word,
                text_font: o.text_font.as_deref(),
                sign_font: o.sign_font.as_deref(),
                lang: w.lang,
                page_labels: w.labels,
                naming: o.naming,
            };
            let (flow, count) = super::office::to_flow(doc, &office, notes);
            drawn = count;
            if format == ChessFormat::Docx { super::office::docx(&flow).map_err(|e| e.to_string())? } else { super::office::rtf(&flow).into_bytes() }
        }
    };
    Ok(Written { bytes, images, drawn })
}

/// The exercises of `doc` as Anki's cards (plan A9-N10b): the text file, and a picture per card
/// drawn by [`super::office::diagram_png`] from the side the book prints the diagram, in
/// `o.image_dir`. A card whose picture cannot be drawn shows its FEN instead, said in `notes`.
fn anki_cards(
    doc: &ChessDoc,
    book: &markdown::PgnBook,
    o: &ChessExportOptions,
    labels: &[String],
    notes: &mut Vec<String>,
) -> (Written, pdfcraft_chessvision::doc::exercises::ExercisesPgn) {
    use pdfcraft_chessvision::doc::anki::anki_deck;
    let deck = anki_deck(doc, book);
    let mut images = Vec::with_capacity(deck.cards.len());
    let mut drawn = std::collections::HashSet::new();
    for card in &deck.cards {
        let style = BoardStyle { flipped: card.flipped, ..o.style };
        let png = pdfcraft_chess::fen::Fen::parse(&card.fen)
            .map_err(|e| e.to_string())
            .and_then(|f| super::office::diagram_png(f.placement(), &o.pieces, &style, o.diagram_px.unwrap_or(super::office::DEFAULT_DIAGRAM_PX)));
        match png {
            Ok(png) => {
                images.push((format!("{}/{}", o.image_dir, card.image), png));
                drawn.insert(card.image.clone());
            }
            Err(e) => {
                let at = card.exercise.at;
                let page = PageLabel::of(labels, u32::try_from(at.page).unwrap_or(u32::MAX));
                notes.push(format!("page {page}, diagram {}: {e}; its card shows the FEN", at.index.saturating_add(1)));
            }
        }
    }
    let bytes = deck.tsv(|c| drawn.contains(&c.image)).into_bytes();
    let made = pdfcraft_chessvision::doc::exercises::ExercisesPgn {
        pgn: String::new(),
        exercises: deck.exercises(),
        left_out: deck.left_out,
        warnings: Vec::new(),
        training_left_out: None,
    };
    (Written { bytes, drawn: images.len(), images }, made)
}

/// The book's language as the user says it (`o.text_lang`), over the one the reading decided
/// (plan A9-X2): every page is then said in it, as a book read with that `/Lang` would be. The
/// exports' and the exercise sheet's (plan A9-N12a2).
pub(super) fn say_text_lang(read: &mut ChessDocument, o: &ChessExportOptions) {
    if let Some(tag) = o.text_lang.as_ref().filter(|t| !t.is_empty()) {
        read.text_lang = tag.clone();
        for page in &mut read.doc.pages {
            page.text_lang = tag.clone();
        }
    }
}

impl Session {
    /// Chess ▸ Export: read the document's pages and write them as `format`.
    pub fn chess_export(&mut self, id: DocId, format: ChessFormat, o: &ChessExportOptions) -> Result<ChessExport, String> {
        let ocr = OcrOptions { mode: o.ocr, glyphs: None, general: true, book: o.book.as_ref() };
        let mut read = self.chess_document_with(id, &o.pages, &o.scan, o.lang, &ocr)?;
        say_text_lang(&mut read, o);
        // One truth of the games for every format (plan A9-N2): the user's games, then the book's
        // PGN, then the reading.
        let refs: Vec<&ReferenceIndex> = [o.games.as_deref(), o.reference.as_deref()].into_iter().flatten().collect();
        let linked = if refs.is_empty() { Vec::new() } else { reference::link_all(&mut read.doc, &refs) };
        // The book's language, not its piece letters' (plan A9-L6a, A2-08): `<html lang>`,
        // `dc:language`, `w:lang`; the letters' only when nothing says the text's.
        let book_lang = if read.text_lang.is_empty() { read.lang.lang.code() } else { read.text_lang.as_str() };
        // The engine's word on the moves it disagrees with, as comments of the games read (plan
        // A9-N17a).
        let mut engine_comments = None;
        if let (ChessFormat::Pgn, Some(engine)) = (format, o.engine.as_ref()) {
            let review = super::review::divergences(&read.doc, &refs, &engine.evals, &engine.limits);
            engine_comments = Some(super::review::annotate(&mut read.doc, &review, book_lang, o.pgn_style.dialect));
        }
        // The printed page numbers and the book's language say each diagram (plan A8 P9b, P9d).
        let labels: Vec<String> = self.get(id).map(|d| d.info.pages.iter().map(|p| p.label.clone()).collect()).unwrap_or_default();
        let mut notes = Vec::new();
        let mut position_games = None;
        let mut positions_skipped = Vec::new();
        let mut pgn_warnings = Vec::new();
        let mut annotated = None;
        let mut exercises = None;
        let written = match format {
            ChessFormat::Pgn => {
                // Each game says where in the book it came from (plan A8 P8a).
                let doc = self.get(id).ok_or("no such document")?;
                let book = markdown::PgnBook {
                    title: Some(o.title.clone()).filter(|t| !t.trim().is_empty()),
                    labels: doc.info.pages.iter().map(|p| p.label.clone()).collect(),
                };
                if o.exercises && o.anki {
                    let (written, made) = anki_cards(&read.doc, &book, o, &labels, &mut notes);
                    exercises = Some(Box::new(made));
                    written
                } else {
                    let bytes = if o.exercises {
                        let made = pdfcraft_chessvision::doc::exercises::exercises_pgn(&read.doc, &book, o.pgn_style);
                        let bytes = made.pgn.clone().into_bytes();
                        pgn_warnings.clone_from(&made.warnings);
                        exercises = Some(Box::new(made));
                        bytes
                    } else if let Some(index) = o.reference.as_ref().or(o.games.as_ref()) {
                        let made = pdfcraft_chessvision::doc::reference::annotate::annotated_pgn(&read.doc, index, &book, o.positions, o.pgn_style);
                        let bytes = made.pgn.clone().into_bytes();
                        position_games = Some(made.positions);
                        positions_skipped.clone_from(&made.skipped);
                        pgn_warnings.clone_from(&made.warnings);
                        annotated = Some(Box::new(made));
                        bytes
                    } else {
                        let made = markdown::pgn_export(&read.doc, &book, o.positions, o.pgn_style);
                        position_games = Some(made.positions);
                        positions_skipped = made.skipped;
                        pgn_warnings = made.warnings;
                        made.pgn.into_bytes()
                    };
                    Written { bytes, images: Vec::new(), drawn: 0 }
                }
            }
            _ => {
                let epub = if format == ChessFormat::Epub {
                    let doc = self.get(id).ok_or("no such document")?;
                    // The cover is the book's first page; a book without one is still a book.
                    let first = read.doc.pages.first().and_then(|p| usize::try_from(p.index).ok()).unwrap_or(0);
                    let cover = match super::epub::cover_png(doc.export_source(), first) {
                        Ok(png) => Some(png),
                        Err(e) => {
                            notes.push(format!("the book has no cover: {e}"));
                            None
                        }
                    };
                    let meta = super::epub::EpubMeta {
                        title: o.title.clone(),
                        lang: book_lang.to_owned(),
                        // The PDF's own identifier outlives saving; its bytes do not. The identifier
                        // every new file used to get names no document (`DocKeys::id`); a part of
                        // the document is another book.
                        identifier: super::epub::identifier_for_pages(
                            doc.doc_keys().id().map_or_else(|| super::epub::identifier(&doc.bytes), |id| super::epub::identifier_from_id(&id)),
                            &o.pages,
                            doc.info.pages.len(),
                        ),
                        modified: super::epub::modified_at(self.now_secs()),
                        cover,
                        creator: doc.info.author.clone(),
                        source: Some(doc.name.clone()).filter(|n| !n.trim().is_empty()),
                    };
                    // A book with no `/PageLabels` is paged by the numbers it prints (plan A9-L1b).
                    Some((meta, PageLabel::with_folios(&labels, &read.doc)))
                } else {
                    None
                };
                write_doc(&read.doc, format, o, WriteContext { lang: book_lang, labels: &labels, epub }, &mut notes)?
            }
        };
        let Written { bytes, images, drawn } = written;
        Ok(ChessExport {
            bytes,
            images,
            read,
            drawn,
            position_games,
            positions_skipped,
            pgn_warnings,
            annotated,
            exercises,
            notes,
            linked,
            engine_comments,
        })
    }
}

/// What [`games_book`] made.
#[derive(Clone, Debug)]
pub struct GamesBook {
    pub bytes: Vec<u8>,
    /// Markdown: the images, as (path relative to the Markdown file, PNG bytes).
    pub images: Vec<(String, Vec<u8>)>,
    /// The book the games became ([`from_games`]): a page per game.
    pub doc: ChessDoc,
    /// Diagrams drawn (SVG boards or images).
    pub drawn: usize,
    /// What the writers noted.
    pub notes: Vec<String>,
}

/// What [`games_book`] says of the book besides the export's options: the language of its text
/// (empty: not said, English then), its author, the moment it is made (seconds since 1970, for
/// the EPUB's `dcterms:modified`) and the bytes its EPUB identifier is made from (the games' PGN,
/// so the same games make the same book).
#[derive(Clone, Debug, Default)]
pub struct GamesBookMeta {
    pub text_lang: LangTag,
    pub creator: Option<String>,
    pub now_secs: i64,
    pub identity: Vec<u8>,
}

/// From games to a book (plan A9-N9, A8-12): `games` made a book ([`from_games`], a page per game)
/// and written as `format` by the writers a book read from a PDF is written with ([`write_doc`]),
/// `o` saying how (its pages, scan settings, OCR, cipher, references and PGN options are not
/// used: there is nothing to read). The pages are numbered by game. An EPUB has no cover. PGN is
/// refused: the games are their own PGN.
pub fn games_book(games: &[Game], format: ChessFormat, o: &ChessExportOptions, meta: &GamesBookMeta) -> Result<GamesBook, String> {
    if format == ChessFormat::Pgn {
        return Err("the games are their own PGN: write them as PGN, not as a book".into());
    }
    let doc = from_games(games, &FromGames { text_lang: meta.text_lang.clone() });
    let lang = if meta.text_lang.is_empty() { Lang::En.code() } else { meta.text_lang.as_str() };
    let epub = (format == ChessFormat::Epub).then(|| {
        let package = super::epub::EpubMeta {
            title: o.title.clone(),
            lang: lang.to_owned(),
            identifier: format!("{}:games", super::epub::identifier(&meta.identity)),
            modified: super::epub::modified_at(meta.now_secs),
            cover: None,
            creator: meta.creator.clone(),
            source: None,
        };
        (package, Vec::new())
    });
    let mut notes = Vec::new();
    let w = write_doc(&doc, format, o, WriteContext { lang, labels: &[], epub }, &mut notes)?;
    Ok(GamesBook { bytes: w.bytes, images: w.images, doc, drawn: w.drawn, notes })
}
