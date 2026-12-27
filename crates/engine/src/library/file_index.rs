//! What the library remembers of the model files in the local folders, so that a folder is read and
//! decoded once and not at every reload and every start of the program.
//!
//! A file is known by its path and its [`FileStamp`]; when either differs it is read again. What is
//! wrong in a file is remembered like its size; that it could not be read at all is not. The index is kept in memory and in `local-files.json` in the user dir, which only the program that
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
    /// When its content was written.
    modified: Since1970,
    /// When anything about it changed (Unix) and which file it is: a file put in place of another
    /// one with its times kept is another file.
    changed: Option<(Since1970, u64)>,
}

/// A time in seconds, a negative number before 1970, and the nanoseconds after it.
type Since1970 = (i64, u32);

fn since_1970(time: SystemTime) -> Option<Since1970> {
    match time.duration_since(SystemTime::UNIX_EPOCH) {
        Ok(d) => Some((i64::try_from(d.as_secs()).ok()?, d.subsec_nanos())),
        Err(before) => {
            let d = before.duration();
            let (secs, nanos) = (i64::try_from(d.as_secs()).ok()?.checked_neg()?, d.subsec_nanos());
            Some(if nanos == 0 { (secs, 0) } else { (secs.checked_sub(1)?, 1_000_000_000 - nanos) })
        }
    }
}

impl FileStamp {
    /// The stamp of the regular file `path`; `None` for anything else.
    pub fn of(path: &Path) -> Option<FileStamp> {
        let meta = std::fs::symlink_metadata(path).ok().filter(|m| m.file_type().is_file())?;
        Some(FileStamp { len: meta.len(), modified: since_1970(meta.modified().ok()?)?, changed: changed(&meta) })
    }

    /// [`FileStamp::of`] a file whose last change is not a moment ago, so that the stamp can be
    /// trusted. The system keeps the time of the change by itself; the time in the file's own date
    /// can be anything, also still to come, and counts only where there is no other.
    pub fn settled(path: &Path) -> Option<FileStamp> {
        let stamp = FileStamp::of(path)?;
        let nanos = |(secs, nanos): Since1970| i128::from(secs) * 1_000_000_000 + i128::from(nanos);
        let last = stamp.changed.map_or(stamp.modified, |(changed, _)| changed);
        let ago = nanos(since_1970(SystemTime::now())?) - nanos(last);
        (ago.unsigned_abs() > SETTLE.as_nanos()).then_some(stamp)
    }
}

#[cfg(unix)]
fn changed(meta: &std::fs::Metadata) -> Option<(Since1970, u64)> {
    use std::os::unix::fs::MetadataExt;
    Some(((meta.ctime(), u32::try_from(meta.ctime_nsec()).ok()?), meta.ino()))
}

#[cfg(not(unix))]
fn changed(_: &std::fs::Metadata) -> Option<(Since1970, u64)> {
    None
}

/// What the library keeps of one model file.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FileFacts {
    /// Width, depth and height, or what is wrong with the file; no size for a sky.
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
    Some(format!("{} {} {}.{}", env!("CARGO_PKG_VERSION"), stamp.len, stamp.modified.0, stamp.modified.1))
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
    /// finds, several files at a time. An error of `read` is no fact about the file: a disk or a
    /// share that failed for a moment is asked again the next time.
    pub fn facts(&mut self, paths: &[PathBuf], read: &(dyn Fn(&Path) -> Result<FileFacts, String> + Sync)) -> Vec<Result<FileFacts, String>> {
        use std::sync::Mutex;
        use std::sync::atomic::{AtomicUsize, Ordering};
        let stamps: Vec<Option<FileStamp>> = paths.iter().map(|p| FileStamp::settled(p)).collect();
        let known = |i: usize| {
            let (stamp, facts) = self.files.get(paths.get(i)?)?;
            (Some(stamp) == stamps.get(i)?.as_ref()).then(|| Ok(facts.clone()))
        };
        let mut out: Vec<Option<Result<FileFacts, String>>> = (0..paths.len()).map(known).collect();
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
            if let (Ok(facts), Some(stamp)) = (&facts, stamp.filter(|s| FileStamp::of(path) == Some(*s))) {
                self.files.insert(path.clone(), (stamp, facts.clone()));
                self.changed = true;
            }
            if let Some(slot) = out.get_mut(i) {
                *slot = Some(facts);
            }
        }
        out.into_iter().map(|f| f.unwrap_or_else(|| Err("the file was not read".into()))).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::temp_dir::TempDir;
    use std::sync::atomic::{AtomicUsize, Ordering};

    /// A share that did not answer for a moment says nothing about the file: it is read again the next time,
    /// also by the next start of the program. What is wrong in the file itself stays known.
    #[test]
    fn a_failed_read_is_tried_again_and_a_bad_file_is_not() {
        let dir = TempDir::new("file-index-read");
        let paths: Vec<PathBuf> = ["flaky.glb", "bad.glb"].iter().map(|n| dir.join(n)).collect();
        paths.iter().for_each(|p| std::fs::write(p, b"model").unwrap());
        std::thread::sleep(Duration::from_millis(40));
        let reads = AtomicUsize::new(0);
        let facts = |extents| FileFacts { extents, content: (7, 5) };
        let first = |p: &Path| {
            reads.fetch_add(1, Ordering::Relaxed);
            if p.ends_with("flaky.glb") { Err("cannot read it".to_string()) } else { Ok(facts(Err("no model".into()))) }
        };
        let mut index = FileIndex::load(&dir);
        let got = index.facts(&paths, &first);
        assert_eq!(got, [Err("cannot read it".to_string()), Ok(facts(Err("no model".into())))]);
        index.save(&dir);
        for mut index in [index, FileIndex::load(&dir)] {
            reads.store(0, Ordering::Relaxed);
            let then = |_: &Path| {
                reads.fetch_add(1, Ordering::Relaxed);
                Ok(facts(Ok(Some([1.0, 2.0, 3.0]))))
            };
            let got = index.facts(&paths, &then);
            assert_eq!(got, [Ok(facts(Ok(Some([1.0, 2.0, 3.0])))), Ok(facts(Err("no model".into())))]);
            assert_eq!(reads.load(Ordering::Relaxed), 1);
        }
    }

    /// A file unpacked with a time that is still to come, or one of long ago, does not change by itself.
    #[test]
    fn a_file_of_another_time_has_a_stamp_to_trust() {
        let dir = TempDir::new("file-index-times");
        let path = dir.join("chair.glb");
        std::fs::write(&path, b"model").unwrap();
        let hour = Duration::from_secs(3600);
        for time in [SystemTime::now() + 2 * hour, SystemTime::UNIX_EPOCH - 2 * hour, SystemTime::now() - 2 * hour] {
            std::fs::File::options().write(true).open(&path).unwrap().set_modified(time).unwrap();
            std::thread::sleep(Duration::from_millis(40));
            let stamp = FileStamp::settled(&path);
            assert!(stamp.is_some(), "{time:?}");
            assert_eq!(stamp, FileStamp::of(&path));
        }
        std::fs::File::options().write(true).open(&path).unwrap().set_modified(SystemTime::now()).unwrap();
        assert!(FileStamp::settled(&path).is_none(), "it changed just now");
    }
}
