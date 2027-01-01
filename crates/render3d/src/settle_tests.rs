//! A scene that settles on the card beside the window ([`crate::settle`]): on the way a frame is the picture of the part
//! that is there, and at the end the picture a renderer that never left anything out gives, to the last pixel.

use std::sync::Arc;
use std::time::{Duration, Instant};

use cadcraft_arch3d::SceneCache;
use cadcraft_arch3d::arrivals::Order;
use cadcraft_doc::ArchModel;
use cadcraft_doc::arch::{ExposureSetting, Furnishing, ImageRgba, MaterialRef, Opening, OpeningKind, Paint, Room, SymbolMesh, SymbolPart, Wall};
use cadcraft_geom::{Vec2, Vec3};

use crate::camera::{Camera, FullCamera};
use crate::environment::Environment;
use crate::frame_look::MeterView;
use crate::light::Light;
use crate::lit_frame::Lighting;
use crate::offscreen::{Offscreen, RenderOptions, Style};
use crate::settle::{FrameShare, Kind, Settled};
use crate::types::{ArchId, Scene3d};

const SIZE: (u32, u32) = (96, 72);

fn camera() -> Camera {
    Camera::Full(FullCamera::new(Vec3::new(3.0, -9.0, 5.0), Vec3::new(3.0, 2.0, 0.8), 55.0))
}

fn lighting() -> Lighting {
    let mut l = Lighting { sun: Some(Light { dir: [0.4, -0.5, 0.77], ..Light::DEFAULT }), sun_shadow: true, ..Default::default() };
    l.look.exposure = ExposureSetting::Auto;
    // A dim day: in full sun the exposure is at the end of its range whatever the meter sees.
    l.look.sun.intensity = 400.0;
    let mut sky = Environment::uniform([200.0, 220.0, 260.0], 32, 16);
    sky.daylight = true;
    sky.rekey();
    l.environment = Some(Arc::new(sky));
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

/// Frames until the scene is whole and its probe grids are there.
fn wait(off: &mut Offscreen, scene: &Arc<Scene3d>, key: u64) -> Settled {
    let start = Instant::now();
    loop {
        let s = settle(off, scene, key);
        if s.whole && !off.grids_pending() {
            return s;
        }
        assert!(start.elapsed() < Duration::from_secs(60), "it never settles");
        std::thread::sleep(Duration::from_millis(2));
    }
}

fn beside(threads: bool) -> Option<Offscreen> {
    let mut off = renderer()?;
    off.work_beside(Arc::new(|| {}), threads, FrameShare { seconds: 0.012, ..FrameShare::none() });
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

/// A probe texture the card cannot hold stops the grids beside the window: the picture
/// is the flat light's, the exposure is metered on what is shown, and no more grid work
/// is begun for the drawing.
#[test]
fn a_refused_probe_texture_stops_the_grids_beside_the_window() {
    let scene = Arc::new(Scene3d::build(&house()));
    let Some(mut off) = beside(false) else { return };
    off.probe_texture_refused = true;
    let last = wait(&mut off, &scene, 1);
    assert!(last.whole);
    let worked = off.rooms_worked_out();
    let got = picture(&mut off, &last.scene, last.key);
    assert_eq!(off.take_notice().as_deref(), Some(crate::offscreen::PROBE_TEXTURE_NOTICE), "one sentence");
    assert_eq!(off.take_notice(), None);
    let want = {
        let mut flat = lighting();
        flat.look.bounce_light = false;
        let mut other = renderer().unwrap();
        let (camera, eye) = (camera(), camera().eye());
        let frame = other.lit_frame(&scene, 1, [eye.x, eye.y, eye.z], &flat, true);
        other.render_with(&scene, 1, &camera, &Light::DEFAULT, &RenderOptions { lit: frame.as_ref(), ground: true, ..Default::default() });
        other.read_rgba().unwrap()
    };
    assert_eq!(got, want, "the flat light, metered on the flat light");
    for _ in 0..10 {
        let _ = settle(&mut off, &scene, 1);
        assert!(!off.job_kinds().iter().any(|k| matches!(k, Kind::Grids | Kind::Groups)), "no grid work after the refusal: {:?}", off.job_kinds());
    }
    assert_eq!(off.rooms_worked_out(), worked, "nothing more was worked out");
    assert!(!off.grids_pending());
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
    while off.grids_pending() {
        shown = settle(&mut off, &scene, 2);
    }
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
    wait(&mut off, &Arc::new(cache.scene().clone()), 3);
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
                if s.whole && !off.grids_pending() {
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

/// A day without a sun under a sky with a picture of its own: the exposure is what the meter sees.
fn under_a_sky(tint: f32) -> Lighting {
    let mut e = Environment::uniform([200.0, 220.0 * tint, 260.0], 64, 32);
    e.rgb.iter_mut().enumerate().for_each(|(i, c)| c[0] += (i % 37) as f32 * 3.0);
    (e.daylight, e.visible) = (true, true);
    e.rekey();
    Lighting { sun: None, sun_shadow: false, environment: Some(Arc::new(e)), ..lighting() }
}

/// A frame of the window: what it draws, and whether it says that nothing is missing.
fn frame(off: &mut Offscreen, scene: &Arc<Scene3d>, key: u64, l: &Lighting, style: Style) -> (Vec<u8>, bool) {
    let s = off.settle(scene, (key, key), true, l, MeterView::of(&camera(), SIZE, l));
    let p = drawn(off, &s.scene, s.key, l, style);
    (p, s.whole && !off.lacks_details(style))
}

fn drawn(off: &mut Offscreen, scene: &Scene3d, key: u64, l: &Lighting, style: Style) -> Vec<u8> {
    let camera = camera();
    let eye = camera.eye();
    let frame = off.lit_frame(scene, key, [eye.x, eye.y, eye.z], l, true);
    let opts = RenderOptions { lit: frame.as_ref(), ground: true, style, ..Default::default() };
    off.render_with(scene, key, &camera, &Light::DEFAULT, &opts);
    off.read_rgba().unwrap()
}

/// A frame once the grids of `scene` under `l` are done and the scene's own work is in, on the
/// same `key` all the way: a whole scene drawn at once starts its grids under that key too.
/// Edges may still be on their way.
fn frame_with_grids(off: &mut Offscreen, scene: &Arc<Scene3d>, key: u64, l: &Lighting, style: Style) -> (Vec<u8>, u64) {
    let ready = |off: &Offscreen| off.grids_done_for(key, scene, l) && !off.job_kinds().iter().any(|k| !matches!(k, Kind::Edges));
    let start = Instant::now();
    loop {
        let (p, whole) = frame(off, scene, key, l, style);
        if whole && ready(off) {
            return (p, key);
        }
        assert!(start.elapsed() < Duration::from_secs(60), "the grids of key {key} never arrive");
        if !off.grids_pending() && !off.waits() {
            std::thread::sleep(Duration::from_millis(2));
        }
    }
}

/// Frames until nothing is missing; `None` when that does not come.
fn ends(off: &mut Offscreen, scene: &Arc<Scene3d>, key: u64, l: &Lighting, style: Style) -> Option<Vec<u8>> {
    (0..3000).map(|_| frame(off, scene, key, l, style)).find(|(_, whole)| *whole).map(|(p, _)| p)
}

/// Ways to leave a scene that is loading.
#[derive(Clone, Copy, Debug)]
enum Exit {
    Stay,
    Style(Style),
    /// Another drawing, under the same sky when `true`.
    Another(bool),
    /// Another drawing for a frame, and back.
    There,
    Edit,
    EditAndUndo,
    NoSky,
    FixedExposure,
    FailedThread,
    FailedThreadThenEdit,
    /// All threads end without a word; the window has waited long enough.
    Silence,
}

/// Whatever is still to come and whenever the scene is left: the next one ends, as the picture of a renderer that saw
/// nothing else, and what was begun for the last one changes nothing any more.
#[test]
fn every_way_out_of_a_loading_scene_ends() {
    use Exit::{Another, Edit, EditAndUndo, FailedThread, FailedThreadThenEdit, FixedExposure, NoSky, Silence, Stay, There};
    let mut m = house();
    let (mut cache, _) = SceneCache::new(&m);
    let one = Arc::new(cache.scene().clone());
    m.furnishings[1].at[0] += 0.4;
    m.symbols.insert("z".into(), symbol("z", [200, 60, 60], 1.4));
    place(&mut m, "z", [2.0, 3.2], 30.0);
    cache.update(&m);
    let two = Arc::new(cache.scene().clone());
    let (sky, other_sky) = (under_a_sky(1.0), under_a_sky(0.4));
    let mut fixed = sky.clone();
    fixed.look.exposure = ExposureSetting::Manual { ev100: 9.0 };
    let plain = Lighting { environment: None, ..sky.clone() };
    let mut known: Vec<((u64, usize, Style), Vec<u8>)> = Vec::new();
    let lights = [&sky, &other_sky, &fixed, &plain];
    let mut wanted = |second: bool, light: usize, style: Style| {
        let key = (u64::from(second), light, style);
        if let Some((_, p)) = known.iter().find(|(k, _)| *k == key) {
            return p.clone();
        }
        let p = drawn(&mut renderer().unwrap(), if second { &two } else { &one }, 1, lights[light], style);
        known.push((key, p.clone()));
        p
    };
    let begin = |style: Style, frames: usize| {
        let mut off = beside(false)?;
        let done = (0..frames).filter(|_| frame(&mut off, &one, 1, &sky, style).1).count();
        Some((off, done > 0))
    };
    let exits = [
        Stay,
        Exit::Style(Style::Shaded),
        Exit::Style(Style::Technical),
        Another(true),
        Another(false),
        There,
        Edit,
        EditAndUndo,
        NoSky,
        FixedExposure,
        FailedThread,
        FailedThreadThenEdit,
        Silence,
    ];
    for style in [Style::ShadedEdges, Style::Shaded] {
        let Some(mut whole) = beside(false) else { return };
        let all = (1..3000).find(|_| frame(&mut whole, &one, 1, &sky, style).1).unwrap();
        for (frames, exit) in (0..7).flat_map(|k| exits.map(|e| (k * all / 6, e))) {
            let Some((mut off, _)) = begin(style, frames) else { return };
            // The scene, the lighting and the style from now on.
            let (mut second, mut light, mut now, mut silence_pending) = (false, 0, style, false);
            match exit {
                Stay => {}
                Exit::Style(s) => now = s,
                Another(same_sky) => {
                    off.forget_scene();
                    (second, light) = (true, usize::from(!same_sky));
                }
                There => {
                    off.forget_scene();
                    frame(&mut off, &two, 2, &other_sky, style);
                    off.forget_scene();
                }
                Edit => second = true,
                EditAndUndo => drop(frame(&mut off, &two, 2, &sky, style)),
                NoSky => light = 3,
                FixedExposure => light = 2,
                FailedThread => off.lose_a_thread(Kind::Pictures),
                FailedThreadThenEdit => {
                    off.lose_a_thread(Kind::Slabs);
                    frame(&mut off, &one, 1, &sky, style);
                    second = true;
                }
                Silence => {
                    silence_pending = off.grids_pending();
                    off.lose_all_jobs();
                    off.draw_at_once();
                }
            }
            let (scene, key) = if second { (&two, 2) } else { (&one, 1) };
            let what = format!("{style:?}, {exit:?} after {frames} of {all} frames");
            let mut got = ends(&mut off, scene, key, lights[light], now);
            assert!(got.is_some(), "{what}: it never ends");
            if matches!(exit, Exit::Silence) && silence_pending {
                // Given up while the grids were waited for: they are refused for this drawing,
                // the flat light stays, and the word is said once. Same key throughout.
                let mut flat = lights[light].clone();
                flat.look.bounce_light = false;
                let want = drawn(&mut renderer().unwrap(), scene, 1, &flat, now);
                assert_eq!(got.unwrap(), want, "{what}: not the flat light");
                assert!(!off.grids_pending() && !off.grids_done(), "{what}: the grids came back");
                assert!(off.take_notice().is_some() && off.take_notice().is_none(), "{what}: told more than once");
                assert!(!off.waits(), "{what}: something is waited for");
                continue;
            }
            // Every style meters its exposure by the grids.
            let mut key = key;
            if !off.grids_done() {
                let (p, used) = frame_with_grids(&mut off, scene, key, lights[light], now);
                got = Some(p);
                key = used;
            }
            let want = wanted(second, light, now);
            assert!(got.unwrap() == want, "{what}: another picture");
            // What is left of the work changes neither the picture nor what tells a new one.
            let details = off.details(now);
            while off.jobs() > 0 {
                frame(&mut off, scene, key, lights[light], now);
            }
            assert!(frame(&mut off, scene, key, lights[light], now) == (want.clone(), true), "{what}: it goes on");
            frame(&mut off, scene, key, lights[light], now);
            assert!(!off.waits(), "{what}: something is waited for");
            assert_eq!(off.details(now), details, "{what}: a finished picture would be cancelled");
        }
    }
}

/// Lines are a matter of the styles that draw them: another style does not wait for them, and with the next one that has
/// lines they are there or still on their way.
#[test]
fn a_style_without_lines_waits_for_none() {
    let scene = Arc::new(Scene3d::build(&house()));
    let l = lighting();
    let Some(mut off) = beside(false) else { return };
    let shaded = ends(&mut off, &scene, 1, &l, Style::Shaded).unwrap();
    assert!(!frame(&mut off, &scene, 1, &l, Style::ShadedEdges).1 && off.jobs() > 1);
    let again = frame(&mut off, &scene, 1, &l, Style::Shaded);
    let diffs = again.0.iter().zip(&shaded).filter(|(a, b)| a != b).count();
    assert!(again.1 && diffs == 0, "whole={} diffs={diffs} jobs={} pending={} done={}", again.1, off.jobs(), off.grids_pending(), off.grids_done());
    let lines = ends(&mut off, &scene, 1, &l, Style::ShadedEdges).unwrap();
    assert!(lines == drawn(&mut renderer().unwrap(), &scene, 1, &l, Style::ShadedEdges));
}

/// On threads: another drawing under the same sky while that is made, again and again.
#[test]
fn drawings_under_one_sky_in_quick_turns_all_get_it() {
    let scene = Arc::new(Scene3d::build(&house()));
    let l = under_a_sky(1.0);
    let Some(mut off) = beside(true) else { return };
    for turn in 0..12u64 {
        off.forget_scene();
        frame(&mut off, &scene, turn, &l, Style::Shaded);
        std::thread::sleep(Duration::from_millis(turn));
    }
    let start = Instant::now();
    loop {
        let (p, whole) = frame(&mut off, &scene, 11, &l, Style::Shaded);
        if whole {
            return assert!(p == drawn(&mut renderer().unwrap(), &scene, 1, &l, Style::Shaded));
        }
        assert!(start.elapsed() < Duration::from_secs(60), "no sky");
        std::thread::sleep(Duration::from_millis(2));
    }
}

/// A sky that is another one in every frame, as while the sun is dragged: a generated one shows in each, and of a large one
/// a single picture is made at a time.
#[test]
fn a_sky_that_changes_with_every_frame() {
    let scene = Arc::new(Scene3d::build(&house()));
    let Some(mut off) = renderer() else { return };
    off.work_beside(Arc::new(|| {}), false, FrameShare::default());
    let sun = |i: u32| [0.3, f64::from(i) * 0.05, 0.8];
    for i in 0..4 {
        let sky = Arc::new(crate::environment::bake_sky(sun(i), 3.0, false, true));
        let l = Lighting { environment: Some(sky.clone()), ..lighting() };
        frame(&mut off, &scene, 1, &l, Style::Shaded);
        assert!(!off.lacks_sky(sky.key), "frame {i}");
    }
    let Some(mut off) = beside(false) else { return };
    for i in 0..5u8 {
        let before = off.jobs();
        off.settle(&scene, (1, 1), true, &under_a_sky(0.3 + f32::from(i) * 0.1), None);
        assert!(i == 0 || off.jobs() <= before, "a job for every frame");
    }
}

/// A thread that fails every time is not begun again for ever: the scene is drawn at once,
/// and its grids start on that whole scene too.
#[test]
fn work_that_always_fails_is_given_up() {
    let scene = Arc::new(Scene3d::build(&house()));
    let l = under_a_sky(1.0);
    let Some(mut off) = beside(false) else { return };
    for _ in 0..10 {
        off.lose_a_thread(Kind::Slabs);
        let got = ends(&mut off, &scene, 1, &l, Style::ShadedEdges).expect("it never ends");
        assert_eq!(got, drawn(&mut renderer().unwrap(), &scene, 1, &l, Style::ShadedEdges));
    }
    assert!(off.jobs() == 0, "{} jobs left", off.jobs());
}

/// Whatever work fails, every time it is tried: it is tried once for a drawing, told once, and the pictures are right. In
/// another drawing it is tried again.
#[test]
fn work_that_fails_is_done_in_the_frames_from_then_on() {
    let l = under_a_sky(1.0);
    for kind in [Kind::Slabs, Kind::Pictures, Kind::Field, Kind::Sky, Kind::Edges] {
        let mut m = house();
        let (mut cache, _) = SceneCache::new(&m);
        let Some(mut off) = beside(false) else { return };
        let (mut failed, mut told) = (0, 0);
        for edit in 0..5u64 {
            m.furnishings[1].at[0] += 0.3;
            let name = format!("new{edit}");
            m.symbols.insert(name.clone(), symbol(&name, [90, 60 + edit as u8 * 20, 60], 1.0));
            place(&mut m, &name, [edit as f64, 2.0], 0.0);
            cache.update(&m);
            let scene = Arc::new(cache.scene().clone());
            let sky = under_a_sky(1.0 - edit as f32 * 0.1);
            let end = (0..3000).find_map(|_| {
                failed += off.fail_all(kind);
                let (p, whole) = frame(&mut off, &scene, edit, &sky, Style::ShadedEdges);
                told += usize::from(off.take_notice().is_some());
                whole.then_some(p)
            });
            let (mut end, key) = frame_with_grids(&mut off, &scene, edit, &sky, Style::ShadedEdges);
            while off.jobs() > 0 {
                end = frame(&mut off, &scene, key, &sky, Style::ShadedEdges).0;
                assert!(off.grids_done_for(edit, &scene, &sky), "{kind:?}, edit {edit}: the grids went away");
            }
            let want = drawn(&mut renderer().unwrap(), &scene, 1, &sky, Style::ShadedEdges);
            let diffs = end.iter().zip(&want).filter(|(a, b)| a != b).count();
            assert!(
                end == want,
                "{kind:?}, edit {edit}: diffs={diffs} done_for={} jobs={:?}",
                off.grids_done_for(edit, &scene, &sky),
                off.job_kinds()
            );
        }
        let begun = if kind == Kind::Edges { 1..=cadcraft_arch3d::at_once::threads() } else { 1..=1 };
        assert!(begun.contains(&failed) && told == 1, "{kind:?} failed {failed} times and was told {told} times");
        off.forget_scene();
        m.symbols.insert("other".into(), symbol("other", [9, 9, 200], 2.0));
        place(&mut m, "other", [5.0, 2.0], 0.0);
        cache.update(&m);
        let scene = Arc::new(cache.scene().clone());
        let again = (0..200).any(|_| {
            frame(&mut off, &scene, 9, &l, Style::ShadedEdges);
            off.fail_all(kind) > 0
        });
        assert!(again, "{kind:?} is not tried for another drawing");
    }
}

/// Until the pictures of a sky are there, a coarse copy stands for it: the right colours in the right places.
#[test]
fn a_sky_that_is_made_shows_its_colours_meanwhile() {
    let scene = Arc::new(Scene3d::build(&house()));
    let mut e = crate::environment::bake_sky([0.5, -0.4, 0.5], 3.0, false, true);
    e.rekey();
    let l = Lighting { sun: None, sun_shadow: false, environment: Some(Arc::new(e)), ..lighting() };
    let mut l = l;
    l.look.exposure = ExposureSetting::Manual { ev100: 13.0 };
    let Some(mut off) = beside(false) else { return };
    let (first, whole) = frame(&mut off, &scene, 1, &l, Style::Shaded);
    assert!(!whole && off.lacks_sky(l.environment.as_ref().unwrap().key));
    let last = ends(&mut off, &scene, 1, &l, Style::Shaded).unwrap();
    // The uppermost rows show nothing but sky.
    let row = SIZE.0 as usize * 4;
    let far = first.iter().zip(&last).take(6 * row).map(|(a, b)| a.abs_diff(*b)).max().unwrap();
    assert!(far < 12 && last[..row].iter().any(|v| *v > 40 && *v < 250), "{far} apart, {:?}", &last[..4]);
}

/// A card that is full in the middle of a frame: an empty picture and a word, and the whole picture once there is room.
#[test]
fn a_card_that_is_full_for_a_while_ends_with_the_whole_picture() {
    let scene = Arc::new(Scene3d::build(&house()));
    let l = lighting();
    for (frames, part) in [0, 2, 5, 11, 300].into_iter().flat_map(|k| [(k, "light"), (k, "picture")]) {
        let Some(mut off) = beside(false) else { return };
        for _ in 0..frames {
            frame(&mut off, &scene, 1, &l, Style::Shaded);
        }
        off.full_at = Some(part);
        let s = off.settle(&scene, (1, 1), true, &l, MeterView::of(&camera(), SIZE, &l));
        let eye = camera().eye();
        let lit = off.lit_frame(&s.scene, s.key, [eye.x, eye.y, eye.z], &l, true);
        off.render_with(&s.scene, s.key, &camera(), &Light::DEFAULT, &RenderOptions { lit: lit.as_ref(), ground: true, ..Default::default() });
        assert!(off.read_rgba().is_err() && off.problem().is_some_and(|w| w.contains("no memory")), "{part} after {frames}");
        // It is tried again after a second, on the same key: the grids start again with it.
        let end = (0..2000).find_map(|_| {
            std::thread::sleep(Duration::from_millis(if off.problem().is_some() { 20 } else { 0 }));
            let s = off.settle(&scene, (1, 1), true, &l, MeterView::of(&camera(), SIZE, &l));
            let lit = off.lit_frame(&s.scene, s.key, [eye.x, eye.y, eye.z], &l, true);
            let opts = RenderOptions { lit: lit.as_ref(), ground: true, ..Default::default() };
            off.render_with(&s.scene, s.key, &camera(), &Light::DEFAULT, &opts);
            (s.whole && !off.lacks_details(Style::Shaded) && off.grids_done() && off.problem().is_none()).then(|| off.read_rgba().unwrap())
        });
        assert!(end.unwrap() == fresh(&scene), "{part} after {frames}");
    }
}

/// A frame of `scene` on a card whose `part` finds no memory: whether that was tried, and whether the view waits for more.
fn tries(off: &mut Offscreen, scene: &Arc<Scene3d>, keys: (u64, u64), part: Option<&'static str>) -> (bool, bool) {
    let (l, eye) = (lighting(), camera().eye());
    off.full_at = part;
    let s = off.settle(scene, keys, true, &l, MeterView::of(&camera(), SIZE, &l));
    let lit = off.lit_frame(&s.scene, s.key, [eye.x, eye.y, eye.z], &l, true);
    let opts = RenderOptions { lit: lit.as_ref(), ground: true, ..Default::default() };
    off.render_with(&s.scene, s.key, &camera(), &Light::DEFAULT, &opts);
    (off.full_at.take().is_none() && part.is_some(), !s.whole || off.lacks_details(Style::Shaded))
}

/// A card that stays full is asked at longer and longer pauses, though models arrive meanwhile. All that time the view says
/// the same and waits for nothing. Once there is room it draws everything.
#[test]
fn a_card_that_stays_full_is_asked_less_and_less() {
    let scene = Arc::new(Scene3d::build(&house()));
    for (part, threads) in [("light", false), ("picture", false), ("light", true)] {
        let Some(mut off) = beside(threads) else { return };
        for _ in 0..3 {
            tries(&mut off, &scene, (1, 1), None);
        }
        let (start, mut asked, mut key) = (Instant::now(), 0, 1);
        while !tries(&mut off, &scene, (1, 1), Some(part)).0 {}
        while start.elapsed() < Duration::from_millis(4500) {
            // The drawing with one model more.
            key += u64::from(start.elapsed().as_secs() + 1 > key);
            let (tried, waits) = tries(&mut off, &scene, (key, 1), Some(part));
            asked += usize::from(tried);
            assert!(off.problem().is_some_and(|w| w.contains("no memory")), "{part}: it says something else");
            assert!(!waits, "{part}: it waits");
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!((1..=3).contains(&asked), "{part}, threads {threads}: asked {asked} times");
        let start = Instant::now();
        while off.problem().is_some() || !off.grids_done() {
            assert!(start.elapsed() < Duration::from_secs(30), "{part}: it never comes back");
            tries(&mut off, &scene, (1, 1), None);
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(off.read_rgba().unwrap() == fresh(&scene), "{part}");
        // Another drawing has its own turn, in steps.
        let mut other = house();
        other.symbols.insert("c".into(), symbol("c", [200, 40, 20], 1.3));
        place(&mut other, "c", [3.0, 3.0], 10.0);
        assert!(!settle(&mut off, &Arc::new(Scene3d::build(&other)), 9).whole);
    }
}

/// Trying a scene again keeps the window waiting: while the card has no more room than at the last try, that is left out.
#[test]
fn a_full_card_is_not_tried_before_it_has_more_room() {
    let scene = Arc::new(Scene3d::build(&house()));
    let Some(mut off) = beside(false) else { return };
    off.room = Some(3);
    let until = |off: &mut Offscreen, part, most: u64| {
        let start = Instant::now();
        while start.elapsed() < Duration::from_millis(most) {
            if tries(off, &scene, (1, 1), part).0 || off.problem().is_none() {
                return Some(start.elapsed().as_millis());
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        None
    };
    while !tries(&mut off, &scene, (1, 1), Some("light")).0 {}
    assert!(until(&mut off, Some("light"), 3000).is_some(), "nobody knows yet what room it needs");
    let uploads = off.uploads();
    assert_eq!((until(&mut off, Some("light"), 3500), off.uploads()), (None, uploads), "as full as before");
    let pause = off.try_again_in().unwrap();
    assert!(off.problem().is_some() && pause > Duration::from_secs(2), "the pause grows all the same: {pause:?}");
    off.room = Some(4);
    assert!(until(&mut off, None, 6000).is_some());
    // The same key starts the grids once the card has room, and lets them land.
    while !off.grids_done() {
        tries(&mut off, &scene, (1, 1), None);
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(off.read_rgba().unwrap() == fresh(&scene));
}

/// What the scenes no longer show leaves the card.
#[test]
fn the_card_holds_no_more_than_the_scene() {
    let mut m = house();
    let (mut cache, _) = SceneCache::new(&m);
    let Some(mut off) = beside(false) else { return };
    let mut sizes = Vec::new();
    for edit in 0..30u64 {
        m.walls[(edit % 4) as usize].height = 1.0 + edit as f64 * 0.05;
        cache.update(&m);
        wait(&mut off, &Arc::new(cache.scene().clone()), edit);
        sizes.push(off.stock.size().1);
    }
    let one = sizes.first().copied().unwrap();
    assert!(sizes.iter().all(|s| *s < 2 * one), "{sizes:?}");
}

/// A picture that is another one under its name is never shown as it was.
#[test]
fn a_picture_changed_under_its_name_shows_at_once() {
    use cadcraft_doc::arch::ImageFile;
    let scene = |colour: [u8; 4]| {
        let mut s = Scene3d::build(&house());
        let file = ImageFile::of(&ImageRgba::new(16, 16, colour.repeat(256))).unwrap();
        s.image_files.insert("mine".into(), file);
        for m in s.meshes.iter_mut().filter(|m| m.copy_of.is_none()) {
            m.material = "mine".into();
        }
        let def = crate::types::MaterialDef { texture: Some("mine".into()), ..Default::default() };
        s.materials.insert("mine".into(), def);
        Arc::new(s)
    };
    let l = lighting();
    let (red, blue) = (scene([220, 30, 30, 255]), scene([30, 30, 220, 255]));
    let Some(mut off) = beside(false) else { return };
    let old = ends(&mut off, &red, 1, &l, Style::Shaded).unwrap();
    let new = drawn(&mut renderer().unwrap(), &blue, 1, &l, Style::Shaded);
    let shows_red = |p: &[u8]| p.chunks_exact(4).filter(|c| c[0] > c[2].saturating_add(60)).count();
    // The models have some red of their own.
    assert!(shows_red(&old) > 2 * shows_red(&new) + 100, "{} and {}", shows_red(&old), shows_red(&new));
    for _ in 0..3000 {
        let (p, whole) = frame(&mut off, &blue, 2, &l, Style::Shaded);
        assert!(shows_red(&p) <= shows_red(&new), "the old picture");
        if whole {
            return assert!(p == new);
        }
    }
    panic!("it never ends");
}

/// The tests of this file can see a wrong exposure: it is not at an end of its range.
#[test]
fn the_exposure_here_follows_the_meter() {
    let Some(mut off) = renderer() else { return };
    let mut m = house();
    picture(&mut off, &Scene3d::build(&m), 1);
    let one = off.last_frame_look().exposure;
    m.walls.iter_mut().for_each(|w| w.height = 6.0);
    for w in &m.walls {
        for side in ["left", "right"] {
            let paint = Paint { material: Some(MaterialRef::Colour([5, 5, 5])), ..Default::default() };
            m.paints.insert(format!("wall/w{}/{side}", w.id.0), paint);
        }
    }
    picture(&mut off, &Scene3d::build(&m), 2);
    let two = off.last_frame_look().exposure;
    assert!((one / two - 1.0).abs() > 0.05, "{one} and {two}");
}

/// The house with a window: its room has light the probe grids can find.
fn lit_house() -> ArchModel {
    let mut m = house();
    let mut window = Opening::new(ArchId(0), 2.5, 1.4, 1.3, OpeningKind::Window);
    window.sill = 0.9;
    m.push_opening(window);
    m
}

fn beside_with(share: FrameShare) -> Option<Offscreen> {
    let mut off = renderer()?;
    off.work_beside(Arc::new(|| {}), false, share);
    Some(off)
}

fn flat_lighting() -> Lighting {
    let mut l = lighting();
    l.look.bounce_light = false;
    l
}

/// The first frame is the flat light, and the picture is the one of a fresh renderer once the grids are there.
#[test]
fn grids_arrive_beside_the_window_and_end_as_fresh() {
    let scene = Arc::new(Scene3d::build(&lit_house()));
    let Some(mut off) = beside_with(FrameShare::default()) else { return };
    let first = settle(&mut off, &scene, 7);
    assert!(first.whole && off.grids_pending() && off.lacks_details(Style::Shaded), "the scene is whole, the grids are not");
    let (bounce_on, flat) = (
        drawn(&mut off, &first.scene, first.key, &lighting(), Style::Shaded),
        drawn(&mut off, &first.scene, first.key, &flat_lighting(), Style::Shaded),
    );
    assert_eq!(bounce_on, flat, "before the grids arrive the frame shows today's light");
    let start = Instant::now();
    loop {
        let s = settle(&mut off, &scene, 7);
        if off.grids_done() {
            assert_eq!(drawn(&mut off, &s.scene, s.key, &lighting(), Style::Shaded), fresh(&scene));
            return;
        }
        assert!(start.elapsed() < Duration::from_secs(60), "the grids never arrive");
    }
}

/// The mean brightness of one frame from inside the lit room.
fn inside_mean(off: &mut Offscreen, scene: &Arc<Scene3d>, l: &Lighting) -> f64 {
    let cam = Camera::Full(FullCamera::new(Vec3::new(3.0, 2.0, 1.2), Vec3::new(3.0, -0.5, 1.2), 55.0));
    let s = off.settle(scene, (7, 7), true, l, MeterView::of(&cam, SIZE, l));
    let eye = cam.eye();
    let frame = off.lit_frame(&s.scene, s.key, [eye.x, eye.y, eye.z], l, true);
    off.render_with(&s.scene, s.key, &cam, &Light::DEFAULT, &RenderOptions { lit: frame.as_ref(), ground: true, ..Default::default() });
    let rgba = off.read_rgba().unwrap();
    let sum: f64 = rgba.chunks_exact(4).map(|p| 0.2126 * f64::from(p[0]) + 0.7152 * f64::from(p[1]) + 0.0722 * f64::from(p[2])).sum();
    sum / (rgba.len() / 4) as f64
}

/// Every frame of a solve, seen from there.
fn inside_means(off: &mut Offscreen, scene: &Arc<Scene3d>, l: &Lighting) -> Vec<f64> {
    let mut means = Vec::new();
    let start = Instant::now();
    loop {
        means.push(inside_mean(off, scene, l));
        if off.grids_done() {
            return means;
        }
        assert!(start.elapsed() < Duration::from_secs(60), "the grids never arrive");
    }
}

/// Automatic exposure and the grids change in one frame: with a metered exposure a frame
/// shows the flat light until the grids are done, so no frame on the way is darker or
/// brighter than the first and the last by more than 5 %. With a fixed exposure the passes
/// show as they come, and the mean rises from pass to pass.
#[test]
fn exposure_and_grids_change_together() {
    let scene = Arc::new(Scene3d::build(&lit_house()));
    let Some(mut off) = beside_with(FrameShare::default()) else { return };
    let means = inside_means(&mut off, &scene, &lighting());
    assert!(means.len() > 1, "the solve took only one frame: {means:?}");
    let (lo, hi) = means.iter().copied().fold((f64::INFINITY, 0.0f64), |(a, b), v| (a.min(v), b.max(v)));
    let (first, last) = (means[0], *means.last().unwrap());
    let (want_lo, want_hi) = (first.min(last) * 0.95, first.max(last) * 1.05);
    assert!((want_lo..=want_hi).contains(&lo) && (want_lo..=want_hi).contains(&hi), "auto means {means:?}, first {first} last {last}");
    let mut fixed = lighting();
    fixed.look.exposure = ExposureSetting::Manual { ev100: 9.0 };
    let Some(mut off) = beside_with(FrameShare::default()) else { return };
    let means = inside_means(&mut off, &scene, &fixed);
    assert!(means.len() > 1, "the solve took only one frame: {means:?}");
    // The flat frames lead; from the first pass on the mean rises pass to pass.
    let passes: Vec<f64> = means.iter().copied().skip_while(|v| (*v - means[0]).abs() < 1e-9).collect();
    assert!(passes.len() > 1, "no pass showed: {means:?}");
    for pair in passes.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        assert!(b + 0.02 * a >= a, "fixed exposure means fall between passes: {means:?}");
    }
    assert!(*passes.last().unwrap() > passes[0] * 1.02, "fixed exposure means do not rise: {means:?}");
}

/// The window is where a house is drawn: inside a room that has no window and no lamp yet one sees what one does. A
/// picture of the same room, made without waiting, is dark.
#[test]
fn a_room_without_any_light_keeps_the_flat_light_in_the_window() {
    let mut closed = house();
    closed.walls.iter_mut().for_each(|w| w.height = 2.7);
    closed.furnishings.clear();
    let scene = Arc::new(Scene3d::build(&closed));
    for exposure in [ExposureSetting::Auto, ExposureSetting::Manual { ev100: 5.0 }] {
        let (mut l, mut flat) = (lighting(), flat_lighting());
        (l.look.exposure, flat.look.exposure) = (exposure, exposure);
        let Some(mut off) = beside_with(FrameShare::default()) else { return };
        off.keep_working_light();
        let (means, flat) = (inside_means(&mut off, &scene, &l), inside_mean(&mut renderer().unwrap(), &scene, &flat));
        assert!(flat > 5.0 && means.iter().all(|m| *m > flat * 0.9), "{means:?}, flat {flat}");
        // Nor does it matter whether the window waits for the light.
        let mut waits = renderer().unwrap();
        waits.keep_working_light();
        assert_eq!(inside_mean(&mut waits, &scene, &l), flat);
        let still = inside_mean(&mut renderer().unwrap(), &scene, &l);
        assert!(still < flat * 0.5, "a picture shows the room as dark as it is: {still}, flat {flat}");
    }
}

/// A room looked into from above, its ceiling cut away, is lit by the open sky and not by its grid: the exposure is
/// metered on what is drawn, so the picture and its exposure are those without grids.
#[test]
fn a_room_without_its_ceiling_is_metered_as_it_is_drawn() {
    let whole = Arc::new(Scene3d::build(&lit_house()));
    let cut = Arc::new(whole.with_meshes_of(|_, m| cadcraft_arch3d::probe::part_of(m) != "ceiling"));
    assert!(cut.meshes.len() < whole.meshes.len());
    let mut night = lighting();
    (night.sun, night.meter_night) = (None, true);
    night.environment = None;
    for l in [lighting(), night] {
        let shot = |l: &Lighting| {
            let mut off = renderer().unwrap();
            let eye = camera().eye();
            let frame = off.lit_frame_with_probes(&cut, 1, [eye.x, eye.y, eye.z], l, true, Some(&whole));
            off.render_with(&cut, 1, &camera(), &Light::DEFAULT, &RenderOptions { lit: frame.as_ref(), ground: true, ..Default::default() });
            off.last_frame_look().exposure
        };
        let mut flat = l.clone();
        flat.look.bounce_light = false;
        assert_eq!(shot(&l), shot(&flat));
    }
}

/// A new scene key for the same content (a camera renamed, a note moved) solves
/// nothing: the job's first step hashes the scene, finds the grids already there,
/// and ends. The hash is worked out beside the window, once.
#[test]
fn a_new_scene_key_for_the_same_content_solves_nothing() {
    let scene = Arc::new(Scene3d::build(&lit_house()));
    let Some(mut off) = beside_with(FrameShare::default()) else { return };
    let start = Instant::now();
    while !off.grids_done_for(7, &scene, &lighting()) {
        settle(&mut off, &scene, 7);
        assert!(start.elapsed() < Duration::from_secs(60), "the grids never arrive");
    }
    let version = off.details(Style::Shaded);
    let hashed = Instant::now();
    let _ = crate::probes::scene_key(&scene);
    eprintln!("scene_key of the lit house: {:?}", hashed.elapsed());
    let s = settle(&mut off, &scene, 8);
    assert!(s.whole);
    let start = Instant::now();
    while off.grids_pending() {
        settle(&mut off, &scene, 8);
        assert!(start.elapsed() < Duration::from_secs(10), "the job for the same content never ends");
    }
    assert!(off.grids_done_for(8, &scene, &lighting()));
    assert_eq!(off.details(Style::Shaded), version, "nothing was shown anew");
}

/// A metered view shows a solve only once it is done, and the window draws again only when `details` says that a frame
/// would show more: it does when the last parcel lands, in the first solve and in that of an edit. One step a frame, so
/// that the last pass and the end come in two of them.
#[test]
fn the_end_of_a_solve_is_drawn_when_nothing_else_moves() {
    let mut model = lit_house();
    let l = lighting();
    assert!(crate::frame_look::metered(&l));
    let Some(mut off) = beside_with(FrameShare { seconds: 0.0, pause: 0.0, ..FrameShare::default() }) else { return };
    for key in 1..=2 {
        let scene = Arc::new(Scene3d::build(&model));
        let start = Instant::now();
        let mut shown: Option<(u64, Vec<u8>)> = None;
        // As the window does it: a frame is drawn when what it would show is another.
        while !off.grids_done_for(key, &scene, &l) || off.waits() {
            let s = off.settle(&scene, (key, key), true, &l, MeterView::of(&camera(), SIZE, &l));
            let now = off.details(Style::Shaded) ^ s.key.wrapping_mul(0x9E37_79B9_7F4A_7C15);
            if shown.as_ref().is_none_or(|(of, _)| *of != now) {
                let p = drawn(&mut off, &s.scene, s.key, &l, Style::Shaded);
                shown = Some((now, p));
            }
            assert!(start.elapsed() < Duration::from_secs(60), "the grids never arrive");
        }
        let want = drawn(&mut renderer().unwrap(), &scene, 1, &l, Style::Shaded);
        assert!(shown.unwrap().1 == want, "solve {key}: the window keeps an older picture");
        // The next is an edit: a wall of another height lets the light in otherwise.
        model.furnishings[0].at[0] += 0.4;
        model.openings[0].width *= 0.5;
    }
}

/// A wall hidden by a cutaway: the grids solve on the whole scene, so the room
/// with the hidden wall has the same grids as without the cutaway.
#[test]
fn a_cutaway_solves_on_the_whole_scene() {
    let whole = Arc::new(Scene3d::build(&lit_house()));
    // The cutaway hides the south wall (w0), the one with the window.
    let cut = Arc::new(whole.with_meshes_of(|_, m| m.object != ArchId(0)));
    assert!(cut.meshes.len() < whole.meshes.len());
    let Some(mut off) = beside_with(FrameShare::default()) else { return };
    let l = lighting();
    let start = Instant::now();
    loop {
        let s = off.settle_with_probes(&cut, (1, 1), true, &l, MeterView::of(&camera(), SIZE, &l), Some(&whole));
        let eye = camera().eye();
        let frame = off.lit_frame_with_probes(&s.scene, s.key, [eye.x, eye.y, eye.z], &l, true, Some(&whole));
        off.render_with(&s.scene, s.key, &camera(), &Light::DEFAULT, &RenderOptions { lit: frame.as_ref(), ground: true, ..Default::default() });
        if off.grids_done_for(1, &whole, &l) {
            let mut fresh_off = renderer().unwrap();
            let frame = fresh_off.lit_frame_with_probes(&cut, 1, [eye.x, eye.y, eye.z], &l, true, Some(&whole));
            fresh_off.render_with(&cut, 1, &camera(), &Light::DEFAULT, &RenderOptions { lit: frame.as_ref(), ground: true, ..Default::default() });
            assert_eq!(off.read_rgba().unwrap(), fresh_off.read_rgba().unwrap(), "the cutaway picture differs from a whole-scene solve");
            return;
        }
        assert!(start.elapsed() < Duration::from_secs(60), "the grids never arrive");
    }
}

/// An edit in the middle: until the edited scene's grids are there, the grids of the
/// scene before stay in use, so no frame is the flat picture.
#[test]
fn an_edit_keeps_the_previous_grids_until_the_new_ones_are_there() {
    let scene = Arc::new(Scene3d::build(&lit_house()));
    let mut edited_model = lit_house();
    edited_model.furnishings[0].at[0] += 0.4;
    let edited = Arc::new(Scene3d::build(&edited_model));
    let Some(mut off) = beside_with(FrameShare::default()) else { return };
    let start = Instant::now();
    while !off.grids_done_for(1, &scene, &lighting()) {
        settle(&mut off, &scene, 1);
        assert!(start.elapsed() < Duration::from_secs(60), "the grids never arrive");
    }
    let flat = drawn(&mut renderer().unwrap(), &edited, 1, &flat_lighting(), Style::Shaded);
    let draw = |off: &mut Offscreen, key: u64| {
        let s = off.settle(&edited, (key, key), true, &lighting(), MeterView::of(&camera(), SIZE, &lighting()));
        drawn(off, &s.scene, s.key, &lighting(), Style::Shaded)
    };
    let start = Instant::now();
    loop {
        let p = draw(&mut off, 2);
        assert_ne!(p, flat, "a frame fell back to the flat light");
        if off.grids_done_for(2, &edited, &lighting()) {
            assert_eq!(p, drawn(&mut renderer().unwrap(), &edited, 1, &lighting(), Style::Shaded), "the edited picture differs");
            return;
        }
        assert!(start.elapsed() < Duration::from_secs(60), "the edited grids never arrive");
    }
}

/// A frame with no time for grids does one step of them and no more: the job stays queued.
#[test]
fn a_frame_does_one_grid_step_at_a_zero_budget() {
    let scene = Arc::new(Scene3d::build(&lit_house()));
    let Some(mut off) = beside_with(FrameShare { seconds: 0.0, ..FrameShare::default() }) else { return };
    let s = settle(&mut off, &scene, 7);
    assert!(s.whole && off.grids_pending());
    assert_eq!(off.jobs(), 1, "only the grids job is queued, and it has not run to the end");
    assert!(!off.grids_done());
}

/// Whatever is left of a grid solve and whenever the scene is left: it ends, as the picture of a fresh
/// renderer, or with the flat light when the solve could not be made beside the window.
#[test]
fn every_way_out_of_a_loading_grid_solve_ends() {
    let scene = Arc::new(Scene3d::build(&lit_house()));
    let mut edited = lit_house();
    edited.furnishings[0].at[0] += 0.4;
    let edited = Arc::new(Scene3d::build(&edited));
    let other = Arc::new(Scene3d::build(&house()));
    for exit in ["stay", "other", "edit", "failed", "panic", "silence"] {
        let Some(mut off) = beside_with(if exit == "panic" { FrameShare { seconds: 0.0, ..FrameShare::default() } } else { FrameShare::default() })
        else {
            return;
        };
        let first = settle(&mut off, &scene, 1);
        assert!(first.whole && off.grids_pending(), "{exit}: the solve should have begun");
        let (mut final_scene, mut final_key, mut want_style) = (&scene, 1u64, Style::Shaded);
        match exit {
            "other" => {
                off.forget_scene();
                (final_scene, final_key) = (&other, 2);
            }
            "edit" => (final_scene, final_key) = (&edited, 2),
            "failed" => off.lose_a_thread(Kind::Grids),
            "panic" => off.panic_grids(),
            "silence" => {
                off.lose_all_jobs();
                off.draw_at_once();
            }
            _ => {}
        }
        if matches!(exit, "failed" | "panic") {
            // The flat light, and the word once.
            let got = ends(&mut off, &scene, 1, &lighting(), Style::Shaded).expect("it never ends");
            assert_eq!(got, drawn(&mut renderer().unwrap(), &scene, 1, &flat_lighting(), Style::Shaded), "{exit}: not the flat light");
            assert!(off.take_notice().is_some() && off.take_notice().is_none(), "{exit}: told more than once");
            assert!(!off.grids_pending());
        } else if exit == "silence" {
            // Given up while the grids were waited for, on the same key: the flat light
            // stays, the grids are refused for this drawing, and the word is said once.
            let got = ends(&mut off, &scene, 1, &lighting(), Style::Shaded).expect("it never ends");
            assert_eq!(got, drawn(&mut renderer().unwrap(), &scene, 1, &flat_lighting(), Style::Shaded), "silence: not the flat light");
            assert!(off.take_notice().is_some() && off.take_notice().is_none(), "silence: told more than once");
            assert!(!off.grids_pending() && !off.waits());
        } else {
            let got = ends(&mut off, final_scene, final_key, &lighting(), want_style).expect("it never ends");
            assert_eq!(got, drawn(&mut renderer().unwrap(), final_scene, 1, &lighting(), want_style), "{exit}: another picture");
            assert!(!off.grids_pending() || want_style == Style::Technical);
        }
    }
}

#[test]
fn technical_after_the_grids_match_fresh() {
    let mut m = house();
    let (mut cache, _) = SceneCache::new(&m);
    let one = Arc::new(cache.scene().clone());
    let l = under_a_sky(1.0);
    let Some(mut off) = beside(false) else { return };
    let mut got = ends(&mut off, &one, 1, &l, Style::Technical).unwrap();
    while off.grids_pending() {
        got = frame(&mut off, &one, 1, &l, Style::Technical).0;
    }
    let want = drawn(&mut renderer().unwrap(), &one, 1, &l, Style::Technical);
    let diffs = got.iter().zip(&want).filter(|(a, b)| a != b).count();
    assert_eq!(got, want, "{diffs} of {} bytes differ", got.len());
}

/// A card that is gone brings nothing: nobody waits for it, whatever was on its way.
#[test]
fn nothing_is_waited_for_from_a_lost_card() {
    let scene = Arc::new(Scene3d::build(&house()));
    let l = under_a_sky(1.0);
    for frames in [1, 4, 12, 30] {
        let Some((device, queue)) = crate::gputest::device_and_queue() else { return };
        crate::faults::watch_loss(&device);
        let mut off = Offscreen::with_device(device.clone(), queue, SIZE);
        off.worth_sharing = 1;
        off.work_beside(Arc::new(|| {}), false, FrameShare::none());
        for _ in 0..frames {
            frame(&mut off, &scene, 1, &l, Style::ShadedEdges);
        }
        device.destroy();
        let s = off.settle(&scene, (1, 1), true, &l, None);
        assert!(s.whole && !off.lacks_details(Style::ShadedEdges) && !off.waits() && off.jobs() == 0, "after {frames} frames");
        assert!(off.problem().is_some());
    }
}

// --- C4: an edit re-solves only the groups it touches.

/// One house of two closed rooms at `ox`, with a window in the west room's
/// south wall at `window_offset`, and a furnishing symbol `a` placed at `chair`.
fn c4_house(ox: f64, window_offset: f64, chair: [f64; 2]) -> ArchModel {
    let mut m = ArchModel::default();
    let corners = [[ox, 0.0], [ox + 6.0, 0.0], [ox + 6.0, 4.0], [ox, 4.0]];
    for i in 0..4 {
        let mut w = Wall::new(Vec2::new(corners[i][0], corners[i][1]), Vec2::new(corners[(i + 1) % 4][0], corners[(i + 1) % 4][1]), 0.2);
        w.height = 2.4;
        m.push_wall(w);
    }
    let mut partition = Wall::new(Vec2::new(ox + 3.0, 0.0), Vec2::new(ox + 3.0, 4.0), 0.2);
    partition.height = 2.4;
    m.push_wall(partition);
    m.levels.push(cadcraft_doc::arch::Level { index: 0, name: "Main".into(), elevation: 0.0, ceiling_height: 2.4, ..Default::default() });
    let mut window = Opening::new(ArchId(0), window_offset, 1.4, 1.3, OpeningKind::Window);
    window.sill = 0.9;
    m.push_opening(window);
    for (id, (x0, x1)) in [(10u32, (ox + 0.1, ox + 2.9)), (11, (ox + 3.1, ox + 5.9))] {
        let poly = [[x0, 0.1], [x1, 0.1], [x1, 3.9], [x0, 3.9]].map(|p| Vec2::new(p[0], p[1])).to_vec();
        m.rooms.push(Room { id: ArchId(id), polygon: poly, ..Default::default() });
    }
    m.symbols.insert("a".into(), symbol("a", [30, 90, 200], 1.0));
    place(&mut m, "a", chair, 0.0);
    m
}

/// Frames until the grids of `scene` under `l` are done.
fn grids_until(off: &mut Offscreen, scene: &Arc<Scene3d>, key: u64, l: &Lighting) {
    let start = Instant::now();
    loop {
        let s = off.settle(scene, (key, key), true, l, MeterView::of(&camera(), SIZE, l));
        if s.whole && off.grids_done_for(key, scene, l) {
            return;
        }
        assert!(start.elapsed() < Duration::from_secs(300), "the grids never arrive");
        std::thread::sleep(Duration::from_millis(2));
    }
}

fn c4_beside(threads: bool) -> Option<Offscreen> {
    let mut off = renderer()?;
    off.work_beside(Arc::new(|| {}), threads, FrameShare::default());
    Some(off)
}

#[test]
fn an_edit_in_one_house_solves_only_its_rooms() {
    let merge = |first: Scene3d, second: Scene3d| -> Scene3d {
        let mut scene = first;
        scene.meshes.extend(second.meshes);
        scene.spaces.extend(second.spaces);
        scene.exits.extend(second.exits);
        scene.lights.extend(second.lights);
        scene
    };
    let second_model = {
        let mut m = c4_house(20.0, 1.5, [21.0, 1.0]);
        for room in m.rooms.iter_mut() {
            room.id.0 += 20;
        }
        m
    };
    let second = Scene3d::build(&second_model);
    let Some(mut off) = c4_beside(true) else { return };
    let scene = Arc::new(merge(Scene3d::build(&c4_house(0.0, 1.5, [1.0, 1.0])), second.clone()));
    assert_eq!(crate::probes::group_keys(&scene, &lighting()).len(), 4, "four groups first time");
    grids_until(&mut off, &scene, 1, &lighting());
    assert_eq!(off.rooms_worked_out(), 4, "four rooms first time");
    let mut edited_model = c4_house(0.0, 1.5, [1.0, 1.0]);
    edited_model.furnishings[0].at[0] += 0.3;
    let edited = Arc::new(merge(Scene3d::build(&edited_model), second));
    grids_until(&mut off, &edited, 2, &lighting());
    assert_eq!(off.rooms_worked_out(), 5, "only the chair's room is worked out again");
    let (eye, l) = (camera().eye(), lighting());
    let frame = off.lit_frame(&edited, 2, [eye.x, eye.y, eye.z], &l, true);
    off.render_with(&edited, 2, &camera(), &Light::DEFAULT, &RenderOptions { lit: frame.as_ref(), ground: true, ..Default::default() });
    assert_eq!(off.read_rgba().unwrap(), fresh(&edited), "the edited picture differs");
}

#[test]
fn painting_a_closed_room_starts_only_it_and_an_opening_starts_both() {
    let Some(mut off) = c4_beside(true) else { return };
    let scene = Arc::new(Scene3d::build(&c4_house(0.0, 1.5, [1.0, 1.0])));
    grids_until(&mut off, &scene, 1, &lighting());
    assert_eq!(off.rooms_worked_out(), 2);
    let mut painted = c4_house(0.0, 1.5, [1.0, 1.0]);
    painted.paints.insert("wall/w4/left".into(), Paint { material: Some(MaterialRef::Colour([200, 30, 30])), ..Default::default() });
    let painted = Arc::new(Scene3d::build(&painted));
    grids_until(&mut off, &painted, 2, &lighting());
    assert_eq!(off.rooms_worked_out(), 3, "paint on the west face starts only the west room");
    let mut opened = c4_house(0.0, 1.5, [1.0, 1.0]);
    let mut door = Opening::new(ArchId(4), 1.4, 0.9, 2.1, OpeningKind::Door);
    door.sill = 0.0;
    opened.push_opening(door);
    let opened = Arc::new(Scene3d::build(&opened));
    grids_until(&mut off, &opened, 3, &lighting());
    assert_eq!(off.rooms_worked_out(), 5, "a door joins the rooms: both are worked out");
}

#[test]
fn undo_takes_the_light_from_the_stock() {
    let Some(mut off) = c4_beside(true) else { return };
    let scene = Arc::new(Scene3d::build(&c4_house(0.0, 1.5, [1.0, 1.0])));
    grids_until(&mut off, &scene, 1, &lighting());
    let (eye, l) = (camera().eye(), lighting());
    let draw = |off: &mut Offscreen, scene: &Arc<Scene3d>, key: u64| {
        let frame = off.lit_frame(scene, key, [eye.x, eye.y, eye.z], &l, true);
        off.render_with(scene, key, &camera(), &Light::DEFAULT, &RenderOptions { lit: frame.as_ref(), ground: true, ..Default::default() });
        off.read_rgba().unwrap()
    };
    let before = draw(&mut off, &scene, 1);
    let solved_before = off.rooms_worked_out();
    let mut edited_model = c4_house(0.0, 1.5, [1.0, 1.0]);
    edited_model.paints.insert("wall/w4/left".into(), Paint { material: Some(MaterialRef::Colour([200, 30, 30])), ..Default::default() });
    let edited = Arc::new(Scene3d::build(&edited_model));
    grids_until(&mut off, &edited, 2, &lighting());
    assert!(off.rooms_worked_out() > solved_before, "the edit solved something");
    let solved_after_edit = off.rooms_worked_out();
    grids_until(&mut off, &scene, 3, &lighting());
    assert_eq!(off.rooms_worked_out(), solved_after_edit, "undo works no room out");
    assert_eq!(draw(&mut off, &scene, 3), before, "the picture of before, from the stock");
}

#[test]
fn a_sun_hour_touches_only_groups_with_an_exit() {
    let Some(mut off) = c4_beside(true) else { return };
    let scene = Arc::new(Scene3d::build(&c4_house(0.0, 1.5, [1.0, 1.0])));
    grids_until(&mut off, &scene, 1, &lighting());
    assert_eq!(off.rooms_worked_out(), 2);
    let mut later = lighting();
    later.sun = Some(Light { dir: [-0.3, -0.6, 0.74], ..Light::DEFAULT });
    grids_until(&mut off, &scene, 2, &later);
    assert_eq!(off.rooms_worked_out(), 3, "only the room with a window follows the sun");
}

#[test]
fn a_kept_group_shows_from_the_first_frame() {
    let Some(mut off) = c4_beside(true) else { return };
    let scene = Arc::new(Scene3d::build(&c4_house(0.0, 1.5, [1.0, 1.0])));
    grids_until(&mut off, &scene, 1, &lighting());
    let mut edited_model = c4_house(0.0, 1.5, [1.0, 1.0]);
    edited_model.furnishings[0].at[0] += 0.3;
    let edited = Arc::new(Scene3d::build(&edited_model));
    off.settle(&edited, (2, 2), true, &lighting(), MeterView::of(&camera(), SIZE, &lighting()));
    let (shown, done, _) =
        off.beside_grids((2, edited.revision, edited.meshes.len(), crate::probes::light_key(&lighting()))).expect("grids beside the window");
    assert!(!done, "the edited group is not done yet");
    assert!(shown.iter().any(|g| g.room == ArchId(11)), "the untouched room keeps its grids from the first frame");
}

#[test]
fn the_stock_stays_under_its_limit_over_a_hundred_edits() {
    let Some(mut off) = c4_beside(true) else { return };
    let mut model = c4_house(0.0, 1.5, [1.0, 1.0]);
    for edit in 0..100u64 {
        model.furnishings[0].at[0] = 1.0 + 0.01 * (edit % 2) as f64;
        let scene = Arc::new(Scene3d::build(&model));
        grids_until(&mut off, &scene, edit + 1, &lighting());
        assert!(off.grid_stock_bytes() <= crate::settle::GRID_STOCK_LIMIT, "edit {edit}: stock {} over the limit", off.grid_stock_bytes());
    }
    eprintln!("stock after 100 edits: {} bytes, rooms worked out {}", off.grid_stock_bytes(), off.rooms_worked_out());
}

#[test]
fn the_end_of_a_group_solve_is_drawn_when_nothing_else_moves() {
    let mut model = c4_house(0.0, 1.5, [1.0, 1.0]);
    let l = lighting();
    let Some(mut off) = beside_with(FrameShare { seconds: 0.0, pause: 0.0, ..FrameShare::default() }) else { return };
    for key in 1..=2u64 {
        let scene = Arc::new(Scene3d::build(&model));
        let start = Instant::now();
        let mut shown: Option<(u64, Vec<u8>)> = None;
        while !off.grids_done_for(key, &scene, &l) || off.waits() {
            let s = off.settle(&scene, (key, key), true, &l, MeterView::of(&camera(), SIZE, &l));
            let now = off.details(Style::Shaded) ^ s.key.wrapping_mul(0x9E37_79B9_7F4A_7C15);
            if shown.as_ref().is_none_or(|(of, _)| *of != now) {
                shown = Some((now, drawn(&mut off, &s.scene, s.key, &l, Style::Shaded)));
            }
            assert!(start.elapsed() < Duration::from_secs(60), "the grids never arrive");
        }
        let want = drawn(&mut renderer().unwrap(), &scene, 1, &l, Style::Shaded);
        assert_eq!(shown.unwrap().1, want, "solve {key}: the window keeps an older picture");
        model.furnishings[0].at[0] += 0.3;
    }
}

/// Twenty edits in two orders that end in the same drawing: the finished
/// pictures are equal to the pixel, and equal to a fresh renderer's.
#[test]
fn twenty_edits_in_two_orders_end_in_the_same_picture() {
    let draw = |off: &mut Offscreen, scene: &Arc<Scene3d>, key: u64| {
        let (eye, l) = (camera().eye(), lighting());
        let frame = off.lit_frame(scene, key, [eye.x, eye.y, eye.z], &l, true);
        off.render_with(scene, key, &camera(), &Light::DEFAULT, &RenderOptions { lit: frame.as_ref(), ground: true, ..Default::default() });
        off.read_rgba().unwrap()
    };
    // Order one: chair, paint, move, second chair, wall taller, move back.
    let mut first = c4_house(0.0, 1.5, [1.0, 1.0]);
    first.paints.insert("wall/w4/left".into(), Paint { material: Some(MaterialRef::Colour([200, 30, 30])), ..Default::default() });
    first.furnishings[0].at[0] += 0.3;
    place(&mut first, "a", [2.0, 2.5], 30.0);
    first.walls[4].height = 2.5;
    // Order two: wall taller, second chair, paint, chair moved to the same place.
    let mut second = c4_house(0.0, 1.5, [1.3, 1.0]);
    second.walls[4].height = 2.5;
    place(&mut second, "a", [2.0, 2.5], 30.0);
    second.paints.insert("wall/w4/left".into(), Paint { material: Some(MaterialRef::Colour([200, 30, 30])), ..Default::default() });
    let first_scene = Arc::new(Scene3d::build(&first));
    let second_scene = Arc::new(Scene3d::build(&second));
    assert_eq!(
        crate::probes::group_keys(&first_scene, &lighting()),
        crate::probes::group_keys(&second_scene, &lighting()),
        "the same drawing has the same group keys"
    );
    let Some(mut off) = c4_beside(true) else { return };
    grids_until(&mut off, &first_scene, 1, &lighting());
    let first_picture = draw(&mut off, &first_scene, 1);
    grids_until(&mut off, &second_scene, 2, &lighting());
    let second_picture = draw(&mut off, &second_scene, 2);
    assert_eq!(first_picture, second_picture, "two orders, two pictures");
    assert_eq!(second_picture, fresh(&second_scene), "not the picture of a fresh renderer");
}

/// A tree behind the house, from the sun's side, in two orders of edits:
/// with the tree and without end in the same picture, and the second scene
/// is worked out again, not taken from the stock of the first.
#[test]
fn a_tree_behind_the_house_is_worked_out_again() {
    use cadcraft_doc::ArchModel;
    use cadcraft_doc::arch::{Level, Opening, OpeningKind, Room, Wall};
    let mut m = ArchModel::default();
    let corners = [[0.0, 0.0], [6.0, 0.0], [6.0, 4.0], [0.0, 4.0]];
    for i in 0..4 {
        let mut w = Wall::new(Vec2::new(corners[i][0], corners[i][1]), Vec2::new(corners[(i + 1) % 4][0], corners[(i + 1) % 4][1]), 0.2);
        w.height = 2.4;
        m.push_wall(w);
    }
    m.levels.push(Level { index: 0, name: "Main".into(), elevation: 0.0, ceiling_height: 2.4, ..Default::default() });
    let mut o = Opening::new(ArchId(2), 2.5, 1.4, 1.3, OpeningKind::Window);
    o.sill = 0.9;
    m.push_opening(o);
    let poly = [[0.1, 0.1], [5.9, 0.1], [5.9, 3.9], [0.1, 3.9]].map(|p| Vec2::new(p[0], p[1])).to_vec();
    m.rooms.push(Room { id: ArchId(10), polygon: poly, ..Default::default() });
    let mut plain = Scene3d::build(&m);
    let mut ground = crate::types::Mesh::new("ground", ArchId(99));
    ground.positions = [[-4.0, -6.0, 0.0], [10.0, -6.0, 0.0], [10.0, 14.0, 0.0], [-4.0, 14.0, 0.0]].iter().map(|p| p.map(|v| v as f32)).collect();
    ground.indices = [0, 1, 2, 0, 2, 3].iter().copied().collect();
    plain.meshes.push(ground);
    let mut treed = plain.clone();
    let mut tree = crate::types::Mesh::new("plant-crown", ArchId(60));
    tree.positions =
        [[2.0, -2.0, 0.0], [4.0, -2.0, 0.0], [4.0, 0.0, 0.0], [2.0, 0.0, 0.0], [2.0, -2.0, 3.0], [4.0, -2.0, 3.0], [4.0, 0.0, 3.0], [2.0, 0.0, 3.0]]
            .iter()
            .map(|p| p.map(|v| v as f32))
            .collect();
    tree.indices = [[0, 1, 5, 0, 5, 4], [1, 2, 6, 1, 6, 5], [2, 3, 7, 2, 7, 6], [3, 0, 4, 3, 4, 7], [4, 5, 6, 4, 6, 7], [0, 3, 2, 0, 2, 1]]
        .iter()
        .flat_map(|t| t.iter().copied())
        .collect();
    treed.meshes.push(tree);
    let Some(mut off) = c4_beside(true) else { return };
    let plain = Arc::new(plain);
    let treed = Arc::new(treed);
    grids_until(&mut off, &plain, 1, &lighting());
    assert_eq!(off.rooms_worked_out(), 1, "one room first time");
    grids_until(&mut off, &treed, 2, &lighting());
    assert_eq!(off.rooms_worked_out(), 2, "the tree behind the house is worked out again, not taken from the stock");
    let (eye, l) = (camera().eye(), lighting());
    let frame = off.lit_frame(&treed, 2, [eye.x, eye.y, eye.z], &l, true);
    off.render_with(&treed, 2, &camera(), &Light::DEFAULT, &RenderOptions { lit: frame.as_ref(), ground: true, ..Default::default() });
    assert_eq!(off.read_rgba().unwrap(), fresh(&treed), "the picture with the tree, as a fresh renderer gives it");
    // The other order: the tree first, then taken away.
    let Some(mut off2) = c4_beside(true) else { return };
    grids_until(&mut off2, &treed, 1, &lighting());
    grids_until(&mut off2, &plain, 2, &lighting());
    assert_eq!(off2.rooms_worked_out(), 2, "taken away is worked out again too");
}

/// With a fixed exposure an edit never flashes: every frame of the edit,
/// one step at a time, stays within 5% of both the first and the last frame.
/// A pass 0 shown over a group that had light would be darker than the
/// finished light of before.
#[test]
fn an_edit_with_a_fixed_exposure_never_shows_a_darker_frame() {
    let mut l = lighting();
    l.look.exposure = ExposureSetting::Manual { ev100: 9.0 };
    l.environment = None;
    let scene = Arc::new(Scene3d::build(&c4_house(0.0, 1.5, [1.0, 1.0])));
    let Some(mut off) = beside_with(FrameShare { seconds: 0.0, pause: 0.0, ..FrameShare::default() }) else { return };
    let start = Instant::now();
    while !off.grids_done_for(1, &scene, &l) {
        off.settle(&scene, (1, 1), true, &l, MeterView::of(&camera(), SIZE, &l));
        assert!(start.elapsed() < Duration::from_secs(300), "the first solve never arrives");
    }
    let mut edited_model = c4_house(0.0, 1.5, [1.0, 1.0]);
    edited_model.furnishings[0].at[0] += 0.3;
    let edited = Arc::new(Scene3d::build(&edited_model));
    // From inside the west room: the frame is the room, so a pass shown
    // without its bounces is darker by the whole bounce.
    let cam = Camera::Full(FullCamera::new(Vec3::new(1.5, 2.0, 1.2), Vec3::new(1.5, -0.5, 1.2), 55.0));
    let mean = |off: &mut Offscreen| -> f64 {
        let s = off.settle(&edited, (2, 2), true, &l, MeterView::of(&cam, SIZE, &l));
        let eye = cam.eye();
        let frame = off.lit_frame(&s.scene, s.key, [eye.x, eye.y, eye.z], &l, true);
        off.render_with(&s.scene, s.key, &cam, &Light::DEFAULT, &RenderOptions { lit: frame.as_ref(), ground: true, ..Default::default() });
        let p = off.read_rgba().unwrap();
        p.chunks_exact(4).map(|px| 0.2126 * f64::from(px[0]) + 0.7152 * f64::from(px[1]) + 0.0722 * f64::from(px[2])).sum::<f64>()
            / (p.len() / 4) as f64
    };
    let mut frames = Vec::new();
    let start = Instant::now();
    loop {
        frames.push(mean(&mut off));
        if off.grids_done_for(2, &edited, &l) {
            break;
        }
        assert!(start.elapsed() < Duration::from_secs(300), "the edited grids never arrive");
    }
    let (first, last) = (*frames.first().unwrap(), *frames.last().unwrap());
    for (i, m) in frames.iter().enumerate() {
        assert!(!(*m < 0.95 * first && *m < 0.95 * last), "frame {i} is darker than both the first ({first:.2}) and the last ({last:.2}): {m:.2}");
    }
    assert!(frames.len() > 2, "the edit came in whole, not in steps");
}

/// Undo takes the light from the stock, and the window is told: nothing else moves, and the picture is that of before.
#[test]
fn undo_is_drawn_when_nothing_else_moves() {
    let l = lighting();
    let Some(mut off) = beside_with(FrameShare { seconds: 0.0, pause: 0.0, ..FrameShare::default() }) else { return };
    let before = Arc::new(Scene3d::build(&c4_house(0.0, 1.5, [1.0, 1.0])));
    let mut painted = c4_house(0.0, 1.5, [1.0, 1.0]);
    painted.paints.insert("wall/w4/left".into(), Paint { material: Some(MaterialRef::Colour([200, 30, 30])), ..Default::default() });
    let painted = Arc::new(Scene3d::build(&painted));
    for (key, scene) in [(1u64, &before), (2, &painted), (3, &before)] {
        let solved = off.rooms_worked_out();
        let start = Instant::now();
        let mut shown: Option<(u64, Vec<u8>)> = None;
        while !off.grids_done_for(key, scene, &l) || off.waits() {
            let s = off.settle(scene, (key, key), true, &l, MeterView::of(&camera(), SIZE, &l));
            let now = off.details(Style::Shaded) ^ s.key.wrapping_mul(0x9E37_79B9_7F4A_7C15);
            if shown.as_ref().is_none_or(|(of, _)| *of != now) {
                shown = Some((now, drawn(&mut off, &s.scene, s.key, &l, Style::Shaded)));
            }
            assert!(start.elapsed() < Duration::from_secs(120), "the grids never arrive");
        }
        let want = drawn(&mut renderer().unwrap(), scene, 1, &l, Style::Shaded);
        assert!(shown.unwrap().1 == want, "scene {key}: the window keeps an older picture");
        assert!(key != 3 || off.rooms_worked_out() == solved, "undo works no room out");
    }
}

/// Without threads an edit in the middle of a solve does not wait for the end of it: nobody will see what comes of that.
#[test]
fn an_edit_in_the_middle_of_a_solve_does_not_wait_for_it() {
    let l = lighting();
    let Some(mut off) = beside_with(FrameShare { seconds: 0.0, pause: 0.0, ..FrameShare::default() }) else { return };
    let view = || MeterView::of(&camera(), SIZE, &l);
    let first = Arc::new(Scene3d::build(&c4_house(0.0, 1.5, [1.0, 1.0])));
    let start = Instant::now();
    while !off.job_kinds().contains(&Kind::Grids) {
        off.settle(&first, (1, 1), true, &l, view());
        assert!(start.elapsed() < Duration::from_secs(60), "the solve never begins");
    }
    let edited = Arc::new(Scene3d::build(&c4_house(0.0, 1.5, [1.3, 1.0])));
    grids_until(&mut off, &edited, 2, &l);
    assert_eq!(off.rooms_worked_out(), 2, "the two rooms of the edited house, and none of the one before");
}

/// The groups cannot be worked out beside the window: the flat light, one word, and no further try for this drawing.
#[test]
fn groups_that_cannot_be_worked_out_are_not_tried_for_ever() {
    let scene = Arc::new(Scene3d::build(&lit_house()));
    let Some(mut off) = beside_with(FrameShare { seconds: 0.0, ..FrameShare::default() }) else { return };
    let start = Instant::now();
    while off.fail_all(Kind::Groups) == 0 {
        settle(&mut off, &scene, 1);
        assert!(start.elapsed() < Duration::from_secs(60), "the groups are never begun");
    }
    settle(&mut off, &scene, 1);
    assert!(off.take_notice().is_some(), "nobody is told");
    for _ in 0..20 {
        settle(&mut off, &scene, 1);
        assert!(!off.grids_pending() && !off.job_kinds().iter().any(|k| matches!(k, Kind::Groups | Kind::Grids)), "it is tried again");
    }
    assert!(off.take_notice().is_none());
    let got = ends(&mut off, &scene, 1, &lighting(), Style::Shaded).expect("it never ends");
    assert!(got == drawn(&mut renderer().unwrap(), &scene, 1, &flat_lighting(), Style::Shaded), "not the flat light");
}

/// The switch turned off and back on while the grids are still on their way: the off frame is
/// today's light to the pixel, and once the switch is back on the grids finish and the frame is
/// the one a fresh renderer gives.
#[test]
fn the_switch_toggled_while_the_grids_are_on_their_way() {
    let scene = Arc::new(Scene3d::build(&lit_house()));
    let Some(mut off) = beside_with(FrameShare::default()) else { return };
    let first = settle(&mut off, &scene, 7);
    assert!(first.whole && off.grids_pending(), "the scene is whole, the grids are not there yet");
    let flat = flat_lighting();
    let off_frame = off.settle(&scene, (7, 7), true, &flat, MeterView::of(&camera(), SIZE, &flat));
    assert!(off_frame.whole);
    assert_eq!(
        drawn(&mut off, &off_frame.scene, off_frame.key, &flat, Style::Shaded),
        drawn(&mut renderer().unwrap(), &scene, 7, &flat, Style::Shaded),
        "switched off mid-solve: today's light to the pixel"
    );
    let start = Instant::now();
    loop {
        let s = settle(&mut off, &scene, 7);
        if off.grids_done() {
            assert_eq!(drawn(&mut off, &s.scene, s.key, &lighting(), Style::Shaded), fresh(&scene), "switched back on: the grids finish as fresh");
            return;
        }
        assert!(start.elapsed() < Duration::from_secs(60), "the grids never arrive after switching back on");
    }
}

/// A room with a wall cut away is looked into from outside as an open model: by the light of a closed room it would be
/// black beside the sun on its floor. From inside it keeps the light of its own.
#[test]
fn a_room_cut_open_is_not_black_from_outside() {
    let whole = Scene3d::build(&c4_house(0.0, 1.5, [1.0, 1.0]));
    let mut cut = whole.clone();
    let south: Vec<ArchId> =
        whole.meshes.iter().filter(|m| cadcraft_arch3d::probe::part_of(m) == "wall" && m.bounds().max[1] < 0.5).map(|m| m.object).collect();
    cut.meshes.retain(|m| !south.contains(&m.object) || cadcraft_arch3d::probe::part_of(m) != "wall");
    assert!(cut.meshes.len() < whole.meshes.len());
    let (outside, inside) = ([1.5, -6.0, 3.0], [1.5, 2.0, 1.5]);
    assert_eq!(crate::indoors::opened(&cut, &whole, outside).len(), 2, "both rooms lie behind that wall");
    assert_eq!(crate::indoors::opened(&cut, &whole, inside), [ArchId(11)], "not the one that one stands in");
    assert!(crate::indoors::opened(&whole, &whole, outside).is_empty());
    let Some(mut off) = renderer() else { return };
    let frame = off.lit_frame_with_probes(&cut, 1, outside, &lighting(), true, Some(&whole)).expect("a frame");
    drop(frame);
    assert!(off.probe_rooms_shown().is_empty(), "the light of the closed rooms is drawn from outside");
    off.lit_frame_with_probes(&cut, 1, inside, &lighting(), true, Some(&whole)).expect("a frame");
    assert_eq!(off.probe_rooms_shown(), [ArchId(10)]);
}
