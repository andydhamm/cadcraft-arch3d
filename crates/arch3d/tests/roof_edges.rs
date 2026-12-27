//! The edges of a roof in 3D: the boards cover the slab's edge at eaves and gables, the covering ends in a thin
//! sheet past them, and nothing stands against a wall or another roof.
#![allow(clippy::unwrap_used, clippy::panic)]

use cadcraft_arch3d::{Bounds3, Mesh, Scene3d, SceneCache};
use cadcraft_doc::arch::{Dormer, DormerKind, Finish, MaterialRef, Paint, Parapet, RoofPlane, RoofShape, RoofStyle, RoofTrim};
use cadcraft_doc::{ArchId, ArchModel, Level, Roof, Wall};
use cadcraft_geom::{Vec2, Vec3};

/// Lip of the covering, board, and what the board hangs below the slab.
const LIP: f64 = 0.012;
const BOARD: f64 = 0.025;
const DROP: f64 = 0.1;

fn walls(plan: &[(f64, f64)], height: f64) -> ArchModel {
    let mut m = ArchModel::default();
    m.levels.push(Level { index: 0, ceiling_height: height, ..Default::default() });
    for (i, &(x, y)) in plan.iter().enumerate() {
        let (u, v) = plan[(i + 1) % plan.len()];
        m.push_wall(Wall { height, exterior: true, ..Wall::new(Vec2::new(x, y), Vec2::new(u, v), 0.2) });
    }
    m
}

/// A 10 x 8 m house 2.4 m high, its outer faces 0.1 outside that, under a 6/12 roof 0.2 thick.
fn house(style: RoofStyle, overhang: f64, trim: RoofTrim) -> ArchModel {
    let mut m = walls(&[(0.0, 0.0), (10.0, 0.0), (10.0, 8.0), (0.0, 8.0)], 2.4);
    let shape = RoofShape { style, ..Default::default() };
    let seed = Roof { pitch_rise: style.default_rise(), overhang, thickness: 0.2, trim, shape, ..Roof::default() };
    m.push_roof(cadcraft_arch::roof::build_roof(&m, 0, &seed).unwrap());
    m
}

/// The material of what stands at a place, with its paint.
fn at(s: &Scene3d, x: f64, y: f64, z: f64) -> Option<&str> {
    let p = Vec3::new(x, y, z);
    s.meshes.iter().find(|m| cadcraft_arch3d::probe::probe_mesh(m, p)).map(|m| m.material.as_str())
}

fn named<'a>(s: &'a Scene3d, name: &str) -> Vec<&'a Mesh> {
    s.meshes.iter().filter(|m| m.material == name).collect()
}

fn sound(s: &Scene3d) {
    for m in s.meshes.iter().filter(|m| m.material.contains("roof") || m.material.contains("fascia") || m.material.contains("soffit")) {
        assert!(m.is_manifold(), "{} is open", m.material);
    }
}

#[test]
fn the_fascia_covers_the_edge_of_the_slab_and_the_covering_ends_past_it() {
    let s = Scene3d::build(&house(RoofStyle::Gable, 0.5, RoofTrim::default()));
    sound(&s);
    // The south eave: outline at y = -0.6, the slab's underside there at 2.15 and its top at 2.3736.
    let (edge, under, top) = (-0.6, 2.15, 2.15 + 0.2 * 1.25f64.sqrt());
    let face = edge + LIP;
    for z in [under - DROP + 0.005, under + 0.05, top - 0.03] {
        assert_eq!(at(&s, 5.0, face + 0.002, z), Some("fascia"), "at {z}");
        assert_eq!(at(&s, 5.0, face + BOARD - 0.002, z), Some("fascia"), "at {z}");
        assert_eq!(at(&s, 5.0, face - 0.002, z), None, "nothing in front of the board at {z}");
    }
    assert_eq!(at(&s, 5.0, edge + 0.002, top - 0.005), Some("roof"), "the covering goes on to the edge");
    assert_eq!(at(&s, 5.0, face + BOARD + 0.004, under + 0.05), Some("roof"), "the slab stands behind the board");
    // The soffit follows the slab from the board to the wall.
    assert_eq!(at(&s, 5.0, -0.3, 2.3 - 0.008), Some("soffit"));
    assert_eq!(at(&s, 5.0, -0.108, 2.396 - 0.008), Some("soffit"));
    assert_eq!(at(&s, 5.0, -0.3, 2.3 - 0.02), None);
}

#[test]
fn a_gable_has_rake_boards_from_the_fascia_to_the_ridge() {
    let s = Scene3d::build(&house(RoofStyle::Gable, 0.5, RoofTrim::default()));
    let rakes = named(&s, "fascia-rake");
    assert_eq!(rakes.len(), 2, "one at each end, in one piece over the ridge");
    let lift = 0.2 * 1.25f64.sqrt();
    // Along the whole east edge, at x = 10.6 less the lip, the board covers the slab.
    for k in 1..40 {
        let y = -0.6 + 4.6 * f64::from(k) / 40.0;
        let under = 2.15 + 0.5 * (y + 0.6);
        for z in [under - 0.08, under + 0.02, under + lift - 0.03] {
            assert_eq!(at(&s, 10.6 - LIP - 0.01, y, z), Some("fascia-rake"), "{y} {z}");
            assert_eq!(at(&s, 10.6 - LIP - 0.01, 8.0 - y, z), Some("fascia-rake"), "the other slope, {y} {z}");
        }
        assert_eq!(at(&s, 10.6 - 0.003, y, under + lift - 0.004), Some("roof"));
        assert_eq!(at(&s, 10.6 - 0.003, y, under + 0.1), None, "no covering on the edge");
    }
    // At the ridge the two boards meet: the peak of the board's underside is under that of the slab.
    let peak = 2.15 + 0.5 * 4.6;
    assert_eq!(at(&s, 10.58, 3.999, peak - 0.05), Some("fascia-rake"));
    assert_eq!(at(&s, 10.58, 4.001, peak - 0.05), Some("fascia-rake"));
    // At the foot the rake board ends as low as the fascia it meets, on the mitre between them.
    let low = |m: &Mesh| m.bounds().min[2];
    let fascia = named(&s, "fascia");
    assert_eq!(fascia.len(), 2);
    for m in rakes.iter().chain(&fascia) {
        assert!((low(m) - 2.05).abs() < 1e-5, "{} ends at {}", m.material, low(m));
    }
    let corner = |m: &Mesh| m.positions.iter().any(|p| (p[0] - 10.588).abs() < 1e-5 && (p[1] + 0.588).abs() < 1e-5 && (p[2] - 2.05).abs() < 1e-5);
    assert!(rakes.iter().any(|m| corner(m)) && fascia.iter().any(|m| corner(m)), "they share the foot of the corner");
}

/// Without an overhang the boards stand in front of the walls, and the covering still ends past them.
#[test]
fn a_flush_roof_has_its_boards_in_front_of_the_walls() {
    for style in RoofStyle::ALL {
        let s = Scene3d::build(&house(style, 0.0, RoofTrim::default()));
        sound(&s);
        for m in s.meshes.iter().filter(|m| m.material == "fascia") {
            let behind = m.positions.iter().all(|p| p[0] > -0.0999 && p[0] < 10.0999 && p[1] > -0.0999 && p[1] < 8.0999);
            assert!(!behind, "{style:?}: a fascia inside the walls");
        }
    }
    let s = Scene3d::build(&house(RoofStyle::Gable, 0.0, RoofTrim::default()));
    assert_eq!(at(&s, 5.0, -0.1 - BOARD / 2.0, 2.45), Some("fascia"));
    assert_eq!(at(&s, 5.0, -0.1 + 0.002, 2.3), Some("wall"));
    assert_eq!(at(&s, 10.1 + BOARD / 2.0, 4.0, 4.5), Some("fascia-rake"));
}

/// Hips and valleys take a fascia round the house and no rake; a flat roof its boards on every side, or none behind
/// a parapet; the high edge of a shed roof a board of its own.
#[test]
fn every_style_has_the_boards_its_edges_need() {
    for (style, parapet, rakes) in [
        (RoofStyle::Hip, None, 0),
        (RoofStyle::Gable, None, 2),
        (RoofStyle::Shed, None, 2),
        (RoofStyle::Flat, None, 0),
        (RoofStyle::Flat, Some(Parapet::default()), 0),
        (RoofStyle::Gambrel, None, 2),
        (RoofStyle::Mansard, None, 0),
        (RoofStyle::DutchGable, None, 2),
        (RoofStyle::HalfHip, None, 4),
        (RoofStyle::Arched, None, 2),
        (RoofStyle::Curved, None, 2),
    ] {
        let mut m = house(RoofStyle::Hip, 0.4, RoofTrim::default());
        let shape = RoofShape { style, parapet, ..Default::default() };
        let overhang = if parapet.is_some() { 0.0 } else { 0.4 };
        let seed = Roof { pitch_rise: style.default_rise(), overhang, thickness: 0.2, shape, ..Roof::default() };
        m.roofs.clear();
        m.push_roof(cadcraft_arch::roof::build_roof(&m, 0, &seed).unwrap());
        let s = Scene3d::build(&m);
        sound(&s);
        assert_eq!(named(&s, "fascia-rake").len(), rakes, "{style:?}");
        let fascia = named(&s, "fascia");
        assert_eq!(fascia.is_empty(), parapet.is_some(), "{style:?}");
        // Along the whole outline the slab shows nothing of itself below the sheet of the covering.
        if parapet.is_none() {
            for i in 0..60 {
                let (x, y) = (-0.5 + 11.0 * (f64::from(i) + 0.37) / 60.0, -0.5 + 9.0 * (f64::from(i) + 0.37) / 60.0);
                for (x, y) in [(x, -0.497), (x, 8.497), (-0.497, y), (10.497, y)] {
                    let under = cadcraft_arch::ceiling::roof_underside_at(&m, 0, Vec2::new(x, y)).unwrap();
                    assert_eq!(at(&s, x, y, under + 0.06), None, "{style:?} at {x} {y}");
                    let behind = Vec2::new(x.clamp(-0.475, 10.475), y.clamp(-0.475, 8.475));
                    let under = cadcraft_arch::ceiling::roof_underside_at(&m, 0, behind).unwrap();
                    let board = at(&s, behind.x, behind.y, under + 0.06);
                    assert!(matches!(board, Some("fascia" | "fascia-rake")), "{style:?} at {behind:?}: {board:?}");
                }
            }
        }
    }
}

/// A curved roof is cut into strips at round numbers; none of them leaves a face inside the boards or the slab.
#[test]
fn no_faces_are_left_inside() {
    for (style, overhang) in [(RoofStyle::Curved, 0.4), (RoofStyle::Curved, 0.5), (RoofStyle::Arched, 0.4), (RoofStyle::Gambrel, 0.4)] {
        let s = Scene3d::build(&house(style, overhang, RoofTrim::default()));
        for m in s.meshes.iter().filter(|m| m.material == "roof" || m.material == "fascia-rake") {
            let mut faces: Vec<[[i64; 3]; 3]> = Vec::new();
            for t in m.indices.chunks(3) {
                let mut f: Vec<[i64; 3]> = t.iter().map(|i| m.positions[*i as usize].map(|v| (f64::from(v) * 1e4).round() as i64)).collect();
                f.sort_unstable();
                faces.push([f[0], f[1], f[2]]);
            }
            let across = |f: &[[i64; 3]; 3]| f.iter().all(|p| p[1] == f[0][1]) && f[0][1] > -4000 && f[0][1] < 84_000 && f[0] != f[1] && f[1] != f[2];
            let inside: Vec<_> = faces.iter().filter(|f| across(f)).collect();
            // At the ridge the slab of each plane ends; the boards go on over it.
            let ridge = |f: &&&[[i64; 3]; 3]| m.material != "roof" || (f[0][1] - 40_000).abs() > 20;
            assert_eq!(inside.iter().filter(ridge).count(), 0, "{style:?} over {overhang}: {} has {inside:?}", m.material);
        }
    }
}

/// Rafter tails open the eave: the slab's own edge is covered, the rakes keep their boards, and a fascia goes over
/// the ends of the tails when it is asked for with them.
#[test]
fn rafter_tails_open_the_eaves_only() {
    let tails = RoofTrim { tails: 0.6, ..Default::default() };
    let s = Scene3d::build(&house(RoofStyle::Gable, 0.5, tails));
    sound(&s);
    assert!(named(&s, "fascia").is_empty() && named(&s, "soffit").is_empty());
    assert_eq!(named(&s, "fascia-rake").len(), 2);
    let edges = named(&s, "fascia-edge");
    assert_eq!(edges.len(), 2);
    assert!((edges[0].bounds().min[2] - 2.15).abs() < 1e-5, "no lower than the slab");
    assert_eq!(at(&s, 5.0, -0.3, 2.3 - 0.008), Some("fascia-deck"));

    let s = Scene3d::build(&house(RoofStyle::Gable, 0.5, RoofTrim { tail_fascia: true, ..tails }));
    sound(&s);
    assert!(named(&s, "fascia-edge").is_empty() && named(&s, "soffit").is_empty());
    let fascia = named(&s, "fascia");
    assert_eq!(fascia.len(), 2);
    assert!((fascia[0].bounds().min[2] - 2.05).abs() < 1e-5);
    let ends = named(&s, "fascia-tails")[0].bounds();
    assert!((ends.min[1] + 0.6 - LIP - BOARD).abs() < 1e-5, "the tails end behind it: {ends:?}");
}

/// A plane drawn by hand against a wall has boards on its free edges and none against the wall; two planes that
/// meet at a ridge have none there.
#[test]
fn nothing_stands_against_a_wall_or_another_roof() {
    let v = Vec2::new;
    let plane = |ring: Vec<Vec2>, base_edge: [f64; 4]| {
        let plane = RoofPlane { ring, base_edge, slope: 0.25, thickness: 0.1, eave_z: 2.4, ..Default::default() };
        Roof { manual: true, hand_edited: true, planes: vec![plane], ..Default::default() }
    };
    let mut m = walls(&[(0.0, 0.0), (10.0, 0.0), (10.0, 8.0), (0.0, 8.0)], 4.0);
    m.push_roof(plane(vec![v(1.0, -2.5), v(9.0, -2.5), v(9.0, -0.1), v(1.0, -0.1)], [1.0, -2.5, 9.0, -2.5]));
    let porch = Scene3d::build(&m);
    sound(&porch);
    assert_eq!((named(&porch, "fascia").len(), named(&porch, "fascia-rake").len()), (1, 2));
    // The same plane standing free has a board on its high edge too.
    m.walls.clear();
    let free = Scene3d::build(&m);
    assert_eq!((named(&free, "fascia").len(), named(&free, "fascia-rake").len()), (2, 2));
    // Its other half as a roof of its own closes the ridge.
    m.push_roof(plane(vec![v(1.0, -0.1), v(9.0, -0.1), v(9.0, 2.3), v(1.0, 2.3)], [9.0, 2.3, 1.0, 2.3]));
    let both = Scene3d::build(&m);
    sound(&both);
    assert_eq!((named(&both, "fascia").len(), named(&both, "fascia-rake").len()), (2, 4), "each roof has its own");
}

#[test]
fn the_roofs_of_dormers_have_boards_of_the_same_paint() {
    let mut m = house(RoofStyle::Gable, 0.4, RoofTrim::default());
    m.roofs[0].pitch_rise = 9.0;
    let seed = m.roofs[0].clone();
    m.roofs[0] = cadcraft_arch::roof::build_roof(&m, 0, &seed).unwrap();
    for kind in [DormerKind::Gable, DormerKind::Shed, DormerKind::Hip, DormerKind::Arched] {
        m.dormers.clear();
        m.push_dormer(Dormer { at: Vec2::new(5.0, 0.8), ..Dormer::of(kind) });
        assert_eq!(cadcraft_arch::dormer::standing_in(&m).len(), 1, "{kind:?}");
        let s = Scene3d::build(&m);
        for x in s.meshes.iter().filter(|x| x.material.contains("dormer")) {
            assert!(x.is_manifold(), "{kind:?}: {} is open", x.material);
        }
        assert_eq!(named(&s, "fascia-dormer").len(), 1, "{kind:?}");
        assert_eq!(named(&s, "fascia-dormer-rake").len(), usize::from(kind != DormerKind::Hip), "{kind:?}");
        assert_eq!(named(&s, "fascia-dormer-soffit").len(), 1, "{kind:?}");
        // They take the paint of the main roof's boards, and none of them without a fascia.
        let mut painted = m.clone();
        let white = Paint { material: Some(MaterialRef::Finish(Finish::Wood)), ..Default::default() };
        painted.paints.insert("roof/r0/rake".into(), white);
        let (mut cache, _) = SceneCache::new(&m);
        cache.update(&painted);
        assert_eq!(cache.scene().digest(), Scene3d::build(&painted).digest(), "{kind:?}");
        let rakes = cache.scene().meshes.iter().filter(|x| x.material == "fascia-dormer-rake:finish:wood").count();
        assert_eq!(rakes, usize::from(kind != DormerKind::Hip), "{kind:?}");
        assert!(rakes == 0 || cache.scene().materials.contains_key("fascia-dormer-rake:finish:wood"));
        painted.roofs[0].fascia = false;
        assert!(!Scene3d::build(&painted).meshes.iter().any(|x| x.material.starts_with("fascia") && !x.material.ends_with("soffit")), "{kind:?}");
    }
}

/// The soffit goes on into the wall: ending right at its face it would leave a gap of a pixel here and there.
#[test]
fn the_soffit_reaches_into_the_wall() {
    let s = Scene3d::build(&house(RoofStyle::Gable, 0.5, RoofTrim::default()));
    let inner = |axis: usize, face: f64| {
        let near = |p: &&[f32; 3]| (f64::from(p[axis]) - face).abs() < 0.02;
        named(&s, "soffit").iter().flat_map(|m| &m.positions).filter(near).map(|p| f64::from(p[axis])).collect::<Vec<_>>()
    };
    assert!(!inner(1, -0.1).is_empty() && inner(1, -0.1).iter().all(|y| *y > -0.0999), "{:?}", inner(1, -0.1));
    assert!(!inner(0, 10.1).is_empty() && inner(0, 10.1).iter().all(|x| *x < 10.0999), "{:?}", inner(0, 10.1));
}

/// Moving a wall away from a roof opens the edge it closed, in a cached scene too.
#[test]
fn the_cache_follows_what_stands_beside_a_roof() {
    let mut m = walls(&[(0.0, 0.0), (10.0, 0.0), (10.0, 8.0), (0.0, 8.0)], 4.0);
    let ring = [(1.0, -2.5), (9.0, -2.5), (9.0, -0.1), (1.0, -0.1)].map(|(x, y)| Vec2::new(x, y)).to_vec();
    let plane = RoofPlane { ring, base_edge: [1.0, -2.5, 9.0, -2.5], slope: 0.25, thickness: 0.1, eave_z: 2.4, ..Default::default() };
    m.push_roof(Roof { manual: true, hand_edited: true, planes: vec![plane], ..Default::default() });
    let (mut cache, _) = SceneCache::new(&m);
    m.walls.retain(|w| w.id != ArchId(0));
    cache.update(&m);
    let full = Scene3d::build(&m);
    assert_eq!(cache.scene().digest(), full.digest());
    assert_eq!(named(&full, "fascia").len(), 2);
}

/// A plane drawn by hand, 0.1 thick, rising 1 in 2 from `base`.
fn drawn(ring: &[(f64, f64)], base_edge: [f64; 4], trim: RoofTrim) -> Roof {
    let ring = ring.iter().map(|&(x, y)| Vec2::new(x, y)).collect();
    let plane = RoofPlane { ring, base_edge, slope: 0.5, thickness: 0.1, eave_z: 2.4, ..Default::default() };
    Roof { manual: true, hand_edited: true, planes: vec![plane], trim, ..Default::default() }
}

/// Two planes over the lines of a 10 x 8 m house, `out` past them on every side.
fn drawn_gable(out: f64, trim: RoofTrim) -> ArchModel {
    let mut m = walls(&[(0.0, 0.0), (10.0, 0.0), (10.0, 8.0), (0.0, 8.0)], 2.4);
    let (l, r, s, n) = (-out, 10.0 + out, -out, 8.0 + out);
    m.push_roof(drawn(&[(l, s), (r, s), (r, 4.0), (l, 4.0)], [l, s, r, s], trim));
    m.push_roof(drawn(&[(r, n), (l, n), (l, 4.0), (r, 4.0)], [r, n, l, n], trim));
    m
}

fn bounds(s: &Scene3d, name: &str) -> Vec<Bounds3> {
    named(s, name).iter().map(|m| m.bounds()).collect()
}

/// A roof drawn on the lines of the walls has its boards and its gutters in front of them and no soffit in the house.
#[test]
fn a_roof_drawn_on_the_wall_lines_is_open_from_below() {
    let mut m = drawn_gable(0.0, RoofTrim { gutters: true, ..Default::default() });
    m.push_dormer(Dormer { at: Vec2::new(5.0, 1.2), ..Dormer::of(DormerKind::Skylight) });
    let s = Scene3d::build(&m);
    sound(&s);
    for (x, y) in [(5.0, 1.5), (2.0, 1.0), (9.0, 3.5), (5.0, 6.0)] {
        let under = cadcraft_arch::ceiling::roof_underside_at(&m, 0, Vec2::new(x, y)).unwrap_or(2.4 + 0.5 * y);
        assert_eq!(at(&s, x, y, under - 0.008), None, "nothing under the roof at {x} {y}");
    }
    let fascia = bounds(&s, "fascia");
    assert_eq!(fascia.len(), 2);
    assert!(fascia.iter().all(|b| b.max[1] < -0.0999 || b.min[1] > 8.0999), "inside a wall: {fascia:?}");
    for b in bounds(&s, "fascia-rake") {
        assert!(b.max[0] < -0.0999 || b.min[0] > 10.0999, "inside a wall: {b:?}");
    }
    let gutters = bounds(&s, "fascia-gutter");
    assert_eq!(gutters.len(), 2);
    assert!(gutters.iter().all(|b| b.max[1] < -0.0999 || b.min[1] > 8.0999), "inside a wall: {gutters:?}");
}

/// A wall under the other end of a roof is not the one under an open end, and a soffit that goes over a skylight is
/// open there.
#[test]
fn a_soffit_goes_no_further_than_the_overhang() {
    let mut m = ArchModel::default();
    m.levels.push(Level { index: 0, ceiling_height: 2.4, ..Default::default() });
    m.push_wall(Wall { height: 2.4, exterior: true, ..Wall::new(Vec2::new(6.0, 0.0), Vec2::new(6.0, 4.0), 0.2) });
    m.push_roof(drawn(&[(0.0, 0.0), (6.0, 0.0), (6.0, 4.0), (0.0, 4.0)], [0.0, 0.0, 6.0, 0.0], RoofTrim::default()));
    let s = Scene3d::build(&m);
    sound(&s);
    assert_eq!(at(&s, 3.0, 2.0, 2.4 + 1.0 - 0.008), None, "a roof on posts beside a wall");
    // A porch under the end of a house's roof has one up to the house, with the skylight in it open.
    m.walls.clear();
    for (x, y, u, v) in [(3.0, 0.0, 10.0, 0.0), (10.0, 0.0, 10.0, 4.0), (10.0, 4.0, 3.0, 4.0), (3.0, 4.0, 3.0, 0.0)] {
        m.push_wall(Wall { height: 2.4, exterior: true, ..Wall::new(Vec2::new(x, y), Vec2::new(u, v), 0.2) });
    }
    m.roofs.clear();
    m.push_roof(drawn(&[(0.0, 0.0), (10.0, 0.0), (10.0, 4.0), (0.0, 4.0)], [0.0, 0.0, 10.0, 0.0], RoofTrim::default()));
    m.push_dormer(Dormer { at: Vec2::new(1.5, 1.5), ..Dormer::of(DormerKind::Skylight) });
    assert_eq!(cadcraft_arch::dormer::standing_in(&m).len(), 1);
    let s = Scene3d::build(&m);
    sound(&s);
    assert_eq!(at(&s, 2.7, 2.0, 2.4 + 1.0 - 0.008), Some("soffit"));
    assert_eq!(at(&s, 6.0, 2.0, 2.4 + 1.0 - 0.008), None, "in the house");
    assert_eq!(at(&s, 1.5, 1.8, 2.4 + 0.9 - 0.008), None, "under the skylight");
}

/// The boards of the small gable of a Dutch gable end on the end slope.
#[test]
fn no_board_comes_through_the_end_slope_of_a_dutch_gable() {
    let mut m = house(RoofStyle::DutchGable, 0.4, RoofTrim::default());
    for depth in [0.0, 0.3] {
        m.roofs[0].planes.iter_mut().for_each(|p| p.fascia_depth = depth);
        let s = Scene3d::build(&m);
        sound(&s);
        assert_eq!(named(&s, "fascia-rake").len(), 2, "the boards are there");
        let ends = m.roofs[0].planes.iter().filter(|p| p.part == cadcraft_doc::arch::PlanePart::Skirt);
        assert_eq!(ends.clone().count(), 2);
        for end in ends {
            let lift = end.thickness * end.slope.hypot(1.0);
            for p in named(&s, "fascia-rake").iter().flat_map(|b| &b.positions) {
                let at = Vec2::new(f64::from(p[0]), f64::from(p[1]));
                let Some(under) = cadcraft_arch::ceiling::underside_z_of(end, at) else { continue };
                // The end slopes rise inwards, so each is only over its own end of the house.
                if (at.x - 5.0) * (end.base_edge[0] - 5.0) > 0.0 {
                    assert!(f64::from(p[2]) > under + lift - 1e-4, "{p:?} is in or under the end slope at {}", under + lift);
                }
            }
        }
    }
}

/// The board over an arched front is one kind all along the arch, in one plane.
#[test]
fn the_board_over_an_arched_dormer_is_a_rake_board_up_to_its_crown() {
    let mut m = house(RoofStyle::Gable, 0.4, RoofTrim::default());
    m.roofs[0].pitch_rise = 9.0;
    let seed = m.roofs[0].clone();
    m.roofs[0] = cadcraft_arch::roof::build_roof(&m, 0, &seed).unwrap();
    for kind in [DormerKind::Arched, DormerKind::Eyebrow] {
        m.dormers.clear();
        m.push_dormer(Dormer { at: Vec2::new(5.0, 1.2), ..Dormer::of(kind) });
        let s = Scene3d::build(&m);
        for b in named(&s, "fascia-dormer") {
            assert!(b.positions.iter().all(|p| (p[0] - 5.0).abs() > 0.5), "{kind:?}: a fascia over the front");
        }
        let rake = named(&s, "fascia-dormer-rake");
        assert_eq!(rake.len(), 1, "{kind:?}");
        // What looks to the front lies in one plane.
        let front = rake[0].positions.iter().zip(&rake[0].normals).filter(|(_, n)| n[1] < -0.99).map(|(p, _)| p[1]);
        let (lo, hi) = front.fold((f32::MAX, f32::MIN), |(lo, hi), y| (lo.min(y), hi.max(y)));
        assert!(hi - lo < 1e-5, "{kind:?}: the front of the board steps from {lo} to {hi}");
    }
}

/// The beams in a gable come out through its rake board, and a truss stands in front of it under the lip of the covering.
#[test]
fn gable_timber_ends_in_front_of_the_rake_board() {
    use cadcraft_doc::arch::GableTrim;
    for (gable, out) in [(GableTrim::Beams, 0.05), (GableTrim::Truss, 0.01)] {
        let mut m = house(RoofStyle::Gable, 0.6, RoofTrim { gable, ..Default::default() });
        let east = |m: &ArchModel| bounds(&Scene3d::build(m), "fascia-timber")[0].max[0];
        let (edge, face) = (10.7, 10.7 - LIP);
        assert!((east(&m) - face - out).abs() < 1e-5, "{gable:?} ends at {}", east(&m));
        m.roofs[0].fascia = false;
        assert!((east(&m) - (edge - 0.02)).abs() < 1e-5, "{gable:?} without a board");
    }
}

/// An edge that stands against a wall for a part of its length has its board on the rest.
#[test]
fn a_board_starts_where_the_wall_beside_a_roof_ends() {
    let mut m = walls(&[(0.0, 0.0), (10.0, 0.0), (10.0, 8.0), (0.0, 8.0)], 4.5);
    for (from, to) in [(5.0, 15.0), (8.0, 15.0), (-3.0, 5.0), (-3.0, 14.0)] {
        m.roofs.clear();
        m.push_roof(drawn(&[(from, -2.5), (to, -2.5), (to, -0.1), (from, -0.1)], [from, -2.5, to, -2.5], RoofTrim::default()));
        let s = Scene3d::build(&m);
        sound(&s);
        let z = 2.4 + 0.5 * 2.38 + 0.03;
        for k in 0..40 {
            let x = from + 0.05 + (to - from - 0.1) * f64::from(k) / 39.0;
            if (x + 0.1).abs() < 0.05 || (x - 10.1).abs() < 0.05 {
                continue;
            }
            let want = if (-0.1..10.1).contains(&x) { "roof" } else { "fascia" };
            assert_eq!(at(&s, x, -0.12, z), Some(want), "the roof from {from} to {to} at {x}");
        }
    }
}

/// A skylight or a dormer close to the edge leaves the boards of its slope as thick as the others.
#[test]
fn an_opening_near_the_edge_does_not_thin_the_boards() {
    let mut m = house(RoofStyle::Gable, 0.4, RoofTrim::default());
    m.roofs[0].pitch_rise = 9.0;
    let seed = m.roofs[0].clone();
    m.roofs[0] = cadcraft_arch::roof::build_roof(&m, 0, &seed).unwrap();
    for (kind, y) in [(DormerKind::Skylight, -0.48), (DormerKind::Skylight, -0.497), (DormerKind::Gable, -0.48)] {
        m.dormers.clear();
        m.push_dormer(Dormer { at: Vec2::new(5.0, y), ..Dormer::of(kind) });
        assert_eq!(cadcraft_arch::dormer::standing_in(&m).len(), 1, "{kind:?} at {y}");
        let s = Scene3d::build(&m);
        sound(&s);
        assert_eq!(named(&s, "fascia-rake").len(), 2, "{kind:?} at {y}: in one piece over the ridge");
        let fascia = bounds(&s, "fascia");
        assert_eq!(fascia.len(), 2, "{kind:?} at {y}");
        assert!(fascia.iter().any(|b| (b.min[1] + 0.5 - LIP).abs() < 1e-5 && (b.max[1] + 0.5 - LIP - BOARD).abs() < 1e-5), "{fascia:?}");
    }
}

/// A roof drawn past the walls takes everything a roof made from them does.
#[test]
fn a_drawn_roof_past_its_walls_takes_tails_returns_and_timber() {
    use cadcraft_doc::arch::GableTrim;
    let trim = RoofTrim { tails: 0.6, returns: 0.4, gable: GableTrim::Beams, gutters: true, ..Default::default() };
    let s = Scene3d::build(&drawn_gable(0.6, trim));
    sound(&s);
    for name in ["fascia-tails", "fascia-returns", "fascia-timber", "fascia-gutter"] {
        assert_eq!(named(&s, name).len(), 2, "{name}");
    }
    // Over the wall lines by 0.6: 0.5 past the faces of the walls.
    let tails = bounds(&s, "fascia-tails");
    assert!(tails.iter().any(|b| (b.min[1] + 0.58).abs() < 1e-5 && (b.max[1] + 0.1).abs() < 1e-5), "{tails:?}");
    let timber = bounds(&s, "fascia-timber");
    assert!(timber.iter().all(|b| b.min[0] < -0.57 && b.max[0] > 10.57), "{timber:?}");
    // On the wall lines there is no overhang to put them under.
    let s = Scene3d::build(&drawn_gable(0.0, trim));
    assert!(named(&s, "fascia-tails").is_empty() && named(&s, "fascia-timber").is_empty());
}

/// The gutter hangs outside the low edge, whichever way round the base edge runs and wherever on the edge it lies.
#[test]
fn a_gutter_hangs_outside_the_low_edge() {
    let ring = [(0.0, 0.0), (6.0, 0.0), (6.0, 3.0), (0.0, 3.0)];
    let gutters = RoofTrim { gutters: true, ..Default::default() };
    // The base edge, the slope to its left, and the low edge.
    for (base, slope, low) in [
        ([0.0, 0.0, 6.0, 0.0], 0.5, 0.0),
        ([6.0, 0.0, 0.0, 0.0], -0.5, 0.0),
        ([0.0, 3.0, 6.0, 3.0], -0.5, 3.0),
        ([0.0, 3.0, 6.0, 3.0], 0.5, 0.0),
        ([0.0, 0.0, 6.0, 0.0], -0.5, 3.0),
        ([1.0, 0.0, 5.0, 0.0], 0.5, 0.0),
        ([0.0, 0.0, 5.0, 0.0], 0.5, 0.0),
    ] {
        let mut roof = drawn(&ring, base, gutters);
        roof.planes[0].slope = slope;
        let mut m = ArchModel::default();
        m.push_roof(roof);
        let s = Scene3d::build(&m);
        sound(&s);
        let gutter = bounds(&s, "fascia-gutter");
        assert_eq!(gutter.len(), 1, "{base:?} {slope}");
        let (near, far) =
            if low == 0.0 { (LIP - gutter[0].max[1], gutter[0].min[1]) } else { (gutter[0].min[1] - 3.0 + LIP, 3.0 - gutter[0].max[1]) };
        assert!(near.abs() < 1e-5 && far < -0.1, "{base:?} {slope}: {gutter:?}");
        assert!(gutter[0].min[0].abs() < 1e-5 && (gutter[0].max[0] - 6.0).abs() < 1e-5, "all along the edge: {gutter:?}");
    }
}

/// The soffit under an eave corner is one piece: no face stands in it on the mitre, where it would show as a line.
#[test]
fn the_soffit_has_no_seam_under_an_eave_corner() {
    for (style, depth) in [(RoofStyle::Gable, 0.0), (RoofStyle::Hip, 0.0), (RoofStyle::Hip, 0.3)] {
        let mut m = house(style, 0.5, RoofTrim::default());
        m.roofs[0].planes.iter_mut().for_each(|p| p.soffit_depth = depth);
        let s = Scene3d::build(&m);
        sound(&s);
        let soffits = named(&s, "soffit");
        assert!(!soffits.is_empty());
        for m in soffits {
            for t in m.indices.chunks(3) {
                let on = |i: &u32| {
                    let p = m.positions[*i as usize];
                    ((p[0] + 0.6) - (p[1] + 0.6)).abs() < 1e-4 && p[0] < -0.05
                };
                assert!(!t.iter().all(on), "{style:?} {depth}: a face on the mitre");
            }
        }
    }
}
