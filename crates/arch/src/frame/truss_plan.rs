//! Which roofs get trusses, what these are laid out from, and why the others keep their rafters.

use cadcraft_doc::arch::{ArchId, ArchModel, DormerKind, Roof, RoofStyle, RoofSystem, Room, TrussKind as Asked};
use cadcraft_geom::Vec2;

use super::WallAt;
use super::roof::slope::{ONE_CORNER, SAME_WAY, Slope};
use super::roof::{beside, cut, in_the_way, is_framed};
use super::truss::TrussKind;
use crate::panelling::extent;

/// The least rise of a roof with trusses (m per m).
const LEAST_RISE: f64 = 0.06;
/// The most a truss spans, and how far the simpler kinds go (m).
const LONGEST: f64 = 18.0;
const KING_POST: f64 = 5.0;
const FINK: f64 = 10.0;
/// How much of a ridge may have no wall under its eave, at each end and past the overhang (m).
const PAST_THE_WALL: f64 = 0.3;
/// Ceilings nearer than this in height are at one (m).
const ONE_CEILING: f64 = 2e-3;
/// The least height of a bottom chord where it is cut under the roof (m).
const LEAST_END: f64 = 5e-3;
/// Heights and edges of two slopes nearer than this meet (m).
const MEETS: f64 = 0.01;

/// What the trusses of a roof are laid out from.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct TrussPlan {
    pub kind: TrussKind,
    /// Up the first slope, square to the ridge.
    pub d: Vec2,
    /// Along `d`, between the outer faces of the studs that carry it.
    pub span: (f64, f64),
    /// The height of the plates and of the underside of the bottom chords, absolute; for a scissor truss `None`: the
    /// plates stay where the rafters want them.
    pub foot: Option<f64>,
    /// The walls that carry it: at the low end of `span` and at the high one.
    pub bearing: [ArchId; 2],
}

/// The trusses of `roof`, one of the roofs of `model`: `None` when it does not ask for them, and in plain words the reason
/// when it asks and keeps its rafters. `slopes` are those it is framed with, `dormers` those that stand in the roofs.
pub(super) fn plan(
    model: &ArchModel,
    roof: &Roof,
    slopes: &[Slope],
    walls: &[WallAt],
    dormers: &[crate::dormer::Built],
) -> Option<Result<TrussPlan, String>> {
    let own = roof.framing.as_deref()?;
    (own.system == Some(RoofSystem::Trusses)).then(|| decide(model, roof, slopes, (walls, dormers), own.truss_kind))
}

fn decide(
    model: &ArchModel,
    roof: &Roof,
    slopes: &[Slope],
    (walls, dormers): (&[WallAt], &[crate::dormer::Built]),
    asked: Option<Asked>,
) -> Result<TrussPlan, String> {
    let no = |text: &str| Err(text.to_string());
    if roof.planes.iter().filter(|p| is_framed(p)).any(|p| p.profile.as_ref().is_some_and(|q| q.smooth)) {
        return no("a curved roof is not framed with trusses");
    }
    let Some(first) = slopes.first().filter(|_| slopes.iter().all(|s| s.grad.len() >= LEAST_RISE)) else {
        return no("its slope is too flat for trusses");
    };
    let d = first.grad.normalized();
    let outline = one_rectangle(slopes, d);
    if roof.shape.style == RoofStyle::Hip || (outline.is_some() && slopes.iter().any(is_slanted)) {
        return no("a hip is not framed with trusses");
    }
    let Some(outline) = outline.filter(|_| rise_to_one_ridge(slopes, d)) else { return no("its outline is not one rectangle") };
    if let Some(other) = beside(&model.roofs)(roof).first().or(in_the_way(&model.roofs, roof).first()) {
        return Err(format!("it runs into {}", cadcraft_doc::arch::roof_label(other.id)));
    }
    if dormers.iter().any(|b| b.roof == roof.id && b.kind != DormerKind::Skylight) {
        return no("a dormer stands in it");
    }
    let holes: Vec<&[Vec2]> = dormers.iter().filter(|b| b.roof == roof.id).map(|b| b.hole.as_slice()).collect();
    skylights_fit(&holes, slopes, d, gables(walls, roof, &outline, d))?;

    let last = slopes.last().unwrap_or(first);
    let low = bearing(walls, roof, (first, d, -1.0))?;
    let high = bearing(walls, roof, (last, d, 1.0))?;
    if low.id == high.id {
        return no("nothing carries it at one side");
    }
    let span = (low.outer, high.outer);

    let in_it = |p: Vec2| is_under(slopes, d, p);
    let under = |r: &&Room| r.level == roof.level && r.room_type.has_ceiling() && r.polygon.len() >= 3 && in_it(crate::poly::centre(&r.polygon));
    let rooms: Vec<&Room> = model.rooms.iter().filter(under).collect();
    let vaulted = rooms.iter().filter(|r| !r.flat_ceiling).count();
    if rooms.is_empty() {
        return no("there is no room under it");
    }
    if vaulted > 0 && vaulted < rooms.len() {
        return no("some of its rooms are vaulted and some are not");
    }
    let vaulted = vaulted > 0;
    let mut foot = None;
    if !vaulted {
        let heights: Vec<f64> = rooms.iter().filter_map(|r| ceiling_of(model, r)).collect();
        let (lo, hi) = heights.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), z| (a.min(*z), b.max(*z)));
        if heights.is_empty() {
            return no("there is no room under it");
        }
        if hi - lo > ONE_CEILING {
            return no("its ceilings are at different heights");
        }
        // The roof is as high all along a wall that carries it.
        let over = [(first, span.0), (last, span.1)].map(|(s, u)| s.z0 + s.grad.dot(d) * u);
        // The high wall of a shed roof is no eave.
        let eave = if slopes.len() == 1 { over[0] } else { over[0].min(over[1]) };
        if hi > eave - LEAST_END {
            return no("its ceiling is higher than its eaves");
        }
        foot = Some(hi);
    }
    if a_floor_lies_in(model, roof, &outline) {
        return no("a floor lies in it");
    }
    let long = span.1 - span.0;
    if long > LONGEST {
        return Err(format!("it spans {long:.1} m, and trusses are drawn up to {LONGEST:.0} m"));
    }
    let kind = kind_of(asked, slopes.len() == 1, vaulted, long)?;
    Ok(TrussPlan { kind, d, span, foot: foot.filter(|_| kind != TrussKind::Scissor), bearing: [low.id, high.id] })
}

/// Trusses stand two and two beside a skylight.
pub(super) const DOUBLE: usize = 2;
/// How much further apart than asked for trusses beside a skylight may stand (m).
const WIDER: f64 = 0.05;

/// The stretches along `n` that `holes` take, those as one that would have trusses `w` wide in common.
pub(super) fn stretches(holes: &[&[Vec2]], n: Vec2, w: f64) -> Vec<(f64, f64)> {
    let mut all: Vec<(f64, f64)> = holes.iter().map(|h| extent(h, n)).filter(|v| v.1 > v.0 + 1e-6).collect();
    all.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut out: Vec<(f64, f64)> = Vec::new();
    for v in all {
        match out.last_mut().filter(|last| v.0 - last.1 < 2.0 * DOUBLE as f64 * w) {
            Some(last) => last.1 = last.1.max(v.1),
            None => out.push(v),
        }
    }
    out
}

/// Whether two trusses fit on each side of every one of `holes`, no further apart than trusses stand, and inside the
/// gable walls, whose inner faces are at `within`.
fn skylights_fit(holes: &[&[Vec2]], slopes: &[Slope], d: Vec2, within: (f64, f64)) -> Result<(), String> {
    let Some(s) = slopes.first() else { return Ok(()) };
    let w = s.size.width;
    for (from, to) in stretches(holes, d.perp(), w) {
        // From the middle of one inner truss to that of the other.
        if to - from + w > s.spacing + WIDER {
            return Err(format!("a skylight {:.2} m wide does not fit between trusses", to - from));
        }
        let pair = DOUBLE as f64 * w;
        if from - pair < within.0 || to + pair > within.1 {
            return Err("a skylight stands too near the gable".to_string());
        }
    }
    Ok(())
}

/// Where the inner faces of the gable walls under `roof` are, along its ridge; the edge of the roof where there is none.
fn gables(walls: &[WallAt], roof: &Roof, outline: &[Vec2], d: Vec2) -> (f64, f64) {
    let n = d.perp();
    let ((u0, u1), edges) = (extent(outline, d), extent(outline, n));
    let mut within = edges;
    let middle = (edges.0 + edges.1) / 2.0;
    for w in walls.iter().filter(|w| w.wall.exterior && !w.wall.divider && w.wall.base_level == roof.level) {
        for (a, b, half) in w.strips.iter().map(|t| t.timber()) {
            let (v, u) = (a.mid(b).dot(n), a.mid(b).dot(d));
            let across = (b - a).normalized().cross(d).abs() < SAME_WAY;
            // The outermost one on each side.
            let near = (v - edges.0).min(edges.1 - v) < roof.overhang.max(0.0) + PAST_THE_WALL;
            if across && near && u > u0 && u < u1 {
                if v < middle { within.0 = within.0.max(v + half) } else { within.1 = within.1.min(v - half) }
            }
        }
    }
    within
}

/// The kind asked for when it fits, else the one its span and its ceiling want.
fn kind_of(asked: Option<Asked>, shed: bool, vaulted: bool, long: f64) -> Result<TrussKind, String> {
    let no = |text: &str| Err(text.to_string());
    Ok(match asked {
        Some(Asked::Mono) if !shed => return no("a mono truss needs a shed roof"),
        Some(k) if shed && k != Asked::Mono => return no("a shed roof takes mono trusses"),
        Some(Asked::Scissor) if !vaulted => return no("a scissor truss needs a vaulted ceiling"),
        // The bottom chord of a mono truss is level, as those of the other kinds are.
        Some(Asked::KingPost | Asked::Fink | Asked::Howe | Asked::Mono) if vaulted => return no("over a vaulted ceiling only a scissor truss fits"),
        None if shed && vaulted => return no("over a vaulted ceiling only a scissor truss fits"),
        Some(Asked::Mono) => TrussKind::Mono,
        Some(Asked::KingPost) => TrussKind::KingPost,
        Some(Asked::Fink) => TrussKind::Fink,
        Some(Asked::Howe) => TrussKind::Howe,
        Some(Asked::Scissor) => TrussKind::Scissor,
        None if shed => TrussKind::Mono,
        None if vaulted => TrussKind::Scissor,
        None if long <= KING_POST => TrussKind::KingPost,
        None if long <= FINK => TrussKind::Fink,
        None => TrussKind::Howe,
    })
}

/// Whether `p` is under the rectangle that `slopes` fill along `d`. The middle of a room is often right under the ridge:
/// each slope alone ends there, and the last digits say that it is under neither.
pub(super) fn is_under(slopes: &[Slope], d: Vec2, p: Vec2) -> bool {
    let all: Vec<Vec2> = slopes.iter().filter_map(|s| s.rings.first()).flatten().copied().collect();
    let within = |n: Vec2| {
        let (from, to) = extent(&all, n);
        (from..=to).contains(&p.dot(n))
    };
    within(d) && within(d.perp())
}

/// Whether a side of `s` is neither level nor along its rafters.
fn is_slanted(s: &Slope) -> bool {
    let ring = s.rings.first().map_or(&[][..], |r| r.as_slice());
    let turns = |a: Vec2, b: Vec2| {
        let e = (b - a).normalized();
        a.dist(b) > ONE_CORNER && e.dot(s.along).abs().min(e.cross(s.along).abs()) > SAME_WAY
    };
    ring.iter().zip(ring.iter().cycle().skip(1)).any(|(a, b)| turns(*a, *b))
}

/// The rectangle along `d` that `slopes` fill together, when they fill one.
fn one_rectangle(slopes: &[Slope], d: Vec2) -> Option<Vec<Vec2>> {
    let rings = || slopes.iter().filter_map(|s| s.rings.first());
    let all: Vec<Vec2> = rings().flatten().copied().collect();
    let n = d.perp();
    let ((u0, u1), (v0, v1)) = (extent(&all, d), extent(&all, n));
    let filled: f64 = rings().map(|r| crate::poly::ring_area(r)).sum();
    // A crack as wide as a corner is no more than drawn numbers make.
    let near = ((u1 - u0) + (v1 - v0)) * ONE_CORNER;
    let whole = (u1 - u0) * (v1 - v0);
    (whole.is_finite() && (whole - filled).abs() <= near).then(|| [(u0, v0), (u1, v0), (u1, v1), (u0, v1)].map(|(u, v)| d * u + n * v).to_vec())
}

/// Whether `slopes` are one, or two as steep as each other that rise to one level ridge.
fn rise_to_one_ridge(slopes: &[Slope], d: Vec2) -> bool {
    let [a, b] = slopes else { return slopes.len() == 1 };
    let along = |s: &Slope| s.rings.first().map_or((0.0, 0.0), |r| extent(r, d));
    let ridge = d * along(a).1;
    (a.grad + b.grad).len() < SAME_WAY * a.grad.len() && (along(b).0 - along(a).1).abs() < MEETS && (a.under(ridge) - b.under(ridge)).abs() < MEETS
}

/// A wall that carries one side of a roof, and where the outer face of its studs is.
struct Bearing {
    id: ArchId,
    outer: f64,
}

/// The outermost outside wall under the eave of the slope `s` of `roof`: at the low end of `d`, or at the high one.
fn bearing(walls: &[WallAt], roof: &Roof, (s, d, out): (&Slope, Vec2, f64)) -> Result<Bearing, String> {
    let ring = s.rings.first().map_or(&[][..], |r| r.as_slice());
    let n = d.perp();
    let ((u0, u1), (v0, v1)) = (extent(ring, d), extent(ring, n));
    let end = roof.overhang.max(0.0) + PAST_THE_WALL;
    let (from, to) = (v0 + end, v1 - end);
    // The strips of outside walls that run along the eave under this slope: how far out, and what stretch of it.
    let mut under: Vec<(f64, (f64, f64), f64, &WallAt)> = Vec::new();
    for w in walls.iter().filter(|w| w.wall.exterior && !w.wall.divider && w.wall.base_level == roof.level) {
        for (a, b, half) in w.strips.iter().map(|t| t.timber()) {
            let (u, v) = (a.mid(b).dot(d), (a.dot(n).min(b.dot(n)), a.dot(n).max(b.dot(n))));
            let level = (b - a).normalized().dot(d).abs() < SAME_WAY;
            if level && u > u0 && u < u1 && v.1 > from && v.0 < to {
                under.push((u * out, v, half, w));
            }
        }
    }
    let nothing = || "nothing carries it at one side".to_string();
    let line = under.iter().map(|x| x.0).fold(f64::NEG_INFINITY, f64::max);
    // Walls in one line carry it together.
    under.retain(|x| line - x.0 < ONE_CORNER);
    under.sort_by(|x, y| x.1.0.total_cmp(&y.1.0).then(x.3.wall.id.cmp(&y.3.wall.id)));
    if let Some(bare) = under.iter().find(|x| x.3.stud.is_none()) {
        return Err(format!("{} has no studs", cadcraft_doc::arch::wall_label(bare.3.wall.id)));
    }
    let mut reached = from;
    for (_, v, ..) in &under {
        if v.0 > reached + MEETS {
            return Err(nothing());
        }
        reached = reached.max(v.1);
    }
    let long = |x: &&(f64, (f64, f64), f64, &WallAt)| x.1.1 - x.1.0;
    let main = under.iter().max_by(|x, y| long(x).total_cmp(&long(y))).filter(|_| reached >= to - MEETS).ok_or_else(nothing)?;
    Ok(Bearing { id: main.3.wall.id, outer: (main.0 + main.2) * out })
}

/// The height of the flat ceiling of `room`, over a tray that of its top.
fn ceiling_of(model: &ArchModel, room: &Room) -> Option<f64> {
    let points = room.polygon.iter().copied().chain([crate::poly::centre(&room.polygon)]);
    Some(crate::ceiling::flat_ceiling_z(model, room)? + points.map(|p| crate::ceiling::tray::lift(model, room, p)).fold(0.0, f64::max))
}

/// Whether a room of a higher level has its floor inside the rectangle `outline`.
fn a_floor_lies_in(model: &ArchModel, roof: &Roof, outline: &[Vec2]) -> bool {
    let elevation = |l: u32| model.level(l).map_or(0.0, |l| l.elevation);
    let over = elevation(roof.level) + ONE_CEILING;
    let outline = crate::poly::ensure_ccw(outline);
    let lies = |r: &Room| {
        // The outline is the convex one of the two; a room that only touches it from the side does not lie in it.
        let shared = cut::common(&crate::poly::ensure_ccw(&r.polygon), &outline);
        shared.len() >= 3 && crate::poly::ring_area(&shared) > 0.01
    };
    model.rooms.iter().any(|r| elevation(r.level) > over && r.room_type.has_floor() && r.polygon.len() >= 3 && lies(r))
}

#[cfg(test)]
mod tests {
    use cadcraft_doc::arch::{Dormer, Level, RoofFraming, RoofShape};

    use super::super::wall_tests::{inside, round};
    use super::super::{PrintsOf, Timber, roof};
    use super::*;

    /// A house of 2.7 m walls round `corners`, its ceilings flat at `ceiling`, under a roof of the style `style`, turned by
    /// `turn` degrees.
    fn house(corners: &[(f64, f64)], ceiling: f64, style: RoofStyle, turn: f64) -> ArchModel {
        let (s, c) = turn.to_radians().sin_cos();
        // To the millimetre, as a drawing that was read in has them.
        let mm = |v: f64| (v * 1e3).round() / 1e3;
        let mut m = round(&corners.iter().map(|(x, y)| (mm(x * c - y * s), mm(x * s + y * c))).collect::<Vec<_>>());
        let found = crate::room::detect_rooms_at_level(&m, 0);
        m.rooms = found.into_iter().enumerate().map(|(k, r)| Room { ceiling_height: Some(ceiling), id: ArchId(k as u32), ..r }).collect();
        cover(&mut m, style);
        m
    }

    fn cover(m: &mut ArchModel, style: RoofStyle) {
        let shape = RoofShape { style, ..Default::default() };
        let wish = Roof { shape, pitch_rise: 6.0, pitch_run: 12.0, overhang: 0.4, thickness: 0.25, ..Default::default() };
        m.roofs = vec![crate::roof::build_roof(m, 0, &wish).expect("a roof")];
        ask(m, None);
    }

    fn ask(m: &mut ArchModel, truss_kind: Option<Asked>) {
        m.roofs[0].framing = Some(Box::new(RoofFraming { system: Some(RoofSystem::Trusses), truss_kind, ..Default::default() }));
    }

    fn of(m: &ArchModel) -> Option<Result<TrussPlan, String>> {
        let f = super::super::settings(m).expect("a frame");
        let timber = Timber { layout: f.layout(), standard: f.standard, material: f.material.clone(), joist_asked: false };
        let mut prints = PrintsOf::new(m, Default::default());
        let walls = WallAt::of(m, (f, &timber.layout), &mut prints);
        plan(m, &m.roofs[0], &roof::slopes(&m.roofs[0], &timber).0, &walls, &crate::dormer::standing_in(m))
    }

    fn made(m: &ArchModel) -> TrussPlan {
        of(m).expect("it asks for trusses").unwrap_or_else(|e| panic!("{e}"))
    }

    fn why(m: &ArchModel) -> String {
        of(m).expect("it asks for trusses").expect_err("it keeps its rafters")
    }

    fn box_of(x: f64, y: f64) -> [(f64, f64); 4] {
        [(0.0, 0.0), (x, 0.0), (x, y), (0.0, y)]
    }

    #[test]
    fn the_kind_follows_the_span_the_roof_and_the_ceiling() {
        use RoofStyle::{Gable, Shed};
        for (deep, kind) in [(4.5, TrussKind::KingPost), (7.0, TrussKind::Fink), (12.0, TrussKind::Howe)] {
            assert_eq!(made(&house(&box_of(14.0, deep), 2.4, Gable, 0.0)).kind, kind, "{deep}");
        }
        let mut m = house(&box_of(10.0, 7.0), 2.4, Gable, 0.0);
        ask(&mut m, Some(Asked::Howe));
        assert_eq!(made(&m).kind, TrussKind::Howe);
        ask(&mut m, Some(Asked::Mono));
        assert_eq!(why(&m), "a mono truss needs a shed roof");
        ask(&mut m, Some(Asked::Scissor));
        assert_eq!(why(&m), "a scissor truss needs a vaulted ceiling");
        m.rooms.iter_mut().for_each(|r| r.flat_ceiling = false);
        assert_eq!((made(&m).kind, made(&m).foot), (TrussKind::Scissor, None));
        ask(&mut m, None);
        assert_eq!(made(&m).kind, TrussKind::Scissor);
        ask(&mut m, Some(Asked::Fink));
        assert_eq!(why(&m), "over a vaulted ceiling only a scissor truss fits");
        let mut m = house(&box_of(10.0, 7.0), 2.4, Shed, 0.0);
        assert_eq!(made(&m).kind, TrussKind::Mono);
        ask(&mut m, Some(Asked::Fink));
        assert_eq!(why(&m), "a shed roof takes mono trusses");
        m.roofs[0].framing = None;
        assert_eq!(of(&m), None);
    }

    #[test]
    fn an_l_house_a_hip_and_a_dormer_keep_rafters_with_the_reason() {
        let ell = [(0.0, 0.0), (11.0, 0.0), (11.0, 5.0), (8.0, 5.0), (8.0, 9.0), (0.0, 9.0)];
        for turn in [0.0, 30.0] {
            assert_eq!(why(&house(&ell, 2.4, RoofStyle::Gable, turn)), "its outline is not one rectangle");
            assert_eq!(why(&house(&box_of(10.0, 7.0), 2.4, RoofStyle::Hip, turn)), "a hip is not framed with trusses");
        }
        assert_eq!(why(&house(&box_of(10.0, 7.0), 2.4, RoofStyle::Arched, 0.0)), "a curved roof is not framed with trusses");
        let mut m = house(&box_of(10.0, 7.0), 2.4, RoofStyle::Gable, 0.0);
        m.push_dormer(Dormer { at: Vec2::new(5.0, 1.0), width: 0.5, ..Dormer::of(DormerKind::Skylight) });
        assert!(crate::dormer::standing_in(&m).len() == 1 && of(&m).is_some_and(|p| p.is_ok()), "a skylight alone does not keep the rafters");
        m.push_dormer(Dormer {
            at: Vec2::new(2.5, 0.8),
            width: 1.4,
            pitch: 4.0,
            window_width: 0.8,
            window_height: 0.5,
            wall_height: 0.7,
            ..Dormer::of(DormerKind::Gable)
        });
        assert_eq!(crate::dormer::standing_in(&m).len(), 2, "{:?}", crate::dormer::resolve(&m).last());
        assert_eq!(why(&m), "a dormer stands in it");
        // A roof on the wall beside it.
        let mut m = house(&box_of(10.0, 7.0), 2.4, RoofStyle::Gable, 0.0);
        let mut other = m.roofs[0].clone();
        other.id = ArchId(7);
        m.roofs.insert(0, other);
        m.roofs.swap(0, 1);
        assert_eq!(why(&m), "it runs into r7");
        assert!(why(&house(&box_of(24.0, 20.0), 2.4, RoofStyle::Gable, 0.0)).starts_with("it spans 20.1 m, and trusses"));
    }

    #[test]
    fn a_ceiling_over_the_eave_keeps_rafters() {
        let mut m = house(&box_of(10.0, 7.0), 2.9, RoofStyle::Gable, 0.0);
        assert_eq!(why(&m), "its ceiling is higher than its eaves");
        m.rooms[0].ceiling_height = Some(2.4);
        assert!(of(&m).is_some_and(|p| p.is_ok()));
        // Two rooms.
        inside(&mut m, (4.0, 0.0), (4.0, 7.0));
        let found = crate::room::detect_rooms_at_level(&m, 0);
        m.rooms = found.into_iter().enumerate().map(|(k, r)| Room { ceiling_height: Some(2.4), id: ArchId(k as u32), ..r }).collect();
        assert_eq!((m.rooms.len(), made(&m).foot), (2, Some(2.4)));
        m.rooms[1].ceiling_height = Some(2.3);
        assert_eq!(why(&m), "its ceilings are at different heights");
        m.rooms[1].flat_ceiling = false;
        assert_eq!(why(&m), "some of its rooms are vaulted and some are not");
        // A floor in the roof, and one beside it.
        m.rooms[1] = Room { ceiling_height: Some(2.4), flat_ceiling: true, ..m.rooms[1].clone() };
        m.levels = vec![Level { index: 0, ..Default::default() }, Level { index: 1, elevation: 3.0, ..Default::default() }];
        let up = |x: f64| [(x, 2.0), (x + 3.0, 2.0), (x + 3.0, 5.0), (x, 5.0)].map(|(x, y)| Vec2::new(x, y)).to_vec();
        m.rooms.push(Room { id: ArchId(9), level: 1, polygon: up(20.0), ..m.rooms[0].clone() });
        assert!(of(&m).is_some_and(|p| p.is_ok()), "{:?}", of(&m));
        m.rooms[2].polygon = up(3.0);
        assert_eq!(why(&m), "a floor lies in it");
        m.rooms.clear();
        assert_eq!(why(&m), "there is no room under it");
    }

    #[test]
    fn the_span_is_between_the_outer_faces_of_the_studs() {
        for turn in [0.0, 30.0, 90.0, 200.0] {
            let m = house(&box_of(10.0, 7.0), 2.4, RoofStyle::Gable, turn);
            let p = made(&m);
            assert!((p.span.1 - p.span.0 - 7.106).abs() < 1e-3, "{turn}: {:?}", p.span);
            assert_eq!(p.foot, Some(2.4));
            // The first wall is at the end of the first slope, whichever that is.
            let at = |id: ArchId| m.wall(id).map(|w| w.start.mid(w.end).dot(p.d)).expect("a wall");
            assert!((at(p.bearing[0]) - p.span.0).abs() < 0.11 && (at(p.bearing[1]) - p.span.1).abs() < 0.11, "{turn}: {p:?}");
        }
        // No wall under one eave, then one that stops short, then one without studs.
        let mut m = house(&box_of(10.0, 7.0), 2.4, RoofStyle::Gable, 0.0);
        let k = m.walls.iter().position(|w| w.id == made(&m).bearing[0]).expect("a wall");
        m.walls[k].end = m.walls[k].start.lerp(m.walls[k].end, 0.8);
        assert_eq!(why(&m), "nothing carries it at one side");
        let gone = m.walls.remove(k);
        assert_eq!(why(&m), "nothing carries it at one side");
        let mut m = house(&box_of(10.0, 7.0), 2.4, RoofStyle::Gable, 0.0);
        m.walls[k].wall_type = "Glass".into();
        m.walls[k].thickness = 0.02;
        assert_eq!(why(&m), format!("{} has no studs", cadcraft_doc::arch::wall_label(gone.id)));
    }
}
