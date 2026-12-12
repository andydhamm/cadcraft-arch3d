/// Hardening tests for p27-fold-guide-tests: the six phase-26 guide tests
/// live in tests/it and are declared in main.rs.

/// All six guide_p26 modules are declared in main.rs.
#[test]
fn guide_p26_modules_declared_in_main() {
    let main = include_str!("main.rs");
    let modules = [
        "guide_p26_04_windows",
        "guide_p26_06_levels",
        "guide_p26_09_ceilings",
        "guide_p26_12_13_kitchen",
        "guide_p26_15_materials",
        "guide_p26_23_sun",
    ];
    for m in modules {
        assert!(
            main.contains(&format!("mod {m};")),
            "main.rs must declare `mod {m};`"
        );
    }
}

/// The guide_p26 modules are declared in alphabetical order in main.rs.
#[test]
fn guide_p26_modules_in_alphabetical_order() {
    let main = include_str!("main.rs");
    let modules = [
        "guide_p26_04_windows",
        "guide_p26_06_levels",
        "guide_p26_09_ceilings",
        "guide_p26_12_13_kitchen",
        "guide_p26_15_materials",
        "guide_p26_23_sun",
    ];
    let mut last_pos = 0;
    for m in modules {
        let pos = main
            .find(&format!("mod {m};"))
            .unwrap_or_else(|| panic!("mod {m}; not found"));
        assert!(
            pos > last_pos,
            "mod {m}; must appear after the previous guide_p26 mod line"
        );
        last_pos = pos;
    }
}

/// Each guide_p26 test file has at least one #[test] function.
#[test]
fn guide_p26_files_have_tests() {
    let files = [
        "guide_p26_04_windows.rs",
        "guide_p26_06_levels.rs",
        "guide_p26_09_ceilings.rs",
        "guide_p26_12_13_kitchen.rs",
        "guide_p26_15_materials.rs",
        "guide_p26_23_sun.rs",
    ];
    let dir = env!("CARGO_MANIFEST_DIR");
    for f in files {
        let path = format!("{dir}/tests/it/{f}");
        let content = std::fs::read_to_string(&path)
            .unwrap_or_else(|e| panic!("cannot read {path}: {e}"));
        let test_count = content.matches("#[test]").count();
        assert!(
            test_count > 0,
            "{f} must contain at least one #[test] function (found {test_count})"
        );
    }
}

/// No guide_p26 test file is empty.
#[test]
fn guide_p26_files_are_not_empty() {
    let files = [
        "guide_p26_04_windows.rs",
        "guide_p26_06_levels.rs",
        "guide_p26_09_ceilings.rs",
        "guide_p26_12_13_kitchen.rs",
        "guide_p26_15_materials.rs",
        "guide_p26_23_sun.rs",
    ];
    let dir = env!("CARGO_MANIFEST_DIR");
    for f in files {
        let path = format!("{dir}/tests/it/{f}");
        let content = std::fs::read_to_string(&path)
            .unwrap_or_else(|e| panic!("cannot read {path}: {e}"));
        assert!(
            !content.trim().is_empty(),
            "{f} must not be empty"
        );
    }
}

/// All six guide_p26 test source files exist at their expected paths.
#[test]
fn guide_p26_source_files_exist() {
    let files = [
        "guide_p26_04_windows.rs",
        "guide_p26_06_levels.rs",
        "guide_p26_09_ceilings.rs",
        "guide_p26_12_13_kitchen.rs",
        "guide_p26_15_materials.rs",
        "guide_p26_23_sun.rs",
    ];
    let dir = env!("CARGO_MANIFEST_DIR");
    for f in files {
        let path = format!("{dir}/tests/it/{f}");
        assert!(
            std::path::Path::new(&path).exists(),
            "guide test file missing: {path}"
        );
    }
}

/// The six guide_p26 modules are declared exactly once each in main.rs.
#[test]
fn guide_p26_modules_declared_once_each() {
    let main = include_str!("main.rs");
    let modules = [
        "guide_p26_04_windows",
        "guide_p26_06_levels",
        "guide_p26_09_ceilings",
        "guide_p26_12_13_kitchen",
        "guide_p26_15_materials",
        "guide_p26_23_sun",
    ];
    for m in modules {
        let count = main.matches(&format!("mod {m};")).count();
        assert_eq!(
            count, 1,
            "main.rs must declare `mod {m};` exactly once (found {count})"
        );
    }
}
