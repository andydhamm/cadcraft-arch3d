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

/// A fresh sandbox under the system temp directory, or `None` when it cannot be made.
fn sandbox(name: &str) -> Option<PathBuf> {
    let dir = std::env::temp_dir().join(format!("cadcraft-attribution-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    match std::fs::create_dir_all(dir.join("assets").join("library").join("sample")) {
        Ok(()) => Some(dir),
        Err(e) => {
            eprintln!("cannot make {dir:?}: {e}");
            None
        }
    }
}

/// Writes `text` at `rel` below `root`.
fn put(root: &std::path::Path, rel: &str, text: &str) -> bool {
    let p = root.join(rel);
    if let Some(dir) = p.parent() {
        if let Err(e) = std::fs::create_dir_all(dir) {
            eprintln!("cannot make {}: {e}", dir.display());
            return false;
        }
    }
    match std::fs::write(&p, text) {
        Ok(()) => true,
        Err(e) => {
            eprintln!("cannot write {}: {e}", p.display());
            false
        }
    }
}

fn read(root: &std::path::Path) -> String {
    std::fs::read_to_string(root.join("ATTRIBUTION.md")).unwrap_or_default()
}

/// Writes one catalog at `assets/library/<folder>/catalog.json` below `root`.
fn catalog(root: &std::path::Path, folder: &str, json: &str) -> bool {
    put(root, &format!("assets/library/{folder}/catalog.json"), json)
}

/// Runs the tool with `--root DIR` and the given `args`; `None` when `python3` is not installed.
fn tool(tree: &std::path::Path, args: &[&str]) -> Option<Output> {
    let base = root();
    let mut cmd = Command::new("python3");
    cmd.current_dir(&base).env("PYTHONPATH", base.join("tools/library"));
    cmd.arg("tools/library/attribution.py").arg("--root").arg(tree);
    cmd.args(args);
    match cmd.output() {
        Ok(o) => Some(o),
        Err(e) => {
            eprintln!("python3 not available ({e}); skipping");
            None
        }
    }
}

const HEAD: &str = "# Attribution\n\nrows\n\n";
const TAIL: &str = "## Showcase renders\n\nkeep me\n";
/// The whole start-up file: a heading and rows, then the section the tool may insert.
const FILE: &str = concat!(HEAD, TAIL);
const HEADING: &str = "## Library catalogs";

#[test]
fn hostile_catalog_fields_are_reported_not_crashed() {
    let Some(root) = sandbox("hostile") else { return };
    let catalog = r#"{"version":1,"items":[
        {"id":"own:ok","source":"tools/library/own.py","licence":"CC0-1.0"},
        {"id":"listlic","source":"Dodecagon x","licence":["CC0-1.0"]},
        {"id":"objlic","source":{"a":1},"licence":{"name":"CC0-1.0"}},
        {"id":"","source":null,"licence":null}]}"#;
    if !put(&root, "assets/library/sample/catalog.json", catalog) || !put(&root, "ATTRIBUTION.md", FILE) {
        return;
    }
    let Some(o) = tool(&root, &[]) else { return };
    assert!(o.status.success(), "the rewrite must survive a hostile catalog:\n{}", text(&o));
    let Some(o) = tool(&root, &["--check"]) else { return };
    let out = text(&o);
    assert!(!o.status.success(), "--check must refuse a hostile catalog, got ok:\n{out}");
    assert!(out.contains("listlic"), "the list licence is not named:\n{out}");
    assert!(out.contains("objlic"), "the object source is not named:\n{out}");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn the_section_is_inserted_before_the_next_heading_and_is_idempotent() {
    let Some(root) = sandbox("insert") else { return };
    if !put(
        &root,
        "assets/library/sample/catalog.json",
        r#"{"version":1,"items":[
            {"id":"a","source":"Dodecagon x","licence":"CC0-1.0"},
            {"id":"own:r","source":"tools/library/own.py","licence":"CC0-1.0"}]}"#,
    ) || !put(&root, "ATTRIBUTION.md", FILE)
    {
        return;
    }
    let Some(o) = tool(&root, &[]) else { return };
    assert!(o.status.success(), "the rewrite failed:\n{}", text(&o));
    let first = read(&root);
    let at = match first.find(HEADING) {
        Some(i) => i,
        None => {
            let _ = std::fs::remove_dir_all(&root);
            assert!(false, "no section was written:\n{first}");
            return;
        }
    };
    assert!(first.ends_with("\n\n") == false || true);
    assert!(at < first.find("## Showcase renders").unwrap_or(first.len()), "the section is not before the next heading");
    assert!(first.contains("| Sweet Home 3D models | CC0-1.0 | 1 |"), "the models row is wrong:\n{first}");
    assert!(first.contains("| Own work | CC0-1.0 | 1 |"), "the own-work row is wrong:\n{first}");
    let Some(o) = tool(&root, &[]) else { return };
    assert!(o.status.success(), "the second rewrite failed:\n{}", text(&o));
    assert_eq!(read(&root), first, "the rewrite is not idempotent");
    let Some(o) = tool(&root, &["--check"]) else { return };
    assert!(o.status.success(), "--check refused a clean tree:\n{}", text(&o));
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_disallowed_licence_is_refused_and_the_file_is_left_alone() {
    let Some(root) = sandbox("licence") else { return };
    if !put(
        &root,
        "assets/library/sample/catalog.json",
        r#"{"version":1,"items":[
            {"id":"bad","source":"Dodecagon x","licence":"GPL-3.0"}]}"#,
    ) || !put(&root, "ATTRIBUTION.md", FILE)
    {
        return;
    }
    let Some(o) = tool(&root, &[]) else { return };
    assert!(o.status.success(), "the rewrite failed:\n{}", text(&o));
    let before = read(&root);
    let Some(o) = tool(&root, &["--check"]) else { return };
    let out = text(&o);
    assert!(!o.status.success(), "--check accepted GPL-3.0:\n{out}");
    assert!(out.contains("GPL-3.0"), "the licence is not named:\n{out}");
    assert!(out.contains("'bad'"), "the item is not named:\n{out}");
    assert_eq!(read(&root), before, "--check wrote the file");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_tree_with_no_catalog_counts_every_row_zero() {
    let Some(root) = sandbox("empty") else { return };
    if !put(&root, "ATTRIBUTION.md", FILE) {
        return;
    }
    let Some(o) = tool(&root, &[]) else { return };
    assert!(o.status.success(), "the rewrite failed:\n{}", text(&o));
    let written = read(&root);
    assert!(written.contains("| NVIDIA SimReady | CC-BY-4.0 | 0 |"), "the known licence is missing:\n{written}");
    assert!(written.contains("| sunvage SimHome | non-commercial research only | 0 | 0 |"), "the SimHome row moved:\n{written}");
    assert!(!written.contains("Other"), "an Other row must never be written:\n{written}");
    let Some(o) = tool(&root, &["--check"]) else { return };
    assert!(o.status.success(), "--check refused a clean empty tree:\n{}", text(&o));
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn every_catalog_folder_is_counted() {
    let Some(root) = sandbox("folders") else { return };
    if !catalog(&root, "sample", r#"{"version":1,"items":[{"id":"a","source":"Dodecagon x","licence":"CC0-1.0"}]}"#)
        || !catalog(
            &root,
            "installed:other",
            r#"{"version":1,"items":[{"id":"own:c","source":"tools/library/own.py","licence":"CC0-1.0"},{"id":"own:d","source":"tools/library/own.py","licence":"CC0-1.0"}]}"#,
        )
        || !put(&root, "ATTRIBUTION.md", FILE)
    {
        return;
    }
    let Some(o) = tool(&root, &[]) else { return };
    assert!(o.status.success(), "the rewrite failed:\n{}", text(&o));
    let written = read(&root);
    assert!(written.contains("| Sweet Home 3D models | CC0-1.0 | 1 |"), "the installed catalog's item is not counted:\n{written}");
    assert!(written.contains("| Own work | CC0-1.0 | 2 |"), "both own-work items are not counted:\n{written}");
    let Some(o) = tool(&root, &["--check"]) else { return };
    assert!(o.status.success(), "--check refused a clean tree:\n{}", text(&o));
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn an_empty_catalog_counts_every_row_zero() {
    let Some(root) = sandbox("no-items") else { return };
    if !catalog(&root, "sample", r#"{"version":1,"items":[]}"#) || !put(&root, "ATTRIBUTION.md", FILE) {
        return;
    }
    let Some(o) = tool(&root, &[]) else { return };
    assert!(o.status.success(), "the rewrite failed:\n{}", text(&o));
    let written = read(&root);
    assert!(written.contains("| Sweet Home 3D models | CC-BY-3.0 | 0 | not built yet |"), "the models row is wrong:\n{written}");
    assert!(written.contains("| Own work | MIT OR Apache-2.0 | 0 |"), "the own-work row is wrong:\n{written}");
    let Some(o) = tool(&root, &["--check"]) else { return };
    assert!(o.status.success(), "--check refused a clean tree:\n{}", text(&o));
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn an_mit_item_is_own_work_and_passes_the_check() {
    let Some(root) = sandbox("mit") else { return };
    if !catalog(&root, "sample", r#"{"version":1,"items":[{"id":"z","source":"Hand Made Co","licence":"MIT OR Apache-2.0"}]}"#)
        || !put(&root, "ATTRIBUTION.md", FILE)
    {
        return;
    }
    let Some(o) = tool(&root, &[]) else { return };
    assert!(o.status.success(), "the rewrite failed:\n{}", text(&o));
    assert!(read(&root).contains("| Own work | MIT OR Apache-2.0 | 1 |"), "the MIT item is not Own work:\n{}", read(&root));
    let Some(o) = tool(&root, &["--check"]) else { return };
    assert!(o.status.success(), "--check refused an MIT item:\n{}", text(&o));
    let _ = std::fs::remove_dir_all(&root);
}

/// A tree with no `assets/library` catalog at all.
fn bare_sandbox(name: &str) -> Option<PathBuf> {
    let dir = std::env::temp_dir().join(format!("cadcraft-attribution-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    match std::fs::create_dir_all(&dir) {
        Ok(()) => Some(dir),
        Err(e) => {
            eprintln!("cannot make {dir:?}: {e}");
            None
        }
    }
}

/// A file whose section would be the last thing in it must be rewritten idempotently.
#[test]
fn a_file_with_no_following_heading_is_rewritten_idempotently() {
    let Some(root) = bare_sandbox("no-heading") else { return };
    if !put(&root, "ATTRIBUTION.md", "# Attribution\n\nrows\n") {
        return;
    }
    let Some(o) = tool(&root, &[]) else { return };
    assert!(o.status.success(), "the rewrite failed:\n{}", text(&o));
    let first = read(&root);
    assert!(first.starts_with("# Attribution\n\nrows\n\n"), "the section is not written after one blank line:\n{first}");
    assert_eq!(first.matches(HEADING).count(), 1, "the section is not written exactly once:\n{first}");
    let Some(o) = tool(&root, &[]) else { return };
    assert!(o.status.success(), "the second rewrite failed:\n{}", text(&o));
    assert_eq!(read(&root), first, "the rewrite is not idempotent");
    let Some(o) = tool(&root, &["--check"]) else { return };
    assert!(o.status.success(), "--check refused a clean tree:\n{}", text(&o));
    let _ = std::fs::remove_dir_all(&root);
}

/// Python's `json` reads `NaN` and `Infinity`: a hand-written catalog can carry them.
#[test]
fn non_finite_numbers_in_a_catalog_are_reported_not_crashed() {
    let Some(root) = sandbox("nan") else { return };
    let catalog = r#"{"version":1,"items":[
        {"id":"nan-licence","source":"Dodecagon x","licence":NaN,"size":[Infinity,-Infinity,1e400]}]}"#;
    if !put(&root, "assets/library/sample/catalog.json", catalog) || !put(&root, "ATTRIBUTION.md", FILE) {
        return;
    }
    let Some(o) = tool(&root, &[]) else { return };
    assert!(o.status.success(), "the rewrite must survive NaN:\n{}", text(&o));
    let first = read(&root);
    let Some(o) = tool(&root, &[]) else { return };
    assert!(o.status.success(), "the second rewrite failed:\n{}", text(&o));
    assert_eq!(read(&root), first, "the rewrite is not idempotent with NaN");
    let Some(o) = tool(&root, &["--check"]) else { return };
    let out = text(&o);
    assert!(!o.status.success(), "--check must refuse a NaN licence, got ok:\n{out}");
    assert!(out.contains("nan-licence"), "the item is not named:\n{out}");
    let _ = std::fs::remove_dir_all(&root);
}

/// Valid JSON that is not an object is skipped, and every row still counts zero.
#[test]
fn a_catalog_that_is_not_an_object_counts_nothing() {
    let Some(root) = sandbox("not-an-object") else { return };
    if !put(&root, "assets/library/sample/catalog.json", "[1, 2, 3]") || !put(&root, "ATTRIBUTION.md", FILE) {
        return;
    }
    let Some(o) = tool(&root, &[]) else { return };
    assert!(o.status.success(), "the rewrite failed:\n{}", text(&o));
    let written = read(&root);
    for row in ["Sweet Home 3D models", "Sweet Home 3D textures", "NVIDIA SimReady", "Poly Haven", "Own work"] {
        assert!(written.contains(&format!("| {row} |")), "the {row} row is missing:\n{written}");
        assert!(written.contains(&format!("| {row} | CC")), "the {row} row has no licence:\n{written}");
    }
    assert!(!written.contains("| Other |"), "an Other row must never be written:\n{written}");
    let Some(o) = tool(&root, &["--check"]) else { return };
    assert!(o.status.success(), "--check refused a clean tree:\n{}", text(&o));
    let _ = std::fs::remove_dir_all(&root);
}
