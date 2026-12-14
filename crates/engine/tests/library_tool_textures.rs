use std::path::PathBuf;
use std::process::Command;

#[test]
fn library_textures_tool_tests_pass() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let script = root.join("tools/library/test_textures.py");
    assert!(script.exists(), "missing {}", script.display());
    let out = Command::new("python3")
        .current_dir(&root)
        .arg(&script)
        .output()
        .unwrap_or_else(|e| panic!("python3 not available ({e}); cannot run {}", script.display()));
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "test_textures.py failed:\n{}\n{}", stdout, stderr);
}

fn run_python_test(name: &str) {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let script = root.join("tools/library/test_textures.py");
    assert!(script.exists(), "missing {}", script.display());
    let out = Command::new("python3")
        .current_dir(&root)
        .arg(&script)
        .arg(name)
        .output()
        .unwrap_or_else(|e| panic!("python3 not available ({e}); cannot run {}", script.display()));
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "{name} failed:\n{}\n{}", stdout, stderr);
}

#[test]
fn library_textures_tool_skips_non_finite_sizes() {
    run_python_test("TextureCatalogTests.test_non_finite_sizes_are_skipped");
}

#[test]
fn library_textures_tool_skips_derivative_licenses() {
    run_python_test("TextureCatalogTests.test_derivative_licenses_are_skipped");
}

#[test]
fn library_textures_tool_unique_ids_for_duplicate_names() {
    run_python_test("TextureCatalogTests.test_duplicate_names_get_unique_ids_and_files");
}
