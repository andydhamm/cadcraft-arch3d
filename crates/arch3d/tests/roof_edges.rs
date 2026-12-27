//! The edges of a roof in 3D: the boards cover the slab's edge at eaves and gables, the covering ends in a thin
//! sheet past them, and nothing stands against a wall or another roof.
#![allow(clippy::unwrap_used, clippy::panic)]

use cadcraft_arch3d::{Mesh, Scene3d, SceneCache};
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
