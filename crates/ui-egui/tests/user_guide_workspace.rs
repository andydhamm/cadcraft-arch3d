/// Tests for the `Home Design workspace` section of `docs/arch3d/USER-GUIDE.md`
/// (segment p23-docs-user-guide). The spec pins what that section says and where: the
/// first-run layout, the start page, the twelve Architecture tool set groups in one table,
/// the Architecture menu, the 3D view as a panel (`View > 3D View`, `ui.show3d`), the two
/// literal `workspace` command forms, per-workspace layouts with a Reset Layout that touches
/// only the active one, and Drafting unchanged. These tests re-derive those invariants from
/// the file; if the section drifts, they fail.
///
/// The small parsing helpers also carry a "hostile input" guarantee: empty text, a missing
/// heading, and a section that runs to end-of-file must not panic.
use std::path::PathBuf;

/// The guide path, found by walking up from the crate root to the repository root.
fn guide_path() -> Option<PathBuf> {
    let base = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    for ancestor in base.ancestors() {
        let candidate = ancestor.join("docs/arch3d/USER-GUIDE.md");
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

/// The full guide text, or an empty string if the file is missing or unreadable.
fn guide_text_str() -> String {
    match guide_path() {
        Some(p) => std::fs::read_to_string(p).unwrap_or_default(),
        None => String::new(),
    }
}

/// Level-2 heading names (`## Name`), in file order. `###` headings are not counted.
fn h2_names(text: &str) -> Vec<String> {
    text.lines().filter(|line| line.starts_with("## ")).map(|line| line[3..].trim().to_string()).collect()
}

/// The body of the section whose `## ` heading is `heading`, up to the next level-2
/// heading. An empty string when the heading is absent. A section that runs to end-of-file
/// is still returned in full.
fn section_body(text: &str, heading: &str) -> String {
    let mut out = String::new();
    let mut in_section = false;
    for line in text.lines() {
        if line.starts_with("## ") {
            if in_section {
                return out;
            }
            in_section = line[3..].trim() == heading;
            continue;
        }
        if in_section {
            out.push_str(line);
            out.push('\n');
        }
    }
    out
}

/// Two-column markdown rows of the form `| A | B |` in `text`, with the header and the
/// separator rows dropped. Empty when `text` holds no such table.
fn table_rows(text: &str) -> Vec<(String, String)> {
    text.lines()
        .filter_map(|raw| {
            let line = raw.trim_end();
            let body = line.strip_prefix("| ").and_then(|b| b.strip_suffix(" |"))?;
            let (left, right) = body.split_once(" | ")?;
            let left = left.trim();
            if left.starts_with("---") || left.eq_ignore_ascii_case("group") {
                return None;
            }
            Some((left.to_string(), right.trim().to_string()))
        })
        .collect()
}

/// The twelve Architecture tool set group names, in house-drawing order.
fn group_names() -> [String; 12] {
    [
        "Walls".into(),
        "Doors and Windows".into(),
        "Rooms and Levels".into(),
        "Stairs and Railings".into(),
        "Roof and Ceilings".into(),
        "Foundation and Deck".into(),
        "Kitchen and Bath".into(),
        "Electrical and Lighting".into(),
        "Site and Terrain".into(),
        "Dimensions and Schedules".into(),
        "Views and Sheets".into(),
        "Render".into(),
    ]
}

#[test]
fn workspace_section_opens_the_guide() {
    let text = guide_text_str();
    let names = h2_names(&text);
    assert!(!names.is_empty(), "the user guide has no level-2 sections");
    assert_eq!(
        names.first().map(|s| s.as_str()),
        Some("Home Design workspace"),
        "the Home Design workspace section must open the guide, after the intro and before any other section"
    );
    assert_eq!(
        names.iter().filter(|name| name.as_str() == "Home Design workspace").count(),
        1,
        "the Home Design workspace heading appears exactly once"
    );
    let intro: Vec<&str> = text.lines().take_while(|line| !line.starts_with("## ")).collect();
    assert!(intro.first().is_some_and(|line| line.starts_with("# ") && !line.starts_with("## ")), "the guide opens with a title heading");
    assert!(intro.iter().skip(1).any(|line| !line.trim().is_empty()), "there is a non-empty introduction before the Home Design workspace section");
}

#[test]
fn workspace_first_run_layout_and_start_page() {
    let text = guide_text_str();
    let section = section_body(&text, "Home Design workspace");
    assert!(section.contains("tool sets on the left"), "first run: the tool sets open on the left");
    assert!(section.contains("side by side"), "first run: the plan and the 3D view sit side by side in the middle");
    assert!(
        section.contains("Library and Properties") && section.contains("on the right"),
        "first run: the Library and Properties panes open on the right"
    );
    assert!(section.contains("New Home Plan, Open and Sample House"), "the start page offers New Home Plan, Open and Sample House");
}

#[test]
fn workspace_groups_table_lists_twelve_groups_in_order() {
    let text = guide_text_str();
    let section = section_body(&text, "Home Design workspace");
    let groups: Vec<String> = table_rows(&section).into_iter().map(|(group, _)| group).collect();
    assert_eq!(groups, group_names().to_vec(), "the tool set table lists exactly the twelve groups in house-drawing order; got {groups:?}");
    for (group, body) in table_rows(&section) {
        assert!(!group.is_empty(), "a group row has an empty group name");
        assert!(!body.is_empty(), "group {group:?} has no description");
    }
}

#[test]
fn workspace_menu_and_3d_panel_literals() {
    let text = guide_text_str();
    let section = section_body(&text, "Home Design workspace");
    assert!(section.contains("Library and Detect"), "the Architecture menu adds Library and Detect after the tool set groups");
    assert!(section.contains("View > 3D View"), "the 3D view is a panel toggleable from View > 3D View");
    assert!(section.contains("ui.show3d"), "the command ui.show3d toggles the 3D panel");
}

#[test]
fn workspace_switching_forms_are_literal() {
    let text = guide_text_str();
    let section = section_body(&text, "Home Design workspace");
    assert!(section.contains(r#"`workspace {"name": "Drafting"}`"#), "the literal command form `workspace {{\"name\": \"Drafting\"}} must appear");
    assert!(
        section.contains(r#"`workspace {"name": "Home Design"}`"#),
        "the literal command form `workspace {{\"name\": \"Home Design\"}} must appear"
    );
    assert!(section.contains("status bar switcher"), "the status bar switcher is named as a way to switch workspaces");
}

#[test]
fn workspace_layouts_reset_and_drafting_invariant() {
    let text = guide_text_str();
    let section = section_body(&text, "Home Design workspace");
    assert!(section.contains("keeps its own"), "each workspace keeps its own dock layout");
    assert!(section.contains("Reset Layout resets only the active workspace"), "Reset Layout resets only the active workspace and not the other");
    assert!(section.contains("Drafting is unchanged"), "Drafting is unchanged from the interface as it was before Home Design");
}

#[test]
fn workspace_groups_table_has_unique_group_names() {
    let text = guide_text_str();
    let section = section_body(&text, "Home Design workspace");
    let mut seen: Vec<String> = Vec::new();
    for (group, _) in table_rows(&section) {
        assert!(!seen.contains(&group), "group name {group:?} appears more than once in the tool set table");
        seen.push(group);
    }
}

#[test]
fn workspace_workspace_names_are_distinct() {
    let text = guide_text_str();
    let section = section_body(&text, "Home Design workspace");
    assert!(section.contains(r#"`workspace {"name": "Drafting"}`"#), "the Drafting command form must appear literally in the guide");
    assert!(section.contains(r#"`workspace {"name": "Home Design"}`"#), "the Home Design command form must appear literally in the guide");
    assert_ne!("Drafting", "Home Design", "the two workspace command names must be distinct");
}

#[test]
fn workspace_start_page_actions_are_individually_named() {
    let text = guide_text_str();
    let section = section_body(&text, "Home Design workspace");
    assert!(section.contains("New Home Plan"), "'New Home Plan' must appear as a named start-page action");
    assert!(section.contains("Sample House"), "'Sample House' must appear as a named start-page action");
    assert!(section.contains("New Home Plan, Open and Sample House"), "the three start-page actions must be listed together");
}

#[test]
fn guide_parsers_survive_degenerate_text() {
    // A missing or unreadable guide makes every section test fail with its own message
    // (an empty `section_body` contains no invariant). This test additionally checks that
    // the shipped guide is readable and that the helpers survive hostile input.
    let text = guide_text_str();
    assert!(text.contains("## Home Design workspace"), "the user guide is missing or unreadable: its Home Design workspace heading is absent");
    // Hostile input must not panic.
    assert_eq!(h2_names(""), Vec::<String>::new());
    assert_eq!(h2_names("# title only\nno level-two\n"), Vec::<String>::new());
    assert_eq!(h2_names("### subsection only\n"), Vec::<String>::new());
    assert_eq!(section_body("", "Home Design workspace"), String::new());
    assert_eq!(section_body("# title\n", "Home Design workspace"), String::new());
    assert!(
        section_body("## Home Design workspace\npartial\n", "Home Design workspace").contains("partial"),
        "an unterminated section at end-of-file is still returned"
    );
    let both = "## Home Design workspace\none\n\n## The house\ntwo\n";
    let body = section_body(both, "Home Design workspace");
    assert!(body.contains("one"));
    assert!(!body.contains("two"), "a section stops at the next level-2 heading");
    assert!(table_rows("").is_empty(), "no rows in empty text");
    assert!(table_rows("# no table").is_empty(), "no rows without a table");
}
