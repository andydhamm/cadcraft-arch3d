//! Dormers and skylights in 3D: closed solids that meet the main roof, a hole a vaulted room sees through,
//! and a scene cache that keeps up with every edit.
#![allow(clippy::unwrap_used, clippy::panic)]

use cadcraft_arch3d::{Mesh, ObjectKind, Scene3d, SceneCache, object_key};
use cadcraft_doc::arch::{Dormer, DormerKind, Finish, RoofShape, RoofStyle};
use cadcraft_doc::{ArchId, ArchModel, Level, Roof, Room, Wall};
use cadcraft_geom::{Vec2, Vec3};

/// A 12 x 8 m house under a 12/12 gable roof (underside `2.5 + y` on the south slope) with one room.
fn house() -> ArchModel {
    let mut m = ArchModel::default();
    m.levels.push(Level { index: 0, ceiling_height: 2.4, ..Default::default() });
    let c = [(0.0, 0.0), (12.0, 0.0), (12.0, 8.0), (0.0, 8.0)].map(|(x, y)| Vec2::new(x, y));
    for i in 0..4 {
        m.push_wall(Wall { height: 2.4, exterior: true, ..Wall::new(c[i], c[(i + 1) % 4], 0.2) });
    }
    let inner = [(0.1, 0.1), (11.9, 0.1), (11.9, 7.9), (0.1, 7.9)].map(|(x, y)| Vec2::new(x, y)).to_vec();
    m.push_room(Room { polygon: inner, ..Room::default() });
    let shape = RoofShape { style: RoofStyle::Gable, ..Default::default() };
    let seed = Roof { pitch_rise: 12.0, overhang: 0.3, thickness: 0.25, shape, ..Roof::default() };
    let roof = cadcraft_arch::roof::build_roof(&m, 0, &seed).unwrap();
    m.push_roof(roof);
    m
}

fn dormer(kind: DormerKind) -> Dormer {
    let base = Dormer { at: Vec2::new(6.0, 1.0), ..Dormer::of(kind) };
    match kind {
        DormerKind::Gable | DormerKind::Hip | DormerKind::Arched => {
            Dormer { width: 2.0, wall_height: 0.8, pitch: 6.0, rise: 0.5, window_height: 0.6, ..base }
        }
        DormerKind::Shed => Dormer { width: 2.0, wall_height: 1.0, pitch: 3.0, window_height: 0.7, ..base },
        _ => base,
    }
}

fn with(kind: DormerKind) -> ArchModel {
    let mut m = house();
    m.push_dormer(dormer(kind));
    assert_eq!(cadcraft_arch::dormer::standing_in(&m).len(), 1, "{kind:?}");
    m
}

fn of(s: &Scene3d) -> Vec<&Mesh> {
    s.meshes.iter().filter(|x| object_key(x).kind == ObjectKind::Dormer).collect()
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

fn part(s: &Scene3d, x: f64, y: f64, z: f64) -> Option<String> {
    s.probe(Vec3::new(x, y, z)).map(|h| h.part.to_string())
}

#[test]
fn every_kind_is_closed_solids_turned_outwards() {
    for kind in DormerKind::ALL {
        let scene = Scene3d::build(&with(kind));
        let parts = of(&scene);
        assert!(parts.len() >= 2, "{kind:?}");
        for x in parts {
            assert!(x.is_manifold(), "{kind:?}: {} is open", x.material);
            assert!(volume(x) > 0.0, "{kind:?}: {} is inside out", x.material);
            assert_eq!(x.object, ArchId(0));
        }
        for x in scene.meshes.iter().filter(|x| x.material == "roof") {
            assert!(x.is_manifold() && volume(x) > 0.0, "{kind:?}: the main roof is open");
        }
    }
}

/// The slabs of the two roofs make one roof: as much as the main slab without the clear opening, plus the
/// dormer's own roof where it stands free, with nothing counted twice.
#[test]
fn the_main_roof_loses_exactly_the_hole() {
    let lift = 0.25 * 2f64.sqrt();
    let main = |s: &Scene3d| s.meshes.iter().filter(|x| x.material == "roof").map(volume).sum::<f64>();
    let whole = main(&Scene3d::build(&house()));
    let area = |r: &[Vec2]| cadcraft_arch::poly::ring_area(r).abs();
    for kind in DormerKind::ALL {
        let m = with(kind);
        let b = &cadcraft_arch::dormer::standing_in(&m)[0];
        let scene = Scene3d::build(&m);
        // Each remnant under an eave is a wedge: its volume is its area times its mean height.
        let rest: f64 = b
            .rest
            .iter()
            .map(|r| {
                let n = r.ring.len();
                let tri = |i: usize| {
                    let t = [r.ring[0], r.ring[i], r.ring[i + 1]];
                    area(&t) * t.iter().map(|p| r.top.at(*p) - r.under.at(*p)).sum::<f64>() / 3.0
                };
                (1..n - 1).map(tri).sum::<f64>()
            })
            .sum();
        let want = whole - area(&b.hole) * lift + rest;
        assert!((main(&scene) - want).abs() < 1e-3, "{kind:?}: {} not {want}", main(&scene));
    }
}

#[test]
fn walls_window_and_roof_stand_where_they_should() {
    let scene = Scene3d::build(&with(DormerKind::Gable));
    let lift = 0.25 * 2f64.sqrt();
    let eave = 3.5 + lift + 0.8;
    // The front wall beside the window, the glass in it, a side wall, the roof over the ridge, and the air
    // inside.
    assert_eq!(part(&scene, 6.8, 1.07, eave - 0.3).as_deref(), Some("dormer"));
    assert_eq!(part(&scene, 6.92, 1.5, eave - 0.1).as_deref(), Some("dormer"));
    assert_eq!(part(&scene, 6.001, 1.5, eave + 0.5 + 0.1).as_deref(), Some("dormer"));
    assert_eq!(part(&scene, 6.0, 1.5, eave - 0.1), None);
    let glass = scene.meshes.iter().find(|x| x.material == "window-glass-dormer").unwrap().bounds();
    assert!(glass.min[1] > 1.0 && glass.max[1] < 1.15 && glass.max[2] < eave);
}

#[test]
fn a_vaulted_room_sees_the_opening() {
    for kind in [DormerKind::Gable, DormerKind::Eyebrow, DormerKind::Skylight] {
        let mut m = with(kind);
        m.rooms[0].flat_ceiling = false;
        let scene = Scene3d::build(&m);
        let ceilings: Vec<&Mesh> = scene.meshes.iter().filter(|x| x.material == "ceiling").collect();
        // Straight above the clear opening the ceiling is the dormer's roof, or nothing under a skylight.
        let over = |x: f64, y: f64| {
            let hit = |c: &&Mesh| {
                let p = |i: u32| c.positions[i as usize].map(f64::from);
                c.indices
                    .chunks(3)
                    .filter_map(|t| {
                        let (a, b, d) = (p(t[0]), p(t[1]), p(t[2]));
                        let det = (b[1] - d[1]) * (a[0] - d[0]) + (d[0] - b[0]) * (a[1] - d[1]);
                        let u = ((b[1] - d[1]) * (x - d[0]) + (d[0] - b[0]) * (y - d[1])) / det;
                        let v = ((d[1] - a[1]) * (x - d[0]) + (a[0] - d[0]) * (y - d[1])) / det;
                        (det.abs() > 1e-12 && u >= 0.0 && v >= 0.0 && u + v <= 1.0).then(|| u * a[2] + v * b[2] + (1.0 - u - v) * d[2])
                    })
                    .fold(f64::INFINITY, f64::min)
            };
            ceilings.iter().map(hit).fold(f64::INFINITY, f64::min)
        };
        let main = 2.5 + 1.3;
        let above = over(6.013, 1.3);
        if kind == DormerKind::Skylight {
            assert!(above.is_infinite(), "a ceiling under the skylight at {above}");
        } else {
            assert!(above.is_finite() && above > main + 0.2, "{kind:?}: {above}");
        }
        let beside = over(3.013, 1.3);
        assert!((beside - main).abs() < 0.05, "{kind:?}: {beside}");
    }
}

#[test]
fn a_dormer_wears_the_roof_and_the_wall_of_its_house() {
    let mut m = with(DormerKind::Shed);
    m.walls[0].finish = Some(Finish::Siding);
    m.roofs[0].covering = Some(Finish::Shingles);
    let scene = Scene3d::build(&m);
    for (name, finish) in [("wall-dormer:finish:siding", "finish:siding"), ("roof-dormer:finish:shingles", "finish:shingles")] {
        let def = scene.materials.get(name).unwrap_or_else(|| panic!("{name}: {:?}", scene.materials.keys()));
        assert_eq!(def.texture.as_deref(), Some(finish));
        assert!(scene.textures.contains_key(finish));
        assert!(scene.meshes.iter().any(|x| x.material == name));
    }
}

#[test]
fn the_cache_equals_a_full_build_through_every_edit() {
    let mut m = house();
    let (mut cache, _) = SceneCache::new(&m);
    let mut check = |m: &ArchModel, what: &str| {
        cache.update(m);
        let full = Scene3d::build(m);
        let names = |s: &Scene3d| s.meshes.iter().map(|x| (x.material.clone(), x.object)).collect::<Vec<_>>();
        assert_eq!(names(cache.scene()), names(&full), "{what}");
        assert_eq!(cache.scene().digest(), full.digest(), "{what}");
    };
    for kind in DormerKind::ALL {
        m.dormers.clear();
        m.push_dormer(dormer(kind));
        check(&m, "add");
        m.rooms[0].flat_ceiling = !m.rooms[0].flat_ceiling;
        check(&m, "vault");
        m.dormers[0].at.x += 1.0;
        check(&m, "move");
        m.dormers[0].width += 0.1;
        check(&m, "widen");
        m.walls[0].finish = if m.walls[0].finish.is_none() { Some(Finish::Siding) } else { None };
        check(&m, "paint the wall below");
    }
    m.roofs[0].planes[0].slope = 0.9;
    check(&m, "another pitch");
    m.dormers.clear();
    check(&m, "delete");
}

/// The front of the house shows the dormer's ridge end, front wall and window; a cut through it shows its
/// roof slab over the opening.
#[test]
fn elevations_and_sections_show_a_dormer() {
    use cadcraft_arch3d::hlr::{OrthoView, visible_lines};
    use cadcraft_arch3d::section::{Plane, section_view};
    use cadcraft_doc::arch::ArchKind;
    let m = with(DormerKind::Gable);
    let scene = Scene3d::build(&m);
    let lift = 0.25 * 2f64.sqrt();
    // The dormer's own slab is the same thickness, measured square to its slope.
    let dormer_lift = 0.25 * (1.0 + 0.25f64).sqrt();
    let (eave, ridge) = (3.5 + lift + 0.8, 3.5 + lift + 0.8 + 0.5);
    let front = visible_lines(&scene, &OrthoView::elevation([0.0, 1.0]).unwrap());
    let own: Vec<_> = front.iter().filter(|l| l.kind == ArchKind::Dormer).collect();
    let points = || own.iter().flat_map(|l| [l.a, l.b]);
    let top = points().map(|p| p[1]).fold(f64::MIN, f64::max);
    assert!((top - (ridge + dormer_lift)).abs() < 2e-3, "{top} for the ridge at {ridge}");
    assert!(points().all(|p| (4.0..8.0).contains(&p[0]) && p[1] > 3.4), "it stays over its place on the roof");
    // The glass sits in the front wall, under the eave.
    assert!(points().any(|p| (p[0] - 6.0).abs() < 1.0 && p[1] < eave - 0.05), "the window shows");

    // Looking east at the cut x = 6, down the middle of the window.
    let cut = section_view(&scene, &Plane::new([6.01, 0.0, 0.0], [1.0, 0.0, 0.0]).unwrap(), [0.0, 0.0, 1.0]).unwrap().cut;
    let slab = cut.rings.iter().filter(|r| r.kind == ArchKind::Dormer && r.material == "roof-dormer").collect::<Vec<_>>();
    assert_eq!(slab.len(), 1, "one roof over the opening");
    let main: f64 = cut.rings.iter().filter(|r| r.material == "roof").map(|r| r.signed_area()).sum();
    let whole = section_view(&Scene3d::build(&house()), &Plane::new([6.01, 0.0, 0.0], [1.0, 0.0, 0.0]).unwrap(), [0.0, 0.0, 1.0]).unwrap().cut;
    let before: f64 = whole.rings.iter().filter(|r| r.material == "roof").map(|r| r.signed_area()).sum();
    assert!(main < before - 0.3, "the main roof is open under it: {main} of {before}");
}

/// A dormer on a flat deck: its walls are one closed shell round the dormer.
/// No two triangles lie in one plane facing each other (the cheek's face
/// inside the end wall is left out), and every edge is shared by two triangles.
#[test]
fn a_flat_dormer_wall_is_one_closed_shell() {
    let mut m = ArchModel::default();
    m.levels.push(Level { index: 0, ceiling_height: 2.7, ..Default::default() });
    let c = [(0.0, 0.0), (10.0, 0.0), (10.0, 8.0), (0.0, 8.0)].map(|(x, y)| Vec2::new(x, y));
    for i in 0..4 {
        m.push_wall(Wall { height: 2.7, exterior: true, ..Wall::new(c[i], c[(i + 1) % 4], 0.2) });
    }
    let seed = Roof {
        pitch_rise: 6.0,
        pitch_run: 12.0,
        overhang: 0.5,
        thickness: 0.2,
        shape: RoofShape { style: RoofStyle::Flat, ..Default::default() },
        ..Default::default()
    };
    m.push_roof(cadcraft_arch::roof::build_roof(&m, 0, &seed).unwrap());
    for kind in [DormerKind::Gable, DormerKind::Hip, DormerKind::Shed] {
        let mut m = m.clone();
        m.push_dormer(Dormer {
            at: Vec2::new(5.0, 2.0),
            width: 1.6,
            wall_height: 1.2,
            pitch: if kind == DormerKind::Shed { 2.0 } else { 6.0 },
            window_width: 0.9,
            window_height: 0.48,
            ..Dormer::of(kind)
        });
        assert_eq!(cadcraft_arch::dormer::standing_in(&m).len(), 1, "{kind:?}");
        let scene = Scene3d::build(&m);
        let wall: Vec<&Mesh> = scene.meshes.iter().filter(|x| x.material.starts_with("wall-dormer")).collect();
        assert_eq!(wall.len(), 1, "{kind:?}: the walls are one mesh: {:?}", wall.iter().map(|x| x.material.clone()).collect::<Vec<_>>());
        let mesh = wall[0];
        assert!(mesh.is_manifold(), "{kind:?}: the wall shell is not closed");
        let vol: f64 = {
            let o = mesh.positions[0].map(f64::from);
            let p = |i: u32| {
                let q = mesh.positions[i as usize].map(f64::from);
                [q[0] - o[0], q[1] - o[1], q[2] - o[2]]
            };
            mesh.indices
                .chunks(3)
                .map(|t| {
                    let (a, b, c) = (p(t[0]), p(t[1]), p(t[2]));
                    a[0] * (b[1] * c[2] - b[2] * c[1]) + a[1] * (b[2] * c[0] - b[0] * c[2]) + a[2] * (b[0] * c[1] - b[1] * c[0])
                })
                .sum::<f64>()
                / 6.0
        };
        assert!(vol > 0.0, "{kind:?}: the shell is inside out");
        // No two triangles in one plane, facing each other.
        let tris: Vec<([f64; 3], [f64; 3])> = mesh
            .indices
            .chunks(3)
            .map(|t| {
                let p = |i: u32| mesh.positions[i as usize].map(f64::from);
                let (a, b, c) = (p(t[0]), p(t[1]), p(t[2]));
                let (u, v) = ([b[0] - a[0], b[1] - a[1], b[2] - a[2]], [c[0] - a[0], c[1] - a[1], c[2] - a[2]]);
                let n = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
                let len = n.iter().map(|x| x * x).sum::<f64>().sqrt();
                (if len > 0.0 { n.map(|x| x / len) } else { [0.0, 0.0, 0.0] }, a)
            })
            .collect();
        for i in 0..tris.len() {
            for (j, (n, a)) in tris.iter().enumerate().skip(i + 1) {
                let (ni, ai) = tris[i];
                if ni.iter().zip(n).map(|(x, y)| x * y).sum::<f64>() < -0.999
                    && (ni[0] * ai[0] + ni[1] * ai[1] + ni[2] * ai[2] - (ni[0] * a[0] + ni[1] * a[1] + ni[2] * a[2])).abs() < 1e-4
                {
                    panic!("{kind:?}: two faces in one plane facing each other, triangles {i} and {j}");
                }
            }
        }
    }
}

/// Siding on the wall below and shingles on the main roof are drawn on the dormer and on a parapet too.
#[test]
fn elevations_draw_the_covering_of_a_dormer_and_a_parapet() {
    use cadcraft_arch3d::views::generate;
    use cadcraft_doc::arch::{ArchKind, ArchView, Parapet, ViewKind};
    let south = ArchView { kind: ViewKind::Elevation, look: [0.0, 1.0], layer: "A-ELEV".into(), ..Default::default() };
    let drawn = |m: &ArchModel, kind: ArchKind| {
        let v = generate(m, &Scene3d::build(m), &south, 1);
        assert!(v.error.is_none());
        v.patterns.iter().filter(|p| p.kind == kind).count()
    };
    let mut m = with(DormerKind::Gable);
    assert_eq!(drawn(&m, ArchKind::Dormer), 0);
    m.walls[0].finish = Some(Finish::Siding);
    assert!(drawn(&m, ArchKind::Dormer) > 4);

    let mut flat = house();
    let shape = RoofShape { style: RoofStyle::Flat, parapet: Some(Parapet { height: 0.6, cap: 0.0 }), ..Default::default() };
    let seed = Roof { shape, ..Roof::default() };
    flat.roofs[0] = cadcraft_arch::roof::build_roof(&flat, 0, &seed).unwrap();
    assert_eq!(drawn(&flat, ArchKind::Roof), 0);
    flat.walls[0].finish = Some(Finish::Siding);
    assert!(drawn(&flat, ArchKind::Roof) > 2);
}

/// A 10 x 8 m house 2.7 high under a roof of `style` with one dormer of `kind` at `at`.
fn bent(style: RoofStyle, rise: f64, kind: DormerKind, at: Vec2, pitch: f64, wall_height: f64, window_width: f64) -> ArchModel {
    let mut m = ArchModel::default();
    m.levels.push(Level { index: 0, ceiling_height: 2.7, ..Default::default() });
    let c = [(0.0, 0.0), (10.0, 0.0), (10.0, 8.0), (0.0, 8.0)].map(|(x, y)| Vec2::new(x, y));
    for i in 0..4 {
        m.push_wall(Wall { height: 2.7, exterior: true, ..Wall::new(c[i], c[(i + 1) % 4], 0.2) });
    }
    let seed = Roof { pitch_rise: rise, overhang: 0.5, thickness: 0.2, shape: RoofShape { style, ..Default::default() }, ..Roof::default() };
    m.push_roof(cadcraft_arch::roof::build_roof(&m, 0, &seed).unwrap());
    let mut d = Dormer { at, width: 2.0, wall_height, pitch, window_width, window_height: 0.48, rise: 0.5, ..Dormer::of(kind) };
    if kind == DormerKind::Eyebrow {
        // An eyebrow has no side walls: its wave rises from the main roof, wide.
        // On a mansard the main roof is lower, so its window is shorter.
        d.width = 3.6;
        d.wall_height = 0.0;
        d.window_width = 0.8;
        d.window_height = if style == RoofStyle::Mansard { 0.15 } else { 0.3 };
        d.rise = 0.9;
    }
    m.push_dormer(d);
    assert_eq!(cadcraft_arch::dormer::standing_in(&m).len(), 1, "{style:?} {kind:?}");
    m
}

#[test]
fn no_ray_passes_along_a_valley_of_a_bent_roof() {
    // A hip's front slope must come back to the main roof before its peak, so on these
    // steep mains it takes a flatter pitch and stands on the upper slope.
    for (style, rise, kind, at, pitch, wall_height, window_width) in [
        (RoofStyle::Gambrel, 20.0, DormerKind::Gable, Vec2::new(5.0, 0.6), 6.0, 0.6, 0.9),
        (RoofStyle::Gambrel, 20.0, DormerKind::Shed, Vec2::new(5.0, 0.6), 6.0, 0.6, 0.9),
        (RoofStyle::Gambrel, 20.0, DormerKind::Arched, Vec2::new(5.0, 0.6), 6.0, 0.6, 0.9),
        (RoofStyle::Gambrel, 20.0, DormerKind::Eyebrow, Vec2::new(5.0, 0.6), 6.0, 0.6, 0.9),
        (RoofStyle::Gambrel, 20.0, DormerKind::Hip, Vec2::new(5.0, 2.0), 1.5, 0.6, 0.0),
        (RoofStyle::Mansard, 30.0, DormerKind::Gable, Vec2::new(5.0, 0.3), 6.0, 0.6, 0.9),
        (RoofStyle::Mansard, 30.0, DormerKind::Shed, Vec2::new(5.0, 0.3), 2.0, 0.6, 0.9),
        (RoofStyle::Mansard, 30.0, DormerKind::Arched, Vec2::new(5.0, 0.3), 6.0, 0.6, 0.9),
        (RoofStyle::Mansard, 30.0, DormerKind::Eyebrow, Vec2::new(5.0, 0.3), 6.0, 0.6, 0.9),
        (RoofStyle::Mansard, 30.0, DormerKind::Hip, Vec2::new(5.0, 1.5), 0.5, 0.24, 0.0),
    ] {
        {
            let m = bent(style, rise, kind, at, pitch, wall_height, window_width);
            let built = cadcraft_arch::dormer::standing_in(&m).remove(0);
            let scene = Scene3d::build(&m);
            let valleys: Vec<_> = built.lines().into_iter().filter(|e| e.kind == cadcraft_doc::arch::RoofEdgeKind::Valley).collect();
            assert!(!valleys.is_empty(), "{style:?} {kind:?}: no valley lines");
            for e in &valleys {
                for k in 0..100 {
                    let t = 0.05 + 0.9 * (f64::from(k) + 0.5) / 100.0;
                    // 5 cm perpendicular to the valley, toward the dormer front (the
                    // lower y), off the valley's and the eave's own edges, still in the
                    // slab band.
                    let (dx, dy) = (e.b.x - e.a.x, e.b.y - e.a.y);
                    let len = dx.hypot(dy);
                    let (mut nx, mut ny) = (dy / len, -dx / len);
                    if ny > 0.0 {
                        (nx, ny) = (-nx, -ny);
                    }
                    let p = Vec3::new(e.a.x + dx * t + 0.05 * nx, e.a.y + dy * t + 0.05 * ny, e.za + (e.zb - e.za) * t + 0.1);
                    assert!(
                        scene.meshes.iter().any(|mesh| cadcraft_arch3d::probe::probe_mesh(mesh, p)),
                        "{style:?} {kind:?}: a ray passes at {p:?} along valley {e:?}"
                    );
                }
            }
        }
    }
}
