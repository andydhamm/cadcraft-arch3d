//! Where a scene is indoors: under the ceiling of a room. The sky's light does not reach there as it
//! does outside; the raster view gives such a place a small, nearly colourless share of it, about what
//! windows let in. The path tracer finds this by itself.

use crate::types::Scene3d;
use std::collections::BTreeMap;

/// The most rooms and ceiling edges a frame carries (`RoomsU` in lit.wgsl).
pub const MAX_ROOMS: usize = 64;
pub const MAX_EDGES: usize = 512;
/// Bytes of the `RoomsU` block.
pub const ROOMS_UNIFORM_SIZE: u64 = 16 * (1 + 2 * MAX_ROOMS + MAX_EDGES) as u64;
/// How far a room reaches into the walls around it, so that what stands in a thin wall is indoors.
const INTO_WALLS: f32 = 0.10;
/// The share of the sky's light that reaches a surface in a room, with what walls and floors pass on of
/// it and of the sun, which the raster view does not follow.
pub const SHARE: f32 = 0.2;

/// The rooms of a scene that have a ceiling.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Indoors {
    /// `[lowest, highest, first edge, edges]` of each room.
    rooms: Vec<[f32; 4]>,
    /// The plan box of each room, `[x0, y0, x1, y1]`.
    boxes: Vec<[f32; 4]>,
    /// The ceilings' outlines, `[ax, ay, bx, by]`, in no order: a place is inside where a line from it
    /// crosses an odd number of them.
    edges: Vec<[f32; 4]>,
}

/// The outline in plan of the triangles of `mesh` that face down, or of all of them when none is marked so.
fn outline(mesh: &crate::types::Mesh) -> Vec<[f32; 4]> {
    let down = |i: &u32| mesh.normals.get(*i as usize).is_some_and(|n| n[2] < -0.1);
    let marked = mesh.indices.iter().any(down);
    let mut seen: BTreeMap<[[i64; 2]; 2], ([f32; 4], bool)> = BTreeMap::new();
    for t in mesh.indices.chunks_exact(3).filter(|t| !marked || t.iter().all(down)) {
        let corner = |i: &u32| mesh.positions.get(*i as usize).map(|p| [p[0], p[1]]);
        let Some(c) = t.iter().map(corner).collect::<Option<Vec<_>>>() else { continue };
        for (a, b) in c.iter().zip(c.iter().cycle().skip(1)) {
            let key = |p: &[f32; 2]| p.map(|v| (f64::from(v) * 1000.0).round() as i64);
            let (ka, kb) = (key(a), key(b));
            if ka != kb {
                let e = seen.entry(if ka < kb { [ka, kb] } else { [kb, ka] }).or_insert(([a[0], a[1], b[0], b[1]], false));
                e.1 = !e.1;
            }
        }
    }
    seen.into_values().filter(|(e, odd)| *odd && e.iter().all(|v| v.is_finite())).map(|(e, _)| e).collect()
}

impl Indoors {
    /// The rooms of `scene` under a ceiling that `clip` leaves in the picture, the largest first where
    /// there are too many.
    pub fn of(scene: &Scene3d, clip: Option<[[f32; 3]; 2]>) -> Self {
        let mut found = Vec::new();
        for ceiling in scene.meshes.iter().filter(|m| cadcraft_arch3d::probe::part_of(m) == "ceiling") {
            let edges = outline(ceiling);
            let b = ceiling.bounds();
            if edges.len() < 3 || clip.is_some_and(|[_, hi]| f64::from(hi[2]) < f64::from(b.min[2])) {
                continue;
            }
            let floors = scene.meshes.iter().filter(|m| m.object == ceiling.object && cadcraft_arch3d::probe::part_of(m) == "floor");
            let lowest = floors.map(|m| m.bounds().min[2]).fold(f64::INFINITY, |a, z| a.min(z.into()));
            let lowest = if lowest.is_finite() { lowest as f32 } else { b.min[2] as f32 - 4.0 };
            let plan = [b.min[0] as f32, b.min[1] as f32, b.max[0] as f32, b.max[1] as f32];
            found.push(([lowest - 0.05, b.max[2] as f32 + 0.05], plan, edges));
        }
        let area = |p: &[f32; 4]| (p[2] - p[0]) * (p[3] - p[1]);
        found.sort_by(|a, b| area(&b.1).total_cmp(&area(&a.1)));
        let mut out = Self::default();
        for (z, plan, edges) in found {
            if out.rooms.len() < MAX_ROOMS && out.edges.len() + edges.len() <= MAX_EDGES {
                out.rooms.push([z[0], z[1], out.edges.len() as f32, edges.len() as f32]);
                out.boxes.push([plan[0] - INTO_WALLS, plan[1] - INTO_WALLS, plan[2] + INTO_WALLS, plan[3] + INTO_WALLS]);
                out.edges.extend(edges);
            }
        }
        out
    }

    /// True when `p` is in a room. The same test as `indoors` in lit.wgsl.
    pub fn holds(&self, p: [f32; 3]) -> bool {
        self.rooms.iter().zip(&self.boxes).any(|(r, b)| {
            if p[2] < r[0] || p[2] > r[1] || p[0] < b[0] || p[1] < b[1] || p[0] > b[2] || p[1] > b[3] {
                return false;
            }
            let mut inside = false;
            for e in self.edges.iter().skip(r[2] as usize).take(r[3] as usize) {
                let (dx, dy) = (e[2] - e[0], e[3] - e[1]);
                let t = (((p[0] - e[0]) * dx + (p[1] - e[1]) * dy) / (dx * dx + dy * dy).max(1e-12)).clamp(0.0, 1.0);
                if (p[0] - e[0] - t * dx).hypot(p[1] - e[1] - t * dy) < INTO_WALLS {
                    return true;
                }
                if (e[1] > p[1]) != (e[3] > p[1]) && p[0] < e[0] + (p[1] - e[1]) / dy * dx {
                    inside = !inside;
                }
            }
            inside
        })
    }

    /// The `RoomsU` block: how many rooms, then the arrays of rooms, boxes and edges.
    pub fn words(&self) -> Vec<f32> {
        let mut out = vec![self.rooms.len() as f32, SHARE, INTO_WALLS, 0.0];
        for (list, most) in [(&self.rooms, MAX_ROOMS), (&self.boxes, MAX_ROOMS), (&self.edges, MAX_EDGES)] {
            out.extend(list.iter().flatten());
            out.extend(std::iter::repeat_n(0.0, (most - list.len()) * 4));
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::{ArchId, Mesh};

    /// A level surface over `ring` at `z`, as a fan.
    fn level(material: &str, z: f32, ring: &[[f32; 2]]) -> Mesh {
        let mut m = Mesh::new(material, ArchId(3));
        for p in ring {
            m.positions.push([p[0], p[1], z]);
            m.normals.push([0.0, 0.0, if material == "ceiling" { -1.0 } else { 1.0 }]);
            m.uvs.push([0.0, 0.0]);
        }
        m.indices = (1..ring.len() as u32 - 1).flat_map(|i| [0, i, i + 1]).collect();
        m
    }

    #[test]
    fn a_room_is_what_is_under_its_ceiling() {
        // An L: the fan from its inner corner covers it.
        let ring = [[4.0, 4.0], [0.0, 4.0], [0.0, 0.0], [8.0, 0.0], [8.0, 4.0]];
        let ring = [ring[0], [4.0, 8.0], [0.0, 8.0], ring[2], ring[3], ring[4]];
        let scene = Scene3d { meshes: vec![level("floor", 0.0, &ring), level("ceiling", 2.7, &ring)], ..Default::default() };
        let rooms = Indoors::of(&scene, None);
        assert_eq!(rooms.edges.len(), 6, "the outline alone: {:?}", rooms.edges);
        for (p, want) in [
            ([1.0, 1.0, 1.0], true),
            ([1.0, 7.0, 1.0], true),
            ([7.0, 1.0, 2.7], true),
            ([6.0, 6.0, 1.0], false),
            ([-0.05, 2.0, 1.0], true),
            ([-0.2, 2.0, 1.0], false),
            ([1.0, 1.0, 3.0], false),
            ([1.0, 1.0, -0.5], false),
        ] {
            assert_eq!(rooms.holds(p), want, "{p:?}");
        }
        assert_eq!(rooms.words().len() as u64 * 4, ROOMS_UNIFORM_SIZE);
        // Looked into from above, with the ceiling cut away, it is lit by the sky.
        assert_eq!(Indoors::of(&scene, Some([[-9.0; 3], [9.0, 9.0, 1.5]])), Indoors::default());
        let open = Scene3d { meshes: vec![level("floor", 0.0, &ring)], ..Default::default() };
        assert!(!Indoors::of(&open, None).holds([1.0, 1.0, 1.0]), "without a ceiling it is outdoors");
    }
}
