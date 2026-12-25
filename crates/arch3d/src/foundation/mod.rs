//! Foundations (phase 16; owner: p16-foundation-stem): stem walls on footings, or a slab on grade
//! with a thickened edge, under the exterior walls on grade.
//!
//! Meshes: stem walls `foundation`, footings and slab edges `footing`, slab floors `slab` (the
//! room's floor, built in the room's part).

use cadcraft_arch::floor::WallStretch;
use cadcraft_arch::foundation::{foundation_walls, is_basement_level};
use cadcraft_doc::ArchModel;
use cadcraft_doc::arch::{Foundation, FoundationKind, Level};

use crate::mesh::Mesh;

pub use cadcraft_arch::foundation::FoundationWall;
pub mod slab;
pub mod stem;

/// Everything a foundation's meshes are made from.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FoundationIn {
    pub foundation: Foundation,
    pub level: Level,
    /// The walls it stands under (`cadcraft_arch::foundation::foundation_walls` of its level), so a
    /// wall edit rebuilds the foundation.
    pub walls: Vec<FoundationWall>,
    /// Whether its level is a basement.
    pub basement: bool,
    /// Per wall, where the building's wall reaches down to a sunken floor (empty for none), measured
    /// from `a` to `b`.
    pub drops: Vec<Vec<WallStretch>>,
}

impl FoundationIn {
    /// The walls, cut where the depth of the floor beside them changes, each with that depth.
    fn pieces(&self) -> Vec<(FoundationWall, f64)> {
        let mut out = Vec::new();
        for (k, w) in self.walls.iter().enumerate() {
            let drops = self.drops.get(k).map_or(&[][..], Vec::as_slice);
            let along = w.b - w.a;
            let len = along.len();
            let mut at = 0.0;
            let mut push = |t0: f64, t1: f64, depth: f64| {
                if drops.is_empty() || t1 - t0 > 1e-6 {
                    let whole = t0 <= 0.0 && t1 >= len;
                    let part = FoundationWall { a: w.a + along * (t0 / len), b: w.a + along * (t1 / len), ..w.clone() };
                    out.push((if whole { w.clone() } else { part }, depth));
                }
            };
            for d in drops {
                push(at, d.u0, 0.0);
                push(d.u0, d.u1, d.depth);
                at = d.u1;
            }
            if drops.is_empty() || at < len {
                push(at, len, 0.0);
            }
        }
        out
    }
}

/// The drops of `w`'s wall along the foundation under it.
fn drops_under(model: &ArchModel, w: &FoundationWall) -> Vec<WallStretch> {
    let Some(wall) = model.wall(w.wall) else { return Vec::new() };
    let drops = cadcraft_arch::floor::wall_drops(model, wall);
    let Some(path) = wall.path().filter(|_| !drops.is_empty()) else { return Vec::new() };
    let len = w.a.dist(w.b);
    if path.is_curved() {
        // One straight piece of foundation per facet of the wall: it takes the depth at its middle.
        let u = path.project((w.a + w.b) * 0.5).0;
        return drops.into_iter().filter(|d| d.u0 <= u && u <= d.u1).map(|d| WallStretch { u0: 0.0, u1: len, ..d }).collect();
    }
    let (start, dir) = path.at(0.0);
    let from = (w.a - start).dot(dir);
    let far = path.length() - 1e-6;
    // The foundation reaches past the wall's ends round the corners, and a drop at an end goes with it.
    let place = |d: WallStretch| WallStretch {
        u0: if d.u0 <= 1e-6 { 0.0 } else { (d.u0 - from).clamp(0.0, len) },
        u1: if d.u1 >= far { len } else { (d.u1 - from).clamp(0.0, len) },
        ..d
    };
    drops.into_iter().map(place).collect()
}

/// The inputs of foundation `f` in `model`.
pub(crate) fn foundation_input(model: &ArchModel, f: &Foundation) -> FoundationIn {
    let walls = foundation_walls(model, f.level);
    // Every foundation wall carries its level's class; without walls, ask the level.
    let basement = walls.first().map_or_else(|| is_basement_level(model, f.level), |w| w.basement);
    let drops = walls.iter().map(|w| drops_under(model, w)).collect();
    FoundationIn { foundation: f.clone(), level: crate::level_for(model, f.level), walls, basement, drops }
}

/// The meshes of one foundation, by its kind.
pub(crate) fn foundation_meshes(i: &FoundationIn) -> Vec<Mesh> {
    match i.foundation.kind {
        FoundationKind::Stem => stem::meshes(i),
        FoundationKind::Slab => slab::meshes(i),
    }
}
