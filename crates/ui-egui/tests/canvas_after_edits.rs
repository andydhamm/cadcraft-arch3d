//! What the drawing area paints after random edits, against what it paints after a REGEN; the 3D view
//! opened again after an edit was undone and another one made.
#![allow(clippy::unwrap_used, clippy::panic)]
use cadcraft_engine::Session;
use cadcraft_ui_egui::{CadApp, Services};
use egui::{Event, Modifiers, PointerButton, Pos2, RawInput, Rect, Vec2};
use serde_json::{Value, json};

struct Rng(u64);
impl Rng {
    fn n(&mut self, k: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as usize % k.max(1)
    }
    fn p(&mut self) -> [f64; 2] {
        [self.n(48) as f64 / 4.0 - 1.0, self.n(40) as f64 / 4.0 - 1.0]
    }
}
struct T {
    app: CadApp,
    ctx: egui::Context,
    t: f64,
}
impl T {
    fn new() -> T {
        let ctx = egui::Context::default();
        cadcraft_ui_egui::framework::install_headless(&ctx);
        let mut app = CadApp::new(Session::new(), Services::default());
        app.ui.start_tab = false;
        app.ui.history_lines = 0;
        app.ui.show_three_d = false;
        T { app, ctx, t: 0.0 }
    }
    fn frame(&mut self, events: Vec<Event>) -> Vec<String> {
        self.t += 0.05;
        let mut raw = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1280.0, 800.0))),
            time: Some(self.t),
            events,
            ..Default::default()
        };
        self.app.raw_input_hook(&self.ctx, &mut raw);
        self.app.before_input(&self.ctx);
        let app = &mut self.app;
        let mut out = self.ctx.run_ui(raw, |ui| {
            app.logic(ui.ctx());
            app.ui(ui);
        });
        out.textures_delta.clear();
        let r = self.app.canvas.rect.unwrap_or(Rect::NOTHING);
        out.shapes.iter().filter(|s| s.clip_rect.intersect(r) == s.clip_rect && s.clip_rect.is_positive()).map(|s| format!("{:?}", s.shape)).collect()
    }
    /// Paint until two frames are the same (a list for a new view is built in the background).
    fn settle(&mut self) -> Vec<String> {
        let mut last = self.frame(vec![]);
        let mut calm = 0;
        for _ in 0..60 {
            std::thread::sleep(std::time::Duration::from_millis(3));
            let now = self.frame(vec![]);
            if now == last {
                calm += 1
            } else {
                calm = 0
            }
            last = now;
            if calm > 4 {
                break;
            }
        }
        last
    }
    fn run(&mut self, id: &str, p: Value) -> bool {
        self.app.session.execute(id, &p).is_ok()
    }
    fn house(&mut self) {
        for (id, p) in [
            ("new", json!({ "metric": true })),
            ("wall", json!({ "points": [[0, 0], [10, 0], [10, 8], [0, 8]], "closed": true, "thickness": 0.2 })),
            ("wall", json!({ "points": [[5, 0], [5, 8]], "thickness": 0.1 })),
            ("window", json!({ "wall": "w0", "offset": 2.5, "width": 1.2 })),
            ("roomdetect", json!({})),
            ("dimauto", json!({})),
            ("level", json!({ "name": "Upper", "elevation": 3.0 })),
            ("wall", json!({ "points": [[0, 0], [10, 0], [10, 8], [0, 8]], "closed": true, "level": "Upper" })),
            ("level.show", json!({ "level": 0 })),
            ("line", json!({ "points": [[-3, -3], [13, -3], [13, 11]] })),
            ("planview", json!({ "name": "Ground", "level": 0 })),
            ("elevation", json!({ "side": "south", "name": "South", "at": [0, 14], "scale": 50 })),
            ("sheet", json!({ "name": "S1", "views": [{ "view": "Ground", "scale": 100 }, { "view": "South", "scale": 100 }] })),
            ("layout", json!({ "option": "set", "name": "Model" })),
            ("zoom", json!({ "mode": "extents" })),
        ] {
            assert!(self.run(id, p.clone()), "{id} {p}");
        }
    }
    fn click(&mut self, at: Pos2, to: Pos2, m: Modifiers) {
        let b = |pos, pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: m };
        self.frame(vec![Event::ModifiersChanged(m), Event::PointerMoved(at)]);
        self.frame(vec![b(at, true)]);
        for i in 1..=4 {
            if at != to {
                self.t += 0.3
            }
            self.frame(vec![Event::PointerMoved(at + (to - at) * (i as f32 / 4.0))]);
        }
        self.frame(vec![b(to, false), Event::ModifiersChanged(Modifiers::NONE)]);
    }
}

#[test]
fn the_drawing_area_paints_the_same_after_a_regen() {
    let mut bad = 0;
    let mut kinds: std::collections::BTreeMap<String, usize> = Default::default();
    for seed in 1..4u64 {
        let mut r = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
        let mut t = T::new();
        t.house();
        if r.n(2) == 0 {
            t.house();
        }
        let mut log = Vec::new();
        t.settle();
        for i in 0..40 {
            let (a, b) = (r.p(), r.p());
            let hs: Vec<String> = t.app.session.doc().unwrap().model.handles().into_iter().map(|h| h.hex()).collect();
            let h = hs.get(r.n(hs.len())).cloned().unwrap_or_default();
            let w = format!("w{}", r.n(8));
            let rect = t.app.canvas.rect.unwrap();
            let at =
                rect.min + Vec2::new(rect.width() * (0.2 + 0.6 * r.n(100) as f32 / 100.0), rect.height() * (0.2 + 0.6 * r.n(100) as f32 / 100.0));
            let to = at + Vec2::new(r.n(120) as f32 - 60.0, r.n(120) as f32 - 60.0);
            let (id, p): (&str, Value) = match r.n(26) {
                0 | 1 => ("line", json!({ "points": [a, b] })),
                2 => ("move", json!({ "handles": [h], "delta": [0.5, 0.25] })),
                3 => ("erase", json!({ "handles": [h] })),
                4 => ("wall", json!({ "points": [a, b], "thickness": 0.1 })),
                5 => ("arch.wall.move", json!({ "id": w, "distance": 0.25 })),
                6 => ("wall.delete", json!({ "id": w })),
                7 => ("window", json!({ "wall": w, "offset": 1.0 + r.n(6) as f64, "width": 0.8 })),
                8..=10 => ("undo", json!({})),
                11 => ("redo", json!({})),
                12 => ("level.show", json!({ "level": r.n(2) })),
                13 => ("planview.open", json!({ "name": (["Ground", "Electrical"])[r.n(2)] })),
                14 => ("planview.close", json!({ "name": (["Ground", "Electrical"])[r.n(2)] })),
                15 => ("layer.set", json!({ "name": (["A-WALL", "0", "A-GLAZ"])[r.n(3)], "color": 1 + r.n(6) })),
                16 => ("layer.set", json!({ "name": (["A-WALL", "0"])[r.n(2)], "on": r.n(2) == 0 })),
                17 => ("sheet.open", json!({ "name": "S1" })),
                18 => ("layout.set", json!({ "name": "Model" })),
                19 => ("layout", json!({ "option": "set", "name": "Model" })),
                20 => ("zoom", json!({ "mode": (["in", "out", "extents", "previous"])[r.n(4)] })),
                21 | 22 => {
                    t.click(at, to, Modifiers::NONE);
                    log.push(format!("drag {at:?} {to:?}"));
                    ("", json!({}))
                }
                23 => {
                    t.click(at, to, Modifiers::SHIFT);
                    log.push(format!("shift drag {at:?} {to:?}"));
                    ("", json!({}))
                }
                24 => {
                    let k = r.n(t.app.session.docs.len());
                    t.app.session.active = k;
                    log.push(format!("drawing {k}"));
                    ("", json!({}))
                }
                _ => ("roomdetect", json!({})),
            };
            if !id.is_empty() {
                let ok = t.run(id, p.clone());
                *kinds.entry(format!("in {:?}", t.app.session.layout_space())).or_default() += 1;
                *kinds.entry(format!("{id} {}", if ok { "ok" } else { "no" })).or_default() += 1;
                log.push(format!("{id} {p} {ok}"));
            }
            // Now and then two edits fall in one frame.
            if r.n(4) == 0 {
                continue;
            }
            t.frame(vec![Event::PointerGone]);
            let shown = t.settle();
            t.run("regen", json!({}));
            let want = t.settle();
            if shown != want {
                bad += 1;
                let k = shown.iter().zip(&want).position(|(a, b)| a != b);
                eprintln!("FAIL seed {seed} step {i}: {} / {} shapes, first {k:?}\n{}", shown.len(), want.len(), log.join("\n"));
                if let Some(k) = k {
                    eprintln!("{:.400}\n{:.400}", shown[k], want[k]);
                }
                break;
            }
        }
    }
    assert_eq!(bad, 0);
}

/// The 3D pane closed, a wall undone and another one drawn, the pane opened again.
#[test]
fn the_3d_view_opened_again_shows_the_house_as_it_is() {
    let mut t = T::new();
    t.house();
    t.run("wall", json!({ "points": [[1, 1], [4, 1]], "height": 1.0 }));
    let _ = t.app.run("ui.show3d", json!({ "on": true })).unwrap();
    t.settle();
    let _ = t.app.run("ui.show3d", json!({ "on": false })).unwrap();
    t.settle();
    t.run("undo", json!({}));
    t.settle();
    t.run("wall", json!({ "points": [[1, 5], [4, 5]], "height": 2.0 }));
    t.settle();
    let _ = t.app.run("ui.show3d", json!({ "on": true })).unwrap();
    t.settle();
    let shown = t.app.pane3d.scene().map(|s| {
        (
            s.meshes.len(),
            s.meshes.iter().map(|m| m.positions.len()).sum::<usize>(),
            s.meshes.iter().flat_map(|m| m.positions.iter()).fold([0.0f64; 2], |a, p| [a[0] + f64::from(p[0]), a[1] + f64::from(p[1])]),
        )
    });
    t.app.pane3d.clear_doc();
    t.settle();
    let fresh = t.app.pane3d.scene().map(|s| {
        (
            s.meshes.len(),
            s.meshes.iter().map(|m| m.positions.len()).sum::<usize>(),
            s.meshes.iter().flat_map(|m| m.positions.iter()).fold([0.0f64; 2], |a, p| [a[0] + f64::from(p[0]), a[1] + f64::from(p[1])]),
        )
    });
    assert!(fresh.is_some());
    assert_eq!(shown, fresh, "the pane shows another house");
}
