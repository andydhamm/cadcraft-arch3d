//! Library item records and categories.

use serde::{Deserialize, Serialize};

/// The top-level categories of library items.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Category {
    Furniture,
    AppliancesAndPlumbing,
    CabinetParts,
    LightingAndElectrical,
    Materials,
    DoorsAndWindows,
    Plants,
    Backdrops,
    User,
}

impl Category {
    /// All categories in display order.
    pub const ALL: [Category; 9] = [
        Category::Furniture,
        Category::AppliancesAndPlumbing,
        Category::CabinetParts,
        Category::LightingAndElectrical,
        Category::Materials,
        Category::DoorsAndWindows,
        Category::Plants,
        Category::Backdrops,
        Category::User,
    ];

    /// The display name of the category.
    pub fn name(self) -> &'static str {
        match self {
            Category::Furniture => "Furniture",
            Category::AppliancesAndPlumbing => "Appliances and plumbing fixtures",
            Category::CabinetParts => "Cabinet parts",
            Category::LightingAndElectrical => "Lighting and electrical",
            Category::Materials => "Materials",
            Category::DoorsAndWindows => "Doors and windows",
            Category::Plants => "Plants",
            Category::Backdrops => "Backdrops",
            Category::User => "User catalog",
        }
    }

    /// Parse a category from its display name.
    pub fn parse(s: &str) -> Option<Category> {
        match s {
            "Furniture" => Some(Category::Furniture),
            "Appliances and plumbing fixtures" => Some(Category::AppliancesAndPlumbing),
            "Cabinet parts" => Some(Category::CabinetParts),
            "Lighting and electrical" => Some(Category::LightingAndElectrical),
            "Materials" => Some(Category::Materials),
            "Doors and windows" => Some(Category::DoorsAndWindows),
            "Plants" => Some(Category::Plants),
            "Backdrops" => Some(Category::Backdrops),
            "User catalog" => Some(Category::User),
            _ => None,
        }
    }
}

/// The kind of item in the library.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ItemKind {
    #[default]
    Symbol,
    Material,
    Backdrop,
    Door,
    Window,
    Plant,
    LightFixture,
    Finish,
    Cabinet,
    Fixture,
    FrontStyle,
    Group,
    /// A built-in cabinet-face appliance item.
    FaceAppliance,
    /// A molding profile (`profile` holds the closed outline).
    Molding,
    /// An electrical device (outlet, switch).
    Device,
    /// Hardware (knob, hinge, latch).
    Hardware,
    /// A wall type of the user's own (`wall_types` holds it).
    WallType,
}

/// Whether a licence lets the item ship with the app (the named licences, exact strings).
pub fn redistributable(licence: &str) -> bool {
    matches!(licence, "CC0-1.0" | "CC-BY-3.0" | "CC-BY-3.0-US" | "CC-BY-4.0" | "LAL-1.3" | "MIT" | "Apache-2.0" | "MIT OR Apache-2.0")
}

/// A single item in the library.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ItemRecord {
    pub id: String,
    pub name: String,
    pub category: String,
    pub folder: String,
    pub kind: ItemKind,
    pub symbol_type: String,
    pub placement: Option<String>,
    pub size: Option<[f64; 3]>,
    pub keywords: Vec<String>,
    pub tags: Vec<String>,
    pub style: Option<String>,
    /// The door type a door item places as (phase 31). `None` leaves it to the style table.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub door_type: Option<String>,
    /// The window type a window item places as (phase 31). `None` leaves it to the style table.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub window_type: Option<String>,
    /// The mark the item is listed under (phase 31). Free text: it names the item, it changes no
    /// geometry.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mark: Option<String>,
    pub source: String,
    pub licence: String,
    pub author: String,
    pub attribution: String,
    pub catalog: String,
    pub read_only: bool,
    #[serde(default, skip_serializing_if = "Option::is_none", rename = "normalMap")]
    pub normal_map: Option<String>,
    /// The files of a scanned material beside its colour (`file`), and how to read them.
    #[serde(default, skip_serializing_if = "cadcraft_doc::arch::MaterialMaps::is_default")]
    pub maps: cadcraft_doc::arch::MaterialMaps,
    pub file: Option<String>,
    pub elevation: Option<f64>,
    pub cutout: Option<[f64; 2]>,
    pub notes: String,
    /// The closed 2D outline of a molding item (metres, x out, y up).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub profile: Option<Vec<[f64; 2]>>,
    /// The material a material item defines.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub material: Option<cadcraft_doc::arch::MaterialSpec>,
    /// The settings of a device item.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub device: Option<super::settings::DeviceSettings>,
    /// The settings of a hardware item.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hardware: Option<super::settings::HardwareSettings>,
    /// The settings of a light item.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub light: Option<super::settings::LightSettings>,
    /// The wall type an item holds, and after it the one below it.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub wall_types: Vec<cadcraft_doc::arch::WallType>,
    /// The kind a user copy copies.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub of: Option<String>,
    /// Whether the licence lets the item ship with the app ([`redistributable`]).
    pub redistributable: bool,
}

/// Determine the folder for a given category and symbol type.
pub fn folder_for(category: &str, symbol_type: &str) -> &'static str {
    match symbol_type {
        "chair" | "stool" => "Chairs and stools",
        "sofa" => "Sofas",
        "bed" => "Beds",
        "table" => "Tables",
        "desk" => "Desks",
        "storage" => "Storage",
        "rug" => "Rugs",
        "décor" => "Décor",
        "sink" | "lavatory" | "faucet" => "Sinks and faucets",
        "toilet" | "bathtub" | "shower" => "Bath",
        "range" | "cooktop" | "oven" | "hood" => "Cooking",
        "refrigerator" => "Refrigerators",
        "dishwasher" | "washer" => "Laundry and dishwashers",
        "light" => "Lights",
        "pull" => "Pulls",
        "device" => "Outlets and switches",
        "mechanical" => "Mechanical",
        "knob" => "Knobs",
        "hinge" => "Hinges",
        "latch" => "Latches",
        "door-hardware" => "Door hardware",
        "plant" => "Plants",
        "material" => "Images",
        "backdrop" => "Backdrops",
        _ => "Other",
    }
}

/// Determine the layer for a given category and symbol type.
pub fn layer_for(category: &str, symbol_type: &str) -> &'static str {
    match symbol_type {
        "mechanical" => return "M-EQPM",
        "device" => return "E-POWR",
        _ => {}
    }
    match category {
        "Furniture" => "I-FURN",
        "Appliances and plumbing fixtures" => match symbol_type {
            "sink" | "lavatory" | "faucet" | "toilet" | "bathtub" | "shower" => "P-FLOR-FIXT",
            _ => "A-FLOR-APPL",
        },
        "Lighting and electrical" => "E-LITE",
        "Plants" => "L-PLNT",
        _ => "I-FURN",
    }
}

/// Determine the IFC class for a given category and symbol type.
pub fn ifc_class_for(category: &str, symbol_type: &str) -> &'static str {
    match category {
        "Appliances and plumbing fixtures" => match symbol_type {
            "sink" | "lavatory" | "faucet" | "toilet" | "bathtub" | "shower" => "IfcSanitaryTerminal",
            _ => "IfcElectricAppliance",
        },
        "Lighting and electrical" => "IfcLightFixture",
        _ => "IfcFurniture",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::settings;

    #[test]
    fn category_names_and_order() {
        assert_eq!(Category::ALL.len(), 9);
        assert_eq!(Category::Furniture.name(), "Furniture");
        assert_eq!(Category::AppliancesAndPlumbing.name(), "Appliances and plumbing fixtures");
        assert_eq!(Category::CabinetParts.name(), "Cabinet parts");
        assert_eq!(Category::LightingAndElectrical.name(), "Lighting and electrical");
        assert_eq!(Category::Materials.name(), "Materials");
        assert_eq!(Category::DoorsAndWindows.name(), "Doors and windows");
        assert_eq!(Category::Plants.name(), "Plants");
        assert_eq!(Category::Backdrops.name(), "Backdrops");
        assert_eq!(Category::User.name(), "User catalog");

        assert_eq!(Category::parse("Furniture"), Some(Category::Furniture));
        assert_eq!(Category::parse("User catalog"), Some(Category::User));
        assert_eq!(Category::parse("Unknown"), None);
    }

    #[test]
    fn folder_for_known_and_unknown_types() {
        assert_eq!(folder_for("Furniture", "chair"), "Chairs and stools");
        assert_eq!(folder_for("Furniture", "sofa"), "Sofas");
        assert_eq!(folder_for("Appliances and plumbing fixtures", "sink"), "Sinks and faucets");
        assert_eq!(folder_for("Appliances and plumbing fixtures", "toilet"), "Bath");
        assert_eq!(folder_for("Lighting and electrical", "light"), "Lights");
        assert_eq!(folder_for("Plants", "plant"), "Plants");
        assert_eq!(folder_for("Materials", "material"), "Images");
        assert_eq!(folder_for("Backdrops", "backdrop"), "Backdrops");
        assert_eq!(folder_for("Furniture", "unknown"), "Other");
    }

    #[test]
    fn layer_for_categories() {
        assert_eq!(layer_for("Furniture", "chair"), "I-FURN");
        assert_eq!(layer_for("Appliances and plumbing fixtures", "sink"), "P-FLOR-FIXT");
        assert_eq!(layer_for("Appliances and plumbing fixtures", "range"), "A-FLOR-APPL");
        assert_eq!(layer_for("Lighting and electrical", "light"), "E-LITE");
        assert_eq!(layer_for("Plants", "plant"), "L-PLNT");
        assert_eq!(layer_for("Materials", "material"), "I-FURN");
    }

    #[test]
    fn ifc_class_for_categories() {
        assert_eq!(ifc_class_for("Furniture", "chair"), "IfcFurniture");
        assert_eq!(ifc_class_for("Appliances and plumbing fixtures", "sink"), "IfcSanitaryTerminal");
        assert_eq!(ifc_class_for("Appliances and plumbing fixtures", "range"), "IfcElectricAppliance");
        assert_eq!(ifc_class_for("Lighting and electrical", "light"), "IfcLightFixture");
    }

    #[test]
    fn item_record_reads_normal_map() {
        let json = serde_json::json!({
            "id": "test-mat",
            "name": "Test Mat",
            "category": "Materials",
            "licence": "CC0-1.0",
            "source": "me",
            "folder": "Images",
            "file": "test-mat.png",
            "normalMap": "test-mat-normal.png",
            "catalog": "user"
        });
        let rec: ItemRecord = serde_json::from_value(json).unwrap();
        assert_eq!(rec.normal_map.as_deref(), Some("test-mat-normal.png"));
    }

    #[test]
    fn item_kind_serde_roundtrip() {
        let kinds = vec![
            ItemKind::Symbol,
            ItemKind::Material,
            ItemKind::Backdrop,
            ItemKind::Door,
            ItemKind::Window,
            ItemKind::Plant,
            ItemKind::LightFixture,
            ItemKind::Finish,
            ItemKind::Cabinet,
            ItemKind::Fixture,
            ItemKind::FrontStyle,
            ItemKind::Group,
            ItemKind::FaceAppliance,
            ItemKind::Molding,
            ItemKind::WallType,
        ];
        for kind in kinds {
            let json = serde_json::to_string(&kind).unwrap();
            let parsed: ItemKind = serde_json::from_str(&json).unwrap();
            assert_eq!(kind, parsed, "roundtrip failed for {json}");
        }
    }

    #[test]
    fn item_record_missing_fields_use_defaults() {
        let json = serde_json::json!({
            "id": "test",
            "name": "Test Item"
        });
        let rec: ItemRecord = serde_json::from_value(json).unwrap();
        assert_eq!(rec.id, "test");
        assert_eq!(rec.name, "Test Item");
        assert_eq!(rec.category, "");
        assert_eq!(rec.folder, "");
        assert_eq!(rec.kind, ItemKind::Symbol);
        assert!(rec.keywords.is_empty());
        assert!(!rec.read_only);
    }

    #[test]
    fn item_record_with_profile_serde() {
        let json = serde_json::json!({
            "id": "molding:base",
            "name": "Base molding",
            "category": "Cabinet parts",
            "folder": "Moldings",
            "kind": "molding",
            "symbol_type": "molding",
            "profile": [[0.0, 0.0], [0.015, 0.0], [0.015, 0.075]],
            "licence": "CC0-1.0",
            "source": "built-in",
            "catalog": "builtin"
        });
        let rec: ItemRecord = serde_json::from_value(json).unwrap();
        assert_eq!(rec.kind, ItemKind::Molding);
        assert_eq!(rec.profile.as_ref().unwrap().len(), 3);
        let out = serde_json::to_value(&rec).unwrap();
        assert_eq!(out["profile"].as_array().unwrap().len(), 3);
    }

    #[test]
    fn item_record_with_door_type_window_type_mark_serde() {
        let rec = ItemRecord {
            id: "door:hinged".into(),
            name: "Hinged door".into(),
            category: "Doors and windows".into(),
            folder: "Doors".into(),
            kind: ItemKind::Door,
            symbol_type: "door".into(),
            style: Some("hinged".into()),
            door_type: Some("swing".into()),
            window_type: None,
            mark: Some("D011101".into()),
            licence: "CC0-1.0".into(),
            source: "built in".into(),
            author: "CADCraft".into(),
            catalog: "builtin".into(),
            read_only: true,
            redistributable: true,
            ..Default::default()
        };
        let json = serde_json::to_value(&rec).unwrap();
        assert_eq!(json["doorType"], "swing");
        assert!(json.get("windowType").is_none());
        assert_eq!(json["mark"], "D011101");
        let back: ItemRecord = serde_json::from_value(json).unwrap();
        assert_eq!(back.door_type, Some("swing".into()));
        assert_eq!(back.window_type, None);
        assert_eq!(back.mark, Some("D011101".into()));
    }

    #[test]
    fn item_kind_device_and_hardware_round_trip() {
        for (kind, name) in [(ItemKind::Device, "device"), (ItemKind::Hardware, "hardware")] {
            let json = serde_json::to_value(kind).unwrap();
            assert_eq!(json, serde_json::json!(name));
            assert_eq!(serde_json::from_value::<ItemKind>(json).unwrap(), kind);
        }
        assert_eq!(folder_for("Lighting and electrical", "device"), "Outlets and switches");
        assert_eq!(folder_for("Cabinet parts", "knob"), "Knobs");
        assert_eq!(layer_for("Lighting and electrical", "device"), "E-POWR");
        assert_eq!(layer_for("Furniture", "mechanical"), "M-EQPM");
    }

    #[test]
    fn redistributable_licences_are_the_named_ones() {
        for l in ["CC0-1.0", "CC-BY-3.0", "CC-BY-3.0-US", "CC-BY-4.0", "LAL-1.3", "MIT", "Apache-2.0", "MIT OR Apache-2.0"] {
            assert!(redistributable(l), "{l}");
        }
        for l in ["", "CC0", "cc0-1.0", "CC-BY-NC-4.0", "GPL-3.0", "MIT OR Apache-2.0 "] {
            assert!(!redistributable(l), "{l}");
        }
    }

    #[test]
    fn records_without_settings_serialise_as_before() {
        let rec = ItemRecord { id: "t".into(), name: "T".into(), ..Default::default() };
        let out = serde_json::to_value(&rec).unwrap();
        for k in ["material", "device", "hardware", "light", "of"] {
            assert!(out.get(k).is_none(), "{k} should be skipped when None");
        }
        let mut with = rec.clone();
        with.device = Some(Default::default());
        with.light = Some(Default::default());
        let out = serde_json::to_value(&with).unwrap();
        assert_eq!(out["device"]["gangs"], 1);
        assert_eq!(out["light"]["kind"], "point");
        let back: ItemRecord = serde_json::from_value(out).unwrap();
        assert_eq!(back, with);
    }

    #[test]
    fn item_record_without_profile_skips_field() {
        let rec = ItemRecord { id: "test".into(), name: "Test".into(), ..Default::default() };
        let out = serde_json::to_value(&rec).unwrap();
        assert!(out.get("profile").is_none(), "profile should be skipped when None");
    }

    /// Every phase 30 symbol type has a folder and a layer of its own, whatever the category, and
    /// an unknown one falls back rather than being refused.
    #[test]
    fn phase_30_symbol_types_have_folders_and_layers() {
        for (symbol_type, folder) in [
            ("device", "Outlets and switches"),
            ("mechanical", "Mechanical"),
            ("knob", "Knobs"),
            ("hinge", "Hinges"),
            ("latch", "Latches"),
            ("door-hardware", "Door hardware"),
        ] {
            assert_eq!(folder_for("Lighting and electrical", symbol_type), folder, "{symbol_type}");
            assert_eq!(folder_for("Furniture", symbol_type), folder, "{symbol_type} in any category");
        }
        assert_eq!(layer_for("Lighting and electrical", "device"), "E-POWR");
        assert_eq!(layer_for("Furniture", "mechanical"), "M-EQPM");
        assert_eq!(layer_for("Appliances and plumbing fixtures", "device"), "E-POWR");
        assert_eq!(layer_for("Appliances and plumbing fixtures", "mechanical"), "M-EQPM");
        assert_eq!(folder_for("Cabinet parts", "spaceship"), "Other");
        assert_eq!(layer_for("Cabinet parts", "spaceship"), "I-FURN");
    }

    /// A record carrying all four phase 30 blocks and its `of` survives a JSON round trip, spelled
    /// in camelCase, with every block still inside the ranges the spec states.
    #[test]
    fn item_record_settings_and_of_round_trip() {
        let rec = ItemRecord {
            id: "user:my-outlet".into(),
            name: "My outlet".into(),
            category: Category::LightingAndElectrical.name().into(),
            kind: ItemKind::Device,
            symbol_type: "device".into(),
            device: Some(settings::DeviceSettings {
                style: "decorator".into(),
                gangs: 3,
                ports: vec!["data".into(), "usb".into()],
                ..Default::default()
            }),
            hardware: Some(settings::HardwareSettings { finish: "brass".into(), size: Some([0.1, 0.02, 0.02]), ..Default::default() }),
            light: Some(settings::LightSettings {
                kind: "spot".into(),
                lumens: 900.0,
                kelvin: 3000.0,
                cone: Some(45.0),
                falloff: None,
                ies: Some("spot.ies".into()),
                ..Default::default()
            }),
            of: Some("device:duplex".into()),
            licence: "MIT".into(),
            redistributable: redistributable("MIT"),
            ..Default::default()
        };
        let json = serde_json::to_value(&rec).unwrap();
        assert_eq!(json["kind"], serde_json::json!("device"));
        assert_eq!(json["device"]["style"], serde_json::json!("decorator"));
        assert_eq!(json["device"]["gangs"], serde_json::json!(3));
        assert_eq!(json["device"]["ports"], serde_json::json!(["data", "usb"]));
        assert_eq!(json["hardware"]["finish"], serde_json::json!("brass"));
        assert_eq!(json["hardware"]["size"], serde_json::json!([0.1, 0.02, 0.02]));
        assert_eq!(json["light"]["cone"], serde_json::json!(45.0));
        assert!(json["light"].get("falloff").is_none(), "an absent falloff is skipped");
        assert_eq!(json["of"], serde_json::json!("device:duplex"));
        assert_eq!(json["redistributable"], serde_json::json!(true));
        let back: ItemRecord = serde_json::from_value(json).unwrap();
        assert_eq!(back, rec);
        assert!(rec.device.as_ref().is_some_and(|d| d.validate().is_ok()));
        assert!(rec.hardware.as_ref().is_some_and(|h| h.validate().is_ok()));
        assert!(rec.light.as_ref().is_some_and(|l| l.validate().is_ok()));
    }

    /// The record helpers read the symbol type before the category: a device or a mechanical item
    /// is filed under its own layer whatever the category, while an empty or a compound symbol type
    /// falls back rather than being repaired here (splitting a compound type is `default_folder`'s
    /// job in the engine).
    #[test]
    fn folder_and_layer_read_the_symbol_type_first() {
        assert_eq!(layer_for("Materials", "device"), "E-POWR");
        assert_eq!(layer_for("Backdrops", "mechanical"), "M-EQPM");
        assert_eq!(layer_for("Plants", "knob"), "L-PLNT");
        assert_eq!(layer_for("Furniture", ""), "I-FURN");
        assert_eq!(folder_for("Lighting and electrical", ""), "Other");
        assert_eq!(folder_for("Lighting and electrical", "door-hardware"), "Door hardware");
        assert_eq!(layer_for("Materials", "door-hardware"), "I-FURN", "only device and mechanical have a layer of their own");
        assert_eq!(folder_for("Furniture", "knob/hinge"), "Other", "this function does not split a compound symbol type");
    }

    /// `of` survives a round trip and is skipped when a record has none, and `redistributable`
    /// follows the licence exactly: a record whose licence does not ship with the app is marked as
    /// such, and the exact strings are the only ones that count.
    #[test]
    fn of_round_trips_and_redistributable_follows_the_licence() {
        let rec = ItemRecord {
            id: "user:my-hinge".into(),
            name: "My hinge".into(),
            kind: ItemKind::Hardware,
            of: Some("hardware:hinge-euro".into()),
            licence: "GPL-3.0".into(),
            ..Default::default()
        };
        let json = serde_json::to_value(&rec).unwrap_or_default();
        assert_eq!(json["of"], serde_json::json!("hardware:hinge-euro"));
        assert_eq!(json["redistributable"], serde_json::json!(false), "a licence outside the list never ships");
        assert_eq!(json["kind"], serde_json::json!("hardware"));

        let mut mit = rec.clone();
        mit.licence = "MIT OR Apache-2.0".into();
        mit.redistributable = redistributable(&mit.licence);
        let json = serde_json::to_value(&mit).unwrap_or_default();
        assert_eq!(json["redistributable"], serde_json::json!(true));
        let back: ItemRecord = serde_json::from_value(json).unwrap_or_default();
        assert_eq!(back.of.as_deref(), Some("hardware:hinge-euro"));
        assert_eq!(back.licence, "MIT OR Apache-2.0");
        assert!(back.redistributable);

        // A record that copies no kind skips `of`, and the defaults carry no settings block.
        let plain = ItemRecord { id: "x:y".into(), name: "Y".into(), ..Default::default() };
        let json = serde_json::to_value(&plain).unwrap_or_default();
        for k in ["of", "material", "device", "hardware", "light"] {
            assert!(json.get(k).is_none(), "{k} should be skipped when None");
        }
        let back: ItemRecord = serde_json::from_value(json).unwrap_or_default();
        assert_eq!(back, plain);
    }

    /// Every phase 30 block stays out of a record's JSON until it is set, and each block reads as
    /// the default the spec names: a device of one `toggle` gang with no ports, a hardware item of
    /// `satin-nickel` with no size of its own and a `point` light of 800 lm at 2700 K.
    #[test]
    fn phase_30_blocks_stay_absent_until_set() {
        let rec = ItemRecord {
            id: "user:x".into(),
            name: "X".into(),
            licence: "CC0-1.0".into(),
            redistributable: redistributable("CC0-1.0"),
            ..Default::default()
        };
        let json = serde_json::to_value(&rec).unwrap_or_default();
        for k in ["material", "device", "hardware", "light", "of"] {
            assert!(json.get(k).is_none(), "{k} should be skipped when None");
        }
        assert!(rec.redistributable, "CC0-1.0 ships with the app");
        assert_eq!(
            settings::DeviceSettings::default(),
            settings::DeviceSettings { style: "toggle".into(), gangs: 1, ports: Vec::new(), ..Default::default() }
        );
        assert_eq!(settings::HardwareSettings::default().finish, "satin-nickel");
        assert_eq!(settings::HardwareSettings::default().size, None);
        assert_eq!(
            settings::LightSettings::default(),
            settings::LightSettings { kind: "point".into(), lumens: 800.0, kelvin: 2700.0, ..Default::default() }
        );

        let mut set = rec.clone();
        set.device = Some(settings::DeviceSettings::default());
        set.hardware = Some(settings::HardwareSettings::default());
        set.light = Some(settings::LightSettings::default());
        let json = serde_json::to_value(&set).unwrap_or_default();
        assert!(json.get("device").is_some() && json.get("hardware").is_some() && json.get("light").is_some(), "{json}");
        assert_eq!(json["device"]["gangs"], serde_json::json!(1));
        assert_eq!(json["light"]["lumens"], serde_json::json!(800.0));
        assert_eq!(json["hardware"]["finish"], serde_json::json!("satin-nickel"));
        let back: ItemRecord = serde_json::from_value(json).unwrap_or_default();
        assert_eq!(back, set);
    }

    /// Every `ItemKind` spells its JSON name in camelCase and reads back from exactly that name:
    /// the phase 30 kinds are `device` and `hardware`, and no other spelling is accepted.
    #[test]
    fn item_kind_names_are_spelled_camel_case_and_round_trip() {
        let names: [(ItemKind, &str); 17] = [
            (ItemKind::Symbol, "symbol"),
            (ItemKind::Material, "material"),
            (ItemKind::Backdrop, "backdrop"),
            (ItemKind::Door, "door"),
            (ItemKind::Window, "window"),
            (ItemKind::Plant, "plant"),
            (ItemKind::LightFixture, "lightFixture"),
            (ItemKind::Finish, "finish"),
            (ItemKind::Cabinet, "cabinet"),
            (ItemKind::Fixture, "fixture"),
            (ItemKind::FrontStyle, "frontStyle"),
            (ItemKind::Group, "group"),
            (ItemKind::FaceAppliance, "faceAppliance"),
            (ItemKind::Molding, "molding"),
            (ItemKind::Device, "device"),
            (ItemKind::Hardware, "hardware"),
            (ItemKind::WallType, "wallType"),
        ];
        for (kind, name) in names {
            assert_eq!(serde_json::to_value(kind).unwrap_or_default(), serde_json::json!(name), "{name}");
            assert!(serde_json::from_value::<ItemKind>(serde_json::json!(name)).is_ok_and(|got| got == kind), "{name}");
            // The name matches exactly: another case or a suffix is refused, never repaired.
            assert!(serde_json::from_value::<ItemKind>(serde_json::json!(name.to_ascii_uppercase())).is_err(), "{name}");
            assert!(serde_json::from_value::<ItemKind>(serde_json::json!(format!("{name}-x"))).is_err(), "{name}");
        }
    }

    /// A record carrying all three phase 30 blocks survives a round trip through a JSON *string*
    /// (the form a catalog file or a user item file holds), with every field spelled in camelCase
    /// and every block inside the ranges the spec states.
    #[test]
    fn a_record_with_settings_blocks_round_trips_through_a_string() {
        let rec = ItemRecord {
            id: "user:my-light".into(),
            name: "My light".into(),
            category: Category::LightingAndElectrical.name().into(),
            kind: ItemKind::LightFixture,
            symbol_type: "light".into(),
            placement: Some("ceiling".into()),
            hardware: Some(settings::HardwareSettings { finish: "bronze".into(), size: Some([0.2, 0.05, 0.3]), ..Default::default() }),
            light: Some(settings::LightSettings {
                kind: "spot".into(),
                lumens: 200_000.0,
                kelvin: 20_000.0,
                cone: Some(180.0),
                falloff: Some(1.0),
                ies: None,
                ..Default::default()
            }),
            device: Some(settings::DeviceSettings { gangs: 4, ..Default::default() }),
            of: Some("lightfixture:Pendant".into()),
            licence: "CC0-1.0".into(),
            redistributable: redistributable("CC0-1.0"),
            ..Default::default()
        };
        let text = serde_json::to_string(&rec).unwrap_or_default();
        assert!(text.contains("\"hardware\"") && text.contains("\"light\"") && text.contains("\"device\"") && text.contains("\"of\""), "{text}");
        let back: ItemRecord = serde_json::from_str(&text).unwrap_or_default();
        assert_eq!(back, rec, "the record round trips through a string");
        let json = serde_json::to_value(&back).unwrap_or_default();
        assert_eq!(json["light"]["lumens"], serde_json::json!(200_000.0));
        assert_eq!(json["hardware"]["finish"], serde_json::json!("bronze"));
        assert_eq!(json["device"]["style"], serde_json::json!("toggle"));
        assert!(back.light.as_ref().is_some_and(|l| l.validate().is_ok()));
        assert!(back.hardware.as_ref().is_some_and(|h| h.validate().is_ok()));
        assert!(back.device.as_ref().is_some_and(|d| d.validate().is_ok()));
    }

    /// A record with every field set is spelled in camelCase throughout, carries the phase 30
    /// blocks, and survives a JSON round trip unchanged.
    #[test]
    fn a_full_record_serialises_every_field_in_camel_case() {
        let rec = ItemRecord {
            id: "user:x".into(),
            name: "X".into(),
            category: Category::LightingAndElectrical.name().into(),
            folder: "Outlets and switches".into(),
            kind: ItemKind::Device,
            symbol_type: "device".into(),
            placement: Some("wall".into()),
            size: Some([0.1, 0.02, 0.12]),
            keywords: vec!["outlet".into()],
            tags: vec!["Favorites".into()],
            style: Some("decorator".into()),
            door_type: None,
            window_type: None,
            mark: Some("D01".into()),
            source: "me".into(),
            licence: "MIT".into(),
            author: "A. Maker".into(),
            attribution: "attribution".into(),
            catalog: "user".into(),
            read_only: false,
            normal_map: Some("x-normal.png".into()),
            maps: Default::default(),
            file: Some("x.glb".into()),
            elevation: Some(1.2),
            cutout: Some([0.1, 0.2]),
            notes: "n".into(),
            profile: Some(vec![[0.0, 0.0], [0.02, 0.0], [0.02, 0.05], [0.0, 0.07]]),
            material: None,
            device: Some(settings::DeviceSettings::default()),
            hardware: Some(settings::HardwareSettings::default()),
            light: Some(settings::LightSettings::default()),
            wall_types: vec![cadcraft_doc::arch::glass_wall_type()],
            of: Some("device:duplex".into()),
            redistributable: redistributable("MIT"),
        };
        let json = serde_json::to_value(&rec).unwrap_or_default();
        for key in [
            "id",
            "name",
            "category",
            "folder",
            "kind",
            "symbolType",
            "placement",
            "size",
            "keywords",
            "tags",
            "style",
            "mark",
            "source",
            "licence",
            "author",
            "attribution",
            "catalog",
            "readOnly",
            "normalMap",
            "file",
            "elevation",
            "cutout",
            "notes",
            "profile",
            "device",
            "hardware",
            "light",
            "wallTypes",
            "of",
            "redistributable",
        ] {
            assert!(json.get(key).is_some(), "{key} is missing: {json}");
        }
        for key in ["symbol_type", "read_only", "normal_map", "door_type", "window_type", "wall_types"] {
            assert!(json.get(key).is_none(), "{key} is snake_case: {json}");
        }
        let back: ItemRecord = serde_json::from_value(json).unwrap_or_default();
        assert_eq!(back, rec, "the record round trips unchanged");
        assert!(back.device.as_ref().is_some_and(|d| d.validate().is_ok()));
        assert!(back.hardware.as_ref().is_some_and(|h| h.validate().is_ok()));
        assert!(back.light.as_ref().is_some_and(|l| l.validate().is_ok()));
    }
}
