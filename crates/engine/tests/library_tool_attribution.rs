//! Runs the Python tests of `tools/library/attribution.py` and the tool's `--check` on the real
//! tree, so the Rust gate sees them. Skipped, with a note, when `python3` is not installed.

use std::path::PathBuf;
use std::process::{Command, Output};

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// Runs `python3` with `args` in the repository root; `None` when it is not installed.
fn python(args: &[&str]) -> Option<Output> {
    let root = root();
    match Command::new("python3").current_dir(&root).args(args).env("PYTHONPATH", root.join("tools/library")).output() {
        Ok(o) => Some(o),
        Err(e) => {
            eprintln!("python3 not available ({e}); skipping");
            None
        }
    }
}

fn text(o: &Output) -> String {
    format!("{}\n{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr))
}

#[test]
fn library_attribution_tool_tests_pass() {
    assert!(root().join("tools/library/test_attribution.py").exists(), "missing test_attribution.py");
    if let Some(o) = python(&["-m", "unittest", "test_attribution"]) {
        assert!(o.status.success(), "attribution tool tests failed:\n{}", text(&o));
    }
}

#[test]
fn attribution_table_matches_the_committed_catalogs() {
    if let Some(o) = python(&["tools/library/attribution.py", "--check"]) {
        assert!(o.status.success(), "attribution.py --check failed:\n{}", text(&o));
    }
}
