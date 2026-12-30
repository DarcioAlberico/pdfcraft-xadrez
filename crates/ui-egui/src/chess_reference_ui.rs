//! Chess ▸ the book's own PGN, in the app (plan "Carregar PGN do livro", R6a).
//!
//! **Where.** As the diagram corrections: the desktop keeps a copy of each document's PGN in the
//! `chess/reference` folder of the recovery folder (`DirStore`); the web build keeps them in
//! eframe's `Storage` under [`STORAGE_KEY`], within [`WEB_BUDGET`] bytes of their own
//! (`MemStore`). Until either is set (tests, a session without recovery) they live in memory for
//! the session. The format and the rules are the engine's document store
//! (`pdfcraft_engine::chess::reference_store`, plan A9-G3a): one file per document,
//! `<hash>.reference.json`, found by its keys. Reading it never renames a file: one that can't be
//! read is said, and set aside only by the next change, which says so too. The wait for another
//! writer's lock (at most three seconds) stays on the interface thread until step I3b's writer.
//! Where they are kept is one type for every kind of store ([`crate::chess_store_ui::UiStore`],
//! plan A9-I1b).
//!
//! **Who holds it** (plan A9-I1b, §2.7). The engine's session holds each open document's PGN,
//! indexed, with the user's decisions ([`pdfcraft_engine::Session::chess_book_pgn`]): the one copy
//! in memory, which the Text tab, its jobs and the Diagrams list read. The app keeps only the keys
//! it was loaded under, and in each document's view ([`crate::chess_ui::DocChess`]) the PGN beside
//! the PDF it offers and what Link the whole book found.
//!
//! **Indexed on a worker** (plan A9-I3b, R8-06). A PGN loaded from the store or chosen by the user
//! is indexed in a [`Job`] through the session's memo of indexes
//! ([`pdfcraft_engine::Session::chess_book_indexes`]: the same text is indexed once a session), and
//! the frame's poll takes the index ([`PdfCraftApp::poll_book_pgn_indexing`]); meanwhile the Text
//! tab says the PGN is being indexed ([`BookPgnView::indexing`]). A chosen PGN is kept in the store
//! only once it is indexed, and then said. An index that stopped at its cap
//! ([`ReferenceIndex::cut`]) is said with the moves that went in. In tests and on the web the job
//! runs on the calling thread, so the PGN is there at once.
//!
//! **What uses it.** Chess ▸ Load the book's PGN… (`chess.reference.load`) keeps the PGN chosen
//! for the active document, and Remove the book's PGN (`chess.reference.clear`) removes it. Each
//! page the Text tab reads is linked to it (`reference::link`, off the interface thread): a move
//! the reader could not play and the PGN placed is shown as read from the PGN, a move the PGN has
//! elsewhere as in conflict. Saving records it under the saved file's keys
//! ([`PdfCraftApp::rekey_book_pgn`]).
//!
//! **A protected document** (plan A9-I1c, [`crate::chess_keep`]): an encrypted document's PGN and
//! decisions are written only once the user says so, asked once; until then, after a no, and
//! always for a document that doesn't allow copying, they are changed in memory only
//! ([`PdfCraftApp::book_pgn_place`]) and the session keeps working with them.

use std::sync::Arc;

use pdfcraft_engine::DocId;
use pdfcraft_engine::chess::BookPgn;
use pdfcraft_engine::chess::DocKeys;
use pdfcraft_engine::chess::pdfcraft_chess::pgn::PgnEncoding;
use pdfcraft_engine::chess::pdfcraft_chessvision::doc::ChessPage;
use pdfcraft_engine::chess::pdfcraft_chessvision::doc::reference::{IndexMemo, MAX_REFERENCE_BYTES, ReferenceIndex};
use pdfcraft_engine::chess::reference_store::{Choice, Decision, Decisions, Kept, KeptPgn, Loaded, Reference, ReferenceStoreError};
use pdfcraft_engine::chess::span::MoveAt;
use pdfcraft_engine::chess::store::StoreKind;

use crate::PdfCraftApp;
use crate::chess_job::Job;
use crate::chess_store_ui::{UiStore, in_store};

/// The web build's `Storage` key for the books' PGNs.
pub const STORAGE_KEY: &str = "pdfcraft-chess-reference-v1";

/// The bytes the web build keeps the books' PGNs in, apart from the games and the corrections.
pub const WEB_BUDGET: usize = 2 << 20;

/// Most documents remembered as having declined the PGN beside them; the oldest go first.
pub const MAX_DECLINED: usize = 256;

/// Where the books' PGNs are kept.
type Store = UiStore<Reference>;

impl UiStore<Reference> {
    fn load(&self, keys: &DocKeys, pages: usize) -> Result<Loaded, ReferenceStoreError> {
        in_store!(self.reading(keys), s => s.load(keys, pages))
    }

    /// The writes go to the store when `write`, else to memory only (plan A9-I1c,
    /// [`PdfCraftApp::book_pgn_place`]); they say why not in words that follow "was not kept as the
    /// book's PGN:".
    fn set(&mut self, write: bool, keys: &DocKeys, pages: usize, pgn: KeptPgn, has_move: impl Fn(&str) -> bool) -> Result<(Kept, Loaded), String> {
        self.change(write, keys, pages, |place| in_store!(place, s => s.set(keys, pages, pgn, has_move)).map_err(|e| e.to_string()))
    }

    fn clear(&mut self, write: bool, keys: &DocKeys, pages: usize) -> Result<bool, String> {
        self.change(write, keys, pages, |place| in_store!(place, s => s.clear(keys, pages, now())).map_err(|e| e.to_string()))
    }

    fn decide(&mut self, write: bool, keys: &DocKeys, pages: usize, decision: Decision, page: Option<&ChessPage>) -> Result<Loaded, String> {
        self.change(write, keys, pages, |place| in_store!(place, s => s.decide(keys, pages, decision, page)).map_err(|e| e.to_string()))
    }

    fn undo(&mut self, write: bool, keys: &DocKeys, pages: usize, page: &ChessPage, at: MoveAt) -> Result<Loaded, String> {
        self.change(write, keys, pages, |place| {
            in_store!(place, s => s.undo(keys, pages, page, at, now())).map(|(_, l)| l).map_err(|e| e.to_string())
        })
    }

    /// The decisions made on `page` taken to its moves as read now (plan A9-L1b); nothing is
    /// written when none moved, nor while what was saved before is still to be kept aside (the
    /// next reading tries again).
    fn rematch(&mut self, write: bool, keys: &DocKeys, pages: usize, page: &ChessPage) -> Result<Option<Loaded>, String> {
        if write && self.writable().is_err() {
            return Ok(None);
        }
        self.change(write, keys, pages, |place| in_store!(place, s => s.rematch(keys, pages, page)).map_err(|e| e.to_string()))
    }

    fn rekey(&mut self, write: bool, old: &DocKeys, new: &DocKeys, pages: usize) -> Result<bool, String> {
        if write {
            self.writable()?;
        }
        let moved = in_store!(self.at(write), s => s.rekey(old, new, pages)).map_err(|e| e.to_string())?;
        if moved && write {
            self.wrote();
        }
        Ok(moved)
    }

    /// The document's PGN and decisions changed in memory while they could not be written, merged
    /// into the store now that they may be (plan A9-I1c): what the store keeps then.
    fn release(&mut self, keys: &DocKeys, pages: usize) -> Result<Loaded, String> {
        let held = in_store!(self.at(false), s => s.load(keys, pages)).map_err(|e| e.to_string())?;
        self.writable()?;
        let (_, loaded) = in_store!(&self.place, s => s.update(keys, pages, |f| {
            Reference::merge(f, &held.file);
            Ok::<(), ReferenceStoreError>(())
        }))
        .map_err(|e| e.to_string())?;
        self.wrote();
        Ok(loaded)
    }
}

/// What the Text tab says about a document's PGN.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BookPgnSummary {
    /// The PGN's file name, when it was kept.
    pub name: Option<String>,
    pub games: usize,
    pub moves: usize,
}

/// The whole book linked to its PGN (plan "Carregar PGN do livro", R6d): what Link the whole
/// book found, for the session.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BookLink {
    pub counts: pdfcraft_engine::chess::pdfcraft_chessvision::doc::reference::LinkCounts,
    /// The book's pages, and how many of them discuss a game of the PGN.
    pub pages: usize,
    pub pages_linked: usize,
    /// Each game of the PGN, in its order.
    pub games: Vec<LinkedGame>,
}

/// A game of the PGN and the first page of the book that discusses it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LinkedGame {
    pub game: usize,
    pub name: String,
    /// 0-based; `None` when no page discusses it.
    pub first_page: Option<usize>,
    /// That page as the book numbers it (plan A9-T2b), once the link is kept.
    pub first_label: Option<String>,
}

impl BookLink {
    /// What the alignment `a` of a book of `pages` pages with `index` found.
    pub(crate) fn new(a: &pdfcraft_engine::chess::pdfcraft_chessvision::doc::reference::Alignment, index: &ReferenceIndex, pages: usize) -> BookLink {
        let mut first: Vec<Option<usize>> = vec![None; index.games().len()];
        for p in &a.pages {
            if let (Some(slot), Ok(page)) = (first.get_mut(p.game), usize::try_from(p.page)) {
                *slot = Some(slot.map_or(page, |q| q.min(page)));
            }
        }
        let games = index
            .games()
            .iter()
            .enumerate()
            .map(|(game, g)| LinkedGame { game, name: g.name.clone(), first_page: first.get(game).copied().flatten(), first_label: None })
            .collect();
        BookLink { counts: a.counts, pages, pages_linked: a.pages.len(), games }
    }

    /// The moves of the text linked to the PGN.
    pub fn linked(&self) -> usize {
        self.counts.confirmed.saturating_add(self.counts.recovered).saturating_add(self.counts.conflict)
    }

    /// The moves of the text.
    pub fn moves(&self) -> usize {
        self.linked().saturating_add(self.counts.absent)
    }
}

/// What the Text tab shows of a document's book's PGN.
#[derive(Clone, Debug, Default)]
pub struct BookPgnView {
    pub summary: Option<BookPgnSummary>,
    /// The file name of the PGN beside the PDF, offered while none is kept.
    pub sibling: Option<String>,
    pub link: Option<BookLink>,
    /// Align the book to the PGN is running for this document (its row, with Stop, says how far).
    pub aligning: bool,
    /// The user's decisions on moves in conflict with the PGN (R6e).
    pub decisions: Decisions,
    /// The PGN beside the PDF, by its file name, when the panel offers it (R6f): the document
    /// keeps none, none is being indexed, and the user did not say Not now to it.
    pub offer: Option<String>,
    /// A PGN for the document is being indexed on a worker (plan A9-I3b): loaded from the store,
    /// or chosen and kept once indexed.
    pub indexing: bool,
}

impl BookPgnView {
    /// The user's choices on the moves of `page` as read now, and how many made on it were found
    /// on none of them (plan A9-L1b, [`Decisions::on_page`]).
    pub fn choices(&self, page: &ChessPage) -> pdfcraft_engine::chess::reference_store::OnPage {
        self.decisions.on_page(page)
    }
}

/// One open document's PGN, as loaded: the keys it was loaded under, so a save that changes them
/// moves it along. The session holds the PGN itself ([`pdfcraft_engine::Session::chess_book_pgn`]).
struct DocPgn {
    doc: DocId,
    keys: DocKeys,
    /// It is changed in the store's memory, not written (plan A9-I1c).
    held: bool,
}

/// A book's PGN being indexed off the interface thread (plan A9-I3b, R8-06: 7-8 s at the caps
/// on the interface's thread before the compact index, 1.4-1.8 s after it). One per document: a
/// newer one, or Remove the book's PGN, drops it, which asks it to stop.
struct Indexing {
    doc: DocId,
    /// The file name of a PGN the user chose; `None` for the one the store kept.
    chosen: Option<String>,
    job: Job<Indexed>,
}

/// What a job indexed.
enum Indexed {
    /// The PGN the store kept for the document, with the decisions kept with it.
    Kept { index: Arc<ReferenceIndex>, name: Option<String>, decisions: Decisions },
    /// A PGN the user chose, ready to be kept: its index, the record for the store and how its
    /// bytes were read.
    Chosen { index: Arc<ReferenceIndex>, pgn: KeptPgn, encoding: PgnEncoding },
    /// A PGN the user chose that has no game: refused.
    NoGame,
}

/// The books' PGNs in the app.
pub struct BookPgns {
    pub(crate) store: Store,
    docs: Vec<DocPgn>,
    /// The documents whose PGN beside them the user said Not now to, by the name their keys
    /// give their files (`corrections::file_name`): not offered again. Kept in the settings, at
    /// most [`MAX_DECLINED`] (R6f).
    pub declined: Vec<String>,
    /// The documents told this session that a PGN sits beside them (R6f).
    told: Vec<DocId>,
    /// The PGNs being indexed (plan A9-I3b), at most one per document.
    indexing: Vec<Indexing>,
    /// PGN files the browser read for a document, picked up on the next frame.
    #[cfg(target_arch = "wasm32")]
    pub(crate) uploads: Arc<std::sync::Mutex<Vec<(DocId, String, Result<Vec<u8>, String>)>>>,
}

impl Default for BookPgns {
    fn default() -> Self {
        BookPgns {
            store: UiStore::memory(WEB_BUDGET),
            docs: Vec::new(),
            declined: Vec::new(),
            told: Vec::new(),
            indexing: Vec::new(),
            #[cfg(target_arch = "wasm32")]
            uploads: Default::default(),
        }
    }
}

impl BookPgns {
    /// Keep the books' PGNs in `dir` (the desktop; tests pass their own folder).
    #[cfg(not(target_arch = "wasm32"))]
    pub fn use_folder(&mut self, dir: std::path::PathBuf) {
        self.store = UiStore::folder(dir, WEB_BUDGET);
        self.docs.clear();
    }

    /// Keep the books' PGNs in the web's `Storage` value `text` (the files by name, as
    /// [`Self::storage_values`] wrote them). A value that can't be read is kept aside at the next
    /// save, never written over, and nothing is kept until then (plan A9-I1b).
    pub fn use_storage(&mut self, text: Option<&str>) {
        self.store = UiStore::storage(STORAGE_KEY, WEB_BUDGET, text);
        self.docs.clear();
    }

    /// The web's `Storage` values to save ([`UiStore::storage_values`]): `current` is what the
    /// `Storage` holds under [`STORAGE_KEY`] now, merged in; `taken` says which keys are.
    pub fn storage_values(&mut self, current: Option<&str>, taken: impl Fn(&str) -> bool) -> Vec<(String, String)> {
        self.store.storage_values(current, taken)
    }

    /// Why the PGNs the web's `Storage` held could not be read, while they are not kept aside yet.
    pub fn unreadable(&self) -> Option<&str> {
        self.store.unreadable()
    }

    fn doc(&self, id: DocId) -> Option<&DocPgn> {
        self.docs.iter().find(|d| d.doc == id)
    }
}

/// `{name} was not kept as the book's PGN: {e}`.
fn refused(name: &str, e: &dyn std::fmt::Display) -> String {
    crate::i18n::fmt(tl!("{name} was not kept as the book's PGN: {e}"), &[("name", name), ("e", &e.to_string())])
}

/// What to say of an index that stopped at its cap (plan A9-I3b): the moves that went in.
fn cut_note(index: &ReferenceIndex) -> Option<String> {
    index.cut()?;
    Some(crate::i18n::fmt(
        tl!("The book's PGN is larger than PdfCraft indexes: only its first {moves} moves are linked to the book."),
        &[("moves", &crate::i18n::number(index.moves()))],
    ))
}

/// Seconds since 1970, now.
fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

impl PdfCraftApp {
    /// Load document `id`'s PGN from the store into the session the first time it is asked for,
    /// indexed; from then on the session holds it. A PGN that can't be read is said once, and the
    /// document reads without it. Whether the document is open.
    fn book_pgn_for(&mut self, id: DocId) -> bool {
        let open: Vec<DocId> = self.session.docs().iter().map(|d| d.id).collect();
        self.chess.book_pgns.docs.retain(|d| open.contains(&d.doc));
        if self.chess.book_pgns.doc(id).is_some() {
            return true;
        }
        let Some(doc) = self.session.get(id) else { return false };
        let (keys, pages) = (doc.doc_keys(), doc.info.pages.len());
        let mut kept = None;
        match self.chess.book_pgns.store.load(&keys, pages) {
            Ok(loaded) => {
                // Reading never renames (plan A9-G3a): a file that can't be read is said, and
                // the next change sets it aside.
                if let Some((_, why)) = &loaded.unreadable {
                    self.post_error(crate::i18n::fmt(tl!("The book's PGN couldn't be read: {e}"), &[("e", why)]));
                }
                if let Some(pgn) = loaded.pgn() {
                    kept = Some((pgn.text.clone(), pgn.name.clone(), Decisions::of(&loaded.file)));
                }
            }
            // No keys: nothing is kept for it.
            Err(ReferenceStoreError::NoKeys) => {}
            Err(e) => self.post_error(crate::i18n::fmt(tl!("The book's PGN couldn't be read: {e}"), &[("e", &e.to_string())])),
        }
        // The folder is looked through only when there is something to offer, off the
        // interface thread (plan A9-I7b), once for the document as it is open.
        if kept.is_none() {
            self.look_for_sibling_pgn(id, false);
        }
        // The session holds it once it is indexed, off the interface thread (plan A9-I3b).
        self.session.set_chess_book_pgn(id, None);
        self.chess.book_pgns.docs.push(DocPgn { doc: id, keys, held: false });
        if let Some((text, name, decisions)) = kept {
            self.index_kept_book_pgn(id, text, name, decisions);
        }
        true
    }

    /// Index the PGN `text` the store kept for document `id`, named `name`, with its `decisions`.
    fn index_kept_book_pgn(&mut self, id: DocId, text: String, name: Option<String>, decisions: Decisions) {
        self.index_book_pgn(id, None, move |memo| {
            let index = memo.index(&text).map_err(|e| e.to_string())?;
            Ok(Indexed::Kept { index, name, decisions })
        });
    }

    /// A PGN the user chose was refused: the one the store keeps for document `id`, whose
    /// indexing gave way to the chosen one's when the session did not hold it yet, is indexed
    /// again.
    fn index_kept_book_pgn_again(&mut self, id: DocId) {
        if self.session.chess_book_pgn(id).is_some() {
            return;
        }
        let Some(keys) = self.chess.book_pgns.doc(id).map(|d| d.keys.clone()) else { return };
        let pages = self.session.get(id).map_or(0, |d| d.info.pages.len());
        let Ok(loaded) = self.chess.book_pgns.store.load(&keys, pages) else { return };
        if let Some(pgn) = loaded.pgn() {
            let (text, name) = (pgn.text.clone(), pgn.name.clone());
            self.index_kept_book_pgn(id, text, name, Decisions::of(&loaded.file));
        }
    }

    /// Index a book's PGN for document `id` with `work` in a [`Job`] (plan A9-I3b), in place of one
    /// being indexed for it; `chosen`: the file name of a PGN the user chose. The work is given
    /// the session's memo of indexes. In tests and on the web the job runs here, and its index is
    /// taken at once.
    fn index_book_pgn(&mut self, id: DocId, chosen: Option<String>, work: impl FnOnce(&IndexMemo) -> Result<Indexed, String> + Send + 'static) {
        let memo = self.session.chess_book_indexes();
        let job = Job::spawn("pdfcraft-book-pgn", self.run_inline, move |_| work(&memo));
        let indexing = &mut self.chess.book_pgns.indexing;
        indexing.retain(|i| i.doc != id);
        indexing.push(Indexing { doc: id, chosen, job });
        if self.run_inline || cfg!(target_arch = "wasm32") {
            self.poll_book_pgn_indexing();
        }
    }

    /// Whether a PGN for document `id` is being indexed (plan A9-I3b): its job has not been taken
    /// by a frame yet.
    pub fn book_pgn_indexing(&self, id: DocId) -> bool {
        self.chess.book_pgns.indexing.iter().any(|i| i.doc == id)
    }

    /// Wait until every PGN being indexed is indexed, or `timeout` passed; whether they are. The
    /// next frame takes them. The tests wait for the work this way, not by the clock (plan A9-Q4b).
    #[cfg(not(target_arch = "wasm32"))]
    pub fn wait_book_pgn_indexing(&self, timeout: std::time::Duration) -> bool {
        self.chess.book_pgns.indexing.iter().all(|i| i.job.wait(timeout))
    }

    /// Every frame: take what the jobs indexing books' PGNs finished (plan A9-I3b). A PGN the
    /// store kept goes to the session; one the user chose is kept in the store and said.
    pub(crate) fn poll_book_pgn_indexing(&mut self) {
        if self.chess.book_pgns.indexing.is_empty() {
            return;
        }
        let open: Vec<DocId> = self.session.docs().iter().map(|d| d.id).collect();
        let mut finished = Vec::new();
        self.chess.book_pgns.indexing.retain_mut(|i| {
            if !open.contains(&i.doc) {
                return false;
            }
            match i.job.poll() {
                Some(result) => {
                    finished.push((i.doc, i.chosen.take(), result));
                    false
                }
                None => true,
            }
        });
        // A frame comes back to look again while one is indexing.
        if !self.chess.book_pgns.indexing.is_empty()
            && let Some(ctx) = &self.ctx
        {
            ctx.request_repaint_after(std::time::Duration::from_millis(200));
        }
        for (id, chosen, result) in finished {
            match (result, chosen) {
                (Ok(Indexed::Kept { index, name, decisions }), _) => {
                    if let Some(cut) = cut_note(&index) {
                        self.inform(cut);
                    }
                    self.session.set_chess_book_pgn(id, Some(BookPgn { name, index, decisions }));
                    // The Text tab reads its page again, linked to it, and the Diagrams list takes it.
                    self.chess.doc_mut(id).text = None;
                    self.refresh_chess_kinds(id);
                }
                (Ok(Indexed::Chosen { index, pgn, encoding }), Some(name)) => self.keep_book_pgn(id, &name, index, pgn, encoding),
                (Ok(Indexed::NoGame), Some(name)) => {
                    self.post_error(refused(&name, &tl!("no game in it")));
                    self.index_kept_book_pgn_again(id);
                }
                (Err(e), Some(name)) => {
                    self.post_error(refused(&name, &e));
                    self.index_kept_book_pgn_again(id);
                }
                (Err(e), None) => self.post_error(crate::i18n::fmt(tl!("The book's PGN couldn't be read: {e}"), &[("e", &e)])),
                // A chosen PGN's job always says its name.
                (Ok(Indexed::Chosen { .. } | Indexed::NoGame), None) => {}
            }
        }
    }

    /// Where document `id`'s PGN and decisions are changed (plan A9-I1c, [`crate::chess_keep`]):
    /// in the store while they may be written; else in the store's memory, never saved, which
    /// starts from what the store holds of them. Held in memory, they are merged into the store
    /// once they may be written, and stay held while that fails (said). Whether a change goes to
    /// the store; why not when even the memory refused.
    pub(crate) fn book_pgn_place(&mut self, id: DocId) -> Result<bool, String> {
        let write = self.chess_may_write(id);
        if !self.book_pgn_for(id) {
            return Ok(write);
        }
        let Some(d) = self.chess.book_pgns.doc(id) else { return Ok(write) };
        let (keys, held) = (d.keys.clone(), d.held);
        let pages = self.session.get(id).map_or(0, |d| d.info.pages.len());
        let set_held = |app: &mut Self, held: bool| {
            if let Some(d) = app.chess.book_pgns.docs.iter_mut().find(|d| d.doc == id) {
                d.held = held;
            }
        };
        match (write, held) {
            (true, true) => match self.chess.book_pgns.store.release(&keys, pages) {
                Ok(loaded) => {
                    set_held(self, false);
                    self.say_book_pgn_set_aside(&loaded);
                    Ok(true)
                }
                Err(e) => {
                    self.post_error(crate::i18n::fmt(tl!("The book's PGN couldn't be saved: {e}"), &[("e", &e)]));
                    Ok(false)
                }
            },
            (false, false) => {
                // What the store holds now, else nothing.
                let file = match self.chess.book_pgns.store.load(&keys, pages) {
                    Ok(loaded) => loaded.file,
                    Err(_) => <Reference as StoreKind>::empty(pdfcraft_engine::chess::corrections::DocRecord::new(&keys, pages)),
                };
                self.chess.book_pgns.store.hold(&keys, pages, file)?;
                set_held(self, true);
                Ok(false)
            }
            _ => Ok(write),
        }
    }

    /// Document `id`'s PGN, indexed, when it keeps one.
    pub(crate) fn book_pgn_index(&mut self, id: DocId) -> Option<Arc<ReferenceIndex>> {
        self.book_pgn_for(id);
        self.session.chess_book_pgn(id).map(|p| p.index.clone())
    }

    /// What the Text tab says about document `id`'s PGN, when it keeps one.
    pub fn book_pgn_summary(&mut self, id: DocId) -> Option<BookPgnSummary> {
        self.book_pgn_for(id);
        self.kept_book_pgn(id)
    }

    /// What document `id` keeps, as the session holds it (loaded when the Text tab reads a page).
    fn kept_book_pgn(&self, id: DocId) -> Option<BookPgnSummary> {
        let p = self.session.chess_book_pgn(id)?;
        Some(BookPgnSummary { name: p.name.clone(), games: p.index.games().len(), moves: p.index.moves() })
    }

    /// What the Chess panel and its Text tab show of document `id`'s book's PGN, as loaded.
    pub(crate) fn book_pgn_view(&self, id: DocId) -> BookPgnView {
        let pgns = &self.chess.book_pgns;
        let aligning = self.chess.long.as_ref().is_some_and(|j| j.doc == id && matches!(j.kind, crate::chess_text_ui::JobKind::LinkBook { .. }));
        let kept = self.session.chess_book_pgn(id);
        let view = self.chess.doc(id);
        let sibling = view
            .filter(|_| kept.is_none())
            .and_then(|v| v.pgn_sibling.as_ref())
            .and_then(|p| p.file_name())
            .map(|n| n.to_string_lossy().into_owned());
        let declined =
            pgns.doc(id).and_then(|d| pdfcraft_engine::chess::corrections::file_name(&d.keys)).is_none_or(|key| pgns.declined.contains(&key));
        let indexing = self.book_pgn_indexing(id);
        BookPgnView {
            summary: self.kept_book_pgn(id),
            offer: sibling.clone().filter(|_| !declined && !indexing),
            sibling,
            link: view.and_then(|v| v.book_link.clone()),
            aligning,
            decisions: kept.map(|p| p.decisions.clone()).unwrap_or_default(),
            indexing,
        }
    }

    /// Chess ▸ Load the book's PGN…: choose a PGN file and keep it for the active document.
    pub fn load_book_pgn(&mut self) {
        let Some((_, id)) = self.active_ids() else { return };
        #[cfg(not(target_arch = "wasm32"))]
        {
            let dialog = craft::host::PickRequest::open("chess-reference").filter("PGN", &["pgn", "txt"]);
            self.pick_paths(dialog, None, move |app, _, paths| {
                let Some(path) = paths.into_iter().next() else { return };
                let name = path.file_name().map_or_else(|| path.display().to_string(), |n| n.to_string_lossy().into_owned());
                match read_pgn(&path) {
                    Ok(bytes) => app.set_book_pgn(id, &name, &bytes),
                    Err(e) => app.post_error_fmt("Couldn't read {name}: {e}", &[("name", &name), ("e", &e)]),
                }
            });
        }
        #[cfg(target_arch = "wasm32")]
        {
            let uploads = self.chess.book_pgns.uploads.clone();
            let ctx = self.ctx.clone();
            wasm_bindgen_futures::spawn_local(async move {
                let Some(h) = rfd::AsyncFileDialog::new().add_filter("PGN", &["pgn", "txt"]).pick_file().await else { return };
                // At most the cap, read as the models' picker reads (plan A9-I1b, R2-05).
                let bytes = crate::chess_models::read_picked(&h, MAX_REFERENCE_BYTES).await;
                uploads.lock().unwrap_or_else(std::sync::PoisonError::into_inner).push((id, h.file_name(), bytes));
                if let Some(ctx) = ctx {
                    ctx.request_repaint();
                }
            });
        }
    }

    /// The PGN files the browser has read since the last frame.
    #[cfg(target_arch = "wasm32")]
    pub(crate) fn take_book_pgn_uploads(&mut self) {
        let files = match self.chess.book_pgns.uploads.lock() {
            Ok(mut q) => std::mem::take(&mut *q),
            Err(poisoned) => std::mem::take(&mut *poisoned.into_inner()),
        };
        for (id, name, bytes) in files {
            match bytes {
                Ok(bytes) => self.set_book_pgn(id, &name, &bytes),
                Err(e) => self.post_error_fmt("Couldn't read {name}: {e}", &[("name", &name), ("e", &e)]),
            }
        }
    }

    /// Keep the PGN `bytes`, read from a file named `name`, for document `id`, in place of the
    /// one it kept, and say what it holds. A PGN with no game in it is refused. It is indexed on a
    /// worker first (plan A9-I3b): the Text tab says so meanwhile, and the frame that takes the
    /// index keeps it ([`Self::keep_book_pgn`]).
    pub fn set_book_pgn(&mut self, id: DocId, name: &str, bytes: &[u8]) {
        // Its keys first, so keeping the chosen PGN never loads the one kept after it.
        if !self.book_pgn_for(id) {
            return;
        }
        if bytes.len() > MAX_REFERENCE_BYTES {
            return self.post_error(refused(name, &tl!("the file is too large")));
        }
        let (bytes, at) = (bytes.to_vec(), now());
        let file = name.to_owned();
        self.index_book_pgn(id, Some(name.to_owned()), move |memo| {
            let (text, encoding) = pdfcraft_engine::chess::pdfcraft_chess::pgn::decode(&bytes);
            let index = memo.index(&text).map_err(|e| e.to_string())?;
            if index.games().is_empty() {
                return Ok(Indexed::NoGame);
            }
            let pgn = KeptPgn::new(Some(&file), text, index.games().len(), index.moves(), at).map_err(|e| e.to_string())?.read_from(&bytes);
            Ok(Indexed::Chosen { index, pgn, encoding })
        });
    }

    /// The PGN `pgn` that the user chose from a file named `name`, indexed as `index`, kept for
    /// document `id` in place of the one it kept, and said: its games and moves, how its bytes
    /// were read, where the index stopped at its cap, and the choices naming a move it doesn't have.
    fn keep_book_pgn(&mut self, id: DocId, name: &str, index: Arc<ReferenceIndex>, pgn: KeptPgn, encoding: PgnEncoding) {
        let Some(doc) = self.session.get(id) else { return };
        let (keys, pages) = (doc.doc_keys(), doc.info.pages.len());
        let summary = BookPgnSummary { name: Some(name.to_owned()), games: index.games().len(), moves: index.moves() };
        // Undo takes away a PGN kept for a document that kept none (plan A9-I17); one that took
        // another's place has no Undo, for the one before is not kept.
        let first = self.session.chess_book_pgn(id).is_none();
        let kept = self.book_pgn_place(id).and_then(|write| self.chess.book_pgns.store.set(write, &keys, pages, pgn, |san| index.has_move(san)));
        // The decisions stay, with the same PGN (plan A9-F1) and with another (decision D25, plan
        // A9-G4); those naming a move the new one doesn't have are said.
        let (decisions, unmatched) = match kept {
            Ok((kept, loaded)) => {
                self.say_book_pgn_set_aside(&loaded);
                (Decisions::of(&loaded.file), kept.unmatched)
            }
            Err(e) => return self.post_error(refused(name, &e)),
        };
        let held = self.chess.book_pgns.doc(id).is_some_and(|d| d.held);
        self.chess.book_pgns.docs.retain(|d| d.doc != id);
        self.chess.book_pgns.docs.push(DocPgn { doc: id, keys, held });
        let cut = cut_note(&index);
        self.session.set_chess_book_pgn(id, Some(BookPgn { name: Some(name.to_owned()), index, decisions }));
        // It keeps one now: nothing beside it to offer (Remove the book's PGN looks again), and the
        // whole book is linked to another PGN no more.
        let view = self.chess.doc_mut(id);
        view.pgn_sibling = None;
        view.book_link = None;
        // The Text tab reads its page again, linked to it, and the Diagrams list takes it.
        self.chess.doc_mut(id).text = None;
        self.refresh_chess_kinds(id);
        let mut note = crate::i18n::fmt(
            tl!("Book's PGN {name}: {games} games, {moves} moves. The pages the Text tab reads are linked to it."),
            &[("name", name), ("games", &crate::i18n::number(summary.games)), ("moves", &crate::i18n::number(summary.moves))],
        );
        if let Some(latin) = crate::chess_collection::encoding_note(encoding) {
            note.push_str(" · ");
            note.push_str(&latin);
        }
        if let Some(cut) = cut {
            note.push_str(" · ");
            note.push_str(&cut);
        }
        if unmatched > 0 {
            note.push_str(" · ");
            note.push_str(&crate::i18n::fmt(
                tl!("Choices on moves in conflict naming a move this PGN doesn't have: {n}. They are kept for a PGN that has it."),
                &[("n", &unmatched.to_string())],
            ));
        }
        let undo = first.then(|| (tl!("Undo").to_owned(), crate::notice::NoticeAction::UndoBookPgn { doc: id }));
        self.post_notice(note, undo);
    }

    /// The notice's Undo after a book's PGN was kept for document `doc` (plan A9-I17): it is
    /// removed again, as Remove the book's PGN does, while `doc` is shown and keeps one.
    pub(crate) fn undo_book_pgn(&mut self, doc: DocId) {
        if self.active_ids().map(|(_, id)| id) == Some(doc) && self.session.chess_book_pgn(doc).is_some() {
            self.clear_book_pgn();
        }
    }

    /// The notice's Undo after Align (plan A9-I17): document `doc`'s book is linked to what it
    /// was before (nothing, or the earlier Align's links).
    pub(crate) fn undo_book_align(&mut self, doc: DocId) {
        let Some(view) = self.chess.docs.get_mut(&doc) else { return };
        if let Some(before) = view.link_before.take() {
            view.book_link = before;
            self.inform(tl!("The book's alignment was undone."));
        }
    }

    /// The answer to the offer of the PGN beside the active document's PDF (R6f): use it, or not
    /// now, which is remembered so it is not offered again.
    pub(crate) fn answer_pgn_offer(&mut self, use_it: bool) {
        if use_it {
            return self.use_sibling_pgn();
        }
        let Some((_, id)) = self.active_ids() else { return };
        let Some(key) = self.chess.book_pgns.doc(id).and_then(|d| pdfcraft_engine::chess::corrections::file_name(&d.keys)) else { return };
        let declined = &mut self.chess.book_pgns.declined;
        declined.retain(|k| *k != key);
        declined.push(key);
        let over = declined.len().saturating_sub(MAX_DECLINED);
        declined.drain(..over);
    }

    /// Keep the PGN beside the active document's PDF as its book's PGN (R6c).
    pub(crate) fn use_sibling_pgn(&mut self) {
        let Some((_, id)) = self.active_ids() else { return };
        let Some(path) = self.chess.doc(id).and_then(|d| d.pgn_sibling.clone()) else { return };
        let name = path.file_name().map_or_else(|| path.display().to_string(), |n| n.to_string_lossy().into_owned());
        #[cfg(not(target_arch = "wasm32"))]
        match read_pgn(&path) {
            Ok(bytes) => self.set_book_pgn(id, &name, &bytes),
            Err(e) => self.post_error_fmt("Couldn't read {name}: {e}", &[("name", &name), ("e", &e)]),
        }
        #[cfg(target_arch = "wasm32")]
        let _ = name;
    }

    /// Keep the user's choice (`None`: undo it) for the move at `at` printed `san`, in conflict with the active
    /// document's book's PGN (R6e): the book's move stands, or the PGN's is the one to follow. It
    /// keeps the move's ordinal on the page the Text tab read, so a later reading finds it (plan
    /// A9-L1b).
    pub(crate) fn decide_book_move(&mut self, at: MoveAt, san: String, san_read: String, choice: Option<Choice>) {
        let Some((_, id)) = self.active_ids() else { return };
        // The page as the Text tab read it: the move's ordinal there finds it in a later reading.
        let page = self.chess.text_of(id).and_then(|t| t.chess.pages.iter().find(|p| p.index == at.page)).cloned();
        self.keep_book_decision(id, page.as_ref(), at, san, san_read, choice);
    }

    /// Keep the choice (`None`: undo it) for the move at `at` of document `id`, on `page` as it was
    /// read ([`Self::decide_book_move`]).
    pub(crate) fn keep_book_decision(
        &mut self,
        id: DocId,
        page: Option<&ChessPage>,
        at: MoveAt,
        san: String,
        san_read: String,
        choice: Option<Choice>,
    ) {
        let Some(doc) = self.session.get(id) else { return };
        let (keys, pages) = (doc.doc_keys(), doc.info.pages.len());
        // The PGN's move it is in conflict with, as the PGN writes it (plan A9-G4, R6-10).
        let pgn_san = page.and_then(|p| self.conflict_pgn_move(id, p, at)).unwrap_or_default();
        let place = self.book_pgn_place(id);
        let store = &mut self.chess.book_pgns.store;
        let decided = match (choice, page) {
            (Some(choice), _) => {
                let mut decision = Decision::new(at, san, san_read, pgn_san, choice).made_at(now());
                if let Some(page) = page {
                    decision = decision.placed_on(page);
                }
                place.and_then(|write| store.decide(write, &keys, pages, decision, page))
            }
            (None, Some(page)) => place.and_then(|write| store.undo(write, &keys, pages, page, at)),
            // The page is no longer read: no choice of it is shown to undo.
            (None, None) => return,
        };
        match decided {
            Ok(loaded) => {
                self.say_book_pgn_set_aside(&loaded);
                if let Some(kept) = self.session.chess_book_pgn(id) {
                    let pgn = BookPgn { decisions: Decisions::of(&loaded.file), ..BookPgn::clone(&kept) };
                    self.session.set_chess_book_pgn(id, Some(pgn));
                }
            }
            Err(e) => {
                let said = if choice.is_some() { tl!("The choice was not kept: {e}") } else { tl!("The choice was not undone: {e}") };
                self.post_error(crate::i18n::fmt(said, &[("e", &e)]));
            }
        }
    }

    /// The book's PGN's move that the move at `at` of document `id`, on `page` as it was read, is
    /// linked to (in conflict, the same move from another position), as the PGN writes it.
    fn conflict_pgn_move(&self, id: DocId, page: &ChessPage, at: MoveAt) -> Option<String> {
        use pdfcraft_engine::chess::pdfcraft_chessvision::doc::Inline;
        use pdfcraft_engine::chess::pdfcraft_chessvision::doc::reference::RefNode;
        let block = page.blocks.get(usize::try_from(at.block).ok()?)?;
        let Inline::Move(m) = block.inlines().get(usize::try_from(at.inline).ok()?)? else { return None };
        let r = m.reference.as_ref()?;
        let kept = self.session.chess_book_pgn(id)?;
        kept.index.san(RefNode { game: r.game?, node: r.node? }).map(str::to_owned)
    }

    /// The decisions made on `page` of document `id`, as the Text tab just read it, taken to their
    /// moves there once and kept (plan A9-L1b): a reading that cuts the page into other blocks
    /// moves its moves. Nothing is written when none moved.
    pub(crate) fn rematch_book_decisions(&mut self, id: DocId, page: &ChessPage) {
        let Some(kept) = self.session.chess_book_pgn(id) else { return };
        if !kept.decisions.need_rematch(page) {
            return;
        }
        let Some(doc) = self.session.get(id) else { return };
        let (keys, pages) = (doc.doc_keys(), doc.info.pages.len());
        let rematched = self.book_pgn_place(id).and_then(|write| self.chess.book_pgns.store.rematch(write, &keys, pages, page));
        match rematched {
            Ok(Some(loaded)) => {
                self.say_book_pgn_set_aside(&loaded);
                let pgn = BookPgn { decisions: Decisions::of(&loaded.file), ..BookPgn::clone(&kept) };
                self.session.set_chess_book_pgn(id, Some(pgn));
            }
            Ok(None) => {}
            Err(e) => self.post_error(crate::i18n::fmt(tl!("The choice was not kept: {e}"), &[("e", &e)])),
        }
    }

    /// Chess ▸ Remove the book's PGN: remove the PGN kept for the active document, and stop
    /// indexing one for it.
    pub fn clear_book_pgn(&mut self) {
        let Some((_, id)) = self.active_ids() else { return };
        self.chess.book_pgns.indexing.retain(|i| i.doc != id);
        let Some(doc) = self.session.get(id) else { return };
        let (keys, pages) = (doc.doc_keys(), doc.info.pages.len());
        let cleared = self.book_pgn_place(id).and_then(|write| self.chess.book_pgns.store.clear(write, &keys, pages));
        match cleared {
            Ok(cleared) => {
                let held = self.chess.book_pgns.doc(id).is_some_and(|d| d.held);
                self.chess.book_pgns.docs.retain(|d| d.doc != id);
                self.chess.book_pgns.docs.push(DocPgn { doc: id, keys, held });
                self.session.set_chess_book_pgn(id, None);
                let view = self.chess.doc_mut(id);
                view.book_link = None;
                view.text = None;
                // What is beside it now is offered again (plan A9-I7b: looked for off the thread).
                self.look_for_sibling_pgn(id, true);
                self.refresh_chess_kinds(id);
                let said = if cleared { tl!("The book's PGN was removed from this document.") } else { tl!("This document keeps no book's PGN.") };
                self.inform(said.to_string());
            }
            Err(e) => self.post_error(crate::i18n::fmt(tl!("The book's PGN couldn't be removed: {e}"), &[("e", &e)])),
        }
    }

    /// Say that a change set the document's file aside before writing (one that could not be
    /// read, or whose unreadable decisions it dropped; plan A9-G3a).
    fn say_book_pgn_set_aside(&mut self, loaded: &Loaded) {
        if let Some((name, why)) = &loaded.set_aside {
            self.post_error(crate::i18n::fmt(
                tl!("The book's PGN kept for this document couldn't be read ({why}); it was kept aside as {name}."),
                &[("why", why), ("name", name)],
            ));
        }
    }

    /// Document `id` was saved: its PGN, found under the keys it was loaded under, is recorded
    /// under the keys it has now, so it is found when the saved file is opened.
    pub(crate) fn rekey_book_pgn(&mut self, id: DocId) {
        let Some(doc) = self.session.get(id) else { return };
        let (keys, pages) = (doc.doc_keys(), doc.info.pages.len());
        let Some((old, held)) = self.chess.book_pgns.doc(id).map(|d| (d.keys.clone(), d.held)).filter(|(k, _)| *k != keys) else { return };
        // Held in memory: it moves there, still not written (plan A9-I1c).
        match self.chess.book_pgns.store.rekey(!held, &old, &keys, pages) {
            Ok(_) => {
                if let Some(d) = self.chess.book_pgns.docs.iter_mut().find(|d| d.doc == id) {
                    d.keys = keys;
                }
            }
            Err(e) => self.post_error(crate::i18n::fmt(tl!("The book's PGN was not kept for the saved file: {e}"), &[("e", &e)])),
        }
    }
}

/// Who suggests a position for a diagram.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SuggestedBy {
    /// The book's PGN: a position 1 or 2 squares from the reading, linked on its page or the pages
    /// beside it (`reference::link`, R3).
    Pgn,
    /// The moves printed after the diagram (`ReviewFlag::BoardFromMoves`).
    Moves,
}

/// A position suggested for a diagram.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Suggestion {
    pub by: SuggestedBy,
    pub fen: String,
    /// The squares that differ: "e4: N → ·" (as read → as suggested).
    pub changes: Vec<String>,
}

impl Suggestion {
    pub fn new(by: SuggestedBy, fen: &str, changes: &[pdfcraft_engine::chess::pdfcraft_chessvision::doc::SquareChange]) -> Suggestion {
        let piece = |p: Option<char>| p.map_or_else(|| "·".to_owned(), |c| c.to_string());
        let changes = changes.iter().map(|c| format!("{}: {} → {}", c.square, piece(c.from), piece(c.to))).collect();
        Suggestion { by, fen: fen.to_owned(), changes }
    }
}

/// The PGN's suggestion for diagram `index` of `page` of document `id` in state `stamp`, when the Text
/// tab's reading of that page (`text`) has one.
pub(crate) fn suggestion(
    text: Option<&crate::chess_text_ui::PageText>,
    id: DocId,
    stamp: Option<pdfcraft_engine::chess::ScanStamp>,
    page: usize,
    index: usize,
) -> Option<Suggestion> {
    use pdfcraft_engine::chess::pdfcraft_chessvision::doc::Block;
    use pdfcraft_engine::chess::pdfcraft_chessvision::doc::reference::DiagramKind;
    let text = text.filter(|t| t.doc == id && t.page == page && Some(t.stamp) == stamp)?;
    let d = text
        .chess
        .pages
        .iter()
        .flat_map(|p| &p.blocks)
        .find_map(|b| if let Block::Diagram(d) = b { Some(d).filter(|d| d.number == index) } else { None })?;
    let r = d.reference.as_ref().filter(|r| r.kind == DiagramKind::Suggested)?;
    Some(Suggestion::new(SuggestedBy::Pgn, &r.fen, &r.changes))
}

impl PdfCraftApp {
    /// Every frame: when the diagram open in the Diagram tab is on the page shown and the
    /// document keeps a book's PGN, the page is read for the Text tab, linked to it, so the
    /// tab can offer the PGN's suggestion ([`suggestion`]).
    pub(crate) fn book_pgn_tick(&mut self) {
        self.poll_book_pgn_indexing();
        self.poll_sibling_pgns();
        let Some((vi, id)) = self.active_ids() else { return };
        // The PGN beside a document opened is offered (R6f): looked for once per document, and
        // said once per session.
        if self.book_pgn_for(id)
            && !self.chess.book_pgns.told.contains(&id)
            && let Some(name) = self.book_pgn_view(id).offer
        {
            self.chess.book_pgns.told.push(id);
            self.inform(crate::i18n::fmt(
                tl!("{name} sits beside this PDF: the Chess panel offers to use it as the book's PGN."),
                &[("name", &name)],
            ));
        }
        let Some(page) = self.chess.editor.as_ref().filter(|e| e.doc == id).map(|e| e.page) else { return };
        if self.views.get(vi).map(crate::DocView::current) != Some(page) || self.chess.reading.is_some() || self.session.chess_book_pgn(id).is_none()
        {
            return;
        }
        let stamp = self.session.chess_stamp(id);
        if self.chess.text_of(id).is_some_and(|t| t.page == page && Some(t.stamp) == stamp) {
            return;
        }
        self.read_chess_text(page, false);
    }
}

/// Whether `name` is a PGN's file name (`.pgn`, in any case).
#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
pub(crate) fn is_pgn_name(name: &str) -> bool {
    std::path::Path::new(name).extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("pgn"))
}

/// What a file name's stem is matched by (plan A9-I7a, finding A6-03): its letters and digits in
/// lower case, every run of anything else (spaces, punctuation, symbols, emoji) one space, none
/// at either end. `📚 Livro_3.Nc3` gives `livro 3 nc3`.
#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
fn name_key(stem: &str) -> String {
    let mut key = String::with_capacity(stem.len());
    let mut gap = false;
    for c in stem.chars() {
        if !c.is_alphanumeric() {
            gap = true;
            continue;
        }
        if gap && !key.is_empty() {
            key.push(' ');
        }
        gap = false;
        key.extend(c.to_lowercase());
    }
    key
}

/// The PGN among `names` (file names in the folder of the PDF named `pdf`) that goes with the
/// PDF: the one named exactly as it is, else the first, in name order, whose stem is the PDF's
/// once symbols, emoji, spaces and case are set aside ([`name_key`]). A PDF whose name has no
/// letter or digit has none. Only an offer: the user says whether to use it.
#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
pub(crate) fn sibling_pgn<'a>(pdf: &str, names: impl IntoIterator<Item = &'a str>) -> Option<&'a str> {
    fn stem(name: &str) -> Option<&str> {
        std::path::Path::new(name).file_stem().and_then(|s| s.to_str())
    }
    let pdf_stem = stem(pdf)?;
    let key = name_key(pdf_stem);
    if key.is_empty() {
        return None;
    }
    let pgns: Vec<&'a str> = names.into_iter().filter(|n| is_pgn_name(n)).collect();
    if let Some(same) = pgns.iter().copied().find(|n| stem(n) == Some(pdf_stem)) {
        return Some(same);
    }
    pgns.into_iter().filter(|n| stem(n).is_some_and(|s| name_key(s) == key)).min()
}

/// A PGN file of at most [`MAX_REFERENCE_BYTES`].
#[cfg(not(target_arch = "wasm32"))]
fn read_pgn(path: &std::path::Path) -> Result<Vec<u8>, String> {
    use std::io::Read;
    let cap = u64::try_from(MAX_REFERENCE_BYTES).unwrap_or(u64::MAX);
    if std::fs::metadata(path).map_err(|e| e.to_string())?.len() > cap {
        return Err(tl!("the file is too large").to_string());
    }
    let mut bytes = Vec::new();
    // One byte past the cap, so a file that grew since is still refused.
    std::fs::File::open(path).and_then(|f| f.take(cap.saturating_add(1)).read_to_end(&mut bytes)).map_err(|e| e.to_string())?;
    if bytes.len() > MAX_REFERENCE_BYTES {
        return Err(tl!("the file is too large").to_string());
    }
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The PGN beside the PDF is the one named as it is, or, failing that, one whose name is the
    /// same once emoji, symbols, spaces and case are set aside (plan A9-I7a, finding A6-03: the
    /// user's books start with an emoji their PGNs don't have).
    #[test]
    fn the_pgn_beside_is_found_by_its_name_set_apart_from_symbols_and_case() {
        assert_eq!(sibling_pgn("📚Livro.pdf", ["Livro.pgn"]), Some("Livro.pgn"));
        let user = "📚Harikrisna Pentala. Beat the French Defense with 3. Nc3.pdf";
        assert_eq!(
            sibling_pgn(user, ["notes.txt", "Harikrisna Pentala. Beat the French Defense with 3. Nc3.pgn"]),
            Some("Harikrisna Pentala. Beat the French Defense with 3. Nc3.pgn")
        );
        // Spaces collapsed, symbols and case set aside, the extension in any case.
        assert_eq!(sibling_pgn("My  Book (2nd ed.).pdf", ["my book 2nd ed.PGN"]), Some("my book 2nd ed.PGN"));
        assert_eq!(sibling_pgn("Livro.pdf", ["LIVRO.Pgn"]), Some("LIVRO.Pgn"));
        // The one named exactly as the PDF wins over one that only matches; else the first by name.
        assert_eq!(sibling_pgn("Livro.pdf", ["livro!.pgn", "Livro.pgn"]), Some("Livro.pgn"));
        assert_eq!(sibling_pgn("📚Livro.pdf", ["livro!.pgn", "Livro.pgn"]), Some("Livro.pgn"));
        // Another name, another file kind, or a PDF named by symbols alone: nothing offered.
        assert_eq!(sibling_pgn("Livro 2.pdf", ["Livro.pgn"]), None);
        assert_eq!(sibling_pgn("Livro.pdf", ["Livro.txt", "Livro.pgn.bak"]), None);
        assert_eq!(sibling_pgn("📚.pdf", ["!!.pgn", ".pgn"]), None);
        assert_eq!(sibling_pgn("", ["Livro.pgn"]), None);
        assert_eq!(name_key("📚 Livro_3.Nc3  "), "livro 3 nc3");
        assert_eq!(name_key("Éé Ñ"), "éé ñ");
    }
}
