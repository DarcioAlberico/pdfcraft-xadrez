//! Chess ▸ Make the book's bookmarks… (plan A9-N6, finding A8-13): the book's outline from its
//! reading, shown before it is made, then made in one step Edit ▸ Undo takes back. The tool
//! `chess_bookmarks` does the same without the interface.
//!
//! The whole book is read first, a long job like Export ([`PdfCraftApp::read_book_for_bookmarks`]).
//! The preview, a dialog, shows the tree the engine makes of it
//! ([`pdfcraft_engine::chess::pdfcraft_chessvision::doc::bookmarks::outline`]): the chapters (the
//! book's headings), the games whose header names both players (numbered and titled as an index
//! prints them) and the exercises (the diagrams a caption numbers), games and exercises under the
//! chapter before them. The kinds can be left out and the bookmark that holds them named (the
//! interface's "Chess" and "Exercise" are in its language). **Add the bookmarks** makes a new
//! first bookmark holding the tree (`Edit::AddBookmarkTree`, "Add chess bookmarks" in Undo); the
//! bookmarks there stay, but for the tree made before: a box, shown when there is one and on by
//! default, replaces it where it stands. **Save the index of games…** writes the book's games
//! (players, event, date, result, ECO, page) as CSV or Markdown, by the name's extension, and
//! leaves the dialog open. A document that doesn't allow assembling refuses it with the engine's
//! reason, as every bookmark edit.

use egui::RichText;
use pdfcraft_engine::DocId;
use pdfcraft_engine::chess::pdfcraft_chessvision::doc::bookmarks::{self, BookEntry, EntryKind, Include, IndexRow, MAX_TITLE_CHARS};
use pdfcraft_engine::chess::pdfcraft_chessvision::doc::{ChessDoc, PageLabel};

use crate::PdfCraftApp;

/// The bookmarks of a book read, shown before they are made.
pub(crate) struct BookmarksPreview {
    doc: DocId,
    /// The document's edit generation when it was read: the bookmarks go to the pages read.
    generation: u64,
    read: ChessDoc,
    include: Include,
    /// The name of the bookmark that holds them.
    title: String,
    /// The book has bookmarks made here before.
    made_before: bool,
    /// Replace them, rather than add a second tree.
    replace: bool,
    /// The outline for `include`, made again when it changes.
    entries: Vec<BookEntry>,
    /// The index of the book's games, whatever `include` leaves out.
    index: Vec<IndexRow>,
}

impl BookmarksPreview {
    fn new(doc: DocId, generation: u64, read: ChessDoc, made_before: bool) -> BookmarksPreview {
        let include = Include::default();
        let entries = bookmarks::outline(&read, include, tl!("Exercise"));
        let index = bookmarks::game_index(&read);
        BookmarksPreview { doc, generation, read, include, title: tl!("Chess").to_owned(), made_before, replace: true, entries, index }
    }

    fn count(&self, kind: EntryKind) -> usize {
        self.entries.iter().filter(|e| e.kind == kind).count()
    }
}

impl PdfCraftApp {
    /// The whole book `doc` was read for document `id`'s bookmarks: show them before they are made.
    pub(crate) fn preview_book_bookmarks(&mut self, id: DocId, doc: ChessDoc) {
        let Some(generation) = self.session.get(id).map(pdfcraft_engine::Document::edit_generation) else { return };
        self.chess.bookmarks = Some(BookmarksPreview::new(id, generation, doc, self.session.chess_bookmark_trees(id) > 0));
    }

    /// Make the bookmarks `preview` shows, in one step of the document's history.
    fn add_book_bookmarks(&mut self, preview: &BookmarksPreview) {
        // The document changed meanwhile: its pages are not the ones read.
        if self.session.get(preview.doc).map(pdfcraft_engine::Document::edit_generation) != Some(preview.generation) {
            return self.inform(tl!("The document changed since it was read: make its bookmarks again.").to_string());
        }
        let entries: Vec<pdfcraft_engine::OutlineEntry> = preview
            .entries
            .iter()
            .filter_map(|e| {
                Some(pdfcraft_engine::OutlineEntry {
                    level: e.level,
                    title: e.title.clone(),
                    page: usize::try_from(e.page).ok()?,
                    element: None,
                    left: None,
                    top: None,
                })
            })
            .collect();
        let n = entries.len();
        let title = preview.title.trim().chars().take(MAX_TITLE_CHARS).collect::<String>();
        let title = if title.is_empty() { tl!("Chess").to_owned() } else { title };
        let replaced = preview.made_before && preview.replace;
        let edit = pdfcraft_engine::Edit::AddBookmarkTree { title: title.clone(), entries, replace: preview.replace };
        // On the document it was read from, shown or not.
        let applied = if self.active_ids().map(|(_, id)| id) == Some(preview.doc) {
            let ctx = self.ctx.clone().unwrap_or_default();
            self.apply_edit(&ctx, edit)
        } else {
            match self.session.apply(preview.doc, edit) {
                Ok(()) => true,
                Err(e) => {
                    self.post_error(e.to_string());
                    false
                }
            }
        };
        if applied {
            let text = if replaced {
                tl!("Bookmarks made again under “{title}”: {n}. Undo brings the earlier ones back.")
            } else {
                tl!("Bookmarks added under “{title}”: {n}. Undo takes them away.")
            };
            self.inform(crate::i18n::fmt(text, &[("title", &title), ("n", &n.to_string())]));
        }
    }
}

/// The index of a book's games, ready to be written in the format the file's name asks for.
struct GamesIndex {
    rows: Vec<IndexRow>,
    /// The pages as the book numbers them, by page index.
    labels: Vec<String>,
    /// The document's name, for the Markdown's heading.
    title: String,
}

impl GamesIndex {
    /// Markdown for a name ending in `.md` or `.markdown`; else CSV, with the byte order mark
    /// Excel needs to read its accents.
    fn bytes(&self, path: &std::path::Path) -> Vec<u8> {
        let markdown = path.extension().is_some_and(|e| e.eq_ignore_ascii_case("md") || e.eq_ignore_ascii_case("markdown"));
        if markdown {
            return bookmarks::index_markdown(&self.rows, &self.labels, &self.title).into_bytes();
        }
        [pdfcraft_engine::chess::pdfcraft_chess::pgn::BOM, bookmarks::index_csv(&self.rows, &self.labels).as_bytes()].concat()
    }
}

impl PdfCraftApp {
    /// Save the index of games…: ask where (a download on the web), then write it there.
    fn save_games_index(&mut self, preview: &BookmarksPreview) {
        if !self.may_copy(preview.doc) {
            return;
        }
        let Some(doc) = self.session.get(preview.doc) else { return };
        let labels: Vec<String> = doc.info.pages.iter().map(|p| p.label.clone()).collect();
        let title = doc.name.trim_end_matches(".pdf").trim_end_matches(".PDF").to_owned();
        let name = format!("{title}.games.csv");
        let index = GamesIndex { rows: preview.index.clone(), labels: PageLabel::with_folios(&labels, &preview.read), title };
        #[cfg(not(target_arch = "wasm32"))]
        {
            let dialog = craft::host::PickRequest::save("chess-games-index")
                .title(tl!("Save the index of games…").to_string())
                .filter("CSV", &["csv"])
                .filter("Markdown", &["md"])
                .file_name(name);
            self.pick_first(dialog, None, move |app, _, path| app.write_games_index(&index, &path));
        }
        #[cfg(target_arch = "wasm32")]
        self.write_games_index(&index, std::path::Path::new(&name));
    }

    /// Write `index` to `path` (a download on the web), and say so.
    fn write_games_index(&mut self, index: &GamesIndex, path: &std::path::Path) {
        let shown = path.display().to_string();
        match self.host.files().write(path, &index.bytes(path), craft::host::WriteIntent::SaveAs) {
            Ok(_) => {
                self.inform(crate::i18n::fmt(tl!("Index of games saved to {path}: {n}."), &[("path", &shown), ("n", &index.rows.len().to_string())]))
            }
            Err(e) => self.post_error_fmt("Couldn't write {name}: {e}", &[("name", &shown), ("e", &e.to_string())]),
        }
    }
}

/// The preview of the book's bookmarks, a dialog: the kinds, the bookmark's name and the tree,
/// then Add the bookmarks or Cancel (Esc, a click outside).
pub(crate) fn prompt(app: &mut PdfCraftApp, ctx: &egui::Context) {
    let Some(mut preview) = app.chess.bookmarks.take() else { return };
    // The document was closed meanwhile.
    if app.session.get(preview.doc).is_none() {
        return;
    }
    let t = crate::theme::Tokens::get(ctx);
    let mut answer = None;
    let mut save_index = false;
    let shown = crate::widgets::show_titled_modal(ctx, "chess-bookmarks", tl!("The book's bookmarks"), |ui| {
        ui.set_max_width(520.0);
        let counts = crate::i18n::fmt(
            tl!("Chapters: {chapters} · Games: {games} · Exercises: {exercises}"),
            &[
                ("chapters", &preview.count(EntryKind::Chapter).to_string()),
                ("games", &preview.count(EntryKind::Game).to_string()),
                ("exercises", &preview.count(EntryKind::Exercise).to_string()),
            ],
        );
        ui.label(counts);
        let before = preview.include;
        ui.horizontal_wrapped(|ui| {
            ui.add(crate::widgets::checkbox(&mut preview.include.chapters, tl!("Chapters")));
            ui.add(crate::widgets::checkbox(&mut preview.include.games, tl!("Games")));
            ui.add(crate::widgets::checkbox(&mut preview.include.exercises, tl!("Exercises")));
        });
        if preview.include != before {
            preview.entries = bookmarks::outline(&preview.read, preview.include, tl!("Exercise"));
        }
        ui.horizontal(|ui| {
            let label = ui.label(tl!("Title of the bookmark"));
            ui.add(crate::widgets::line(&mut preview.title).desired_width(240.0).char_limit(MAX_TITLE_CHARS)).labelled_by(label.id);
        });
        if preview.made_before {
            ui.add(crate::widgets::checkbox(&mut preview.replace, tl!("Replace the chess bookmarks made before")));
        }
        ui.add_space(6.0);
        if preview.entries.is_empty() {
            ui.label(RichText::new(tl!("No chapter, game or exercise was found in the book.")).color(t.text_muted));
        } else {
            egui::ScrollArea::vertical().max_height(320.0).auto_shrink([false, true]).show(ui, |ui| {
                for e in &preview.entries {
                    ui.horizontal(|ui| {
                        ui.add_space(16.0 * f32::from(e.level.saturating_sub(1)));
                        // The page as the book numbers it (plan A9-T2b).
                        let page = usize::try_from(e.page).map(|p| app.page_label_in(preview.doc, p)).unwrap_or_default();
                        ui.label(&e.title);
                        ui.label(RichText::new(page).color(t.text_muted));
                    });
                }
            });
        }
        ui.add_space(10.0);
        ui.horizontal_wrapped(|ui| {
            let add = ui.add_enabled_ui(!preview.entries.is_empty(), |ui| crate::widgets::pill_button(ui, tl!("Add the bookmarks"), false)).inner;
            if add.clicked() {
                answer = Some(true);
            }
            // Only a file: the dialog stays, for the bookmarks.
            let index = ui.add_enabled_ui(!preview.index.is_empty(), |ui| crate::widgets::pill_button(ui, tl!("Save the index of games…"), false));
            save_index = index.inner.clicked();
            // The keyboard starts on the answer that changes nothing.
            let cancel = crate::widgets::pill_button(ui, tl!("Cancel"), true);
            crate::widgets::dialog_focus(&cancel);
            if cancel.clicked() {
                answer = Some(false);
            }
        });
    });
    if save_index {
        app.save_games_index(&preview);
    } else if answer.is_none() && shown.should_close() {
        answer = Some(false);
    }
    match answer {
        Some(true) => app.add_book_bookmarks(&preview),
        Some(false) => {}
        None => app.chess.bookmarks = Some(preview),
    }
}
