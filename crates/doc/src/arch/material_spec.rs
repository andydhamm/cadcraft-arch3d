//! Material settings and tile patterns, stored on [`ArchModel::materials`].
//!
//! A material is drawing data (L1): a named spec with a class, colour, optional
//! texture key and tile pattern, so that undo, autosave, AUDIT and DXF save all
//! see it. Older drawings have no `materials` key and load with an empty map,
//! keeping their payload byte-identical.

use serde::{Deserialize, Serialize};

/// The 13 material classes a spec's `class` may take.
pub const MATERIAL_CLASSES: [&str; 13] =
    ["tile", "carpet", "siding", "wood", "laminate", "concrete", "stone", "glass", "metal", "brick", "plaster", "fabric", "other"];

/// The most a material may give off (cd/m2): a bare lamp filament.
pub const MAX_GLOW: f64 = 1.0e6;

fn is_dark(glow: &f64) -> bool {
    *glow == 0.0
}

/// A material spec: a class, colour, optional texture key, and an optional tile pattern.
///
/// `size` is the texture repeat in metres per axis; `texture` is a key into
/// [`ArchModel::images`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct MaterialSpec {
    /// Display name, 1..=120 characters.
    pub name: String,
    /// One of [`MATERIAL_CLASSES`].
    pub class: String,
    /// RGB colour.
    pub colour: [u8; 3],
    /// Key into [`ArchModel::images`]; `None` is no texture.
    pub texture: Option<String>,
    /// Texture repeat size in metres per axis.
    pub size: [f64; 2],
    /// Roughness, 0..=1.
    pub roughness: f64,
    /// Metalness, 0..=1.
    pub metalness: f64,
    /// Transparency, 0..=0.95.
    pub transparency: f64,
    /// Light it gives off by itself in its colour or picture (cd/m2), 0..=[`MAX_GLOW`].
    #[serde(skip_serializing_if = "is_dark")]
    pub glow: f64,
    /// Optional tile pattern.
    pub pattern: Option<TilePattern>,
    /// The images of a scanned material beside its colour, each a key into
    /// [`ArchModel::image_files`]; none are written when there are none.
    #[serde(flatten)]
    pub maps: MaterialMaps,
}

/// The images of a scanned material beside its colour, as keys. In a library record they are the
/// names of the item's files.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct MaterialMaps {
    /// Tangent-space normal map.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub normal_map: Option<String>,
    /// The normal map's green channel points down the image (the DirectX style) and not up it (the
    /// OpenGL and glTF style).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub normal_down: bool,
    /// The grain of a wood runs up the images and not across them. A door, a drawer front or a beam
    /// shows it along its long side either way.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub grain_up: bool,
    /// Roughness, in place of the material's one number: grey, or the green channel.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub roughness_map: Option<String>,
    /// Metalness, in place of the material's one number: grey, or the blue channel.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub metalness_map: Option<String>,
    /// Ambient occlusion: grey, or the red channel.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub occlusion_map: Option<String>,
    /// Height, light = high. Without a normal map the relief is made from it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub height_map: Option<String>,
}

/// The kinds of [`MaterialMaps`], as commands and records spell them.
pub const MATERIAL_MAP_KINDS: [&str; 5] = ["normalMap", "roughnessMap", "metalnessMap", "occlusionMap", "heightMap"];

impl MaterialMaps {
    /// Whether nothing is set.
    pub fn is_default(&self) -> bool {
        *self == MaterialMaps::default()
    }

    /// Whether there is no image.
    pub fn is_empty(&self) -> bool {
        self.entries().iter().all(|(_, key)| key.is_none())
    }

    /// Every kind with its key, in [`MATERIAL_MAP_KINDS`] order.
    pub fn entries(&self) -> [(&'static str, Option<&str>); 5] {
        let [n, r, m, o, h] = MATERIAL_MAP_KINDS;
        [
            (n, self.normal_map.as_deref()),
            (r, self.roughness_map.as_deref()),
            (m, self.metalness_map.as_deref()),
            (o, self.occlusion_map.as_deref()),
            (h, self.height_map.as_deref()),
        ]
    }

    /// Set the key of `kind`; an unknown kind changes nothing.
    pub fn set(&mut self, kind: &str, key: Option<String>) {
        match kind {
            "normalMap" => self.normal_map = key,
            "roughnessMap" => self.roughness_map = key,
            "metalnessMap" => self.metalness_map = key,
            "occlusionMap" => self.occlusion_map = key,
            "heightMap" => self.height_map = key,
            _ => {}
        }
    }
}

impl Default for MaterialSpec {
    fn default() -> Self {
        Self {
            name: "Material".into(),
            class: "other".into(),
            colour: [200, 200, 200],
            texture: None,
            size: [1.0, 1.0],
            roughness: 0.8,
            metalness: 0.0,
            transparency: 0.0,
            glow: 0.0,
            pattern: None,
            maps: MaterialMaps::default(),
        }
    }
}

impl MaterialSpec {
    /// The key of every image it names.
    pub fn image_keys(&self) -> impl Iterator<Item = &str> {
        self.texture.as_deref().into_iter().chain(self.maps.entries().into_iter().filter_map(|(_, key)| key))
    }

    /// Validate the spec, returning the first violation as a message.
    pub fn validate(&self) -> Result<(), String> {
        let name_len = self.name.chars().count();
        if name_len < 1 || name_len > 120 {
            return Err(format!("material: name must be 1..=120 characters, got {}", name_len));
        }
        if !MATERIAL_CLASSES.contains(&self.class.as_str()) {
            return Err(format!("material: class `{}` is not in MATERIAL_CLASSES", self.class));
        }
        for (label, v) in [("roughness", self.roughness), ("metalness", self.metalness)] {
            if !v.is_finite() || !(0.0..=1.0).contains(&v) {
                return Err(format!("material: {label} must be finite in 0..=1, got {v}"));
            }
        }
        if !self.transparency.is_finite() || !(0.0..=0.95).contains(&self.transparency) {
            return Err(format!("material: transparency must be finite in 0..=0.95, got {}", self.transparency));
        }
        if !self.glow.is_finite() || !(0.0..=MAX_GLOW).contains(&self.glow) {
            return Err(format!("material: glow must be finite in 0..={MAX_GLOW}, got {}", self.glow));
        }
        for (label, v) in [("size.x", self.size[0]), ("size.y", self.size[1])] {
            if !v.is_finite() || !(0.01..=100.0).contains(&v) {
                return Err(format!("material: {label} must be finite in 0.01..=100, got {v}"));
            }
        }
        if let Some(p) = &self.pattern {
            p.validate()?;
        }
        Ok(())
    }
}

/// The shape of a tile in a pattern.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TileShape {
    /// A square tile.
    #[default]
    Square,
    /// A rectangular tile.
    Rectangle,
    /// A hexagonal tile.
    Hexagon,
    /// A plank tile.
    Plank,
}

impl TileShape {
    /// The JSON spelling of this shape.
    pub fn key(self) -> &'static str {
        match self {
            TileShape::Square => "square",
            TileShape::Rectangle => "rectangle",
            TileShape::Hexagon => "hexagon",
            TileShape::Plank => "plank",
        }
    }

    /// Parse a shape from its JSON spelling; `None` for unknown names.
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "square" => Some(TileShape::Square),
            "rectangle" => Some(TileShape::Rectangle),
            "hexagon" => Some(TileShape::Hexagon),
            "plank" => Some(TileShape::Plank),
            _ => None,
        }
    }
}

/// The layout of tiles in a pattern.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TileLayout {
    /// A plain grid.
    #[default]
    Grid,
    /// Offset rows (brickwork).
    Brick,
    /// Thirds (a three-high staggered band).
    Third,
    /// Herringbone.
    Herringbone,
}

impl TileLayout {
    /// The JSON spelling of this layout.
    pub fn key(self) -> &'static str {
        match self {
            TileLayout::Grid => "grid",
            TileLayout::Brick => "brick",
            TileLayout::Third => "third",
            TileLayout::Herringbone => "herringbone",
        }
    }

    /// Parse a layout from its JSON spelling; `None` for unknown names.
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "grid" => Some(TileLayout::Grid),
            "brick" => Some(TileLayout::Brick),
            "third" => Some(TileLayout::Third),
            "herringbone" => Some(TileLayout::Herringbone),
            _ => None,
        }
    }
}

/// A tile pattern: a shape, a layout, a tile size, and the colours and grout.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TilePattern {
    /// The shape of each tile.
    pub shape: TileShape,
    /// The layout of the tiles.
    pub layout: TileLayout,
    /// Tile size in metres, [width, height].
    pub tile: [f64; 2],
    /// The tile colours, 1..=4 (one per colour in the repeat).
    pub colours: Vec<[u8; 3]>,
    /// Grout width in metres, 0..=0.05.
    pub grout_width: f64,
    /// Grout colour.
    pub grout_colour: [u8; 3],
}

impl Default for TilePattern {
    fn default() -> Self {
        Self {
            shape: TileShape::default(),
            layout: TileLayout::default(),
            tile: [1.0, 1.0],
            colours: vec![[200, 200, 200]],
            grout_width: 0.0,
            grout_colour: [200, 200, 200],
        }
    }
}

impl TilePattern {
    /// The repeat size of the pattern in metres, [width, height]: how wide and
    /// tall one full repetition of the tile layout is.
    ///
    /// Hexagon shape in any layout uses the simple tessellation repeat
    /// `[3.0 * w * n, sqrt(3) * w]`, where `n` is the number of colours.
    pub fn repeat(&self) -> [f64; 2] {
        let n = self.colours.len().max(1) as f64;
        let [w, h] = self.tile;
        if self.shape == TileShape::Hexagon {
            [3.0 * w * n, 3.0f64.sqrt() * w]
        } else {
            match self.layout {
                TileLayout::Grid => [n * w, n * h],
                TileLayout::Brick => [n * w, 2.0 * h],
                TileLayout::Third => [n * w, 3.0 * h],
                TileLayout::Herringbone => [2.0 * (w + h), 2.0 * (w + h)],
            }
        }
    }

    /// Validate the pattern, returning the first violation as a message.
    pub fn validate(&self) -> Result<(), String> {
        for (label, v) in [("tile.x", self.tile[0]), ("tile.y", self.tile[1])] {
            if !v.is_finite() || !(0.01..=10.0).contains(&v) {
                return Err(format!("tile pattern: {label} must be finite in 0.01..=10, got {v}"));
            }
        }
        if self.colours.len() < 1 || self.colours.len() > 4 {
            return Err(format!("tile pattern: colours must be 1..=4, got {}", self.colours.len()));
        }
        if !self.grout_width.is_finite() || !(0.0..=0.05).contains(&self.grout_width) {
            return Err(format!("tile pattern: grout width must be finite in 0..=0.05, got {}", self.grout_width));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::super::ArchModel;
    use super::*;

    #[test]
    fn material_spec_defaults_validate() {
        assert!(MaterialSpec::default().validate().is_ok(), "default spec must validate");
        assert!(TilePattern::default().validate().is_ok(), "default pattern must validate");
    }

    #[test]
    fn material_spec_out_of_range_is_refused() {
        // Name: empty and too long.
        let mut m = MaterialSpec::default();
        m.name = String::new();
        assert!(m.validate().is_err(), "empty name must be refused");
        m.name = "x".repeat(121);
        assert!(m.validate().is_err(), "121-char name must be refused");

        // Class must be one of MATERIAL_CLASSES.
        m.name = "Mat".into();
        m.class = "bogus".into();
        assert!(m.validate().is_err(), "unknown class must be refused");
        m.class = "tile".into();

        // Roughness / metalness: finite in 0..=1.
        m.roughness = 1.1;
        assert!(m.validate().is_err(), "roughness > 1 must be refused");
        m.roughness = f64::NAN;
        assert!(m.validate().is_err(), "NaN roughness must be refused");
        m.roughness = 0.5;
        m.metalness = -0.1;
        assert!(m.validate().is_err(), "metalness < 0 must be refused");
        m.metalness = 0.0;

        // Transparency: finite in 0..=0.95.
        m.transparency = 0.96;
        assert!(m.validate().is_err(), "transparency > 0.95 must be refused");
        m.transparency = 1.0;
        assert!(m.validate().is_err(), "transparency = 1 must be refused");
        m.transparency = 0.0;

        // Size: each finite in 0.01..=100.
        m.size = [0.001, 1.0];
        assert!(m.validate().is_err(), "size < 0.01 must be refused");
        m.size = [1.0, 101.0];
        assert!(m.validate().is_err(), "size > 100 must be refused");
        m.size = [f64::INFINITY, 1.0];
        assert!(m.validate().is_err(), "non-finite size must be refused");
        m.size = [1.0, 1.0];

        // Pattern: empty colours, grout too wide, non-finite tile.
        m.pattern = Some(TilePattern { colours: Vec::new(), ..TilePattern::default() });
        assert!(m.validate().is_err(), "no colours must be refused");
        m.pattern = Some(TilePattern { grout_width: 0.06, ..TilePattern::default() });
        assert!(m.validate().is_err(), "grout > 0.05 must be refused");
        m.pattern = Some(TilePattern { tile: [0.01, 0.01], ..TilePattern::default() });
        assert!(m.validate().is_ok(), "tile exactly at 0.01 must be accepted");
        m.pattern = Some(TilePattern { tile: [0.0, 1.0], ..TilePattern::default() });
        assert!(m.validate().is_err(), "zero tile must be refused");
        m.pattern = None;

        // The defaults are accepted.
        assert!(MaterialSpec::default().validate().is_ok());
    }

    #[test]
    fn tile_pattern_repeat_grid_and_brick() {
        let p = TilePattern { tile: [0.5, 0.5], colours: vec![[200, 200, 200], [150, 150, 150], [100, 100, 100]], ..TilePattern::default() };
        // Grid: [n*w, n*h] = [1.5, 1.5].
        assert_eq!(p.repeat(), [1.5, 1.5]);
        // Brick: [n*w, 2*h] = [1.5, 1.0].
        let brick = TilePattern { layout: TileLayout::Brick, ..p.clone() };
        assert_eq!(brick.repeat(), [1.5, 1.0]);
        // Third: [n*w, 3*h] = [1.5, 1.5].
        let third = TilePattern { layout: TileLayout::Third, ..p.clone() };
        assert_eq!(third.repeat(), [1.5, 1.5]);
        // Herringbone: [2*(w+h), 2*(w+h)] = [2.0, 2.0].
        let hb = TilePattern { layout: TileLayout::Herringbone, ..p.clone() };
        assert_eq!(hb.repeat(), [2.0, 2.0]);
        // Hexagon in any layout: [3*w*n, sqrt(3)*w] = [4.5, sqrt(3)*0.5].
        let hex = TilePattern { shape: TileShape::Hexagon, ..p.clone() };
        assert_eq!(hex.repeat()[0], 4.5);
        assert!((hex.repeat()[1] - 3.0f64.sqrt() * 0.5).abs() < 1e-12);
    }

    #[test]
    fn arch_model_without_materials_serialises_as_before() {
        let m = ArchModel::default();
        let json = serde_json::to_string(&m).unwrap();
        assert!(!json.contains("\"materials\""), "default model writes no materials key: {json}");
        // A drawing saved before materials exist loads with an empty map.
        let old = r#"{"walls":[]}"#;
        let back: ArchModel = serde_json::from_str(old).unwrap();
        assert!(back.materials.is_empty());
    }

    #[test]
    fn material_spec_with_pattern_round_trips() {
        let spec = MaterialSpec {
            name: "Kitchen Tile".into(),
            class: "tile".into(),
            colour: [240, 235, 220],
            texture: Some("tile-texture".into()),
            size: [0.3, 0.3],
            roughness: 0.3,
            metalness: 0.1,
            transparency: 0.0,
            glow: 0.0,
            pattern: Some(TilePattern {
                shape: TileShape::Square,
                layout: TileLayout::Brick,
                tile: [0.15, 0.15],
                colours: vec![[240, 235, 220], [200, 195, 180]],
                grout_width: 0.003,
                grout_colour: [200, 200, 200],
            }),
            maps: MaterialMaps { roughness_map: Some("rough".into()), grain_up: true, ..Default::default() },
        };
        let json = serde_json::to_string(&spec).unwrap();
        let back: MaterialSpec = serde_json::from_str(&json).unwrap();
        assert_eq!(back, spec);
        assert_eq!(back.name, "Kitchen Tile");
        assert_eq!(back.class, "tile");
        assert_eq!(back.pattern.as_ref().unwrap().layout, TileLayout::Brick);
        assert_eq!(back.pattern.as_ref().unwrap().colours.len(), 2);
    }

    #[test]
    fn tile_shape_and_layout_parse_key_round_trip() {
        for shape in [TileShape::Square, TileShape::Rectangle, TileShape::Hexagon, TileShape::Plank] {
            let key = shape.key();
            assert_eq!(TileShape::parse(key), Some(shape), "shape {shape:?} key `{key}` must round-trip");
        }
        for layout in [TileLayout::Grid, TileLayout::Brick, TileLayout::Third, TileLayout::Herringbone] {
            let key = layout.key();
            assert_eq!(TileLayout::parse(key), Some(layout), "layout {layout:?} key `{key}` must round-trip");
        }
        assert_eq!(TileShape::parse("bogus"), None);
        assert_eq!(TileLayout::parse("bogus"), None);
    }

    #[test]
    fn tile_pattern_repeat_edge_cases() {
        // Single colour, grid: [w, h]
        let p = TilePattern { tile: [0.5, 0.5], colours: vec![[200, 200, 200]], ..TilePattern::default() };
        assert_eq!(p.repeat(), [0.5, 0.5]);

        // Four colours, grid: [4w, 4h]
        let p4 = TilePattern {
            tile: [0.25, 0.5],
            colours: vec![[200, 200, 200], [150, 150, 150], [100, 100, 100], [50, 50, 50]],
            ..TilePattern::default()
        };
        assert_eq!(p4.repeat(), [1.0, 2.0]);

        // Four colours, brick: [4w, 2h]
        let p4b = TilePattern { layout: TileLayout::Brick, ..p4.clone() };
        assert_eq!(p4b.repeat(), [1.0, 1.0]);

        // Four colours, third: [4w, 3h]
        let p4t = TilePattern { layout: TileLayout::Third, ..p4.clone() };
        assert_eq!(p4t.repeat(), [1.0, 1.5]);

        // Non-finite tile produces non-finite repeat (garbage in, garbage out)
        let p_nan = TilePattern { tile: [f64::NAN, 0.5], colours: vec![[200, 200, 200]], ..TilePattern::default() };
        assert!(p_nan.repeat()[0].is_nan());
        assert!(!p_nan.repeat()[1].is_nan());

        // Hexagon with four colours
        let p4h = TilePattern {
            shape: TileShape::Hexagon,
            tile: [0.2, 0.2],
            colours: vec![[200, 200, 200], [150, 150, 150], [100, 100, 100], [50, 50, 50]],
            ..TilePattern::default()
        };
        assert_eq!(p4h.repeat()[0], 3.0 * 0.2 * 4.0);
        assert!((p4h.repeat()[1] - 3.0f64.sqrt() * 0.2).abs() < 1e-12);
    }

    #[test]
    fn tile_pattern_repeat_third_and_herringbone() {
        // Third layout: [n*w, 3*h]
        let third =
            TilePattern { layout: TileLayout::Third, tile: [0.2, 0.1], colours: vec![[200, 200, 200], [150, 150, 150]], ..TilePattern::default() };
        let t = third.repeat();
        assert!((t[0] - 0.4).abs() < 1e-12, "third repeat x: {t:?}");
        assert!((t[1] - 0.3).abs() < 1e-12, "third repeat y: {t:?}");

        // Herringbone layout: [2*(w+h), 2*(w+h)]
        let hb = TilePattern { layout: TileLayout::Herringbone, tile: [0.3, 0.1], colours: vec![[200, 200, 200]], ..TilePattern::default() };
        let h = hb.repeat();
        assert!((h[0] - 0.8).abs() < 1e-12, "herringbone repeat x: {h:?}");
        assert!((h[1] - 0.8).abs() < 1e-12, "herringbone repeat y: {h:?}");
    }

    #[test]
    fn tile_pattern_repeat_hexagon_in_all_layouts() {
        // Hexagon shape uses the same repeat formula regardless of layout
        let w = 0.2;
        let h = 0.3;
        let colours = vec![[200, 200, 200], [150, 150, 150]];
        let expected_x = 3.0 * w * 2.0; // 3*w*n
        let expected_y = 3.0f64.sqrt() * w;

        for layout in [TileLayout::Grid, TileLayout::Brick, TileLayout::Third, TileLayout::Herringbone] {
            let hex = TilePattern { shape: TileShape::Hexagon, layout, tile: [w, h], colours: colours.clone(), ..TilePattern::default() };
            let repeat = hex.repeat();
            assert!((repeat[0] - expected_x).abs() < 1e-12, "hexagon {layout:?} x");
            assert!((repeat[1] - expected_y).abs() < 1e-12, "hexagon {layout:?} y");
        }
    }

    #[test]
    fn material_spec_validate_boundary_values() {
        // Exactly at the boundaries should be accepted
        let mut m = MaterialSpec::default();
        m.name = "x".repeat(120); // exactly 120 chars
        m.roughness = 0.0;
        m.metalness = 1.0;
        m.transparency = 0.95;
        m.size = [0.01, 100.0];
        assert!(m.validate().is_ok(), "boundary values must be accepted");

        // Tile pattern boundaries
        let p = TilePattern { tile: [0.01, 10.0], grout_width: 0.05, ..TilePattern::default() };
        assert!(p.validate().is_ok(), "tile pattern boundary values must be accepted");

        // Just outside the boundaries should be rejected
        let mut m2 = MaterialSpec::default();
        m2.size = [0.009, 1.0];
        assert!(m2.validate().is_err(), "size < 0.01 must be rejected");

        let mut m3 = MaterialSpec::default();
        m3.size = [1.0, 100.1];
        assert!(m3.validate().is_err(), "size > 100 must be rejected");

        let mut m4 = MaterialSpec::default();
        m4.transparency = 0.951;
        assert!(m4.validate().is_err(), "transparency > 0.95 must be rejected");
    }

    #[test]
    fn arch_model_with_materials_round_trips() {
        let mut m = ArchModel::default();
        m.materials.insert(
            "kitchen-tile".into(),
            MaterialSpec {
                name: "Kitchen Tile".into(),
                class: "tile".into(),
                colour: [240, 235, 220],
                size: [0.3, 0.3],
                roughness: 0.3,
                ..MaterialSpec::default()
            },
        );
        m.materials.insert(
            "oak-floor".into(),
            MaterialSpec {
                name: "Oak Floor".into(),
                class: "wood".into(),
                colour: [180, 140, 90],
                size: [1.2, 0.15],
                roughness: 0.6,
                ..MaterialSpec::default()
            },
        );
        let json = serde_json::to_string(&m).unwrap();
        assert!(json.contains("\"materials\""), "model with materials must write the key");
        let back: ArchModel = serde_json::from_str(&json).unwrap();
        assert_eq!(back.materials.len(), 2);
        assert!(back.materials.contains_key("kitchen-tile"));
        assert!(back.materials.contains_key("oak-floor"));
        assert_eq!(back.materials["kitchen-tile"].class, "tile");
        assert_eq!(back.materials["oak-floor"].class, "wood");
        // A model with only materials (no walls) is not empty
        let mut only_mats = ArchModel::default();
        only_mats.walls.clear();
        only_mats.levels.clear();
        only_mats.types.clear();
        only_mats.materials.insert("test".into(), MaterialSpec::default());
        assert!(!only_mats.is_empty(), "model with only materials is not empty");
    }
}
