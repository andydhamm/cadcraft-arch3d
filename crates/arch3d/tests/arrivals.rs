//! A scene whose furnishings arrive later ([`cadcraft_arch3d::arrivals`]): whatever is edited in between, it shows the
//! model as it is now, but for what has not arrived, and with everything there it is the full build.
#![allow(clippy::unwrap_used, clippy::panic)]

use std::sync::Arc;

use cadcraft_arch3d::arrivals::{Arrival, Order, Work};
use cadcraft_arch3d::{ObjectKind, Scene3d, SceneCache, object_key};
use cadcraft_doc::arch::{Furnishing, MaterialRef, Paint, Room, SymbolMesh, SymbolPart, Wall};
use cadcraft_doc::{ArchId, ArchModel};
use cadcraft_geom::Vec2;

/// A symbol of `parts` lopsided pyramids.
fn symbol(key: &str, parts: usize, high: f32) -> SymbolMesh {
    let part = |i: usize| {
        let x = i as f32 * 0.3;
        SymbolPart {
            positions: vec![[x, 0.0, 0.0], [x + 0.4, 0.1, 0.0], [x, 0.7, 0.0], [x + 0.1, 0.2, high]],
            normals: vec![[0.0, 0.0, -1.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
            uvs: vec![[0.0, 0.0], [1.0, 0.0], [0.0, 1.0], [0.5, 0.5]],
            indices: vec![0, 2, 1, 0, 1, 3, 1, 2, 3, 2, 0, 3],
            base_color: [0.2, 0.5, 0.3, 1.0],
            ..Default::default()
        }
    };
    SymbolMesh::new(key.into(), (0..parts).map(part).collect(), Vec::new())
}

fn house() -> ArchModel {
    let mut m = ArchModel::default();
    let corners = [[0.0, 0.0], [6.0, 0.0], [6.0, 4.0], [0.0, 4.0]].map(|p| Vec2::new(p[0], p[1]));
    for (i, a) in corners.iter().enumerate() {
        m.push_wall(Wall { start: *a, end: corners[(i + 1) % 4], ..Default::default() });
    }
    m.rooms.push(Room { id: ArchId(0), polygon: corners.to_vec(), ..Default::default() });
    for (key, parts, high) in [("chair", 2, 0.9), ("tree", 5, 4.0), ("grass", 1, 0.1)] {
        m.symbols.insert(key.into(), symbol(key, parts, high));
    }
    for i in 0..9 {
        place(&mut m, ["chair", "tree", "grass"][i % 3], [i as f64, 1.0 + (i % 4) as f64], 13.0 * i as f64);
    }
    m
}

fn place(m: &mut ArchModel, symbol: &str, at: [f64; 2], rotation: f64) {
    m.push_furnishing(Furnishing { symbol: symbol.into(), at, rotation, size: [1.0, 0.7, 1.2], ..Default::default() });
}

/// The scene shows `model` and nothing else: its meshes are those of a full build, in order, and only furnishings are
/// left out, as many as it says are missing.
fn shows(cache: &SceneCache, model: &ArchModel, what: &str) {
    let full = Scene3d::build(model);
    let mut left_out = std::collections::BTreeSet::new();
    let mut have = cache.scene().meshes.iter().peekable();
    for mesh in &full.meshes {
        if have.next_if(|m| *m == mesh).is_none() {
            let key = object_key(mesh);
            assert_eq!(key.kind, ObjectKind::Furnishing, "{what}: the house itself is never left out");
            left_out.insert(key.id);
        }
    }
    assert!(have.next().is_none(), "{what}: something in the scene is not in the house");
    assert_eq!(left_out.len(), cache.missing().0, "{what}");
    if left_out.is_empty() {
        assert_eq!(cache.scene().digest(), full.digest(), "{what}");
        assert!(cache.scene().bounds == full.bounds && cache.scene().materials == full.materials, "{what}");
    }
}

fn drain(cache: &mut SceneCache) {
    let arrivals: Vec<Arrival> = cache.orders().into_iter().map(|o| o.make()).collect();
    cache.take_in(arrivals);
}

#[test]
fn the_house_is_there_first_and_then_everything() {
    let m = Arc::new(house());
    let (mut cache, _) = SceneCache::new_in_steps(m.clone(), 0);
    assert_eq!(cache.missing(), (9, 9));
    shows(&cache, &m, "at first");
    let orders = cache.orders();
    assert_eq!(orders.len(), 3, "one for each symbol");
    assert!(orders.is_sorted_by_key(|o| o.corners));
    assert!(cache.orders().is_empty(), "each is handed out once");
    for (i, order) in orders.into_iter().enumerate() {
        assert!(cache.take_in([order.make()]));
        assert_eq!(cache.missing().0, 6 - 3 * i);
        shows(&cache, &m, "on the way");
    }
    // One at a time gives the same.
    let (mut slow, _) = SceneCache::new_in_steps(m.clone(), 0);
    for order in slow.orders() {
        let mut work = Work::new(order);
        slow.take_in(std::iter::repeat_with(|| work.step()).find_map(|a| a));
    }
    assert_eq!(slow.missing().0, 0);
    shows(&slow, &m, "one at a time");
    // Few corners are made at once.
    let (cache, _) = SceneCache::new_in_steps(m.clone(), 10_000);
    assert_eq!(cache.missing().0, 0);
    shows(&cache, &m, "at once");
}

#[test]
fn an_order_that_fails_leaves_boxes_and_a_plain_update_leaves_nothing_out() {
    let m = Arc::new(house());
    let (mut cache, _) = SceneCache::new_in_steps(m.clone(), 0);
    let boxes: Vec<Arrival> = cache.orders().iter().map(Order::boxes).collect();
    assert!(cache.take_in(boxes));
    assert_eq!(cache.missing().0, 0);
    let (mut cache, _) = SceneCache::new_in_steps(m.clone(), 0);
    let late: Vec<Order> = cache.orders();
    cache.update(&m);
    shows(&cache, &m, "after a plain update");
    assert!(!cache.take_in(late.into_iter().map(|o| o.make())), "what is there does not arrive again");
}

/// A furnishing with a place that is none can never arrive, so nothing waits for it.
#[test]
fn a_place_that_is_none_is_not_waited_for() {
    let mut m = house();
    place(&mut m, "tree", [f64::NAN, 0.0], 0.0);
    let (mut cache, _) = SceneCache::new_in_steps(Arc::new(m), 0);
    assert_eq!(cache.missing().0, 9);
    drain(&mut cache);
    assert_eq!(cache.missing().0, 0);
}

struct Dice(u64);

impl Dice {
    fn roll(&mut self, sides: usize) -> usize {
        self.0 = self.0.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 33) as usize % sides
    }
}

/// One edit of `m`, of the furnishings, the walls, the levels, the paints or the symbols.
fn edit(m: &mut ArchModel, dice: &mut Dice) -> &'static str {
    let n = m.furnishings.len();
    match dice.roll(9) {
        0 if n > 0 => {
            m.furnishings[dice.roll(n)].at[0] += 1.5;
            "a move"
        }
        1 if n > 0 => {
            let f = &mut m.furnishings[dice.roll(n)];
            f.mirrored = !f.mirrored;
            "a mirror image"
        }
        2 if n > 0 => {
            m.furnishings.remove(dice.roll(n));
            "an erase"
        }
        3 => {
            m.walls[dice.roll(4)].thickness += 0.02;
            "a wall"
        }
        4 => {
            m.levels[0].elevation += 0.1;
            "a level"
        }
        5 if n > 0 => {
            let id = m.furnishings[dice.roll(n)].id;
            let red = Paint { material: Some(MaterialRef::Colour([200, dice.roll(255) as u8, 30])), ..Default::default() };
            m.paints.insert(format!("furnishing/f{}/0", id.0), red);
            "a paint"
        }
        6 => {
            let key = ["chair", "tree", "grass"][dice.roll(3)];
            m.symbols.insert(key.into(), symbol(key, 1 + dice.roll(4), 1.0 + dice.roll(3) as f32));
            "a symbol"
        }
        7 => {
            m.symbols.remove(["chair", "tree", "grass"][dice.roll(3)]);
            "a symbol that went"
        }
        _ => {
            place(m, ["chair", "tree", "grass"][dice.roll(3)], [dice.roll(9) as f64, dice.roll(9) as f64], 0.0);
            "a new one"
        }
    }
}

/// Edits, undone edits and arrivals in any order, late ones too.
#[test]
fn whatever_happens_while_things_arrive_the_scene_is_of_the_model_as_it_is() {
    for seed in 0..60 {
        let mut dice = Dice(seed * 7919 + 1);
        let mut past = vec![Arc::new(house())];
        let mut m = past[0].clone();
        let (mut cache, _) = SceneCache::new_in_steps(m.clone(), 0);
        let mut on_the_way: Vec<Order> = Vec::new();
        for step in 0..14 {
            let what = match dice.roll(4) {
                0 => {
                    on_the_way.extend(cache.orders());
                    "orders"
                }
                1 if !on_the_way.is_empty() => {
                    let order = on_the_way.remove(dice.roll(on_the_way.len()));
                    cache.take_in([order.make()]);
                    "an arrival"
                }
                2 if past.len() > 1 => {
                    m = past[dice.roll(past.len())].clone();
                    cache.update_in_steps(m.clone(), dice.roll(2) * 20);
                    "an undo"
                }
                _ => {
                    let mut next = (*m).clone();
                    let what = edit(&mut next, &mut dice);
                    m = Arc::new(next);
                    past.push(m.clone());
                    cache.update_in_steps(m.clone(), dice.roll(2) * 20);
                    what
                }
            };
            shows(&cache, &m, &format!("seed {seed}, step {step}, {what}"));
        }
        cache.take_in(on_the_way.into_iter().map(|o| o.make()));
        drain(&mut cache);
        assert_eq!(cache.missing().0, 0, "seed {seed}");
        shows(&cache, &m, &format!("seed {seed}, at the end"));
    }
}
