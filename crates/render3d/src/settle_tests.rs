//! A scene that settles on the card beside the window ([`crate::settle`]): on the way a frame is the picture of the part
//! that is there, and at the end the picture a renderer that never left anything out gives, to the last pixel.

use std::sync::Arc;
use std::time::{Duration, Instant};

use cadcraft_arch3d::SceneCache;
use cadcraft_arch3d::arrivals::Order;
use cadcraft_doc::ArchModel;
use cadcraft_doc::arch::{ExposureSetting, Furnishing, ImageRgba, MaterialRef, Paint, Room, SymbolMesh, SymbolPart, Wall};
use cadcraft_geom::{Vec2, Vec3};

use crate::camera::{Camera, FullCamera};
use crate::frame_look::MeterView;
use crate::light::Light;
use crate::lit_frame::Lighting;
use crate::offscreen::{Offscreen, RenderOptions};
use crate::settle::{FrameShare, Settled};
use crate::types::{ArchId, Scene3d};

const SIZE: (u32, u32) = (96, 72);

fn camera() -> Camera {
    Camera::Full(FullCamera::new(Vec3::new(3.0, -9.0, 5.0), Vec3::new(3.0, 2.0, 0.8), 55.0))
}

fn lighting() -> Lighting {
    let mut l = Lighting { sun: Some(Light { dir: [0.4, -0.5, 0.77], ..Light::DEFAULT }), sun_shadow: true, ..Default::default() };
    l.look.exposure = ExposureSetting::Auto;
    l
}

/// A model with a picture of `colour` stripes: a box and a fin on it.
fn symbol(key: &str, colour: [u8; 3], high: f32) -> SymbolMesh {
    let ring = [[-0.5, -0.5], [0.5, -0.5], [0.5, 0.5], [-0.5, 0.5]].map(|p| Vec2::new(p[0], p[1]));
    let mut cube = crate::types::Mesh::new("", ArchId(0));
    cube.push_prism(&ring, 0.0, f64::from(high));
    let body = SymbolPart {
        normals: cube.normals.into(),
        uvs: cube.positions.iter().map(|p| [p[0] + p[1], p[2]]).collect(),
        positions: cube.positions.into(),
        indices: cube.indices.into(),
        base_color: [1.0; 4],
        texture: Some(0),
        roughness: 0.7,
        ..Default::default()
    };
    let fin = SymbolPart {
        positions: vec![[0.0, 0.0, high], [0.4, 0.0, high], [0.0, 0.0, high + 0.6]],
        normals: vec![[0.0, -1.0, 0.0]; 3],
        indices: vec![0, 1, 2],
        base_color: [0.8, 0.1, 0.1, 1.0],
        ..Default::default()
    };
    let stripes = (0..64u32).flat_map(|i| if i % 8 < 4 { [colour[0], colour[1], colour[2], 255] } else { [240, 240, 240, 255] }).collect();
    SymbolMesh::new(key.into(), vec![body, fin], vec![ImageRgba::new(8, 8, stripes)])
}

fn house() -> ArchModel {
    let mut m = ArchModel::default();
    let corners = [[0.0, 0.0], [6.0, 0.0], [6.0, 4.0], [0.0, 4.0]].map(|p| Vec2::new(p[0], p[1]));
    for (i, a) in corners.iter().enumerate() {
        m.push_wall(Wall { start: *a, end: corners[(i + 1) % 4], height: 1.0, ..Default::default() });
    }
    m.rooms.push(Room { id: ArchId(0), polygon: corners.to_vec(), ..Default::default() });
    m.symbols.insert("a".into(), symbol("a", [30, 90, 200], 1.0));
    m.symbols.insert("b".into(), symbol("b", [30, 160, 60], 1.6));
    for i in 0..8u32 {
        let at = [f64::from(i % 4) * 1.5 + 0.7, f64::from(i / 4) * 2.5 - 1.0];
        place(&mut m, if i % 3 == 0 { "b" } else { "a" }, at, f64::from(i) * 20.0);
    }
    m
}

fn place(m: &mut ArchModel, symbol: &str, at: [f64; 2], rotation: f64) {
    m.push_furnishing(Furnishing { symbol: symbol.into(), at, rotation, size: [0.8, 0.8, 1.2], ..Default::default() });
}

fn renderer() -> Option<Offscreen> {
    let (device, queue) = crate::gputest::shared_device()?;
    let mut off = Offscreen::with_device(device, queue, SIZE);
    off.worth_sharing = 1;
    Some(off)
}

fn picture(off: &mut Offscreen, scene: &Scene3d, key: u64) -> Vec<u8> {
    let (camera, lighting) = (camera(), lighting());
    let eye = camera.eye();
    let frame = off.lit_frame(scene, key, [eye.x, eye.y, eye.z], &lighting, true);
    off.render_with(scene, key, &camera, &Light::DEFAULT, &RenderOptions { lit: frame.as_ref(), ground: true, ..Default::default() });
    off.read_rgba().unwrap()
}

/// The picture of `scene` by a renderer that never saw anything else.
fn fresh(scene: &Scene3d) -> Vec<u8> {
    picture(&mut renderer().unwrap(), scene, 1)
}

fn settle(off: &mut Offscreen, scene: &Arc<Scene3d>, key: u64) -> Settled {
    off.settle(scene, (key, key), true, &lighting(), MeterView::of(&camera(), SIZE, &lighting()))
}

/// Frames until the scene is whole.
fn wait(off: &mut Offscreen, scene: &Arc<Scene3d>, key: u64) -> Settled {
    let start = Instant::now();
    loop {
        let s = settle(off, scene, key);
        if s.whole {
            return s;
        }
        assert!(start.elapsed() < Duration::from_secs(60), "it never settles");
        std::thread::sleep(Duration::from_millis(2));
    }
}

fn beside(threads: bool) -> Option<Offscreen> {
    let mut off = renderer()?;
    off.work_beside(Arc::new(|| {}), threads, FrameShare::none());
    Some(off)
}

#[test]
fn the_house_is_drawn_first_and_the_whole_scene_as_ever() {
    let scene = Arc::new(Scene3d::build(&house()));
    for threads in [false, true] {
        let Some(mut off) = beside(threads) else { return };
        let first = settle(&mut off, &scene, 7);
        assert!(!first.whole && first.key != 7);
        assert_eq!(first.lacks, 8);
        assert!(first.scene.meshes.iter().all(|m| m.copy_of.is_none()) && !first.scene.meshes.is_empty());
        assert!(!crate::offscreen::pixels_are_uniform(&picture(&mut off, &first.scene, first.key)));
        let last = wait(&mut off, &scene, 7);
        assert!(Arc::ptr_eq(&last.scene, &scene) && (last.key, last.lacks) == (7, 0));
        assert_eq!(picture(&mut off, &last.scene, last.key), fresh(&scene), "threads {threads}");
        assert!(off.problem().is_none());
    }
}

/// New pictures give the old ones other places. Until the scene is put together again, what is drawn keeps its own.
#[test]
fn pictures_that_arrive_between_two_steps_change_nothing_yet() {
    let mut m = house();
    m.furnishings.retain(|f| f.symbol == "a");
    let (mut cache, _) = SceneCache::new(&m);
    let before = Arc::new(cache.scene().clone());
    m.symbols.insert("A".into(), symbol("A", [200, 40, 20], 1.3));
    for i in 0..4 {
        place(&mut m, "A", [f64::from(i) * 1.4 + 0.5, 3.0], 10.0);
    }
    cache.update(&m);
    let scene = Arc::new(cache.scene().clone());
    let Some(mut off) = renderer() else { return };
    off.work_beside(Arc::new(|| {}), false, FrameShare { pause: 1000.0, ..FrameShare::none() });
    wait(&mut off, &before, 1);
    let first = settle(&mut off, &scene, 2);
    assert_eq!((first.whole, first.lacks), (false, 4));
    let want = picture(&mut off, &first.scene, first.key);
    let (mut frames, mut shown) = (0, settle(&mut off, &scene, 2));
    while !shown.whole {
        if shown.key == first.key {
            assert!(picture(&mut off, &shown.scene, shown.key) == want, "frame {frames}");
        }
        frames += 1;
        assert!(frames < 1000);
        shown = settle(&mut off, &scene, 2);
    }
    assert!(frames > 1, "the pictures and the geometry come in one frame each");
    assert!(picture(&mut off, &shown.scene, 2) == fresh(&scene));
}

/// Moving one model sends only that one, and painting one sends nothing.
#[test]
fn an_edit_sends_what_changed() {
    let Some(mut off) = renderer() else { return };
    off.worth_sharing = usize::MAX;
    off.work_beside(Arc::new(|| {}), true, FrameShare::default());
    let mut m = house();
    let (mut cache, _) = SceneCache::new(&m);
    assert!(settle(&mut off, &Arc::new(cache.scene().clone()), 1).whole, "so little is there at once");
    let all = off.stock.size();
    m.furnishings[0].at[0] += 0.3;
    cache.update(&m);
    assert!(settle(&mut off, &Arc::new(cache.scene().clone()), 2).whole);
    let moved = off.stock.size();
    assert_eq!(moved.0, all.0 + 1, "one more slab");
    assert!((moved.1 - all.1) * 10 < all.1, "a small one: {moved:?} after {all:?}");
    m.paints.insert("furnishing/f1/1".into(), Paint { material: Some(MaterialRef::Colour([9, 9, 200])), ..Default::default() });
    cache.update(&m);
    assert!(settle(&mut off, &Arc::new(cache.scene().clone()), 3).whole);
    assert!(off.stock.size().1 < moved.1 + 2000, "nothing but the ground under it");
    let want = {
        let mut other = renderer().unwrap();
        other.worth_sharing = usize::MAX;
        picture(&mut other, cache.scene(), 1)
    };
    assert_eq!(picture(&mut off, cache.scene(), 3), want);
}

#[test]
fn a_forgotten_scene_leaves_nothing_behind() {
    let Some(mut off) = beside(true) else { return };
    let scene = Arc::new(Scene3d::build(&house()));
    settle(&mut off, &scene, 1);
    off.forget_scene();
    assert_eq!(off.stock.size(), (0, 0));
    let mut m = house();
    m.furnishings.truncate(2);
    let other = Arc::new(Scene3d::build(&m));
    let last = wait(&mut off, &other, 2);
    assert_eq!(picture(&mut off, &last.scene, last.key), fresh(&other));
}

/// A card that has no memory for a scene says so, as it does without this.
#[test]
fn a_scene_that_is_too_big_is_refused_in_words() {
    let Some(mut off) = beside(true) else { return };
    let mut m = crate::types::Mesh::new("terrain", ArchId(1));
    m.positions = vec![[0.0; 3]; 9_000_000].into();
    m.indices = vec![0, 1, 2].into();
    let scene = Arc::new(Scene3d { meshes: vec![m], ..Default::default() });
    let s = settle(&mut off, &scene, 1);
    assert!(s.whole);
    off.render(&s.scene, s.key, &camera(), &Light::DEFAULT);
    assert!(off.problem().is_some_and(|why| why.starts_with("the scene is too big")));
}

struct Dice(u64);

impl Dice {
    fn roll(&mut self, sides: usize) -> usize {
        self.0 = self.0.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 33) as usize % sides
    }
}

fn edit(m: &mut ArchModel, dice: &mut Dice) {
    let n = m.furnishings.len();
    match dice.roll(6) {
        0 if n > 0 => m.furnishings[dice.roll(n)].at[0] += 0.4,
        1 if n > 1 => drop(m.furnishings.remove(dice.roll(n))),
        2 => m.walls[dice.roll(4)].height += 0.2,
        3 if n > 0 => {
            let id = m.furnishings[dice.roll(n)].id;
            let paint = Paint { material: Some(MaterialRef::Colour([200, dice.roll(255) as u8, 30])), ..Default::default() };
            m.paints.insert(format!("furnishing/f{}/1", id.0), paint);
        }
        4 => {
            let key = format!("s{}", dice.roll(1000));
            m.symbols.insert(key.clone(), symbol(&key, [dice.roll(255) as u8, 60, 60], 1.0));
            place(m, &key, [dice.roll(6) as f64, 1.0], 0.0);
        }
        _ => place(m, ["a", "b"][dice.roll(2)], [dice.roll(6) as f64, dice.roll(4) as f64], 15.0),
    }
}

/// Edits and undone edits while the models are made, and while what is made goes onto the card. Every frame is the picture
/// of what it says it shows, all of that is in the house as it is at that moment, and the last frame is that of a fresh
/// renderer with a fresh build.
#[test]
fn edits_while_a_scene_settles_never_show_anything_old() {
    for seed in 0..14u64 {
        let mut dice = Dice(seed * 6151 + 3);
        let Some(mut off) = beside(seed % 2 == 0) else { return };
        let mut past = vec![Arc::new(house())];
        let mut m = past[0].clone();
        let (mut cache, _) = SceneCache::new_in_steps(m.clone(), 0);
        let (mut orders, mut key): (Vec<Order>, u64) = (Vec::new(), 1);
        let mut scene = Arc::new(cache.scene().clone());
        for step in 0..12 {
            match dice.roll(4) {
                0 => orders.extend(cache.orders()),
                1 if !orders.is_empty() => drop(cache.take_in([orders.remove(dice.roll(orders.len())).make()])),
                2 if past.len() > 1 => {
                    m = past[dice.roll(past.len())].clone();
                    cache.update_in_steps(m.clone(), 0);
                }
                _ => {
                    let mut next = (*m).clone();
                    edit(&mut next, &mut dice);
                    m = Arc::new(next);
                    past.push(m.clone());
                    cache.update_in_steps(m.clone(), dice.roll(2) * 1000);
                }
            }
            key += 1;
            scene = Arc::new(cache.scene().clone());
            for _ in 0..dice.roll(3) + 1 {
                let s = settle(&mut off, &scene, key);
                let what = format!("seed {seed}, step {step}");
                let mut full = scene.meshes.iter();
                assert!(s.scene.meshes.iter().all(|a| full.any(|b| a == b)), "{what}: it shows what is not in the house");
                assert_eq!(s.whole, s.scene.meshes.len() == scene.meshes.len() && s.key == key, "{what}");
                let drawn = picture(&mut off, &s.scene, s.key);
                if s.whole {
                    assert_eq!(drawn, fresh(&s.scene), "{what}");
                }
            }
        }
        cache.take_in(orders.into_iter().map(|o| o.make()));
        let left: Vec<_> = cache.orders().into_iter().map(|o| o.make()).collect();
        cache.take_in(left);
        scene = if cache.missing().0 == 0 { Arc::new(cache.scene().clone()) } else { scene };
        let last = wait(&mut off, &scene, key + 1);
        assert_eq!(picture(&mut off, &last.scene, last.key), fresh(&Scene3d::build(&m)), "seed {seed}, at the end");
    }
}
