//! The built-in material items.

use cadcraft_arch::library::{ItemKind, ItemRecord};
use cadcraft_arch::material_library;

/// The built-in material records.
pub fn items() -> Vec<ItemRecord> {
    material_library::builtin()
        .into_iter()
        .map(|(id, spec)| {
            let id_for_name = id.clone();
            let rest = id_for_name.strip_prefix("material:").unwrap_or(&id_for_name);
            let class = rest.split('-').next().unwrap_or("other").to_string();
            let name = rest.split('-').skip(1).collect::<Vec<_>>().join("-");
            let folder =
                class.chars().next().map(|c| c.to_uppercase().chain(class[1..].chars()).collect::<String>()).unwrap_or_else(|| class.clone());
            let mut item = ItemRecord {
                id,
                name: name.replace('-', " "),
                category: "Materials".to_string(),
                folder,
                kind: ItemKind::Material,
                symbol_type: "material".to_string(),
                keywords: vec![class.clone(), name.clone()],
                source: "built in".to_string(),
                licence: "CC0-1.0".to_string(),
                author: "CADCraft".to_string(),
                catalog: "builtin".to_string(),
                read_only: true,
                redistributable: cadcraft_arch::library::redistributable("CC0-1.0"),
                material: Some(spec),
                ..Default::default()
            };
            item
        })
        .collect()
}
