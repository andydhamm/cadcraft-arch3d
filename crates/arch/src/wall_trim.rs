//! The boards of a wall's exterior trim, worked out from the outline of its building: corner
//! boards, frieze, belt and water table, and the base in a second material with its cap.

use std::collections::BTreeMap;

use cadcraft_doc::arch::{ArchId, ArchModel, Side, Wall, WallTrim};
use cadcraft_geom::Vec2;

use crate::boards::{Board, Face, Patch, mitre, openings_on};
use crate::molding_runs::wall_z_span;

/// The sharpest corner that still counts as straight on (degrees).
const STRAIGHT: f64 = 20.0;

/// A stretch of a wall's outside along one straight side of its building.
#[derive(Clone, Debug)]
struct Stretch<'a> {
    wall: &'a Wall,
    trim: &'a WallTrim,
    a: Vec2,
    b: Vec2,
    /// The stretch round the corner at each end and the turn into it (degrees, above zero for a
    /// corner that stands out); `None` where the wall ends free or runs on straight.
    turn: [Option<f64>; 2],
    next: [Option<usize>; 2],
}

/// The boards of every trimmed wall. Empty when no wall has trim.
pub fn wall_boards(model: &ArchModel) -> BTreeMap<ArchId, Vec<Board>> {
    let mut out: BTreeMap<ArchId, Vec<Board>> = BTreeMap::new();
    let levels: std::collections::BTreeSet<u32> = model.walls.iter().filter(|w| trim_of(w).is_some()).map(|w| w.base_level).collect();
    for level in levels {
        let stretches = stretches(model, level);
        for s in &stretches {
            out.entry(s.wall.id).or_default().extend(boards_of(model, s, &stretches));
        }
    }
    out.retain(|_, boards| !boards.is_empty());
    out
}

/// The stretch of the side from `a` along `dir` that `wall`, its outer face on it, stands along; `None` when it
/// stands elsewhere.
fn along_side(wall: &Wall, a: Vec2, dir: Vec2) -> Option<(f64, f64)> {
    let off = |p: Vec2| (p - a).dot(dir.perp()) - wall.thickness / 2.0;
    if !(off(wall.start).abs() <= 1e-3 && off(wall.end).abs() <= 1e-3) {
        return None;
    }
    let (p, q) = ((wall.start - a).dot(dir), (wall.end - a).dot(dir));
    Some((p.min(q), p.max(q)))
}

/// The face of `w` that is outside its building, whichever way the wall was drawn; `None` for a wall that is no
/// outside wall of one.
pub fn outside(model: &ArchModel, w: &Wall) -> Option<Side> {
    let way = (w.end - w.start).normalized();
    let edges = crate::roof::outer_footprints(model, w.base_level).into_iter().flat_map(|fp| fp.edges);
    // The outline runs with the building on its left.
    edges.into_iter().find_map(|e| {
        let (dir, len) = ((e.b - e.a).normalized(), e.a.dist(e.b));
        let on = if w.is_curved() { e.wall == w.id } else { along_side(w, e.a, dir).is_some_and(|(lo, hi)| lo < len - 1e-3 && hi > 1e-3) };
        on.then_some(if way.dot(dir) > 0.0 { Side::Right } else { Side::Left })
    })
}

/// The trim of a wall that can carry it.
fn trim_of(w: &Wall) -> Option<&WallTrim> {
    w.trim.as_ref().filter(|t| !t.is_empty() && t.check().is_ok() && !w.divider && !w.is_curved())
}

fn stretches(model: &ArchModel, level: u32) -> Vec<Stretch<'_>> {
    let walls: Vec<(&Wall, &WallTrim)> = model.walls.iter().filter(|w| w.base_level == level).filter_map(|w| Some((w, trim_of(w)?))).collect();
    let mut out: Vec<Stretch> = Vec::new();
    for fp in crate::roof::outer_footprints(model, level) {
        let n = fp.edges.len();
        let way = |i: usize| fp.edges.get(i % n).map_or(Vec2::ZERO, |e| (e.b - e.a).normalized());
        // Per side of the building, the stretches at its start and its end.
        let mut ends: Vec<[Option<usize>; 2]> = vec![[None; 2]; n];
        for (i, e) in fp.edges.iter().enumerate() {
            let (dir, len) = (way(i), e.a.dist(e.b));
            for (wall, trim) in &walls {
                let Some((lo, hi)) = along_side(wall, e.a, dir) else { continue };
                let reach = 2.0 * wall.thickness;
                let (lo, hi) = (if lo < reach { 0.0 } else { lo }, if hi > len - reach { len } else { hi });
                if hi - lo < 1e-3 || lo > len || hi < 0.0 {
                    continue;
                }
                let corner = |turn: f64| (turn.to_degrees().abs() > STRAIGHT).then_some(turn.to_degrees());
                let turn = [
                    if lo < 1e-6 { corner(way(i + n - 1).cross(dir).atan2(way(i + n - 1).dot(dir))) } else { None },
                    if hi > len - 1e-6 { corner(dir.cross(way(i + 1)).atan2(dir.dot(way(i + 1)))) } else { None },
                ];
                for (k, at_end) in [(0, lo < 1e-6), (1, hi > len - 1e-6)] {
                    if at_end && let Some(slot) = ends.get_mut(i).and_then(|e| e.get_mut(k)) {
                        *slot = Some(out.len());
                    }
                }
                out.push(Stretch { wall, trim, a: e.a + dir * lo, b: e.a + dir * hi, turn, next: [None; 2] });
            }
        }
        for i in 0..n {
            let (here, there) = (ends.get(i).and_then(|e| e[1]), ends.get((i + 1) % n).and_then(|e| e[0]));
            if let (Some(s), Some(t)) = (here, there) {
                if let Some(x) = out.get_mut(s) {
                    x.next[1] = Some(t);
                }
                if let Some(x) = out.get_mut(t) {
                    x.next[0] = Some(s);
                }
            }
        }
    }
    // A wall that is no outside wall of a building shows its trim on its right face, end to end.
    for (wall, trim) in walls {
        if !out.iter().any(|s| s.wall.id == wall.id) {
            let out_of = -(wall.end - wall.start).normalized().perp() * (wall.thickness / 2.0);
            out.push(Stretch { wall, trim, a: wall.start + out_of, b: wall.end + out_of, turn: [Some(90.0); 2], next: [None; 2] });
        }
    }
    out
}

/// A level board of a wall: its part, heights and thickness.
type Band = (&'static str, f64, f64, f64);

/// The level boards of `s`, and the heights its corner boards run between.
fn bands(model: &ArchModel, s: &Stretch) -> Option<(Vec<Band>, (f64, f64))> {
    let (foot, top) = wall_z_span(model, s.wall)?;
    let t = s.trim;
    let mut out: Vec<Band> = Vec::new();
    let mut low = foot;
    if let Some(b) = &t.base {
        let height = b.height.min(top - foot);
        let cap = b.cap.min(height / 2.0);
        out.push(("base", foot, foot + height - cap, b.thickness));
        if cap > 0.0 {
            out.push(("cap", foot + height - cap, foot + height, b.thickness + b.cap_overhang));
        }
        low += height;
    }
    if t.water_table > 0.0 && low + t.water_table < top {
        // It stands out over the boards above it, to throw the water off.
        out.push(("water", low, low + t.water_table, t.thickness * 1.6));
        low += t.water_table;
    }
    let mut high = top;
    if t.frieze > 0.0 && top - t.frieze > low {
        high = top - t.frieze;
        out.push(("frieze", high, top, t.thickness));
    }
    let belt = foot + t.belt_foot(top - foot);
    if t.belt > 0.0 && belt >= low - 1e-9 && belt + t.belt <= high + 1e-9 {
        out.push(("belt", belt, belt + t.belt, t.thickness + t.belt_projection));
    }
    Some((out, (low, high)))
}

/// Whether two boards are one round a corner: the same part at the same heights, as thick.
fn same(a: &Band, b: &Band) -> bool {
    a.0 == b.0 && (a.1 - b.1).abs() < 1e-6 && (a.2 - b.2).abs() < 1e-6 && (a.3 - b.3).abs() < 1e-6
}

fn boards_of(model: &ArchModel, s: &Stretch, all: &[Stretch]) -> Vec<Board> {
    let Some((bands, (low, high))) = self::bands(model, s) else { return Vec::new() };
    let face = Face::new(s.a, s.b, true);
    let (dir, len) = (face.dir(), face.len());
    // The outside is the wall's right face when it runs the building's way.
    let side = if (s.wall.end - s.wall.start).dot(dir) > 0.0 { Side::Right } else { Side::Left };
    let holes = openings_on(model, s.wall, side, s.a, dir);
    let round = |k: usize| s.next[k].and_then(|i| all.get(i));
    let mitre_to = |k: usize| {
        round(k).and_then(|o| {
            let other = (o.b - o.a).normalized();
            if k == 0 { mitre(other, dir, true) } else { mitre(dir, other, true) }
        })
    };
    let others: Vec<Option<Vec<Band>>> = (0..2).map(|k| round(k).and_then(|o| self::bands(model, o)).map(|(b, _)| b)).collect();
    let mut out = Vec::new();
    let corner = s.trim.corner.min(len / 2.0);
    // A corner that stands out, or a free end, carries a corner board.
    let has_corner = |k: usize| corner > 0.0 && s.turn[k].is_some_and(|t| t > 0.0) && high - low > 0.02;
    for band in &bands {
        let (part, z0, z1, thick) = *band;
        let meets = |k: usize| others.get(k).and_then(Option::as_ref).is_some_and(|o| o.iter().any(|b| same(b, band)));
        let f = Face { mitre: [0, 1].map(|k| if meets(k) { mitre_to(k).unwrap_or(0.0) } else { 0.0 }), ..face };
        let inset = |k: usize| if part == "belt" && s.trim.belt_projection == 0.0 && has_corner(k) { corner } else { 0.0 };
        let material = match (part, &s.trim.base) {
            ("base", Some(b)) => &b.material,
            ("cap", Some(b)) => &b.cap_material,
            ("belt", _) if s.trim.belt_material.is_some() => &s.trim.belt_material,
            _ => &s.trim.material,
        };
        out.extend(f.boards(part, Patch::new(inset(0), len - inset(1), z0, z1), &holes, (0.0, thick), material));
    }
    for k in [0, 1].into_iter().filter(|k| has_corner(*k)) {
        let meets = round(k).is_some_and(|o| o.trim.corner > 0.0 && (o.trim.thickness - s.trim.thickness).abs() < 1e-6);
        let mut f = face;
        if meets {
            f.mitre[k] = mitre_to(k).unwrap_or(0.0);
        }
        let r = if k == 0 { Patch::new(0.0, corner, low, high) } else { Patch::new(len - corner, len, low, high) };
        let boards = f.boards("corner", r, &holes, (0.0, s.trim.thickness), &s.trim.material);
        out.extend(boards.into_iter().map(|b| Board { along: Vec2::ZERO, ..b }));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use cadcraft_doc::arch::{Opening, WallBase};

    /// An L of outside walls 0.2 thick, the first trimmed with everything.
    fn house(trim: &WallTrim, on: &[usize]) -> ArchModel {
        let mut m = ArchModel::default();
        let pts = [(0.0, 0.0), (8.0, 0.0), (8.0, 4.0), (4.0, 4.0), (4.0, 7.0), (0.0, 7.0)].map(|(x, y)| Vec2::new(x, y));
        for i in 0..6 {
            let mut w = Wall::new(pts[i], pts[(i + 1) % 6], 0.2);
            w.trim = on.contains(&i).then(|| trim.clone());
            m.push_wall(w);
        }
        m
    }

    fn all() -> WallTrim {
        let base = WallBase { height: 0.9, thickness: 0.1, cap: 0.05, cap_overhang: 0.02, material: Some("brick".into()), ..Default::default() };
        WallTrim { corner: 0.12, frieze: 0.2, water_table: 0.15, belt: 0.1, belt_at: 1.6, base: Some(base), ..Default::default() }
    }

    fn x(b: &Board) -> (f64, f64) {
        b.ring.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(a, c), p| (a.min(p.x), c.max(p.x)))
    }

    #[test]
    fn the_front_of_a_house_gets_every_board_at_its_height() {
        let m = house(&all(), &[0, 1, 2, 3, 4, 5]);
        let boards = wall_boards(&m);
        assert_eq!(boards.len(), 6);
        let front = &boards[&ArchId(0)];
        let one = |part: &str| front.iter().filter(|b| b.part == part).collect::<Vec<_>>();
        for (part, z) in [("base", (0.0, 0.85)), ("cap", (0.85, 0.9)), ("water", (0.9, 1.05)), ("frieze", (2.2, 2.4)), ("belt", (1.6, 1.7))] {
            assert_eq!(one(part).len(), 1, "{part}");
            let b = one(part)[0];
            assert!((b.z.0 - z.0).abs() < 1e-9 && (b.z.1 - z.1).abs() < 1e-9, "{part} {:?}", b.z);
        }
        // Round both outside corners the base grows by its thickness; the wall's face is 8.2 long.
        let (lo, hi) = x(one("base")[0]);
        assert!((lo + 0.2).abs() < 1e-6 && (hi - 8.2).abs() < 1e-6, "{lo} {hi}");
        assert_eq!(one("corner").len(), 2);
        assert!(one("corner").iter().all(|b| (b.z.0 - 1.05).abs() < 1e-9 && (b.z.1 - 2.2).abs() < 1e-9 && b.along == Vec2::ZERO));
        let (lo, hi) = x(one("belt")[0]);
        assert!((lo - 0.02).abs() < 1e-6 && (hi - 7.98).abs() < 1e-6, "the belt runs between the corner boards: {lo} {hi}");
        // The inside corner of the L has a board on neither wall.
        let corners = |id: u32| boards[&ArchId(id)].iter().filter(|b| b.part == "corner").count();
        assert_eq!((corners(2), corners(3)), (1, 1));
    }

    #[test]
    fn a_door_cuts_the_low_boards_and_a_neighbour_without_trim_gets_a_square_end() {
        let mut m = house(&all(), &[0]);
        m.push_opening(Opening { host: ArchId(0), offset: 4.0, width: 1.0, height: 2.1, ..Default::default() });
        let boards = wall_boards(&m);
        let front = &boards[&ArchId(0)];
        let count = |part: &str| front.iter().filter(|b| b.part == part).count();
        assert_eq!((count("base"), count("belt"), count("frieze")), (2, 2, 1));
        assert!(front.iter().all(|b| x(b).0 > -0.1001 && x(b).1 < 8.1001), "no board runs past the corner of the bare wall beside it");
        let gap = front.iter().filter(|b| b.part == "base").map(x).fold((0.0f64, 9.0f64), |g, r| if r.0 < 1.0 { (r.1, g.1) } else { (g.0, r.0) });
        assert!((gap.0 - (4.0 - 0.58)).abs() < 1e-6 && (gap.1 - 4.58).abs() < 1e-6, "from casing to casing: {gap:?}");
    }

    #[test]
    fn a_wall_on_its_own_is_trimmed_on_its_right_and_a_curved_or_untrimmed_one_not_at_all() {
        let mut m = ArchModel::default();
        assert!(wall_boards(&m).is_empty());
        let mut w = Wall::new(Vec2::ZERO, Vec2::new(3.0, 0.0), 0.2);
        w.trim = Some(all());
        m.push_wall(w);
        let boards = wall_boards(&m);
        assert!(boards[&ArchId(0)].iter().flat_map(|b| &b.ring).all(|p| p.y <= -0.1 + 1e-9));
        assert_eq!(boards[&ArchId(0)].iter().filter(|b| b.part == "corner").count(), 2);
        m.walls[0].trim = Some(WallTrim::default());
        assert!(wall_boards(&m).is_empty(), "trim with no board");
    }

    /// The boards as plain numbers in one order, whatever way they were laid.
    fn sorted(m: &ArchModel) -> Vec<String> {
        let near = |v: f64| (v * 1e5).round() as i64;
        let mut out: Vec<String> = Vec::new();
        for (id, b) in wall_boards(m).iter().flat_map(|(id, v)| v.iter().map(move |b| (id, b))) {
            let mut ring: Vec<(i64, i64)> = b.ring.iter().map(|p| (near(p.x), near(p.y))).collect();
            ring.sort_unstable();
            out.push(format!("{id:?} {} {ring:?} {} {} {:?}", b.part, near(b.z.0), near(b.z.1), b.material));
        }
        out.sort();
        out
    }

    #[test]
    fn a_house_has_the_same_trim_whichever_way_its_walls_were_drawn() {
        let mut m = house(&all(), &[0, 1, 2, 3, 4, 5]);
        m.push_opening(Opening { host: ArchId(0), offset: 3.0, width: 1.0, height: 2.1, ..Default::default() });
        // Its casing is on both faces: the plain one names a face, not the outside.
        m.openings[0].casing_sides = cadcraft_doc::arch::OpeningSides::BOTH;
        let want = sorted(&m);
        for (k, turned) in crate::drawn::every_way(&m).iter().enumerate() {
            assert_eq!(sorted(turned), want, "way {k}");
            for w in &turned.walls {
                let out = if outside(turned, w) == Some(Side::Left) { 1.0 } else { -1.0 };
                let mid = w.start.mid(w.end) + (w.end - w.start).normalized().perp() * out;
                let ring: Vec<Vec2> = m.walls.iter().map(|w| w.start).collect();
                assert!(!cadcraft_geom::point_in_polygon(&ring, mid), "way {k}: {:?}", w.id);
            }
        }
        // A wall inside the house has no outside.
        let id = m.push_wall(Wall { exterior: false, ..Wall::new(Vec2::new(4.0, 0.0), Vec2::new(4.0, 4.0), 0.1) });
        assert_eq!(m.wall(id).and_then(|w| outside(&m, w)), None);
    }

    #[test]
    fn a_round_topped_window_is_trimmed_up_to_its_arch() {
        let mut m = house(&all(), &[0]);
        let top = cadcraft_doc::arch::OpeningTop::Round;
        let kind = cadcraft_doc::arch::OpeningKind::Window;
        m.push_opening(Opening { offset: 4.0, width: 1.0, height: 1.2, sill: 0.95, kind, top, casing_width: 0.0, ..Default::default() });
        let boards = wall_boards(&m);
        // Its frame ends at 2.18.
        // The frieze runs on over it.
        let frieze = boards[&ArchId(0)].iter().filter(|b| b.part == "frieze").count();
        assert_eq!(frieze, 1);
        m.openings[0].sill = 0.6;
        // Now the belt runs across the arch, which springs at 1.3 and is 0.4 wide at 1.7.
        let covered = |u: f64, z: f64| {
            wall_boards(&m)[&ArchId(0)].iter().any(|b| {
                let (lo, hi) = x(b);
                let foot = b.tilt.map_or(b.z.0, |[f, _]| f[0] * u + f[1] * b.ring[0].y + f[2]);
                b.part == "belt" && lo < u && hi > u && foot < z && b.z.1 > z
            })
        };
        assert!(covered(3.6, 1.68) && covered(4.4, 1.68), "beside the arch the belt goes on");
        assert!(!covered(4.0, 1.68) && !covered(3.6, 1.62), "and never over the glass");
    }
}
