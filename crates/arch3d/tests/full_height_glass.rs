//! Openings that reach the edges of their wall: floor-to-ceiling glass, glass under a parapet or a sloped roof,
//! glass from corner to corner. The wall round them stays, and nothing of it is left in the glass.
#![allow(clippy::unwrap_used, clippy::panic)]

use cadcraft_arch3d::{Mesh, Scene3d, SceneCache};
use cadcraft_doc::arch::curve::OvalArc;
use cadcraft_doc::arch::{Opening, OpeningKind, OpeningTop, Parapet, RoofShape, RoofStyle};
use cadcraft_doc::{ArchId, ArchModel, Level, Roof, Wall};
use cadcraft_geom::{Vec2, Vec3};

fn house() -> ArchModel {
    let mut m = ArchModel::default();
    m.levels.push(Level { index: 0, ceiling_height: 2.4, ..Default::default() });
    let c = [(0.0, 0.0), (10.0, 0.0), (10.0, 8.0), (0.0, 8.0)].map(|(x, y)| Vec2::new(x, y));
    for i in 0..4 {
        m.push_wall(Wall { height: 2.4, exterior: true, ..Wall::new(c[i], c[(i + 1) % 4], 0.2) });
    }
    m
}

fn roofed(style: RoofStyle, parapet: Option<Parapet>, overhang: f64) -> ArchModel {
    let mut m = house();
    let shape = RoofShape { style, parapet, ..Default::default() };
    let seed = Roof { pitch_rise: 6.0, overhang, thickness: 0.2, shape, ..Roof::default() };
    let roof = cadcraft_arch::roof::build_roof(&m, 0, &seed).unwrap();
    m.push_roof(roof);
    m
}

/// A fixed window in the south wall: `(middle, width, sill, height)`.
fn window(at: f64, width: f64, sill: f64, height: f64) -> Opening {
    let mut o = Opening::new(ArchId(0), at, width, height, OpeningKind::Window);
    o.sill = sill;
    o.style = "fixed".to_string();
    o
}

fn part(s: &Scene3d, x: f64, y: f64, z: f64) -> Option<String> {
    s.probe(Vec3::new(x, y, z)).map(|h| h.part.to_string())
}

fn volume(m: &Mesh) -> f64 {
    let p = |i: u32| m.positions[i as usize].map(f64::from);
    let part = |t: &[u32]| {
        let (a, b, c) = (p(t[0]), p(t[1]), p(t[2]));
        a[0] * (b[1] * c[2] - b[2] * c[1]) + a[1] * (b[2] * c[0] - b[0] * c[2]) + a[2] * (b[0] * c[1] - b[1] * c[0])
    };
    m.indices.chunks(3).map(part).sum::<f64>() / 6.0
}

/// Whether glass stands at `x`, `z` somewhere in the depth of the wall round `y`.
fn glazed(s: &Scene3d, x: f64, y: f64, z: f64) -> bool {
    (-24..=24).any(|i| part(s, x, y + 0.005 * f64::from(i), z).as_deref() == Some("glass"))
}

/// The south wall's face area left by its openings, from the volume of its mesh, which must be closed.
fn face(s: &Scene3d) -> f64 {
    let walls: Vec<&Mesh> = s.meshes.iter().filter(|x| x.material == "wall" && x.object == ArchId(0)).collect();
    for w in &walls {
        assert!(w.is_manifold(), "the wall is open");
    }
    walls.iter().map(|w| volume(w)).sum::<f64>() / 0.2
}

/// The rough opening is 0.12 wider and higher than the window.
const MORE: f64 = 0.12;
const WHOLE: f64 = 10.0 * 2.4;

#[test]
fn a_window_at_any_edge_leaves_the_rest_of_the_wall() {
    // (name, window, what it takes, a point over it, a point under it)
    let inside = window(5.0, 2.0, 0.9, 1.2);
    let full = window(5.0, 2.0, 0.0, 2.4);
    let top = window(5.0, 2.0, 0.9, 1.5);
    let bottom = window(5.0, 2.0, 0.0, 1.2);
    let cases = [
        ("inside", inside, (2.0 + MORE) * (1.2 + MORE), true, true),
        ("full height", full, (2.0 + MORE) * 2.4, false, false),
        ("to the top", top, (2.0 + MORE) * 1.5, false, true),
        ("to the floor", bottom, (2.0 + MORE) * (1.2 + MORE), true, false),
    ];
    for (name, o, taken, over, under) in cases {
        let mut m = house();
        let mid = o.sill + o.height / 2.0;
        m.push_opening(o);
        let s = Scene3d::build(&m);
        assert!((face(&s) - (WHOLE - taken)).abs() < 1e-3, "{name}: {} not {}", face(&s), WHOLE - taken);
        assert!(glazed(&s, 5.3, 0.0, mid), "{name}");
        // The wall stands on both sides from the floor to its top.
        for (x, z) in [(1.0, 0.02), (1.0, 2.38), (9.0, 0.02), (9.0, 2.38)] {
            assert_eq!(part(&s, x, 0.0, z).as_deref(), Some("wall"), "{name} at {x}, {z}");
        }
        assert_eq!(part(&s, 5.0, 0.09, 2.37).as_deref() == Some("wall"), over, "{name}: over it");
        assert_eq!(part(&s, 5.0, 0.09, 0.02).as_deref() == Some("wall"), under, "{name}: under it");
    }
}

#[test]
fn glass_from_corner_to_corner_takes_the_wall_and_leaves_its_neighbours() {
    // The widest a command places: the rough opening ends 0.1 m from the corners.
    let ty = cadcraft_doc::arch::Opening::new(ArchId(0), 5.0, 1.0, 1.0, OpeningKind::Window).opening_type();
    let room = cadcraft_arch::opening::min_segment(&ty);
    for (width, left) in [(10.0 - 2.0 * room - MORE, 2.0 * room * 2.4), (10.0, 0.0)] {
        let mut m = house();
        m.push_opening(window(5.0, width, 0.0, 2.4));
        let s = Scene3d::build(&m);
        assert!((face(&s) - left).abs() < 1e-3, "{width}: {} not {left}", face(&s));
        assert!(glazed(&s, 5.3, 0.0, 1.2));
        for (x, y) in [(0.0, 4.0), (10.0, 4.0), (5.0, 8.0)] {
            assert_eq!(part(&s, x, y, 1.2).as_deref(), Some("wall"), "the wall at {x}, {y}");
        }
    }
    let placed = cadcraft_arch::opening::place_opening(&house(), window(5.0, 10.0 - 2.0 * room - MORE, 0.0, 2.4), false);
    assert!(placed.is_ok(), "{placed:?}");
}

#[test]
fn two_windows_side_by_side() {
    // Apart, touching at their rough openings, and mulled (their rough openings overlap).
    for (gap, taken) in [(0.5, 2.0 * (2.0 + MORE)), (MORE, 4.0 + 2.0 * MORE), (0.0, 4.0 + MORE)] {
        for (sill, height, high) in [(0.0, 2.4, 2.4), (0.9, 1.2, 1.2 + MORE)] {
            let mut m = house();
            for at in [4.0 - gap / 2.0, 6.0 + gap / 2.0] {
                m.push_opening(window(at, 2.0, sill, height));
            }
            let s = Scene3d::build(&m);
            assert!((face(&s) - (WHOLE - taken * high)).abs() < 1e-2, "gap {gap}, sill {sill}: {}", face(&s));
            for x in [4.0 - gap / 2.0, 6.0 + gap / 2.0] {
                assert!(glazed(&s, x, 0.0, sill + height / 2.0), "gap {gap}");
            }
        }
    }
    // A full-height one beside an ordinary one.
    let mut m = house();
    m.push_opening(window(3.0, 2.0, 0.0, 2.4));
    m.push_opening(window(7.0, 2.0, 0.9, 1.2));
    let s = Scene3d::build(&m);
    assert!((face(&s) - (WHOLE - 2.12 * 2.4 - 2.12 * 1.32)).abs() < 1e-3);
}

#[test]
fn doors_as_high_as_their_wall() {
    for (kind, style) in
        [(OpeningKind::Door, "sliding"), (OpeningKind::Door, "hinged"), (OpeningKind::GarageDoor, "overhead"), (OpeningKind::CasedOpening, "")]
    {
        let mut m = house();
        let mut o = Opening::new(ArchId(0), 5.0, 1.6, 2.4, kind);
        o.sill = 0.0;
        o.style = style.to_string();
        m.push_opening(o);
        let s = Scene3d::build(&m);
        assert!((face(&s) - (WHOLE - (1.6 + MORE) * 2.4)).abs() < 1e-3, "{kind:?} {style}: {}", face(&s));
    }
}

#[test]
fn full_height_glass_under_a_parapet_and_under_an_eave() {
    let parapet = Some(Parapet { height: 0.5, cap: 0.05 });
    for (m, name) in [
        (roofed(RoofStyle::Flat, parapet, 0.0), "parapet"),
        (roofed(RoofStyle::Hip, None, 0.0), "hip without an overhang"),
        (roofed(RoofStyle::Shed, None, 0.6), "shed"),
    ] {
        let mut m = m;
        m.push_opening(window(5.0, 6.0, 0.0, 2.4));
        let s = Scene3d::build(&m);
        assert!((face(&s) - (WHOLE - (6.0 + MORE) * 2.4)).abs() < 0.02, "{name}: {}", face(&s));
        assert!(glazed(&s, 5.3, 0.0, 1.2), "{name}");
        assert_eq!(part(&s, 1.0, 0.0, 1.2).as_deref(), Some("wall"), "{name}");
        assert_eq!(part(&s, 5.0, 0.0, 2.55).as_deref(), Some("roof"), "{name}: the roof goes over the glass");
    }
}

/// In a gable wall the opening is cut by the slope: a tall one leaves the wall over its square head, one whose
/// head follows the roof takes all of it.
#[test]
fn glass_under_a_sloped_roof() {
    let mut m = roofed(RoofStyle::Gable, None, 0.3);
    let gable = 2.4 * 8.0 + 0.5 * 4.0 * 4.0;
    let at = |m: &ArchModel| {
        let s = Scene3d::build(m);
        let walls: Vec<&Mesh> = s.meshes.iter().filter(|x| x.material == "wall" && x.object == ArchId(1)).collect();
        assert!(walls.iter().all(|w| w.is_manifold()));
        walls.iter().map(|w| volume(w)).sum::<f64>() / 0.2
    };
    let whole = at(&m);
    assert!((whole - gable).abs() < 0.45, "{whole} for about {gable}");
    let tall = Opening { host: ArchId(1), ..window(4.0, 2.0, 0.0, 2.4) };
    let id = m.push_opening(tall);
    assert!((whole - at(&m) - 2.12 * 2.52).abs() < 1e-3, "{}", whole - at(&m));
    // Off the middle, up to the slope over its lower corner and past it.
    m.openings[0].offset = 1.2;
    m.openings[0].height = 2.8;
    let gone = whole - at(&m);
    assert!(gone > 2.12 * 2.5 && gone < 2.12 * 2.92, "{gone}");
    // Up to the roof all along.
    let o = m.openings.iter_mut().find(|o| o.id == id).unwrap();
    (o.offset, o.top, o.height, o.roof_offset) = (4.0, OpeningTop::Roof, 2.4, 0.0);
    let gone = whole - at(&m);
    // The whole wall under the ridge, 2.12 wide.
    let mean = whole_top(&m, 2.94, 5.06);
    assert!((gone - 2.12 * mean).abs() < 1e-2, "{gone} not {}", 2.12 * mean);
}

/// The mean height of the east wall's top between two places along it.
fn whole_top(m: &ArchModel, u0: f64, u1: f64) -> f64 {
    let top = cadcraft_arch3d::walls::roof_top_polyline(m, &m.walls[1], 0.0, 2.4).unwrap();
    let at =
        |u: f64| top.windows(2).find(|w| w[0].x <= u && u <= w[1].x).map(|w| w[0].y + (w[1].y - w[0].y) * (u - w[0].x) / (w[1].x - w[0].x)).unwrap();
    let n = 2000;
    (0..n).map(|i| at(u0 + (u1 - u0) * (f64::from(i) + 0.5) / f64::from(n))).sum::<f64>() / f64::from(n)
}

#[test]
fn full_height_glass_in_a_curved_wall() {
    let mut m = house();
    m.walls[0].curve = OvalArc::through(m.walls[0].start, Vec2::new(5.0, -1.5), m.walls[0].end).unwrap().to_curve();
    assert!(m.walls[0].is_curved());
    let len = m.walls[0].length();
    let before = face(&Scene3d::build(&m));
    m.push_opening(window(len / 2.0, 3.0, 0.0, 2.4));
    let s = Scene3d::build(&m);
    let gone = before - face(&s);
    assert!((gone - 3.12 * 2.4).abs() < 0.05, "{gone}");
    assert!(glazed(&s, 5.0, -1.5, 1.2));
    assert_ne!(part(&s, 5.0, -1.5, 2.37).as_deref(), Some("wall"));
}

#[test]
fn the_cache_follows_a_window_growing_to_the_edges() {
    let mut m = roofed(RoofStyle::Flat, Some(Parapet { height: 0.4, cap: 0.0 }), 0.0);
    m.push_opening(window(5.0, 2.0, 0.9, 1.2));
    let (mut cache, _) = SceneCache::new(&m);
    for (at, width, sill, height) in [(5.0, 2.0, 0.0, 2.4), (5.0, 10.0, 0.0, 2.4), (5.0, 2.0, 0.9, 1.5), (5.0, 2.0, 0.0, 1.0), (5.0, 2.0, 0.9, 1.2)] {
        let o = &mut m.openings[0];
        (o.offset, o.width, o.sill, o.height) = (at, width, sill, height);
        cache.update(&m);
        assert_eq!(cache.scene().digest(), Scene3d::build(&m).digest(), "{width} x {height} at {sill}");
    }
}

/// Openings that say nothing sensible leave the wall whole.
#[test]
fn hostile_openings_leave_the_wall() {
    for (at, width, sill, height) in
        [(f64::NAN, 1.0, 0.0, 2.4), (5.0, f64::INFINITY, 0.0, 2.4), (5.0, 0.0, 0.0, 2.4), (50.0, 1.0, 0.0, 2.4), (5.0, 1.0, 7.0, 1.0)]
    {
        let mut m = house();
        m.push_opening(window(at, width, sill, height));
        let left = face(&Scene3d::build(&m));
        // One without a place is put at the wall's start, where it takes half its width; one without a width
        // is stored 0.9 wide.
        let taken = if at.is_nan() {
            (1.0 + MORE) / 2.0
        } else if width.is_infinite() {
            0.9 + MORE
        } else {
            0.0
        };
        assert!((left - (WHOLE - taken * 2.4)).abs() < 0.05, "{at} {width} {sill} {height}: {left}");
    }
}
