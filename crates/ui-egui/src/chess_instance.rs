//! Which running PdfCraft keeps a chess file: each instance holds an exclusively locked
//! `instance-<pid>-<n>.lock` in the chess folder and names it in the games files it writes, so a
//! second instance can tell a live one's files from what a closed or crashed one left. The OS
//! releases the lock when the process dies.

use std::fs::{File, TryLockError};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};

/// The locks of the instances that use one chess folder, and this one's.
#[derive(Clone, Debug)]
pub struct Instances {
    dir: PathBuf,
    /// This instance's lock, held while it runs and shared by the clones. Unset until
    /// [`claim`](Self::claim); `Some(None)` when claiming failed (the folder can't be written, or
    /// the platform has no file locks).
    lock: Arc<OnceLock<Option<InstanceLock>>>,
}

/// An open, exclusively locked `instance-<pid>-<n>.lock` in the folder, released and removed
/// with the last clone of its store.
#[derive(Debug)]
struct InstanceLock {
    name: String,
    path: PathBuf,
    file: File,
}

impl Drop for InstanceLock {
    fn drop(&mut self) {
        let _ = self.file.unlock();
        let _ = std::fs::remove_file(&self.path);
    }
}

/// Tells this process's stores apart: tests make several, and a dropped one's lock is free.
static CLAIMS: AtomicU64 = AtomicU64::new(0);

impl Instances {
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self { dir: dir.into(), lock: Arc::default() }
    }

    /// The folder.
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// Mark the folder as in use by a running instance (see the module doc). Without a lock
    /// (the folder can't be written, or the platform has no file locks) no games are autosaved.
    pub fn claim(&self) {
        self.lock.get_or_init(|| {
            if let Err(e) = pdfcraft_platform::app_dirs::create_private_dir(&self.dir) {
                log::warn!("chess folder {} can't be made: {e}", self.dir.display());
                return None;
            }
            let name = format!("instance-{}-{}.lock", std::process::id(), CLAIMS.fetch_add(1, Ordering::Relaxed));
            let path = self.dir.join(&name);
            let locked = File::options().read(true).write(true).create(true).truncate(false).open(&path).and_then(|file| match file.try_lock() {
                Ok(()) => Ok(file),
                Err(TryLockError::WouldBlock) => Err(std::io::Error::new(std::io::ErrorKind::WouldBlock, "held by another instance")),
                Err(TryLockError::Error(e)) => Err(e),
            });
            match locked {
                Ok(file) => Some(InstanceLock { name, path, file }),
                Err(e) => {
                    let _ = std::fs::remove_file(&path);
                    log::warn!("chess folder {} can't be claimed: {e}", self.dir.display());
                    None
                }
            }
        });
    }

    fn own_lock(&self) -> Option<&InstanceLock> {
        self.lock.get().and_then(Option::as_ref)
    }

    /// The name of this instance's lock file, for the files it writes.
    pub fn instance(&self) -> Option<String> {
        self.own_lock().map(|l| l.name.clone())
    }

    /// Whether `name` is the lock file of another instance that is still running (see
    /// the module doc). `name` is
    /// untrusted: only a plain `instance-….lock` name in the folder is looked at.
    pub(crate) fn held_by_another_instance(&self, name: &str) -> bool {
        if self.own_lock().is_some_and(|l| l.name == name) {
            return false;
        }
        let plain = name.starts_with("instance-")
            && name.ends_with(".lock")
            && !name.contains("..")
            && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '.');
        if !plain {
            return false;
        }
        let path = self.dir.join(name);
        let Ok(file) = File::options().read(true).write(true).open(&path) else { return false };
        match file.try_lock() {
            Err(TryLockError::WouldBlock) => true,
            Ok(()) => {
                let _ = file.unlock();
                drop(file);
                let _ = std::fs::remove_file(&path);
                false
            }
            // Can't tell (no file locks here): taken as gone.
            Err(TryLockError::Error(_)) => false,
        }
    }
}
