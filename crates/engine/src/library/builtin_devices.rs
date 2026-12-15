//! The built-in electrical device items.

use cadcraft_arch::library::settings::DeviceSettings;
use cadcraft_arch::library::{Category, ItemKind, ItemRecord};
use cadcraft_doc::arch::ElectricalKind;

fn device_name(kind: ElectricalKind) -> &'static str {
    match kind {
        ElectricalKind::Duplex => "Duplex outlet",
        ElectricalKind::Gfci => "GFCI outlet",
        ElectricalKind::Outlet240 => "240V outlet",
        ElectricalKind::SinglePole => "Single-pole switch",
        ElectricalKind::ThreeWay => "Three-way switch",
        ElectricalKind::Dimmer => "Dimmer switch",
        ElectricalKind::Data => "Data plate",
        ElectricalKind::Phone => "Phone plate",
        ElectricalKind::Coax => "Coax plate",
        ElectricalKind::Hdmi => "HDMI plate",
        ElectricalKind::Usb => "USB plate",
        ElectricalKind::Combo => "Combo plate",
    }
}

fn device_keywords(kind: ElectricalKind) -> Vec<&'static str> {
    match kind {
        ElectricalKind::Duplex => vec!["device", "outlet", "duplex", "power"],
        ElectricalKind::Gfci => vec!["device", "outlet", "gfci", "ground fault"],
        ElectricalKind::Outlet240 => vec!["device", "outlet", "240v", "appliance"],
        ElectricalKind::SinglePole => vec!["device", "switch", "single pole", "light"],
        ElectricalKind::ThreeWay => vec!["device", "switch", "three way", "lighting"],
        ElectricalKind::Dimmer => vec!["device", "switch", "dimmer", "lighting"],
        ElectricalKind::Data => vec!["device", "low voltage", "data", "network"],
        ElectricalKind::Phone => vec!["device", "low voltage", "phone", "telephone"],
        ElectricalKind::Coax => vec!["device", "low voltage", "coax", "tv"],
        ElectricalKind::Hdmi => vec!["device", "low voltage", "hdmi", "video"],
        ElectricalKind::Usb => vec!["device", "low voltage", "usb", "charge"],
        ElectricalKind::Combo => vec!["device", "low voltage", "combo", "data", "coax"],
    }
}

fn device_record(kind: ElectricalKind) -> ItemRecord {
    let mut rec = ItemRecord {
        id: format!("device:{}", kind.key()),
        name: device_name(kind).to_string(),
        category: Category::LightingAndElectrical.name().to_string(),
        folder: if kind.is_low_voltage() || kind == ElectricalKind::Combo { "Low voltage".to_string() } else { "Outlets and switches".to_string() },
        kind: ItemKind::Device,
        symbol_type: "device".to_string(),
        placement: Some("wall".to_string()),
        size: Some([0.115, 0.006, 0.115]),
        keywords: device_keywords(kind).into_iter().map(str::to_string).collect(),
        source: "built in".to_string(),
        licence: "CC0-1.0".to_string(),
        author: "CADCraft".to_string(),
        catalog: "builtin".to_string(),
        read_only: true,
        redistributable: true,
        ..Default::default()
    };
    let mut settings = DeviceSettings::default();
    if kind == ElectricalKind::Combo {
        settings.ports = vec!["data".to_string(), "coax".to_string()];
    }
    rec.device = Some(settings);
    rec
}

/// The built-in device records.
pub fn items() -> Vec<ItemRecord> {
    ElectricalKind::ALL.iter().map(|&kind| device_record(kind)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_electrical_kind_is_a_library_item() {
        let items = items();
        assert_eq!(items.len(), ElectricalKind::ALL.len());
        for kind in ElectricalKind::ALL {
            let id = format!("device:{}", kind.key());
            let rec = items.iter().find(|item| item.id == id).expect("device entry");
            assert_eq!(rec.kind, ItemKind::Device);
            assert_eq!(rec.category, Category::LightingAndElectrical.name());
            assert_eq!(rec.folder, if kind.is_low_voltage() || kind == ElectricalKind::Combo { "Low voltage" } else { "Outlets and switches" });
            assert_eq!(rec.symbol_type, "device");
            assert_eq!(rec.placement.as_deref(), Some("wall"));
            assert_eq!(rec.size, Some([0.115, 0.006, 0.115]));
            assert!(rec.device.is_some());
            if kind == ElectricalKind::Combo {
                assert_eq!(rec.device.as_ref().unwrap().ports, vec!["data", "coax"]);
            }
        }
    }

    fn record_for(items: &[ItemRecord], kind: ElectricalKind) -> &ItemRecord {
        let id = format!("device:{}", kind.key());
        items.iter().find(|item| item.id == id).expect("device entry")
    }

    #[test]
    fn device_ids_round_trip_to_their_kind() {
        let items = items();
        for kind in ElectricalKind::ALL {
            let rec = record_for(&items, kind);
            let key = rec.id.strip_prefix("device:").expect("a device id");
            assert_eq!(ElectricalKind::parse(key).map(|k| k.key()), Some(kind.key()));
            assert_eq!(rec.name, device_name(kind));
            assert!(rec.keywords.iter().any(|k| k == "device"), "{}", rec.id);
        }
    }

    /// Every built-in record is uniquely named, has a folder and keywords, and is ours to ship.
    #[test]
    fn device_records_are_unique_and_well_formed() {
        let items = items();
        let mut ids: Vec<&str> = items.iter().map(|item| item.id.as_str()).collect();
        ids.sort_unstable();
        let unique = ids.len();
        ids.dedup();
        assert_eq!(unique, ids.len(), "device ids must be unique");
        for rec in &items {
            assert!(rec.id.starts_with("device:"), "{}", rec.id);
            assert!(!rec.name.trim().is_empty(), "{}", rec.id);
            assert!(!rec.folder.trim().is_empty(), "{}", rec.id);
            assert!(!rec.keywords.is_empty(), "{}", rec.id);
            assert!(rec.read_only, "{}", rec.id);
            assert!(rec.redistributable, "{}", rec.id);
            let size = rec.size.expect("a size");
            assert!(size.iter().all(|v| v.is_finite() && *v > 0.0), "{}: {size:?}", rec.id);
            assert_eq!(size[1], 0.006, "{}", rec.id);
            assert_eq!(size[2], 0.115, "{}", rec.id);
        }
    }

    /// Only the combo plate has ports, and every low-voltage plate keeps its folder.
    #[test]
    fn only_the_combo_plate_carries_ports() {
        let items = items();
        let mut with_ports = Vec::new();
        for rec in &items {
            let kind = ElectricalKind::parse(rec.id.strip_prefix("device:").expect("a device id")).expect("a known kind");
            let ports = rec.device.as_ref().expect("device settings").ports.clone();
            if !ports.is_empty() {
                assert_eq!(kind, ElectricalKind::Combo, "{}", rec.id);
                assert!(ports.iter().all(|p| !p.trim().is_empty()), "{}", rec.id);
                with_ports.push(rec.id.clone());
            }
        }
        assert_eq!(with_ports, vec!["device:combo".to_string()]);
    }

    #[test]
    fn device_records_carry_their_default_plate_settings() {
        let items = items();
        let want = DeviceSettings::default();
        for kind in ElectricalKind::ALL {
            let rec = record_for(&items, kind);
            let got = rec.device.as_ref().expect("device settings");
            assert_eq!(got.style, want.style, "{}", rec.id);
            assert_eq!(got.gangs, want.gangs, "{}", rec.id);
            if kind == ElectricalKind::Combo {
                assert_eq!(got.ports, vec!["data".to_string(), "coax".to_string()], "{}", rec.id);
            } else {
                assert!(got.ports.is_empty(), "{}", rec.id);
            }
        }
    }

    /// Every record has its own name, and no record repeats a keyword, so a search finds an item once.
    #[test]
    fn device_names_are_unique_and_keywords_do_not_repeat() {
        let items = items();
        let mut names: Vec<&str> = items.iter().map(|item| item.name.as_str()).collect();
        names.sort_unstable();
        let unique = names.len();
        names.dedup();
        assert_eq!(unique, names.len(), "device names must be unique");
        for rec in &items {
            let mut words: Vec<&str> = rec.keywords.iter().map(String::as_str).collect();
            words.sort_unstable();
            let unique = words.len();
            words.dedup();
            assert_eq!(unique, words.len(), "{}: {:?}", rec.id, rec.keywords);
            assert!(rec.keywords.iter().all(|k| *k == k.trim().to_lowercase()), "{}: {:?}", rec.id, rec.keywords);
        }
    }

    /// The combo plate files under Low voltage although its kind is not itself low voltage, so the
    /// folder rule needs the explicit combo case to keep it there.
    #[test]
    fn the_combo_plate_files_under_low_voltage() {
        let items = items();
        let rec = record_for(&items, ElectricalKind::Combo);
        assert_eq!(rec.folder, "Low voltage", "{}", rec.id);
    }

    /// Every built-in device files under `Low voltage` exactly when its kind is a low-voltage one
    /// or it is the combo plate, and under `Outlets and switches` otherwise.
    #[test]
    fn every_device_item_files_in_its_folder_by_its_kind() {
        let items = items();
        for rec in &items {
            let key = rec.id.strip_prefix("device:").expect("a device id");
            let kind = ElectricalKind::parse(key).expect("a known kind");
            let low = kind.is_low_voltage() || kind == ElectricalKind::Combo;
            let want = if low { "Low voltage" } else { "Outlets and switches" };
            assert_eq!(rec.folder, want, "{} ({})", rec.id, kind.key());
        }
    }

    /// A plate has between one and four gangs, so every record offers settings the command takes.
    #[test]
    fn device_settings_offer_a_gang_count_the_command_takes() {
        for rec in &items() {
            let got = rec.device.as_ref().expect("device settings");
            assert!((1..=4).contains(&got.gangs), "{}: {}", rec.id, got.gangs);
            assert!(!got.style.trim().is_empty(), "{}", rec.id);
            assert!(got.ports.iter().all(|p| !p.trim().is_empty()), "{}", rec.id);
        }
    }
}
