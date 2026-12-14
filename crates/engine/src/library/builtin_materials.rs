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
                kind: ItemKind::Material,
                category: "Materials".to_string(),
                folder,
                symbol_type: "material".to_string(),
                keywords: vec![class.clone(), name.clone()],
                material: Some(spec),
                ..Default::default()
            };
            item.name = name.replace('-', " ");
            item
        })
        .collect()
}
