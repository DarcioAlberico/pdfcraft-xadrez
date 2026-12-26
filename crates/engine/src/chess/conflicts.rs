//! The conflicts of a whole book with its PGN: each move the book's reader played to a position the
//! PGN does not have, and which the PGN plays from another one
//! ([`LinkKind::Conflict`](pdfcraft_chessvision::doc::reference::LinkKind)), with the user's choice
//! there when one was made ([`super::reference_store::Decision`]). The Text tab shows them a page at a
//! time; this is their list, for the app's dialog and the tool `chess_conflicts`, and its table to
//! save.

use std::fmt::Write as _;

use pdfcraft_chessvision::doc::errata::{self, Erratum, csv_field};
use pdfcraft_chessvision::doc::markdown::esc;
use pdfcraft_chessvision::doc::reference::ReferenceIndex;
use pdfcraft_chessvision::doc::{ChessDoc, MoveAt, PageLabel};

use super::reference_store::{Choice, Decisions};

/// A move in conflict with the book's PGN.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Conflict {
    /// Its place, the move as printed, the PGN's move with its number, and what differs.
    pub row: Erratum,
    /// The PGN's game that plays it, by its name in the index (empty when it has none).
    pub game: String,
    /// What the user chose there; `None` while it is to review.
    pub choice: Option<Choice>,
}

impl Choice {
    /// The choice's name in the tables and in the tools.
    pub fn name(self) -> &'static str {
        match self {
            Choice::Book => "book",
            Choice::Pgn => "pgn",
        }
    }

    /// The choice named `name` ([`Choice::name`]).
    pub fn from_name(name: &str) -> Option<Choice> {
        [Choice::Book, Choice::Pgn].into_iter().find(|c| c.name() == name)
    }
}

/// The conflicts of `doc` with the PGN `index` it was linked to, in reading order, with the choices
/// of `decisions`.
pub fn conflicts(doc: &ChessDoc, index: &ReferenceIndex, decisions: &Decisions) -> Vec<Conflict> {
    let chosen: Vec<(MoveAt, Choice)> = doc.pages.iter().flat_map(|p| decisions.on_page(p).found).collect();
    errata::pgn_conflicts(doc, index)
        .into_iter()
        .map(|row| Conflict {
            game: row.pgn.and_then(|n| index.games().get(n.game)).map(|g| g.name.clone()).unwrap_or_default(),
            choice: chosen.iter().find(|(at, _)| *at == row.at).map(|(_, c)| *c),
            row,
        })
        .collect()
}

/// The fields of a row, in the order of the tables' columns.
fn fields(c: &Conflict, labels: &[String]) -> [String; 9] {
    let e = &c.row;
    [
        u64::from(e.at.page).saturating_add(1).to_string(),
        PageLabel::of(labels, e.at.page).to_string(),
        e.number.clone(),
        e.printed.clone(),
        e.expected.clone(),
        c.game.clone(),
        e.detail.clone(),
        (if e.ocr { "ocr" } else { "text" }).to_owned(),
        c.choice.map(Choice::name).unwrap_or_default().to_owned(),
    ]
}

/// `conflicts` as CSV (RFC 4180: a header, then a row each, lines ended by CR LF): `page` (the PDF's,
/// from 1), `page_label` (as the book numbers it, `labels` by page index), `move` (the move's
/// number in its game), `printed`, `pgn_move` (with its number there), `game`, `detail`,
/// `read_from` (`text` or `ocr`) and `choice` (`book`, `pgn`, or empty while it is to review).
pub fn to_csv(conflicts: &[Conflict], labels: &[String]) -> String {
    let mut out = String::from("page,page_label,move,printed,pgn_move,game,detail,read_from,choice\r\n");
    for c in conflicts {
        out.push_str(&fields(c, labels).map(|f| csv_field(&f)).join(","));
        out.push_str("\r\n");
    }
    out
}

/// `conflicts` as a Markdown document titled `title`: a table of the columns of [`to_csv`], its
/// cells escaped so they stay text; a line saying there are none when there are none.
pub fn to_markdown(conflicts: &[Conflict], labels: &[String], title: &str) -> String {
    let mut out = format!("# Conflicts with the book's PGN: {}\n\n", esc(title));
    if conflicts.is_empty() {
        out.push_str("No conflicts found.\n");
        return out;
    }
    out.push_str("| Page | Printed page | Move | Printed | PGN's move | Game | Detail | Read from | Choice |\n");
    out.push_str("|---:|---|---|---|---|---|---|---|---|\n");
    for c in conflicts {
        let _ = writeln!(out, "| {} |", fields(c, labels).map(|f| esc(&f)).join(" | "));
    }
    out
}
