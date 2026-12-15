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
}
