//! The top of a wall under a roof that is higher over its outer face: the high wall of a shed, a gable wall along
//! a ridge. The wall's profile is level across its thickness and stops where it would run into the roof; a wedge
//! goes on from there up to the roof's underside.

use cadcraft_doc::{ArchModel, Wall};
use cadcraft_geom::bool2d::{BoolOp, boolean_regions};
use cadcraft_geom::{Polyline, Vec2};

use crate::mesh::Mesh;
use crate::planar::{PlaneZ, push_between, split_by_level, underside_plane};

/// A wedge lower than this at its highest is not built (metres).
const LEAST: f64 = 2e-3;

/// A piece of wall over a plan ring, from its level top to the roof.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Wedge {
    ring: Vec<Vec2>,
    from: PlaneZ,
    to: PlaneZ,
}

/// The wedges on `wall`, whose top is `top` along its centre line, above `base`. `out` points to its outer side.
/// The roofs of `model` are in straight planes.
pub(crate) fn wedges(model: &ArchModel, wall: &Wall, base: f64, (top, out): (&[Vec2], Vec2)) -> Vec<Wedge> {
    let along = (wall.end - wall.start).normalized();
    let line = |ring: &[Vec2]| [Polyline::from_points(ring, true)];
    let planes = model.roofs.iter().filter(|r| crate::wall_reaches_level(wall, r.level)).flat_map(|r| &r.planes);
    let slopes: Vec<(&[Vec2], PlaneZ)> =
        planes.filter(|p| p.is_covering() && p.ring.len() >= 3).filter_map(|p| underside_plane(p).map(|z| (p.ring.as_slice(), z))).collect();
    let mut made = Vec::new();
    for w in top.windows(2) {
        let [p, q] = *w else { continue };
        if q.x - p.x < 1e-6 {
            continue;
        }
        let half = out * (wall.thickness / 2.0);
        let (a, b) = (wall.start + along * p.x, wall.start + along * q.x);
        let strip = [a - half, b - half, b + half, a + half];
        let rise = (q.y - p.y) / (q.x - p.x);
        let from = PlaneZ::new(along.x * rise, along.y * rise, base + p.y - rise * along.dot(a));
        for (ring, to) in &slopes {
            let Ok(parts) = boolean_regions(&line(&strip), &line(ring), BoolOp::Intersect) else { continue };
            for part in parts {
                let part: Vec<Vec2> = part.vertices.iter().map(|v| v.p).collect();
                let gap = PlaneZ::new(to.a - from.a, to.b - from.b, to.c - from.c);
                let (_, over) = split_by_level(&part, gap, 0.0);
                // Only where the roof is higher outside: over an eave the wall ends at its outer face.
                let outside = |p: &Vec2| (*p - wall.start).dot(out) > wall.thickness / 2.0 - 1e-6;
                if over.iter().any(|p| outside(p) && gap.z_at(*p) > LEAST) {
                    made.push(Wedge::new(over, from, *to));
                }
            }
        }
    }
    made
}

impl Wedge {
    fn new(ring: Vec<Vec2>, from: PlaneZ, to: PlaneZ) -> Wedge {
        Wedge { ring, from, to }
    }
}

/// Add `wedges` to `mesh`.
pub(crate) fn push(mesh: &mut Mesh, wedges: &[Wedge]) {
    for w in wedges {
        push_between(mesh, &w.ring, &[], w.from, w.to);
    }
}
