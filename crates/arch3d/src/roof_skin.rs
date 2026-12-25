//! What the parts of a roof that stand upright, and the parts of a dormer, are covered with: the
//! outside of the wall below, and the roof's own covering.
//!
//! Such a mesh is named after its part, with the material behind it after a colon
//! (`wall-roof:finish:siding`), and [`materials`] gives every such name its definition.

use cadcraft_doc::arch::{Finish, ImageRgba, MaterialRef, Side, Surface};
use cadcraft_doc::{ArchId, ArchModel, Roof};

use crate::mesh::Mesh;
use crate::uv::face_uvs;
use crate::{MaterialDef, Scene3d, paint};

/// A parapet or the upright gable of a Dutch gable.
pub(crate) const ROOF_WALL: &str = "wall-roof";
/// The walls of a dormer.
pub(crate) const DORMER_WALL: &str = "wall-dormer";
/// The roof of a dormer.
pub(crate) const DORMER_ROOF: &str = "roof-dormer";
/// The capping of a parapet.
pub(crate) const CAP: &str = "fascia-cap";

/// A covering: its material and the tint over it.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Skin {
    material: Option<MaterialRef>,
    tint: Option<[u8; 3]>,
    /// Metres one repeat of the material covers.
    tile: [f64; 2],
}

impl Skin {
    fn of(model: &ArchModel, surface: &Surface, finish: Option<Finish>) -> Skin {
        let own = finish.map(MaterialRef::Finish);
        let (material, tint) = match model.paints.get(&surface.key()) {
            Some(p) => (p.material.clone().or(own), p.tint),
            None => (own, None),
        };
        let tile = material.as_ref().map_or([1.0, 1.0], |m| paint::ref_def(model, m).tile.map(f64::from));
        Skin { material, tint, tile }
    }

    /// The outside of `wall`.
    pub(crate) fn of_wall(model: &ArchModel, wall: Option<ArchId>) -> Skin {
        let Some(w) = wall.and_then(|id| model.wall(id)) else { return Skin::default() };
        let surface = Surface::WallSide { wall: w.id, side: Side::Right };
        // A cast wall goes on in its own concrete.
        if let Some(cast) = w.cast.as_ref().filter(|c| c.sides.right) {
            let material = cast.material.as_deref().and_then(MaterialRef::parse).unwrap_or(MaterialRef::Finish(Finish::Concrete));
            let tile = paint::ref_def(model, &material).tile.map(f64::from);
            return Skin { material: Some(material), tint: None, tile };
        }
        Skin::of(model, &surface, w.finish.filter(|f| f.for_walls()))
    }

    /// The covering of `roof`.
    pub(crate) fn of_roof(model: &ArchModel, roof: &Roof) -> Skin {
        Skin::of(model, &Surface::Roof(roof.id), roof.covering.filter(|f| f.for_roofs()))
    }

    /// The name of the part `base` under this covering.
    fn name(&self, base: &str) -> String {
        let tint = self.tint.map(|[r, g, b]| format!("|{r:02x}{g:02x}{b:02x}")).unwrap_or_default();
        match &self.material {
            Some(m) => format!("{base}:{}{tint}", m.key()),
            None if tint.is_empty() => base.to_string(),
            None => format!("{base}:{tint}"),
        }
    }

    /// `mesh` as the part `base` under this covering.
    pub(crate) fn dress(&self, mesh: Mesh, base: &str) -> Mesh {
        let mut out = if self.material.is_some() { face_uvs(&mesh, self.tile) } else { mesh };
        out.material = self.name(base);
        out
    }
}

/// The material key in the name of a part of a roof or a dormer that carries a covering.
pub(crate) fn covering_of(name: &str) -> Option<&str> {
    let (base, rest) = name.split_once(':')?;
    let key = rest.split_once('|').map_or(rest, |(key, _)| key);
    (matches!(base, ROOF_WALL | DORMER_WALL | DORMER_ROOF) && !key.is_empty()).then_some(key)
}

/// The definition of the mesh name `name`, when it carries a covering.
fn definition(model: &ArchModel, name: &str) -> Option<MaterialDef> {
    let (base, rest) = name.split_once(':')?;
    let plain = match base {
        ROOF_WALL | DORMER_WALL => MaterialDef { base_color: [0.8, 0.78, 0.74, 1.0], roughness: 0.9, ..Default::default() },
        DORMER_ROOF => MaterialDef { base_color: [0.35, 0.3, 0.28, 1.0], roughness: 0.95, ..Default::default() },
        _ => return None,
    };
    let (key, tint) = rest.split_once('|').unwrap_or((rest, ""));
    let mut def = match MaterialRef::parse(key) {
        Some(m) => paint::ref_def(model, &m),
        None => plain,
    };
    if let Some(MaterialRef::Colour(t)) = MaterialRef::parse(&format!("#{tint}")) {
        let l = crate::rgb_to_linear(t);
        for (c, l) in def.base_color.iter_mut().zip(l) {
            *c *= l;
        }
        for (c, l) in def.mean_color.iter_mut().zip(l) {
            *c *= l;
        }
        def.tint = Some(t);
    }
    Some(def)
}

/// Add the definition, with its textures, of every covered part in `scene`.
pub(crate) fn materials(model: &ArchModel, scene: &mut Scene3d) {
    let mut names: Vec<String> = scene.meshes.iter().map(|m| m.material.clone()).filter(|n| n.contains(':')).collect();
    names.sort_unstable();
    names.dedup();
    for name in names {
        let Some(def) = definition(model, &name) else { continue };
        for key in [&def.texture, &def.normal_texture].into_iter().flatten() {
            if !scene.textures.contains_key(key)
                && let Some(image) = image_of(model, key)
            {
                scene.textures.insert(key.clone(), image);
            }
        }
        scene.materials.insert(name, def);
    }
}

/// The picture a material names: a built-in finish, its bumps, or one the drawing carries.
pub(crate) fn image_of(model: &ArchModel, key: &str) -> Option<ImageRgba> {
    let finish = |t: crate::texture::Texture| {
        let mut image = ImageRgba::default();
        (image.width, image.height, image.rgba) = (t.width, t.height, t.rgba);
        image
    };
    if let Some(rest) = key.strip_prefix("finish:") {
        return match rest.strip_suffix(":normal") {
            Some(f) => Finish::parse(f).map(crate::texture::normal_map).map(finish),
            None => Finish::parse(rest).map(crate::texture::texture).map(finish),
        };
    }
    if let Some(hash) = key.strip_prefix("pattern:") {
        let patterns = model.materials.values().filter_map(|s| s.pattern.as_ref());
        return patterns.clone().find(|p| crate::texture_pattern::pattern_key(p) == hash).map(crate::texture_pattern::pattern_image);
    }
    model.images.get(key.strip_prefix("item:").unwrap_or(key)).cloned()
}

/// Whether the lower-case material `m` is part of a dormer or a skylight.
pub(crate) fn is_dormer(m: &str) -> bool {
    m.starts_with(DORMER_WALL) || m.starts_with(DORMER_ROOF) || (m.starts_with("window-") && m.ends_with("-dormer"))
}

/// Whether the lower-case material `m` is the upright part of a roof.
pub(crate) fn is_roof_wall(m: &str) -> bool {
    m == ROOF_WALL || m.strip_prefix(ROOF_WALL).is_some_and(|r| r.starts_with(':'))
}
