//! The built-in material items.

use cadcraft_arch::library::{ItemKind, ItemRecord};
use cadcraft_arch::material_library;

/// The built-in material records.
pub fn items() -> Vec<ItemRecord> {
    material_library::builtin()
        .into_iter()
        .map(|(id, spec)| {
            let rest = id.strip_prefix("material:").unwrap_or(&id);
            let class = rest.split('-').next().unwrap_or("other");
            let name = rest.split('-').nth(1).unwrap_or("");
            let folder = class.chars().next().map(|c| c.to_uppercase().to_string()).unwrap_or_default() + &class[1..];
            ItemRecord {
                id,
                kind: ItemKind::Material,
                category: "Materials".to_string(),
                folder,
                symbol_type: "material".to_string(),
                keywords: vec![class.to_string(), name.to_string()],
                material: Some(spec),
                ..Default::default()
            }
        })
        .collect()
}
