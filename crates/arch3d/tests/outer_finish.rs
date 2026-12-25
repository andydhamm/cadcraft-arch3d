//! A wall's finish is on its outside, which the building says and not the way the wall was drawn. A paint is on the
//! side it was put on.
#![allow(clippy::unwrap_used, clippy::panic)]

use cadcraft_arch3d::{Mesh, Scene3d, SceneCache};
use cadcraft_doc::arch::curve::OvalArc;
use cadcraft_doc::arch::{Finish, MaterialRef, Paint, Parapet, RoofShape, RoofStyle, Side, Surface};
use cadcraft_doc::{ArchId, ArchModel, Level, Roof, Room, Wall};
use cadcraft_geom::Vec2;

/// A 10 x 8 m house with brick outside, wall `i` drawn backwards when bit `i` of `back` is set, with one room and a
/// partition.
fn house(back: u32) -> ArchModel {
    let mut m = ArchModel::default();
    m.levels.push(Level { index: 0, ceiling_height: 2.4, ..Default::default() });
    let c = [(0.0, 0.0), (10.0, 0.0), (10.0, 8.0), (0.0, 8.0)].map(|(x, y)| Vec2::new(x, y));
    for i in 0..4 {
        let (a, b) = (c[i], c[(i + 1) % 4]);
        let (a, b) = if back >> i & 1 == 1 { (b, a) } else { (a, b) };
        m.push_wall(Wall { height: 2.4, exterior: true, finish: Some(Finish::Brick), ..Wall::new(a, b, 0.2) });
    }
    m.push_wall(Wall { height: 2.4, exterior: false, ..Wall::new(Vec2::new(5.0, 0.0), Vec2::new(5.0, 8.0), 0.1) });
    let ring = [(0.1, 0.1), (4.95, 0.1), (4.95, 7.9), (0.1, 7.9)].map(|(x, y)| Vec2::new(x, y)).to_vec();
    m.push_room(Room { polygon: ring, ..Room::default() });
    m
}

/// Whether the faces of `x` all lie on the outer faces of the house.
fn outside(x: &Mesh) -> bool {
    !x.positions.is_empty() && x.positions.iter().all(|p| p[0] < -0.09 || p[0] > 10.09 || p[1] < -0.09 || p[1] > 8.09)
}

fn named<'a>(s: &'a Scene3d, name: &str) -> Vec<&'a Mesh> {
    s.meshes.iter().filter(|x| x.material == name).collect()
}

#[test]
fn the_finish_is_outside_whichever_way_the_walls_were_drawn() {
    for back in 0..16 {
        let m = house(back);
        let s = Scene3d::build(&m);
        let brick = named(&s, "wall-brick");
        assert_eq!(brick.len(), 4, "{back:04b}");
        for x in &brick {
            assert!(outside(x), "{back:04b}: the brick of {:?} is inside, {:?}", x.object, x.bounds());
        }
        for w in &m.walls[..4] {
            let on = |side| cadcraft_arch::paint::effective_material(&m, &Surface::WallSide { wall: w.id, side });
            let (outer, inner) = if back >> w.id.0 & 1 == 1 { (Side::Left, Side::Right) } else { (Side::Right, Side::Left) };
            assert_eq!((on(outer) == "finish:brick", on(inner) == "finish:brick"), (true, false), "{back:04b} {:?}", w.id);
        }
    }
}

/// A finish painted on a side stays on that side, and takes the place of the wall's own only outside.
#[test]
fn a_paint_stays_on_the_side_it_was_put_on() {
    for (back, side, out) in [(0, Side::Right, true), (0, Side::Left, false), (15, Side::Right, false), (15, Side::Left, true)] {
        let mut m = house(back);
        let key = Surface::WallSide { wall: ArchId(0), side }.key();
        m.paints.insert(key.clone(), Paint { material: Some(MaterialRef::Finish(Finish::Siding)), ..Default::default() });
        let s = Scene3d::build(&m);
        let painted = named(&s, &format!("paint:{key}"));
        assert_eq!(painted.len(), 1, "{back} {side:?}");
        assert_eq!(outside(painted[0]), out, "{back} {side:?}: {:?}", painted[0].bounds());
        assert_eq!(named(&s, "wall-brick").iter().filter(|x| x.object == ArchId(0)).count(), usize::from(!out), "{back} {side:?}");
    }
}

/// Without a closed outline there is no outside: the right side has the finish.
#[test]
fn a_wall_by_itself_has_its_finish_on_the_right() {
    let mut m = ArchModel::default();
    m.push_wall(Wall { finish: Some(Finish::Siding), exterior: true, ..Wall::new(Vec2::ZERO, Vec2::new(4.0, 0.0), 0.2) });
    let s = Scene3d::build(&m);
    assert!(named(&s, "wall-siding")[0].positions.iter().all(|p| p[1] < -0.09));
}

#[test]
fn a_curved_wall_and_a_parapet_wear_the_outside() {
    for back in [0, 15] {
        let mut m = house(back);
        let (a, b) = (m.walls[0].start, m.walls[0].end);
        m.walls[0].curve = OvalArc::through(a, Vec2::new(5.0, -1.5), b).unwrap().to_curve();
        let s = Scene3d::build(&m);
        let brick = s.meshes.iter().find(|x| x.material == "wall-brick" && x.object == ArchId(0)).unwrap();
        assert!((f64::from(brick.bounds().min[1]) + 1.6).abs() < 0.01, "{back}: {:?}", brick.bounds());

        let mut m = house(back);
        let paint = Paint { material: Some(MaterialRef::Finish(Finish::Siding)), ..Default::default() };
        let outer = if back == 0 { Side::Right } else { Side::Left };
        (0..4).for_each(|w| {
            m.paints.insert(Surface::WallSide { wall: ArchId(w), side: outer }.key(), paint.clone());
        });
        let shape = RoofShape { style: RoofStyle::Flat, parapet: Some(Parapet::default()), ..Default::default() };
        let roof = cadcraft_arch::roof::build_roof(&m, 0, &Roof { overhang: 0.0, shape, ..Roof::default() }).unwrap();
        m.push_roof(roof);
        assert_eq!(named(&Scene3d::build(&m), "wall-roof:finish:siding").len(), 4, "{back}");
    }
}

#[test]
fn the_cache_follows_the_outside() {
    let mut m = house(15);
    let (mut cache, _) = SceneCache::new(&m);
    for step in 0..3 {
        match step {
            0 => (m.walls[2].start, m.walls[2].end) = (m.walls[2].end, m.walls[2].start),
            // With a wall gone there is no outside any more.
            1 => drop(m.walls.remove(3)),
            _ => m.walls[0].finish = Some(Finish::Wood),
        }
        cache.update(&m);
        assert_eq!(cache.scene().digest(), Scene3d::build(&m).digest(), "step {step}");
    }
}

/// Two walls in line share one edge of the outline; the walls round a courtyard have the court outside.
#[test]
fn walls_in_line_and_round_a_courtyard_know_their_outside() {
    for back in [false, true] {
        let mut m = ArchModel::default();
        m.levels.push(Level { index: 0, ceiling_height: 2.4, ..Default::default() });
        let mut ring = |points: &[(f64, f64)], back: bool| {
            for i in 0..points.len() {
                let [a, b] = [points[i], points[(i + 1) % points.len()]].map(|(x, y)| Vec2::new(x, y));
                let (a, b) = if back { (b, a) } else { (a, b) };
                m.push_wall(Wall { height: 2.4, exterior: true, finish: Some(Finish::Brick), ..Wall::new(a, b, 0.2) });
            }
        };
        ring(&[(0.0, 0.0), (6.0, 0.0), (12.0, 0.0), (12.0, 12.0), (0.0, 12.0)], back);
        ring(&[(4.0, 4.0), (8.0, 4.0), (8.0, 8.0), (4.0, 8.0)], back);
        for [x0, y0, x1, y1] in [[0.1, 0.1, 11.9, 3.9], [0.1, 8.1, 11.9, 11.9], [0.1, 3.9, 3.9, 8.1], [8.1, 3.9, 11.9, 8.1]] {
            let polygon = [(x0, y0), (x1, y0), (x1, y1), (x0, y1)].map(|(x, y)| Vec2::new(x, y)).to_vec();
            m.push_room(Room { polygon, ..Room::default() });
        }
        let s = Scene3d::build(&m);
        let brick = named(&s, "wall-brick");
        assert_eq!(brick.len(), 9);
        for x in brick {
            let court = |p: &[f32; 3]| p[0] > 4.05 && p[0] < 7.95 && p[1] > 4.05 && p[1] < 7.95;
            let out = |p: &[f32; 3]| p[0] < -0.05 || p[0] > 12.05 || p[1] < -0.05 || p[1] > 12.05;
            let ok = if x.object.0 < 5 { x.positions.iter().all(out) } else { x.positions.iter().all(court) };
            assert!(ok, "back {back}: {:?} {:?}", x.object, x.bounds());
        }
    }
}
