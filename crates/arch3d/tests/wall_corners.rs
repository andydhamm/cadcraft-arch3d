//! The corners of a house are closed whatever is in the walls that meet there: both walls end on one mitre, with
//! nothing missing between them and nothing twice.
#![allow(clippy::unwrap_used, clippy::panic)]

use cadcraft_arch::join::{polygon_area, solve_joins};
use cadcraft_arch3d::{Mesh, Scene3d};
use cadcraft_doc::arch::{Opening, OpeningKind, Parapet, RoofShape, RoofStyle};
use cadcraft_doc::{ArchId, ArchModel, Level, Roof, Wall};
use cadcraft_geom::{Vec2, Vec3, point_in_polygon};

const PLANS: [(&str, &[(f64, f64)]); 3] = [
    ("rectangle", &[(0.0, 0.0), (10.0, 0.0), (10.0, 8.0), (0.0, 8.0)]),
    ("L", &[(0.0, 0.0), (12.0, 0.0), (12.0, 6.0), (6.0, 6.0), (6.0, 11.0), (0.0, 11.0)]),
    ("trapezoid", &[(0.0, 0.0), (12.0, 0.0), (10.0, 7.0), (1.0, 7.0)]),
];

/// The thickness of every other wall.
const THICK: [(f64, f64); 3] = [(0.2, 0.2), (0.35, 0.2), (0.2, 0.35)];

fn walls(plan: &[(f64, f64)], back: bool, (even, odd): (f64, f64)) -> ArchModel {
    let mut m = ArchModel::default();
    m.levels.push(Level { index: 0, ceiling_height: 2.4, ..Default::default() });
    let p: Vec<Vec2> = plan.iter().map(|&(x, y)| Vec2::new(x, y)).collect();
    for i in 0..p.len() {
        let (a, b) = (p[i], p[(i + 1) % p.len()]);
        let (a, b) = if back { (b, a) } else { (a, b) };
        m.push_wall(Wall { height: 2.4, exterior: true, ..Wall::new(a, b, if i % 2 == 0 { even } else { odd }) });
    }
    m
}

/// `(kind, style, width, sill, height)`: a window, a door, floor-to-ceiling glass, a window up to the top, a garage door.
const OPENINGS: [(OpeningKind, &str, f64, f64, f64); 5] = [
    (OpeningKind::Window, "fixed", 1.2, 0.9, 1.2),
    (OpeningKind::Door, "hinged", 0.9, 0.0, 2.1),
    (OpeningKind::Window, "fixed", 2.0, 0.0, 2.4),
    (OpeningKind::Window, "fixed", 1.0, 1.2, 1.2),
    (OpeningKind::GarageDoor, "overhead", 2.4, 0.0, 2.1),
];

/// Put opening `k` in the middle of wall `w`; the volume it takes.
fn put(m: &mut ArchModel, w: usize, k: usize) -> f64 {
    let (kind, style, width, sill, height) = OPENINGS[k];
    let wall = &m.walls[w];
    let mut o = Opening::new(wall.id, wall.length() / 2.0, width, height, kind);
    (o.sill, o.style) = (sill, style.to_string());
    let volume = (width + 0.12) * ((sill + height + 0.12).min(2.4) - sill) * wall.thickness;
    m.push_opening(o);
    volume
}

fn volume(m: &Mesh) -> f64 {
    let p = |i: u32| m.positions[i as usize].map(f64::from);
    let part = |t: &[u32]| {
        let (a, b, c) = (p(t[0]), p(t[1]), p(t[2]));
        a[0] * (b[1] * c[2] - b[2] * c[1]) + a[1] * (b[2] * c[0] - b[0] * c[2]) + a[2] * (b[0] * c[1] - b[1] * c[0])
    };
    m.indices.chunks(3).map(part).sum::<f64>() / 6.0
}

/// A place in the walls round a corner of `plan` where no wall stands.
fn open_corner(m: &ArchModel, plan: &[(f64, f64)], s: &Scene3d) -> Option<String> {
    let joined = solve_joins(m);
    for corner in plan.iter().map(|&(x, y)| Vec2::new(x, y)) {
        for (i, j) in (0..15).flat_map(|i| (0..15).map(move |j| (i, j))) {
            let p = corner + Vec2::new((f64::from(i) - 7.13) * 0.045, (f64::from(j) - 7.29) * 0.045);
            if !joined.iter().any(|w| point_in_polygon(&w.polygon, p)) {
                continue;
            }
            let top = cadcraft_arch::ceiling::roof_underside_at(m, 0, p).unwrap_or(2.4).min(2.4);
            for z in [0.03, 1.2, top - 0.02] {
                if s.probe(Vec3::new(p.x, p.y, z)).is_none() {
                    return Some(format!("open at {p:?}, {z:.2}"));
                }
            }
        }
    }
    None
}

#[test]
fn the_walls_fill_their_ring_with_every_opening_in_them() {
    let mut wrong = Vec::new();
    for (name, plan) in PLANS {
        for (back, thick) in [false, true].into_iter().flat_map(|b| THICK.map(|t| (b, t))) {
            for (a, b) in (0..6).flat_map(|a| (0..6).map(move |b| (a, b))) {
                let mut m = walls(plan, back, thick);
                let ring: f64 = solve_joins(&m).iter().map(|s| polygon_area(&s.polygon)).sum();
                let mut want = ring * 2.4;
                // Kind 5 is no opening.
                for (w, k) in [(0, a), (1, b)] {
                    if k < 5 {
                        want -= put(&mut m, w, k);
                    }
                }
                let s = Scene3d::build(&m);
                let solid: Vec<&Mesh> = s.meshes.iter().filter(|x| x.material == "wall").collect();
                let got: f64 = solid.iter().map(|x| volume(x)).sum();
                if (got - want).abs() > 2e-3 || !solid.iter().all(|x| x.is_manifold()) {
                    wrong.push(format!("{name}, back {back}, {thick:?}, openings {a} and {b}: {got:.4} of {want:.4}"));
                }
                wrong.extend(open_corner(&m, plan, &s).map(|at| format!("{name}, back {back}, {thick:?}, openings {a} and {b}: {at}")));
            }
        }
    }
    assert!(wrong.is_empty(), "{}:\n{}", wrong.len(), wrong.join("\n"));
}

/// Under a roof the walls' tops slope or step; the corners are closed from the floor up to it.
#[test]
fn corners_are_closed_under_every_roof() {
    let mut wrong = Vec::new();
    for (name, plan) in PLANS {
        for (back, thick) in [false, true].into_iter().flat_map(|b| THICK.map(|t| (b, t))) {
            for style in [RoofStyle::Hip, RoofStyle::Gable, RoofStyle::Shed, RoofStyle::Flat, RoofStyle::Gambrel] {
                let mut m = walls(plan, back, thick);
                let parapet = (style == RoofStyle::Flat).then(Parapet::default);
                let shape = RoofShape { style, parapet, ..Default::default() };
                let overhang = if parapet.is_some() { 0.0 } else { 0.4 };
                let seed = Roof { pitch_rise: style.default_rise(), overhang, thickness: 0.2, shape, ..Roof::default() };
                let Ok(roof) = cadcraft_arch::roof::build_roof(&m, 0, &seed) else { continue };
                m.push_roof(roof);
                (0..plan.len()).for_each(|w| {
                    put(&mut m, w, w % 2);
                });
                let s = Scene3d::build(&m);
                wrong.extend(open_corner(&m, plan, &s).map(|at| format!("{name}, back {back}, {thick:?}, {style:?}: {at}")));
                for x in s.meshes.iter().filter(|x| x.material == "wall") {
                    if !x.is_manifold() || volume(x) <= 0.0 {
                        wrong.push(format!("{name}, back {back}, {thick:?}, {style:?}: wall {:?} is open", x.object));
                    }
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{}:\n{}", wrong.len(), wrong.iter().take(40).cloned().collect::<Vec<_>>().join("\n"));
}

/// An inside wall with a door in it ends on the face of the wall it meets, not inside it.
#[test]
fn an_inside_wall_with_a_door_ends_on_its_neighbours_face() {
    let mut m = walls(PLANS[0].1, false, (0.35, 0.2));
    m.push_wall(Wall { height: 2.4, exterior: false, ..Wall::new(Vec2::new(4.0, 0.0), Vec2::new(4.0, 8.0), 0.1) });
    put(&mut m, 4, 1);
    let s = Scene3d::build(&m);
    let b = s.meshes.iter().find(|x| x.material == "wall" && x.object == ArchId(4)).unwrap().bounds();
    assert!((b.min[1] - 0.175).abs() < 1e-5 && (b.max[1] - 7.825).abs() < 1e-5, "{b:?}");
}
