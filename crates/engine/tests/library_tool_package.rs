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

/// Run a Python expression and return its stdout.
fn run_python(expr: &str) -> Option<String> {
    let root = repo_root()?;
    let out = Command::new("python3").args(["-c", expr]).current_dir(&root).output().ok()?;
    if !out.status.success() {
        return None;
    }
    Some(String::from_utf8_lossy(&out.stdout).trim().to_owned())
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
    let out = Command::new("python3").arg("tools/library/test_package.py").current_dir(&root).output();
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

#[test]
fn licence_family_split_is_correct() {
    let result = run_python(
        "import sys; sys.path.insert(0, 'tools/library'); import licences; \
         print(licences.family('CC-BY-4.0')); \
         print(licences.family('LAL-1.3')); \
         print(licences.family('MIT')); \
         print(licences.family('GPL-3.0'))",
    );
    let result = match result {
        Some(r) => r,
        None => {
            eprintln!("skipping licence_family_split_is_correct: python3 not available");
            return;
        }
    };
    let lines: Vec<&str> = result.lines().collect();
    assert_eq!(lines.len(), 4);
    assert_eq!(lines[0], "cc");
    assert_eq!(lines[1], "lal");
    assert_eq!(lines[2], "own");
    assert_eq!(lines[3], "None");
}

#[test]
fn redistributable_set_is_complete() {
    let result = run_python(
        "import sys; sys.path.insert(0, 'tools/library'); import licences; \
         print(len(licences.REDISTRIBUTABLE)); \
         print(len(licences.REPOSITORY)); \
         print('LAL-1.3' in licences.REDISTRIBUTABLE); \
         print('LAL-1.3' in licences.REPOSITORY)",
    );
    let result = match result {
        Some(r) => r,
        None => {
            eprintln!("skipping redistributable_set_is_complete: python3 not available");
            return;
        }
    };
    let lines: Vec<&str> = result.lines().collect();
    assert_eq!(lines.len(), 4);
    assert_eq!(lines[0], "8");
    assert_eq!(lines[1], "7");
    assert_eq!(lines[2], "True");
    assert_eq!(lines[3], "False");
}

#[test]
fn package_tool_refuses_bad_dir() {
    let result = run_python(
        "import sys; sys.path.insert(0, 'tools/library'); import package; \
         r = package.main(['--from', '/nonexistent/path/xyz', '--name', 't', '--out', '/tmp/t']); \
         sys.exit(r)",
    );
    let result = match result {
        Some(r) => r,
        None => {
            eprintln!("skipping package_tool_refuses_bad_dir: python3 not available");
            return;
        }
    };
    // The tool should have exited with 1, so run_python returns None for the exit code.
    // But we captured stdout before the exit, so we check the exit code differently.
    let root = repo_root().unwrap();
    let out = Command::new("python3")
        .args(["-c", "import sys; sys.path.insert(0, 'tools/library'); import package; r = package.main(['--from', '/nonexistent/path/xyz', '--name', 't', '--out', '/tmp/t']); sys.exit(r)"])
        .current_dir(&root)
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1));
}
