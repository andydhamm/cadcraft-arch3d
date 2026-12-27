//! A room's wainscot and the beams under its ceiling, worked out as boards.

use cadcraft_doc::ArchModel;
use cadcraft_doc::arch::{CeilingBeamLayout, CeilingBeams, Room, Wainscot, WainscotStyle};
use cadcraft_geom::Vec2;

use crate::boards::{Board, Face, Hole, Patch, mitre, openings_on};
use crate::frame::HouseFrame;
use crate::molding_runs::{room_faces, room_rings, wall_z_span};

/// Thickness of a wainscot's back as a share of its rails', and of a raised field.
const BACK: f64 = 0.4;
const FIELD: f64 = 0.9;
/// The gap round a raised field, and the width its edges slope over (m).
const FIELD_GAP: f64 = 0.012;
const FIELD_BEVEL: f64 = 0.035;
/// The gap between two shiplap boards (m).
const SHADOW: f64 = 0.004;
/// How far a cap rail stands out over the rails (m).
const NOSE: f64 = 0.02;
/// Most beams one way, and most panels along one stretch of wall.
const MOST: f64 = 400.0;

/// The boards of `room`'s wainscot, round its walls between the openings. A wall that shows its studs in `frame` has none.
pub fn wainscot_boards(model: &ArchModel, room: &Room, frame: &HouseFrame) -> Vec<Board> {
    let Some(w) = room.wainscot.as_ref().filter(|w| w.check().is_ok()) else { return Vec::new() };
    let Some(level) = model.level(room.level) else { return Vec::new() };
    let floor = level.elevation + crate::floor::room_offset(room);
    let mut out = Vec::new();
    for ring in room_rings(room) {
        let n = ring.len();
        let mut faces = room_faces(model, room, &ring);
        faces.retain(|(_, w, _)| !frame.shows(model, w));
        let way = |i: usize| (ring[(i + 1) % n] - ring[i % n]).normalized();
        for (i, wall, side) in &faces {
            let i = *i;
            let mut face = Face::new(ring[i], ring[(i + 1) % n], false);
            let panelled = |k: usize| faces.iter().any(|(j, ..)| *j == k % n);
            let corner = |k: usize, d0: Vec2, d1: Vec2| if panelled(k) { mitre(d0, d1, false).unwrap_or(0.0) } else { 0.0 };
            face.mitre = [corner(i + n - 1, way(i + n - 1), way(i)), corner(i + 1, way(i), way(i + 1))];
            let Some((_, top)) = wall_z_span(model, wall) else { continue };
            let whole = Patch::new(0.0, face.len(), floor, (floor + w.height).min(top));
            let holes = openings_on(model, wall, *side, face.a, face.dir());
            for r in whole.minus(&Hole::patches(&holes)) {
                panel_boards(&mut out, w, &face, r, r.z1 > whole.z1 - 1e-6);
            }
            // The corners over a curved head are plain board.
            for (r, hole) in Hole::corners(whole, &holes) {
                out.extend(face.boards("rail", r, std::slice::from_ref(hole), (0.0, w.thickness), &w.material));
            }
        }
    }
    out
}

/// The panelling of one rectangle; `capped` when it reaches the wainscot's top.
fn panel_boards(out: &mut Vec<Board>, w: &Wainscot, face: &Face, r: Patch, capped: bool) {
    let (t, m) = (w.thickness, &w.material);
    let mut body = r;
    if capped && w.cap > 0.0 && r.z1 - r.z0 > 2.0 * w.cap {
        body.z1 -= w.cap;
        out.push(face.board("cap", Patch { z0: body.z1, ..r }, (0.0, t + NOSE), m));
    }
    let (long, high) = (body.u1 - body.u0, body.z1 - body.z0);
    if long < 2.5 * w.rail || high < 2.5 * w.rail {
        // No room for a panel: one board.
        out.push(face.board("rail", body, (0.0, t), m));
        return;
    }
    if w.style == WainscotStyle::Shiplap {
        out.push(face.board("panel", body, (0.0, (t - 0.004).max(t * BACK)), m));
        let count = (high / w.panel).round().clamp(1.0, MOST);
        let step = high / count;
        for k in 0..count as usize {
            let z0 = body.z0 + step * k as f64;
            let z1 = if k + 1 == count as usize { body.z1 } else { z0 + step - SHADOW.min(step / 4.0) };
            out.push(face.board("rail", Patch { z0, z1, ..body }, (0.0, t), m));
        }
        return;
    }
    out.push(face.board("panel", body, (0.0, t * BACK), m));
    let battens = w.style == WainscotStyle::BoardAndBatten;
    let foot = if battens { body.z0 } else { body.z0 + w.rail };
    let head = body.z1 - w.rail;
    out.push(face.board("rail", Patch { z0: head, ..body }, (0.0, t), m));
    if !battens {
        out.push(face.board("rail", Patch { z1: foot, ..body }, (0.0, t), m));
    }
    let count = ((long - w.rail) / w.panel).round().clamp(1.0, MOST);
    let step = (long - w.rail) / count;
    for k in 0..=count as usize {
        let u = if k == count as usize { body.u1 - w.rail } else { body.u0 + step * k as f64 };
        let end = if k == count as usize { body.u1 } else { u + w.rail };
        out.push(face.upright("rail", Patch::new(u, end, foot, head), (0.0, t), m));
        let field = Patch::new(u + w.rail + FIELD_GAP, u + step - FIELD_GAP, foot + FIELD_GAP, head - FIELD_GAP);
        let room_for = (field.u1 - field.u0).min(field.z1 - field.z0);
        if w.style == WainscotStyle::Raised && k < count as usize && room_for > 0.05 {
            let board = face.upright("field", field, (t * BACK, t * FIELD), m);
            out.push(Board { bevel: FIELD_BEVEL.min(room_for / 4.0), ..board });
        }
    }
}

/// The boards of `room`'s ceiling beams and the closed paths (with their height) its coffers'
/// moldings run along, counter-clockwise. Empty for a ceiling that is not flat.
pub fn ceiling_boards(model: &ArchModel, room: &Room) -> (Vec<Board>, Vec<(Vec<Vec2>, f64)>) {
    let none = (Vec::new(), Vec::new());
    let Some(c) = room.ceiling_beams.as_ref().filter(|c| c.check().is_ok() && room.room_type.has_ceiling()) else { return none };
    let Some(top) = flat_height(model, room) else { return none };
    let rings = room_rings(room);
    let Some(outer) = rings.first() else { return none };
    let along = beam_direction(outer, c);
    let across = along.perp();
    let z = (top - c.depth, top);
    let mut boards = Vec::new();
    let coffers = c.layout == CeilingBeamLayout::Coffers;
    // Half a beam round the walls, mitred in the corners.
    let border = if coffers { c.width / 2.0 } else { 0.0 };
    if coffers {
        for ring in &rings {
            let n = ring.len();
            let way = |i: usize| (ring[(i + 1) % n] - ring[i % n]).normalized();
            for i in 0..n {
                let mut face = Face::new(ring[i], ring[(i + 1) % n], false);
                face.mitre = [mitre(way(i + n - 1), way(i), false).unwrap_or(0.0), mitre(way(i), way(i + 1), false).unwrap_or(0.0)];
                if face.len() > 2.0 * border {
                    boards.push(face.board("beam", Patch::new(0.0, face.len(), z.0, z.1), (0.0, border), &c.material));
                }
            }
        }
    }
    let mains = stations(outer, across, c.spacing, coffers);
    for s in &mains {
        for ring in strips(&rings, along, across * *s, c.width, border) {
            boards.push(Board { part: "beam", ring, z, along, material: c.material.clone(), ..Default::default() });
        }
    }
    let mut paths = Vec::new();
    if coffers {
        let crosses = stations(outer, along, c.spacing, true);
        let (m0, m1) = extent(outer, across);
        // The rows between the main beams, each cut across by the other beams.
        let mut edges = vec![m0 - 1.0];
        edges.extend(mains.iter().flat_map(|s| [s - c.width / 2.0, s + c.width / 2.0]));
        edges.push(m1 + 1.0);
        for s in &crosses {
            for ring in strips(&rings, across, along * *s, c.width, border) {
                for row in edges.chunks_exact(2) {
                    let piece = between(&ring, across, row[0], row[1]);
                    if piece.len() >= 3 {
                        boards.push(Board { part: "beam", ring: piece, z, along: across, material: c.material.clone(), ..Default::default() });
                    }
                }
            }
        }
        if c.molding > 0.0 {
            let cells = Cells { rings: &rings, along, border, width: c.width };
            paths = cells.paths(&crosses, &mains, extent(outer, along), (m0, m1)).into_iter().map(|p| (p, top)).collect();
        }
    }
    (boards, paths)
}

/// The height of a room's ceiling when it is flat all over; `None` for a vault.
pub fn flat_height(model: &ArchModel, room: &Room) -> Option<f64> {
    if !room.flat_ceiling && model.roofs.iter().any(|r| r.level == room.level) {
        return None;
    }
    let rough = crate::ceiling::flat_ceiling_z(model, room)?;
    let top = rough - room.ceiling_stack.iter().map(|l| l.thickness).sum::<f64>();
    top.is_finite().then_some(top)
}

/// The way the main beams run: as set, else across the room's short way.
fn beam_direction(ring: &[Vec2], c: &CeilingBeams) -> Vec2 {
    if let Some(d) = c.direction {
        return Vec2::from_angle(d.to_radians());
    }
    short_way(ring)
}

/// The direction across the short way of `ring`, square to its longest edge or along it.
pub(crate) fn short_way(ring: &[Vec2]) -> Vec2 {
    let edges = ring.iter().zip(ring.iter().cycle().skip(1)).map(|(a, b)| *b - *a);
    let long = edges.max_by(|a, b| a.len().total_cmp(&b.len())).unwrap_or(Vec2::X).normalized();
    let size = |d: Vec2| extent(ring, d).1 - extent(ring, d).0;
    if size(long) > size(long.perp()) { long.perp() } else { long }
}

pub(crate) fn extent(ring: &[Vec2], d: Vec2) -> (f64, f64) {
    ring.iter().map(|p| p.dot(d)).fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), s| (a.min(s), b.max(s)))
}

/// Where beams stand along `d`: the room divided into even bays near `spacing` wide. With no border
/// round the room there is always one beam.
fn stations(ring: &[Vec2], d: Vec2, spacing: f64, border: bool) -> Vec<f64> {
    let (lo, hi) = extent(ring, d);
    if !(hi - lo).is_finite() {
        return Vec::new();
    }
    let bays = ((hi - lo) / spacing).round().clamp(if border { 1.0 } else { 2.0 }, MOST) as usize;
    (1..bays).map(|k| lo + (hi - lo) * k as f64 / bays as f64).collect()
}

/// Every edge of `rings`.
fn edges(rings: &[Vec<Vec2>]) -> impl Iterator<Item = (Vec2, Vec2)> {
    rings.iter().flat_map(|ring| ring.iter().copied().zip(ring.iter().copied().cycle().skip(1)))
}

/// Where the line through `o` along `d` crosses the rings, in order along it, with how far a piece
/// ending there stops short to leave `border` clear of the wall, and which edge it crosses.
fn crossings(rings: &[Vec<Vec2>], o: Vec2, d: Vec2, border: f64) -> Vec<(f64, f64, usize)> {
    let n = d.perp();
    let mut out: Vec<(f64, f64, usize)> = edges(rings)
        .enumerate()
        .filter_map(|(i, (a, b))| {
            let (sa, sb) = ((a - o).dot(n), (b - o).dot(n));
            let slant = (b - a).normalized().cross(d).abs().max(0.05);
            ((sa > 0.0) != (sb > 0.0)).then(|| ((a.lerp(b, sa / (sa - sb)) - o).dot(d), border / slant, i))
        })
        .collect();
    out.sort_by(|a, b| a.0.total_cmp(&b.0));
    out
}

/// The strip of `width` along `d` round the line through `mid`, inside the room and `border` clear
/// of its walls: one ring per stretch, its ends cut to the walls' slant. Beside a corner of the room
/// the strip goes on as far as its whole width fits, and ends square.
pub(crate) fn strips(rings: &[Vec<Vec2>], d: Vec2, mid: Vec2, width: f64, border: f64) -> Vec<Vec<Vec2>> {
    let n = d.perp();
    // Just inside the strip, so a wall along its very edge counts as beside it.
    let half = width / 2.0;
    let side = |s: f64| crossings(rings, mid + n * (s * (half - 1e-6)), d, border);
    let (right, left) = (side(-1.0), side(1.0));
    let at = |s: f64, u: f64| mid + n * (s * half) + d * u;
    let quad = |[r0, r1, l0, l1]: [f64; 4]| (r1 - r0 > 1e-3 && l1 - l0 > 1e-3).then(|| vec![at(-1.0, r0), at(-1.0, r1), at(1.0, l1), at(1.0, l0)]);
    let beside = |p: Vec2| (p - mid).dot(n).abs() < half - 1e-6;
    let same = right.len() == left.len() && right.iter().zip(&left).all(|(r, l)| r.2 == l.2);
    if same && !rings.iter().flatten().any(|p| beside(*p)) {
        let ends = |r: &[(f64, f64, usize)], l: &[(f64, f64, usize)]| [r[0].0 + r[0].1, r[1].0 - r[1].1, l[0].0 + l[0].1, l[1].0 - l[1].1];
        return right.chunks_exact(2).zip(left.chunks_exact(2)).filter_map(|(r, l)| quad(ends(r, l))).collect();
    }
    // What every wall takes of the strip's length, then the stretches between them that lie in the room.
    let mut taken: Vec<(f64, f64)> = edges(rings).filter_map(|(a, b)| shadow((a - mid, b - mid), d, half - 1e-6, border)).collect();
    taken.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut out = Vec::new();
    let mut from = f64::NEG_INFINITY;
    for (lo, hi) in taken {
        if from.is_finite() && lo > from && crate::poly::region_contains(rings, mid + d * ((from + lo) / 2.0)) {
            out.extend(quad([from, lo, from, lo]));
        }
        from = from.max(hi);
    }
    out
}

/// The stretch along `d` that the wall from `a` to `b` takes of a strip `half` wide to each side of the origin,
/// `border` round it included; `None` when it stands beside the strip.
fn shadow((a, b): (Vec2, Vec2), d: Vec2, half: f64, border: f64) -> Option<(f64, f64)> {
    let (sa, sb) = (a.dot(d.perp()), b.dot(d.perp()));
    let (lo, hi) = (sa.min(sb), sa.max(sb));
    if lo >= half || hi <= -half {
        return None;
    }
    let along = |s: f64| if hi - lo < 1e-12 { a.dot(d) } else { a.dot(d) + (b - a).dot(d) * (s - sa) / (sb - sa) };
    let ends = if hi - lo < 1e-9 { [a.dot(d), b.dot(d)] } else { [along(lo.max(-half)), along(hi.min(half))] };
    let more = border / (b - a).normalized().cross(d).abs().max(0.5);
    Some((ends[0].min(ends[1]) - more, ends[0].max(ends[1]) + more))
}

/// The part of the convex `ring` between `lo` and `hi` along `axis`.
pub(crate) fn between(ring: &[Vec2], axis: Vec2, lo: f64, hi: f64) -> Vec<Vec2> {
    let cut = |ring: Vec<Vec2>, keep: &dyn Fn(Vec2) -> f64| {
        let mut out: Vec<Vec2> = Vec::new();
        for (p, q) in ring.iter().zip(ring.iter().cycle().skip(1)) {
            let (sp, sq) = (keep(*p), keep(*q));
            if sp >= 0.0 {
                out.push(*p);
            }
            if (sp > 0.0 && sq < 0.0) || (sp < 0.0 && sq > 0.0) {
                out.push(p.lerp(*q, sp / (sp - sq)));
            }
        }
        out
    };
    let part = cut(cut(ring.to_vec(), &|p| p.dot(axis) - lo), &|p| hi - p.dot(axis));
    if extent(&part, axis).1 - extent(&part, axis).0 > 1e-3 { part } else { Vec::new() }
}

/// The grid of a coffered ceiling.
struct Cells<'a> {
    rings: &'a [Vec<Vec2>],
    along: Vec2,
    border: f64,
    width: f64,
}

impl Cells<'_> {
    /// The open rectangle of every coffer that lies wholly inside the room, counter-clockwise.
    fn paths(&self, along: &[f64], across: &[f64], span: (f64, f64), rise: (f64, f64)) -> Vec<Vec<Vec2>> {
        let bays = |stations: &[f64], (lo, hi): (f64, f64)| {
            let mut sides = vec![lo + self.border];
            sides.extend(stations.iter().flat_map(|s| [s - self.width / 2.0, s + self.width / 2.0]));
            sides.push(hi - self.border);
            sides.chunks_exact(2).map(|c| (c[0], c[1])).filter(|(a, b)| b - a > 0.05).collect::<Vec<_>>()
        };
        let (x, y) = (self.along, self.along.perp());
        let mut out = Vec::new();
        for (u0, u1) in bays(along, span) {
            for (v0, v1) in bays(across, rise) {
                let cell = [(u0, v0), (u1, v0), (u1, v1), (u0, v1)].map(|(u, v)| x * u + y * v).to_vec();
                let within = |p: Vec2| {
                    let (u, v) = (p.dot(x), p.dot(y));
                    u > u0 - 1e-6 && u < u1 + 1e-6 && v > v0 - 1e-6 && v < v1 + 1e-6
                };
                let inside = cell.iter().all(|p| crate::poly::region_contains(self.rings, *p));
                if inside && !self.rings.iter().flatten().any(|p| within(*p)) {
                    out.push(cell);
                }
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cadcraft_doc::arch::{ArchId, Opening, OpeningKind, OpeningTrim, Wall};

    fn room(size: (f64, f64)) -> ArchModel {
        let mut m = ArchModel::default();
        let (w, d) = size;
        let c = [(-0.1, -0.1), (w + 0.1, -0.1), (w + 0.1, d + 0.1), (-0.1, d + 0.1)].map(|(x, y)| Vec2::new(x, y));
        for i in 0..4 {
            m.push_wall(Wall::new(c[i], c[(i + 1) % 4], 0.2));
        }
        let polygon = [(0.0, 0.0), (w, 0.0), (w, d), (0.0, d)].map(|(x, y)| Vec2::new(x, y)).to_vec();
        m.rooms.push(Room { id: ArchId(0), polygon, room_type: cadcraft_doc::arch::RoomType::Dining, ..Default::default() });
        m
    }

    fn span(b: &Board, d: Vec2) -> (f64, f64) {
        extent(&b.ring, d)
    }

    fn area(b: &Board) -> f64 {
        crate::join::polygon_area(&b.ring)
    }

    #[test]
    fn a_wainscot_has_whole_panels_between_even_stiles_and_a_door_through_it() {
        let mut m = room((4.0, 3.0));
        m.rooms[0].wainscot = Some(Wainscot { style: WainscotStyle::Raised, height: 1.0, cap: 0.03, panel: 0.5, rail: 0.1, ..Default::default() });
        let boards = wainscot_boards(&m, &m.rooms[0], &HouseFrame::default());
        assert!(boards.iter().all(|b| area(b) > 0.0 && b.z.0 >= 0.0 && b.z.1 <= 1.0 + 1e-9));
        let south = |part: &str| boards.iter().filter(|b| b.part == part && span(b, Vec2::Y).1 < 0.1).count();
        // (4 - 0.1) / 0.5 is near 8 panels on the long wall.
        assert_eq!((south("panel"), south("field"), south("cap")), (1, 8, 1));
        assert_eq!(boards.iter().filter(|b| b.part == "rail" && b.along == Vec2::ZERO && span(b, Vec2::Y).1 < 0.1).count(), 9);
        // In the corners the boards of two walls meet in a mitre: neither runs into the other.
        let back = boards.iter().find(|b| b.part == "cap" && span(b, Vec2::Y).1 < 0.1).expect("a cap");
        assert!((area(back) - (4.0 - 0.044) * 0.044).abs() < 1e-9);
        let door = Opening { host: ArchId(0), offset: 2.1, width: 0.9, height: 2.1, kind: OpeningKind::Door, ..Default::default() };
        m.push_opening(door);
        let cut = wainscot_boards(&m, &m.rooms[0], &HouseFrame::default());
        assert_eq!(cut.iter().filter(|b| b.part == "cap" && span(b, Vec2::Y).1 < 0.1).count(), 2);
        // A wide trim on the room's side of the wall pushes the panels back.
        let near =
            |b: &[Board]| b.iter().filter(|b| b.part == "cap" && span(b, Vec2::Y).1 < 0.1).map(|b| span(b, Vec2::X).1).fold(f64::INFINITY, f64::min);
        let before = near(&cut);
        m.openings[0].trim = Some(OpeningTrim { width: 0.14, ..Default::default() });
        assert!((before - near(&wainscot_boards(&m, &m.rooms[0], &HouseFrame::default())) - 0.14).abs() < 1e-6);
    }

    #[test]
    fn a_window_over_the_wainscot_leaves_it_whole_and_a_low_one_is_panelled_under() {
        let mut m = room((4.0, 3.0));
        m.rooms[0].wainscot = Some(Wainscot { style: WainscotStyle::Shiplap, panel: 0.15, ..Default::default() });
        let window = |sill| Opening { host: ArchId(0), offset: 2.1, width: 1.0, height: 1.2, sill, kind: OpeningKind::Window, ..Default::default() };
        m.push_opening(window(1.2));
        let caps = |m: &ArchModel| wainscot_boards(m, &m.rooms[0], &HouseFrame::default()).iter().filter(|b| b.part == "cap").count();
        assert_eq!(caps(&m), 4);
        m.openings[0].sill = 0.6;
        assert_eq!(caps(&m), 5);
        let under =
            wainscot_boards(&m, &m.rooms[0], &HouseFrame::default()).iter().filter(|b| b.part == "panel" && (b.z.1 - 0.6).abs() < 1e-9).count();
        assert_eq!(under, 1, "the wall under the window has boards of its own");
    }

    #[test]
    fn beams_run_the_short_way_at_even_spacing_up_to_the_walls() {
        let mut m = room((6.0, 4.0));
        m.rooms[0].ceiling_beams = Some(CeilingBeams { spacing: 1.2, width: 0.2, depth: 0.25, ..Default::default() });
        let (boards, paths) = ceiling_boards(&m, &m.rooms[0]);
        assert_eq!((boards.len(), paths.len()), (4, 0));
        for (k, b) in boards.iter().enumerate() {
            let (x, y) = (span(b, Vec2::X), span(b, Vec2::Y));
            assert!((x.0 + x.1).abs() / 2.0 - 1.2 * (k as f64 + 1.0) < 1e-6 && (x.1 - x.0 - 0.2).abs() < 1e-6, "{x:?}");
            assert!(y.0.abs() < 1e-6 && (y.1 - 4.0).abs() < 1e-6 && (b.z.1 - b.z.0 - 0.25).abs() < 1e-9);
        }
        m.rooms[0].ceiling_beams.as_mut().expect("beams").direction = Some(0.0);
        assert_eq!(ceiling_boards(&m, &m.rooms[0]).0.len(), 2, "along the room: bays of 4 / 3");
    }

    #[test]
    fn coffers_cover_the_grid_once_and_each_has_a_path_for_its_molding() {
        let mut m = room((6.0, 4.0));
        m.rooms[0].ceiling_beams =
            Some(CeilingBeams { layout: CeilingBeamLayout::Coffers, spacing: 1.0, width: 0.2, depth: 0.2, molding: 0.05, ..Default::default() });
        let (boards, paths) = ceiling_boards(&m, &m.rooms[0]);
        assert_eq!(paths.len(), 24);
        // The beams and the open coffers together are the ceiling, with no overlap.
        let open: f64 = paths.iter().map(|(p, _)| crate::join::polygon_area(p)).sum();
        let beams: f64 = boards.iter().map(area).sum();
        assert!((open - 24.0 * 0.64).abs() < 1e-6, "{open}");
        assert!((open + beams - 24.0).abs() < 1e-3, "{beams}");
        // In an L-shaped room no beam leaves the room.
        let l = [(0.0, 0.0), (6.0, 0.0), (6.0, 2.0), (3.0, 2.0), (3.0, 4.0), (0.0, 4.0)].map(|(x, y)| Vec2::new(x, y)).to_vec();
        m.rooms[0].polygon = l;
        let (boards, paths) = ceiling_boards(&m, &m.rooms[0]);
        assert!(!paths.is_empty());
        let outside = |p: &Vec2| p.x > 3.0 + 1e-6 && p.y > 2.0 + 1e-6;
        assert!(boards.iter().flat_map(|b| &b.ring).chain(paths.iter().flat_map(|(p, _)| p)).all(|p| !outside(p)));
    }

    #[test]
    fn a_strip_beside_a_corner_of_the_room_goes_on_where_it_fits() {
        let u =
            [(0.0, 0.0), (6.0, 0.0), (6.0, 5.0), (4.0, 5.0), (4.0, 2.0), (2.0, 2.0), (2.0, 5.0), (0.0, 5.0)].map(|(x, y)| Vec2::new(x, y)).to_vec();
        let rings = [u];
        for k in 0..=60 {
            let s = 0.11 + (6.0 - 0.22) * f64::from(k) / 60.0;
            let made = strips(&rings, Vec2::Y, Vec2::new(s, 0.0), 0.2, 0.0);
            let long: f64 = made.iter().map(|r| extent(r, Vec2::Y).1 - extent(r, Vec2::Y).0).sum();
            let want = if (1.9..4.1).contains(&s) { 2.0 } else { 5.0 };
            assert!(made.len() == 1 && (long - want).abs() < 1e-3, "at {s}: {made:?}");
        }
        // Across it, in the arms: two stretches, or one below them.
        assert_eq!(strips(&rings, Vec2::X, Vec2::new(0.0, 3.0), 0.2, 0.0).len(), 2);
        assert_eq!(strips(&rings, Vec2::X, Vec2::new(0.0, 1.95), 0.2, 0.0).len(), 2, "beside the court it stands clear of its wall");
        assert_eq!(strips(&rings, Vec2::X, Vec2::new(0.0, 1.0), 0.2, 0.0).len(), 1);
    }
}
