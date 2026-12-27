//! Every roof over every kind of plan, turned and drawn both ways round: the planes cover the outline once, the
//! solids are closed, the walls go up to the roof and no further, and no board hangs in the air.
#![allow(clippy::unwrap_used, clippy::panic)]

use cadcraft_arch::roof::{RoofError, build_roof, level_footprint};
use cadcraft_arch3d::{Mesh, Scene3d};
use cadcraft_doc::arch::{Dormer, DormerKind, GableTrim, Parapet, PlanePart, RoofShape, RoofStyle, RoofTrim};
use cadcraft_doc::{ArchId, ArchModel, Level, Roof, RoofDirective, Room, Wall};
use cadcraft_geom::{Vec2, Vec3, point_in_polygon};

type Plan = (&'static str, &'static [(f64, f64)]);

const PLANS: [Plan; 7] = [
    ("rectangle", &[(0.0, 0.0), (10.0, 0.0), (10.0, 8.0), (0.0, 8.0)]),
    ("square", &[(0.0, 0.0), (8.0, 0.0), (8.0, 8.0), (0.0, 8.0)]),
    ("L", &[(0.0, 0.0), (12.0, 0.0), (12.0, 5.0), (5.0, 5.0), (5.0, 11.0), (0.0, 11.0)]),
    ("even L", &[(0.0, 0.0), (12.0, 0.0), (12.0, 6.0), (6.0, 6.0), (6.0, 11.0), (0.0, 11.0)]),
    ("T", &[(0.0, 0.0), (14.0, 0.0), (14.0, 6.0), (10.0, 6.0), (10.0, 11.0), (4.0, 11.0), (4.0, 6.0), (0.0, 6.0)]),
    ("U", &[(0.0, 0.0), (14.0, 0.0), (14.0, 10.0), (9.0, 10.0), (9.0, 5.0), (5.0, 5.0), (5.0, 10.0), (0.0, 10.0)]),
    ("trapezoid", &[(0.0, 0.0), (12.0, 0.0), (10.0, 7.0), (1.0, 7.0)]),
];

/// The walls of `plan`, wall `i` on its side `i`, turned by `turn` and drawn from the far end when `back`.
fn walls(plan: &[(f64, f64)], turn: f64, back: bool, thickness: f64) -> ArchModel {
    let mut m = ArchModel::default();
    m.levels.push(Level { index: 0, ceiling_height: 2.4, ..Default::default() });
    let p: Vec<Vec2> = plan.iter().map(|&(x, y)| Vec2::new(x, y).rotate(turn)).collect();
    for i in 0..p.len() {
        let (a, b) = (p[i], p[(i + 1) % p.len()]);
        let (a, b) = if back { (b, a) } else { (a, b) };
        m.push_wall(Wall { height: 2.4, exterior: true, ..Wall::new(a, b, thickness) });
    }
    m
}

fn seed(style: RoofStyle, rise: f64, overhang: f64) -> Roof {
    let trim = RoofTrim { returns: 0.5, gutters: true, gable: GableTrim::Truss, ..Default::default() };
    Roof { pitch_rise: rise, overhang, thickness: 0.2, trim, shape: RoofShape { style, ..Default::default() }, ..Roof::default() }
}

fn volume(m: &Mesh) -> f64 {
    let o = m.positions[0].map(f64::from);
    let p = |i: u32| {
        let q = m.positions[i as usize].map(f64::from);
        [q[0] - o[0], q[1] - o[1], q[2] - o[2]]
    };
    let part = |t: &[u32]| {
        let (a, b, c) = (p(t[0]), p(t[1]), p(t[2]));
        a[0] * (b[1] * c[2] - b[2] * c[1]) + a[1] * (b[2] * c[0] - b[0] * c[2]) + a[2] * (b[0] * c[1] - b[1] * c[0])
    };
    m.indices.chunks(3).map(part).sum::<f64>() / 6.0
}

fn edges(ring: &[Vec2]) -> impl Iterator<Item = (Vec2, Vec2)> + '_ {
    ring.iter().copied().zip(ring.iter().copied().cycle().skip(1))
}

fn from_ring(ring: &[Vec2], p: Vec2) -> f64 {
    edges(ring).map(|(a, b)| cadcraft_arch::poly::point_segment_dist(p, a, b)).fold(f64::INFINITY, f64::min)
}

/// What is wrong with the roof of `m` in plan and in 3D.
fn faults(m: &ArchModel) -> Vec<String> {
    let mut out = Vec::new();
    let roof = &m.roofs[0];
    let faces = level_footprint(m, 0).unwrap();
    let outline = cadcraft_arch::roof::outset_footprint(&faces, roof.overhang).unwrap().outer;
    let planes: Vec<_> = roof.planes.iter().filter(|p| p.part != PlanePart::Cap).collect();
    // In plan: the outline once, whole.
    let (want, got) = (cadcraft_arch::poly::ring_area(&outline), planes.iter().map(|p| p.projected_area).sum::<f64>());
    if (want - got).abs() > 1e-4 {
        out.push(format!("covers {got:.3} of {want:.3}"));
    }
    let (lo, hi) =
        outline.iter().fold((outline[0], outline[0]), |(l, h), p| (Vec2::new(l.x.min(p.x), l.y.min(p.y)), Vec2::new(h.x.max(p.x), h.y.max(p.y))));
    for i in 0..27 {
        for j in 0..27 {
            // Off the diagonals, where two planes meet.
            let at = |k: i32, off: f64, a: f64, b: f64| a + (b - a) * (f64::from(k) + off) / 27.0;
            let p = Vec2::new(at(i, 0.4137, lo.x, hi.x), at(j, 0.6271, lo.y, hi.y));
            let over = planes.iter().filter(|q| point_in_polygon(&q.ring, p)).count();
            if point_in_polygon(&outline, p) && over != 1 && from_ring(&outline, p) > 1e-3 {
                out.push(format!("{over} planes over {p:?}"));
            }
        }
    }
    let scene = Scene3d::build(m);
    for x in &scene.meshes {
        if !x.is_manifold() {
            out.push(format!("{} is open", x.material));
        }
        if volume(x) <= 0.0 {
            out.push(format!("{} is inside out", x.material));
        }
        match x.material.as_str() {
            "wall" => out.extend(pokes(m, x)),
            "fascia" | "fascia-rake" | "soffit" | "fascia-gutter" => out.extend(floats(&outline, x)),
            _ => {}
        }
    }
    out.extend(gaps(m, &faces.outer, &scene));
    out.extend(bare(m, &outline, &scene));
    out
}

/// Corners of a wall above the top of the roof.
fn pokes(m: &ArchModel, x: &Mesh) -> Option<String> {
    let strips: Vec<_> = m.roofs[0].planes.iter().filter(|p| p.is_covering()).flat_map(cadcraft_arch::roof_parts::strips).collect();
    let top_over = |p: Vec2| {
        let over = strips.iter().filter(|r| point_in_polygon(&r.ring, p));
        let tops = over.filter_map(|r| cadcraft_arch::ceiling::underside_z_of(r, p).map(|z| z + r.thickness * r.slope.hypot(1.0)));
        tops.fold(f64::INFINITY, f64::min)
    };
    x.positions.iter().find_map(|q| {
        // Where a high plane ends over a low one the wall goes up to the high one.
        let round = [(0.0, 0.0), (1e-3, 0.0), (-1e-3, 0.0), (0.0, 1e-3), (0.0, -1e-3)];
        let top = round.map(|(dx, dy)| top_over(Vec2::new(f64::from(q[0]) + dx, f64::from(q[1]) + dy))).into_iter().fold(f64::NEG_INFINITY, f64::max);
        (f64::from(q[2]) > top + 2e-3).then(|| format!("wall {:?} pokes out at {q:?}, the roof's top is {top:.3}", x.object))
    })
}

/// A triangle of a board outside the outline.
fn floats(outline: &[Vec2], x: &Mesh) -> Option<String> {
    x.indices.chunks(3).find_map(|t| {
        let at = |w: [f64; 3]| {
            t.iter().zip(w).fold(Vec2::ZERO, |a, (i, w)| {
                let q = x.positions[*i as usize];
                a + Vec2::new(q[0].into(), q[1].into()) * w
            })
        };
        [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0], [0.34, 0.33, 0.33]].map(at).into_iter().find_map(|c| {
            let off = from_ring(outline, c);
            (off > 0.25 && !point_in_polygon(outline, c)).then(|| format!("{} hangs at {c:?}, {off:.2} from the roof", x.material))
        })
    })
}

/// Places on the walls' outer faces where nothing stands right under the roof.
fn gaps(m: &ArchModel, faces: &[Vec2], scene: &Scene3d) -> Vec<String> {
    let mut out = Vec::new();
    for (a, b) in edges(faces) {
        let (len, inward) = (a.dist(b), (b - a).normalized().perp());
        for k in 1..24 {
            let u = len * (f64::from(k) + 0.137) / 24.3;
            if u < 0.4 || len - u < 0.4 {
                continue;
            }
            let face = a + (b - a) * (u / len);
            let Some(z) = cadcraft_arch::ceiling::roof_underside_at(m, 0, face + inward * 1e-5) else {
                out.push(format!("no roof over {face:?}"));
                continue;
            };
            let p = face + inward * 1e-3;
            for down in [0.02, 0.1, 0.4, 1.2] {
                if scene.probe(Vec3::new(p.x, p.y, z - down)).is_none() {
                    out.push(format!("open {down} under the roof at {face:?}, {z:.3}"));
                }
            }
        }
    }
    out
}

/// Places along the outline of an overhanging roof where a board does not cover the edge of the slab, or the covering
/// comes down over it. A parapet has no such edge, and a gutter hangs in front of it.
fn bare(m: &ArchModel, outline: &[Vec2], scene: &Scene3d) -> Vec<String> {
    let mut out = Vec::new();
    if m.roofs[0].overhang < 0.1 || m.roofs[0].shape.parapet.is_some() {
        return out;
    }
    let outline = cadcraft_arch::poly::ensure_ccw(outline);
    for (a, b) in edges(&outline) {
        let inward = (b - a).normalized().perp();
        for k in 0..7 {
            let on = a + (b - a) * ((f64::from(k) + 0.37) / 7.0);
            // In the lip of the covering, and in the board behind it.
            for (d, want) in [(0.004, None), (0.025, Some("fascia"))] {
                let p = on + inward * d;
                let Some(z) = cadcraft_arch::ceiling::roof_underside_at(m, 0, p) else { continue };
                let q = Vec3::new(p.x, p.y, z + 0.3 * m.roofs[0].thickness);
                let found = scene
                    .meshes
                    .iter()
                    .find(|x| !matches!(x.material.as_str(), "wall" | "fascia-gutter") && cadcraft_arch3d::probe::probe_mesh(x, q));
                let found = found.map(|x| x.material.as_str());
                if found.is_some() != want.is_some() || found.zip(want).is_some_and(|(f, w)| !f.starts_with(w)) {
                    out.push(format!("{found:?} on the edge at {p:?}, {d} inside it"));
                }
            }
        }
    }
    out
}

fn report(tag: &str, faults: &[String], all: &mut Vec<String>) {
    if let Some(first) = faults.first() {
        all.push(format!("{tag}: {} x {first}", faults.len()));
    }
}

/// Every way the walls are drawn: two rotations, both directions.
fn ways() -> impl Iterator<Item = (f64, bool)> {
    [(0.0, false), (0.3, false), (0.0, true), (0.3, true)].into_iter()
}

#[test]
fn every_style_is_sound_over_every_plan() {
    let mut all = Vec::new();
    let mut built = 0;
    for (name, plan) in PLANS {
        for (turn, back) in ways() {
            for style in RoofStyle::ALL {
                for overhang in [0.0, 0.5] {
                    for parapet in [None, Some(Parapet::default())] {
                        let mut m = walls(plan, turn, back, 0.2);
                        let mut roof = seed(style, style.default_rise(), overhang);
                        roof.shape.parapet = parapet.filter(|_| style == RoofStyle::Flat);
                        let Ok(roof) = build_roof(&m, 0, &roof) else { continue };
                        m.push_roof(roof);
                        built += 1;
                        report(&format!("{name} {style:?} over {overhang} turned {turn} back {back}"), &faults(&m), &mut all);
                    }
                }
            }
        }
    }
    assert!(all.is_empty(), "{} of {built}:\n{}", all.len(), all.join("\n"));
    assert!(built > 700, "{built}");
}

/// Each wall in turn with each end of its own; what cannot be built is refused as a matter of shape.
#[test]
fn every_end_on_every_wall_is_sound_or_refused() {
    use RoofDirective as D;
    let mut all = Vec::new();
    let mut built = 0;
    for (name, plan) in PLANS {
        for (turn, back) in ways() {
            for others in [RoofStyle::Hip, RoofStyle::Gable] {
                for (wall, end) in (0..plan.len()).flat_map(|w| [D::Gable, D::DutchGable, D::HalfHip, D::Shed].map(|d| (w, d))) {
                    let mut m = walls(plan, turn, back, 0.2);
                    m.walls[wall].roof_directive = end;
                    let tag = format!("{name} {others:?} {end:?} on w{wall} turned {turn} back {back}");
                    match build_roof(&m, 0, &seed(others, 6.0, 0.4)) {
                        Ok(roof) => {
                            m.push_roof(roof);
                            built += 1;
                            report(&tag, &faults(&m), &mut all);
                        }
                        Err(RoofError::Shape(_)) => {}
                        Err(e) => all.push(format!("{tag}: {e:?}")),
                    }
                }
            }
        }
    }
    assert!(all.is_empty(), "{} of {built}:\n{}", all.len(), all.join("\n"));
    assert!(built > 500, "{built}");
}

/// A mix of ends round every plan.
#[test]
fn mixed_ends_are_sound_or_refused() {
    use RoofDirective as D;
    let mut r = 777u64;
    let mut next = |n: u64| {
        r ^= r << 13;
        r ^= r >> 7;
        r ^= r << 17;
        r % n
    };
    let mut all = Vec::new();
    for _ in 0..400 {
        let (name, plan) = PLANS[next(7) as usize];
        let mut m = walls(plan, 0.0, next(2) == 1, 0.2);
        for w in &mut m.walls {
            w.roof_directive = [D::Auto, D::Auto, D::Gable, D::DutchGable, D::HalfHip][next(5) as usize];
        }
        let tag = format!("{name} {:?}", m.walls.iter().map(|w| w.roof_directive).collect::<Vec<_>>());
        if let Ok(roof) = build_roof(&m, 0, &seed(RoofStyle::Hip, 6.0, 0.4)) {
            m.push_roof(roof);
            report(&tag, &faults(&m), &mut all);
        }
    }
    assert!(all.is_empty(), "{}:\n{}", all.len(), all.join("\n"));
}

/// The low side of a one-slope roof may be any wall of the plan, a short one in a corner too.
#[test]
fn one_slope_towards_any_wall() {
    let mut all = Vec::new();
    for (name, plan) in PLANS {
        for style in [RoofStyle::Shed, RoofStyle::Flat] {
            for wall in 0..plan.len() {
                let mut m = walls(plan, 0.0, false, 0.2);
                let mut roof = seed(style, 3.0, 0.4);
                roof.shape.low_wall = Some(ArchId(wall as u32));
                m.push_roof(build_roof(&m, 0, &roof).unwrap());
                report(&format!("{name} {style:?} low at w{wall}"), &faults(&m), &mut all);
            }
        }
    }
    assert!(all.is_empty(), "{}:\n{}", all.len(), all.join("\n"));
}

/// The high wall of a steep shed ends under the roof all through its thickness, and meets it outside.
#[test]
fn the_high_wall_of_a_steep_shed_stays_under_the_roof() {
    let mut all = Vec::new();
    for (rise, wall, slab) in [(12.0, 0.35, 0.2), (12.0, 0.2, 0.1), (6.0, 0.3, 0.1), (9.0, 0.4, 0.2), (24.0, 0.4, 0.05)] {
        for (name, plan) in [PLANS[0], PLANS[2], PLANS[6]] {
            for (turn, back) in ways() {
                let mut m = walls(plan, turn, back, wall);
                let roof = Roof { thickness: slab, ..seed(RoofStyle::Shed, rise, 0.3) };
                m.push_roof(build_roof(&m, 0, &roof).unwrap());
                report(&format!("{name} {rise}/12, wall {wall}, roof {slab}, turned {turn} back {back}"), &faults(&m), &mut all);
            }
        }
    }
    assert!(all.is_empty(), "{}:\n{}", all.len(), all.join("\n"));
}

/// The dormers of a drawing are worked out once for the whole scene, not once for every room and wall: vaulted rooms
/// and their walls add little to a roof full of skylights.
#[test]
fn many_skylights_over_many_vaulted_rooms() {
    let time = |rooms: i32| {
        let mut m = walls(&[(0.0, 0.0), (160.0, 0.0), (160.0, 12.0), (0.0, 12.0)], 0.0, false, 0.2);
        m.push_roof(build_roof(&m, 0, &seed(RoofStyle::Gable, 12.0, 0.4)).unwrap());
        for i in 0..rooms {
            let x = 0.1 + 10.0 * f64::from(i);
            let ring = [(x, 0.1), (x + 9.8, 0.1), (x + 9.8, 11.9), (x, 11.9)].map(|(x, y)| Vec2::new(x, y)).to_vec();
            m.push_room(Room { flat_ceiling: false, polygon: ring, ..Room::default() });
            m.push_wall(Wall { height: 2.4, ..Wall::new(Vec2::new(x + 9.9, 0.1), Vec2::new(x + 9.9, 11.9), 0.2) });
        }
        for i in 0..200 {
            m.push_dormer(Dormer { at: Vec2::new(2.0 + 0.78 * f64::from(i), 2.0), width: 0.5, ..Dormer::of(DormerKind::Skylight) });
        }
        assert!(cadcraft_arch::dormer::standing_in(&m).len() > 190);
        let start = std::time::Instant::now();
        assert!(!Scene3d::build(&m).meshes.is_empty());
        start.elapsed()
    };
    let (roof, whole) = (time(0), time(16));
    assert!(whole < roof * 2 + std::time::Duration::from_millis(800), "{whole:?} with 16 rooms, {roof:?} without");
}
