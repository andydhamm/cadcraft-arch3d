//! Built-in parametric materials for the library.

use cadcraft_doc::arch::{MaterialSpec, TilePattern};

/// The built-in parametric materials, in id order.
pub fn builtin() -> Vec<(String, MaterialSpec)> {
    let mut specs = Vec::new();

    // Tile x4
    specs.push((
        "material:tile-white-square".to_string(),
        MaterialSpec {
            colour: [1.0, 1.0, 1.0, 1.0],
            pattern: Some(TilePattern { layout: "square".to_string(), ..Default::default() }),
            ..Default::default()
        },
    ));
    specs.push((
        "material:tile-checker".to_string(),
        MaterialSpec {
            colour: [1.0, 1.0, 1.0, 1.0],
            pattern: Some(TilePattern { layout: "checker".to_string(), ..Default::default() }),
            ..Default::default()
        },
    ));
    specs.push((
        "material:tile-hex-grey".to_string(),
        MaterialSpec {
            colour: [0.6, 0.6, 0.6, 1.0],
            pattern: Some(TilePattern { layout: "hex".to_string(), ..Default::default() }),
            ..Default::default()
        },
    ));
    specs.push((
        "material:tile-subway".to_string(),
        MaterialSpec {
            colour: [1.0, 1.0, 1.0, 1.0],
            pattern: Some(TilePattern { layout: "subway".to_string(), ..Default::default() }),
            ..Default::default()
        },
    ));

    // Stone x3
    specs.push((
        "material:stone-granite".to_string(),
        MaterialSpec {
            colour: [0.5, 0.5, 0.5, 1.0],
            pattern: Some(TilePattern { layout: "large-format".to_string(), ..Default::default() }),
            ..Default::default()
        },
    ));
    specs.push((
        "material:stone-slate".to_string(),
        MaterialSpec {
            colour: [0.4, 0.4, 0.45, 1.0],
            pattern: Some(TilePattern { layout: "large-format".to_string(), ..Default::default() }),
            ..Default::default()
        },
    ));
    specs.push((
        "material:stone-travertine".to_string(),
        MaterialSpec {
            colour: [0.85, 0.8, 0.7, 1.0],
            pattern: Some(TilePattern { layout: "large-format".to_string(), ..Default::default() }),
            ..Default::default()
        },
    ));

    // Wood x3
    specs.push((
        "material:wood-oak".to_string(),
        MaterialSpec {
            colour: [0.7, 0.55, 0.4, 1.0],
            pattern: Some(TilePattern { layout: "plank".to_string(), ..Default::default() }),
            ..Default::default()
        },
    ));
    specs.push((
        "material:wood-walnut".to_string(),
        MaterialSpec {
            colour: [0.4, 0.3, 0.2, 1.0],
            pattern: Some(TilePattern { layout: "plank".to_string(), ..Default::default() }),
            ..Default::default()
        },
    ));
    specs.push((
        "material:wood-maple".to_string(),
        MaterialSpec {
            colour: [0.85, 0.75, 0.6, 1.0],
            pattern: Some(TilePattern { layout: "plank".to_string(), ..Default::default() }),
            ..Default::default()
        },
    ));

    // Laminate x2
    specs.push((
        "material:laminate-grey-light".to_string(),
        MaterialSpec {
            colour: [0.75, 0.75, 0.75, 1.0],
            pattern: Some(TilePattern { layout: "plank".to_string(), ..Default::default() }),
            ..Default::default()
        },
    ));
    specs.push((
        "material:laminate-grey-dark".to_string(),
        MaterialSpec {
            colour: [0.5, 0.5, 0.5, 1.0],
            pattern: Some(TilePattern { layout: "plank".to_string(), ..Default::default() }),
            ..Default::default()
        },
    ));

    // Siding x3
    specs.push((
        "material:siding-white".to_string(),
        MaterialSpec {
            colour: [1.0, 1.0, 1.0, 1.0],
            pattern: Some(TilePattern { layout: "wide-plank".to_string(), ..Default::default() }),
            ..Default::default()
        },
    ));
    specs.push((
        "material:siding-grey".to_string(),
        MaterialSpec {
            colour: [0.6, 0.6, 0.6, 1.0],
            pattern: Some(TilePattern { layout: "wide-plank".to_string(), ..Default::default() }),
            ..Default::default()
        },
    ));
    specs.push((
        "material:siding-blue".to_string(),
        MaterialSpec {
            colour: [0.4, 0.5, 0.7, 1.0],
            pattern: Some(TilePattern { layout: "wide-plank".to_string(), ..Default::default() }),
            ..Default::default()
        },
    ));

    // Carpet x3
    specs.push(("material:carpet-beige".to_string(), MaterialSpec { colour: [0.85, 0.8, 0.7, 1.0], roughness: 1.0, ..Default::default() }));
    specs.push(("material:carpet-grey".to_string(), MaterialSpec { colour: [0.5, 0.5, 0.5, 1.0], roughness: 1.0, ..Default::default() }));
    specs.push(("material:carpet-navy".to_string(), MaterialSpec { colour: [0.1, 0.15, 0.3, 1.0], roughness: 1.0, ..Default::default() }));

    // Concrete x3
    specs.push(("material:concrete-light".to_string(), MaterialSpec { colour: [0.75, 0.75, 0.75, 1.0], ..Default::default() }));
    specs.push(("material:concrete-medium".to_string(), MaterialSpec { colour: [0.6, 0.6, 0.6, 1.0], ..Default::default() }));
    specs.push(("material:concrete-polished".to_string(), MaterialSpec { colour: [0.65, 0.65, 0.65, 1.0], roughness: 0.3, ..Default::default() }));

    // Brick x2
    specs.push((
        "material:brick-red".to_string(),
        MaterialSpec {
            colour: [0.7, 0.3, 0.2, 1.0],
            pattern: Some(TilePattern { layout: "brick".to_string(), ..Default::default() }),
            ..Default::default()
        },
    ));
    specs.push((
        "material:brick-red-dark".to_string(),
        MaterialSpec {
            colour: [0.5, 0.2, 0.15, 1.0],
            pattern: Some(TilePattern { layout: "brick".to_string(), ..Default::default() }),
            ..Default::default()
        },
    ));

    // Glass x2
    specs.push(("material:glass-clear".to_string(), MaterialSpec { transparency: 0.8, roughness: 0.05, ..Default::default() }));
    specs.push(("material:glass-frosted".to_string(), MaterialSpec { transparency: 0.5, roughness: 0.6, ..Default::default() }));

    // Metal x3
    specs.push((
        "material:metal-stainless".to_string(),
        MaterialSpec { colour: [0.8, 0.8, 0.8, 1.0], metalness: 1.0, roughness: 0.3, ..Default::default() },
    ));
    specs.push((
        "material:metal-brass".to_string(),
        MaterialSpec { colour: [0.85, 0.7, 0.3, 1.0], metalness: 1.0, roughness: 0.3, ..Default::default() },
    ));
    specs.push((
        "material:metal-black".to_string(),
        MaterialSpec { colour: [0.1, 0.1, 0.1, 1.0], metalness: 1.0, roughness: 0.3, ..Default::default() },
    ));

    specs
}

/// For a class word that is not a built-in finish name, the first id of that class.
pub fn class_default(word: &str) -> Option<String> {
    let prefix = format!("material:{}-", word);
    builtin().into_iter().find(|(id, _)| id.starts_with(&prefix)).map(|(id, _)| id)
}

/// A class for a sample image material from its keywords.
pub fn class_of_keywords(words: &[String]) -> &'static str {
    for w in words {
        let l = w.to_lowercase();
        if l == "wood" || l == "oak" || l == "walnut" || l == "maple" {
            return "wood";
        }
        if l == "marble" || l == "stone" || l == "granite" || l == "slate" || l == "travertine" {
            return "stone";
        }
        if l == "fabric" || l == "carpet" || l == "textile" {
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
}
