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
