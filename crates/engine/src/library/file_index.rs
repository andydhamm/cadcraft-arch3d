//! What the library remembers of the model files in the local folders, so that a folder is read and
//! decoded once and not at every reload and every start of the program.
//!
//! A file is known by its path and its [`FileStamp`]; when either differs it is read again. The
//! index is kept in memory and in `local-files.json` in the user dir, which only the program that
//! wrote it believes: another build may read a file differently.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use serde::{Deserialize, Serialize};

/// The index file in the user dir.
const INDEX_FILE: &str = "local-files.json";
/// A file changed more recently than this is not remembered: a second change in the same tick of the
/// file system's clock could look like the first.
const SETTLE: Duration = if cfg!(test) { Duration::from_millis(20) } else { Duration::from_secs(2) };

/// Tells one state of a file from another without reading it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileStamp {
    len: u64,
    /// When its content was written, since 1970.
    modified: Duration,
    /// When anything about it changed (Unix) and which file it is: a file put in place of another
    /// one with its times kept is another file.
    changed: Option<(Duration, u64)>,
}

impl FileStamp {
    /// The stamp of the regular file `path`; `None` for anything else.
    pub fn of(path: &Path) -> Option<FileStamp> {
        let meta = std::fs::symlink_metadata(path).ok().filter(|m| m.file_type().is_file())?;
        let modified = meta.modified().ok()?.duration_since(SystemTime::UNIX_EPOCH).ok()?;
        Some(FileStamp { len: meta.len(), modified, changed: changed(&meta) })
    }

    /// [`FileStamp::of`] a file whose last change is long enough ago to trust the stamp.
    pub fn settled(path: &Path) -> Option<FileStamp> {
        let stamp = FileStamp::of(path)?;
        let last = stamp.changed.map_or(stamp.modified, |(c, _)| c.max(stamp.modified));
        let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).ok()?;
        (now.checked_sub(last)? > SETTLE).then_some(stamp)
    }
}

#[cfg(unix)]
fn changed(meta: &std::fs::Metadata) -> Option<(Duration, u64)> {
    use std::os::unix::fs::MetadataExt;
    Some((Duration::new(u64::try_from(meta.ctime()).ok()?, u32::try_from(meta.ctime_nsec()).ok()?), meta.ino()))
}

#[cfg(not(unix))]
fn changed(_: &std::fs::Metadata) -> Option<(Duration, u64)> {
    None
}

/// What the library keeps of one model file.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FileFacts {
    /// Width, depth and height, or why the file cannot be read; no size for a sky.
    pub extents: Result<Option<[f64; 3]>, String>,
    /// Tells its content apart from any other ([`super::catalog::content_key`]).
    pub content: (u64, usize),
}

/// The remembered files, by path.
#[derive(Clone, Debug, Default)]
pub struct FileIndex {
    files: BTreeMap<PathBuf, (FileStamp, FileFacts)>,
    /// Something was learned or forgotten since the index was last saved.
    changed: bool,
}

/// The index as it is stored.
#[derive(Serialize, Deserialize)]
struct Stored {
    made_by: String,
    files: Vec<(PathBuf, FileStamp, FileFacts)>,
}

/// The program that is running: its version and its file.
fn this_program() -> Option<String> {
    let stamp = FileStamp::of(&std::fs::canonicalize(std::env::current_exe().ok()?).ok()?)?;
    Some(format!("{} {} {}", env!("CARGO_PKG_VERSION"), stamp.len, stamp.modified.as_nanos()))
}

impl FileIndex {
    /// The index saved in `user_dir` by this program; empty without one.
    pub fn load(user_dir: &Path) -> FileIndex {
        let read = crate::capped_read::read_capped(&user_dir.join(INDEX_FILE), super::catalog::MAX_CATALOG_BYTES).ok();
        let stored = read.and_then(|b| serde_json::from_slice::<Stored>(&b).ok()).filter(|s| Some(&s.made_by) == this_program().as_ref());
        let files = stored.into_iter().flat_map(|s| s.files).map(|(path, stamp, facts)| (path, (stamp, facts))).collect();
        FileIndex { files, changed: false }
    }

    /// Write the index to `user_dir` when it changed. It only saves time, so a folder that cannot be
    /// written is no error.
    pub fn save(&mut self, user_dir: &Path) {
        if !std::mem::take(&mut self.changed) {
            return;
        }
        let Some(made_by) = this_program() else { return };
        let files = self.files.iter().map(|(path, (stamp, facts))| (path.clone(), *stamp, facts.clone())).collect();
        let saved = serde_json::to_vec(&Stored { made_by, files })
            .map_err(|e| e.to_string())
            .and_then(|text| crate::atomic_write::write_atomic_making_folders(&user_dir.join(INDEX_FILE), &text).map_err(|e| e.to_string()));
        if let Err(e) = saved {
            log::warn!("library: cannot save {INDEX_FILE}: {e}");
        }
    }

    /// Forget the files that are in none of the folders `roots`.
    pub fn keep_under(&mut self, roots: &[&Path]) {
        let before = self.files.len();
        self.files.retain(|path, _| roots.iter().any(|r| path.starts_with(r)));
        self.changed |= self.files.len() != before;
    }

    /// The facts of `paths`, in order: remembered for a file that has not changed, else what `read`
    /// finds, several files at a time.
    pub fn facts(&mut self, paths: &[PathBuf], read: &(dyn Fn(&Path) -> FileFacts + Sync)) -> Vec<FileFacts> {
        use std::sync::Mutex;
        use std::sync::atomic::{AtomicUsize, Ordering};
        let stamps: Vec<Option<FileStamp>> = paths.iter().map(|p| FileStamp::settled(p)).collect();
        let known = |i: usize| {
            let (stamp, facts) = self.files.get(paths.get(i)?)?;
            (Some(stamp) == stamps.get(i)?.as_ref()).then(|| facts.clone())
        };
        let mut out: Vec<Option<FileFacts>> = (0..paths.len()).map(known).collect();
        let unread: Vec<usize> = out.iter().enumerate().filter(|(_, f)| f.is_none()).map(|(i, _)| i).collect();
        let (next, made) = (AtomicUsize::new(0), Mutex::new(Vec::new()));
        let work = || {
            while let Some(&i) = unread.get(next.fetch_add(1, Ordering::Relaxed)) {
                let Some(path) = paths.get(i) else { continue };
                let facts = read(path);
                made.lock().unwrap_or_else(std::sync::PoisonError::into_inner).push((i, facts));
            }
        };
        // The pictures of a model take many times its file's size while they are read.
        let threads = std::thread::available_parallelism().map_or(1, |n| n.get().min(8)).min(unread.len());
        if threads < 2 {
            work();
        } else {
            std::thread::scope(|scope| (0..threads).for_each(|_| drop(scope.spawn(work))));
        }
        for (i, facts) in made.into_inner().unwrap_or_else(std::sync::PoisonError::into_inner) {
            let (Some(path), Some(stamp)) = (paths.get(i), stamps.get(i)) else { continue };
            // A file that changed while it was read is read again the next time.
            if let Some(stamp) = stamp.filter(|s| FileStamp::of(path) == Some(*s)) {
                self.files.insert(path.clone(), (stamp, facts.clone()));
                self.changed = true;
            }
            if let Some(slot) = out.get_mut(i) {
                *slot = Some(facts);
            }
        }
        out.into_iter().map(|f| f.unwrap_or(FileFacts { extents: Err("the file was not read".into()), content: (0, 0) })).collect()
    }
}
