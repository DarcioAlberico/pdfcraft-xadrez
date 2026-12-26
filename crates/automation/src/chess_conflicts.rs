//! The conflicts with the book's PGN as tools: `chess_conflicts` reads the pages as `chess_document`
//! does, links them to the book's PGN and lists every move the PGN plays from another position
//! (`pdfcraft_engine::chess::conflicts`), with the user's choice where one was made; as rows to go
//! through, or as CSV or Markdown, inline or to a file confined to `--root`.
//! `chess_reference_decide` keeps or undoes a choice for one of them, as the app's menu and list do.

use pdfcraft_engine::DocId;
use pdfcraft_engine::chess::conflicts::{self, Conflict};
use pdfcraft_engine::chess::document::ChessDocument;
use pdfcraft_engine::chess::pdfcraft_chess::pgn;
use pdfcraft_engine::chess::pdfcraft_chess::san::Lang;
use pdfcraft_engine::chess::pdfcraft_chessvision::doc::reference;
use pdfcraft_engine::chess::pdfcraft_chessvision::doc::{MoveAt, PageLabel};
use pdfcraft_engine::chess::reference_store::{Choice, Decision, Decisions};
use serde_json::{Value, json};

use crate::{Args, Automation, Result, failed};

/// The pages read and linked to the book's PGN.
struct Linked {
    read: ChessDocument,
    pgn: crate::chess_reference::BookPgn,
    /// `corrections`, `reference` and `reference_kept` of the reply.
    corrections: Value,
    reference: Value,
    kept: Value,
}

/// A conflict as the replies give it: its place as `chess_reference_decide` takes it (the page from
/// 1), the move as printed and the PGN's, and the choice made.
fn row(c: &Conflict, labels: &[String]) -> Value {
    let e = &c.row;
    json!({
        "page": u64::from(e.at.page).saturating_add(1),
        "page_label": PageLabel::of(labels, e.at.page).to_string(),
        "block": e.at.block,
        "inline": e.at.inline,
        "move": e.number,
        "printed": e.printed,
        "pgn_move": e.expected,
        "game": c.game,
        "detail": e.detail,
        "read_from": if e.ocr { "ocr" } else { "text" },
        "choice": c.choice.map(Choice::name),
    })
}

impl Automation {
    /// The pages asked, read and linked to the book's PGN; refused when there is none.
    fn read_linked(&mut self, a: &Args, id: DocId) -> Result<Linked> {
        let settings = self.chess_settings(a)?;
        let pages = if a.opt_ints("pages")?.is_some() { self.pages(a, "pages")? } else { Vec::new() };
        let lang = match a.opt_str("lang")? {
            None => None,
            Some(tag) => Some(Lang::from_tag(tag).ok_or_else(|| Args::wrong("lang", "a piece-letter language such as en, de, pt or fr"))?),
        };
        let (pgn, kept) = self.book_pgn(a, id)?;
        // Before the pages are read, which takes long.
        let pgn = pgn.ok_or_else(|| failed("no book's PGN is kept for the document (chess_reference_set keeps one)"))?;
        let (seed, _) = self.cipher_args(a)?;
        let ocr = crate::chess::ocr_options(a)?.with_book(seed.as_ref());
        let loaded = self.use_store_corrections(a, id)?;
        let mut read = self.session.chess_document_with(id, &pages, &settings, lang, &ocr).map_err(failed)?;
        let linked = reference::link(&mut read.doc, &pgn.index);
        let corrections = crate::chess_corrections::corrections_reply(loaded, &read);
        let reference = crate::chess::reference_reply(&pgn.shown, &pgn.index, &linked);
        Ok(Linked { read, pgn, corrections, reference, kept })
    }

    /// `chess_conflicts`: the moves of the pages read in conflict with the book's PGN.
    pub(crate) fn chess_conflicts(&mut self, a: &Args) -> Result<Value> {
        // Some(markdown): a table; as rows by default, but to a file.
        let table = match a.opt_str("format")? {
            Some("csv") => Some(false),
            Some("markdown") => Some(true),
            None | Some("rows") => None,
            Some(_) => return Err(Args::wrong("format", "\"rows\", \"csv\" or \"markdown\"")),
        };
        let only = match a.opt_str("show")? {
            None | Some("all") => None,
            Some("review") => Some(false),
            Some("decided") => Some(true),
            Some(_) => return Err(Args::wrong("show", "\"all\", \"review\" or \"decided\"")),
        };
        // Resolved before reading, so a path outside the root costs nothing.
        let out = a.opt_str("out")?.map(|p| self.resolve(p, true).map(|r| (p.to_owned(), r))).transpose()?;
        let id = self.doc(a)?.id;
        if let Some((_, path)) = &out {
            let inputs = self.input_paths(a)?;
            self.check_outputs(a, &[("out", path.as_path())], &inputs.iter().map(|p| p.as_path()).collect::<Vec<_>>())?;
        }
        let title = match a.opt_str("title")? {
            Some(t) => t.to_owned(),
            None => self.doc(a)?.name.trim_end_matches(".pdf").to_owned(),
        };
        let bom = a.opt_bool("bom")?.unwrap_or(false);
        let l = self.read_linked(a, id)?;
        let all = conflicts::conflicts(&l.read.doc, &l.pgn.index, &l.pgn.decisions);
        let decided = all.iter().filter(|c| c.choice.is_some()).count();
        let review = all.len().saturating_sub(decided);
        let rows: Vec<Conflict> = all.into_iter().filter(|c| only.is_none_or(|d| c.choice.is_some() == d)).collect();
        // As the book numbers its pages: its /PageLabels, else the numbers it prints (plan A9-L1b).
        let labels: Vec<String> = self.doc(a)?.info.pages.iter().map(|p| p.label.clone()).collect();
        let labels = PageLabel::with_folios(&labels, &l.read.doc);
        let mut result = json!({
            "rows": rows.len(),
            "review": review,
            "decided": decided,
            "pages": l.read.doc.pages.len(),
            "needs_ocr": crate::chess::needs_ocr_reply(&l.read.needs_ocr),
            "notes": crate::chess::notes_reply(&l.read.notes),
            "corrections": l.corrections,
            "reference": l.reference,
            "reference_kept": l.kept,
        });
        let markdown = match (table, &out) {
            (None, None) => {
                result["conflicts"] = rows.iter().map(|c| row(c, &labels)).collect();
                return Ok(result);
            }
            (table, _) => table.unwrap_or(false),
        };
        let text = if markdown { conflicts::to_markdown(&rows, &labels, &title) } else { conflicts::to_csv(&rows, &labels) };
        result["format"] = json!(if markdown { "markdown" } else { "csv" });
        match out {
            Some((shown, path)) => {
                let bytes = if bom && !markdown { [pgn::BOM, text.as_bytes()].concat() } else { text.into_bytes() };
                crate::write_atomic(&path, &bytes)?;
                result["out"] = json!(shown);
                result["bytes"] = json!(bytes.len());
            }
            None => result["text"] = json!(text),
        }
        Ok(result)
    }

    /// `chess_reference_decide`: keep the choice for a move in conflict with the book's PGN, or undo it.
    pub(crate) fn chess_reference_decide(&mut self, a: &Args) -> Result<Value> {
        let choice = match a.str("choice")? {
            "none" => None,
            name => Some(Choice::from_name(name).ok_or_else(|| Args::wrong("choice", "\"book\", \"pgn\" or \"none\""))?),
        };
        let store = self.reference_store(a)?;
        let id = self.doc(a)?.id;
        self.may_keep(a, id)?;
        let place = |key: &str| a.int(key).and_then(|n| u32::try_from(n).map_err(|_| Args::wrong(key, "a place chess_conflicts gave")));
        let page = place("page")?.checked_sub(1).ok_or_else(|| Args::wrong("page", "a page number, from 1"))?;
        let at = MoveAt { page, block: place("block")?, inline: place("inline")? };
        let l = self.read_linked(a, id)?;
        let doc = &l.read.doc;
        // Only a move in conflict: a choice elsewhere would be kept and never shown.
        let conflict = conflicts::conflicts(doc, &l.pgn.index, &Decisions::default()).into_iter().find(|c| c.row.at == at);
        let (Some(conflict), Some(m)) = (conflict, at.find(doc)) else {
            return Err(failed(
                "no move in conflict with the book's PGN is there on the pages read: take page, block and inline from chess_conflicts, called with the same pages, lang and ocr",
            ));
        };
        let pgn_san = conflict.row.pgn.and_then(|n| l.pgn.index.san(n)).unwrap_or_default().to_owned();
        let read = doc.pages.iter().find(|p| p.index == at.page).ok_or_else(|| failed("the page was not read"))?;
        let (keys, pages) = self.reference_keys(id)?;
        let now = crate::chess_reference::now();
        let (undone, kept) = match choice {
            Some(choice) => {
                let decision = Decision::new(at, m.san.clone(), m.read_san().to_owned(), pgn_san, choice).made_at(now).placed_on(read);
                (false, store.decide(&keys, pages, decision, Some(read)).map_err(failed)?)
            }
            None => store.undo(&keys, pages, read, at, now).map_err(failed)?,
        };
        Ok(json!({
            "page": u64::from(at.page).saturating_add(1),
            "block": at.block,
            "inline": at.inline,
            "printed": conflict.row.printed,
            "pgn_move": conflict.row.expected,
            "choice": choice.map(Choice::name),
            "undone": undone,
            "decisions": kept.file.decisions.len(),
            "file": kept.name,
        }))
    }
}
