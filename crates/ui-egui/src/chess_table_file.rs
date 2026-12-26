//! A table made of a book's reading (its index of games, its errata) saved as a file: CSV or
//! Markdown, by the extension of the name chosen.

use std::path::Path;

use pdfcraft_engine::DocId;
use pdfcraft_engine::chess::pdfcraft_chess::pgn::BOM;
use pdfcraft_engine::chess::pdfcraft_chessvision::doc::{ChessDoc, PageLabel};

use crate::PdfCraftApp;

/// A table ready to be written in the format the file's name asks for.
pub(crate) struct TableFile {
    pub csv: String,
    pub markdown: String,
    /// How many rows it has, said once it is saved.
    pub rows: usize,
    /// What is said once it is saved, with `{path}` and `{n}`.
    pub saved: &'static str,
}

impl TableFile {
    /// Markdown for a name ending in `.md` or `.markdown`; else CSV, with the byte order mark
    /// Excel needs to read its accents.
    fn bytes(&self, path: &Path) -> Vec<u8> {
        let markdown = path.extension().is_some_and(|e| e.eq_ignore_ascii_case("md") || e.eq_ignore_ascii_case("markdown"));
        if markdown { self.markdown.clone().into_bytes() } else { [BOM, self.csv.as_bytes()].concat() }
    }
}

impl PdfCraftApp {
    /// What a table of document `id`, read as `read`, needs: its pages as the book numbers them,
    /// by page index, and its name without `.pdf`. `None`, and said, when it may not be copied.
    pub(crate) fn book_table_names(&mut self, id: DocId, read: &ChessDoc) -> Option<(Vec<String>, String)> {
        if !self.may_copy(id) {
            return None;
        }
        let doc = self.session.get(id)?;
        let labels: Vec<String> = doc.info.pages.iter().map(|p| p.label.clone()).collect();
        let title = doc.name.trim_end_matches(".pdf").trim_end_matches(".PDF").to_owned();
        Some((PageLabel::with_folios(&labels, read), title))
    }

    /// Ask where to save `table` (a download on the web), in a dialog `key` titled `title` that
    /// offers `name`, then write it there.
    pub(crate) fn save_book_table(&mut self, table: TableFile, key: &'static str, title: &str, name: String) {
        #[cfg(not(target_arch = "wasm32"))]
        {
            let dialog =
                craft::host::PickRequest::save(key).title(title.to_owned()).filter("CSV", &["csv"]).filter("Markdown", &["md"]).file_name(name);
            self.pick_first(dialog, None, move |app, _, path| app.write_book_table(&table, &path));
        }
        #[cfg(target_arch = "wasm32")]
        {
            let _ = (key, title);
            self.write_book_table(&table, Path::new(&name));
        }
    }

    /// Write `table` to `path` (a download on the web), and say so.
    fn write_book_table(&mut self, table: &TableFile, path: &Path) {
        let shown = path.display().to_string();
        match self.host.files().write(path, &table.bytes(path), craft::host::WriteIntent::SaveAs) {
            Ok(_) => self.inform(crate::i18n::fmt(table.saved, &[("path", &shown), ("n", &table.rows.to_string())])),
            Err(e) => self.post_error_fmt("Couldn't write {name}: {e}", &[("name", &shown), ("e", &e.to_string())]),
        }
    }
}
