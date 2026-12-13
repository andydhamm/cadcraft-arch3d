//! Runs the library package tool's Python tests from the repository root.

use std::path::PathBuf;
use std::process::Command;

/// The repository root: two levels up from this crate's manifest directory.
fn repo_root() -> Option<PathBuf> {
    let manifest = std::env::var("CARGO_MANIFEST_DIR").ok()?;
    let mut path = PathBuf::from(manifest);
    for _ in 0..2 {
        path.push("..");
    }
    Some(path)
}

#[test]
fn library_package_tool_tests_pass() {
    // Skip with a note when python3 is not on PATH.
    match Command::new("python3").arg("--version").output() {
        Ok(_) => {}
        Err(e) => {
            eprintln!("skipping library_package_tool_tests_pass: python3 not on PATH ({e})");
            return;
        }
    }
    let root = match repo_root() {
        Some(r) => r,
        None => {
            eprintln!("skipping library_package_tool_tests_pass: CARGO_MANIFEST_DIR not set");
            return;
        }
    };
    let out = Command::new("python3").args(["-m", "unittest", "tools/library/test_package.py"]).current_dir(&root).output();
    let out = match out {
        Ok(o) => o,
        Err(e) => panic!("running python3 failed: {e}"),
    };
    assert!(
        out.status.success(),
        "library package tool tests failed:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr),
    );
}
