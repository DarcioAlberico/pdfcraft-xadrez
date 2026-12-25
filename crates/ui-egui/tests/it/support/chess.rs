//! The app the chess, eraser and knife tests drive: its pickers answer what the test says, and what
//! it saves goes to disk.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use craft::host::{FileError, Files, Host, InlineJobs, NoPickFiles, PendingPick, PickId, PickKind, PickRequest, Picked, WriteIntent};
use pdfcraft_ui_egui::PdfCraftApp;
use pdfcraft_ui_egui::side_panels::PanelId;

use super::{app_info, test_app};

/// What the pickers of a test's apps answer, until it says otherwise.
#[derive(Default)]
struct Answers {
    opens: Option<Vec<PathBuf>>,
    saves: Option<PathBuf>,
}

thread_local! {
    /// Each test runs on its own thread: every app it makes asks here.
    static FILES: RefCell<Arc<TestFiles>> = RefCell::default();
}

/// The file service of a test: reads and writes go to disk, and pickers answer from [`Answers`].
#[derive(Default)]
struct TestFiles {
    disk: NoPickFiles,
    answers: Mutex<Answers>,
    ready: Mutex<Vec<(PickId, Picked)>>,
}

impl TestFiles {
    fn answer(&self, kind: PickKind) -> Picked {
        let answers = self.answers.lock().unwrap_or_else(PoisonError::into_inner);
        match kind {
            PickKind::Save => answers.saves.clone().map_or(Picked::Cancelled, |path| Picked::Saved { path, file_type: None }),
            _ => answers.opens.clone().map_or(Picked::Cancelled, Picked::Paths),
        }
    }

    fn put(&self, id: PickId, picked: Picked) {
        self.ready.lock().unwrap_or_else(PoisonError::into_inner).push((id, picked));
    }
}

impl Files for TestFiles {
    fn pick(&self, request: PickRequest) -> PickId {
        let picked = self.answer(request.kind);
        let id = self.disk.pick(request);
        self.disk.forget(id);
        self.put(id, picked);
        id
    }

    fn take_answer(&self, id: PickId) -> Option<Picked> {
        let mut ready = self.ready.lock().unwrap_or_else(PoisonError::into_inner);
        let at = ready.iter().position(|(ticket, _)| *ticket == id)?;
        Some(ready.remove(at).1)
    }

    fn forget(&self, id: PickId) {
        self.ready.lock().unwrap_or_else(PoisonError::into_inner).retain(|(ticket, _)| *ticket != id);
    }

    fn pending_pick(&self) -> Option<PendingPick> {
        None
    }

    fn read(&self, path: &Path) -> Result<Vec<u8>, FileError> {
        self.disk.read(path)
    }

    fn write(&self, path: &Path, bytes: &[u8], intent: WriteIntent) -> Result<bool, FileError> {
        self.disk.write(path, bytes, intent)
    }

    fn exists(&self, path: &Path) -> bool {
        self.disk.exists(path)
    }

    fn last_folder(&self, _purpose: &str) -> Option<PathBuf> {
        None
    }

    fn save(&self, request: PickRequest, bytes: Vec<u8>) -> PickId {
        let mut picked = self.answer(PickKind::Save);
        if let Picked::Saved { path, .. } = &picked
            && let Err(e) = self.disk.write(path, &bytes, WriteIntent::SaveAs)
        {
            picked = Picked::Unavailable(e.to_string());
        }
        let id = self.disk.pick(request);
        self.disk.forget(id);
        self.put(id, picked);
        id
    }

    fn can_pick(&self) -> bool {
        true
    }

    fn browser_saves(&self) -> bool {
        false
    }
}

fn files() -> Arc<TestFiles> {
    FILES.with_borrow(Arc::clone)
}

/// From now on the pickers that open files or a folder answer `paths`; `None`, that they were cancelled.
pub fn answer_opens<P: Into<PathBuf>>(paths: Option<Vec<P>>) {
    files().answers.lock().unwrap_or_else(PoisonError::into_inner).opens = paths.map(|p| p.into_iter().map(Into::into).collect());
}

/// From now on the save pickers answer `path`; `None`, that they were cancelled.
pub fn answer_saves(path: Option<String>) {
    files().answers.lock().unwrap_or_else(PoisonError::into_inner).saves = path.map(Into::into);
}

/// The app over [`TestFiles`], its jobs on threads.
pub fn chess_app() -> PdfCraftApp {
    test_app(Arc::new(Host::builder(app_info()).files(files()).build()))
}

/// [`chess_app`], its jobs run where they are asked for.
pub fn inline_chess_app() -> PdfCraftApp {
    let mut app = test_app(Arc::new(Host::builder(app_info()).files(files()).jobs(Arc::new(InlineJobs)).build()));
    app.run_inline = true;
    app
}

/// Does `action` in the app's dock, under every permission, as a drag in it would.
pub fn dock(app: &mut PdfCraftApp, action: craft::behavior::dock::Action<PanelId>) {
    Arc::make_mut(&mut app.dock).apply(action, false, |_| craft::behavior::dock::Permissions::ALL).expect("the dock takes the action");
}

/// Makes the column of the right panel shown `width` points wide, as its divider dragged there does.
pub fn right_panel_width(app: &mut PdfCraftApp, width: f32) {
    let panel = PanelId::from(app.right().expect("a right panel shows"));
    dock(app, craft::behavior::dock::Action::resize_column(panel, width));
}
