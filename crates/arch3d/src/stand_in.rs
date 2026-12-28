//! What stands for a furnishing whose model is not here, when the drawing's list of packages knows the item: its colour
//! and outline, a crown for a plant, and nothing solid where that would hide the house.
//!
//! Some items go around others: the trim of a gable, the boards on a facade, a bed around its plants. As a box such an
//! item would swallow what it goes around. So a long item that holds walls, roofs, posts, beams or rooms is drawn as the
//! edges of its box. A wide one that holds only things much smaller than itself is a thin sheet if it lies on the ground,
//! else edges too. A plant whose crown would cover other furnishings is drawn as edges. An item the list calls `walls` is
//! drawn as its sides, with the doors and windows behind them left free.

use cadcraft_doc::arch::{Furnishing, Opening, PackItem, Roof};
use cadcraft_doc::{ArchId, ArchModel};
use cadcraft_geom::{Bounds2, Vec2, point_in_polygon};

use crate::{MaterialDef, Mesh, Scene3d, level_for};

/// An item this long (m) can go around others.
const LONG: f64 = 3.0;
/// An item goes around furnishings only when it is this wide (m) and this many times their area: chairs at a table and
/// cushions on a sofa are in nobody's way.
const WIDE: f64 = 3.0;
const TIMES: f64 = 20.0;
/// An item lower than this (m), and no higher above its floor, lies on the ground.
const LOW: f64 = 0.35;
/// How thick a sheet on the ground is (m).
const SHEET: f64 = 0.03;
/// How thick the edges of a box are (m).
const BAR: f64 = 0.03;
/// A plant lower than this (m) is ground cover and has no crown.
const CROWN_FROM: f64 = 0.25;
/// A plant this high (m) stands on a trunk.
const TRUNK_FROM: f64 = 2.0;
/// Most long items that are held against the others; the rest are drawn as edges.
const MOST_LONG: usize = 500;
/// A plant this wide (m) can cover furnishings of this area (m²) and more.
const COVERS_FROM: f64 = 1.5;
const COVERED: f64 = 0.2;
/// Most pairs of a plant and a furnishing that are compared; the crowns after that are not.
const MOST_PAIRS: usize = 4_000_000;
/// How far (m) a door or window may be from an item's side to be left free in it.
const BEHIND: f64 = 0.8;
/// Sides of a crown.
const SIDES: usize = 10;
/// The bark of a trunk.
const BARK: [u8; 3] = [0x59, 0x46, 0x36];

/// How an item without its model is drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shape {
    /// Its outline, as high as it is.
    Solid,
    /// Its outline as a sheet on the ground.
    Sheet,
    /// The edges of its box.
    Edges,
    /// Its sides alone, with the openings of the house left free.
    Walls,
    /// A plant.
    Crown,
    /// Not at all.
    Nothing,
}

/// The stand-in of one furnishing.
#[derive(Clone, Debug, PartialEq)]
pub struct StandIn {
    pub shape: Shape,
    pub color: Option<[u8; 3]>,
    /// The outline in plan, placed.
    ring: Vec<Vec2>,
    /// The sides of [`Shape::Walls`]: each a ring in plan with its bottom and top.
    panels: Vec<(Vec<Vec2>, [f64; 2])>,
}

/// The mesh material of a stand-in in `color`.
pub fn material_of(color: [u8; 3]) -> String {
    let [r, g, b] = color;
    format!("sym:missing-{r:02x}{g:02x}{b:02x}:0")
}

/// Whether `material` is a stand-in's.
pub fn is_stand_in(material: &str) -> bool {
    material.starts_with("sym:missing")
}

/// What a long item can go around.
struct Body {
    /// Points of it in plan, and the share of them that must be inside an outline.
    points: Vec<Vec2>,
    most: f64,
    /// The furnishing it is, so that none holds itself, and its area in plan.
    furnishing: Option<(ArchId, f64)>,
    z: [f64; 2],
    /// How much of the lower one's height must be shared.
    share: f64,
}

impl Body {
    /// Whether `ring` from `z[0]` to `z[1]` goes around it.
    fn is_in(&self, ring: &[Vec2], bounds: &Bounds2, z: [f64; 2]) -> bool {
        let shared = self.z[1].min(z[1]) - self.z[0].max(z[0]);
        if !(shared > 0.02 && shared >= self.share * (self.z[1] - self.z[0]).min(z[1] - z[0])) {
            return false;
        }
        let inside = self.points.iter().filter(|p| bounds.contains(**p) && point_in_polygon(ring, **p)).count();
        inside > 0 && inside as f64 >= self.most * self.points.len() as f64
    }
}

/// The stand-ins of `model`'s furnishings, one for each, `None` where the model is there or the list does not know the
/// item. Long items are held against everything that is not in the way by nature.
pub fn stand_ins(model: &ArchModel) -> Vec<Option<StandIn>> {
    let mut bodies: Option<Vec<Body>> = None;
    let (mut long, mut pairs) = (0, 0);
    let mut outlines = cadcraft_arch::furnishing::PlanOutlines::default();
    let mut out = Vec::with_capacity(model.furnishings.len());
    for f in &model.furnishings {
        let bare = crate::furnishing::symbol_for(model, &f.symbol).is_none();
        let Some((_, item)) = model.pack_item(&f.item).filter(|_| bare) else {
            out.push(None);
            continue;
        };
        let ring = outlines.of(model, f);
        let shape = match shape_of(f, item) {
            Some(Shape::Crown) if f.size[0].max(f.size[1]) >= COVERS_FROM && pairs < MOST_PAIRS => {
                pairs += model.furnishings.len();
                if covers_others(model, f) { Shape::Edges } else { Shape::Crown }
            }
            Some(shape) => shape,
            None => {
                long += 1;
                long_shape(model, f, &ring, (long <= MOST_LONG).then(|| bodies.get_or_insert_with(|| all_bodies(model))))
            }
        };
        let panels = if shape == Shape::Walls { panels(model, f, &ring) } else { Vec::new() };
        out.push(Some(StandIn { shape, color: item.rgb(), ring, panels }));
    }
    out
}

/// The shape of the long item `f`, held against `bodies`; without them it is drawn as edges.
fn long_shape(model: &ArchModel, f: &Furnishing, ring: &[Vec2], bodies: Option<&mut Vec<Body>>) -> Shape {
    let Some(bodies) = bodies else { return Shape::Edges };
    let (bounds, z) = (Bounds2::from_points(ring.iter().copied()), heights(model, f));
    let [w, d, h] = f.size;
    let holds = |b: &&Body| match b.furnishing {
        Some((id, area)) => id != f.id && w.min(d) >= WIDE && w * d >= TIMES * area && b.is_in(ring, &bounds, z),
        None => b.is_in(ring, &bounds, z),
    };
    let on_ground = h < LOW && f.elevation.abs() < LOW;
    match bodies.iter().filter(holds).map(|b| b.furnishing.is_some()).reduce(|a, b| a && b) {
        None => Shape::Solid,
        Some(true) if on_ground => Shape::Sheet,
        Some(_) => Shape::Edges,
    }
}

/// Whether the crown of plant `f` would hide a furnishing that is no plant: one that stands under a tree is seen.
fn covers_others(model: &ArchModel, f: &Furnishing) -> bool {
    let [w, d, h] = f.size;
    let z = heights(model, f);
    let crown = if h >= TRUNK_FROM { [z[0] + 0.25 * h, z[1]] } else { z };
    let (sin, cos) = f.rotation.to_radians().sin_cos();
    model.furnishings.iter().any(|o| {
        if o.id == f.id || is_plant(o) || o.size[0] * o.size[1] < COVERED {
            return false;
        }
        let (x, y) = (o.at[0] - f.at[0], o.at[1] - f.at[1]);
        let (u, v) = ((x * cos + y * sin) / (w / 2.0), (y * cos - x * sin) / (d / 2.0));
        let oz = heights(model, o);
        u * u + v * v < 0.7 && oz[1].min(crown[1]) - oz[0].max(crown[0]) > 0.4 * o.size[2]
    })
}

fn is_plant(f: &Furnishing) -> bool {
    f.category == cadcraft_arch::library::Category::Plants.name()
}

/// The sides of `f` over `ring`, each a thin panel, without the parts in front of doors and windows.
fn panels(model: &ArchModel, f: &Furnishing, ring: &[Vec2]) -> Vec<(Vec<Vec2>, [f64; 2])> {
    let [z0, z1] = heights(model, f);
    let middle = Bounds2::from_points(ring.iter().copied()).center();
    let mut out = Vec::new();
    for (i, a) in ring.iter().enumerate() {
        let Some(b) = ring.get((i + 1) % ring.len()) else { continue };
        let (len, on) = ((*b - *a).len(), (*b - *a).normalized());
        let inward = if on.perp().dot(middle - *a) > 0.0 { on.perp() } else { on.perp() * -1.0 };
        let holes: Vec<[f64; 4]> = model.openings.iter().filter_map(|o| hole(model, o, *a, on, len, inward)).collect();
        let mut cuts: Vec<f64> = holes.iter().flat_map(|h| [h[0], h[1]]).chain([0.0, len]).map(|s| s.clamp(0.0, len)).collect();
        cuts.sort_by(f64::total_cmp);
        for pair in cuts.windows(2) {
            let [s0, s1] = pair else { continue };
            if s1 - s0 < 1e-3 {
                continue;
            }
            let (p, q) = (*a + on * *s0, *a + on * *s1);
            let strip = vec![p, q, q + inward * SHEET, p + inward * SHEET];
            let mut free: Vec<[f64; 2]> = holes.iter().filter(|h| h[0] < (s0 + s1) / 2.0 && h[1] > (s0 + s1) / 2.0).map(|h| [h[2], h[3]]).collect();
            free.sort_by(|a, b| a[0].total_cmp(&b[0]));
            let mut from = z0;
            for [lo, hi] in free.into_iter().chain([[z1, z1]]) {
                if lo.min(z1) - from > 1e-3 {
                    out.push((strip.clone(), [from, lo.min(z1)]));
                }
                from = from.max(hi);
            }
        }
    }
    out
}

/// Where opening `o` is on the side that starts at `a` along `on`: from and to along it, bottom and top.
fn hole(model: &ArchModel, o: &Opening, a: Vec2, on: Vec2, len: f64, inward: Vec2) -> Option<[f64; 4]> {
    let wall = model.wall(o.host)?;
    let along = (wall.end - wall.start).normalized();
    if along.dot(on).abs() < 0.99 {
        return None;
    }
    let at = wall.start + along * o.offset - a;
    let (s, away, half) = (at.dot(on), at.dot(inward), o.width / 2.0 + o.casing_width);
    if away.abs() > BEHIND || s + half < 0.0 || s - half > len {
        return None;
    }
    let sill = crate::opening_span(model, wall, o)?.0 + o.sill;
    Some([s - half, s + half, sill - o.casing_width, sill + o.height + o.casing_width])
}

/// The shape of `f` where that does not depend on what is around it.
fn shape_of(f: &Furnishing, item: &PackItem) -> Option<Shape> {
    let [w, d, h] = f.size;
    match item.stand_in.as_str() {
        "none" => return Some(Shape::Nothing),
        "walls" => return Some(Shape::Walls),
        _ => {}
    }
    if is_plant(f) && h >= CROWN_FROM && h >= 0.3 * w.min(d) {
        return Some(Shape::Crown);
    }
    (w.max(d) < LONG).then_some(Shape::Solid)
}

/// The bottom and top of `f`.
fn heights(model: &ArchModel, f: &Furnishing) -> [f64; 2] {
    let z = level_for(model, f.level).elevation + cadcraft_arch::floor::furnishing_offset(model, f) + f.elevation;
    [z, z + f.size[2]]
}

/// Everything a long item can go around.
fn all_bodies(model: &ArchModel) -> Vec<Body> {
    let mut out = Vec::new();
    let new = |points: Vec<Vec2>, most: f64, z: [f64; 2], share: f64| Body { points, most, furnishing: None, z, share };
    for w in &model.walls {
        let z = level_for(model, w.base_level).elevation;
        // Half a metre of a wall with both its faces inside is enough of it: boards on a face go around nothing.
        let along = w.end - w.start;
        let steps = ((along.len() / 0.5).ceil()).clamp(1.0, 64.0) as usize;
        let side = along.perp().normalized() * (w.thickness / 2.0 + 0.02);
        for i in 0..steps {
            let p = w.start + along * ((i as f64 + 0.5) / steps as f64);
            out.push(new(vec![p + side, p - side], 1.0, [z, z + w.height], 0.05));
        }
    }
    for p in &model.posts {
        let z = level_for(model, p.level).elevation;
        out.push(new(vec![p.at], 1.0, [z, z + p.height], 0.05));
    }
    for b in &model.beams {
        let level = level_for(model, b.level);
        let z = level.elevation + model.beam_bottom(b);
        out.push(new([0.25, 0.5, 0.75].map(|t| b.start.lerp(b.end, t)).to_vec(), 0.6, [z, z + b.depth], 0.5));
    }
    for r in &model.rooms {
        let z = level_for(model, r.level).elevation;
        out.push(new(r.polygon.clone(), 0.9, [z, z + r.ceiling_height.unwrap_or(2.4)], 0.5));
    }
    out.extend(model.roofs.iter().flat_map(roof_bodies));
    for f in &model.furnishings {
        out.push(Body { furnishing: Some((f.id, f.size[0] * f.size[1])), ..new(vec![Vec2::new(f.at[0], f.at[1])], 1.0, heights(model, f), 0.6) });
    }
    out
}

fn roof_bodies(r: &Roof) -> impl Iterator<Item = Body> + '_ {
    r.planes.iter().map(|p| Body { points: p.ring.clone(), most: 0.5, furnishing: None, z: [p.eave_z, p.eave_z + 0.2], share: 0.1 })
}

/// The meshes of `s`, which stands for `f` on a floor at `floor`.
pub(crate) fn meshes(s: &StandIn, f: &Furnishing, floor: f64) -> Vec<Mesh> {
    let z0 = f.elevation + floor;
    let z1 = z0 + f.size[2];
    if !z0.is_finite() || !z1.is_finite() {
        return Vec::new();
    }
    let name = s.color.map_or_else(|| crate::furnishing::MISSING_SYMBOL_MATERIAL.to_string(), material_of);
    let mut mesh = Mesh::new(&name, f.id);
    let mut trunk = Mesh::new(&material_of(BARK).replace(":0", ":1"), f.id);
    match s.shape {
        Shape::Nothing => {}
        Shape::Solid => mesh.push_prism(&s.ring, z0, z1),
        Shape::Sheet => mesh.push_prism(&s.ring, z0, z0 + f.size[2].min(SHEET)),
        Shape::Edges => edges(&mut mesh, &s.ring, z0, z1),
        Shape::Walls => s.panels.iter().for_each(|(ring, [z0, z1])| mesh.push_prism(ring, *z0, *z1)),
        Shape::Crown => crown(&mut mesh, &mut trunk, f, [z0, z1]),
    }
    [mesh, trunk].into_iter().filter(|m| !m.indices.is_empty()).collect()
}

/// The edges of a prism over `ring`, as bars.
fn edges(mesh: &mut Mesh, ring: &[Vec2], z0: f64, z1: f64) {
    let bar = BAR.min((z1 - z0) / 4.0);
    for (i, a) in ring.iter().enumerate() {
        let Some(b) = ring.get((i + 1) % ring.len()) else { continue };
        let side = (*b - *a).perp().normalized() * bar;
        let along = [*a, *b, *b + side, *a + side];
        mesh.push_prism(&along, z0, z0 + bar);
        mesh.push_prism(&along, z1 - bar, z1);
        let on = (*b - *a).normalized() * bar;
        mesh.push_prism(&[*a, *a + on, *a + on + side, *a + side], z0 + bar, z1 - bar);
    }
}

/// A plant of `f`'s size: a round crown, or a pointed one for a slim tree, on a trunk when it is a tree.
fn crown(mesh: &mut Mesh, trunk: &mut Mesh, f: &Furnishing, [z0, z1]: [f64; 2]) {
    let [w, d, h] = f.size;
    let slim = h > 1.7 * w.max(d);
    let tree = h >= TRUNK_FROM;
    // Height and width of each ring, as shares.
    let rings: &[[f64; 2]] = match (tree, slim) {
        (true, true) => &[[0.12, 0.35], [0.2, 1.0], [0.55, 0.62], [0.85, 0.24]],
        (true, false) => &[[0.25, 0.4], [0.38, 0.88], [0.55, 1.0], [0.75, 0.82], [0.92, 0.42]],
        _ => &[[0.0, 0.7], [0.3, 1.0], [0.6, 0.92], [0.88, 0.5]],
    };
    let at = |r: f64, turn: f64, z: f64| {
        let (sin, cos) = (turn * std::f64::consts::TAU / SIDES as f64).sin_cos();
        let p = f.local_to_plan([r * w / 2.0 * cos, r * d / 2.0 * sin, 0.0], f.size);
        [p[0] as f32, p[1] as f32, (z0 + z * (z1 - z0)) as f32]
    };
    let first = rings.first().map_or(0.0, |r| r[0]);
    let mut corners = vec![at(0.0, 0.0, first)];
    corners.extend(rings.iter().flat_map(|[z, r]| (0..SIDES).map(move |i| (*r, i as f64, *z))).map(|(r, i, z)| at(r, i, z)));
    corners.push(at(0.0, 0.0, 1.0));
    let ring = |k: usize, i: usize| 1 + k * SIDES + i % SIDES;
    let (last, top) = (rings.len() - 1, corners.len() - 1);
    let mut tris = Vec::new();
    for i in 0..SIDES {
        tris.push([0, ring(0, i + 1), ring(0, i)]);
        for k in 0..last {
            tris.push([ring(k, i), ring(k, i + 1), ring(k + 1, i + 1)]);
            tris.push([ring(k, i), ring(k + 1, i + 1), ring(k + 1, i)]);
        }
        tris.push([ring(last, i), ring(last, i + 1), top]);
    }
    push_smooth(mesh, &corners, &tris, f.mirrored);
    if tree {
        let r = (0.02 * h).clamp(0.05, 0.25);
        let ring: Vec<Vec2> =
            (0..6).map(|i| f64::from(i) * std::f64::consts::TAU / 6.0).map(|a| Vec2::new(f.at[0] + r * a.cos(), f.at[1] + r * a.sin())).collect();
        trunk.push_prism(&ring, z0, z0 + (first + 0.05) * h);
    }
}

/// `tris` over `corners`, with normals that round the edges; `flip` for a mirrored plant.
fn push_smooth(mesh: &mut Mesh, corners: &[[f32; 3]], tris: &[[usize; 3]], flip: bool) {
    let mut normals = vec![[0.0f32; 3]; corners.len()];
    for t in tris {
        let [a, b, c] = if flip { [t[0], t[2], t[1]] } else { *t };
        let (Some(p), Some(q), Some(r)) = (corners.get(a), corners.get(b), corners.get(c)) else { return };
        let (u, v) = ([q[0] - p[0], q[1] - p[1], q[2] - p[2]], [r[0] - p[0], r[1] - p[1], r[2] - p[2]]);
        let n = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
        for i in [a, b, c] {
            if let Some(sum) = normals.get_mut(i) {
                sum.iter_mut().zip(n).for_each(|(s, n)| *s += n);
            }
            mesh.indices.extend(u32::try_from(i));
        }
    }
    for n in normals {
        let long = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
        mesh.normals.push(if long > 0.0 { n.map(|v| v / long) } else { [0.0, 0.0, 1.0] });
    }
    mesh.positions.extend(corners);
    mesh.uvs.extend(corners.iter().map(|p| [p[0], p[2]]));
}

/// The materials of `model`'s stand-ins.
pub(crate) fn materials(model: &ArchModel, scene: &mut Scene3d) {
    let bare = |f: &&Furnishing| crate::furnishing::symbol_for(model, &f.symbol).is_none();
    let mut add = |name: String, color: [u8; 3]| {
        let [r, g, b] = crate::rgb_to_linear(color);
        scene.materials.entry(name).or_insert_with(|| MaterialDef {
            base_color: [r, g, b, 1.0],
            metallic: 0.0,
            roughness: 0.9,
            ..Default::default()
        });
    };
    for f in model.furnishings.iter().filter(bare) {
        let Some((_, item)) = model.pack_item(&f.item) else { continue };
        if let Some(color) = item.rgb() {
            add(material_of(color), color);
        }
        if shape_of(f, item) == Some(Shape::Crown) && f.size[2] >= TRUNK_FROM {
            add(material_of(BARK).replace(":0", ":1"), BARK);
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use std::collections::BTreeMap;

    use cadcraft_doc::arch::{PlanPack, Wall};

    use super::*;

    fn item(size: [f64; 3]) -> PackItem {
        PackItem { kind: "symbol".into(), size: Some(size), color: "#805020".into(), ..Default::default() }
    }

    /// A model with furnishings of these sizes at these places, none of which has its model.
    fn model(things: &[(&str, [f64; 3], [f64; 2])]) -> ArchModel {
        let items: BTreeMap<String, PackItem> = things.iter().map(|(id, size, _)| (id.to_string(), item(*size))).collect();
        let mut m = ArchModel { packs: vec![PlanPack { name: "set".into(), items, ..Default::default() }], ..Default::default() };
        for (id, size, at) in things {
            let category = if id.starts_with("plant") { "Plants" } else { "Furniture" };
            m.push_furnishing(Furnishing {
                item: id.to_string(),
                symbol: "gone".into(),
                category: category.into(),
                size: *size,
                at: *at,
                ..Default::default()
            });
        }
        m
    }

    fn house(m: &mut ArchModel) {
        let corners = [[1.0, 1.0], [9.0, 1.0], [9.0, 7.0], [1.0, 7.0]].map(|[x, y]| Vec2::new(x, y));
        for i in 0..4 {
            m.push_wall(Wall { start: corners[i], end: corners[(i + 1) % 4], thickness: 0.2, height: 2.7, ..Default::default() });
        }
    }

    fn shapes(m: &ArchModel) -> Vec<Shape> {
        stand_ins(m).into_iter().map(|s| s.unwrap().shape).collect()
    }

    #[test]
    fn an_item_around_a_house_is_drawn_as_its_edges() {
        let mut m = model(&[("trim", [10.0, 8.0, 3.0], [5.0, 4.0]), ("table", [2.0, 1.0, 0.8], [5.0, 4.0]), ("rug", [4.0, 3.0, 0.01], [5.0, 4.0])]);
        house(&mut m);
        assert_eq!(shapes(&m), [Shape::Edges, Shape::Solid, Shape::Solid]);
        let scene = crate::build(&m);
        let trim: Vec<&Mesh> = scene.meshes.iter().filter(|x| x.object == ArchId(0) && is_stand_in(&x.material)).collect();
        assert_eq!(trim.len(), 1);
        let b = trim[0].bounds();
        assert!((b.max[0] - b.min[0] - 10.0).abs() < 1e-3 && (b.max[2] - b.min[2] - 3.0).abs() < 1e-3, "it still shows its size");
    }

    #[test]
    fn a_thing_along_or_in_a_wall_is_solid() {
        // Boards on the outside of a wall, a panel in it, and a shelf that is far from anything.
        let mut m =
            model(&[("boards", [8.0, 0.04, 2.7], [5.0, 0.87]), ("panel", [3.5, 0.06, 2.0], [5.0, 1.0]), ("shelf", [4.0, 0.4, 2.0], [40.0, 40.0])]);
        house(&mut m);
        assert_eq!(shapes(&m), [Shape::Solid; 3]);
    }

    #[test]
    fn a_bed_is_a_sheet_under_its_plants_and_plants_have_crowns() {
        let m = model(&[
            ("bed", [7.0, 5.0, 0.23], [0.0, 0.0]),
            ("plant-low", [0.8, 0.8, 0.28], [1.0, 1.0]),
            ("plant-tree", [5.0, 5.0, 8.0], [20.0, 0.0]),
            ("plant-grass", [2.5, 2.5, 0.06], [30.0, 0.0]),
        ]);
        assert_eq!(shapes(&m), [Shape::Sheet, Shape::Crown, Shape::Crown, Shape::Solid]);
        let scene = crate::build(&m);
        let tree: Vec<&Mesh> = scene.meshes.iter().filter(|x| x.object == ArchId(2) && is_stand_in(&x.material)).collect();
        assert_eq!(tree.len(), 2, "a crown and a trunk");
        assert!(tree.iter().all(|x| scene.materials.contains_key(&x.material)));
        let b = tree[0].bounds();
        assert!((b.max[2] - 8.0).abs() < 1e-3 && (b.max[0] - b.min[0] - 5.0).abs() < 0.3, "as high and wide as the plant");
    }

    /// The faces of a crown look outward, mirrored and turned too.
    #[test]
    fn a_crown_is_closed_and_faces_outward() {
        for (mirrored, rotation) in [(false, 0.0), (true, 30.0)] {
            let f = Furnishing { size: [2.0, 3.0, 4.0], mirrored, rotation, ..Default::default() };
            let (mut mesh, mut trunk) = (Mesh::new("a", f.id), Mesh::new("b", f.id));
            crown(&mut mesh, &mut trunk, &f, [0.0, 4.0]);
            let p = |i: u32| mesh.positions[i as usize].map(f64::from);
            let volume: f64 = mesh
                .indices
                .chunks(3)
                .map(|t| {
                    let (a, b, c) = (p(t[0]), p(t[1]), p(t[2]));
                    (a[0] * (b[1] * c[2] - b[2] * c[1]) - a[1] * (b[0] * c[2] - b[2] * c[0]) + a[2] * (b[0] * c[1] - b[1] * c[0])) / 6.0
                })
                .sum();
            assert!(volume > 4.0 && volume < 24.0, "{volume}");
        }
    }

    #[test]
    fn a_marked_item_has_no_stand_in_and_an_unknown_one_a_plain_box() {
        let mut m = model(&[("trim", [10.0, 8.0, 3.0], [5.0, 4.0])]);
        m.packs[0].items.get_mut("trim").unwrap().stand_in = "none".into();
        assert_eq!(shapes(&m), [Shape::Nothing]);
        assert!(!crate::build(&m).meshes.iter().any(|x| is_stand_in(&x.material)));
        m.packs.clear();
        assert_eq!(stand_ins(&m), [None]);
        assert!(crate::build(&m).meshes.iter().any(|x| x.material == crate::furnishing::MISSING_SYMBOL_MATERIAL));
    }

    /// Chairs pushed in at a long table and cushions on a long sofa leave both as they are.
    #[test]
    fn ordinary_furniture_stays_solid() {
        let m = model(&[
            ("table", [3.2, 1.1, 0.75], [0.0, 0.0]),
            ("chair", [0.5, 0.5, 0.9], [0.8, 0.45]),
            ("sofa", [3.2, 0.95, 0.8], [10.0, 0.0]),
            ("cushion", [0.5, 0.2, 0.4], [10.5, 0.1]),
            ("corner-sofa", [3.6, 3.2, 0.8], [20.0, 0.0]),
            ("coffee-table", [1.0, 0.6, 0.4], [20.4, -0.3]),
        ]);
        assert_eq!(shapes(&m), [Shape::Solid; 6]);
    }

    /// A gutter around a house in one piece, high or low, is no lid over its rooms.
    #[test]
    fn a_gutter_around_a_house_is_no_slab() {
        for height in [0.12, 0.3, 0.5] {
            let mut m = model(&[("gutter", [9.0, 7.0, height], [5.0, 4.0])]);
            m.furnishings[0].elevation = 2.55;
            house(&mut m);
            assert_eq!(shapes(&m), [Shape::Edges], "{height}");
        }
        // On the ground, around furnishings alone, it is a bed.
        let mut m = model(&[("bed", [9.0, 7.0, 0.12], [5.0, 4.0]), ("lamp", [0.2, 0.2, 0.6], [5.0, 4.0])]);
        assert_eq!(shapes(&m), [Shape::Sheet, Shape::Solid]);
        m.furnishings[0].elevation = 2.0;
        m.furnishings[1].elevation = 1.9;
        assert_eq!(shapes(&m), [Shape::Edges, Shape::Solid], "in the air it is no sheet either");
    }

    #[test]
    fn a_plant_does_not_hide_a_bench_in_it() {
        let m = model(&[
            ("bench", [1.6, 0.5, 0.8], [0.0, 0.0]),
            ("plant-hedge", [4.0, 3.0, 1.4], [0.0, 0.0]),
            ("plant-tree", [5.0, 5.0, 8.0], [0.5, 0.0]),
            ("plant-shrub", [1.6, 1.6, 1.2], [6.0, 0.0]),
            ("lantern", [0.2, 0.2, 0.6], [6.0, 0.0]),
        ]);
        let crown = Shape::Crown;
        assert_eq!(shapes(&m), [Shape::Solid, Shape::Edges, crown, crown, Shape::Solid], "a tree is above it, and a lantern is small");
    }

    /// Boards around a house stand as its sides, and its windows look out of them.
    #[test]
    fn cladding_is_drawn_as_sides_with_the_windows_free() {
        let mut m = model(&[("cladding", [8.3, 6.3, 2.7], [5.0, 4.0])]);
        m.packs[0].items.get_mut("cladding").unwrap().stand_in = "walls".into();
        house(&mut m);
        let host = m.walls[0].id;
        m.push_opening(Opening { host, offset: 4.0, width: 2.0, height: 1.2, sill: 0.9, casing_width: 0.0, ..Default::default() });
        assert_eq!(shapes(&m), [Shape::Walls]);
        let scene = crate::build(&m);
        let mesh = scene.meshes.iter().find(|x| is_stand_in(&x.material)).unwrap();
        // The first wall runs along y = 1, its boards at y = 0.85: nothing of them in front of the window or over the rooms.
        let covers = |x: f64, y: f64, z: f64| {
            mesh.indices.chunks(3).any(|t| {
                let p = |i: usize| mesh.positions[t[i] as usize].map(f64::from);
                let b = [0, 1, 2].map(|k| [p(0)[k].min(p(1)[k]).min(p(2)[k]), p(0)[k].max(p(1)[k]).max(p(2)[k])]);
                [x, y, z].iter().zip(b).all(|(v, [lo, hi])| *v >= lo - 0.04 && *v <= hi + 0.04)
            })
        };
        assert!(!covers(5.0, 0.86, 1.5), "the window is free");
        assert!(covers(5.0, 0.86, 0.4) && covers(2.0, 0.86, 1.5) && covers(5.0, 0.86, 2.5), "the wall around it is not");
        assert!(!covers(5.0, 4.0, 2.7), "no lid");
    }

    /// What is around a long item decides its shape, also when only that changed.
    #[test]
    fn an_edit_around_an_item_changes_its_stand_in() {
        let mut m = model(&[("trim", [10.0, 8.0, 3.0], [5.0, 4.0])]);
        let (mut cache, _) = crate::SceneCache::new(&m);
        house(&mut m);
        cache.update(&m);
        assert_eq!(cache.scene().meshes, crate::Scene3d::build(&m).meshes);
    }

    #[test]
    fn thousands_of_long_items_are_judged_quickly() {
        let mut m = model(&[("trim", [10.0, 8.0, 3.0], [5.0, 4.0])]);
        let one = m.furnishings[0].clone();
        for i in 0..20_000 {
            m.push_furnishing(Furnishing { at: [f64::from(i) * 20.0, 100.0], ..one.clone() });
        }
        let start = std::time::Instant::now();
        assert_eq!(stand_ins(&m).len(), 20_001);
        assert!(start.elapsed().as_secs() < 20, "{:?}", start.elapsed());
    }
}
