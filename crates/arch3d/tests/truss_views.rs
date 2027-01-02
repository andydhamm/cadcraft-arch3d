//! Trusses in the 3D scene, in the drawings of the house and in the incremental build.
#![allow(clippy::unwrap_used)]

use std::collections::{BTreeMap, BTreeSet};

use cadcraft_arch::frame::{HouseFrame, MemberRole};
use cadcraft_arch::plan::framing::NOTICE;
use cadcraft_arch3d::mesh::Mesh;
use cadcraft_arch3d::views::refresh;
use cadcraft_arch3d::{Scene3d, SceneCache};
use cadcraft_doc::arch::{
    ArchId, ArchModel, ArchView, FrameArea, FrameSettings, Level, Roof, RoofDirective, RoofFraming, RoofShape, RoofStyle, RoofSystem, Room,
    TrussKind, ViewGeometry, ViewKind, Wall,
};
use cadcraft_geom::Vec2;

const PARTS: [&str; 4] = ["frame-top-chord", "frame-bottom-chord", "frame-web", "frame-heel"];

/// 10 along the ridge, or along the eaves of a shed, by `deep`, trusses asked for: of `kind`, else what fits.
fn house(deep: f64, style: RoofStyle, flat: bool, kind: Option<TrussKind>) -> ArchModel {
    let mut m = ArchModel { levels: vec![Level { index: 0, elevation: 0.0, ..Default::default() }], ..Default::default() };
    let c = [(0.0, 0.0), (10.0, 0.0), (10.0, deep), (0.0, deep)].map(|(x, y)| Vec2::new(x, y));
    for k in 0..4 {
        let roof_directive = if k % 2 == 1 { RoofDirective::Gable } else { RoofDirective::default() };
        m.push_wall(Wall { exterior: true, height: 2.7, roof_directive, ..Wall::new(c[k], c[(k + 1) % 4], 0.2) });
    }
    for r in cadcraft_arch::room::detect_rooms_at_level(&m, 0) {
        m.push_room(Room { ceiling_height: flat.then_some(2.4), flat_ceiling: flat, ..r });
    }
    let shape = RoofShape { style, ..Default::default() };
    let pitch_rise = if style == RoofStyle::Shed { 3.0 } else { 6.0 };
    let wish = Roof { shape, pitch_rise, pitch_run: 12.0, overhang: 0.4, thickness: 0.25, ..Default::default() };
    let mut roof = cadcraft_arch::roof::build_roof(&m, 0, &wish).unwrap();
    roof.framing = Some(Box::new(RoofFraming { system: Some(RoofSystem::Trusses), truss_kind: kind, ..Default::default() }));
    m.push_roof(roof);
    m.frame = Some(FrameSettings { enabled: true, whole: true, ..Default::default() });
    m
}

fn gable() -> ArchModel {
    house(7.0, RoofStyle::Gable, true, None)
}

fn parts(scene: &Scene3d) -> Vec<&Mesh> {
    scene.meshes.iter().filter(|m| PARTS.iter().any(|p| m.material.starts_with(p))).collect()
}

/// Every edge of a triangle is that of one other, the other way round, by the places of its ends: the boards of one mesh
/// share no corners by number.
fn is_closed(m: &Mesh) -> bool {
    let at = |k: u32| m.positions[k as usize].map(|v| (f64::from(v) * 1e5).round() as i64);
    let mut edges: BTreeMap<([i64; 3], [i64; 3]), i32> = BTreeMap::new();
    for t in m.indices.chunks(3) {
        let [a, b, c] = [at(t[0]), at(t[1]), at(t[2])];
        for (p, q) in [(a, b), (b, c), (c, a)].into_iter().filter(|(p, q)| p != q) {
            let (key, turn) = if p < q { ((p, q), 1) } else { ((q, p), -1) };
            *edges.entry(key).or_default() += turn;
        }
    }
    !edges.is_empty() && edges.values().all(|n| *n == 0)
}

/// What the faces of `m` hold between them: negative with the normals inwards.
fn volume(m: &Mesh) -> f64 {
    let at = |k: u32| m.positions[k as usize].map(f64::from);
    let one = |t: &[u32]| {
        let [a, b, c] = [at(t[0]), at(t[1]), at(t[2])];
        let n = [b[1] * c[2] - b[2] * c[1], b[2] * c[0] - b[0] * c[2], b[0] * c[1] - b[1] * c[0]];
        (a[0] * n[0] + a[1] * n[1] + a[2] * n[2]) / 6.0
    };
    m.indices.chunks(3).map(one).sum()
}

/// What the boards of the members of these roles hold, by their length and size, as an upper bound.
fn wood(f: &HouseFrame, role: MemberRole) -> f64 {
    f.members().filter(|m| m.key.role == role).map(|m| m.length * m.size.width * f64::from(m.size.plies.max(1)) * m.size.depth).sum()
}

#[test]
fn the_meshes_of_the_five_kinds_are_closed() {
    let mut webs_with_cuts = 0;
    for (kind, style, flat) in [
        (TrussKind::KingPost, RoofStyle::Gable, true),
        (TrussKind::Fink, RoofStyle::Gable, true),
        (TrussKind::Howe, RoofStyle::Gable, true),
        (TrussKind::Scissor, RoofStyle::Gable, false),
        (TrussKind::Mono, RoofStyle::Shed, true),
    ] {
        let mut m = house(7.0, style, flat, Some(kind));
        let f = HouseFrame::make(&m, None);
        assert!(f.trusses().count() > 10 && f.trusses().all(|t| t.kind == kind), "{kind:?}: {} trusses", f.trusses().count());
        webs_with_cuts += f.members().filter(|m| m.key.role == MemberRole::Web && !(m.board.seats.is_empty() && m.board.trims.is_empty())).count();
        let scene = Scene3d::build(&m);
        for (part, role) in PARTS.iter().zip([MemberRole::TopChord, MemberRole::BottomChord, MemberRole::Web, MemberRole::Heel]) {
            let (wood, meshes) = (wood(&f, role), parts(&scene).into_iter().filter(|x| x.material.starts_with(part)).collect::<Vec<_>>());
            assert_eq!(meshes.is_empty(), wood == 0.0, "{kind:?} {part}");
            for x in &meshes {
                assert!(is_closed(x), "{kind:?}: {} is open", x.material);
            }
            let held: f64 = meshes.iter().map(|x| volume(x)).sum();
            assert!(held >= 0.5 * wood && held <= 1.01 * wood, "{kind:?} {part}: {held} of {wood}");
        }
        m.frame.as_mut().unwrap().whole = false;
        assert!(parts(&Scene3d::build(&m)).is_empty(), "{kind:?}: a finished house shows a truss");
    }
    println!("{webs_with_cuts} webs have a seat or a trim");
}

/// An area over one end of the south slope: the slope opens, and its trusses stand in it whole.
#[test]
fn an_opened_slope_shows_its_trusses_whole() {
    let mut m = gable();
    let all: BTreeMap<String, f64> = parts(&Scene3d::build(&m)).into_iter().map(|x| (x.material.clone(), volume(x))).collect();
    let ring = [(-2.0, -2.0), (12.0, -2.0), (12.0, 3.0), (-2.0, 3.0)].map(|(x, y)| Vec2::new(x, y)).to_vec();
    m.frame = Some(FrameSettings { enabled: true, areas: vec![FrameArea { ring, ..Default::default() }], ..Default::default() });
    let f = HouseFrame::make(&m, None);
    assert_eq!(f.planes_shown(&m, &m.roofs[0]).len(), 1, "one slope of two");
    let scene = Scene3d::build(&m);
    let open: BTreeMap<String, f64> = parts(&scene).into_iter().map(|x| (x.material.clone(), volume(x))).collect();
    assert!(all.len() >= 3, "chords and webs: {all:?}");
    assert_eq!(open.keys().collect::<Vec<_>>(), all.keys().collect::<Vec<_>>());
    for (part, held) in &all {
        assert!((open[part] - held).abs() < 1e-6, "{part}: {} of {held}", open[part]);
    }
    assert_eq!(SceneCache::new(&m).0.scene().digest(), scene.digest());
}

#[test]
fn turning_trusses_on_and_off_equals_a_full_build() {
    let mut m = gable();
    let trusses = m.roofs[0].framing.take();
    let mut cache = SceneCache::new(&m).0;
    let mut webs = Vec::new();
    let mut same = |m: &ArchModel, what: &str| {
        cache.update(m);
        assert_eq!(cache.scene().digest(), Scene3d::build(m).digest(), "{what}");
        webs.push(cache.scene().meshes.iter().any(|x| x.material.starts_with("frame-web")));
    };
    same(&m, "rafters");
    m.roofs[0].framing = trusses.clone();
    same(&m, "on");
    m.rooms[0].ceiling_height = Some(2.2);
    same(&m, "a lower ceiling");
    m.walls[1].start.x += 0.5;
    m.walls[1].end.x += 0.5;
    m.walls[0].end.x += 0.5;
    m.walls[2].start.x += 0.5;
    same(&m, "a moved wall");
    m.roofs[0].framing = None;
    same(&m, "off");
    m.roofs[0].framing = trusses;
    same(&m, "on again");
    assert_eq!(webs, [false, true, true, true, false, true]);
}

fn made(m: &mut ArchModel, v: ArchView) -> ViewGeometry {
    m.views = vec![v];
    refresh(m, 1);
    let g = m.views[0].generated.as_deref().cloned().unwrap();
    assert_eq!(g.error, None);
    g
}

fn about_trusses(g: &ViewGeometry) -> Vec<&str> {
    g.labels.iter().filter(|l| l.text.contains("truss")).map(|l| l.text.as_str()).collect()
}

fn section(look: [f64; 2], cut: [[f64; 2]; 2]) -> ArchView {
    ArchView { kind: ViewKind::Section, look, cut: Some(cut), framing: true, name: "S".into(), ..Default::default() }
}

#[test]
fn a_section_names_the_truss_once() {
    let mut m = gable();
    let f = HouseFrame::make(&m, None);
    let t = *f.trusses().nth(5).unwrap();
    let cadcraft_arch::frame::Place::At(mid) = t.key.place else { panic!("a truss stands at a place") };
    let name = format!("fink truss, span {:.3} m", t.span);
    assert!((t.span - 7.2).abs() < 0.15, "{}", t.span);

    // Across the ridge, through a truss and just before it: its chords and webs, cut or seen.
    for x in [mid.x, mid.x - 0.1] {
        let g = made(&mut m, section([1.0, 0.0], [[x, 9.0], [x, -3.0]]));
        assert_eq!(about_trusses(&g), [name.as_str()], "at {x}");
        assert_eq!(g.labels.iter().filter(|l| l.text == NOTICE).count(), 1);
        // The two slanted webs of each half, each of two long sides.
        let steep = |l: &&cadcraft_doc::arch::ViewLine| {
            let (u, v) = ((l.a[0] - l.b[0]).abs(), (l.a[1] - l.b[1]).abs());
            l.a[1].min(l.b[1]) > t.foot - 0.01 && v > 0.3 && v > 0.8 * u && u > 0.1
        };
        assert!(g.lines.iter().filter(steep).count() >= 6 || g.rings.iter().any(|r| r.material.starts_with("frame-web")), "no webs at {x}");
        for l in g.labels.iter().filter(|l| l.text == NOTICE || l.text == name) {
            assert!(l.at[1] - l.height / 2.0 >= g.extent[1] - 1e-9 && l.at[1] + l.height / 2.0 < 0.0, "{l:?} in {:?}", g.extent);
        }
        let heights: BTreeSet<i64> = g.labels.iter().filter(|l| l.text == NOTICE || l.text == name).map(|l| (l.at[1] * 1e4) as i64).collect();
        assert_eq!(heights.len(), 2, "one under the other");
    }

    // Along the ridge: the chords of every truss are cut across.
    let g = made(&mut m, section([0.0, 1.0], [[-2.0, 2.0], [12.0, 2.0]]));
    assert_eq!(about_trusses(&g), [name.as_str()]);
    let cut = |part: &str| g.rings.iter().filter(|r| r.material.starts_with(part)).count();
    assert_eq!([cut("frame-top-chord"), cut("frame-bottom-chord")], [f.trusses().count(); 2]);

    // The frame of the wall under the eaves ends at the bottom chords, and says what stands on it; one under a gable
    // carries none.
    let wall =
        |id: u32, look: [f64; 2]| ArchView { wall: Some(ArchId(id)), look, framing: true, scale: 50.0, name: "W".into(), ..Default::default() };
    let [front, side] = [0, 1].map(|k: usize| m.walls[k].id.0);
    let g = made(&mut m, wall(front, [0.0, 1.0]));
    assert_eq!(about_trusses(&g), [name.as_str()]);
    let top = g.lines.iter().flat_map(|l| [l.a[1], l.b[1]]).fold(f64::MIN, f64::max);
    assert!((top - t.foot).abs() < 1e-3, "{top} and {}", t.foot);
    let g = made(&mut m, wall(side, [-1.0, 0.0]));
    assert!(about_trusses(&g).is_empty(), "{:?}", about_trusses(&g));

    // With rafters nothing speaks of trusses.
    m.roofs[0].framing = None;
    assert!(about_trusses(&made(&mut m, section([1.0, 0.0], [[mid.x, 9.0], [mid.x, -3.0]]))).is_empty());
}

#[test]
fn a_wall_frame_drawing_without_a_frame_says_why() {
    let mut m = ArchModel::default();
    m.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(4.0, 0.0), 0.2));
    let wall = m.walls[0].id;
    m.views = vec![ArchView { wall: Some(wall), framing: true, name: "W".into(), ..Default::default() }];
    refresh(&mut m, 1);
    let g = m.views[0].generated.as_deref().expect("generated geometry").clone();
    let error = g.error.expect("a reason");
    assert!(error.contains("the house has no frame"), "{error}");
}

#[test]
fn a_zero_length_wall_frame_drawing_does_not_crash() {
    let mut m = ArchModel::default();
    let mut wall = Wall::new(Vec2::new(0.0, 0.0), Vec2::new(4.0, 0.0), 0.2);
    wall.end = wall.start;
    m.push_wall(wall);
    let wall = m.walls[0].id;
    m.frame = Some(FrameSettings { enabled: true, ..Default::default() });
    m.views = vec![ArchView { wall: Some(wall), framing: true, name: "W".into(), ..Default::default() }];
    refresh(&mut m, 1);
    let g = m.views[0].generated.as_deref().expect("generated geometry").clone();
    if let Some(error) = g.error.as_deref() {
        assert!(error.contains("no studs"), "{error}");
    } else {
        assert!(g.extent.iter().all(|v| v.is_finite()), "{:?}", g.extent);
    }
}

#[test]
fn a_king_post_section_names_its_truss_once() {
    let mut m = house(7.0, RoofStyle::Gable, true, Some(TrussKind::KingPost));
    let f = HouseFrame::make(&m, None);
    let t = *f.trusses().next().expect("a truss");
    let cadcraft_arch::frame::Place::At(mid) = t.key.place else { panic!("a truss stands at a place") };
    let name = format!("king post truss, span {:.3} m", t.span);
    let g = made(&mut m, section([1.0, 0.0], [[mid.x, 9.0], [mid.x, -3.0]]));
    assert_eq!(about_trusses(&g), [name.as_str()]);
    assert_eq!(g.labels.iter().filter(|l| l.text == NOTICE).count(), 1);
}

#[test]
fn an_eave_wall_frame_drawing_carries_the_notice() {
    let mut m = gable();
    let wall = m.walls[0].id;
    let g = made(&mut m, ArchView { wall: Some(wall), framing: true, name: "W".into(), ..Default::default() });
    assert_eq!(g.labels.iter().filter(|l| l.text == NOTICE).count(), 1);
}
