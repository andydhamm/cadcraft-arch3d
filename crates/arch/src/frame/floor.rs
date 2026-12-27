//! The frame of a floor: joists the short way of the room, with a rim round them.

use cadcraft_doc::arch::{ArchId, ArchModel, LumberSize, Room};
use cadcraft_geom::Vec2;

use super::member::{Framed, Laid, Member, MemberRole, Place};
use super::{MOST, Timber};
use crate::boards::{Board, Face, Patch, mitre};
use crate::panelling::strips;

/// Everything the frame of one floor is laid out from.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct FloorIn {
    /// The outline of the room and of the holes in its floor.
    pub rings: Vec<Vec<Vec2>>,
    /// Its height, and how thick the level's floors are.
    pub top: f64,
    pub structure: f64,
}

impl FloorIn {
    pub(super) fn new(model: &ArchModel, room: &Room) -> FloorIn {
        let Some(level) = model.level(room.level) else { return FloorIn::default() };
        let top = level.elevation + crate::floor::room_offset(room);
        FloorIn { rings: crate::molding_runs::room_rings(room), top, structure: level.structure }
    }
}

/// The joists under the floor of the room `id` with the rim round them.
pub(super) fn lay(id: ArchId, i: &FloorIn, timber: &Timber) -> Vec<Member> {
    let FloorIn { rings, top, structure } = i;
    let joist = &timber.layout.joist;
    let (w, depth) = (joist.width, joist.depth.min(*structure));
    let Some(outer) = rings.first() else { return Vec::new() };
    if !(depth > 0.02) {
        return Vec::new();
    }
    let z = (top - depth, *top);
    let size = LumberSize::new(w, depth);
    let mut out = Laid::new(Framed::Floor, id);
    for ring in rings {
        let n = ring.len();
        let way = |i: usize| (ring[(i + 1) % n] - ring[i % n]).normalized();
        for i in 0..n {
            let mut face = Face::new(ring[i], ring[(i + 1) % n], false);
            face.mitre = [mitre(way(i + n - 1), way(i), false).unwrap_or(0.0), mitre(way(i), way(i + 1), false).unwrap_or(0.0)];
            if face.len() > 3.0 * w {
                let board = face.board("", Patch::new(0.0, face.len(), z.0, z.1), (0.0, w), &timber.material);
                out.add(MemberRole::Rim, Place::At(face.a.lerp(face.b, 0.5)), size.clone(), board);
            }
        }
    }
    let along = crate::panelling::short_way(outer);
    let across = along.perp();
    let (lo, hi) = crate::panelling::extent(outer, across);
    let count = (((hi - lo) / timber.layout.joist_spacing).floor() as usize).min(MOST);
    for k in 1..=count {
        let s = lo + timber.layout.joist_spacing * k as f64;
        if hi - s > 1.6 * w {
            for ring in strips(rings, along, across * s, w, w) {
                let place = Place::At(crate::poly::centre(&ring));
                out.add(MemberRole::Joist, place, size.clone(), Board { ring, z, along, material: timber.material.clone(), ..Default::default() });
            }
        }
    }
    out.done()
}
