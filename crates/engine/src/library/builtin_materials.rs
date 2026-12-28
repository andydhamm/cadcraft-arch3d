//! The built-in material items.

use cadcraft_arch::library::{ItemKind, ItemRecord};
use cadcraft_arch::material_library;
use cadcraft_doc::arch::MaterialMaps;

/// The scanned gravel: its colour, normal map and roughness, by the names its record has for them.
const GRAVEL: [(&str, &[u8]); 3] = [
    ("gravel-grey.jpg", include_bytes!("../../../../assets/materials/gravel-grey.jpg")),
    ("gravel-grey-normal.jpg", include_bytes!("../../../../assets/materials/gravel-grey-normal.jpg")),
    ("gravel-grey-roughness.jpg", include_bytes!("../../../../assets/materials/gravel-grey-roughness.jpg")),
];

/// The picture `name` of a built-in material.
pub fn picture(name: &str) -> Option<&'static [u8]> {
    GRAVEL.iter().find(|(n, _)| *n == name).map(|(_, bytes)| *bytes)
}

/// Gives the record of the gravel its pictures and says whose they are.
fn scanned(item: &mut ItemRecord) {
    let name = |k: usize| Some(GRAVEL[k].0.to_string());
    item.file = name(0);
    item.maps = MaterialMaps { normal_map: name(1), roughness_map: name(2), ..Default::default() };
    let by = "Gravel Floor 02 by Dimitrios Savva and Jenelle van Heerden, https://polyhaven.com/a/gravel_floor_02 (Poly Haven)";
    item.attribution = format!("{by}, CC0-1.0; scaled down, colour evened out");
}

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
                name: spec.name.clone(),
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
            if item.id == "material:gravel-grey" {
                scanned(&mut item);
            }
            item
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builtin_material_items_have_correct_properties() {
        let items = items();
        assert!(!items.is_empty());
        for item in &items {
            assert_eq!(item.kind, ItemKind::Material);
            assert_eq!(item.category, "Materials");
            assert!(!item.folder.is_empty());
            assert_eq!(item.symbol_type, "material");
            assert!(item.material.is_some());
            assert_eq!(item.keywords.len(), 2);
        }
    }
}
