use std::collections::{BTreeMap, BTreeSet, HashMap};

use cadcraft_engine::command_specs;

const GROUPS: [&str; 14] = [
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
];

const PINNED_ARCH_IDS: &[&str] = &[
    "arch.default",
    "arch.wall.stretch",
    "archdetect",
    "backdrop",
    "backsplash",
    "backsplash.delete",
    "backsplash.edit",
    "build3d",
    "cabinet",
    "cabinet.delete",
    "cabinet.edit",
    "cabinet.face",
    "cabinet.fill",
    "circuit.brightness",
    "connection",
    "connection.delete",
    "connection.edit",
    "countertop",
    "countertop.delete",
    "countertop.detach",
    "countertop.edit",
    "deck",
    "deck.edit",
    "door",
    "electrical.delete",
    "electrical.edit",
    "elevation",
    "fixture",
    "fixture.delete",
    "fixture.edit",
    "fixture.types",
    "foundation",
    "foundation.delete",
    "foundation.edit",
    "furnishing.centre",
    "furnishing.delete",
    "furnishing.edit",
    "garagedoor",
    "illuminance",
    "level",
    "level.edit",
    "level.show",
    "library",
    "library.add",
    "library.copy",
    "library.delete",
    "library.edit",
    "library.filter",
    "library.icon",
    "library.install",
    "library.item",
    "library.local",
    "library.place",
    "library.tag",
    "library.trash",
    "lightfixture",
    "lightfixture.delete",
    "lightfixture.edit",
    "lightfixture.types",
    "lightset",
    "look",
    "material",
    "moldingline",
    "moldingline.delete",
    "moldingline.edit",
    "niche",
    "opening.edit",
    "outlet",
    "outlets.auto",
    "paint.material",
    "paint.object",
    "paint.pick",
    "pick3d",
    "plant",
    "planview",
    "planview.close",
    "planview.delete",
    "planview.edit",
    "planview.list",
    "planview.open",
    "railing",
    "render",
    "render.ladder",
    "roofauto",
    "roofplane",
    "room",
    "room.label",
    "room.moldings",
    "roomdetect",
    "schedule",
    "schedule.delete",
    "schedule.edit",
    "section",
    "sheet",
    "sheet.delete",
    "sheet.edit",
    "sheet.list",
    "sheet.open",
    "sheetset",
    "site",
    "soffit",
    "soffit.delete",
    "soffit.edit",
    "stair",
    "stair.edit",
    "sun",
    "sunangle",
    "sunstudy",
    "switch",
    "terrain",
    "terrain.contours",
    "terrain.delete",
    "terrain.modify",
    "terrain.query",
    "terrain.volumes",
    "tray",
    "tray.delete",
    "tray.edit",
    "view.delete",
    "view.dim",
    "view.electrical",
    "view.note",
    "view.note.delete",
    "view3d",
    "viewsheet",
    "walkthrough",
    "wall",
    "wall.split",
    "window",
];

#[test]
fn architecture_commands_register_under_a_group_submenu() {
    let specs = command_specs();
    let arch: Vec<_> = specs.iter().filter(|s| s.menu.first() == Some(&"Architecture")).collect();

    assert!(!arch.is_empty(), "Architecture command registry should not be empty.");

    let mut seen_groups = BTreeSet::new();
    for spec in arch {
        let menu = spec.menu;
        assert!(menu.len() >= 3 && menu.len() <= 4, "Architecture command {} has path {:?}; expected length 3 or 4.", spec.id, menu);
        assert_eq!(menu[0], "Architecture", "Architecture command {} is not under Architecture: {:?}", spec.id, menu);
        assert!(GROUPS.contains(&menu[1]), "Architecture command {} has unexpected group {:?} in path {:?}.", spec.id, menu.get(1), menu);
        seen_groups.insert(menu[1]);
    }

    for group in GROUPS {
        assert!(seen_groups.contains(group), "Architecture group {} has no commands registered under it.", group);
    }
}

#[test]
fn no_architecture_submenu_has_more_than_sixteen_entries() {
    let specs = command_specs();
    let mut level_entries: BTreeMap<Vec<&str>, BTreeSet<String>> = BTreeMap::new();

    for spec in specs.iter().filter(|s| s.menu.first() == Some(&"Architecture")) {
        let menu = spec.menu;
        match menu.len() {
            3 => {
                let parent = vec![menu[0], menu[1]];
                level_entries.entry(parent).or_default().insert(format!("cmd:{}", spec.id));
                level_entries.entry(vec![menu[0]]).or_default().insert(format!("sub:{}", menu[1]));
            }
            4 => {
                let parent = vec![menu[0], menu[1], menu[2]];
                level_entries.entry(parent).or_default().insert(format!("cmd:{}", spec.id));
                level_entries.entry(vec![menu[0], menu[1]]).or_default().insert(format!("sub:{}", menu[2]));
                level_entries.entry(vec![menu[0]]).or_default().insert(format!("sub:{}", menu[1]));
            }
            _ => {}
        }
    }

    for (path, entries) in &level_entries {
        assert!(entries.len() <= 16, "Architecture menu level {:?} has {} entries, which exceeds the 16-entry limit.", path, entries.len());
    }

    let root_entries = level_entries.get(&vec!["Architecture"]).cloned().unwrap_or_default();
    assert_eq!(
        root_entries.len(),
        14,
        "Architecture root should have exactly 14 group submenus, but has {} entries: {:?}",
        root_entries.len(),
        root_entries
    );
    assert!(
        root_entries.iter().all(|entry| entry.starts_with("sub:")),
        "Architecture root should contain only submenus, not command entries: {:?}",
        root_entries
    );
}

#[test]
fn architecture_command_ids_aliases_and_params_are_unchanged() {
    let specs = command_specs();
    let arch_specs: Vec<_> = specs.iter().filter(|s| s.menu.first() == Some(&"Architecture")).collect();
    let arch_ids: Vec<_> = arch_specs.iter().map(|s| s.id).collect();
    let mut arch_ids_sorted = arch_ids.clone();
    arch_ids_sorted.sort();

    assert!(
        arch_ids_sorted.len() >= PINNED_ARCH_IDS.len(),
        "Architecture registry has {} commands, expected at least {}.",
        arch_ids_sorted.len(),
        PINNED_ARCH_IDS.len()
    );

    let arch_id_count: HashMap<&str, usize> = arch_specs.iter().fold(HashMap::new(), |mut acc, spec| {
        *acc.entry(spec.id).or_insert(0) += 1;
        acc
    });

    for &id in PINNED_ARCH_IDS {
        assert!(arch_ids.iter().any(|&actual| actual == id), "Pinned Architecture id {} is missing from ARCH.", id);

        let arch_count = arch_id_count.get(id).copied().unwrap_or_default();
        let full_registry_count = specs.iter().filter(|spec| spec.id == id).count();
        assert!(
            arch_count == 1 && full_registry_count == 1,
            "pinned Architecture id `{}` appears {arch_count} times in ARCH and {full_registry_count} times in the full registry; command registration must be unique.",
            id
        );
    }

    let mut pinned_ids_sorted = PINNED_ARCH_IDS.to_vec();
    pinned_ids_sorted.sort();

    if arch_ids_sorted.len() == pinned_ids_sorted.len() {
        assert_eq!(arch_ids_sorted, pinned_ids_sorted, "Architecture ids differ from the pinned list.");
    }

    let arch_lookup: HashMap<&str, &cadcraft_engine::CommandSpec> = arch_specs.iter().map(|spec| (spec.id, *spec)).collect();

    let roofauto = arch_lookup.get("roofauto").expect("roofauto should exist in ARCH");
    assert!(roofauto.aliases.contains(&"ra"), "roofauto should retain the alias \"ra\".",);

    let wall = arch_lookup.get("wall").expect("wall should exist in ARCH");
    assert_eq!(wall.label, "Wall", "wall should keep the label \"Wall\".");

    let render = arch_lookup.get("render").expect("render should exist in ARCH");
    assert_eq!(render.label, "Render 3D", "render should keep the label \"Render 3D\".");

    for spec in arch_specs {
        assert!(!spec.label.trim().is_empty(), "Architecture command {} has an empty label.", spec.id);
    }
}

#[test]
fn architecture_ids_are_unique_and_count_is_pinned() {
    let specs = command_specs();
    let arch: Vec<_> = specs.iter().filter(|s| s.menu.first() == Some(&"Architecture")).collect();

    let mut seen: BTreeSet<&str> = BTreeSet::new();
    for spec in &arch {
        assert!(seen.insert(spec.id), "Architecture command id `{}` is registered more than once; the registry must be unique.", spec.id);
    }

    assert!(
        seen.len() >= PINNED_ARCH_IDS.len(),
        "Architecture registry has {} ids, but the pinned list requires at least {}.",
        seen.len(),
        PINNED_ARCH_IDS.len()
    );
}

#[test]
fn architecture_menu_labels_are_well_formed() {
    let specs = command_specs();
    let arch: Vec<_> = specs.iter().filter(|s| s.menu.first() == Some(&"Architecture")).collect();

    for spec in &arch {
        let menu = spec.menu;
        let group = menu[1];
        let label = menu[menu.len() - 1];

        assert!(!group.is_empty(), "Architecture command `{}` has an empty group name in path {:?}.", spec.id, menu);
        assert!(
            group.chars().next().map_or(false, |c| c.is_ascii_uppercase()),
            "Architecture command `{}` has group name {:?} that does not start with an uppercase letter.",
            spec.id,
            group
        );
        assert!(!group.contains('\0'), "Architecture command `{}` has a null byte in group name {:?}.", spec.id, group);

        assert!(!label.is_empty(), "Architecture command `{}` has an empty label {:?}.", spec.id, label);
        assert!(!label.contains('\0'), "Architecture command `{}` has a null byte in label {:?}.", spec.id, label);

        if menu.len() == 4 {
            let subgroup = menu[2];
            assert!(!subgroup.is_empty(), "Architecture command `{}` has an empty subgroup name in path {:?}.", spec.id, menu);
            assert!(!subgroup.contains('\0'), "Architecture command `{}` has a null byte in subgroup name {:?}.", spec.id, subgroup);
            assert!(
                subgroup != group,
                "Architecture command `{}` has subgroup {:?} that duplicates its parent group {:?}.",
                spec.id,
                subgroup,
                group
            );
        }
    }
}

#[test]
fn pinned_list_is_sorted_unique_and_conventional() {
    // No duplicates.
    let mut unique: BTreeSet<&str> = BTreeSet::new();
    for &id in PINNED_ARCH_IDS {
        assert!(unique.insert(id), "Pinned list contains duplicate id `{}`.", id);
    }

    // Byte-order sorted (matching Rust's default `str` sort).
    let expected: Vec<&str> = PINNED_ARCH_IDS.iter().cloned().collect();
    let mut sorted = expected.clone();
    sorted.sort();
    assert_eq!(sorted, expected, "Pinned list is not in byte-sort order.");

    // Every id is non-empty, all-lowercase, and uses only valid command-id characters.
    for &id in PINNED_ARCH_IDS {
        assert!(!id.is_empty(), "Pinned list contains an empty id.");
        assert!(id == id.to_lowercase(), "Pinned id `{}` is not all lowercase.", id);
        for c in id.chars() {
            assert!(c.is_ascii_alphanumeric() || c == '.' || c == '_', "Pinned id `{}` contains invalid character `{:?}`.", id, c);
        }
    }
}

/// The 14 group names themselves are a closed, well-formed constant: exactly fourteen,
/// mutually distinct, non-empty, null-free, and each beginning with an uppercase letter.
/// Pins the constant so a later edit that renames or merges two groups is caught.
#[test]
fn architecture_group_names_are_unique_and_well_formed() {
    assert_eq!(GROUPS.len(), 14, "expected exactly 14 Architecture groups");

    let unique: BTreeSet<&str> = GROUPS.iter().copied().collect();
    assert_eq!(unique.len(), GROUPS.len(), "Architecture group names must be distinct");

    for g in GROUPS {
        assert!(!g.is_empty(), "an Architecture group name is empty");
        assert!(!g.contains('\0'), "Architecture group name {:?} contains a null byte", g);
        assert!(
            g.chars().next().map_or(false, |c| c.is_ascii_uppercase()),
            "Architecture group name {:?} does not begin with an uppercase letter",
            g
        );
    }
}

/// Every Architecture menu path is structurally sound: every segment is non-blank and null-free,
/// the path starts at the root, and no two consecutive segments share the same name (a
/// degenerate "Walls > Walls" submenu). Checks the *registered* data, not just the `GROUPS`
/// constant.
#[test]
fn architecture_menu_paths_have_no_degenerate_segments() {
    for spec in command_specs() {
        if spec.menu.first() != Some(&"Architecture") {
            continue;
        }
        let menu = spec.menu;

        assert!(!menu.is_empty(), "Architecture command {} has an empty menu path", spec.id);
        assert_eq!(menu[0], "Architecture", "Architecture command {} path does not start at the root", spec.id);

        for (i, seg) in menu.iter().enumerate() {
            assert!(!seg.trim().is_empty(), "Architecture command {} has a blank menu segment {} ({:?})", spec.id, i, seg);
            assert!(!seg.contains('\0'), "Architecture command {} menu segment {} has a null byte ({:?})", spec.id, i, seg);
        }

        // Consecutive equal segments would make an unreadable submenu (e.g. Walls > Walls).
        for i in 1..menu.len() {
            assert!(
                menu[i] != menu[i - 1],
                "Architecture command {} has two equal consecutive menu segments {:?} / {:?}",
                spec.id,
                menu[i - 1],
                menu[i]
            );
        }
    }
}

/// The registry is a stable static: two independent calls to `command_specs()` must return the
/// same Architecture command set ("round-trip" / idempotence), and every Architecture id must
/// be in the canonical lower-case AutoCAD form (cmd.rs: "Ids are AutoCAD command names in
/// lower case") — a non-lowercase id would break case-insensitive `find_command` lookups.
#[test]
fn command_specs_is_stable_and_arch_ids_are_canonical() {
    let mut a: Vec<String> = command_specs().iter().filter(|s| s.menu.first() == Some(&"Architecture")).map(|s| s.id.to_string()).collect();
    let mut b: Vec<String> = command_specs().iter().filter(|s| s.menu.first() == Some(&"Architecture")).map(|s| s.id.to_string()).collect();
    a.sort();
    b.sort();
    assert_eq!(a, b, "the Architecture command registry must be stable across calls to `command_specs()`");

    for spec in command_specs() {
        if spec.menu.first() != Some(&"Architecture") {
            continue;
        }
        assert!(!spec.id.is_empty(), "Architecture command has an empty id");
        assert!(spec.id == spec.id.to_ascii_lowercase(), "Architecture id {} is not in lower-case AutoCAD form", spec.id);
    }
}
