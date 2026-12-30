//! What the moves printed after a diagram say of its board, for the Diagram tab.
//!
//! A diagram whose reading did not pass the gate may have been read right elsewhere in the book,
//! and the moves after it say so (`ReviewFlag::BoardFromMoves`). The Text tab reads one page, where
//! the diagram's other print seldom is; a reading of the whole book (its bookmarks, its errata, its
//! conflicts) finds the rest, so what the last one found is kept here for the session.

use std::collections::BTreeMap;

use pdfcraft_engine::DocId;
use pdfcraft_engine::chess::pdfcraft_chessvision::doc::{Block, ChessDoc, ReviewFlag};
use pdfcraft_engine::chess::{DiagramAt, ScanStamp};

use crate::chess_reference_ui::{SuggestedBy, Suggestion};
use crate::chess_ui::{ChessResults, ChessState, same_pieces};

/// A board the moves told, and the reading it is told of.
#[derive(Clone, Debug)]
struct Told {
    read: String,
    suggestion: Suggestion,
}

/// The boards the moves told in one reading of a document, and the document's state then.
#[derive(Clone, Debug)]
pub(crate) struct ToldBoards {
    stamp: ScanStamp,
    boards: BTreeMap<DiagramAt, Told>,
}

impl ToldBoards {
    /// Those of `doc`, read of the document in state `stamp`.
    pub(crate) fn of(doc: &ChessDoc, stamp: ScanStamp) -> ToldBoards {
        let mut boards = BTreeMap::new();
        for page in &doc.pages {
            for block in &page.blocks {
                let Block::Diagram(d) = block else { continue };
                // The book's own PGN settled the diagram: nothing to suggest.
                let Some(reading) = d.reading.as_ref().filter(|_| d.confirmed().is_none()) else { continue };
                let told =
                    d.review.iter().find_map(|f| if let ReviewFlag::BoardFromMoves { fen, changes } = f { Some((fen, changes)) } else { None });
                if let Some((fen, changes)) = told {
                    let suggestion = Suggestion::new(SuggestedBy::Moves, fen, changes);
                    boards.insert(DiagramAt::on(page.index, d.number), Told { read: reading.fen.clone(), suggestion });
                }
            }
        }
        ToldBoards { stamp, boards }
    }
}

impl ChessState {
    /// The board the moves after diagram `index` of `page` of document `id`, in state `stamp`, can
    /// be played from: the page's reading's, else the whole book's when one was read. Only for the
    /// diagram as it is read now: detected again and read otherwise, what was said is of another
    /// board.
    pub(crate) fn told_by_moves(&self, id: DocId, stamp: Option<ScanStamp>, page: usize, index: usize) -> Option<Suggestion> {
        let stamp = stamp?;
        let doc = self.doc(id)?;
        let now = doc.results.as_ref()?.pages.iter().find(|p| p.page == page).and_then(|p| ChessResults::reading(p, index))?.position()?;
        let at = DiagramAt::new(page, index);
        let of_page = doc.text.as_ref().filter(|t| t.page == page && t.stamp == stamp).map(|t| ToldBoards::of(&t.chess, t.stamp));
        let found = |told: &ToldBoards| {
            let told = told.boards.get(&at).filter(|t| told.stamp == stamp && same_pieces(&t.read, &now.fen))?;
            Some(told.suggestion.clone())
        };
        of_page.as_ref().and_then(found).or_else(|| doc.told.as_ref().and_then(found))
    }
}
