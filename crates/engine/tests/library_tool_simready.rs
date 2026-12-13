//! Runs the simready/simhome tool tests (Python 3, standard library) from the
//! workspace root, the way the package tool's Rust tests do.

use std::path::Path;
use std::process::Command;

/// The workspace root: the first ancestor of this crate with a workspace
/// `Cargo.toml`.
fn workspace_root() -> std::path::PathBuf {
    let mut dir = Path::new(env!("CARGO_MANIFEST_DIR")).to_path_buf();
    while let Some(parent) = dir.parent() {
        let manifest = parent.join("Cargo.toml");
        if manifest.is_file() {
            if let Ok(text) = std::fs::read_to_string(&manifest) {
                if text.contains("[workspace]") {
                    return parent.to_path_buf();
                }
            }
        }
        dir = parent.to_path_buf();
    }
    dir
}

#[test]
fn library_simready_tool_tests_pass() {
    let root = workspace_root();
    let out = Command::new("python3").args(["tools/library/test_simready.py"]).current_dir(&root).output().expect("failed to run python3");
    assert!(
        out.status.success(),
        "simready tool tests failed\n--- stdout ---\n{}\n--- stderr ---\n{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr),
    );
}
