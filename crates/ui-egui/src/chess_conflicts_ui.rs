//! Chess ▸ List conflicts with the book's PGN…: every move of the book its PGN plays from another
//! position ([`pdfcraft_engine::chess::conflicts`]), in a dialog, to go through without turning the
//! pages one by one in the Text tab. The tool `chess_conflicts` makes the same list without the
//! interface, and `chess_reference_decide` the choices.
//!
//! The reading is the errata's ([`crate::chess_errata_ui`]): made for one list, it serves the other
//! while the book is unchanged. A row says the move and its page, the PGN's move and the game that
//! plays it, and has the user's choice (**Use the PGN's move** or **Keep the book's move**, kept with
//! the PGN as the Text tab's menu keeps it; **Undo** takes it back) and **Show in PDF**, which closes the dialog. Two boxes
//! leave out the rows to review or those decided; **Save the list…** writes the rows shown.

use std::sync::Arc;

use egui::RichText;
use pdfcraft_engine::DocId;
use pdfcraft_engine::chess::conflicts::{self, Conflict};
use pdfcraft_engine::chess::pdfcraft_chessvision::doc::ChessDoc;
use pdfcraft_engine::chess::reference_store::Choice;

use crate::PdfCraftApp;
use crate::chess_errata_ui::ReadKey;

/// The conflicts of a book read.
pub(crate) struct BookConflicts {
    key: ReadKey,
    read: Arc<ChessDoc>,
    /// Pages with no text to read (no glyph model, say): the list knows nothing of them.
    unread: usize,
    /// Every row, in reading order.
    rows: Vec<Conflict>,
    review: bool,
    decided: bool,
    /// The dialog is shown.
    open: bool,
}

impl BookConflicts {
    /// The book as read and its pages without text, when it was read as `key`.
    pub(crate) fn reading(&self, key: &ReadKey) -> Option<(Arc<ChessDoc>, usize)> {
        (self.key == *key).then(|| (self.read.clone(), self.unread))
    }

    fn shows(&self, c: &Conflict) -> bool {
        if c.choice.is_some() { self.decided } else { self.review }
    }
}

/// What was clicked in a row.
enum Clicked {
    Show,
    /// The choice made, or `None` to undo it.
    Choose(Option<Choice>),
}

impl PdfCraftApp {
    /// The book was read as `key` (`unread` pages without text): show its conflicts.
    pub(crate) fn show_book_conflicts(&mut self, key: ReadKey, read: Arc<ChessDoc>, unread: usize) {
        self.chess.conflicts = Some(BookConflicts { key, read, unread, rows: Vec::new(), review: true, decided: true, open: true });
        self.make_conflict_rows();
    }

    /// Show again the conflicts read as `key`; `false` when there are none.
    pub(crate) fn reopen_book_conflicts(&mut self, key: &ReadKey) -> bool {
        let Some(list) = self.chess.conflicts.as_mut().filter(|c| c.key == *key) else { return false };
        list.open = true;
        self.make_conflict_rows();
        true
    }

    /// The rows of the book read, with the choices made until now, here or in the Text tab.
    fn make_conflict_rows(&mut self) {
        let Some(list) = self.chess.conflicts.as_mut() else { return };
        list.rows = match self.session.chess_book_pgn(list.key.doc) {
            Some(pgn) => conflicts::conflicts(&list.read, &pgn.index, &pgn.decisions),
            None => Vec::new(),
        };
    }

    /// Keep `choice` (`None`: undo the one made) for row `i` of the list.
    fn choose_conflict(&mut self, list: &BookConflicts, i: usize, choice: Option<Choice>) {
        let Some(at) = list.rows.get(i).map(|c| c.row.at) else { return };
        let Some(m) = at.find(&list.read) else { return };
        let page = list.read.pages.iter().find(|p| p.index == at.page);
        self.keep_book_decision(list.key.doc, page, at, m.san.clone(), m.read_san().to_owned(), choice);
    }

    /// Save the list…: the rows shown.
    fn save_book_conflicts(&mut self, list: &BookConflicts) {
        let Some((labels, title)) = self.book_table_names(list.key.doc, &list.read) else { return };
        let rows: Vec<Conflict> = list.rows.iter().filter(|c| list.shows(c)).cloned().collect();
        let table = crate::chess_table_file::TableFile {
            csv: conflicts::to_csv(&rows, &labels),
            markdown: conflicts::to_markdown(&rows, &labels, &title),
            rows: rows.len(),
            saved: tl!("Conflicts saved to {path}: {n}."),
        };
        self.save_book_table(table, "chess-conflicts", tl!("Save the list…"), format!("{title}.conflicts.csv"));
    }
}

/// The height of a row: the move and its page, the PGN's move, and the choice.
const ROW: f32 = 84.0;

/// The book's conflicts with its PGN, a dialog: the two boxes, the rows, then Save the list… or
/// Close (Esc, a click outside).
pub(crate) fn prompt(app: &mut PdfCraftApp, ctx: &egui::Context) {
    // The document was closed: what was read of it goes too.
    if app.chess.conflicts.as_ref().is_some_and(|c| app.session.get(c.key.doc).is_none()) {
        app.chess.conflicts = None;
    }
    // Shown over the document it is about, not over another one the user went to meanwhile.
    let active = app.active_ids().map(|(_, id)| id);
    let Some(mut list) = app.chess.conflicts.take_if(|c| c.open && Some(c.key.doc) == active) else { return };
    let t = crate::theme::Tokens::get(ctx);
    let (mut save, mut close, mut clicked) = (false, false, None);
    let shown = crate::widgets::show_titled_modal(ctx, "chess-conflicts", tl!("Conflicts with the book's PGN"), |ui| {
        // Wide enough for the two choices and Undo in the language with the longest (Greek).
        ui.set_max_width(550.0);
        let decided = list.rows.iter().filter(|c| c.choice.is_some()).count();
        let review = list.rows.len().saturating_sub(decided);
        ui.horizontal_wrapped(|ui| {
            let counted = |text: &str, n: usize| crate::i18n::fmt(text, &[("n", &crate::i18n::number(n))]);
            ui.add(crate::widgets::checkbox(&mut list.review, counted(tl!("To review ({n})"), review)));
            ui.add(crate::widgets::checkbox(&mut list.decided, counted(tl!("Decided ({n})"), decided)));
        });
        if list.unread > 0 {
            ui.label(RichText::new(crate::i18n::fmt(tl!("Pages with no text to read: {n}"), &[("n", &list.unread.to_string())])).color(t.text_muted));
        }
        ui.add_space(6.0);
        let rows: Vec<usize> = list.rows.iter().enumerate().filter(|(_, c)| list.shows(c)).map(|(i, _)| i).collect();
        if list.rows.is_empty() {
            ui.label(RichText::new(tl!("No move of the book is in conflict with its PGN.")).color(t.text_muted));
        } else {
            egui::ScrollArea::vertical().max_height(360.0).auto_shrink([false, true]).show_rows(ui, ROW, rows.len(), |ui, range| {
                for i in rows.get(range).unwrap_or_default() {
                    let Some(c) = list.rows.get(*i) else { continue };
                    if let Some(what) = row(app, ui, &t, list.key.doc, *i, c) {
                        clicked = Some((*i, what));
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
    let mut chosen = false;
    if save {
        app.save_book_conflicts(&list);
    } else if let Some((i, what)) = clicked {
        match what {
            Clicked::Show => {
                if let Some(c) = list.rows.get(i) {
                    app.show_read_move(list.key.doc, &list.read, c.row.at);
                }
                list.open = false;
            }
            Clicked::Choose(choice) => {
                app.choose_conflict(&list, i, choice);
                chosen = true;
            }
        }
    } else if close || shown.should_close() {
        list.open = false;
    }
    app.chess.conflicts = Some(list);
    if chosen {
        // As kept: a choice that could not be written is not shown as made.
        app.make_conflict_rows();
    }
}

/// One conflict: its page, the move as printed and Show in PDF, over the PGN's move and its game,
/// over the choice. What was clicked in it.
fn row(app: &PdfCraftApp, ui: &mut egui::Ui, t: &crate::theme::Tokens, doc: DocId, i: usize, c: &Conflict) -> Option<Clicked> {
    let head = crate::chess_errata_ui::place_and_move(app, doc, &c.row);
    let mut detail = crate::chess_errata_ui::said(&c.row, &c.row.expected);
    if !c.game.is_empty() {
        detail = format!("{detail} · {}", c.game);
    }
    if c.row.ocr {
        detail = format!("{detail} · {}", tl!("page read by OCR"));
    }
    let mut clicked = None;
    ui.push_id(("chess-conflict", i), |ui| {
        ui.allocate_ui(egui::vec2(ui.available_width(), ROW), |ui| {
            ui.set_min_height(ROW - 4.0);
            ui.spacing_mut().item_spacing.y = 2.0;
            ui.horizontal(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let show = crate::widgets::pill_button(ui, tl!("Show in PDF"), false);
                    let name = format!("{}, {head}, {detail}", tl!("Show in PDF"));
                    show.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &name));
                    if show.clicked() {
                        clicked = Some(Clicked::Show);
                    }
                    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        ui.add(egui::Label::new(RichText::new(&head).strong()).truncate());
                    });
                });
            });
            ui.add(egui::Label::new(RichText::new(&detail).small().color(t.text_muted)).truncate()).on_hover_text(&detail);
            ui.horizontal(|ui| {
                for (choice, label) in [(Choice::Pgn, tl!("Use the PGN's move")), (Choice::Book, tl!("Keep the book's move"))] {
                    let selected = c.choice == Some(choice);
                    let radio = ui.add(crate::widgets::radio(selected, label));
                    // Said with its move: the rows' choices are named alike.
                    let name = format!("{label}, {head}");
                    radio.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, selected, &name));
                    if radio.clicked() && !selected {
                        clicked = Some(Clicked::Choose(Some(choice)));
                    }
                }
                if c.choice.is_some() {
                    let undo = ui.button(tl!("Undo"));
                    let name = format!("{}, {head}", tl!("Undo the choice"));
                    undo.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &name));
                    if undo.clicked() {
                        clicked = Some(Clicked::Choose(None));
                    }
                }
            });
        });
    });
    clicked
}
