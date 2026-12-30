//! Paint in 3D (phase 14): painted surfaces as their own `paint:<surface key>` meshes and the
//! material definitions they take.
//!
//! [`apply`] splits wall meshes by side when the wall carries a paint and renames every other
//! mesh whose surface has a paint in [`ArchModel::paints`] to `paint:<surface key>`.
//! [`materials`] fills the `MaterialDef` of every `paint:` mesh in the scene, inserting the `finish:`
//! and `item:` textures into `scene.textures` as it goes. Objects without paints are byte-identical
//! to the pre-paint build.

use cadcraft_doc::ArchModel;
use cadcraft_doc::arch::paint::{CabinetPart, MaterialRef, Paint, Side, Surface};
use cadcraft_doc::arch::{Finish, ImageRgba, MaterialSpec, MoldingKind, OpeningPart, RoofPart};

use crate::furnishing::{pull_material, symbol_material};
use crate::texture::{mean_linear, texture};
use crate::texture_pattern::{pattern_image, pattern_key};
use crate::uv::{Lay, lay_uvs};
use crate::{MaterialDef, Mesh, Scene3d, finish};

pub(crate) const TILE_DEFAULT: [f32; 2] = [1.0, 1.0];

/// sRGB bytes to linear light.
fn srgb_to_linear(c: [u8; 3]) -> [f32; 3] {
    c.map(|v| {
        let v = f32::from(v) / 255.0;
        if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
    })
}

/// The base colour (RGBA, as the GLB writer shows it) of an unpainted `part`: `wall`, `floor`,
/// `ceiling`, `roof`, `cabinet`, `counter`, `pull`, `fixture`, `furnishing`, `leaf`, `frame`, `fascia`, `rake`,
/// `soffit`, `gutter` or `timber`.
pub fn default_colour(part: &str) -> [f32; 4] {
    let rgb = match part {
        "wall" | "floor" | "ceiling" => [0.85, 0.85, 0.85],
        "roof" => [151.0 / 255.0, 84.0 / 255.0, 74.0 / 255.0],
        "column" | "girder" => [181.0 / 255.0, 140.0 / 255.0, 96.0 / 255.0],
        "cabinet" => [222.0 / 255.0, 184.0 / 255.0, 135.0 / 255.0],
        "counter" => [160.0 / 255.0, 160.0 / 255.0, 160.0 / 255.0],
        "pull" => [192.0 / 255.0, 192.0 / 255.0, 192.0 / 255.0],
        "backsplash" => [0.55, 0.66, 0.72],
        "fixture" => [240.0 / 255.0, 240.0 / 255.0, 240.0 / 255.0],
        "fascia" | "rake" | "gutter" | "timber" => [0.50, 0.42, 0.34],
        "soffit" => [0.80, 0.80, 0.76],
        "leaf" => [0.50, 0.35, 0.22],
        "frame" => [0.93, 0.93, 0.91],
        _ => [0.7, 0.7, 0.7],
    };
    [rgb[0], rgb[1], rgb[2], 1.0]
}

/// The part name of an unpainted surface, for [`default_colour`].
fn part_name(surface: &Surface) -> &'static str {
    match surface {
        Surface::WallSide { .. } => "wall",
        Surface::RoomFloor(_) => "floor",
        Surface::RoomCeiling(_) => "ceiling",
        Surface::Roof(_) => "roof",
        Surface::RoofPart { part, .. } => part.name(),
        Surface::Cabinet { part: CabinetPart::Counter, .. } => "counter",
        Surface::Cabinet { part: CabinetPart::Pull, .. } => "pull",
        Surface::Cabinet { .. } => "cabinet",
        Surface::Fixture(_) => "fixture",
        Surface::Furnishing { .. } => "furnishing",
        Surface::Countertop(_) => "counter",
        Surface::Backsplash(_) => "backsplash",
        Surface::Electrical(_) => "electrical",
        Surface::RoomMolding { .. } | Surface::MoldingLine(_) => "molding",
        Surface::Casing(_) => "casing",
        Surface::Opening { part, .. } => part.name(),
        Surface::Terrain => "terrain",
        Surface::Path(_) => "path",
    }
}

/// The definition of built-in finish `f`.
pub(crate) fn finish_def(f: Finish) -> MaterialDef {
    let t = texture(f);
    let m = mean_linear(&t);
    MaterialDef {
        base_color: [1.0; 4],
        mean_color: [m[0], m[1], m[2], 1.0],
        texture: Some(format!("finish:{}", f.name())),
        tile: [t.tile[0] as f32, t.tile[1] as f32],
        normal_texture: Some(format!("finish:{}:normal", f.name())),
        normal_scale: 1.0,
        ..Default::default()
    }
}

/// The mean colour of the picture `key` of `model` and whether it has holes; `None` without a
/// valid one. A picture file comes before the plain pixels of the same key.
fn picture(model: &ArchModel, key: &str) -> Option<([u8; 3], bool)> {
    if let Some(f) = model.image_files.get(key).filter(|f| f.is_valid()) {
        return Some((f.mean, f.holes));
    }
    let img = model.images.get(key).filter(|i| i.is_valid())?;
    Some((img.mean_srgb(), img.rgba.chunks_exact(4).any(|p| p.get(3).is_some_and(|a| *a < 128))))
}

/// The definition of the image item `id` tiled `tile`; grey when the image is missing or invalid.
fn item_def(model: &ArchModel, id: &str, tile: [f32; 2]) -> MaterialDef {
    match picture(model, id) {
        Some((mean, holes)) => {
            let c = srgb_to_linear(mean);
            let normal_key = format!("{id}:normal");
            MaterialDef {
                base_color: [1.0; 4],
                mean_color: [c[0], c[1], c[2], 1.0],
                texture: Some(format!("item:{id}")),
                // A library item's own normal map is in the glTF style, green up, as it is exported.
                normal_up: true,
                normal_texture: picture(model, &normal_key).map(|_| normal_key),
                tile,
                cutout: holes,
                ..Default::default()
            }
        }
        None => MaterialDef { base_color: [0.5, 0.5, 0.5, 1.0], ..Default::default() },
    }
}

/// Put the images of a scanned material beside its colour on `def`. An image of roughness or
/// metalness takes the place of the material's one number.
fn apply_maps(model: &ArchModel, spec: &MaterialSpec, def: &mut MaterialDef) {
    let held = |key: &Option<String>| key.clone().filter(|k| picture(model, k).is_some());
    let m = &spec.maps;
    if let Some(key) = held(&m.normal_map) {
        // The renderers take only a `:normal` key for a normal map.
        def.normal_texture = Some(if key.ends_with(":normal") { key } else { format!("{key}:normal") });
        def.normal_up = !m.normal_down;
    }
    def.roughness_texture = held(&m.roughness_map);
    def.metallic_texture = held(&m.metalness_map);
    def.occlusion_texture = held(&m.occlusion_map);
    if def.roughness_texture.is_some() {
        def.roughness = 1.0;
    }
    if def.metallic_texture.is_some() {
        def.metallic = 1.0;
    }
    if [&def.normal_texture, &def.roughness_texture, &def.metallic_texture, &def.occlusion_texture].iter().any(|k| k.is_some()) {
        def.tile = [spec.size[0] as f32, spec.size[1] as f32];
    }
}

/// The definition of a drawing material spec: its surface settings, with the pattern, else the
/// texture image, else the plain colour.
fn spec_def(model: &ArchModel, spec: &MaterialSpec) -> MaterialDef {
    let alpha = (1.0 - spec.transparency).clamp(0.0, 1.0) as f32;
    let mut def = if let Some(p) = spec.pattern.as_ref().filter(|p| p.validate().is_ok()) {
        let img = pattern_image(p);
        let mean = if img.is_valid() { img.mean_srgb() } else { p.colours.first().copied().unwrap_or(spec.colour) };
        let c = srgb_to_linear(mean);
        let [rx, ry] = p.repeat();
        MaterialDef {
            base_color: [1.0; 4],
            mean_color: [c[0], c[1], c[2], 1.0],
            texture: Some(format!("pattern:{}", pattern_key(p))),
            tile: [rx as f32, ry as f32],
            ..Default::default()
        }
    } else if let Some(id) = spec.texture.as_deref().filter(|id| picture(model, id).is_some()) {
        item_def(model, id, [spec.size[0] as f32, spec.size[1] as f32])
    } else {
        let l = srgb_to_linear(spec.colour);
        MaterialDef { base_color: [l[0], l[1], l[2], 1.0], ..Default::default() }
    };
    def.roughness = spec.roughness as f32;
    def.metallic = spec.metalness as f32;
    if spec.pattern.is_none() {
        apply_maps(model, spec, &mut def);
    }
    if alpha < 1.0 {
        def.see_through = true;
        def.ext.transmission = 1.0 - alpha;
        def.ext.thin = true;
    }
    if spec.glow > 0.0 {
        // The colour says which, not how much.
        let [r, g, b, _] = def.base_color;
        let most = r.max(g).max(b).max(1e-3);
        def.emission = spec.glow as f32;
        def.emission_color = [r / most, g / most, b / most];
        def.emission_texture = def.texture.clone();
    }
    def.base_color[3] = alpha;
    def.mean_color[3] = alpha;
    def
}

/// The definition of a [`MaterialRef`].
pub(crate) fn ref_def(model: &ArchModel, m: &MaterialRef) -> MaterialDef {
    match m {
        MaterialRef::Finish(f) => finish_def(*f),
        MaterialRef::Item(id) => match model.materials.get(id) {
            Some(spec) => spec_def(model, spec),
            None => item_def(model, id, TILE_DEFAULT),
        },
        MaterialRef::Colour(c) => {
            let l = srgb_to_linear(*c);
            MaterialDef { base_color: [l[0], l[1], l[2], 1.0], ..Default::default() }
        }
    }
}

/// The material a surface shows unpainted. Symbol parts need `scene` (their definitions are
/// already in it); without it they fall back to the default colour.
fn unpainted_def(model: &ArchModel, scene: Option<&Scene3d>, surface: &Surface) -> MaterialDef {
    let from_scene = |name: String| scene.and_then(|s| s.materials.get(&name)).cloned();
    let found = match surface {
        Surface::WallSide { .. } | Surface::RoomFloor(_) | Surface::RoomCeiling(_) | Surface::Roof(_) => {
            let layer = cadcraft_arch::paint::layer_shown(model, surface).map(|m| ref_def(model, &m));
            layer.or_else(|| cadcraft_arch::room_finish::unpainted_finish(model, surface).map(finish_def))
        }
        Surface::Furnishing { furnishing, part } => model.furnishings.iter().find(|f| f.id == *furnishing).and_then(|f| {
            let part = usize::try_from(*part).ok()?;
            from_scene(symbol_material(&f.symbol, part))
        }),
        Surface::Cabinet { cabinet, part: CabinetPart::Pull } => {
            model.cabinets.iter().find(|c| c.id == *cabinet).and_then(|c| c.pull_symbol.as_deref()).and_then(|key| from_scene(pull_material(key, 0)))
        }
        Surface::Electrical(id) => model.electrical.iter().find(|d| d.id == *id).and_then(|d| from_scene(crate::electrical::plate_material(d.kind))),
        Surface::Terrain => Some(ground_def(crate::site::GRASS, 0.95)),
        Surface::Opening { opening, part: OpeningPart::Frame } => cadcraft_arch::paint::frame_material(model, *opening).map(|m| ref_def(model, &m)),
        Surface::Path(id) => cadcraft_arch::paint::path_material(model, *id).map(|m| ground_def(crate::site::path_colour(m), 0.9)),
        _ => None,
    };
    found.unwrap_or_else(|| MaterialDef { base_color: default_colour(part_name(surface)), ..Default::default() })
}

fn ground_def([r, g, b]: [f32; 3], roughness: f32) -> MaterialDef {
    MaterialDef { base_color: [r, g, b, 1.0], roughness, ..Default::default() }
}

/// Where the ground's pictures start: at the terrain's corner, moved to a whole number of repeats
/// from the plan's origin, so that a picture lies the same on the terrain and on its paths.
fn ground_origin(model: &ArchModel, tile: [f32; 2]) -> [f64; 2] {
    let boundary = model.terrain.as_ref().map_or(&[][..], |t| &t.boundary);
    let least = |of: fn(&cadcraft_geom::Vec2) -> f64| boundary.iter().map(of).filter(|v| v.is_finite()).reduce(f64::min).unwrap_or(0.0);
    let start = |at: f64, tile: f32| {
        let tile = if tile.is_finite() && tile > 0.0 { f64::from(tile) } else { 1.0 };
        (at / tile).floor() * tile
    };
    [start(least(|p| p.x), tile[0]), start(least(|p| p.y), tile[1])]
}

/// The paints of the terrain and its paths and how their pictures lie: what the ground's meshes are
/// made from besides the site.
pub(crate) fn ground_paints(model: &ArchModel) -> Vec<(String, Paint, Option<Lay>)> {
    const GROUND: &str = "terrain/";
    let on_ground = model.paints.range(GROUND.to_string()..).take_while(|(k, _)| k.starts_with(GROUND));
    on_ground.map(|(k, p)| (k.clone(), p.clone(), Surface::parse(k).and_then(|s| lay_of(model, p, &s)))).collect()
}

/// Whether `m` shows a picture, and for a wood whether its grain runs up the picture.
pub(crate) fn pictured(model: &ArchModel, m: &MaterialRef) -> Option<Option<bool>> {
    match m {
        MaterialRef::Finish(f) => Some((*f == Finish::Wood).then_some(false)),
        MaterialRef::Colour(_) => None,
        MaterialRef::Item(id) => match model.materials.get(id) {
            Some(spec) => {
                let shown = spec.pattern.is_some() || spec.image_keys().any(|k| picture(model, k).is_some());
                let wood = matches!(spec.class.as_str(), "wood" | "laminate") && spec.pattern.is_none();
                shown.then(|| wood.then_some(spec.maps.grain_up))
            }
            None => picture(model, id).map(|_| None),
        },
    }
}

/// How the picture of `paint` lies on `surface`: in metres, along the boards of cabinet fronts for
/// a wood, from the sides of a box on furniture and fixtures. `None` when the mesh keeps its UVs:
/// it shows no picture, or its own symbol's.
fn lay_of(model: &ArchModel, paint: &Paint, surface: &Surface) -> Option<Lay> {
    let grain = match &paint.material {
        Some(m) => pictured(model, m)?,
        None => match cadcraft_arch::paint::layer_shown(model, surface) {
            Some(m) => pictured(model, &m)?,
            None => cadcraft_arch::room_finish::unpainted_finish(model, surface).map(|_| None)?,
        },
    };
    let boards = |up: bool| grain.map_or(Lay::Faces, |picture_up| Lay::Boards { up, picture_up });
    Some(match surface {
        Surface::Cabinet { part: CabinetPart::Front | CabinetPart::Counter | CabinetPart::Frame, .. }
        | Surface::Countertop(_)
        | Surface::Casing(_)
        | Surface::Opening { part: OpeningPart::Frame, .. }
        | Surface::RoofPart { part: RoofPart::Timber, .. } => boards(false),
        Surface::Opening { part: OpeningPart::Leaf, .. } => boards(true),
        // Round the corners of the roof.
        Surface::RoofPart { part: RoofPart::Fascia | RoofPart::Rake | RoofPart::Soffit, .. } => {
            grain.map_or(Lay::Faces, |picture_up| Lay::Run { picture_up })
        }
        Surface::Cabinet { part: CabinetPart::Crown | CabinetPart::LightRail, .. } | Surface::RoomMolding { .. } | Surface::MoldingLine(_) => {
            Lay::Run { picture_up: grain == Some(true) }
        }
        Surface::Cabinet { part: CabinetPart::Carcass, .. } => boards(true),
        Surface::Cabinet { cabinet, part: CabinetPart::Pull } => {
            Lay::Box { rotation: model.cabinets.iter().find(|c| c.id == *cabinet).map_or(0.0, |c| c.rotation) }
        }
        Surface::Terrain | Surface::Path(_) => {
            Lay::Ground { origin: ground_origin(model, paint.material.as_ref().map_or(TILE_DEFAULT, |m| ref_def(model, m).tile)) }
        }
        Surface::Fixture(id) => Lay::Box { rotation: model.fixtures.iter().find(|f| f.id == *id).map_or(0.0, |f| f.rotation) },
        Surface::Furnishing { furnishing, .. } => {
            Lay::Box { rotation: model.furnishings.iter().find(|f| f.id == *furnishing).map_or(0.0, |f| f.rotation) }
        }
        Surface::WallSide { .. }
        | Surface::RoomFloor(_)
        | Surface::RoomCeiling(_)
        | Surface::Roof(_)
        | Surface::RoofPart { part: RoofPart::Gutter, .. }
        | Surface::Backsplash(_)
        | Surface::Electrical(_) => Lay::Faces,
    })
}

/// The horizon plane `mesh` in the terrain's paint, its picture lying as on the terrain.
pub(crate) fn painted_horizon(model: &ArchModel, mesh: Mesh) -> Mesh {
    match model.paints.get(&Surface::Terrain.key()) {
        Some(paint) => painted(model, paint, &Surface::Terrain, mesh),
        None => mesh,
    }
}

/// `mesh` as the painted mesh of `surface`, its picture laid out in metres.
fn painted(model: &ArchModel, paint: &Paint, surface: &Surface, mesh: Mesh) -> Mesh {
    let mut out = match lay_of(model, paint, surface) {
        Some(lay) => lay_uvs(&mesh, lay),
        None => mesh,
    };
    out.material = format!("paint:{}", surface.key());
    out
}

/// Lay out the picture of a board, a piece of trim or a cast skin that names its own material. Its UVs run along its
/// grain, in metres, which is how a wood lies; anything else lies upright on every face.
pub(crate) fn lay_board(model: &ArchModel, mesh: &mut Mesh) {
    let material = mesh.material.split_once(':').and_then(|(_, name)| MaterialRef::parse(name));
    match material.and_then(|m| pictured(model, &m)) {
        None => {}
        Some(None) => *mesh = lay_uvs(mesh, Lay::Faces),
        Some(Some(picture_up)) if mesh.material.contains("-molding:") => *mesh = lay_uvs(mesh, Lay::Run { picture_up }),
        // The parts of a post, and the wedge of a keystone, lie as the post does.
        Some(Some(picture_up)) if mesh.material.starts_with("column-") || mesh.material.contains("-key:") => {
            *mesh = lay_uvs(mesh, Lay::Boards { up: false, picture_up })
        }
        Some(Some(picture_up)) => {
            crate::uv::unmirror(mesh);
            if picture_up {
                // The picture's own grain runs up it: a quarter turn.
                mesh.uvs.iter_mut().for_each(|uv| *uv = [uv[1], -uv[0]]);
            }
        }
    }
}

/// Lay out the picture of a post, a beam, a soffit or a niche back that names its own material.
fn lay_own_material(model: &ArchModel, mesh: &mut Mesh) {
    let Some((part, name)) = mesh.material.split_once(':') else { return };
    if crate::boards::is_ours(part) {
        return lay_board(model, mesh);
    }
    let (material, board) = match part {
        "column" | "girder" => (MaterialRef::parse(name), true),
        "soffit-box" | crate::wall_faces::FACE => (MaterialRef::parse(name), false),
        "niche-back" => {
            let of = name.strip_prefix('o').and_then(|n| n.parse::<u32>().ok());
            let opening = model.openings.iter().find(|o| Some(o.id.0) == of);
            (opening.and_then(|o| o.material.as_deref()).and_then(MaterialRef::parse), false)
        }
        _ => return,
    };
    let Some(grain) = material.and_then(|m| pictured(model, &m)) else { return };
    let lay = grain.filter(|_| board).map_or(Lay::Faces, |picture_up| Lay::Boards { up: false, picture_up });
    *mesh = lay_uvs(mesh, lay);
}

/// Split `side` of `wall` out of `mesh` when that side is painted, pushing the paint mesh to
/// `out`; returns the rest.
/// The side of `wall` a mesh on one of its faces is on.
fn side_with(wall: &cadcraft_doc::arch::Wall, mesh: &Mesh) -> Side {
    let left = (wall.end - wall.start).perp();
    let across = |p: &[f32; 3]| (cadcraft_geom::Vec2::new(f64::from(p[0]), f64::from(p[1])) - wall.start).dot(left);
    if mesh.positions.iter().map(across).sum::<f64>() > 0.0 { Side::Left } else { Side::Right }
}

fn paint_side(model: &ArchModel, wall: &cadcraft_doc::arch::Wall, mesh: Mesh, side: Side, out: &mut Vec<Mesh>) -> Mesh {
    let surface = Surface::WallSide { wall: wall.id, side };
    let Some(paint) = model.paints.get(&surface.key()) else {
        return mesh;
    };
    let (part, rest) = finish::split_side(wall, &mesh, side);
    if part.indices.is_empty() || rest.indices.len() == mesh.indices.len() {
        return mesh;
    }
    // A split side always has its own vertices and UVs, whatever it shows.
    let part = if lay_of(model, paint, &surface).is_some() { part } else { lay_uvs(&part, Lay::Faces) };
    out.push(painted(model, paint, &surface, part));
    rest
}

/// The paintable part of a roof's edges the mesh material `m` names.
pub fn roof_part(m: &str) -> Option<RoofPart> {
    match m {
        "fascia" | "fascia-edge" | "fascia-returns" => Some(RoofPart::Fascia),
        "fascia-rake" => Some(RoofPart::Rake),
        "soffit" | "fascia-deck" => Some(RoofPart::Soffit),
        "fascia-gutter" => Some(RoofPart::Gutter),
        "fascia-tails" | "fascia-timber" => Some(RoofPart::Timber),
        _ => None,
    }
}

/// The paintable part of a door, a window or a garage door the mesh material `m` names, besides its
/// casing. A frame carries its own material after a colon.
pub fn opening_part(m: &str) -> Option<OpeningPart> {
    let rest = ["door-", "window-", "garage-"].iter().find_map(|p| m.strip_prefix(p))?;
    let rest = rest.split(':').next().unwrap_or(rest);
    let is = |part: &str| rest == part || rest.strip_prefix(part).is_some_and(|r| r.starts_with('-'));
    if rest == "leaf" {
        Some(OpeningPart::Leaf)
    } else if !rest.ends_with("-dormer") && ["frame", "sash", "mullion", "grille"].into_iter().any(is) {
        Some(OpeningPart::Frame)
    } else {
        None
    }
}

/// The surface a non-wall mesh shows.
fn surface_of(mesh: &Mesh) -> Option<Surface> {
    let id = mesh.object;
    let m = mesh.material.as_str();
    let kind = |p: &str| m == p || m.strip_prefix(p).is_some_and(|r| r.starts_with('-'));
    if kind("floor") || m == "slab" {
        Some(Surface::RoomFloor(id))
    } else if m == "ceiling" {
        Some(Surface::RoomCeiling(id))
    } else if kind("roof") {
        Some(Surface::Roof(id))
    } else if let Some(part) = roof_part(m) {
        Some(Surface::RoofPart { roof: id, part })
    } else if m == "cabinet-box" {
        Some(Surface::Cabinet { cabinet: id, part: CabinetPart::Carcass })
    } else if m == "cabinet-front" {
        Some(Surface::Cabinet { cabinet: id, part: CabinetPart::Front })
    } else if m == "cabinet-crown" {
        Some(Surface::Cabinet { cabinet: id, part: CabinetPart::Crown })
    } else if m == "cabinet-lightrail" {
        Some(Surface::Cabinet { cabinet: id, part: CabinetPart::LightRail })
    } else if m == "cabinet-frame" {
        Some(Surface::Cabinet { cabinet: id, part: CabinetPart::Frame })
    } else if let Some(rest) = m.strip_prefix("molding-room-") {
        let kind = rest.split('-').next().and_then(MoldingKind::parse)?;
        Some(Surface::RoomMolding { room: id, kind })
    } else if m == "molding-line" {
        Some(Surface::MoldingLine(id))
    } else if m == "terrain" {
        Some(Surface::Terrain)
    } else if m.starts_with("path-") {
        Some(Surface::Path(id.0))
    } else if m.strip_prefix("door-").or_else(|| m.strip_prefix("window-")).is_some_and(|r| r == "casing" || r.starts_with("casing-")) {
        Some(Surface::Casing(id))
    } else if let Some(part) = opening_part(m) {
        Some(Surface::Opening { opening: id, part })
    } else if m == "backsplash" {
        Some(Surface::Backsplash(id))
    } else if m == "countertop" || m == "countertop-waterfall" {
        Some(Surface::Countertop(id))
    } else if m == "counter" {
        Some(Surface::Cabinet { cabinet: id, part: CabinetPart::Counter })
    } else if m.starts_with("pull:") {
        Some(Surface::Cabinet { cabinet: id, part: CabinetPart::Pull })
    } else if m.starts_with("fixture-") {
        Some(Surface::Fixture(id))
    } else if m.starts_with("electrical:") {
        // The device plate; jacks and levers keep their own materials.
        Some(Surface::Electrical(id))
    } else if let Some(rest) = m.strip_prefix("sym:") {
        let part = rest.rsplit(':').next()?.parse::<u32>().ok()?;
        Some(Surface::Furnishing { furnishing: id, part })
    } else {
        None
    }
}

/// Split out or rename the painted surfaces among one part's `meshes` as `paint:<surface key>`
/// meshes, with their pictures laid out in metres. Meshes without a paint are untouched, but for the
/// posts, beams, soffits and niches that name their own material.
pub fn apply(model: &ArchModel, meshes: &mut Vec<Mesh>) {
    meshes.iter_mut().for_each(|m| lay_own_material(model, m));
    if model.paints.is_empty() {
        return;
    }
    let mut out: Vec<Mesh> = Vec::with_capacity(meshes.len());
    for mesh in std::mem::take(meshes) {
        let wall = model.walls.iter().find(|w| w.id == mesh.object);
        // A curved wall is painted as its straight twin, before it is bent.
        let twin = wall.and_then(crate::bend::twin);
        let wall = twin.as_ref().or(wall);
        match wall {
            Some(wall) if mesh.material == "wall" => {
                let rest = paint_side(model, wall, mesh, Side::Left, &mut out);
                let rest = paint_side(model, wall, rest, Side::Right, &mut out);
                out.push(rest);
            }
            Some(wall) if mesh.material.starts_with("wall-") => {
                // The finish's exterior face: the paint of that side replaces it.
                let surface = Surface::WallSide { wall: wall.id, side: side_with(wall, &mesh) };
                out.push(match model.paints.get(&surface.key()) {
                    Some(paint) => painted(model, paint, &surface, mesh),
                    None => mesh,
                });
            }
            _ => {
                let surface = surface_of(&mesh);
                // A countertop's meshes keep their names under a paint without a material or a tint.
                let says = |p: &&Paint| !matches!(surface, Some(Surface::Countertop(_))) || p.material.is_some() || p.tint.is_some();
                let paint = surface.as_ref().and_then(|s| model.paints.get(&s.key())).filter(says);
                out.push(match surface.as_ref().zip(paint) {
                    Some((surface, paint)) => painted(model, paint, surface, mesh),
                    None => mesh,
                });
            }
        }
    }
    *meshes = out;
}

/// Put the images `def` names into `scene`: a finish's made here, a tile pattern's drawn, a
/// picture of the drawing as it is stored.
pub(crate) fn add_images(model: &ArchModel, scene: &mut Scene3d, def: &MaterialDef) {
    let keys = [&def.texture, &def.normal_texture, &def.roughness_texture, &def.metallic_texture, &def.occlusion_texture];
    for key in keys.into_iter().flatten() {
        if scene.textures.contains_key(key) || scene.image_files.contains_key(key) {
            continue;
        }
        if let Some(name) = key.strip_prefix("finish:") {
            let made = match name.strip_suffix(":normal") {
                Some(base) => Finish::parse(base).map(crate::texture::normal_map),
                None => Finish::parse(name).map(texture),
            };
            if let Some(t) = made {
                scene.textures.insert(key.clone(), ImageRgba::new(t.width, t.height, t.rgba));
            }
        } else if let Some(hash) = key.strip_prefix("pattern:") {
            if let Some(p) = model.materials.values().filter_map(|s| s.pattern.as_ref()).find(|p| pattern_key(p) == hash) {
                scene.textures.insert(key.clone(), pattern_image(p));
            }
        } else {
            let id = key.strip_prefix("item:").unwrap_or(key);
            // A normal map stored under another name shows under it with `:normal` after it.
            let bare = id.strip_suffix(":normal").unwrap_or(id);
            for id in [id, bare] {
                if let Some(f) = model.image_files.get(id).filter(|f| f.is_valid()) {
                    scene.image_files.insert(key.clone(), f.clone());
                    break;
                } else if let Some(img) = model.images.get(id) {
                    scene.textures.insert(key.clone(), img.clone());
                    break;
                }
            }
        }
    }
}

/// What `surface` shows: its paint with the tint in it, else its own material.
pub(crate) fn surface_def(model: &ArchModel, scene: Option<&Scene3d>, surface: &Surface) -> MaterialDef {
    let paint = model.paints.get(&surface.key());
    let mut def = match paint.and_then(|p| p.material.as_ref()) {
        Some(m) => ref_def(model, m),
        None => unpainted_def(model, scene, surface),
    };
    if let Some(t) = paint.and_then(|p| p.tint) {
        let l = srgb_to_linear(t);
        def.base_color = [def.base_color[0] * l[0], def.base_color[1] * l[1], def.base_color[2] * l[2], def.base_color[3]];
        if def.texture.is_some() {
            def.mean_color = [def.mean_color[0] * l[0], def.mean_color[1] * l[1], def.mean_color[2] * l[2], def.mean_color[3]];
        }
        def.tint = Some(t);
    }
    def
}

/// Add the [`MaterialDef`] (and images) of every `paint:` mesh in `scene`.
pub fn materials(model: &ArchModel, scene: &mut Scene3d) {
    let meshes = scene.meshes.iter().chain(&scene.horizon);
    let mut names: Vec<String> = meshes.filter(|m| m.material.starts_with("paint:")).map(|m| m.material.clone()).collect();
    names.sort_unstable();
    names.dedup();
    for name in names {
        let Some(surface) = name.strip_prefix("paint:").and_then(Surface::parse) else {
            continue;
        };
        if !model.paints.contains_key(&surface.key()) {
            continue;
        }
        let def = surface_def(model, Some(scene), &surface);
        add_images(model, scene, &def);
        scene.materials.insert(name, def);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cadcraft_doc::ArchId;
    use cadcraft_doc::arch::TilePattern;
    use cadcraft_doc::arch::{Cabinet, Fixture, Furnishing, Roof, RoofPlane, Room, SymbolMesh, SymbolPart, Wall};
    use cadcraft_geom::Vec2;

    fn ring(finish: Option<Finish>) -> ArchModel {
        let pts = [(0.0, 0.0), (6.0, 0.0), (6.0, 4.0), (0.0, 4.0)];
        let mut model = ArchModel::default();
        for i in 0..4usize {
            let (a, b) = (pts[i], pts[(i + 1) % 4]);
            model.walls.push(Wall {
                id: ArchId(i as u32),
                start: Vec2::new(a.0, a.1),
                end: Vec2::new(b.0, b.1),
                thickness: 0.2,
                height: 2.4,
                finish,
                ..Default::default()
            });
        }
        model
    }

    fn paint(model: &mut ArchModel, key: &str, material: Option<MaterialRef>, tint: Option<[u8; 3]>) {
        let mut p = Paint::default();
        p.material = material;
        p.tint = tint;
        model.paints.insert(key.to_string(), p);
    }

    #[test]
    fn unpainted_scene_is_unchanged() {
        let model = ring(None);
        let scene = Scene3d::build(&model);
        let mut meshes = scene.meshes.clone();
        apply(&model, &mut meshes);
        assert_eq!(meshes.len(), scene.meshes.len());
        for (a, b) in meshes.iter().zip(&scene.meshes) {
            assert_eq!((&a.material, &a.indices, &a.positions), (&b.material, &b.indices, &b.positions));
        }
        assert!(scene.meshes.iter().all(|m| m.material == "wall"));
        assert!(scene.materials.is_empty());
    }

    #[test]
    fn a_painted_wall_side_is_its_own_mesh() {
        let plain = Scene3d::build(&ring(None));
        let whole: usize = plain.meshes.iter().filter(|m| m.object == ArchId(0)).map(|m| m.indices.len()).sum();
        let mut model = ring(None);
        paint(&mut model, "wall/w0/right", Some(MaterialRef::Colour([200, 50, 50])), None);
        let scene = Scene3d::build(&model);
        let painted = scene.meshes.iter().find(|m| m.material == "paint:wall/w0/right").expect("paint mesh");
        assert!(!painted.indices.is_empty());
        assert_eq!(painted.uvs.len(), painted.positions.len());
        let total: usize = scene.meshes.iter().filter(|m| m.object == ArchId(0)).map(|m| m.indices.len()).sum();
        assert_eq!(total, whole);
        assert!(scene.meshes.iter().any(|m| m.object == ArchId(0) && m.material == "wall"));
        assert!(scene.meshes.iter().all(|m| crate::probe::part_of(m) == "wall" || m.object != ArchId(0)));
    }

    #[test]
    fn both_sides_of_a_partition_paint_apart() {
        let mut model = ring(None);
        paint(&mut model, "wall/w0/left", Some(MaterialRef::Colour([50, 200, 50])), None);
        paint(&mut model, "wall/w0/right", Some(MaterialRef::Colour([200, 50, 200])), None);
        let scene = Scene3d::build(&model);
        let left = scene.meshes.iter().find(|m| m.material == "paint:wall/w0/left").expect("left");
        let right = scene.meshes.iter().find(|m| m.material == "paint:wall/w0/right").expect("right");
        assert!(!left.indices.is_empty() && !right.indices.is_empty());
        // Opposite sides: the normals point opposite ways in y (the wall runs along +x).
        let ny = |m: &Mesh| m.normals.first().map_or(0.0, |n| n[1]);
        assert!(ny(left) * ny(right) < 0.0);
    }

    #[test]
    fn a_painted_exterior_replaces_the_finish_face() {
        let mut model = ring(Some(Finish::Brick));
        paint(&mut model, "wall/w0/right", None, None);
        let scene = Scene3d::build(&model);
        assert!(scene.meshes.iter().any(|m| m.object == ArchId(0) && m.material == "paint:wall/w0/right"));
        assert!(!scene.meshes.iter().any(|m| m.object == ArchId(0) && m.material == "wall-brick"));
        assert!(scene.meshes.iter().any(|m| m.object == ArchId(1) && m.material == "wall-brick"));
        // Unpainted material of a finished exterior is the finish's.
        let def = scene.materials.get("paint:wall/w0/right").expect("def");
        assert_eq!(def.texture.as_deref(), Some("finish:brick"));
        assert!(scene.textures.contains_key("finish:brick"));
    }

    #[test]
    fn painted_floor_ceiling_roof_cabinet_and_furnishing_parts_are_renamed() {
        let mut model = ArchModel::default();
        model.rooms.push(Room {
            id: ArchId(0),
            polygon: vec![Vec2::new(0.0, 0.0), Vec2::new(4.0, 0.0), Vec2::new(4.0, 3.0), Vec2::new(0.0, 3.0)],
            ..Default::default()
        });
        let plane = RoofPlane {
            ring: vec![Vec2::new(0.0, 0.0), Vec2::new(6.0, 0.0), Vec2::new(6.0, 3.0), Vec2::new(0.0, 3.0)],
            slope: 0.5,
            thickness: 0.2,
            eave_z: 2.4,
            fascia_depth: 0.1,
            soffit_depth: 0.1,
            base_edge: [0.0, 0.0, 6.0, 0.0],
            ..Default::default()
        };
        model.roofs.push(Roof { id: ArchId(0), planes: vec![plane], ..Default::default() });
        model.cabinets.push(Cabinet { id: ArchId(0), ..Default::default() });
        model.fixtures.push(Fixture { id: ArchId(0), ..Default::default() });
        let part = SymbolPart {
            name: "part".to_string(),
            positions: vec![[-0.25, -0.25, 0.0], [0.25, -0.25, 0.0], [0.25, 0.25, 0.5], [-0.25, 0.25, 0.5]],
            normals: vec![[0.0, 0.0, 1.0]; 4],
            indices: vec![0, 1, 2, 0, 2, 3],
            base_color: [0.5, 0.5, 0.5, 1.0],
            metallic: 0.0,
            roughness: 0.8,
            ..Default::default()
        };
        let mut sym = SymbolMesh::default();
        sym.key = "0123456789abcdef".to_string();
        sym.parts = vec![part];
        model.symbols.insert("0123456789abcdef".to_string(), sym);
        model.furnishings.push(Furnishing {
            id: ArchId(0),
            item: "test".to_string(),
            symbol: "0123456789abcdef".to_string(),
            at: [2.0, 1.5],
            size: [0.5, 0.5, 0.5],
            ..Default::default()
        });
        let keys = ["room/r0/floor", "room/r0/ceiling", "roof/r0", "cabinet/cb0/carcass", "fixture/fx0", "furnishing/f0/0"];
        let before = Scene3d::build(&model);
        for k in keys {
            paint(&mut model, k, None, None);
        }
        let scene = Scene3d::build(&model);
        for k in keys {
            let name = format!("paint:{k}");
            let had = before.meshes.iter().any(|m| surface_of(m).is_some_and(|s| s.key() == k));
            assert_eq!(scene.meshes.iter().any(|m| m.material == name), had, "{name}");
        }
        assert!(before.meshes.iter().any(|m| surface_of(m).is_some_and(|s| s.key() == "furnishing/f0/0")));
        assert!(before.meshes.iter().any(|m| surface_of(m).is_some_and(|s| s.key() == "room/r0/floor")));
        assert!(before.meshes.iter().any(|m| surface_of(m).is_some_and(|s| s.key() == "roof/r0")));
        // Same meshes, only renamed.
        assert_eq!(scene.meshes.len(), before.meshes.len());
        // The furnishing part keeps its symbol material.
        let def = scene.materials.get("paint:furnishing/f0/0").expect("def");
        assert_eq!(def.base_color, [0.5, 0.5, 0.5, 1.0]);
    }

    #[test]
    fn paint_materials_carry_texture_tile_and_tint() {
        let mut model = ring(None);
        paint(&mut model, "wall/w0/right", Some(MaterialRef::Finish(Finish::Siding)), Some([255, 200, 200]));
        let scene = Scene3d::build(&model);
        let def = scene.materials.get("paint:wall/w0/right").expect("def");
        assert_eq!(def.texture.as_deref(), Some("finish:siding"));
        assert_eq!(def.tint, Some([255, 200, 200]));
        let t = texture(Finish::Siding);
        assert_eq!(def.tile, [t.tile[0] as f32, t.tile[1] as f32]);
        let (m, l) = (mean_linear(&t), srgb_to_linear([255, 200, 200]));
        for c in 0..3 {
            assert!((def.base_color[c] - l[c]).abs() < 1e-6);
            assert!((def.mean_color[c] - m[c] * l[c]).abs() < 1e-6);
        }
        assert!(scene.textures.contains_key("finish:siding"));
    }

    #[test]
    fn a_tint_only_paint_keeps_the_texture() {
        let mut model = ring(Some(Finish::Brick));
        paint(&mut model, "wall/w0/right", None, Some([100, 100, 200]));
        let scene = Scene3d::build(&model);
        let def = scene.materials.get("paint:wall/w0/right").expect("def");
        assert_eq!(def.texture.as_deref(), Some("finish:brick"));
        assert_eq!(def.tint, Some([100, 100, 200]));
        let m = mean_linear(&texture(Finish::Brick));
        assert!((def.mean_color[0] - m[0] * srgb_to_linear([100, 100, 200])[0]).abs() < 1e-6);
        // Without a finish the tint multiplies the default wall colour.
        let mut bare = ring(None);
        paint(&mut bare, "wall/w0/left", None, Some([100, 100, 200]));
        let scene = Scene3d::build(&bare);
        let def = scene.materials.get("paint:wall/w0/left").expect("def");
        assert!(def.texture.is_none());
        assert!((def.base_color[0] - default_colour("wall")[0] * srgb_to_linear([100, 100, 200])[0]).abs() < 1e-6);
    }

    #[test]
    fn colour_paint_is_untextured() {
        let mut model = ring(Some(Finish::Brick));
        paint(&mut model, "wall/w0/right", Some(MaterialRef::Colour([255, 0, 0])), None);
        let scene = Scene3d::build(&model);
        let def = scene.materials.get("paint:wall/w0/right").expect("def");
        assert!(def.texture.is_none());
        assert_eq!(def.base_color, [1.0, 0.0, 0.0, 1.0]);
        assert_eq!(def.tile, [1.0, 1.0]);
    }

    #[test]
    fn a_paint_with_no_material_and_no_tint_still_renames() {
        let mut model = ring(None);
        let key = "wall/w0/right";
        model.paints.insert(key.to_string(), Paint::default());
        let scene = Scene3d::build(&model);
        assert!(scene.meshes.iter().any(|m| m.material == format!("paint:{key}")));
        let def = scene.materials.get(&format!("paint:{key}")).expect("def");
        assert_eq!(def.base_color, default_colour("wall"));
        assert!(def.texture.is_none());
        assert!(def.tint.is_none());
    }

    #[test]
    fn an_item_paint_with_missing_image_uses_grey() {
        let mut model = ring(None);
        paint(&mut model, "wall/w0/right", Some(MaterialRef::Item("nonexistent".to_string())), None);
        let scene = Scene3d::build(&model);
        let def = scene.materials.get("paint:wall/w0/right").expect("def");
        assert_eq!(def.base_color, [0.5, 0.5, 0.5, 1.0]);
        assert!(def.texture.is_none());
    }

    #[test]
    fn an_item_paint_with_image_uses_the_image() {
        let mut model = ring(None);
        let mut img = ImageRgba::default();
        img.width = 4;
        img.height = 4;
        img.rgba = std::iter::repeat([255u8, 0, 0, 255]).take(16).flatten().collect();
        model.images.insert("oak".to_string(), img);
        paint(&mut model, "wall/w0/right", Some(MaterialRef::Item("oak".to_string())), None);
        let scene = Scene3d::build(&model);
        let def = scene.materials.get("paint:wall/w0/right").expect("def");
        assert_eq!(def.texture.as_deref(), Some("item:oak"));
        assert!(scene.textures.contains_key("item:oak"));
        let c = srgb_to_linear([255, 0, 0]);
        assert_eq!(def.mean_color, [c[0], c[1], c[2], 1.0]);
    }

    #[test]
    fn painted_item_base_colour_is_white() {
        let mut model = ring(None);
        let mut img = ImageRgba::default();
        img.width = 4;
        img.height = 4;
        img.rgba = std::iter::repeat([90u8, 50, 20, 255]).take(16).flatten().collect();
        model.images.insert("oak".to_string(), img);
        paint(&mut model, "wall/w0/right", Some(MaterialRef::Item("oak".to_string())), None);
        paint(&mut model, "wall/w0/left", Some(MaterialRef::Finish(Finish::Brick)), None);
        let scene = Scene3d::build(&model);
        for key in ["paint:wall/w0/right", "paint:wall/w0/left"] {
            let def = scene.materials.get(key).expect("def");
            assert!(def.texture.is_some());
            assert_eq!(def.base_color, [1.0; 4], "{key}");
        }
    }

    #[test]
    fn painted_item_keeps_its_mean_colour() {
        let mut model = ring(None);
        let mut img = ImageRgba::default();
        img.width = 4;
        img.height = 4;
        img.rgba = std::iter::repeat([90u8, 50, 20, 255]).take(16).flatten().collect();
        model.images.insert("oak".to_string(), img);
        paint(&mut model, "wall/w0/right", Some(MaterialRef::Item("oak".to_string())), None);
        let scene = Scene3d::build(&model);
        let def = scene.materials.get("paint:wall/w0/right").expect("def");
        let c = srgb_to_linear([90, 50, 20]);
        for k in 0..3 {
            assert!((def.mean_color[k] - c[k]).abs() < 1e-3);
            assert!(def.mean_color[k] < 1.0);
        }
    }

    #[test]
    fn backsplash_default_differs_from_the_wall() {
        let (b, w) = (default_colour("backsplash"), default_colour("wall"));
        assert!((0..3).any(|k| (b[k] - w[k]).abs() >= 0.12));
    }

    #[test]
    fn a_zero_length_wall_paints_without_crashing() {
        let mut model = ArchModel::default();
        model.walls.push(Wall {
            id: ArchId(0),
            start: Vec2::new(0.0, 0.0),
            end: Vec2::new(0.0, 0.0),
            thickness: 0.2,
            height: 2.4,
            ..Default::default()
        });
        paint(&mut model, "wall/w0/right", Some(MaterialRef::Colour([200, 50, 50])), None);
        let scene = Scene3d::build(&model);
        // Should not crash; the wall has no geometry so no paint mesh is produced
        assert!(scene.meshes.iter().all(|m| m.object != ArchId(0) || m.material != "paint:wall/w0/right"));
    }

    #[test]
    fn a_wall_with_nan_coordinates_does_not_crash() {
        let mut model = ArchModel::default();
        model.walls.push(Wall {
            id: ArchId(0),
            start: Vec2::new(f64::NAN, 0.0),
            end: Vec2::new(6.0, 0.0),
            thickness: 0.2,
            height: 2.4,
            ..Default::default()
        });
        paint(&mut model, "wall/w0/right", Some(MaterialRef::Colour([200, 50, 50])), None);
        let scene = Scene3d::build(&model);
        // Should not crash
        assert!(scene.meshes.iter().all(|m| m.object != ArchId(0) || m.material != "paint:wall/w0/right"));
    }

    #[test]
    fn finish_def_sets_normal_texture_for_every_finish() {
        for f in Finish::ALL {
            let def = finish_def(f);
            let expected = format!("finish:{}:normal", f.name());
            assert_eq!(def.normal_texture.as_deref(), Some(expected.as_str()), "{f:?}");
            assert_eq!(def.normal_scale, 1.0);
        }
    }

    fn red_image() -> ImageRgba {
        let mut img = ImageRgba::default();
        img.width = 4;
        img.height = 4;
        img.rgba = std::iter::repeat([255u8, 0, 0, 255]).take(16).flatten().collect();
        img
    }

    #[test]
    fn spec_material_sets_roughness_metalness_and_alpha() {
        let mut model = ArchModel::default();
        let spec = MaterialSpec { colour: [200, 50, 50], roughness: 0.2, metalness: 0.9, transparency: 0.4, ..Default::default() };
        model.materials.insert("glass".to_string(), spec);
        let def = ref_def(&model, &MaterialRef::Item("glass".to_string()));
        assert!((def.roughness - 0.2).abs() < 1e-6);
        assert!((def.metallic - 0.9).abs() < 1e-6);
        assert!((def.base_color[3] - 0.6).abs() < 1e-6);
        let l = srgb_to_linear([200, 50, 50]);
        assert!((def.base_color[0] - l[0]).abs() < 1e-6);
        assert!(def.texture.is_none());
    }

    #[test]
    fn spec_with_pattern_uses_the_generated_texture_and_repeat() {
        let mut model = ring(None);
        let pattern = TilePattern { tile: [0.3, 0.3], colours: vec![[200, 30, 30], [30, 30, 200]], ..Default::default() };
        let key = format!("pattern:{}", pattern_key(&pattern));
        let repeat = pattern.repeat();
        model.materials.insert("tiles".to_string(), MaterialSpec { pattern: Some(pattern), ..Default::default() });
        let def = ref_def(&model, &MaterialRef::Item("tiles".to_string()));
        assert_eq!(def.texture.as_deref(), Some(key.as_str()));
        assert_eq!(def.base_color[..3], [1.0; 3]);
        assert!((f64::from(def.tile[0]) - repeat[0]).abs() < 1e-5 && (f64::from(def.tile[1]) - repeat[1]).abs() < 1e-5);
        paint(&mut model, "wall/w0/right", Some(MaterialRef::Item("tiles".to_string())), None);
        let scene = Scene3d::build(&model);
        assert_eq!(scene.materials.get("paint:wall/w0/right").and_then(|d| d.texture.as_deref()), Some(key.as_str()));
        assert!(scene.textures.get(&key).is_some_and(|i| i.is_valid()));
    }

    #[test]
    fn spec_texture_uses_its_real_world_size() {
        let mut model = ArchModel::default();
        model.images.insert("oak".to_string(), red_image());
        let spec = MaterialSpec { texture: Some("oak".to_string()), size: [0.5, 2.0], ..Default::default() };
        model.materials.insert("wood".to_string(), spec);
        let def = ref_def(&model, &MaterialRef::Item("wood".to_string()));
        assert_eq!(def.texture.as_deref(), Some("item:oak"));
        assert_eq!(def.tile, [0.5, 2.0]);
        assert_eq!(def.base_color[..3], [1.0; 3]);
        let c = srgb_to_linear([255, 0, 0]);
        assert_eq!(def.mean_color[..3], c);
    }

    #[test]
    fn item_without_spec_builds_as_before() {
        let mut model = ArchModel::default();
        model.images.insert("oak".to_string(), red_image());
        let def = ref_def(&model, &MaterialRef::Item("oak".to_string()));
        assert_eq!(def.texture.as_deref(), Some("item:oak"));
        assert_eq!(def.tile, TILE_DEFAULT);
        assert_eq!(def.base_color, [1.0; 4]);
        assert_eq!(def.roughness, MaterialDef::default().roughness);
        let missing = ref_def(&model, &MaterialRef::Item("none".to_string()));
        assert_eq!(missing.base_color, [0.5, 0.5, 0.5, 1.0]);
    }

    #[test]
    fn ref_def_item_normal_map() {
        let mut model = ArchModel::default();
        let mut img = ImageRgba::default();
        img.width = 4;
        img.height = 4;
        img.rgba = std::iter::repeat([255u8, 0, 0, 255]).take(16).flatten().collect();
        model.images.insert("oak".to_string(), img.clone());
        let mut normal = ImageRgba::default();
        normal.width = 4;
        normal.height = 4;
        normal.rgba = std::iter::repeat([128u8, 128, 255, 255]).take(16).flatten().collect();
        model.images.insert("oak:normal".to_string(), normal);

        let def = ref_def(&model, &MaterialRef::Item("oak".to_string()));
        assert_eq!(def.texture.as_deref(), Some("item:oak"));
        assert_eq!(def.normal_texture.as_deref(), Some("oak:normal"));

        // Without a normal map image, normal_texture is None.
        let def2 = ref_def(&model, &MaterialRef::Item("plain".to_string()));
        assert_eq!(def2.normal_texture, None);
    }

    #[test]
    fn a_clear_and_a_glowing_spec_say_so_to_the_path_tracer() {
        let model = ArchModel::default();
        let plain = spec_def(&model, &MaterialSpec::default());
        assert!(!plain.see_through && plain.emission == 0.0 && plain.ext == Default::default());
        let clear = spec_def(&model, &MaterialSpec { transparency: 0.6, ..Default::default() });
        assert!(clear.see_through && clear.ext.thin && (clear.ext.transmission - 0.6).abs() < 1e-6);
        let glow = spec_def(&model, &MaterialSpec { colour: [128, 64, 0], glow: 800.0, ..Default::default() });
        assert_eq!((glow.emission, glow.emission_color[0], glow.emission_color[2]), (800.0, 1.0, 0.0));
        assert!(glow.emission_color[1] > 0.1 && glow.emission_color[1] < 0.4);
    }

    #[test]
    fn spec_transparency_clamps_to_zero_and_one() {
        let mut model = ArchModel::default();
        let spec_high = MaterialSpec { transparency: 1.5, ..Default::default() };
        let spec_low = MaterialSpec { transparency: -0.5, ..Default::default() };
        model.materials.insert("high".to_string(), spec_high);
        model.materials.insert("low".to_string(), spec_low);
        let def_high = ref_def(&model, &MaterialRef::Item("high".to_string()));
        let def_low = ref_def(&model, &MaterialRef::Item("low".to_string()));
        assert_eq!(def_high.base_color[3], 0.0);
        assert_eq!(def_low.base_color[3], 1.0);
    }

    #[test]
    fn spec_invalid_pattern_falls_through_to_colour() {
        let mut model = ArchModel::default();
        let pattern = TilePattern { tile: [0.0, 0.3], colours: vec![[200, 30, 30], [30, 30, 200]], ..Default::default() };
        let spec = MaterialSpec { pattern: Some(pattern), colour: [100, 150, 200], ..Default::default() };
        model.materials.insert("bad".to_string(), spec);
        let def = ref_def(&model, &MaterialRef::Item("bad".to_string()));
        assert!(def.texture.is_none());
        let l = srgb_to_linear([100, 150, 200]);
        assert_eq!(def.base_color[..3], l);
    }

    #[test]
    fn spec_invalid_texture_image_falls_through_to_colour() {
        let mut model = ArchModel::default();
        let mut img = ImageRgba::default();
        img.width = 0;
        img.height = 0;
        model.images.insert("bad".to_string(), img);
        let spec = MaterialSpec { texture: Some("bad".to_string()), colour: [50, 60, 70], ..Default::default() };
        model.materials.insert("tex".to_string(), spec);
        let def = ref_def(&model, &MaterialRef::Item("tex".to_string()));
        assert!(def.texture.is_none());
        let l = srgb_to_linear([50, 60, 70]);
        assert_eq!(def.base_color[..3], l);
    }

    #[test]
    fn spec_pattern_wins_over_texture() {
        let mut model = ArchModel::default();
        let pattern = TilePattern { tile: [0.3, 0.3], colours: vec![[200, 30, 30], [30, 30, 200]], ..Default::default() };
        let key = format!("pattern:{}", pattern_key(&pattern));
        let spec = MaterialSpec { pattern: Some(pattern), texture: Some("oak".to_string()), ..Default::default() };
        model.materials.insert("both".to_string(), spec);
        let def = ref_def(&model, &MaterialRef::Item("both".to_string()));
        assert_eq!(def.texture.as_deref(), Some(key.as_str()));
    }

    #[test]
    fn pattern_key_single_colour_is_stable() {
        let p = TilePattern { colours: vec![[200, 30, 30]], ..Default::default() };
        let (a, b) = (pattern_key(&p), pattern_key(&p));
        assert_eq!(a, b);
        assert!(!a.is_empty());
    }

    /// A device plate is its own part name, as `default_colour` and the unpainted def read it.
    #[test]
    fn a_plate_surface_names_its_part() {
        assert_eq!(part_name(&Surface::Electrical(ArchId(0))), "electrical");
        assert_eq!(part_name(&Surface::Electrical(ArchId(u32::MAX))), "electrical");
        assert_eq!(part_name(&Surface::Cabinet { cabinet: ArchId(0), part: CabinetPart::Pull }), "pull");
        assert_eq!(part_name(&Surface::Cabinet { cabinet: ArchId(0), part: CabinetPart::Counter }), "counter");
    }

    /// Without a scene an unpainted plate shows the neutral colour of its own part, never the
    /// wall's, and carries no texture.
    #[test]
    fn an_unpainted_device_plate_has_its_own_neutral_colour_without_a_scene() {
        let mut model = ArchModel::default();
        model.electrical.push(cadcraft_doc::arch::ElectricalDevice { id: ArchId(0), ..Default::default() });
        let def = unpainted_def(&model, None, &Surface::Electrical(ArchId(0)));
        assert_eq!(def.base_color, default_colour("electrical"));
        assert_eq!(def.base_color, [0.7, 0.7, 0.7, 1.0]);
        assert_ne!(def.base_color, default_colour("wall"));
        assert!(def.texture.is_none());
        assert!(def.tint.is_none());
        // A device the model does not hold falls back the same way.
        let missing = unpainted_def(&model, None, &Surface::Electrical(ArchId(9)));
        assert_eq!(missing.base_color, default_colour("electrical"));
    }

    /// How far one metre along world direction `d` moves (u, v) of the picture, over the triangle
    /// edges of mesh `name` that run along `d`; the largest of each.
    fn per_metre(scene: &Scene3d, name: &str, d: [f32; 3]) -> [f32; 2] {
        let mut best = [0.0f32; 2];
        for m in scene.meshes.iter().filter(|m| m.material == name) {
            for t in m.indices.chunks_exact(3) {
                for (a, b) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
                    let (a, b) = (a as usize, b as usize);
                    let e = [0, 1, 2].map(|k| m.positions[b][k] - m.positions[a][k]);
                    let along = e[0] * d[0] + e[1] * d[1] + e[2] * d[2];
                    let len = (e[0] * e[0] + e[1] * e[1] + e[2] * e[2]).sqrt();
                    if len < 0.05 || (len - along.abs()).abs() > 1e-5 {
                        continue;
                    }
                    for k in 0..2 {
                        best[k] = best[k].max((m.uvs[b][k] - m.uvs[a][k]).abs() / len);
                    }
                }
            }
        }
        best
    }

    #[test]
    fn wood_runs_along_doors_posts_and_countertops_at_its_real_size() {
        use cadcraft_doc::arch::{Countertop, Post};
        let mut model = ArchModel::default();
        model.images.insert("oak".to_string(), red_image());
        model
            .materials
            .insert("oak".to_string(), MaterialSpec { class: "wood".into(), texture: Some("oak".into()), size: [1.0, 1.0], ..Default::default() });
        let oak = || Some(MaterialRef::Item("oak".to_string()));
        // One door, taller than it is wide, facing along y.
        model.push_cabinet(Cabinet { width: 0.4, depth: 0.6, height: 0.9, doors: 1, drawers: 0, ..Default::default() });
        model.push_countertop(Countertop {
            polygon: [[2.0, 0.0], [5.0, 0.0], [5.0, 0.6], [2.0, 0.6]].map(|p| Vec2::new(p[0], p[1])).to_vec(),
            ..Default::default()
        });
        model.push_post(Post { material: Some("item:oak".into()), ..Default::default() });
        paint(&mut model, "cabinet/cb0/front", oak(), None);
        paint(&mut model, "countertop/ct0", oak(), None);
        let scene = Scene3d::build(&model);
        let near = |a: [f32; 2], b: [f32; 2]| (a[0] - b[0]).abs() < 0.01 && (a[1] - b[1]).abs() < 0.01;
        let up = per_metre(&scene, "paint:cabinet/cb0/front", [0.0, 0.0, 1.0]);
        assert!(near(up, [1.0, 0.0]), "a door's grain stands up: {up:?}");
        let along = per_metre(&scene, "paint:countertop/ct0", [1.0, 0.0, 0.0]);
        assert!(near(along, [1.0, 0.0]), "a countertop's grain runs along it: {along:?}");
        let post = scene.meshes.iter().find(|m| m.material.starts_with("column:")).map(|m| m.material.clone()).expect("a post");
        let up = per_metre(&scene, &post, [0.0, 0.0, 1.0]);
        assert!(near(up, [1.0, 0.0]), "a post's grain stands up: {up:?}");
        assert!(scene.image("item:oak").is_some());
    }

    #[test]
    fn furniture_without_uvs_takes_a_picture_at_its_real_size() {
        let mut model = ArchModel::default();
        model.images.insert("tweed".to_string(), red_image());
        model.materials.insert("tweed".to_string(), MaterialSpec { texture: Some("tweed".into()), size: [0.25, 0.25], ..Default::default() });
        // A 1 m cube of a symbol 0.5 m wide, no UVs, turned 30 degrees.
        let mut cube = Mesh::new("cube", ArchId(0));
        cube.push_prism(&[[-0.25, -0.25], [0.25, -0.25], [0.25, 0.25], [-0.25, 0.25]].map(|p| Vec2::new(p[0], p[1])), 0.0, 0.5);
        let part = SymbolPart { positions: cube.positions.into(), normals: cube.normals.into(), indices: cube.indices.into(), ..Default::default() };
        model.symbols.insert("cube".into(), SymbolMesh { key: "cube".into(), parts: vec![part], ..Default::default() });
        model.push_furnishing(Furnishing { symbol: "cube".into(), size: [1.0; 3], rotation: 30.0, ..Default::default() });
        paint(&mut model, "furnishing/f0/0", Some(MaterialRef::Item("tweed".to_string())), None);
        let scene = Scene3d::build(&model);
        let (s, c) = 30f32.to_radians().sin_cos();
        for d in [[c, s, 0.0], [-s, c, 0.0], [0.0, 0.0, 1.0]] {
            let [u, v] = per_metre(&scene, "paint:furnishing/f0/0", d);
            assert!((u.max(v) - 1.0).abs() < 1e-3, "{d:?}: a metre is {u} by {v} m of the picture");
        }
        assert_eq!(scene.materials["paint:furnishing/f0/0"].tile, [0.25, 0.25]);
    }
}
