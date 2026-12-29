//! The folder a fetch works in.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

/// How the folders are called: a name with a dot is no installed catalog.
const PREFIX: &str = ".fetch-";
/// A folder this old was left by a program that ended in the middle.
const STALE: Duration = Duration::from_secs(24 * 3600);

/// A folder that goes with everything in it when this is dropped.
pub struct Scratch(PathBuf);

impl Scratch {
    /// A new folder in `root`. What an earlier run left there goes first.
    pub fn new(root: &Path) -> std::io::Result<Scratch> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        std::fs::create_dir_all(root)?;
        sweep(root, STALE);
        let dir = root.join(format!("{PREFIX}{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
        // One of a process that had this number and is gone.
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir(&dir)?;
        Ok(Scratch(dir))
    }

    pub fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        if let Err(e) = std::fs::remove_dir_all(&self.0) {
            log::warn!("packages: cannot remove {}: {e}", self.0.display());
        }
    }
}

/// Remove the folders of this kind in `root` that nothing was written to for `age`.
fn sweep(root: &Path, age: Duration) {
    for entry in std::fs::read_dir(root).into_iter().flatten().flatten() {
        let ours = entry.file_name().to_str().is_some_and(|n| n.starts_with(PREFIX)) && entry.file_type().is_ok_and(|t| t.is_dir());
        let old = entry.metadata().and_then(|m| m.modified()).is_ok_and(|t| t.elapsed().is_ok_and(|e| e >= age));
        if ours && old {
            let _ = std::fs::remove_dir_all(entry.path());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_an_earlier_run_left_is_swept_and_catalogs_are_not() {
        let root = std::env::temp_dir().join(format!("cadcraft-packs-sweep-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join(".fetch-1-1")).unwrap();
        std::fs::create_dir_all(root.join("garden")).unwrap();
        sweep(&root, STALE);
        assert!(root.join(".fetch-1-1").is_dir(), "another program may be at work there");
        sweep(&root, Duration::ZERO);
        assert!(!root.join(".fetch-1-1").exists() && root.join("garden").is_dir());
        std::fs::remove_dir_all(root).unwrap();
    }
}
