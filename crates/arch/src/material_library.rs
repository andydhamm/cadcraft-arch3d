//! Built-in parametric materials for the library.

use cadcraft_doc::arch::{MaterialSpec, TileLayout, TilePattern, TileShape};

fn material_spec(
    class: &str,
    name: &str,
    colour: [u8; 3],
    pattern: Option<TilePattern>,
    roughness: f64,
    metalness: f64,
    transparency: f64,
) -> MaterialSpec {
    MaterialSpec {
        name: name.to_string(),
        class: class.to_string(),
        colour,
        texture: None,
        size: [1.0, 1.0],
        roughness,
        metalness,
        transparency,
        pattern,
        ..Default::default()
    }
}

fn tile_pattern(shape: TileShape, layout: TileLayout, tile: [f64; 2], colours: Vec<[u8; 3]>, grout_width: f64, grout_colour: [u8; 3]) -> TilePattern {
    TilePattern { shape, layout, tile, colours, grout_width, grout_colour }
}

/// The built-in parametric materials, in id order.
pub fn builtin() -> Vec<(String, MaterialSpec)> {
    let mut specs = Vec::new();

    let mut add = |id: &str, spec: MaterialSpec| specs.push((id.to_string(), spec));

    // Tile x4
    add(
        "material:tile-white-square",
        material_spec(
            "tile",
            "White square tile",
            [255, 255, 255],
            Some(tile_pattern(TileShape::Square, TileLayout::Grid, [0.3, 0.3], vec![[255, 255, 255]], 0.005, [245, 245, 245])),
            0.8,
            0.0,
            0.0,
        ),
    );
    add(
        "material:tile-checker",
        material_spec(
            "tile",
            "Checker tile",
            [255, 255, 255],
            Some(tile_pattern(TileShape::Square, TileLayout::Grid, [0.6, 0.6], vec![[255, 255, 255], [220, 220, 220]], 0.0, [220, 220, 220])),
            0.8,
            0.0,
            0.0,
        ),
    );
    add(
        "material:tile-hex-grey",
        material_spec(
            "tile",
            "Hex grey tile",
            [153, 153, 153],
            Some(tile_pattern(TileShape::Hexagon, TileLayout::Grid, [0.45, 0.45], vec![[153, 153, 153]], 0.005, [235, 235, 235])),
            0.8,
            0.0,
            0.0,
        ),
    );
    add(
        "material:tile-subway",
        material_spec(
            "tile",
            "Subway tile",
            [255, 255, 255],
            Some(tile_pattern(TileShape::Rectangle, TileLayout::Grid, [0.15, 0.6], vec![[255, 255, 255]], 0.008, [240, 240, 240])),
            0.8,
            0.0,
            0.0,
        ),
    );

    // Stone x3
    add(
        "material:stone-granite",
        material_spec(
            "stone",
            "Granite",
            [128, 128, 128],
            Some(tile_pattern(TileShape::Rectangle, TileLayout::Grid, [1.0, 1.0], vec![[128, 128, 128]], 0.01, [205, 205, 205])),
            0.8,
            0.0,
            0.0,
        ),
    );
    add(
        "material:stone-slate",
        material_spec(
            "stone",
            "Slate",
            [102, 102, 115],
            Some(tile_pattern(TileShape::Rectangle, TileLayout::Grid, [1.0, 1.0], vec![[102, 102, 115]], 0.01, [195, 195, 200])),
            0.8,
            0.0,
            0.0,
        ),
    );
    add(
        "material:stone-travertine",
        material_spec(
            "stone",
            "Travertine",
            [217, 204, 179],
            Some(tile_pattern(TileShape::Rectangle, TileLayout::Grid, [1.2, 1.2], vec![[217, 204, 179]], 0.01, [232, 222, 208])),
            0.8,
            0.0,
            0.0,
        ),
    );

    // Wood x3
    add(
        "material:wood-oak",
        material_spec(
            "wood",
            "Oak boards",
            [179, 140, 102],
            Some(tile_pattern(TileShape::Plank, TileLayout::Grid, [0.18, 2.4], vec![[179, 140, 102]], 0.005, [120, 92, 70])),
            0.7,
            0.0,
            0.0,
        ),
    );
    add(
        "material:wood-walnut",
        material_spec(
            "wood",
            "Walnut",
            [102, 77, 51],
            Some(tile_pattern(TileShape::Plank, TileLayout::Grid, [0.18, 2.4], vec![[102, 77, 51]], 0.005, [78, 57, 42])),
            0.7,
            0.0,
            0.0,
        ),
    );
    add(
        "material:wood-maple",
        material_spec(
            "wood",
            "Maple",
            [217, 191, 153],
            Some(tile_pattern(TileShape::Plank, TileLayout::Grid, [0.18, 2.4], vec![[217, 191, 153]], 0.005, [175, 143, 112])),
            0.7,
            0.0,
            0.0,
        ),
    );

    // Laminate x2
    add(
        "material:laminate-grey-light",
        material_spec(
            "laminate",
            "Grey light laminate",
            [191, 191, 191],
            Some(tile_pattern(TileShape::Plank, TileLayout::Grid, [0.2, 2.2], vec![[191, 191, 191]], 0.004, [210, 210, 210])),
            0.8,
            0.0,
            0.0,
        ),
    );
    add(
        "material:laminate-grey-dark",
        material_spec(
            "laminate",
            "Grey dark laminate",
            [128, 128, 128],
            Some(tile_pattern(TileShape::Plank, TileLayout::Grid, [0.2, 2.2], vec![[128, 128, 128]], 0.004, [175, 175, 175])),
            0.8,
            0.0,
            0.0,
        ),
    );

    // Siding x3
    add(
        "material:siding-white",
        material_spec(
            "siding",
            "White siding",
            [255, 255, 255],
            Some(tile_pattern(TileShape::Plank, TileLayout::Grid, [0.22, 2.4], vec![[255, 255, 255]], 0.006, [242, 242, 242])),
            0.8,
            0.0,
            0.0,
        ),
    );
    add(
        "material:siding-grey",
        material_spec(
            "siding",
            "Grey siding",
            [153, 153, 153],
            Some(tile_pattern(TileShape::Plank, TileLayout::Grid, [0.22, 2.4], vec![[153, 153, 153]], 0.006, [202, 202, 202])),
            0.8,
            0.0,
            0.0,
        ),
    );
    add(
        "material:siding-blue",
        material_spec(
            "siding",
            "Blue siding",
            [102, 128, 179],
            Some(tile_pattern(TileShape::Plank, TileLayout::Grid, [0.22, 2.4], vec![[102, 128, 179]], 0.006, [158, 170, 206])),
            0.8,
            0.0,
            0.0,
        ),
    );

    // Carpet x3
    add("material:carpet-beige", material_spec("carpet", "Beige carpet", [217, 204, 179], None, 1.0, 0.0, 0.0));
    add("material:carpet-grey", material_spec("carpet", "Grey carpet", [128, 128, 128], None, 1.0, 0.0, 0.0));
    add("material:carpet-navy", material_spec("carpet", "Navy carpet", [26, 38, 77], None, 1.0, 0.0, 0.0));

    // Concrete x3
    add("material:concrete-light", material_spec("concrete", "Light concrete", [191, 191, 191], None, 0.8, 0.0, 0.0));
    add("material:concrete-medium", material_spec("concrete", "Medium concrete", [153, 153, 153], None, 0.8, 0.0, 0.0));
    add("material:concrete-polished", material_spec("concrete", "Polished concrete", [166, 166, 166], None, 0.3, 0.0, 0.0));

    // Cement and gravel, the other floors of a garage
    add("material:cement-smooth", material_spec("concrete", "Smooth cement", [176, 174, 168], None, 0.55, 0.0, 0.0));
    let stones = vec![[138, 131, 121], [112, 107, 100], [158, 150, 138], [126, 121, 115]];
    add(
        "material:gravel-grey",
        material_spec(
            "stone",
            "Grey gravel",
            [133, 127, 118],
            Some(tile_pattern(TileShape::Hexagon, TileLayout::Grid, [0.04, 0.04], stones, 0.004, [84, 80, 74])),
            1.0,
            0.0,
            0.0,
        ),
    );

    // Brick x2
    add(
        "material:brick-red",
        material_spec(
            "brick",
            "Red brick",
            [179, 77, 51],
            Some(tile_pattern(TileShape::Rectangle, TileLayout::Brick, [0.19, 0.09], vec![[179, 77, 51]], 0.01, [230, 230, 230])),
            0.8,
            0.0,
            0.0,
        ),
    );
    add(
        "material:brick-red-dark",
        material_spec(
            "brick",
            "Dark red brick",
            [128, 51, 38],
            Some(tile_pattern(TileShape::Rectangle, TileLayout::Brick, [0.19, 0.09], vec![[128, 51, 38]], 0.01, [230, 230, 230])),
            0.8,
            0.0,
            0.0,
        ),
    );

    // Glass x2
    add("material:glass-clear", material_spec("glass", "Clear glass", [200, 200, 200], None, 0.05, 0.0, 0.8));
    add("material:glass-frosted", material_spec("glass", "Frosted glass", [210, 210, 210], None, 0.6, 0.0, 0.5));

    // Metal x3
    add("material:metal-stainless", material_spec("metal", "Stainless steel", [204, 204, 204], None, 0.3, 1.0, 0.0));
    add("material:metal-brass", material_spec("metal", "Brass", [217, 179, 77], None, 0.3, 1.0, 0.0));
    add("material:metal-black", material_spec("metal", "Black metal", [26, 26, 26], None, 0.3, 1.0, 0.0));

    specs.sort_by(|(a, _), (b, _)| a.cmp(b));
    specs
}

/// For a class word that is not a built-in finish name, the preferred default id of that class.
pub fn class_default(word: &str) -> Option<String> {
    let class = word.to_ascii_lowercase();
    let preferred = match class.as_str() {
        "glass" => Some("material:glass-clear"),
        "stone" => Some("material:stone-granite"),
        "metal" => Some("material:metal-stainless"),
        "laminate" => Some("material:laminate-grey-light"),
        _ => None,
    };
    if preferred.is_some() {
        return preferred.map(str::to_string);
    }
    let prefix = format!("material:{class}-");
    builtin().into_iter().find(|(id, _)| id.starts_with(&prefix)).map(|(id, _)| id)
}

/// A class for a sample image material from its keywords.
pub fn class_of_keywords(words: &[String]) -> &'static str {
    for w in words {
        let l = w.to_ascii_lowercase();
        if matches!(l.as_str(), "wood" | "oak" | "walnut" | "maple") {
            return "wood";
        }
        if matches!(l.as_str(), "marble" | "stone" | "granite" | "slate" | "travertine") {
            return "stone";
        }
        if matches!(l.as_str(), "fabric" | "cloth" | "textile") {
            return "fabric";
        }
    }
    "other"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builtin_materials_cover_every_class_with_counts() {
        let specs = builtin();
        let mut counts = std::collections::HashMap::new();
        for (id, _) in &specs {
            let class = id.strip_prefix("material:").unwrap().split('-').next().unwrap();
            *counts.entry(class).or_insert(0) += 1;
        }
        assert_eq!(counts.get("tile"), Some(&4));
        assert_eq!(counts.get("stone"), Some(&3));
        assert_eq!(counts.get("wood"), Some(&3));
        assert_eq!(counts.get("laminate"), Some(&2));
        assert_eq!(counts.get("siding"), Some(&3));
        assert_eq!(counts.get("carpet"), Some(&3));
        assert_eq!(counts.get("concrete"), Some(&3));
        assert_eq!(counts.get("brick"), Some(&2));
        assert_eq!(counts.get("glass"), Some(&2));
        assert_eq!(counts.get("metal"), Some(&3));
    }

    #[test]
    fn every_builtin_material_validates() {
        for (id, spec) in builtin() {
            assert!(spec.validate().is_ok(), "material {} failed validation", id);
        }
    }

    #[test]
    fn class_default_resolves_glass_stone_metal() {
        assert_eq!(class_default("glass"), Some("material:glass-clear".to_string()));
        assert_eq!(class_default("stone"), Some("material:stone-granite".to_string()));
        assert_eq!(class_default("metal"), Some("material:metal-stainless".to_string()));
        assert_eq!(class_default("laminate"), Some("material:laminate-grey-light".to_string()));
    }

    #[test]
    fn class_default_unknown_class_returns_none() {
        assert_eq!(class_default("fabric"), None);
        assert_eq!(class_default("unknown"), None);
        assert_eq!(class_default(""), None);
    }

    #[test]
    fn class_default_is_case_insensitive() {
        assert_eq!(class_default("Glass"), Some("material:glass-clear".to_string()));
        assert_eq!(class_default("STONE"), Some("material:stone-granite".to_string()));
        assert_eq!(class_default("Metal"), Some("material:metal-stainless".to_string()));
        assert_eq!(class_default("LAMINATE"), Some("material:laminate-grey-light".to_string()));
    }

    #[test]
    fn class_of_keywords_empty_returns_other() {
        assert_eq!(class_of_keywords(&[]), "other");
    }

    #[test]
    fn class_of_keywords_unknown_returns_other() {
        assert_eq!(class_of_keywords(&["random".to_string()]), "other");
        assert_eq!(class_of_keywords(&["foo".to_string(), "bar".to_string()]), "other");
    }

    #[test]
    fn builtin_ids_are_sorted_and_unique() {
        let specs = builtin();
        let ids: Vec<&str> = specs.iter().map(|(id, _)| id.as_str()).collect();
        for i in 1..ids.len() {
            assert!(ids[i - 1] < ids[i], "IDs not sorted at {}: {} >= {}", i, ids[i - 1], ids[i]);
        }
        let mut seen = std::collections::HashSet::new();
        for id in &ids {
            assert!(seen.insert(*id), "Duplicate ID: {}", id);
        }
    }

    #[test]
    fn builtin_ids_all_start_with_material_prefix() {
        for (id, _) in builtin() {
            assert!(id.starts_with("material:"), "ID {} does not start with material:", id);
        }
    }
}
