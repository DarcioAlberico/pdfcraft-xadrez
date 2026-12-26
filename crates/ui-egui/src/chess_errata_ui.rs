//! Chess ▸ List the book's errata… (plan A9-N19): what the book printed that its own moves do not
//! bear out ([`pdfcraft_engine::chess::pdfcraft_chessvision::doc::errata`]), in a dialog. The tool
//! `chess_errata` makes the same list without the interface.
//!
//! The whole book is read first, a long job like Export ([`PdfCraftApp::list_book_errata`]), linked
//! to the book's PGN when the document keeps one. The dialog has a row per erratum, the misprints
//! (a capture, check or mate mark the move does not bear out) before the rows to check (a number
//! out of sequence, a conflict with the PGN), each kind with a box that leaves it out. A row's **Show in PDF**
//! closes the dialog and outlines the move on its page; asked again, the dialog is back at once, as the
//! book is not read again while neither the document, its diagram corrections nor its PGN changed. **Save the list…** writes
//! the kinds shown as CSV or Markdown, by the name's extension, and leaves the dialog open. A
//! conflict settled by keeping the book's move is left out, also when settled after the reading.

use std::sync::Arc;

use egui::RichText;
use pdfcraft_engine::DocId;
use pdfcraft_engine::chess::corrections::CorrectionFile;
use pdfcraft_engine::chess::document::BookOrigin;
use pdfcraft_engine::chess::pdfcraft_chessvision::doc::errata::{self, Erratum, Issue, Kind};
use pdfcraft_engine::chess::pdfcraft_chessvision::doc::reference::ReferenceIndex;
use pdfcraft_engine::chess::pdfcraft_chessvision::doc::{ChessDoc, MoveAt};
use pdfcraft_engine::chess::{ChessScanSettings, ScanStamp};

use crate::PdfCraftApp;
use crate::chess_figurines::Notation;

/// What a book's reading was made from: the same, and it needs no reading again.
#[derive(Clone, Debug)]
pub struct ReadKey {
    pub(crate) doc: DocId,
    stamp: ScanStamp,
    origin: BookOrigin,
    /// The models' folder among them.
    settings: ChessScanSettings,
    /// A diagram corrected changes the moves played from it.
    corrections: Option<CorrectionFile>,
    index: Option<Arc<ReferenceIndex>>,
}

impl PartialEq for ReadKey {
    fn eq(&self, other: &Self) -> bool {
        let index = match (&self.index, &other.index) {
            (None, None) => true,
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            _ => false,
        };
        index
            && (self.doc, self.stamp, self.origin) == (other.doc, other.stamp, other.origin)
            && self.settings == other.settings
            && self.corrections == other.corrections
    }
}

impl ReadKey {
    /// Document `id` as it is now, with its book's PGN `index`; `None` when it is not open.
    pub(crate) fn of(app: &mut PdfCraftApp, id: DocId, index: Option<&Arc<ReferenceIndex>>) -> Option<ReadKey> {
        Some(ReadKey {
            doc: id,
            stamp: app.session.chess_stamp(id)?,
            origin: app.chess_origin(id),
            settings: app.chess_scan_settings(),
            corrections: app.chess_corrections_file(id),
            index: index.cloned(),
        })
    }
}

/// The errata of a book read.
pub(crate) struct BookErrata {
    key: ReadKey,
    read: Arc<ChessDoc>,
    /// Pages with no text to read (no glyph model, say): the list knows nothing of them.
    unread: usize,
    /// Every row, misprints first.
    rows: Vec<Erratum>,
    misprints: bool,
    check: bool,
    /// The dialog is shown.
    open: bool,
}

impl BookErrata {
    fn count(&self, kind: Kind) -> usize {
        self.rows.iter().filter(|e| e.kind() == kind).count()
    }

    fn shows(&self, e: &Erratum) -> bool {
        match e.kind() {
            Kind::Misprint => self.misprints,
            Kind::Check => self.check,
            // Made only from an engine's evaluations, which this list does not take.
            Kind::Engine => false,
        }
    }
}

/// What a whole book was read to list, from one reading ([`PdfCraftApp::list_of_book`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BookList {
    /// Its errata, in this module's dialog.
    Errata,
    /// Its conflicts with its PGN ([`crate::chess_conflicts_ui`]).
    Conflicts,
}

/// What is wrong with the move, in the interface's language.
pub(crate) fn said(e: &Erratum, expected: &str) -> String {
    let one = |text: &str| crate::i18n::fmt(text, &[("move", expected)]);
    match e.issue {
        Issue::CaptureMark => one(tl!("printed as a capture, but {move} takes nothing")),
        Issue::CheckMark => one(tl!("printed with a check, but {move} gives none")),
        Issue::MateMark => one(tl!("printed as mate, but {move} does not mate")),
        Issue::MoveNumber if expected.is_empty() => tl!("out of sequence").to_owned(),
        Issue::MoveNumber => one(tl!("out of sequence: {move} was expected")),
        Issue::BookPgn if expected.is_empty() => tl!("the book's PGN plays it from another position").to_owned(),
        Issue::BookPgn => one(tl!("the book's PGN plays {move} from another position")),
        Issue::RefutedSign => e.detail.clone(),
    }
}

impl PdfCraftApp {
    /// The book of document `id` was read (as `key`, `unread` pages without text): show `list` of it.
    pub(crate) fn show_book_list(&mut self, id: DocId, key: ReadKey, list: BookList, read: Arc<ChessDoc>, unread: usize) {
        // The document changed meanwhile: its pages are not the ones read.
        if self.session.chess_stamp(id) != Some(key.stamp) {
            let said = match list {
                BookList::Errata => tl!("The document changed since it was read: list its errata again."),
                BookList::Conflicts => tl!("The document changed since it was read: list its conflicts again."),
            };
            return self.inform(said.to_string());
        }
        match list {
            BookList::Errata => {
                self.chess.errata = Some(BookErrata { key, read, unread, rows: Vec::new(), misprints: true, check: true, open: true });
                self.make_errata_rows();
            }
            BookList::Conflicts => self.show_book_conflicts(key, read, unread),
        }
    }

    /// Show `list` of the book read as `key`, for this list or for the other; `false` when it was
    /// not read.
    pub(crate) fn reopen_book_list(&mut self, key: &ReadKey, list: BookList) -> bool {
        match list {
            BookList::Errata => {
                if let Some(errata) = self.chess.errata.as_mut().filter(|e| e.key == *key) {
                    errata.open = true;
                    self.make_errata_rows();
                    return true;
                }
            }
            BookList::Conflicts => {
                if self.reopen_book_conflicts(key) {
                    return true;
                }
            }
        }
        let errata = self.chess.errata.as_ref().filter(|e| e.key == *key).map(|e| (e.read.clone(), e.unread));
        let Some((read, unread)) = errata.or_else(|| self.chess.conflicts.as_ref().and_then(|c| c.reading(key))) else { return false };
        self.show_book_list(key.doc, key.clone(), list, read, unread);
        true
    }

    /// The rows of the book read, without the conflicts settled for the book until now.
    fn make_errata_rows(&mut self) {
        let Some(e) = self.chess.errata.as_mut() else { return };
        let kept = self.session.chess_book_pgn(e.key.doc).map(|p| p.decisions.kept_as_printed(&e.read.pages)).unwrap_or_default();
        e.rows = errata::errata(&e.read, e.key.index.as_deref());
        e.rows.retain(|r| !r.set_aside_by(&kept));
    }

    /// Save the list…: the kinds shown.
    fn save_book_errata(&mut self, list: &BookErrata) {
        let Some((labels, title)) = self.book_table_names(list.key.doc, &list.read) else { return };
        let rows: Vec<Erratum> = list.rows.iter().filter(|e| list.shows(e)).cloned().collect();
        let table = crate::chess_table_file::TableFile {
            csv: errata::to_csv(&rows, &labels),
            markdown: errata::to_markdown(&rows, &labels, &title),
            rows: rows.len(),
            saved: tl!("Errata saved to {path}: {n}."),
        };
        self.save_book_table(table, "chess-errata", tl!("Save the list…"), format!("{title}.errata.csv"));
    }

    /// Row `i` of the list: its page, the move outlined.
    fn show_erratum(&mut self, list: &BookErrata, i: usize) {
        if let Some(e) = list.rows.get(i) {
            self.show_read_move(list.key.doc, &list.read, e.at);
        }
    }

    /// The move at `at` of document `id`, read as `read`: its page, the move outlined.
    pub(crate) fn show_read_move(&mut self, id: DocId, read: &ChessDoc, at: MoveAt) {
        let Ok(page) = usize::try_from(at.page) else { return };
        let rect = at.find(read).and_then(|m| m.source_rect);
        let rect = rect.map(|r| r.page_rect()).map(|r| [r.x0, r.y0, r.x1, r.y1]);
        let Some((vi, _)) = self.active_ids().filter(|(_, active)| *active == id) else { return };
        if let (Some(view), Some(doc)) = (self.views.get_mut(vi), self.session.get(id)) {
            view.show_place(page, rect, &doc.info);
        }
    }
}

/// The height of a row: the move and its page over what is wrong with it.
const ROW: f32 = 50.0;

/// The book's errata, a dialog: the kinds, the rows, then Save the list… or Close (Esc, a click
/// outside).
pub(crate) fn prompt(app: &mut PdfCraftApp, ctx: &egui::Context) {
    // The document was closed: what was read of it goes too.
    if app.chess.errata.as_ref().is_some_and(|e| app.session.get(e.key.doc).is_none()) {
        app.chess.errata = None;
    }
    // Shown over the document it is about, not over another one the user went to meanwhile.
    let active = app.active_ids().map(|(_, id)| id);
    let Some(mut list) = app.chess.errata.take_if(|e| e.open && Some(e.key.doc) == active) else { return };
    let t = crate::theme::Tokens::get(ctx);
    let (mut save, mut close, mut go) = (false, false, None);
    let shown = crate::widgets::show_titled_modal(ctx, "chess-errata", tl!("The book's errata"), |ui| {
        ui.set_max_width(520.0);
        ui.horizontal_wrapped(|ui| {
            let counted = |text: &str, kind: Kind| crate::i18n::fmt(text, &[("n", &list.count(kind).to_string())]);
            let (misprints, check) = (counted(tl!("Misprints: {n}"), Kind::Misprint), counted(tl!("To check: {n}"), Kind::Check));
            ui.add(crate::widgets::checkbox(&mut list.misprints, misprints));
            ui.add(crate::widgets::checkbox(&mut list.check, check))
                .on_hover_text(tl!("Where the reading and the book disagree: the mistake may be the reading's."));
        });
        if list.unread > 0 {
            ui.label(RichText::new(crate::i18n::fmt(tl!("Pages with no text to read: {n}"), &[("n", &list.unread.to_string())])).color(t.text_muted));
        }
        ui.add_space(6.0);
        let rows: Vec<usize> = list.rows.iter().enumerate().filter(|(_, e)| list.shows(e)).map(|(i, _)| i).collect();
        if list.rows.is_empty() {
            ui.label(RichText::new(tl!("No misprint and nothing to check was found in the book.")).color(t.text_muted));
        } else {
            egui::ScrollArea::vertical().max_height(360.0).auto_shrink([false, true]).show_rows(ui, ROW, rows.len(), |ui, range| {
                for i in rows.get(range).unwrap_or_default() {
                    let Some(e) = list.rows.get(*i) else { continue };
                    if row(app, ui, &t, list.key.doc, *i, e) {
                        go = Some(*i);
                    }
                }
            });
        }
        ui.add_space(10.0);
        ui.horizontal_wrapped(|ui| {
            save = ui.add_enabled_ui(!rows.is_empty(), |ui| crate::widgets::pill_button(ui, tl!("Save the list…"), false)).inner.clicked();
            let button = crate::widgets::pill_button(ui, tl!("Close"), true);
            crate::widgets::dialog_focus(&button);
            close = button.clicked();
        });
    });
    if save {
        app.save_book_errata(&list);
    } else if let Some(i) = go {
        app.show_erratum(&list, i);
        list.open = false;
    } else if close || shown.should_close() {
        list.open = false;
    }
    app.chess.errata = Some(list);
}

/// A row's head: the page as the book numbers it (plan A9-T2b) and the move as printed.
pub(crate) fn place_and_move(app: &PdfCraftApp, doc: DocId, e: &Erratum) -> String {
    let page = usize::try_from(e.at.page).map(|p| app.page_label_in(doc, p)).unwrap_or_default();
    // A move printed without its number is named with the one it has in its game.
    let printed = if e.number.is_empty() || e.printed.starts_with(|c: char| c.is_ascii_digit()) {
        e.printed.clone()
    } else {
        format!("{} {}", e.number, e.printed)
    };
    crate::i18n::fmt(tl!("p. {page} · {name}"), &[("page", &page), ("name", &printed)])
}

/// One erratum: its page, the move as printed and Show in PDF, over what is wrong with it. Whether
/// Show in PDF was clicked.
fn row(app: &PdfCraftApp, ui: &mut egui::Ui, t: &crate::theme::Tokens, doc: DocId, i: usize, e: &Erratum) -> bool {
    let expected = match e.issue {
        Issue::CaptureMark | Issue::CheckMark | Issue::MateMark => Notation::current().san(&e.expected),
        _ => e.expected.clone(),
    };
    let head = place_and_move(app, doc, e);
    let mut detail = said(e, &expected);
    if e.ocr {
        detail.push_str(" · ");
        detail.push_str(tl!("page read by OCR"));
    }
    let mut clicked = false;
    ui.push_id(("chess-erratum", i), |ui| {
        ui.allocate_ui(egui::vec2(ui.available_width(), ROW), |ui| {
            ui.set_min_height(ROW - 4.0);
            ui.spacing_mut().item_spacing.y = 2.0;
            ui.horizontal(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let show = crate::widgets::pill_button(ui, tl!("Show in PDF"), false);
                    let name = format!("{}, {head}, {detail}", tl!("Show in PDF"));
                    show.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &name));
                    clicked = show.clicked();
                    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        ui.add(egui::Label::new(RichText::new(&head).strong()).truncate());
                    });
                });
            });
            ui.add(egui::Label::new(RichText::new(&detail).small().color(t.text_muted)).truncate()).on_hover_text(&detail);
        });
    });
    clicked
}
