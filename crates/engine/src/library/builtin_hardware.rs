//! The built-in hardware items: cabinet pulls, knobs, hinges and latches, and the door sets.

use cadcraft_arch::cabinet_hardware::{DOOR_SETS, ITEMS, door_set_size};
use cadcraft_arch::library::{Category, HardwareSettings, ItemKind, ItemRecord};

use super::catalog::builtin;

/// The built-in hardware records: the eleven cabinet items (kind Hardware, category Cabinet
/// parts; pulls and knobs carry symbol type `pull` so everywhere that offers pulls offers them)
/// and the seven door sets (category Doors and windows, folder `Door hardware`).
pub fn items() -> Vec<ItemRecord> {
    let mut v = Vec::new();
    for (id, name, folder, size) in ITEMS {
        let word = id.strip_prefix("hardware:").unwrap_or(id);
        let (symbol_type, kind_word) = match folder {
            "Pulls" | "Knobs" => ("pull", if folder == "Pulls" { "pull" } else { "knob" }),
            "Hinges" => ("hinge", "hinge"),
            _ => ("latch", "latch"),
        };
        let mut r = builtin(
            id.to_string(),
            name.to_string(),
            Category::CabinetParts,
            folder,
            ItemKind::Hardware,
            symbol_type,
            &["hardware", "cabinet", kind_word, word],
        );
        r.size = Some(size);
        r.hardware = Some(HardwareSettings { finish: "satin-nickel".to_string(), size: Some(size) });
        v.push(r);
    }
    for (id, name) in DOOR_SETS {
        let word = id.strip_prefix("hardware:").unwrap_or(id);
        let mut r = builtin(
            id.to_string(),
            name.to_string(),
            Category::DoorsAndWindows,
            "Door hardware",
            ItemKind::Hardware,
            "door-hardware",
            &["hardware", "door", "handle", word],
        );
        let size = door_set_size(id);
        r.size = size;
        r.hardware = Some(HardwareSettings { finish: "satin-nickel".to_string(), size });
        v.push(r);
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;
    use cadcraft_arch::library::{matches, query_for};

    #[test]
    fn pull_items_are_offered_for_a_cabinet_pull() {
        let all = items();
        assert_eq!(all.len(), 18);
        let q = query_for("cabinet/cb0/pull").expect("a pull query");
        let offered: Vec<&str> = all.iter().filter(|r| matches(r, &q)).map(|r| r.id.as_str()).collect();
        // Bar and cup pulls and all three knobs are offered; hinges, latches and door sets are not.
        assert_eq!(offered.len(), 7, "{offered:?}");
        assert!(offered.contains(&"hardware:pull-bar-128"));
        assert!(offered.contains(&"hardware:knob-t"));
        assert!(!offered.iter().any(|id| id.contains("hinge") || id.contains("latch") || id.contains("door")));
        // The records carry their finish and size.
        for r in &all {
            let h = r.hardware.as_ref().expect("hardware settings");
            assert_eq!(h.finish, "satin-nickel");
            assert_eq!(h.size, r.size);
            assert_eq!(r.kind, ItemKind::Hardware);
        }
        let door = all.iter().find(|r| r.id == "hardware:door-handleset").expect("handleset");
        assert_eq!((door.category.as_str(), door.folder.as_str()), ("Doors and windows", "Door hardware"));
    }
}
