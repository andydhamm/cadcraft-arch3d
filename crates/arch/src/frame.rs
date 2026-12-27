//! The framing of walls, floors and roofs, worked out from the model: studs with plates, headers,
//! sills and cripples; joists with their rims; rafters with ridges, hips and valleys.
//!
//! It shows how such a house is put together. Nothing here is sized for a load.

use cadcraft_doc::arch::{ArchModel, FrameSettings, Opening, PlanePart, Roof, RoofEdgeKind, RoofPlane, Room, Wall};
use cadcraft_geom::Vec2;

use crate::boards::{Board, Face, Patch, mitre};
use crate::molding_runs::room_rings;
use crate::panelling::strips;

/// What covers each side of a wall's studs (m).
const SKIN: f64 = 0.015;
/// The least and the greatest height of a header (m).
const HEADER: (f64, f64) = (0.14, 0.3);
/// Most members of one kind in one object.
const MOST: usize = 2000;

/// The settings in use, when some part of the model shows its framing.
pub fn settings(model: &ArchModel) -> Option<&FrameSettings> {
    model.frame.as_ref().filter(|f| !f.is_hidden() && f.check().is_ok())
}

/// Why `w` has no studs, in one word; `None` when it has.
pub fn unframed(model: &ArchModel, w: &Wall) -> Option<&'static str> {
    [
        (w.divider, "divider"),
        (w.retaining, "retaining"),
        (w.is_glass(), "glass"),
        (w.cast.is_some(), "cast"),
        (model.is_concrete_wall(w), "concrete"),
        (w.is_curved(), "curved"),
        (!(w.thickness > 0.06), "thin"),
    ]
    .into_iter()
    .find_map(|(is, why)| is.then_some(why))
}

/// The settings when `w` shows its framing.
pub fn of_wall<'a>(model: &'a ArchModel, w: &Wall) -> Option<&'a FrameSettings> {
    settings(model).filter(|f| f.walls && f.shows(w.base_level, w.start.lerp(w.end, 0.5)) && unframed(model, w).is_none())
}

/// The settings when the floor of `room` shows its framing. A deck has a frame of its own and a slab
/// on the ground none.
pub fn of_room<'a>(model: &'a ArchModel, room: &Room) -> Option<&'a FrameSettings> {
    use cadcraft_doc::arch::{FoundationKind, RoomType};
    let slab = || model.foundations.iter().any(|f| f.kind == FoundationKind::Slab && f.level == room.level);
    let middle = || crate::poly::centre(&room.polygon);
    settings(model).filter(|f| f.floors && room.room_type.has_floor() && room.room_type != RoomType::Deck && f.shows(room.level, middle()) && !slab())
}

/// Which planes of `roof` show their framing, by index.
pub fn planes_of(model: &ArchModel, roof: &Roof) -> Vec<usize> {
    let Some(f) = settings(model).filter(|f| f.roofs) else { return Vec::new() };
    let sloped = |p: &RoofPlane| !matches!(p.part, PlanePart::Parapet | PlanePart::Cap) && p.ring.len() >= 3;
    let shown = |p: &RoofPlane| sloped(p) && f.shows(roof.level, crate::poly::centre(&p.ring));
    roof.planes.iter().enumerate().filter(|(_, p)| shown(p)).map(|(i, _)| i).collect()
}

/// How far the frame of `w` runs on past its start and its end: through a corner or up to the
/// wall it meets there.
pub fn wall_ends(model: &ArchModel, w: &Wall) -> [f64; 2] {
    let dir = (w.end - w.start).normalized();
    [w.start, w.end].map(|p| {
        let mut reach = 0.0;
        for o in model.walls.iter().filter(|o| o.id != w.id && !o.divider && o.base_level == w.base_level) {
            let way = (o.end - o.start).normalized();
            if way.cross(dir).abs() < 0.3 || crate::poly::point_segment_dist(p, o.start, o.end) > 0.02 {
                continue;
            }
            let half = (o.thickness / 2.0 - SKIN).max(0.0);
            let corner = p.dist(o.start) < 0.02 || p.dist(o.end) < 0.02;
            // One of two walls runs through their corner, the other stops at it.
            if corner && w.id < o.id && reach >= 0.0 {
                reach = half;
            } else {
                reach = -half;
            }
        }
        reach
    })
}

/// Everything the frame of one wall is laid out from.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct WallFrame {
    pub settings: FrameSettings,
    /// From [`wall_ends`].
    pub ends: [f64; 2],
}

impl WallFrame {
    pub fn new(settings: FrameSettings, ends: [f64; 2]) -> WallFrame {
        WallFrame { settings, ends }
    }

    /// The layout of `w`'s frame, when it shows.
    pub fn of(model: &ArchModel, w: &Wall) -> Option<WallFrame> {
        of_wall(model, w).map(|f| WallFrame::new(f.clone(), wall_ends(model, w)))
    }
}

/// A wall's face while its members are laid out: u along it from its start, heights absolute.
struct Studs<'a> {
    wall: &'a Wall,
    f: &'a FrameSettings,
    base: f64,
    /// The underside of what the wall carries, as (u, height).
    top: Vec<Vec2>,
    out: Vec<Board>,
    /// The stretches full-height studs already stand in.
    taken: Vec<(f64, f64)>,
}

impl Studs<'_> {
    fn height(&self, u: f64) -> f64 {
        let at = |w: &[Vec2]| {
            (u <= w[1].x)
                .then(|| if w[1].x - w[0].x < 1e-9 { w[0].y.min(w[1].y) } else { w[0].y + (w[1].y - w[0].y) * (u - w[0].x) / (w[1].x - w[0].x) })
        };
        let (first, last) = (self.top.first().copied().unwrap_or_default(), self.top.last().copied().unwrap_or_default());
        if u <= first.x { first.y } else { self.top.windows(2).find_map(at).unwrap_or(last.y) }
    }

    /// The footprint over `u0`..`u1`, as deep as the wall's timber.
    fn ring(&self, u0: f64, u1: f64) -> Vec<Vec2> {
        let dir = (self.wall.end - self.wall.start).normalized();
        let n = dir.perp() * ((self.wall.thickness / 2.0 - SKIN).max(0.02));
        let (a, b) = (self.wall.start + dir * u0, self.wall.start + dir * u1);
        vec![a - n, b - n, b + n, a + n]
    }

    fn push(&mut self, part: &'static str, u: (f64, f64), foot: f64, head: (f64, f64), upright: bool) {
        let short = if upright { head.0.min(head.1) } else { head.0 } - foot;
        if u.1 - u.0 < 1e-3 || short < 5e-3 || self.out.len() > MOST {
            return;
        }
        let dir = (self.wall.end - self.wall.start).normalized();
        let mut board = Board { part, ring: self.ring(u.0, u.1), z: (foot, head.0), material: self.f.material.clone(), ..Default::default() };
        if !upright {
            board.along = dir;
        }
        if (head.0 - head.1).abs() > 1e-9 {
            let rise = (head.1 - head.0) / (u.1 - u.0);
            let plane = |z: f64, rise: f64| [dir.x * rise, dir.y * rise, z - rise * (self.wall.start.dot(dir) + u.0)];
            board.tilt = Some(if upright { [plane(foot, 0.0), plane(head.0, rise)] } else { [plane(foot, rise), plane(head.0, rise)] });
        }
        self.out.push(board);
    }

    /// An upright from `foot` to under the top plates.
    fn stud(&mut self, part: &'static str, u0: f64, foot: f64, plates: f64) {
        let u1 = u0 + self.f.stock;
        let (a, b) = (self.height(u0) - plates, self.height(u1) - plates);
        // Under a peak the shorter side counts: its top is cut level.
        let peak = self.height((u0 + u1) / 2.0) - plates > a.max(b) + 1e-6;
        let head = if peak { (a.min(b), a.min(b)) } else { (a, b) };
        self.push(part, (u0, u1), foot, head, true);
    }

    fn free(&self, u0: f64, u1: f64) -> bool {
        self.taken.iter().all(|(a, b)| u1 <= a + 1e-6 || u0 >= b - 1e-6)
    }

    fn full(&mut self, part: &'static str, u0: f64, plates: f64) {
        if self.free(u0, u0 + self.f.stock) {
            self.taken.push((u0, u0 + self.f.stock));
            self.stud(part, u0, self.base + self.f.stock, plates);
        }
    }
}

/// The frame of `wall`, whose solid stands from `base` to `top` and, under a sloped roof, to
/// `roof_top` (along the wall and up from `base`). `openings` have their sills measured from `base`.
pub fn wall_frame(wall: &Wall, frame: &WallFrame, (base, top): (f64, f64), roof_top: Option<&[Vec2]>, openings: &[Opening]) -> Vec<Board> {
    let f = &frame.settings;
    let (len, w) = (wall.start.dist(wall.end), f.stock);
    let (u0, u1) = (-frame.ends[0], len + frame.ends[1]);
    if !(u1 - u0 > 4.0 * w && top - base > 0.3 && len.is_finite()) {
        return Vec::new();
    }
    let line: Vec<Vec2> = match roof_top {
        Some(p) if p.len() >= 2 => p.iter().map(|p| Vec2::new(p.x, base + p.y)).collect(),
        _ => vec![Vec2::new(u0, top), Vec2::new(u1, top)],
    };
    let mut s = Studs { wall, f, base, top: line, out: Vec::new(), taken: Vec::new() };
    // Two plates under whatever the wall carries, square to its slope.
    let steep = s.top.windows(2).map(|w| ((w[1].y - w[0].y) / (w[1].x - w[0].x).max(1e-9)).abs()).fold(0.0, f64::max).min(3.0);
    let plate = w * steep.hypot(1.0);
    let mut breaks: Vec<f64> = std::iter::once(u0).chain(s.top.iter().map(|p| p.x).filter(|x| *x > u0 + 1e-3 && *x < u1 - 1e-3)).collect();
    breaks.push(u1);
    for pair in breaks.windows(2) {
        let (a, b) = (s.height(pair[0] + 1e-9), s.height(pair[1] - 1e-9));
        for k in [1.0, 0.0] {
            s.push("plate", (pair[0], pair[1]), a - (k + 1.0) * plate, (a - k * plate, b - k * plate), false);
        }
    }
    let plates = 2.0 * plate;

    let mut rough: Vec<[f64; 4]> = openings
        .iter()
        .filter(|o| o.kind != cadcraft_doc::arch::OpeningKind::Niche)
        .map(|o| {
            let half = (o.width + crate::opening::cut_allowance(o)) / 2.0;
            // One that runs on past the end of the frame is open up to it.
            [(o.offset - half).max(u0), (o.offset + half).min(u1), base + o.sill, base + o.sill + o.height + crate::opening::cut_allowance(o)]
        })
        .filter(|r| r.iter().all(|v| v.is_finite()) && r[1] - r[0] > w)
        .collect();
    rough.sort_by(|a, b| a[0].total_cmp(&b[0]));
    // The foot plate, open where a door stands.
    let doors: Vec<Patch> = rough.iter().filter(|r| r[2] < base + 2.0 * w).map(|r| Patch::new(r[0], r[1], base - 1.0, base + 1.0)).collect();
    for p in Patch::new(u0, u1, base, base + w).minus(&doors) {
        s.push("plate", (p.u0, p.u1), base, (base + w, base + w), false);
    }
    for r in &rough {
        opening_frame(&mut s, *r, (u0, u1), plates);
        // The studs' layout passes over the opening itself.
        s.taken.push((r[0] - w, r[1] + w));
    }
    // Two studs at each end; where the wall runs through a corner, one more to fix the other wall to.
    for (from, way, reach) in [(u0, 1.0, frame.ends[0]), (u1 - w, -1.0, frame.ends[1])] {
        s.full("post", from, plates);
        s.full("post", from + way * w, plates);
        if reach > w {
            s.full("post", from + way * (2.0 * reach), plates);
        }
    }
    let count = (((u1 - u0 - w) / f.stud_spacing).floor() as usize).min(MOST);
    for k in 1..=count {
        s.full("stud", u0 + f.stud_spacing * k as f64, plates);
    }
    s.out
}

/// The studs beside a rough opening `[from, to, sill, head]`, its header, its sill, and the short
/// studs over and under them on the wall's own spacing. The frame runs between `ends`: where it ends beside the
/// opening there is only room for one stud, or none.
fn opening_frame(s: &mut Studs, [from, to, sill, head]: [f64; 4], ends: (f64, f64), plates: f64) {
    let w = s.f.stock;
    let low = s.base + w;
    let fits = |u: f64| u >= ends.0 - 1e-9 && u + w <= ends.1 + 1e-9;
    for u in [from - 2.0 * w, to + w].into_iter().filter(|u| fits(*u)) {
        s.full("stud", u, plates);
    }
    let (left, right) = ((from - w).max(ends.0), (to + w).min(ends.1));
    let under = s.height(left).min(s.height(right)) - plates;
    let head = head.min(under);
    for u in [from - w, to].into_iter().filter(|u| fits(*u)) {
        s.push("trimmer", (u, u + w), low, (head, head), true);
    }
    let deep = ((to - from) / 8.0).clamp(HEADER.0, HEADER.1).min(under - head);
    let lintel = head + deep.max(0.0);
    s.push("header", (left, right), head, (lintel, lintel), false);
    let window = sill > s.base + 2.0 * w;
    if window {
        s.push("sill", (from, to), sill - w, (sill, sill), false);
    }
    let step = s.f.stud_spacing;
    let count = (((to - from) / step).ceil() as usize).clamp(1, MOST);
    let gap = (to - from - w) / count as f64;
    for k in 0..=count {
        let u = from + gap * k as f64;
        if window {
            s.push("cripple", (u, u + w), low, (sill - w, sill - w), true);
        }
        s.stud("cripple", u, lintel, plates);
    }
}

/// The joists under `room`'s floor with the rim round them.
pub fn floor_frame(model: &ArchModel, room: &Room) -> Vec<Board> {
    let (Some(f), Some(level)) = (of_room(model, room), model.level(room.level)) else { return Vec::new() };
    let top = level.elevation + crate::floor::room_offset(room);
    let depth = f.joist_depth.min(level.structure);
    let rings = room_rings(room);
    let Some(outer) = rings.first() else { return Vec::new() };
    if !(depth > 0.02) {
        return Vec::new();
    }
    let z = (top - depth, top);
    let mut out = Vec::new();
    for ring in &rings {
        let n = ring.len();
        let way = |i: usize| (ring[(i + 1) % n] - ring[i % n]).normalized();
        for i in 0..n {
            let mut face = Face::new(ring[i], ring[(i + 1) % n], false);
            face.mitre = [mitre(way(i + n - 1), way(i), false).unwrap_or(0.0), mitre(way(i), way(i + 1), false).unwrap_or(0.0)];
            if face.len() > 3.0 * f.stock {
                out.push(face.board("rim", Patch::new(0.0, face.len(), z.0, z.1), (0.0, f.stock), &f.material));
            }
        }
    }
    let along = crate::panelling::short_way(outer);
    let across = along.perp();
    let (lo, hi) = crate::panelling::extent(outer, across);
    let count = (((hi - lo) / f.joist_spacing).floor() as usize).min(MOST);
    for k in 1..=count {
        let s = lo + f.joist_spacing * k as f64;
        if hi - s > 1.6 * f.stock {
            for ring in strips(&rings, along, across * s, f.stock, f.stock) {
                out.push(Board { part: "joist", ring, z, along, material: f.material.clone(), ..Default::default() });
            }
        }
    }
    out
}

/// The rafters in the planes of `roof` that show their framing, with the ridges, hips and valleys
/// they meet in.
pub fn roof_frame(model: &ArchModel, roof: &Roof) -> Vec<Board> {
    let shown = planes_of(model, roof);
    let Some(f) = settings(model).filter(|_| !shown.is_empty()) else { return Vec::new() };
    let mut out = Vec::new();
    let cuts: Vec<crate::dormer::Built> = crate::dormer::standing_in(model).into_iter().filter(|b| b.roof == roof.id).collect();
    let mut planes: Vec<RoofPlane> = Vec::new();
    for (i, p) in shown.iter().filter_map(|i| Some((*i, roof.planes.get(*i)?))) {
        let holes: Vec<&[Vec2]> = cuts.iter().filter(|b| b.plane == i).map(|b| b.hole.as_slice()).collect();
        for p in crate::roof_parts::strips(p) {
            rafters(&mut out, &p, f, &holes);
            planes.push(p);
        }
    }
    for e in &roof.edges {
        let part = match e.kind {
            RoofEdgeKind::Ridge => "ridge",
            RoofEdgeKind::Hip => "hip",
            RoofEdgeKind::Valley => "valley",
            RoofEdgeKind::Knee => "purlin",
            _ => continue,
        };
        let mid = e.a.lerp(e.b, 0.5);
        let on = |p: &&RoofPlane| p.ring.iter().zip(p.ring.iter().cycle().skip(1)).any(|(a, b)| crate::poly::point_segment_dist(mid, *a, *b) < 1e-3);
        let Some(plane) = planes.iter().find(on) else { continue };
        let (dir, len, rise) = ((e.b - e.a).normalized(), e.a.dist(e.b), e.zb - e.za);
        if !(len > 4.0 * f.stock) || !rise.is_finite() {
            continue;
        }
        // It stops short of the piece it runs into, and stays under the covering beside it.
        let (a, b) = (e.a + dir * f.stock, e.b - dir * f.stock);
        let n = dir.perp() * (f.stock / 2.0);
        let deep = depth_of(plane, f) * 1.15;
        let slope = rise / len;
        let foot = e.za + depth_of(plane, f) - deep - plane.slope.abs() * f.stock / 2.0;
        let at = |z: f64| [dir.x * slope, dir.y * slope, z - slope * e.a.dot(dir)];
        out.push(Board {
            part,
            ring: vec![a - n, b - n, b + n, a + n],
            z: (foot, foot + deep),
            along: dir,
            tilt: Some([at(foot), at(foot + deep)]),
            material: f.material.clone(),
            ..Default::default()
        });
    }
    out
}

/// The upright depth of a rafter in `p`, no more than the roof is thick.
fn depth_of(p: &RoofPlane, f: &FrameSettings) -> f64 {
    f.rafter_depth.min(p.thickness) * p.slope.hypot(1.0)
}

/// The rafters of `p`, with the headers and the trimmers that carry them round the `holes` in it.
fn rafters(out: &mut Vec<Board>, p: &RoofPlane, f: &FrameSettings, holes: &[&[Vec2]]) {
    let [x0, y0, x1, y1] = p.base_edge;
    let eave = (Vec2::new(x1, y1) - Vec2::new(x0, y0)).normalized();
    let up = eave.perp();
    let (Some(at), Some(uphill)) = (crate::ceiling::underside_z_of(p, Vec2::ZERO), crate::ceiling::underside_z_of(p, up)) else { return };
    let deep = depth_of(p, f);
    if !(deep > 0.02) || p.ring.len() < 3 {
        return;
    }
    let slope = uphill - at;
    let plane = |z: f64| [up.x * slope, up.y * slope, z];
    let mut push = |part: &'static str, ring: Vec<Vec2>, along: Vec2| {
        let foot = ring.iter().map(|q| at + slope * q.dot(up)).fold(f64::INFINITY, f64::min);
        out.push(Board {
            part,
            ring,
            z: (foot, foot + deep),
            along,
            tilt: Some([plane(at), plane(at + deep)]),
            material: f.material.clone(),
            ..Default::default()
        });
    };
    let on_plane = |s: f64| strips(std::slice::from_ref(&p.ring), up, eave * s, f.stock, f.stock / 2.0);
    let (w, extent) = (f.stock, crate::panelling::extent);
    let (lo, hi) = extent(&p.ring, eave);
    // Every hole along the eave and up the slope. Holes that share a trimmer are framed as one.
    let mut wells: Vec<Patch> = Vec::new();
    for hole in holes {
        let ((u0, u1), (z0, z1)) = (extent(hole, eave), extent(hole, up));
        let mut well = Patch::new(u0, u1, z0, z1);
        wells.retain(|o| {
            let apart = o.u1 + 2.0 * w <= well.u0 || o.u0 >= well.u1 + 2.0 * w || o.z1 + 2.0 * w <= well.z0 || o.z0 >= well.z1 + 2.0 * w;
            if !apart {
                well = Patch::new(well.u0.min(o.u0), well.u1.max(o.u1), well.z0.min(o.z0), well.z1.max(o.z1));
            }
            apart
        });
        wells.push(well);
    }
    // `ring`, a piece along the slope from `s` to `t`, without what lies in a well or its headers.
    let clear = |ring: Vec<Vec2>, (s, t): (f64, f64)| {
        let mut parts = vec![ring];
        for h in wells.iter().filter(|h| s < h.u1 - 1e-6 && t > h.u0 + 1e-6) {
            let cut = |r: &Vec<Vec2>| [(f64::NEG_INFINITY, h.z0 - w), (h.z1 + w, f64::INFINITY)].map(|(a, b)| crate::panelling::between(r, up, a, b));
            parts = parts.iter().flat_map(cut).filter(|r| r.len() >= 3).collect();
        }
        parts
    };
    let mut beside: Vec<(f64, f64)> = Vec::new();
    for h in &wells {
        for s in [h.u0 - w, h.u1] {
            beside.push((s, s + w));
            for ring in on_plane(s + w / 2.0).into_iter().flat_map(|r| clear(r, (s, s + w))) {
                push("trimmer", ring, up);
            }
        }
        for z in [h.z0 - w, h.z1] {
            let ring = [(h.u0, z), (h.u1, z), (h.u1, z + w), (h.u0, z + w)].map(|(u, v)| eave * u + up * v).to_vec();
            if ring.iter().all(|q| cadcraft_geom::point_in_polygon(&p.ring, *q)) {
                push("header", ring, eave);
            }
        }
    }
    let bays = (((hi - lo - w) / f.rafter_spacing).round().max(1.0) as usize).min(MOST);
    let gap = (hi - lo - w - 2e-3) / bays as f64;
    for k in 0..=bays {
        let s = lo + 1e-3 + gap * k as f64;
        // A trimmer stands in for a rafter in the same place.
        if beside.iter().any(|(a, b)| s < b - 1e-6 && s + w > a + 1e-6) {
            continue;
        }
        for ring in on_plane(s + w / 2.0).into_iter().flat_map(|r| clear(r, (s, s + w))) {
            push("rafter", ring, up);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cadcraft_doc::arch::{FrameArea, OpeningKind, RoomType};

    fn house() -> ArchModel {
        let mut m = ArchModel::default();
        let c = [(0.0, 0.0), (8.0, 0.0), (8.0, 6.0), (0.0, 6.0)].map(|(x, y)| Vec2::new(x, y));
        for i in 0..4 {
            m.push_wall(Wall::new(c[i], c[(i + 1) % 4], 0.2));
        }
        let polygon = [(0.1, 0.1), (7.9, 0.1), (7.9, 5.9), (0.1, 5.9)].map(|(x, y)| Vec2::new(x, y)).to_vec();
        m.rooms.push(Room { polygon, room_type: RoomType::Living, ..Default::default() });
        m.frame = Some(FrameSettings { whole: true, ..Default::default() });
        m
    }

    fn frame_of(m: &ArchModel, i: usize) -> Vec<Board> {
        let w = &m.walls[i];
        let frame = WallFrame::of(m, w).expect("shown");
        let on: Vec<Opening> = m.openings.iter().filter(|o| o.host == w.id).cloned().collect();
        wall_frame(w, &frame, (0.0, 2.4), None, &on)
    }

    fn count(b: &[Board], part: &str) -> usize {
        b.iter().filter(|b| b.part == part).count()
    }

    fn volume(b: &Board) -> f64 {
        crate::join::polygon_area(&b.ring) * (b.z.1 - b.z.0)
    }

    #[test]
    fn a_plain_wall_has_plates_studs_on_centre_and_posts_at_its_corners() {
        let m = house();
        let b = frame_of(&m, 0);
        // Wall 0 runs through both corners: 8 + 2 (0.1 - 0.015).
        assert_eq!(wall_ends(&m, &m.walls[0]), [0.085, 0.085]);
        assert_eq!(wall_ends(&m, &m.walls[2]), [-0.085, 0.085]);
        assert_eq!((count(&b, "plate"), count(&b, "post")), (3, 6));
        assert_eq!(count(&b, "stud"), 20, "8.17 long at 0.4");
        let xs: Vec<f64> = b.iter().filter(|b| b.part == "stud").map(|b| b.ring[0].x).collect();
        assert!(xs.windows(2).all(|w| (w[1] - w[0] - 0.4).abs() < 1e-9));
        assert!(b.iter().all(|b| b.z.0 >= -1e-9 && b.z.1 <= 2.4 + 1e-9 && volume(b) > 0.0));
        let stud = b.iter().find(|b| b.part == "stud").expect("a stud");
        assert!((stud.z.0 - 0.038).abs() < 1e-9 && (stud.z.1 - (2.4 - 0.076)).abs() < 1e-9);
    }

    #[test]
    fn openings_get_headers_trimmers_sills_and_cripples_and_no_two_pieces_overlap() {
        let mut m = house();
        let w = m.walls[0].id;
        m.push_opening(Opening { host: w, offset: 2.0, width: 0.9, height: 2.05, ..Default::default() });
        m.push_opening(Opening { host: w, offset: 5.0, width: 1.6, height: 1.1, sill: 0.9, kind: OpeningKind::Window, ..Default::default() });
        let b = frame_of(&m, 0);
        assert_eq!((count(&b, "header"), count(&b, "trimmer"), count(&b, "sill")), (2, 4, 1));
        assert_eq!(count(&b, "plate"), 4, "the foot plate is open at the door");
        assert!(count(&b, "cripple") >= 6);
        let span = |b: &Board| (b.ring[0].x, b.ring[1].x);
        for (i, a) in b.iter().enumerate() {
            for c in &b[i + 1..] {
                let (p, q) = (span(a), span(c));
                let apart = p.1 <= q.0 + 1e-6 || q.1 <= p.0 + 1e-6 || a.z.1 <= c.z.0 + 1e-6 || c.z.1 <= a.z.0 + 1e-6;
                assert!(apart, "{} {:?} {:?} / {} {:?} {:?}", a.part, p, a.z, c.part, q, c.z);
            }
        }
        // Nothing stands in the door or the window.
        let inside = |b: &Board, u: f64, z: f64| span(b).0 < u && span(b).1 > u && b.z.0 < z && b.z.1 > z;
        assert!(!b.iter().any(|b| inside(b, 2.0, 1.0) || inside(b, 5.0, 1.5) || inside(b, 1.6, 0.02)));
    }

    #[test]
    fn a_gable_wall_follows_the_roof() {
        let m = house();
        let w = &m.walls[1];
        let frame = WallFrame::of(&m, w).expect("shown");
        let roof = [Vec2::new(-0.1, 2.4), Vec2::new(3.0, 4.0), Vec2::new(6.1, 2.4)];
        let b = wall_frame(w, &frame, (0.0, 2.4), Some(&roof), &[]);
        let top = |b: &Board| {
            let dir = Vec2::new(0.0, 1.0);
            b.tilt.map_or(b.z.1, |[_, t]| b.ring.iter().map(|p| t[0] * p.x + t[1] * p.dot(dir) + t[2]).fold(f64::NEG_INFINITY, f64::max))
        };
        let highest = b.iter().filter(|b| b.part == "stud").map(top).fold(0.0, f64::max);
        assert!(highest > 3.7 && highest < 4.0, "{highest}");
        assert_eq!(count(&b, "plate"), 5, "two plates up each slope and one at the foot");
        assert!(b.iter().map(top).fold(0.0, f64::max) < 4.0 + 1e-6);
    }

    #[test]
    fn joists_span_the_short_way_between_the_rims() {
        let m = house();
        let b = floor_frame(&m, &m.rooms[0]);
        assert_eq!((count(&b, "rim"), count(&b, "joist")), (4, 19));
        for j in b.iter().filter(|b| b.part == "joist") {
            let (lo, hi) = crate::panelling::extent(&j.ring, Vec2::Y);
            assert!((lo - 0.138).abs() < 1e-6 && (hi - 5.862).abs() < 1e-6 && (j.z.1).abs() < 1e-9 && (j.z.0 + 0.24).abs() < 1e-9);
        }
    }

    #[test]
    fn only_what_the_area_holds_shows_its_framing() {
        let mut m = house();
        let ring = [(-1.0, -1.0), (9.0, -1.0), (9.0, 1.0), (-1.0, 1.0)].map(|(x, y)| Vec2::new(x, y)).to_vec();
        m.frame = Some(FrameSettings { areas: vec![FrameArea { ring, ..Default::default() }], ..Default::default() });
        assert!(of_wall(&m, &m.walls[0]).is_some() && of_wall(&m, &m.walls[1]).is_none() && of_room(&m, &m.rooms[0]).is_none());
        m.frame = Some(FrameSettings { whole: true, walls: false, ..Default::default() });
        assert!(of_wall(&m, &m.walls[0]).is_none() && of_room(&m, &m.rooms[0]).is_some());
        m.frame = Some(FrameSettings::default());
        assert!(settings(&m).is_none());
    }

    #[test]
    fn walls_that_are_not_built_of_timber_have_no_studs_and_say_why() {
        let mut m = house();
        let concrete = crate::foundation::concrete_wall_type();
        m.walls[0].wall_type = concrete.name.clone();
        m.walls[1].cast = Some(Default::default());
        m.walls[2].wall_type = "Glass".into();
        assert_eq!(unframed(&m, &m.walls[0]), Some("concrete"), "known by its name in a drawing without the type");
        m.types.push(concrete);
        let why: Vec<Option<&str>> = m.walls.iter().map(|w| unframed(&m, w)).collect();
        assert_eq!(why, [Some("concrete"), Some("cast"), Some("glass"), None]);
        assert!(m.walls.iter().all(|w| of_wall(&m, w).is_some() == unframed(&m, w).is_none()));
        // A stud wall behind a thin concrete face keeps its studs.
        let layer = |name: &str, thickness: f64| cadcraft_doc::arch::WallLayer { name: name.into(), thickness, ..Default::default() };
        m.types.last_mut().expect("just added").layers = vec![layer("concrete", 0.05), layer("stud", 0.14)];
        assert_eq!(unframed(&m, &m.walls[0]), None);
    }

    #[test]
    fn a_door_at_the_very_end_of_a_wall_stays_open() {
        let mut m = house();
        m.walls.iter_mut().for_each(|w| w.thickness = 0.3);
        let host = m.walls[2].id;
        for m in crate::drawn::every_way(&m).into_iter().chain([m.clone()]) {
            for gap in [0.15, 0.16, 0.2, 0.25, 0.3] {
                for at_end in [false, true] {
                    let mut m = m.clone();
                    let mid = gap + 0.45;
                    let offset = if at_end { 8.0 - mid } else { mid };
                    m.push_opening(Opening { host, offset, width: 0.9, height: 2.05, ..Default::default() });
                    let b = frame_of(&m, 2);
                    let start = m.walls[2].start;
                    let u = |p: &Vec2| (*p - start).dot((m.walls[2].end - start).normalized());
                    let on = |b: &Board| b.ring.iter().map(u).fold((f64::INFINITY, f64::NEG_INFINITY), |(a, c), s| (a.min(s), c.max(s)));
                    for z in [0.02, 1.0, 1.9] {
                        assert!(!b.iter().any(|b| on(b).0 < offset && on(b).1 > offset && b.z.0 < z && b.z.1 > z), "{gap} {at_end} at {z}");
                        let inner = |b: &&Board| on(b).1 > offset - 0.44 && on(b).0 < offset + 0.44 && b.z.0 < z && b.z.1 > z;
                        assert!(!b.iter().any(|b| inner(&b)), "{gap} {at_end} at {z}");
                    }
                    assert_eq!(count(&b, "header"), 1);
                    let ends = wall_ends(&m, &m.walls[2]);
                    assert!(b.iter().all(|b| on(b).0 >= -ends[0] - 1e-9 && on(b).1 <= 8.0 + ends[1] + 1e-9), "nothing runs past the wall");
                    for (i, a) in b.iter().enumerate() {
                        for c in &b[i + 1..] {
                            let (p, q) = (on(a), on(c));
                            assert!(p.1 <= q.0 + 1e-6 || q.1 <= p.0 + 1e-6 || a.z.1 <= c.z.0 + 1e-6 || c.z.1 <= a.z.0 + 1e-6, "{a:?} {c:?}");
                        }
                    }
                }
            }
        }
    }
}
