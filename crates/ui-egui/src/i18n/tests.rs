use std::collections::BTreeSet;

use super::*;
use crate::{CadApp, Services};
use cadcraft_engine::Session;
use serde_json::json;

fn placeholders(text: &str) -> BTreeSet<&str> {
    text.split('{').skip(1).filter_map(|s| s.split_once('}').map(|(key, _)| key)).collect()
}

/// Languages with a catalog (every one but English).
fn translated() -> impl Iterator<Item = &'static Language> {
    LANGUAGES.iter().filter(|l| !l.source.is_empty())
}

/// Render Look's warning that the active camera has its own look is said in the window's
/// language, not in English only, and stays one line.
#[test]
fn camera_own_look_note_is_translated() {
    let key = "The active camera has its own look, so Render Look changes only the drawing's look. Change the camera's with Edit Camera.";
    for language in ["uk", "zh"] {
        let said = tr(language, key);
        assert_ne!(said, key, "{language}: the camera-own-look note is not translated");
        assert!(!said.is_empty() && !said.contains('\n'), "{language}: one line, as in English: {said}");
    }
}

/// The Bounce light keyword and its prompt have rows in the Ukrainian and Chinese catalogs,
/// like the other Render Look keywords.
#[test]
fn bounce_light_keyword_and_prompt_are_translated() {
    for language in ["uk", "zh"] {
        for key in ["Bounce light", "Bounce light on/off:"] {
            let said = tr(language, key);
            assert_ne!(said, key, "{language}: {key} is not translated");
            assert!(!said.is_empty(), "{language}: {key} has an empty translation");
        }
    }
}

/// The probe texture's refusal is said in the window's language, not in English only.
#[test]
fn probe_texture_notice_is_translated() {
    let key = "The graphics card has no room for the light that rooms reflect: the 3D view is drawn without it.";
    for language in ["uk", "zh"] {
        let said = tr(language, key);
        assert_ne!(said, key, "{language}: the probe texture notice is not translated");
        assert!(!said.is_empty() && !said.contains('\n'), "{language}: one sentence, as in English: {said}");
    }
}

#[test]
fn catalog_is_valid_and_preserves_placeholders_and_ellipses() {
    for language in &LANGUAGES {
        let (catalog, errors) = parse(language.source);
        assert!(errors.is_empty(), "{}: {errors:?}", language.code);
        for ((context, key), value) in catalog {
            assert!(["", "menu", "justify", "@plural"].contains(&context), "unknown context: {context}");
            let forms: Vec<_> = if context == "@plural" { value.split('|').collect() } else { vec![value] };
            if context == "@plural" {
                assert_eq!(forms.len(), language.plural_forms, "{}: {key}", language.code);
            }
            for form in forms {
                assert_eq!(placeholders(key), placeholders(form), "{key}");
                for suffix in ["...", "…"] {
                    assert_eq!(key.ends_with(suffix), form.ends_with(suffix), "{key}");
                }
            }
        }
        assert_eq!(tr(language.code, "a future untranslated label"), "a future untranslated label");
    }
    let (parsed, errors) = parse("broken\n\tOpen\tВідкрити\n\tOpen\tВідкрити\n\tEmpty\t\n");
    assert_eq!(parsed.len(), 1);
    assert_eq!(errors.len(), 3);
    assert_eq!(tr("unknown", "Open"), "Open");
}

#[test]
fn chinese_supplement_fills_only_missing_ordinary_labels() {
    let (mut entries, _) = parse("\tExisting label\tlocal\nmenu\tExisting label\tlocal menu\n");
    merge_ordinary_zh(&mut entries, "\tExisting label\tshared\n\tMissing label\tshared\nmenu\tIgnored label\tshared menu\n");
    assert_eq!(entries.get(&("", "Existing label")).copied(), Some("local"));
    assert_eq!(entries.get(&("menu", "Existing label")).copied(), Some("local menu"));
    assert_eq!(entries.get(&("", "Missing label")).copied(), Some("shared"));
    assert!(!entries.contains_key(&("menu", "Ignored label")));
}

#[test]
fn installed_chinese_supplement_serves_ordinary_and_menu_lookups() {
    const KEY: &str = "Construction Geometry";
    let (projection, errors) = parse(include_str!("zh_shared.tsv"));
    assert!(errors.is_empty(), "{errors:?}");
    assert_eq!(projection.len(), 1);
    let translated = projection[&("", KEY)];
    assert_ne!(translated, KEY);
    assert_eq!(tr("zh", KEY), translated);
    assert_eq!(tr_menu("zh", KEY), translated);
    with_language("zh", || {
        assert_eq!(t(KEY), translated);
        assert_eq!(menu(KEY), translated);
        assert_eq!(t("Construction Line"), "构造线");
        assert_eq!(t("a future untranslated label"), "a future untranslated label");
    });
    assert_eq!(tr("en", KEY), KEY);
}

#[test]
fn vi_center_justification_differs_from_the_center_object_snap() {
    let ordinary = tr("vi", "Center");
    let justification = tr_justify("vi", "Center");
    assert_ne!(ordinary, "Center");
    assert_ne!(justification, "Center");
    assert_ne!(ordinary, justification);
    assert_ne!(justification, tr_justify("vi", "Middle"));
    with_language("vi", || {
        assert_eq!(t("Center"), ordinary);
        assert_eq!(justify("Center"), justification);
    });
}

/// A prompt with options is translated without its own "or": the command line adds the
/// translated " or [" before the options ("Select polyline or [Multiple]").
#[test]
fn prompts_with_options_leave_or_to_the_command_line() {
    assert_eq!(format!("{}{}", tr("de", "Select polyline"), tr("de", " or [")), "Wählen Sie eine Polylinie oder [");
    assert_eq!(format!("{}{}", tr("ko", "Specify helix height"), tr("ko", " or [")), "나선 높이 지정 또는 [");
    assert_eq!(format!("{}{}", tr("zh", "Enter delta length"), tr("zh", " or [")), "输入增量长度 或 [");
    assert_eq!(format!("{}{}", tr("vi", "Select polyline"), tr("vi", " or [")), "Chọn polyline hoặc [");
    assert_eq!(format!("{}{}", tr("vi", "Specify base radius"), tr("vi", " or [")), "Chỉ định bán kính đáy hoặc [");
}

/// What each language shows in English for now. Missing translations never fail a build:
/// `cargo xtask i18n`, a step of `cargo xtask ci`, runs this to print the list.
#[test]
#[ignore = "a report, printed by `cargo xtask i18n`"]
fn translation_gaps() {
    for language in translated() {
        let mut missing: BTreeSet<String> = missing_commands_menus_tools_and_snap_labels(language.code).into_iter().collect();
        missing.extend(missing_marked_ui_literals(language.code));
        missing.extend(missing_property_labels(language.code));
        if missing.is_empty() {
            println!("{}: nothing missing", language.code);
            continue;
        }
        println!("{}: {} strings fall back to English", language.code, missing.len());
        for source in &missing {
            println!("  {source}");
        }
    }
}

/// The labels the engine gives the Properties palette (`properties.describe`) for text, fit
/// text, mtext, dimensions and layout viewports: group names, row labels and the labels of
/// choices. Part of the report above.
fn missing_property_labels(language: &str) -> Vec<String> {
    use cadcraft_engine::properties::{Kind, describe};
    let catalog = catalog(language).unwrap();
    let mut s = Session::new();
    for (cmd, p) in [
        ("text", json!({ "at": [0, 0], "text": "A", "height": 1 })),
        ("text", json!({ "at": [0, 5], "text": "B", "height": 1, "justify": "Fit" })),
        ("mtext", json!({ "at": [0, 10], "text": "C", "height": 1 })),
        ("dimlinear", json!({ "p1": [0, 0], "p2": [10, 0], "at": [5, 3] })),
    ] {
        s.execute(cmd, &p).unwrap();
    }
    // A layout viewport is in its layout, not in model space.
    s.execute("layout.set", &json!({ "name": "Layout1" })).unwrap();
    let viewport = s.execute("mview", &json!({ "p1": [0, 0], "p2": [200, 100] })).unwrap();
    let viewport = viewport["viewports"][0].as_str().and_then(cadcraft_engine::doc::Handle::parse_hex);
    let d = s.doc().unwrap();
    let mut labels = BTreeSet::new();
    for handle in d.model.iter().map(|e| e.handle).chain(viewport) {
        for g in describe(d, &[handle], None).groups {
            labels.insert(g.name.to_string());
            for r in g.rows {
                labels.insert(r.label.to_string());
                if r.kind == Kind::Choice {
                    labels.extend(r.options.into_iter().map(|o| o.label));
                }
            }
        }
    }
    labels.extend(["Yes", "No"].map(String::from));
    // The Dimension Style dialog edits every dimension variable, the style's own ones too.
    for p in cadcraft_engine::properties::DIM_PROPS {
        labels.insert(p.label.to_string());
        labels.extend(p.kind.options().into_iter().map(|o| o.label));
    }
    // Numbers (precisions, lineweights in mm) aren't words to translate.
    labels
        .into_iter()
        .filter(|l| l.chars().any(char::is_alphabetic) && !l.ends_with(" mm"))
        .filter(|l| !catalog.contains_key(&("", l.as_str())))
        .collect()
}

#[test]
fn uk_catalog_has_every_architecture_group_name() {
    let catalog = catalog("uk").unwrap();
    for name in [
        "Walls",
        "Doors and Windows",
        "Rooms and Levels",
        "Stairs and Railings",
        "Roof and Ceilings",
        "Foundation and Deck",
        "Kitchen and Bath",
        "Electrical and Lighting",
        "Site and Terrain",
        "Dimensions and Schedules",
        "Views and Sheets",
        "Render",
        "Library",
        "Detect",
    ] {
        let entry = catalog.get(&("", name)).expect("missing empty-context uk entry for architecture group");
        assert_ne!(*entry, name, "uk translation should differ from English");
    }
    for name in ["User Catalog"] {
        let entry = catalog.get(&("", name)).expect("missing empty-context uk entry for user catalog");
        assert_ne!(*entry, name, "uk translation should differ from English");
    }

    let archdetect = crate::menus::UI_COMMANDS.iter().find(|(id, _, _, _)| *id == "archdetect.review").expect("archdetect.review command missing");
    assert_eq!(archdetect.2, &["Architecture", "Detect", "Detection Review"]);
}

/// Detection Review must sit inside the Detect submenu (not directly under Architecture),
/// so that a command whose path includes "Detect" finds a real submenu there.
#[test]
fn archdetect_review_situated_under_detect_submenu() {
    let app = CadApp::new(Session::new(), Services::default());
    let tree = crate::menus::tree(&app);
    let Some((menu_name, entries)) = tree.iter().find(|(m, _)| *m == "Architecture") else {
        panic!("Architecture top-level menu not found in tree");
    };
    assert_eq!(menu_name, "Architecture");
    let Some(det) = entries.iter().find(|e| if let crate::menus::Entry::Sub { label, .. } = e { label == "Detect" } else { false }) else {
        panic!("Detect submenu not found under Architecture");
    };
    match det {
        crate::menus::Entry::Sub { children, .. } => {
            assert!(
                children.iter().any(|e| { if let crate::menus::Entry::Item { id, .. } = e { *id == "archdetect.review" } else { false } }),
                "archdetect.review item not found under Detect"
            );
        }
        _ => panic!("Detect entry is not a Sub-menu"),
    }
}

/// Every Architecture group row in the uk catalog must contain at least one Cyrillic
/// character — "differs from English" alone would also pass for a Latin transliteration
/// or a placeholder, which would defeat the purpose of the i18n catalog.
#[test]
fn uk_architecture_group_rows_have_cyrillic_content() {
    let catalog = catalog("uk").unwrap();
    let names = [
        "Walls",
        "Doors and Windows",
        "Rooms and Levels",
        "Stairs and Railings",
        "Roof and Ceilings",
        "Foundation and Deck",
        "Kitchen and Bath",
        "Electrical and Lighting",
        "Site and Terrain",
        "Dimensions and Schedules",
        "Views and Sheets",
        "Render",
        "Library",
        "Detect",
        "User Catalog",
    ];
    for name in names {
        let Some(entry) = catalog.get(&("", name)) else {
            panic!("missing empty-context row for {name}");
        };
        let tr = entry.to_string();
        assert!(tr.chars().any(|c| (c as u32) >= 0x0400 && (c as u32) < 0x0500), "translation for {name} has no Cyrillic characters: {tr}");
    }
}

/// Each path segment of the archdetect.review UI_COMMANDS entry must (a) be present in the
/// menu tree at the right level and (b) have an empty-context row in the uk catalog.
/// This catches a regression where someone renames a submenu in UI_COMMANDS without
/// updating the reference tree or the catalog.
#[test]
fn archdetect_review_path_round_trip() {
    let app = CadApp::new(Session::new(), Services::default());
    let tree = crate::menus::tree(&app);
    let catalog = catalog("uk").unwrap();

    let Some(entry) = crate::menus::UI_COMMANDS.iter().find(|c| c.0 == "archdetect.review") else {
        panic!("archdetect.review missing from UI_COMMANDS");
    };
    assert_eq!(entry.1, "Detection Review");
    assert_eq!(entry.2, &["Architecture", "Detect", "Detection Review"]);
    assert!(entry.3.is_none());

    for seg in entry.2 {
        assert!(catalog.contains_key(&("", seg)), "missing empty-context catalog row for menu path segment: {seg}");
    }

    // Walk the tree along the path.
    let Some((top, top_entries)) = tree.iter().find(|(m, _)| *m == entry.2[0]) else {
        panic!("top-level menu {0} not found in tree", entry.2[0]);
    };
    assert_eq!(top, entry.2[0]);
    let Some(sub) = top_entries.iter().find(|e| if let crate::menus::Entry::Sub { label, .. } = e { label == entry.2[1] } else { false }) else {
        panic!("second-segment submenu {0} not found under {1}", entry.2[1], entry.2[0]);
    };
    if let crate::menus::Entry::Sub { children, .. } = sub {
        assert!(
            children.iter().any(|e| { if let crate::menus::Entry::Item { id, .. } = e { *id == entry.0 } else { false } }),
            "entry {0} not found at full path {1}",
            entry.0,
            entry.2.join(" > ")
        );
    } else {
        panic!("entry at second path segment is not a Sub-menu");
    }
}

/// Each path segment of the archdetect.review menu path needs its own empty-context row in
/// the uk catalog with a Cyrillic translation (spec: "later segments move engine commands under
/// new submenu names, so those names need rows first").
#[test]
fn archdetect_review_path_segments_have_uk_catalog_rows() {
    let catalog = catalog("uk").unwrap();
    for seg in ["Architecture", "Detect", "Detection Review"] {
        let entry = catalog.get(&("", seg)).unwrap_or_else(|| panic!("missing empty-context uk catalog row for menu path segment: {seg}"));
        assert_ne!(*entry, seg, "uk translation for {seg} should differ from English");
        assert!(entry.chars().any(|c| (c as u32) >= 0x0400 && (c as u32) < 0x0500), "translation for {seg} has no Cyrillic characters: {entry}");
    }
}

/// Spec requires "No trailing whitespace" on the added rows. This pins that invariant for
/// every architecture group row: the translation must not end with a space or tab.
#[test]
fn uk_architecture_group_rows_have_no_trailing_whitespace() {
    let catalog = catalog("uk").unwrap();
    let names = [
        "Walls",
        "Doors and Windows",
        "Rooms and Levels",
        "Stairs and Railings",
        "Roof and Ceilings",
        "Foundation and Deck",
        "Kitchen and Bath",
        "Electrical and Lighting",
        "Site and Terrain",
        "Dimensions and Schedules",
        "Views and Sheets",
        "Render",
        "Library",
        "Detect",
        "User Catalog",
    ];
    for name in names {
        let Some(entry) = catalog.get(&("", name)) else {
            panic!("missing uk catalog entry for architecture group: {name}");
        };
        assert!(!entry.ends_with(' '), "{name}: trailing space in translation");
        assert!(!entry.ends_with('\t'), "{name}: trailing tab in translation");
    }
}

/// "Change nothing else (id, label, shortcut stay)" — after moving the path to three segments,
/// the id, label and shortcut of archdetect.review are unchanged.
#[test]
fn archdetect_review_id_label_and_shortcut_unchanged_by_path_move() {
    let Some(entry) = crate::menus::UI_COMMANDS.iter().find(|c| c.0 == "archdetect.review") else {
        panic!("archdetect.review missing from UI_COMMANDS");
    };
    assert_eq!(entry.0, "archdetect.review", "id must remain unchanged");
    assert_eq!(entry.1, "Detection Review", "label must remain unchanged");
    assert_eq!(entry.2, &["Architecture", "Detect", "Detection Review"], "path must be the new three-segment path");
    assert!(entry.3.is_none(), "shortcut must remain None");
}

/// The command labels, menu names, tool names and snap mode names that `language`'s catalog has no
/// row for.
fn missing_commands_menus_tools_and_snap_labels(language: &str) -> Vec<String> {
    let catalog = catalog(language).unwrap();
    let mut sources = BTreeSet::new();
    sources.extend(crate::menus::MENUS.iter().copied());
    // File ▸ Open Recent is built at run time, not from a command's menu path.
    sources.extend([crate::menus::OPEN_RECENT, crate::menus::CLEAR_RECENT]);
    for c in cadcraft_engine::command_specs() {
        sources.insert(c.label);
        sources.extend(c.menu.iter().copied());
    }
    for (_, label, path, _) in crate::menus::UI_COMMANDS {
        sources.insert(*label);
        sources.extend(path.iter().copied());
    }
    for groups in [crate::palettes::DRAFTING, crate::palettes::MODELING] {
        for (name, large, small) in groups {
            sources.insert(*name);
            sources.extend(large.iter().chain(*small).map(|(_, _, label)| *label));
        }
    }
    sources.extend(cadcraft_engine::snap::mode::ALL.iter().map(|(_, name)| *name));
    sources.into_iter().filter(|s| !s.is_empty() && !catalog.contains_key(&("", *s))).map(str::to_string).collect()
}

/// The `tl!`/`tf!` literals of the listed UI source files that `language`'s catalog has no row for.
fn missing_marked_ui_literals(language: &str) -> BTreeSet<String> {
    let catalog = catalog(language).unwrap();
    let modules = [
        "xrefs",
        "blocks_palette",
        "canvas",
        "chrome",
        "cmdline",
        "credits",
        "docking",
        "dialogs",
        "saveas",
        "hatchdlg",
        "arraydlg",
        "aliasdlg",
        "keys",
        "attdefdlg",
        "mtext_editor",
        "layers",
        "laywalkdlg",
        "managers",
        "bedit",
        "palettes",
        "managers/textstyle",
        "managers/dimstyle",
        "parametric",
        "quick",
        "vpscale",
        "options/dialog",
        "options/dimensions",
        "options/advanced",
        "options/locations",
        "finddlg",
        "textdlg",
        "qleaderdlg",
    ];
    let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = Vec::new();
    for module in modules {
        files.push(src.join(format!("{module}.rs")));
        module_files(&src.join(module), &mut files);
    }
    let mut missing = BTreeSet::new();
    for file in files {
        let source = std::fs::read_to_string(&file).unwrap();
        for marker in ["crate::tl!(", "crate::tf!("] {
            for rest in source.split(marker).skip(1) {
                // These macros require a quoted literal. Use JSON's string decoding for escapes.
                let rest = rest.trim_start();
                let mut escape = false;
                let end = rest
                    .char_indices()
                    .skip(1)
                    .find_map(|(i, c)| {
                        if escape {
                            escape = false;
                            None
                        } else if c == '\\' {
                            escape = true;
                            None
                        } else if c == '"' {
                            Some(i + 1)
                        } else {
                            None
                        }
                    })
                    .unwrap();
                let key: String = serde_json::from_str(&rest[..end]).unwrap();
                // Coordinate axes, glyph buttons and product names are not translated.
                if !["X", "Y", "B", "CADCraft"].contains(&key.as_str()) && !catalog.contains_key(&("", key.as_str())) {
                    missing.insert(key);
                }
            }
        }
    }
    missing
}

/// Every `.rs` file under `dir`, at any depth, so code split into submodules stays scanned.
fn module_files(dir: &std::path::Path, files: &mut Vec<std::path::PathBuf>) {
    if !std::fs::symlink_metadata(dir).is_ok_and(|metadata| metadata.file_type().is_dir()) {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    // `file_type` doesn't follow links, so a symlink (a directory alias or a file) is skipped,
    // not walked again as a new subtree.
    // An unreadable entry must fail the scan, not silently shrink the translation report.
    let mut paths: Vec<_> = entries
        .map(|e| {
            let e = e.expect("read module directory entry");
            let kind = e.file_type().expect("read module entry type");
            (e.path(), kind)
        })
        .collect();
    paths.sort_by(|a, b| a.0.cmp(&b.0));
    for (path, kind) in paths {
        if kind.is_dir() {
            module_files(&path, files);
        } else if kind.is_file() && path.extension().is_some_and(|x| x == "rs") {
            files.push(path);
        }
    }
}

fn assert_primary_locale_aliases() {
    for tag in ["uk", "uk-UA", "uk_UA.UTF-8", "UK-ua", " uk-UA ", "uk_UA@euro"] {
        assert_eq!(locale_language(tag), Some("uk"), "{tag}");
    }
    for tag in ["de", "de-DE", "de_DE.UTF-8", "DE-at", "de-CH"] {
        assert_eq!(locale_language(tag), Some("de"), "{tag}");
    }
    for (tag, code) in [("ru", "ru"), ("ru-RU", "ru"), ("ru_RU.UTF-8", "ru"), ("fr", "fr"), ("fr-FR", "fr"), ("fr_CA.UTF-8", "fr")] {
        assert_eq!(locale_language(tag), Some(code), "{tag}");
    }

    for tag in ["ua", "ukulele", "xx-XX", "", "garbage", "💙"] {
        assert_eq!(locale_language(tag), None, "{tag}");
    }
    assert_eq!(locale_language("pl-PL"), Some("pl"));
    assert_eq!(Preference::Auto.resolve(&["pl-PL".into(), "pt-BR".into()]), "pl");
    assert_eq!(Preference::Auto.resolve(&["fr-FR".into(), "pt-BR".into()]), "fr");
}

fn assert_portuguese_and_spanish_aliases() {
    // Plain `pt` and tags with no region (including private-use/extension subtags like `pt-x-pt`)
    // keep the existing `pt-BR` fallback per RFC 5646 §2.1.
    for tag in [
        "pt",
        "pt-BR",
        "pt_BR.UTF-8",
        "PT-br",
        "pt-x-pt",
        "pt-Latn-x-pt",
        "pt-u-ca-pt",
        "pt-t-pt",
        "pt-BR-x-pt",
        "pt-ao1990-pt",
        "pt-419",
        "pt--PT",
        "pt@PT",
        "pt-1996-PT",
        "pt-é-PT",
        "pt-Latn-abc-PT",
    ] {
        assert_eq!(locale_language(tag), Some("pt-BR"), "{tag}");
    }
    for tag in ["pt-PT", "pt_PT.UTF-8", "PT-pt", "pt-Latn-PT", "pt-abc-PT", "pt-PT-x-br", "pt-PT-u-ca-gregory"] {
        assert_eq!(locale_language(tag), Some("pt-PT"), "{tag}");
    }
    assert_eq!(Preference::Auto.resolve(&["pt-x-pt".into()]), "pt-BR");
    // Before `pt-PT`'s catalog is embedded, Auto keeps the existing `pt-BR` translated fallback.
    assert_eq!(Preference::Auto.resolve(&["pt-PT".into()]), "pt-BR");
    assert_eq!(Preference::Auto.resolve(&["pt-Latn-PT".into()]), "pt-BR");
    assert_eq!(Preference::Auto.resolve(&["pt-PT".into(), "de-DE".into()]), "pt-BR");
    // Before `nl`'s catalog is embedded, a Dutch-first locale list falls through to the next translated choice.
    assert_eq!(Preference::Auto.resolve(&["nl-NL".into(), "de-DE".into()]), "de");
    assert_eq!(Preference::Auto.resolve(&["nl-BE".into(), "fr-FR".into()]), "fr");
    assert_eq!(Preference::Auto.resolve(&["nl-NL".into()]), "en");
    // Registered languages whose catalogs live in storytold/craft-i18n fall back cleanly to English.
    assert_eq!(tr("nl", "Open"), "Open");
    assert_eq!(tr("pt-PT", "Open"), "Open");

    for tag in ["es", "es-ES", "es_MX.UTF-8", "ES-ar"] {
        assert_eq!(locale_language(tag), Some("es"), "{tag}");
    }
}

fn assert_additional_locale_aliases() {
    for (code, tags) in [
        ("cs", &["cs", "cs-CZ", "cs_CZ.UTF-8", "CS-cz", " cs-CZ ", "cs_CZ@euro"][..]),
        ("sk", &["sk", "sk-SK", "sk_SK.UTF-8", "SK-sk"][..]),
        ("it", &["it", "it-IT", "it_IT.UTF-8", "IT-ch", " it-CH ", "it_IT@euro"]),
        ("ko", &["ko", "ko-KR", "ko_KR.UTF-8", "KO-kr", " ko-KR ", "ko_KR@euro"]),
        ("sv", &["sv", "sv-SE", "sv_SE.UTF-8", "SV-se", " sv-SE ", "sv-FI"]),
        ("hu", &["hu", "hu-HU", "hu_HU.UTF-8", "HU-hu", " hu-HU "]),
        ("tr", &["tr", "tr-TR", "tr_TR.UTF-8", "TR-tr", " tr-TR ", "tr-CY"]),
        ("bs", &["bs", "bs-BA", "bs_BA.UTF-8", "BS-ba", " bs-BA ", "bs-Latn-BA"]),
        ("vi", &["vi", "vi-VN", "vi_VN.UTF-8", "VI-vn", " vi-VN "]),
        ("el", &["el", "el-GR", "el_GR.UTF-8", "EL-cy"]),
        ("he", &["he", "he-IL", "he_IL.UTF-8", "HE-il", " he-IL ", "iw", "iw-IL"]),
        ("ka", &["ka", "ka-GE", "ka_GE.UTF-8", "KA-ge", " ka-GE "]),
        ("ta", &["ta", "ta-IN", "ta_IN.UTF-8", "TA-in", " ta-LK ", "ta-SG", "ta_MY.UTF-8"]),
        ("bn", &["bn", "bn-BD", "bn_BD.UTF-8", "BN-bd", " bn-IN "]),
        ("th", &["th", "th-TH", "th_TH.UTF-8", "TH-th", " th-TH "]),
        ("nl", &["nl", "nl-NL", "nl_NL.UTF-8", "NL-nl", " nl-BE ", "nl_BE.UTF-8"]),
        ("zh", &["zh", "zh-CN"]),
    ] {
        for tag in tags {
            assert_eq!(locale_language(tag), Some(code), "{tag}");
        }
    }
}

fn assert_unrecognized_locale_tags() {
    // Look-alike codes, three-letter codes and endonyms pick nothing: `se` is Northern Sami.
    let look_alikes = ["ua", "ukulele", "", "garbage", "💙", "ptolemy", "cz", "csharp", "csomething", "italic"];
    let others = ["kr", "korean", "kotlin", "se", "swe", "svenska", "hun", "magyar", "tur", "türkçe", "elvish", "kat", "geo", "kab", "kartuli"];
    let tamil = ["tam", "tamil", "தமிழ்"];
    let bangla = ["ben", "bangla", "bengali", "বাংলা"];
    for tag in look_alikes.into_iter().chain(others).chain(tamil).chain(bangla) {
        assert_eq!(locale_language(tag), None, "{tag}");
    }
}

fn assert_auto_locale_precedence() {
    assert_eq!(Preference::Auto.resolve(&["ja-JP".into(), "pt-BR".into()]), "pt-BR");
    assert_eq!(Preference::Auto.resolve(&["pl-PL".into(), "pt-BR".into()]), "pl");
    assert_eq!(Preference::Auto.resolve(&["fr-FR".into(), "pt-BR".into()]), "fr");
    assert_eq!(Preference::Auto.resolve(&["es-ES".into(), "pt-BR".into()]), "es");
    let locales = vec!["ja-JP".into(), "uk-UA".into(), "en-US".into()];
    assert_eq!(Preference::Auto.resolve(&locales), "uk");
    assert_eq!(Preference::English.resolve(&locales), "en");
    assert_eq!(Preference::Auto.resolve(&["en-US".into(), "uk-UA".into()]), "en");
    assert_eq!(Preference::Auto.resolve(&[]), "en");
}

fn assert_saved_preference_restoration(preference: Preference) {
    assert_eq!(Preference::restore(Some(preference.code())), preference);
    let saved = serde_json::to_string(&preference).unwrap();
    assert_eq!(saved, format!("\"{}\"", preference.code()));
    assert_eq!(serde_json::from_str::<Preference>(&saved).unwrap(), preference);
    assert_eq!(serde_json::from_value::<Preference>(json!(preference.code())).unwrap(), preference);
}

fn assert_preference_resolution(preference: Preference) {
    if preference == Preference::Auto {
        return;
    }
    assert_eq!(Preference::parse(preference.code()), Some(preference));
    // A chosen language wins over the system's; Auto takes the first system language there is.
    assert_eq!(preference.resolve(&["uk-UA".into()]), preference.code());
    if preference != Preference::English && LANGUAGES.iter().any(|l| l.code == preference.code() && !l.source.is_empty()) {
        assert_eq!(Preference::Auto.resolve(&["ja-JP".into(), preference.code().into(), "en-US".into()]), preference.code());
    }
}

fn assert_saved_preference_persistence(preference: Preference) {
    let mut app = CadApp::new(Session::new(), Services::default());
    app.ui.interface_language = preference;
    let mut restored = CadApp::new(Session::new(), Services::default());
    restored.load_prefs(&app.prefs_json());
    assert_eq!(restored.ui.interface_language, preference);
    restored.load_prefs(r#"{"interfaceLanguage":"klingon"}"#);
    assert_eq!(restored.ui.interface_language, preference);
}

#[test]
fn locale_and_saved_preference_resolution() {
    assert_primary_locale_aliases();
    assert_eq!(locale_language("pl-PL"), Some("pl"));
    assert_eq!(Preference::parse("pl"), Some(Preference::Polish));
    assert_portuguese_and_spanish_aliases();
    assert_additional_locale_aliases();
    assert_unrecognized_locale_tags();
    assert_auto_locale_precedence();
    assert_eq!(Preference::restore(None), Preference::Auto);
    assert_eq!(Preference::restore(Some("obsolete")), Preference::Auto);
    for preference in Preference::ALL {
        assert_saved_preference_restoration(preference);
        assert_preference_resolution(preference);
        assert_saved_preference_persistence(preference);
    }
    assert!(serde_json::from_str::<Preference>("\"unsupported\"").is_err());
    assert_eq!(serde_json::from_value::<crate::UiState>(json!({})).unwrap().interface_language, Preference::Auto);
}

#[test]
fn plural_rules_pick_the_cldr_form() {
    let uk = [0, 1, 2, 4, 5, 11, 12, 14, 21, 22, 25, 101, 111, 114, u64::MAX].map(plural_uk);
    assert_eq!(uk, [2, 0, 1, 1, 2, 2, 2, 2, 0, 1, 2, 0, 2, 2, 2]);
    assert_eq!([0, 1, 2, 5, 21, u64::MAX].map(plural_pt), [0, 0, 1, 1, 1, 1]);
    assert_eq!([0, 1, 2, 4, 5, 11, 21, 22, 25, u64::MAX].map(plural_cs), [2, 0, 1, 1, 2, 2, 2, 2, 2, 2]);
    for language in &LANGUAGES {
        for n in [0, 1, 2, 3, 5, 11, 21, 22, 101, 111, u64::MAX] {
            assert!((language.plural)(n) < language.plural_forms, "{}: {n}", language.code);
        }
    }
}

#[test]
fn counts_and_templates_follow_each_catalog_and_keep_inserted_text() {
    for language in &LANGUAGES {
        with_language(language.code, || {
            for (one, other) in [("{n} contributor", "{n} contributors"), ("{n} commit", "{n} commits")] {
                for n in [0, 1, 2, 3, 5, 11, 21, 22, 101, u64::MAX] {
                    let form =
                        catalog(language.code).and_then(|c| c.get(&("@plural", one))).and_then(|forms| forms.split('|').nth((language.plural)(n)));
                    let expected = form.unwrap_or(if n == 1 { one } else { other }).replace("{n}", &n.to_string());
                    assert_eq!(count(n, one, other), expected, "{}: {n}", language.code);
                }
            }
            // Inserted values are never looked up or substituted again.
            assert_eq!(format("Current: {color}", &[("color", "{n} Open".into())]), t("Current: {color}").replace("{color}", "{n} Open"));
            assert_eq!(format("{b}/{a}", &[("a", "А".into()), ("b", "Б".into())]), "Б/А");
        });
    }
    with_language("uk", || {
        let layers = t("Layers");
        with_language("en", || assert_eq!(t("Layers"), "Layers"));
        assert_eq!(t("Layers"), layers);
    });
    assert_eq!(t("Layers"), "Layers", "language must not leak out of a render scope");
    assert_eq!(count(2, "{n} contributor", "{n} contributors"), "2 contributors");
}

#[test]
fn translations_cover_commands_menus_tools_and_snap_labels() {
    let missing = missing_commands_menus_tools_and_snap_labels("uk");
    assert!(missing.is_empty(), "Ukrainian catalog is missing: {missing:#?}");
}

#[test]
fn the_wcs_pill_draws_its_arrow_instead_of_a_glyph_a_font_may_lack() {
    // #1541: "WCS ⌄" showed a box where the UI font had no "⌄"; the chevron is now drawn as
    // lines, so no catalog and no language paints the glyph.
    let ctx = egui::Context::default();
    crate::framework::install_headless(&ctx);
    let mut app = CadApp::new(Session::new(), Services::default());
    for language in &LANGUAGES {
        assert!(!language.source.contains('\u{2304}'), "{}.tsv still has the \u{2304} glyph", language.code);
        app.run("ui.language", json!({ "lang": language.code })).unwrap();
        app.logic(&ctx);
        let label = tr(app.language(), "WCS");
        let text = render(&mut app, &ctx);
        assert!(text.lines().any(|l| l == label), "{}: the pill reads {label}", language.code);
        assert!(!text.contains('\u{2304}'), "{}: no \u{2304} glyph is painted", language.code);
    }
}

fn painted_text(shapes: &[egui::epaint::ClippedShape]) -> String {
    fn collect(shape: &egui::Shape, text: &mut String) {
        match shape {
            egui::Shape::Text(s) => {
                text.push_str(s.galley.text());
                text.push('\n');
            }
            egui::Shape::Vec(shapes) => {
                for shape in shapes {
                    collect(shape, text);
                }
            }
            _ => {}
        }
    }
    let mut text = String::new();
    for shape in shapes {
        collect(&shape.shape, &mut text);
    }
    text
}

fn render(app: &mut CadApp, ctx: &egui::Context) -> String {
    render_wide(app, ctx, 1600.0)
}

/// [`render`] in a window `width` points wide.
fn render_wide(app: &mut CadApp, ctx: &egui::Context, width: f32) -> String {
    let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(width, 1000.0))), ..Default::default() };
    // Windows fade in; a second pass makes their text visible without a time dependency.
    let mut text = String::new();
    for _ in 0..2 {
        let mut output = ctx.run_ui(input.clone(), |ui| app.ui(ui));
        text = painted_text(&output.shapes);
        output.textures_delta.clear();
    }
    text
}

/// The command line in the window draws a prompt's keywords itself; it puts the same words before
/// them as the engine's prompt text: " [" after a prompt for an option ("Enter an option [?/Make/…")
/// and after a question ("Fix any errors detected? [Yes/No]"), " or [" where the keywords are
/// offered besides what is asked ("Specify next point or [Undo]"), " or [" translated.
#[test]
fn the_command_line_says_or_before_keywords_as_the_prompt_does() {
    let ctx = egui::Context::default();
    crate::framework::install_headless(&ctx);
    for lang in ["en", "de"] {
        let mut app = CadApp::new(Session::new(), Services::default());
        app.run("ui.language", json!({ "lang": lang })).unwrap();
        app.logic(&ctx);
        // A prompt short enough for a wide window's bar: one that doesn't fit shows its keywords
        // alone, above it.
        app.session.cmdline("attsync").unwrap();
        let text = render_wide(&mut app, &ctx, 3200.0);
        let option = format!("\n{}\n [\n", tr(lang, "Enter an option"));
        assert!(text.contains(&option), "{lang}: {option:?} in {text:?}");
        app.session.cancel();
        app.session.cmdline("line").unwrap();
        app.session.cmdline("0,0").unwrap();
        let text = render(&mut app, &ctx);
        let besides = format!("\n{}\n{}\n", tr(lang, "Specify next point"), tr(lang, " or ["));
        assert!(text.contains(&besides), "{lang}: {besides:?} in {text:?}");
        app.session.cancel();
        app.session.cmdline("audit").unwrap();
        let text = render(&mut app, &ctx);
        let question = format!("\n{}\n [\n", tr(lang, "Fix any errors detected?"));
        assert!(text.contains(&question), "{lang}: {question:?} in {text:?}");
    }
}

#[test]
fn live_switch_translates_the_shell_without_mutating_drawing_or_automation() {
    // The drawn rects move with the translated text.
    let cmdline_text_state = |app: &CadApp| {
        let mut state = crate::control::cmdline_state(app);
        if let Some(o) = state.as_object_mut() {
            o.remove("rect");
            o.remove("keywordWidgets");
        }
        state
    };
    let mut app = CadApp::new(Session::new(), Services::default());
    app.ui.in_window_menu = true;
    app.session.state_mut().unwrap().title = "Open".into();
    let ctx = egui::Context::default();
    crate::framework::install_headless(&ctx);
    app.logic(&ctx);
    assert!(render(&mut app, &ctx).contains("Properties"));
    let commands = crate::control::all_commands(&app);
    let (menu_request, _) = crate::ControlRequest::new("ui.menu.list", json!({}));
    let crate::control::Outcome::Done(menu_before) = crate::control::handle(&mut app, &ctx, &menu_request) else { panic!("expected menu reply") };
    app.start("line");
    let prompt = cmdline_text_state(&app);
    for language in translated() {
        app.run("ui.language", json!({ "lang": language.code })).unwrap();
        app.logic(&ctx);
        // Without a font for its script, a language stays chosen and the interface shows English.
        let shown = app.language();
        assert_eq!(shown, if crate::theme::can_show(language.code) { language.code } else { "en" });
        let text = render(&mut app, &ctx);
        // Fonts are a frame-only concern: the render above installs them.
        assert_eq!(app.fonts_language, Some(shown));
        for source in ["Properties", "File"] {
            assert!(text.contains(tr(shown, source)), "{}: {source}: {text}", language.code);
        }
        assert!(text.contains("Open"), "the drawing title must remain unchanged");
        assert_eq!(cmdline_text_state(&app), prompt);
        assert_eq!(crate::control::all_commands(&app), commands);
        let crate::control::Outcome::Done(menu_after) = crate::control::handle(&mut app, &ctx, &menu_request) else { panic!("expected menu reply") };
        assert_eq!(menu_before, menu_after);
        assert_eq!(app.session.state().unwrap().title, "Open");
        assert_eq!(t("Properties"), "Properties", "language must not leak out of the render scope");
        assert!(app.run("ui.language", json!({"lang":"bad"})).is_err());
        app.run("ui.resetpalettes", json!({})).unwrap();
        assert_eq!(app.language(), shown);
    }
    // The general ui.set route saves the same preference and installs the same fonts.
    for code in ["ko", "zh", "en"] {
        let (request, _) = crate::ControlRequest::new("ui.set", json!({ "interfaceLanguage": code }));
        let _ = crate::control::handle(&mut app, &ctx, &request);
        assert_eq!(app.ui.interface_language, Preference::parse(code).unwrap());
        app.logic(&ctx);
        render(&mut app, &ctx);
        assert_eq!(app.fonts_language, Some(app.language()));
    }
    assert!(render(&mut app, &ctx).contains("Properties"));
    // The menu tree used by the control channel keeps its original labels and IDs.
    assert_eq!(crate::menus::tree(&app).first().unwrap().0, "File");
}

#[test]
fn dialogs_render_in_every_language_and_keep_their_source_ids() {
    for language in translated() {
        for (dialog, heading) in [
            ("dsettings", "Drafting Settings"),
            ("about", "About CADCraft"),
            ("commands", "Command Reference"),
            ("toolsearch", "Tool Search"),
            ("layers", "Layer Properties Manager"),
            ("qselect", "Quick Select"),
            ("parameters", "Parameters Manager"),
            ("language", "Interface Language"),
            ("hatch", "Hatch and Gradient"),
            ("options:preferences", "User Preferences"),
        ] {
            let mut app = CadApp::new(Session::new(), Services::default());
            app.ui.interface_language = Preference::parse(language.code).unwrap();
            app.ui.dialog = Some(dialog.into());
            let ctx = egui::Context::default();
            crate::framework::install_headless(&ctx);
            app.logic(&ctx);
            let text = render(&mut app, &ctx);
            assert!(text.contains(tr(app.language(), heading)), "{}: {dialog}: {text}", language.code);
            assert_eq!(app.ui.dialog.as_deref(), Some(dialog));
        }
    }
}

/// The Plot dialog's title, labels, choices and buttons follow the interface language (#3080). The
/// catalogs had them, but the dialog drew English literals.
#[test]
fn plot_dialog_follows_the_interface_language() {
    let mut app = CadApp::new(Session::new(), Services::default());
    app.ui.interface_language = Preference::parse("pt-BR").unwrap();
    app.ui.dialog = Some("plot".into());
    let ctx = egui::Context::default();
    crate::framework::install_headless(&ctx);
    app.logic(&ctx);
    let text = render(&mut app, &ctx);
    for source in [
        "Plot",
        "Printer/plotter",
        "Paper size",
        "Orientation",
        "Portrait",
        "Landscape",
        "Plot area",
        "Fit to paper",
        "Plot offset",
        "Center the plot",
        "X offset (mm)",
        "Y offset (mm)",
        "Scale",
        "Plot object lineweights",
        "Plot transparency",
        "Preview",
        "Apply to Layout",
    ] {
        let shown = tr("pt-BR", source);
        assert_ne!(shown, source, "pt-BR translates {source:?}");
        // A whole painted line, so "Plotar" isn't matched inside "Plotar transparência".
        assert!(text.lines().any(|line| line == shown), "{source:?} as {shown:?} in {text}");
    }
    assert_eq!(app.ui.dialog.as_deref(), Some("plot"));
}

/// The letters of every catalog have glyphs in both UI families. Latin, Cyrillic and Greek come
/// from egui's bundled fonts alone, as in the web build; the scripts they lack (and Vietnamese's
/// tone-marked letters) need a font that `install_fonts` finds, and are checked only where one is
/// there.
#[test]
fn interface_fonts_cover_every_letter_in_each_catalog() {
    for language in translated() {
        let extra_font = ["ko", "zh", "zh-TW", "ar", "he", "vi", "ka", "ta", "bn", "th"].contains(&language.code);
        if extra_font && !crate::theme::can_show(language.code) {
            continue;
        }
        let ctx = egui::Context::default();
        crate::framework::install_headless(&ctx);
        let letters: BTreeSet<char> = language
            .source
            .lines()
            .filter(|line| !line.starts_with('#'))
            .filter_map(|line| line.split('\t').nth(2))
            .flat_map(str::chars)
            .filter(|c| !c.is_ascii() && c.is_alphabetic())
            .collect();
        let collect_missing = |ctx: &egui::Context| {
            ctx.fonts_mut(|view| {
                let mut missing = Vec::new();
                for family in [egui::FontFamily::Proportional, egui::FontFamily::Monospace] {
                    // In egui 0.36, has_glyph can report a false negative for glyphs in the same
                    // face as the replacement character. Check the family's actual character maps.
                    let chars = view.characters(&family);
                    for c in &letters {
                        if !chars.contains_key(c) {
                            missing.push(format!("{family:?}: {c} (U+{:04X})", u32::from(*c)));
                        }
                    }
                }
                missing
            })
        };
        let missing = if extra_font {
            crate::theme::install_fonts(&ctx, language.code);
            let sample: String = letters.iter().copied().collect();
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
            let mut passes = 0;
            loop {
                let mut output = ctx.run_ui(Default::default(), |ui| {
                    ui.label(&sample);
                });
                output.textures_delta.clear();
                passes += 1;
                let missing = collect_missing(&ctx);
                if (passes >= 3 && missing.is_empty()) || std::time::Instant::now() >= deadline {
                    break missing;
                }
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
        } else {
            let mut output = ctx.run_ui(Default::default(), |_| {});
            output.textures_delta.clear();
            collect_missing(&ctx)
        };
        assert!(missing.is_empty(), "{}: missing glyphs: {}", language.code, missing.join(", "));
    }
}

/// Chinese shows only with a font for it: an installed CJK font, or one this build embedded from
/// craft-fonts (the web build has no system fonts). Without either the interface stays English
/// instead of drawing boxes, and choosing it says why.
#[test]
fn chinese_needs_a_cjk_font() {
    assert_eq!(locale_language("zh-CN"), Some("zh"));
    let mut app = CadApp::new(Session::new(), Services::default());
    let r = app.run("ui.language", json!({"lang": "zh"})).unwrap();
    assert_eq!(r["interfaceLanguage"], "zh");
    let shown = crate::theme::can_show("zh");
    assert_eq!(app.language(), if shown { "zh" } else { "en" });
    assert_eq!(r["shown"], app.language());
    assert!(crate::theme::can_show("uk") && crate::theme::can_show("en"));
    if !shown {
        assert!(app.status.as_ref().is_some_and(|(s, _)| s.contains("No Chinese font")));
    }
}

#[test]
fn korean_without_a_hangul_font_stays_english_and_says_why() {
    let mut app = CadApp::new(Session::new(), Services::default());
    let r = app.run("ui.language", json!({"lang": "ko"})).unwrap();
    let shown = crate::theme::can_show("ko");
    assert_eq!(r["shown"], if shown { "ko" } else { "en" });
    assert_eq!(app.ui.interface_language, Preference::Korean);
    if !shown {
        assert!(app.status.as_ref().is_some_and(|(s, _)| s.contains("No font covers the Korean interface")));
        assert_eq!(Preference::Korean.name(), "Korean");
    }
}

#[test]
fn korean_ui_fonts_cover_the_language_picker_in_both_families() {
    if !crate::theme::can_show("ko") {
        return;
    }
    // The picker shows 한국어 in an English interface only when the CJK fonts loaded in every
    // language cover Hangul; the Korean interface itself always does, with a fallback font.
    let ctx = egui::Context::default();
    crate::framework::install_headless(&ctx);
    let english = crate::theme::cjk_covers_hangul();
    assert_eq!(with_language("en", || Preference::Korean.name()), if english { "한국어" } else { "Korean" });
    assert_eq!(with_language("ko", || Preference::Korean.name()), "한국어");
    crate::theme::install_fonts(&ctx, if english { "en" } else { "ko" });
    let collect_missing = |ctx: &egui::Context| {
        ctx.fonts_mut(|view| {
            let mut missing = Vec::new();
            for family in [egui::FontFamily::Proportional, egui::FontFamily::Monospace] {
                let chars = view.characters(&family);
                for c in "한국어".chars() {
                    if !chars.contains_key(&c) {
                        missing.push(format!("{family:?}: {c}"));
                    }
                }
            }
            missing
        })
    };
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    let mut passes = 0;
    let missing = loop {
        let mut output = ctx.run_ui(Default::default(), |ui| {
            ui.label("한국어");
        });
        output.textures_delta.clear();
        passes += 1;
        let missing = collect_missing(&ctx);
        if (passes >= 3 && missing.is_empty()) || std::time::Instant::now() >= deadline {
            break missing;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    };
    assert!(missing.is_empty(), "missing Korean picker glyphs: {}", missing.join(", "));
}

/// A Georgian noun stays singular after a numeral, so one count form; the Dimension menu and the
/// dimension object take different words. Mtavruli (U+1C90–U+1CBF) is a display style, not upper
/// case: never in the catalog.
#[test]
fn georgian_counts_menu_headings_and_no_mtavruli() {
    with_language("ka", || {
        for n in [0, 1, 2, 5, 21, u64::MAX] {
            assert_eq!(count(n, "{n} commit", "{n} commits"), format!("{n} კომიტი"));
        }
        assert_eq!(menu("Dimension"), "ზომების დატანა");
        assert_eq!(t("Dimension"), "ზომა");
    });
    let mtavruli: Vec<char> = include_str!("ka.tsv").chars().filter(|c| ('\u{1c90}'..='\u{1cbf}').contains(c)).collect();
    assert!(mtavruli.is_empty(), "{mtavruli:?}");
}

/// The production font chain covers alphanumeric ASCII in proportional and monospace, plus ⌘ ⇧ ↩ … − in proportional and ⇧ in monospace.
#[test]
fn production_font_chain_covers_latin_and_shortcut_symbols() {
    // Exercise the same chain the app installs: the workspace egui dependency enables
    // `default_fonts` and `monochrome_emoji_fonts` in production, so web and native builds
    // always start with bounded Latin and monochrome icon faces instead of an empty family.
    let ctx = egui::Context::default();
    crate::framework::install_headless(&ctx);
    crate::theme::install_fonts(&ctx, "en");
    let mut output = ctx.run_ui(Default::default(), |ui| {
        ui.label("\u{2318}");
    });
    output.textures_delta.clear();
    ctx.fonts_mut(|view| {
        for family in [egui::FontFamily::Proportional, egui::FontFamily::Monospace] {
            for c in "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789".chars() {
                assert!(view.has_glyph(&egui::FontId::new(12.0, family.clone()), c), "Latin {c:?} missing in {family:?}");
            }
        }
        // Proportional shortcut labels (`Button::shortcut_text` and the translated menus) use
        // these symbols: ⌘ from `emoji-icon-font`, ↩ from Noto Emoji, ⇧ from Hack as a bounded fallback.
        for c in ['\u{2318}', '\u{21e7}', '\u{21a9}', '\u{2026}', '\u{2212}'] {
            assert!(view.has_glyph(&egui::FontId::proportional(12.0), c), "U+{:04X} missing in Proportional", c as u32);
        }
        assert!(view.has_glyph(&egui::FontId::monospace(12.0), '\u{21e7}'), "U+21E7 shift symbol missing in Monospace");
    });
}

/// #1129: in Chinese every menu, submenu, command, tool palette and object-snap label is
/// translated, so no menu shows English entries.
#[test]
fn chinese_menus_and_commands_are_fully_translated() {
    assert_eq!(missing_commands_menus_tools_and_snap_labels("zh"), Vec::<String>::new());
}

#[test]
fn traditional_chinese_registration_locale_and_counts() {
    assert!(Preference::for_picker().contains(&Preference::TraditionalChinese));
    assert_eq!(Preference::parse("zh-TW"), Some(Preference::TraditionalChinese));
    assert_eq!(Preference::TraditionalChinese.native_name(), "繁體中文");
    // The picker label falls back to English without a Han-capable font; sorting keeps 繁體中文.
    assert_eq!(Preference::TraditionalChinese.name(), if crate::theme::can_show("zh-TW") { "繁體中文" } else { "Traditional Chinese" });
    assert_eq!(tr("zh-TW", "Construction Geometry"), "建構幾何");
    assert_eq!(Preference::TraditionalChinese.resolve(&[]), "zh-TW");
    assert_eq!(Preference::Chinese.resolve(&[]), "zh");
    assert_eq!(locale_language("zh-Hant"), Some("zh-TW"));
    assert_eq!(locale_language("zh-TW"), Some("zh-TW"));
    assert_eq!(locale_language("zh_TW.UTF-8"), Some("zh-TW"));
    assert_eq!(locale_language("zh-HK"), Some("zh-TW"));
    assert_eq!(locale_language("zh-MO"), Some("zh-TW"));
    assert_eq!(locale_language("zh-TW-u-nu-hanidec"), Some("zh-TW"));
    assert_eq!(locale_language("zh-Hans"), Some("zh"));
    assert_eq!(locale_language("zh-Hans-TW"), Some("zh"));
    assert_eq!(locale_language("zh-CN"), Some("zh"));
    assert_eq!(locale_language("zh"), Some("zh"));
    assert_eq!(Preference::Auto.resolve(&["zh-TW".into()]), "zh-TW");
    assert_eq!(Preference::Auto.resolve(&["zh-Hant".into()]), "zh-TW");
    let zh_tw = LANGUAGES.iter().find(|l| l.code == "zh-TW").unwrap();
    assert_eq!(zh_tw.plural_forms, 2);
    with_language("zh-TW", || {
        assert_eq!(count(1, "{n} commit", "{n} commits"), "1 次提交");
        assert_eq!(count(5, "{n} commit", "{n} commits"), "5 次提交");
        assert_eq!(count(1, "{n} contributor", "{n} contributors"), "1 位貢獻者");
        assert_eq!(count(2, "{n} contributor", "{n} contributors"), "2 位貢獻者");
        assert_eq!(menu("Dimension"), "標註");
        assert_eq!(menu("Draw"), "繪圖");
        assert_eq!(menu("Edit"), "編輯");
        assert_eq!(menu("Modify"), "修改");
        assert_eq!(menu("View"), "檢視");
        assert_eq!(t("Dimension"), "標註");
        assert_eq!(t("Layers"), "圖層");
        assert_eq!(t("Properties"), "性質");
    });
}

/// Bosnian counts: 1, 21 `one`; 2–4, 22–24 (not 12–14) `few`; everything else `other`.
#[test]
fn bosnian_counts_take_one_few_other() {
    let forms: Vec<usize> = [0, 1, 2, 4, 5, 11, 12, 14, 21, 22, 25, 111].into_iter().map(plural_uk).collect();
    assert_eq!(forms, [2, 0, 1, 1, 2, 2, 2, 2, 0, 1, 2, 2]);
    assert_eq!(Preference::parse("bs"), Some(Preference::Bosnian));
    assert_eq!(Preference::Bosnian.native_name(), "Bosanski");
}

/// Tamil counts take the English forms (one, other). Tamil shows only with a font that has its
/// letters, an installed Tamil font or the craft-fonts Tamil face, and only the Tamil interface
/// loads one, so the picker writes தமிழ் there and Tamil in every other. Without a font the
/// interface stays English and choosing Tamil says why.
#[test]
fn tamil_takes_two_forms_and_needs_a_tamil_font() {
    assert_eq!(Preference::parse("ta"), Some(Preference::Tamil));
    assert_eq!(Preference::Tamil.native_name(), "தமிழ்");
    let ta = LANGUAGES.iter().find(|l| l.code == "ta").unwrap();
    assert_eq!(ta.plural_forms, 2);
    with_language("ta", || {
        assert_eq!(count(1, "{n} commit", "{n} commits"), "1 கமிட்");
        assert_eq!(count(5, "{n} commit", "{n} commits"), "5 கமிட்கள்");
        assert_eq!(t("Layers"), "அடுக்குகள்");
    });
    assert_eq!(with_language("en", || Preference::Tamil.name()), "Tamil");
    let mut app = CadApp::new(Session::new(), Services::default());
    let r = app.run("ui.language", json!({"lang": "ta"})).unwrap();
    let shown = crate::theme::can_show("ta");
    assert_eq!(r["interfaceLanguage"], "ta");
    assert_eq!(r["shown"], if shown { "ta" } else { "en" });
    assert_eq!(app.ui.interface_language, Preference::Tamil);
    if shown {
        assert_eq!(with_language("ta", || Preference::Tamil.name()), "தமிழ்");
    } else {
        assert!(app.status.as_ref().is_some_and(|(s, _)| s.contains("No Tamil font")));
        assert_eq!(with_language("ta", || Preference::Tamil.name()), "Tamil");
    }
}

/// Bangla has one form for every count, and shows only with a font that has its letters; only the
/// Bangla interface loads one, so the picker writes বাংলা there and Bangla in every other. Without
/// a font the interface stays English and choosing Bangla says why.
#[test]
fn bangla_takes_one_form_and_needs_a_bangla_font() {
    assert_eq!(Preference::parse("bn"), Some(Preference::Bangla));
    assert_eq!(Preference::Bangla.native_name(), "বাংলা");
    with_language("bn", || {
        for n in [1, 5] {
            assert_eq!(count(n, "{n} commit", "{n} commits"), format!("{n}টি কমিট"));
        }
        assert_eq!(t("Layers"), "লেয়ার");
    });
    assert_eq!(with_language("en", || Preference::Bangla.name()), "Bangla");
    let mut app = CadApp::new(Session::new(), Services::default());
    let r = app.run("ui.language", json!({"lang": "bn"})).unwrap();
    let shown = crate::theme::can_show("bn");
    assert_eq!(r["interfaceLanguage"], "bn");
    assert_eq!(r["shown"], if shown { "bn" } else { "en" });
    if shown {
        assert_eq!(with_language("bn", || Preference::Bangla.name()), "বাংলা");
    } else {
        assert!(app.status.as_ref().is_some_and(|(s, _)| s.contains("No Bangla font")));
        assert_eq!(with_language("bn", || Preference::Bangla.name()), "Bangla");
    }
}

/// Thai has one form for every count, and shows only with a font that has its letters; only the
/// Thai interface loads one, so the picker writes ไทย there and Thai in every other. Without
/// a font the interface stays English and choosing Thai says why.
#[test]
fn thai_takes_one_form_and_needs_a_thai_font() {
    assert_eq!(Preference::parse("th"), Some(Preference::Thai));
    assert_eq!(Preference::Thai.native_name(), "ไทย");
    with_language("th", || {
        for n in [1, 5] {
            assert_eq!(count(n, "{n} commit", "{n} commits"), format!("{n} คอมมิต"));
        }
        assert_eq!(t("Layers"), "เลเยอร์");
    });
    assert_eq!(with_language("en", || Preference::Thai.name()), "Thai");
    let mut app = CadApp::new(Session::new(), Services::default());
    let r = app.run("ui.language", json!({"lang": "th"})).unwrap();
    let shown = crate::theme::can_show("th");
    assert_eq!(r["interfaceLanguage"], "th");
    assert_eq!(r["shown"], if shown { "th" } else { "en" });
    if shown {
        assert_eq!(with_language("th", || Preference::Thai.name()), "ไทย");
    } else {
        assert!(app.status.as_ref().is_some_and(|(s, _)| s.contains("No Thai font")));
        assert_eq!(with_language("th", || Preference::Thai.name()), "Thai");
    }
}

/// Vietnamese has one form for every count, and shows only with an interface font that has its
/// tone-marked letters; without one it stays English and says why.
#[test]
fn vietnamese_takes_one_form_and_needs_a_font_with_its_letters() {
    assert_eq!(Preference::parse("vi"), Some(Preference::Vietnamese));
    assert_eq!(Preference::Vietnamese.native_name(), "Tiếng Việt");
    let vi = LANGUAGES.iter().find(|l| l.code == "vi").unwrap();
    assert_eq!(vi.plural_forms, 1);
    assert!([0, 1, 2, 5, 21, 111].into_iter().all(|n| (vi.plural)(n) == 0));
    let mut app = CadApp::new(Session::new(), Services::default());
    let r = app.run("ui.language", json!({"lang": "vi"})).unwrap();
    let shown = crate::theme::can_show("vi");
    assert_eq!(r["shown"], if shown { "vi" } else { "en" });
    if !shown {
        assert!(app.status.as_ref().is_some_and(|(s, _)| s.contains("Vietnamese letters")));
        assert_eq!(Preference::Vietnamese.name(), "Vietnamese");
    }
}

/// The Ukrainian catalog has a translation for every phase-15 electrical label, not the
/// English fallback.
#[test]
fn uk_rows_for_phase15_labels_exist() {
    with_language("uk", || {
        for source in [
            "Outlet",
            "Switch",
            "Edit Electrical",
            "Delete Electrical",
            "Connection",
            "Edit Connection",
            "Delete Connection",
            "Circuit Brightness",
            "Auto Outlets",
            "Light Set",
            "Electrical View",
            "Show Level",
            "Edit Level",
            "Electrical",
            "Duplex Outlet",
            "GFCI Outlet",
            "240 V Outlet",
            "Single-Pole Switch",
        ] {
            assert!(t(source) != source, "{source}");
        }
    });
}

#[test]
fn uk_roof_translations_exist_and_are_correct() {
    with_language("uk", || {
        assert_eq!(t("Roof"), "Дах");
        assert_eq!(t("Roof Automatic"), "Автоматичний дах");
        assert_eq!(t("Roof Plane"), "Площина даху");
        assert_eq!(t("Automatic"), "Автоматичний");
        assert_eq!(t("Plane"), "Площина");
    });
}

#[test]
fn uk_roof_translations_are_not_english_fallbacks() {
    with_language("uk", || {
        // If a translation is missing, t() returns the English source.
        // Verify these are actually translated (different from source).
        assert_ne!(t("Roof"), "Roof");
        assert_ne!(t("Roof Automatic"), "Roof Automatic");
        assert_ne!(t("Roof Plane"), "Roof Plane");
        assert_ne!(t("Automatic"), "Automatic");
        assert_ne!(t("Plane"), "Plane");
    });
}

#[test]
fn uk_roof_translations_use_correct_cyrillic() {
    with_language("uk", || {
        // Verify translations contain Cyrillic characters, not Latin.
        for (source, expected) in [("Roof", "Дах"), ("Roof Automatic", "Автоматичний дах"), ("Roof Plane", "Площина даху")]
        {
            let translated = t(source);
            assert_eq!(translated, expected, "{source}");
            // All characters should be non-ASCII (Cyrillic) or spaces
            assert!(translated.chars().all(|c| c == ' ' || !c.is_ascii()), "{source}: {translated}");
        }
    });
}

#[test]
fn polish_plural_forms() {
    for (n, expected) in [(0, 2), (1, 0), (2, 1), (4, 1), (5, 2), (12, 2), (14, 2), (21, 2), (22, 1), (24, 1), (25, 2), (101, 2), (102, 1), (112, 2)]
    {
        assert_eq!(plural_pl(n), expected, "n={n}");
    }
}

#[test]
fn hebrew_counts_locale_and_lookup() {
    assert_eq!(Preference::parse("he"), Some(Preference::Hebrew));
    assert_eq!(locale_language("he-IL"), Some("he"));
    assert_eq!(locale_language("iw-IL"), Some("he"));
    assert_eq!(Preference::Hebrew.native_name(), "עברית");
    assert_eq!(Preference::hebrew_picker_name(true), "עברית");
    assert_eq!(Preference::hebrew_picker_name(false), "Hebrew");
    let he = LANGUAGES.iter().find(|l| l.code == "he").unwrap();
    assert_eq!(he.plural_forms, 3);
    for (n, expected) in [(0, 2), (1, 0), (2, 1), (3, 2), (10, 2), (20, 2), (u64::MAX, 2)] {
        assert_eq!(plural_he(n), expected, "n={n}");
    }
    with_language("he", || {
        assert_eq!(menu("Dimension"), "מידות");
        assert_eq!(t("Dimension"), "מידה");
        assert_eq!(count(1, "{n} contributor", "{n} contributors"), "1 תורם");
        assert_eq!(count(2, "{n} contributor", "{n} contributors"), "2 תורמים");
        assert_eq!(count(5, "{n} contributor", "{n} contributors"), "5 תורמים");
    });
    assert_eq!(tr("he", "Properties"), "מאפיינים");
    let mut app = CadApp::new(Session::new(), Services::default());
    let r = app.run("ui.language", json!({"lang": "he"})).unwrap();
    let shown = crate::theme::can_show("he");
    assert_eq!(r["interfaceLanguage"], "he");
    assert_eq!(r["shown"], if shown { "he" } else { "en" });
    assert_eq!(app.ui.interface_language, Preference::Hebrew);
    assert_eq!(with_language("he", || Preference::Hebrew.name()), Preference::hebrew_picker_name(shown));
    if !shown {
        assert!(app.status.as_ref().is_some_and(|(s, _)| s.contains("No Hebrew font")));
    }
}

#[test]
fn hebrew_renders_mixed_hebrew_numerals_and_latin_in_bidi_order() {
    if !crate::theme::can_show("he") {
        return;
    }
    let mixed = tr("he", "3D mouse busy, possibly 3DxWare or missing device permissions");
    assert!(mixed.contains("עכבר") && mixed.contains("3DxWare") && mixed.contains("חסרות"), "{mixed}");
    let ctx = egui::Context::default();
    crate::framework::install_headless(&ctx);
    crate::theme::install_fonts(&ctx, "he");
    let mut output = ctx.run_ui(Default::default(), |_| {});
    output.textures_delta.clear();
    let galley = ctx.fonts_mut(|f| f.layout_no_wrap(mixed.to_string(), egui::FontId::proportional(14.0), egui::Color32::WHITE));
    assert!(!galley.rows.is_empty());
    let mut xs_by_char: Vec<(char, f32)> = Vec::new();
    for row in &galley.rows {
        for glyph in &row.glyphs {
            xs_by_char.push((glyph.chr, glyph.pos.x));
        }
    }
    assert!(!xs_by_char.is_empty());
    // In RTL reading order, the opening Hebrew word (`ע`) sits to the right of the embedded
    // `3DxWare` run, which in turn sits to the right of the trailing Hebrew word (`ת` at end).
    let first_hebrew_x = xs_by_char.iter().filter(|(c, _)| *c == 'ע').map(|(_, x)| *x).fold(f32::NEG_INFINITY, f32::max);
    let latin_digit_x = xs_by_char.iter().find(|(c, _)| *c == '3').map(|(_, x)| *x).unwrap();
    let last_hebrew_x = xs_by_char.iter().filter(|(c, _)| *c == 'ת').map(|(_, x)| *x).fold(f32::INFINITY, f32::min);
    assert!(
        first_hebrew_x > latin_digit_x && latin_digit_x > last_hebrew_x,
        "expected RTL visual order (ע > 3DxWare > ת): first_he={first_hebrew_x}, latin={latin_digit_x}, last_he={last_hebrew_x}, glyphs={xs_by_char:?}"
    );
}

/// Arabic gives Stretch, Trim and Point words of their own: Stretch read «تمديد» like Extend,
/// Trim's prompts said «قص» like Cut, and Point read «تأشير», then the catalog's word for dimensioning.
#[test]
fn arabic_tells_stretch_trim_and_point_from_their_neighbours() {
    // The words themselves: a pair that merely differs also differs when a row is missing and both
    // fall back to English, and Point and Dimension already differed before.
    for (key, word) in [("Stretch", "تمطيط"), ("Trim", "تشذيب"), ("Point", "نقطة")] {
        assert_eq!(tr("ar", key), word, "{key}");
    }
    for (a, b) in [("Stretch", "Extend"), ("Trim", "Cut"), ("Point", "Dimension")] {
        assert_ne!(tr("ar", a), tr("ar", b), "{a} and {b} share a word");
    }
    for (prompt, verb) in [
        ("Select object to trim or shift-select to extend", "تشذيب"),
        ("Select object to extend or shift-select to trim", "تشذيب"),
        ("Select objects to stretch by crossing-window or crossing-polygon...", "تمطيط"),
    ] {
        assert!(tr("ar", prompt).contains(verb), "{prompt}");
    }
}

/// The Dimension menu and 32 other rows read «تأشير» (marking) (#3081). Wipeout shared Clear's
/// word, which is also Erase's, and Perpendicular shared Vertical's in the constraint list.
#[test]
fn arabic_dimensions_wipeout_and_perpendicular_have_their_own_words() {
    for row in include_str!("ar.tsv").lines().filter(|l| !l.starts_with('#')) {
        assert!(!row.contains("تأشير"), "{row}");
    }
    assert_eq!(tr("ar", "Wipeout"), "حجب");
    for (a, b) in [("Wipeout", "Erase"), ("Wipeout", "Clear"), ("Perpendicular", "Vertical")] {
        // A missing row falls back to English, which differs too.
        for key in [a, b] {
            assert_ne!(tr("ar", key), key, "{key} is not translated");
        }
        assert_ne!(tr("ar", a), tr("ar", b), "{a} and {b} share a word");
    }
}

#[test]
fn dutch_and_european_portuguese_registration_and_plurals() {
    assert_eq!(Preference::parse("nl"), Some(Preference::Dutch));
    assert_eq!(Preference::parse("pt-PT"), Some(Preference::Portuguese));
    assert_eq!(Preference::Dutch.native_name(), "Nederlands");
    assert_eq!(Preference::Portuguese.native_name(), "Português (Portugal)");
    // Verify LANGUAGES plural wiring: nl and pt-PT treat 0 as plural (1), while pt-BR treats 0 as singular (0).
    let nl = LANGUAGES.iter().find(|l| l.code == "nl").expect("nl registered");
    let pt_pt = LANGUAGES.iter().find(|l| l.code == "pt-PT").expect("pt-PT registered");
    let pt_br = LANGUAGES.iter().find(|l| l.code == "pt-BR").expect("pt-BR registered");
    assert_eq!(((nl.plural)(0), (nl.plural)(1), (nl.plural)(2)), (1, 0, 1));
    assert_eq!(((pt_pt.plural)(0), (pt_pt.plural)(1), (pt_pt.plural)(2)), (1, 0, 1));
    assert_eq!(((pt_br.plural)(0), (pt_br.plural)(1), (pt_br.plural)(2)), (0, 0, 1));
}

#[test]
fn finnish_locales_preferences_and_plural_forms() {
    for tag in ["fi", "fi-FI", "fi_FI.UTF-8", "FI-fi", " fi-FI "] {
        assert_eq!(locale_language(tag), Some("fi"), "{tag}");
    }
    // `fil` is Filipino and `fin` the three-letter code; neither picks Finnish. `sv-FI` stays Swedish.
    for tag in ["fil", "fin", "suomi"] {
        assert_eq!(locale_language(tag), None, "{tag}");
    }
    assert_eq!(locale_language("sv-FI"), Some("sv"));
    assert_eq!(Preference::parse("fi"), Some(Preference::Finnish));
    assert_eq!(Preference::Finnish.name(), "Suomi");
    assert_eq!(Preference::Finnish.resolve(&["en-US".into()]), "fi");
    assert_eq!(Preference::Auto.resolve(&["ja-JP".into(), "fi-FI".into(), "en-US".into()]), "fi");
    let mut app = CadApp::new(Session::new(), Services::default());
    app.ui.interface_language = Preference::Finnish;
    let mut restored = CadApp::new(Session::new(), Services::default());
    restored.load_prefs(&app.prefs_json());
    assert_eq!(restored.ui.interface_language, Preference::Finnish);
    with_language("fi", || {
        for n in [0, 1, 2, 5, 21, u64::MAX] {
            // Other numbers than 1 take the partitive singular: 1 osallistuja, 2 osallistujaa.
            let (contributor, commit) = if n == 1 { ("osallistuja", "kommitti") } else { ("osallistujaa", "kommittia") };
            assert_eq!(count(n, "{n} contributor", "{n} contributors"), format!("{n} {contributor}"));
            assert_eq!(count(n, "{n} commit", "{n} commits"), format!("{n} {commit}"));
        }
        assert_eq!(format("Current: {color}", &[("color", "{n} Open".into())]), "Nykyinen: {n} Open");
    });
}

#[test]
fn finnish_menu_headings_keep_object_labels() {
    with_language("fi", || {
        assert_eq!(menu("Dimension"), "Mitoitus");
        assert_eq!(t("Dimension"), "Mitta");
        assert_eq!(menu("View"), "Näytä");
        assert_eq!(menu("Draw"), "Piirrä");
        assert_eq!(menu("Edit"), "Muokkaa");
        assert_eq!(menu("Modify"), "Muuta");
        assert_eq!(menu("File"), "Tiedosto");
        // Every menu bar heading reads differently.
        let headings: BTreeSet<_> = crate::menus::MENUS.iter().map(|m| menu(m)).collect();
        assert_eq!(headings.len(), crate::menus::MENUS.len());
    });
}

#[test]
fn live_finnish_switch_preserves_drawing_command_and_saved_choice() {
    let mut app = CadApp::new(Session::new(), Services::default());
    app.ui.in_window_menu = true;
    app.session.state_mut().unwrap().title = "Open".into();
    let ctx = egui::Context::default();
    crate::framework::install_headless(&ctx);
    app.logic(&ctx);
    assert!(render(&mut app, &ctx).contains("Properties"));
    app.start("line");
    // The drawn rects move with the translated text.
    let cmdline_text_state = |app: &CadApp| {
        let mut state = crate::control::cmdline_state(app);
        if let Some(o) = state.as_object_mut() {
            o.remove("rect");
            o.remove("keywordWidgets");
        }
        state
    };
    let prompt = cmdline_text_state(&app);
    let commands = crate::control::all_commands(&app);
    app.run("ui.language", json!({"lang":"fi"})).unwrap();
    let text = render(&mut app, &ctx);
    for label in ["Ominaisuudet", "Tiedosto", "Näytä", "Piirrä", "Mitoitus", "Määritä ensimmäinen piste"] {
        assert!(text.contains(label), "missing {label}: {text}");
    }
    assert_eq!(app.language(), "fi");
    assert_eq!(app.session.state().unwrap().title, "Open");
    assert_eq!(cmdline_text_state(&app), prompt);
    assert_eq!(crate::control::all_commands(&app), commands);
    app.run("ui.language", json!({"lang":"en"})).unwrap();
    assert!(render(&mut app, &ctx).contains("Properties"));
}

#[test]
fn finnish_dialogs_render_with_stable_ids() {
    for (dialog, heading) in [
        ("dsettings", "Piirtoasetukset"),
        ("about", "Tietoja CADCraftista"),
        ("commands", "Komentojen viiteopas"),
        ("layers", "Tasojen ominaisuuksien hallinta"),
        ("qselect", "Pikavalinta"),
        ("parameters", "Parametrien hallinta"),
        ("language", "Suomi"),
        ("options:preferences", "Käyttäjän asetukset"),
    ] {
        let mut app = CadApp::new(Session::new(), Services::default());
        app.ui.interface_language = Preference::Finnish;
        app.ui.dialog = Some(dialog.into());
        let ctx = egui::Context::default();
        crate::framework::install_headless(&ctx);
        app.logic(&ctx);
        let text = render(&mut app, &ctx);
        assert!(text.contains(heading), "{dialog}: {text}");
        assert_eq!(app.ui.dialog.as_deref(), Some(dialog));
    }
}

#[test]
fn default_fonts_cover_finnish_letters_and_quotes() {
    let ctx = egui::Context::default();
    let mut output = ctx.run_ui(Default::default(), |_| {});
    output.textures_delta.clear();
    let letters: BTreeSet<_> = "ÄÖÅäöåŠšŽž”–".chars().collect();
    ctx.fonts_mut(|view| {
        for family in [egui::FontFamily::Proportional, egui::FontFamily::Monospace] {
            let chars = view.characters(&family);
            for c in &letters {
                assert!(chars.contains_key(c), "missing {c} in {family:?}");
            }
        }
    });
}
