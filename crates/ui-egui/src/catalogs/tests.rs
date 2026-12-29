//! The question in a window of its own, with a stand-in for the server. No test asks a real host.
#![allow(clippy::unwrap_used, clippy::panic)]

use std::io::{Cursor, Write};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use cadcraft_doc::arch::{Furnishing, MaterialRef, PackItem, Paint};
use cadcraft_engine::Session;
use cadcraft_engine::doc::Drawing;
use cadcraft_engine::library::{Library, LibraryIo, set_library_io};
use cadcraft_packs::{Answer as Reply, Transport};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use sha2::{Digest, Sha256};

use super::*;
use crate::Services;

const ADDRESS: &str = "https://packs.example.com/v1/garden-set.zip";

/// Answers with one file, or with nothing at all, and remembers what it was asked.
struct Server {
    file: Option<Vec<u8>>,
    asked: Mutex<Vec<String>>,
}

impl Transport for Server {
    fn get(&self, address: &PackAddress, _: u64) -> Result<Reply, cadcraft_packs::NoAnswer> {
        self.asked.lock().unwrap().push(address.as_str().to_string());
        let Some(file) = self.file.clone() else {
            std::thread::sleep(Duration::from_secs(3));
            return Err("no answer".into());
        };
        Ok(Reply { status: 200, location: None, length: Some(file.len() as u64), body: Box::new(Cursor::new(file)) })
    }
}

/// A model of the sample set.
fn model() -> &'static [u8] {
    cadcraft_io::library::sample_files().iter().find(|(name, _)| name.ends_with(".glb")).map(|(_, b)| *b).unwrap()
}

fn package() -> Vec<u8> {
    let item = |id: &str, category: &str, file: &str| json!({"id": id, "name": id, "category": category, "symbolType": "chair", "file": file, "licence": "CC0-1.0", "source": "own work"});
    let list =
        json!({"version": 1, "name": "garden-set", "items": [item("g:bench", "Furniture", "bench.glb"), item("g:slate", "Materials", "slate.png")]});
    let png = cadcraft_io::png::encode_rgba8(1, 1, &[90, 100, 110, 255]).unwrap();
    let mut z = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for (name, data) in [("catalog.json", list.to_string().as_bytes()), ("bench.glb", model()), ("slate.png", &png)] {
        z.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
        z.write_all(data).unwrap();
    }
    z.finish().unwrap().into_inner()
}

fn listed(name: &str, zip: &[u8]) -> PlanPack {
    let item = |kind: &str| PackItem { kind: kind.into(), size: Some([1.6, 0.6, 0.8]), color: "#5a646e".into(), ..Default::default() };
    PlanPack {
        name: name.into(),
        version: "1.2".into(),
        address: ADDRESS.into(),
        bytes: zip.len() as u64,
        sha256: Sha256::digest(zip).iter().map(|b| format!("{b:02x}")).collect(),
        license: "CC0-1.0, CC-BY-4.0".into(),
        items: [("g:bench".to_string(), item("symbol")), ("g:slate".to_string(), item("material"))].into(),
        ..Default::default()
    }
}

/// A plan with two benches and a slate wall, without the package.
fn plan(packs: Vec<PlanPack>) -> Drawing {
    let mut d = Drawing::new_metric();
    for x in [1.0, 4.0] {
        d.arch.push_furnishing(Furnishing { item: "g:bench".into(), symbol: "k".into(), at: [x, 1.0], size: [1.6, 0.6, 0.8], ..Default::default() });
    }
    let slate = Paint { material: Some(MaterialRef::Item("g:slate".into())), ..Default::default() };
    d.arch.paints.insert("wall/w0/left".into(), slate);
    d.arch.packs = packs;
    d.touch_arch();
    d
}

struct Window {
    h: Harness<'static, CadApp>,
    server: Arc<Server>,
    dir: PathBuf,
}

impl Drop for Window {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

impl Window {
    fn new(name: &str, file: Option<Vec<u8>>) -> Window {
        set_library_io(LibraryIo {
            read_glb: cadcraft_io::gltf_read::read_glb,
            read_image: cadcraft_io::image_read::read_image,
            encode_png: |img| cadcraft_io::png::encode_rgba8(img.width, img.height, &img.rgba).unwrap_or_default(),
            sample: cadcraft_io::library::sample_files,
        });
        let dir = std::env::temp_dir().join(format!("cadcraft-catalogs-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let server = Arc::new(Server { file, asked: Mutex::new(Vec::new()) });
        let mut app = CadApp::new(Session::empty(), Services { packs: Some(Arc::clone(&server) as _), ..Services::default() });
        app.session.library = Library::with_user_dir(Some(dir.join("library")));
        let h = Harness::builder().with_size(egui::vec2(1000.0, 800.0)).build_ui_state(
            |ui, app: &mut CadApp| {
                let ctx = ui.ctx().clone();
                tick(app, &ctx);
                show(app, &ctx);
                if app.ui.dialog.as_deref() == Some(DIALOG) {
                    dialog(app, &ctx, &mut true);
                }
            },
            app,
        );
        Window { h, server, dir }
    }

    fn open(&mut self, d: Drawing) {
        self.h.state_mut().session.open_drawing(d, "Garden plan", None);
        self.ripen();
    }

    /// Until the question that is up can be answered.
    fn ripen(&mut self) {
        self.h.run_steps(10);
    }

    fn sees(&self, text: &str) -> bool {
        self.h.query_all_by(|n| n.label().is_some_and(|l| l.contains(text)) || n.value().is_some_and(|v| v.contains(text))).next().is_some()
    }

    fn click(&mut self, label: &str) {
        self.h.get_by_label(label).click();
        self.h.run_steps(3);
        self.ripen();
    }

    fn asked(&self) -> Vec<String> {
        self.server.asked.lock().unwrap().clone()
    }

    fn arch(&self) -> &cadcraft_doc::arch::ArchModel {
        &self.h.state().session.doc().unwrap().arch
    }

    /// Frames until nothing is downloaded or read any more.
    fn settle(&mut self) {
        for _ in 0..1000 {
            self.h.run_steps(1);
            if !self.h.state().catalogs.busy() {
                // What is said of it takes a frame to measure and one to show.
                self.h.run_steps(3);
                return;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("the download does not end");
    }

    /// The button that downloads: it names the size.
    fn download(&mut self) {
        self.h.get_by(|n| n.role() == egui::accesskit::Role::Button && n.label().is_some_and(|l| l.starts_with("Download "))).click();
        // A question that follows takes a frame to measure and one to show.
        self.h.run_steps(4);
        self.ripen();
    }
}

#[test]
fn the_question_says_all_there_is_to_know_and_asks_nobody_before_the_answer() {
    let zip = package();
    let mut w = Window::new("asks", Some(zip.clone()));
    w.open(plan(vec![listed("garden-set", &zip)]));
    for text in [
        "Garden plan uses things you do not have yet",
        "plain shapes of the right size",
        "garden-set 1.2",
        "3 things in this plan come from it",
        "Nothing is downloaded until you press Download.",
        "packs.example.com",
        "CC0-1.0, CC-BY-4.0",
        ADDRESS,
    ] {
        assert!(w.sees(text), "the question does not say {text:?}");
    }
    assert!(w.sees(&size_text(zip.len() as u64)));
    w.h.run_steps(5);
    assert_eq!(w.asked(), Vec::<String>::new());
    assert_eq!(w.arch().stand_ins().len(), 2, "the plan is open with its stand-ins");
    w.click("Not Now");
    w.h.run_steps(5);
    assert!(!w.h.state().catalogs.asks());
    assert_eq!(w.asked(), Vec::<String>::new());
}

#[test]
fn a_download_puts_the_real_things_in_place_without_reopening() {
    let zip = package();
    let mut w = Window::new("downloads", Some(zip.clone()));
    w.open(plan(vec![listed("garden-set", &zip)]));
    let revision = w.h.state().session.doc().unwrap().arch_revision;
    w.download();
    w.settle();
    assert_eq!(w.asked(), [ADDRESS]);
    assert!(w.arch().stand_ins().is_empty(), "{:?}", w.h.state().catalogs.outcome);
    assert!(w.arch().furnishings.iter().all(|f| w.arch().symbols.contains_key(&f.symbol)));
    let app = w.h.state();
    assert!(app.session.doc().unwrap().arch_revision > revision, "the 3D view builds it again");
    assert!(!app.session.state().unwrap().is_dirty(), "nobody edited the plan");
    assert!(w.sees("garden-set is downloaded. You can use its 2 things in all your plans."));
    w.click("Close");
    // The same plan again: nothing to ask.
    w.open(plan(vec![listed("garden-set", &zip)]));
    w.settle();
    assert!(!w.h.state().catalogs.asks() && w.arch().stand_ins().is_empty());
}

/// The whole program, driven as an agent drives it: requests over the control channel, input in batches.
struct Agent {
    app: CadApp,
    ctx: egui::Context,
    tx: std::sync::mpsc::Sender<crate::control::ControlRequest>,
    server: Arc<Server>,
    /// The answers it waits for: a request nobody waits for is not carried out.
    waits: Vec<crate::control::PendingReply>,
    time: f64,
    /// How long another command holds up each frame, after its input was read.
    held_up: Duration,
    dir: PathBuf,
}

impl Drop for Agent {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

impl Agent {
    fn new(name: &str) -> Agent {
        // For the readers it installs.
        drop(Window::new(name, None));
        let dir = std::env::temp_dir().join(format!("cadcraft-catalogs-{name}-agent-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let server = Arc::new(Server { file: Some(package()), asked: Mutex::new(Vec::new()) });
        let (tx, rx) = std::sync::mpsc::channel();
        let mut app = CadApp::new(Session::empty(), Services { packs: Some(Arc::clone(&server) as _), ..Services::default() }).with_control(rx);
        app.session.library = Library::with_user_dir(Some(dir.join("library")));
        let ctx = egui::Context::default();
        crate::framework::install_headless(&ctx);
        crate::a11y_tree::want(&ctx, true);
        Agent { app, ctx, tx, server, waits: Vec::new(), time: 0.0, held_up: Duration::ZERO, dir }
    }

    /// A frame `dt` seconds after the last one, with these events of the computer.
    fn frame(&mut self, dt: f64, person: Vec<egui::Event>) {
        self.time += dt;
        let screen_rect = Some(egui::Rect::from_min_size(egui::Pos2::ZERO, vec2(1280.0, 800.0)));
        let mut raw = egui::RawInput { screen_rect, time: Some(self.time), focused: true, events: person, ..Default::default() };
        let (app, ctx) = (&mut self.app, self.ctx.clone());
        app.raw_input_hook(&ctx, &mut raw);
        std::thread::sleep(self.held_up);
        let mut out = ctx.run_ui(raw, |ui| {
            app.logic(ui.ctx());
            app.ui(ui);
        });
        out.textures_delta.clear();
    }

    fn frames(&mut self, n: usize) {
        (0..n).for_each(|_| self.frame(0.1, Vec::new()));
    }

    fn send(&mut self, method: &str, p: Value) {
        let (request, reply) = crate::control::ControlRequest::new(method, p);
        self.waits.push(reply);
        self.tx.send(request).unwrap();
    }

    /// Open the plan and wait until its question can be answered; the middle of the Download button.
    fn up(&mut self) -> egui::Pos2 {
        let zip = package();
        self.app.session.open_drawing(plan(vec![listed("garden-set", &zip)]), "Garden plan", None);
        self.frames(12);
        self.button("Download 1 file from packs.example.com")
    }

    fn button(&self, label: &str) -> egui::Pos2 {
        let all = crate::a11y_tree::elements(&self.ctx, None, usize::MAX);
        let found = all.iter().find(|e| e.label.starts_with(label));
        found.unwrap_or_else(|| panic!("no {label:?}")).rect.center()
    }

    fn asked(&mut self) -> usize {
        for _ in 0..200 {
            self.frames(1);
            if !self.app.catalogs.busy() {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        self.server.asked.lock().unwrap().len()
    }

    fn note(&self) -> bool {
        self.app.catalogs.question.as_ref().is_some_and(|q| q.note)
    }
}

fn press(pos: egui::Pos2, pressed: bool) -> egui::Event {
    egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() }
}

fn key(key: egui::Key) -> Vec<egui::Event> {
    let event = |pressed| egui::Event::Key { key, physical_key: None, pressed, repeat: false, modifiers: Default::default() };
    vec![event(true), event(false)]
}

/// Input of the control channel, an agent or the guide's player cannot say yes for a person, however much time passes
/// between its frames.
#[test]
fn a_program_cannot_press_download() {
    let mut a = Agent::new("program");
    a.up();
    // At once, and with frames that a slow command of the agent holds up.
    for held_up in [0, 1200] {
        a.app.catalogs.question.as_mut().unwrap().note = false;
        a.frames(12);
        let at = a.button("Download 1 file");
        a.held_up = Duration::from_millis(held_up);
        a.send("ui.click", json!({"x": at.x, "y": at.y}));
        for _ in 0..6 {
            a.frame(0.3, Vec::new());
        }
        a.held_up = Duration::ZERO;
        assert!(a.app.catalogs.asks() && a.note(), "{held_up}: the question stays and says why");
        assert_eq!(a.asked(), 0, "{held_up}");
        // Beside the clicks of a person that miss the button.
        a.send("ui.click", json!({"x": at.x, "y": at.y}));
        for _ in 0..8 {
            a.frame(0.3, vec![press(egui::pos2(5.0, 795.0), true), press(egui::pos2(5.0, 795.0), false)]);
        }
        assert_eq!(a.asked(), 0, "{held_up}: a person's click elsewhere");
    }
    // The same press by a person.
    let at = a.button("Download 1 file");
    a.frames(12);
    a.frame(0.1, vec![egui::Event::PointerMoved(at), press(at, true)]);
    a.frame(0.1, vec![press(at, false)]);
    assert_eq!(a.asked(), 1);
}

/// Half of a click each: a program's press with a person's release, and the other way round, is nobody's.
#[test]
fn a_click_is_a_persons_from_beginning_to_end() {
    for program_first in [true, false] {
        let mut a = Agent::new(if program_first { "half-first" } else { "half-last" });
        let at = a.up();
        a.frame(0.1, vec![egui::Event::PointerMoved(at)]);
        for theirs in [program_first, !program_first] {
            let event = press(at, theirs == program_first);
            if theirs {
                a.app.synthetic.push(event);
                a.frame(0.3, Vec::new());
            } else {
                a.frame(0.3, vec![event]);
            }
        }
        a.frames(3);
        assert_eq!(a.asked(), 0, "program first: {program_first}");
    }
}

/// A program can put the keyboard on a button; a person's next Enter is not meant for it.
#[test]
fn a_persons_enter_does_not_press_what_a_program_focused() {
    for tabs in 1..8 {
        let mut a = Agent::new(&format!("focus-{tabs}"));
        a.up();
        for _ in 0..tabs {
            a.send("ui.key", json!({"key": "tab"}));
            a.frame(1.0, Vec::new());
            a.frame(1.0, Vec::new());
        }
        a.frame(2.0, key(egui::Key::Enter));
        a.frame(0.1, key(egui::Key::Space));
        a.frames(2);
        assert_eq!(a.asked(), 0, "{tabs}");
    }
    // A person's screen reader presses it.
    let mut a = Agent::new("reader");
    a.up();
    let all = crate::a11y_tree::elements(&a.ctx, None, usize::MAX);
    let id = all.iter().find(|e| e.label.starts_with("Download 1 file")).unwrap().id;
    let click = || {
        let target_node = egui::accesskit::NodeId(id);
        let action = egui::accesskit::Action::Click;
        egui::Event::AccessKitActionRequest(egui::accesskit::ActionRequest {
            action,
            target_tree: egui::accesskit::TreeId::ROOT,
            target_node,
            data: None,
        })
    };
    a.app.synthetic.push(click());
    a.frames(5);
    assert_eq!(a.asked(), 0, "and a program that asks as one does not");
    a.frames(12);
    a.frame(0.1, vec![click()]);
    assert_eq!(a.asked(), 1);
}

/// The ways in that are not a press on a button: the wheel over the tabs and the drawing, a zoom with Shift and a drag, keys
/// with commands of a routine. While it asks they do nothing, whoever makes them, and none of them is an answer.
#[test]
fn the_wheel_a_drag_and_shortcuts_do_nothing_while_it_asks() {
    let mut a = Agent::new("ways-in");
    a.app.session.open_drawing(Drawing::new_metric(), "Other", None);
    a.frames(3);
    let other = a.app.session.active;
    a.up();
    let plan = a.app.session.active;
    let tab = a.button("Other");
    a.app.session.cmdline("(defun c:zap () (setq zapped 1) (princ))").unwrap();
    a.app.ui.shortcuts.insert("c:zap".into(), "Ctrl+Shift+J".into());
    let shift = egui::Modifiers::SHIFT;
    let wheel = |delta: f32| egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Line,
        delta: vec2(0.0, delta),
        source: egui::MouseWheelSource::Wheel,
        phase: egui::TouchPhase::Move,
        modifiers: egui::Modifiers::NONE,
    };
    let button = |pos, pressed| egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: shift };
    let (from, to) = (egui::pos2(300.0, 500.0), egui::pos2(300.0, 300.0));
    let keys = egui::Modifiers { ctrl: true, command: true, ..shift };
    let j = |pressed| egui::Event::Key { key: egui::Key::J, physical_key: None, pressed, repeat: false, modifiers: keys };
    let steps = [
        vec![egui::Event::PointerMoved(tab)],
        vec![wheel(1.0)],
        vec![wheel(-1.0)],
        vec![wheel(1.0)],
        vec![egui::Event::ModifiersChanged(shift), egui::Event::PointerMoved(from)],
        vec![button(from, true)],
        vec![egui::Event::PointerMoved(to)],
        vec![button(to, false)],
        vec![j(true)],
        vec![j(false), egui::Event::ModifiersChanged(egui::Modifiers::NONE)],
        vec![egui::Event::Text("zap".into())],
        key(egui::Key::Enter),
    ];
    for program in [false, true] {
        for events in &steps {
            if program {
                a.app.synthetic.extend(events.iter().cloned());
                a.frames(4);
            } else {
                a.frame(0.1, events.clone());
                assert_eq!(a.app.session.active, plan, "{events:?}");
            }
        }
        a.frames(3);
        assert_eq!(a.app.session.active, plan);
        assert!(a.app.catalogs.asks() && a.asked() == 0, "by a program: {program}");
        assert!(a.app.session.lisp_var("ZAPPED").is_nil(), "the routine did not run");
    }
    // With the question gone the key runs the routine and the wheel changes the drawing again.
    a.frames(12);
    let not_now = a.button("Not Now");
    a.frame(0.1, vec![egui::Event::PointerMoved(not_now), press(not_now, true)]);
    a.frame(0.1, vec![press(not_now, false)]);
    a.frames(3);
    assert!(!a.app.catalogs.asks());
    a.frame(0.1, vec![j(true)]);
    a.frame(0.1, vec![j(false)]);
    assert!(!a.app.session.lisp_var("ZAPPED").is_nil());
    let tab = a.button("Other");
    a.frame(0.1, vec![egui::Event::PointerMoved(tab)]);
    a.frame(0.1, vec![wheel(1.0)]);
    a.frames(2);
    assert_eq!(a.app.session.active, other);
}

/// The wish not to be asked, the ticks and Not Now of a waiting script are a person's too.
#[test]
fn a_program_ticks_nothing_and_releases_no_script() {
    let mut a = Agent::new("ticks");
    a.up();
    for label in ["Do not ask again for this plan", "garden-set 1.2"] {
        let at = a.button(label);
        a.send("ui.click", json!({"x": at.x, "y": at.y}));
        for _ in 0..8 {
            a.frame(0.3, Vec::new());
        }
        let q = a.app.catalogs.question.as_ref().unwrap();
        assert_eq!((q.ask_again, q.rows[0].chosen, q.note), (true, true, true), "{label} at {at:?}");
    }
    let q = a.app.catalogs.question.as_mut().unwrap();
    q.script = Some(HeldScript { name: "a.scr".into(), text: "library.pack.delete {\"name\": \"garden-set\"}\n".into(), missing: Vec::new() });
    a.frames(12);
    let at = a.button("Not Now");
    a.send("ui.click", json!({"x": at.x, "y": at.y}));
    a.send("ui.key", json!({"key": "escape"}));
    for _ in 0..12 {
        a.frame(0.3, Vec::new());
    }
    assert!(a.app.catalogs.asks() && a.app.session.doc().unwrap().arch.packs.len() == 1, "the script has not run");
    // Without a script anybody may put the question away.
    a.app.catalogs.question.as_mut().unwrap().script = None;
    a.frames(12);
    let at = a.button("Not Now");
    a.send("ui.click", json!({"x": at.x, "y": at.y}));
    a.frames(8);
    assert!(!a.app.catalogs.asks());
}

/// A click that was on its way when the question came up, or when something in it moved, does nothing.
#[test]
fn a_question_takes_no_answer_in_its_first_moment() {
    let mut probe = Agent::new("moment-probe");
    let at = probe.up();
    let zip = package();
    // Quickly after it, and after a frame that took seconds, in which the click was made.
    for dt in [0.02, 4.0] {
        let mut a = Agent::new("moment");
        a.frames(5);
        a.app.session.open_drawing(plan(vec![listed("garden-set", &zip)]), "Garden plan", None);
        a.frame(0.02, vec![egui::Event::PointerMoved(at)]);
        a.frame(dt, vec![press(at, true), press(at, false)]);
        a.frames(20);
        assert_eq!(a.asked(), 0, "{dt}");
        // The press before it is ready and the release after it are no click either.
        a.app.catalogs.gate = Gate::default();
        a.frame(0.1, vec![press(at, true)]);
        a.frames(12);
        a.frame(0.1, vec![press(at, false)]);
        assert_eq!(a.asked(), 0, "{dt}: pressed too early");
        a.frames(12);
        a.frame(0.1, vec![press(at, true)]);
        a.frame(0.1, vec![press(at, false)]);
        assert_eq!(a.asked(), 1, "{dt}: and then it can be answered");
    }
}

/// An agent held to a folder gets no script put aside: it would run when nothing holds it any more.
#[test]
fn a_script_of_a_confined_agent_is_not_held() {
    use cadcraft_engine::file_access::{AutomationRoots, confine};
    let mut w = Window::new("confined", None);
    std::fs::create_dir_all(w.dir.join("allowed")).unwrap();
    let (allowed, outside) = (w.dir.join("allowed"), w.dir.join("outside.txt"));
    let roots = AutomationRoots::with_roots(&[&allowed], &[&allowed]).unwrap().unwrap();
    let entry = serde_json::to_value(listed("garden-set", &package())).unwrap();
    let file = allowed.join("a.scr");
    std::fs::write(&file, format!("library.pack {entry}\nsaveas {}\n", json!({"path": outside.to_string_lossy()}))).unwrap();
    let app = w.h.state_mut();
    app.session.new_drawing(true);
    confine(Some(&roots), || {
        app.start("script");
        app.cmdline(&file.to_string_lossy());
    });
    assert!(app.session.take_held_script().is_none(), "it ran at once, inside the folder");
    assert_eq!(app.session.doc().unwrap().arch.packs.len(), 1);
    w.h.run_steps(5);
    assert!(!outside.exists());
}

/// Every row can be reached, the button says what all of them are, and a long address hides none of them.
#[test]
fn a_question_with_many_catalogs_hides_none() {
    let zip = package();
    let mut w = Window::new("many", Some(zip.clone()));
    let long = format!("https://packs.example.com/a.zip?{}", "x".repeat(1500));
    let mut packs = Vec::new();
    for (i, address) in
        [long.as_str(), "https://b.example.net/b.zip", "https://b.example.net/c.zip", "https://d.example.org/d.zip"].into_iter().enumerate()
    {
        let id = format!("p{i}:thing");
        let items = [(id, PackItem { kind: "symbol".into(), ..Default::default() })].into();
        packs.push(PlanPack { name: format!("set-{i}"), address: address.into(), items, ..listed("x", &zip) });
    }
    let mut d = plan(packs);
    for i in 0..4 {
        d.arch.push_furnishing(Furnishing { item: format!("p{i}:thing"), symbol: "gone".into(), size: [1.0; 3], ..Default::default() });
    }
    w.h.state_mut().session.open_drawing(d, &"A plan with a very long name ".repeat(4), None);
    w.ripen();
    let q = w.h.state_mut().catalogs.question.as_mut().unwrap();
    // As high as it gets.
    (q.by_program, q.note) = (true, true);
    w.ripen();
    assert!(w.sees("Download 4 files from 3 websites,"));
    assert!(w.sees("The files come from b.example.net, d.example.org, packs.example.com."));
    let shown = shown_address(&PackAddress::parse(&long).unwrap());
    assert!(shown.starts_with("https://packs.example.com/a.zip?xxx") && shown.contains('…') && shown.len() < 130, "{shown}");
    assert!(w.sees(&shown));
    for size in [vec2(1000.0, 800.0), vec2(640.0, 480.0)] {
        w.h.set_size(size);
        w.h.run_steps(5);
        let screen = w.h.ctx.content_rect();
        let button = w.h.get_by(|n| n.label().is_some_and(|l| l.starts_with("Download 4 files"))).rect();
        assert!(screen.contains_rect(button), "{button:?} in {screen:?}");
        // What to know before pressing it is always there.
        let warning = w.h.query_all_by(|n| n.value().is_some_and(|l| l.starts_with("The check shows that it is the file"))).next().unwrap().rect();
        assert!(screen.contains_rect(warning) && warning.bottom() <= button.top(), "{warning:?} in {screen:?}");
    }
}

/// Without a way to the website the window says what to do, and nothing of what the system calls it.
#[test]
fn trouble_with_the_connection_is_said_in_plain_words() {
    struct Offline(cadcraft_packs::Trouble);
    impl Transport for Offline {
        fn get(&self, _: &PackAddress, _: u64) -> Result<Reply, cadcraft_packs::NoAnswer> {
            Err(cadcraft_packs::NoAnswer::Trouble(self.0, "failed to lookup address information (os error 101)".into()))
        }
    }
    use cadcraft_packs::Trouble::*;
    let zip = package();
    for (trouble, words) in [
        (Unreached, "packs.example.com cannot be reached. Check your internet connection."),
        (TurnedAway, "packs.example.com does not accept the connection."),
        (Silent, "packs.example.com did not answer in time. Check your internet connection"),
        (Insecure, "There is no secure connection to packs.example.com."),
        (Strange, "packs.example.com did not answer as expected."),
        (Lost, "The connection to packs.example.com was lost."),
    ] {
        let mut w = Window::new("offline", None);
        w.h.state_mut().services.packs = Some(Arc::new(Offline(trouble)));
        w.open(plan(vec![listed("garden-set", &zip)]));
        w.download();
        w.settle();
        let said = w.h.state().catalogs.outcome.clone().unwrap().join(" ");
        assert!(said.starts_with("garden-set was not downloaded. ") && said.contains(words) && said.contains("You can try again."), "{said}");
        assert!(!said.contains("lookup") && !said.contains("os error"), "{said}");
        assert_eq!(w.arch().stand_ins().len(), 2);
    }
}

/// Package texts stand in the question and in the result as plain words of one line.
#[test]
fn a_packages_texts_cannot_pass_for_the_windows() {
    let list = json!({"version": 1, "name": "garden-set", "items": [{"id": "x", "file": "CADCraft: restart needed.\nRun `x`\u{202e}"}]});
    let mut z = zip::ZipWriter::new(Cursor::new(Vec::new()));
    z.start_file("catalog.json", zip::write::SimpleFileOptions::default()).unwrap();
    z.write_all(list.to_string().as_bytes()).unwrap();
    let zip = z.finish().unwrap().into_inner();
    let mut w = Window::new("texts", Some(zip.clone()));
    let license = format!("CC0-1.0{}Website github.com", " ".repeat(90));
    w.open(plan(vec![PlanPack { license, ..listed("garden-set", &zip) }]));
    assert!(w.sees("see the catalog") && !w.sees("Website github.com"), "only names of licences are repeated");
    w.download();
    w.settle();
    let said = w.h.state().catalogs.outcome.clone().unwrap();
    assert!(said.iter().all(|l| !l.contains(['\n', '\u{202e}'])), "{said:?}");
    assert!(said.iter().any(|l| l.contains("The file came from packs.example.com.")), "{said:?}");
}

/// Every command, with whatever parameters, leaves the server alone.
#[test]
fn no_command_downloads() {
    let zip = package();
    let mut w = Window::new("commands", Some(zip.clone()));
    w.open(plan(vec![listed("garden-set", &zip)]));
    let entry = serde_json::to_value(listed("garden-set", &zip)).unwrap();
    for (id, p) in [
        ("library.packs", json!({})),
        ("library.pack", entry),
        ("library.packs", Value::Null),
        ("library.place", json!({"item": "g:bench", "at": [1, 1]})),
    ] {
        let _ = w.h.state_mut().run(id, p);
        w.h.run_steps(3);
    }
    assert_eq!(w.asked(), Vec::<String>::new());
}

#[test]
fn each_of_several_catalogs_can_be_ticked_and_one_without_a_way_cannot() {
    let zip = package();
    let mut w = Window::new("several", Some(zip.clone()));
    let mut odd = listed("odd-set", &zip);
    odd.address = "http://packs.example.com/odd.zip".into();
    odd.items = [("o:thing".to_string(), PackItem { kind: "symbol".into(), ..Default::default() })].into();
    let long = PlanPack {
        name: "a".repeat(64),
        version: "9".repeat(32),
        license: "L".repeat(200),
        address: format!("https://{}.example.com/{}", "very-long-name-of-a-host".repeat(2), "x".repeat(400)),
        items: [("l:thing".to_string(), PackItem { kind: "symbol".into(), ..Default::default() })].into(),
        ..listed("x", &zip)
    };
    let unused = PlanPack { items: Default::default(), ..listed("unused-set", &zip) };
    let mut d = plan(vec![listed("garden-set", &zip), odd, long, unused]);
    for id in ["o:thing", "l:thing"] {
        d.arch.push_furnishing(Furnishing { item: id.into(), symbol: id.into(), at: [2.0, 3.0], size: [1.0; 3], ..Default::default() });
    }
    w.open(d);
    assert!(!w.sees("unused-set"), "nothing here needs it");
    assert!(w.sees("It cannot be downloaded: the address does not start with https://."));
    let boxes = |w: &Window| w.h.query_all_by_role(egui::accesskit::Role::CheckBox).count();
    assert_eq!(boxes(&w), 3, "two catalogs and the wish not to be asked");
    let screen = w.h.ctx.content_rect();
    for node in w.h.query_all_by(|n| n.label().is_some()) {
        assert!(node.rect().right() <= screen.right() && node.rect().left() >= screen.left(), "{:?} runs out of the window", node.rect());
    }
    w.click(&format!("{} {}", "a".repeat(64), "9".repeat(32)));
    w.download();
    w.settle();
    assert_eq!(w.asked(), [ADDRESS], "only the ticked one");
}

#[test]
fn another_catalog_of_the_name_goes_only_after_a_question_of_its_own() {
    let zip = package();
    let mut w = Window::new("replaces", Some(zip.clone()));
    let mine = w.dir.join("mine");
    std::fs::create_dir_all(&mine).unwrap();
    let list = json!({"version": 1, "name": "garden-set", "items": [
        {"id": "g:stool", "name": "Stool", "category": "Furniture", "file": "stool.glb", "licence": "CC0-1.0", "source": "own work"}]});
    std::fs::write(mine.join("catalog.json"), list.to_string()).unwrap();
    std::fs::write(mine.join("stool.glb"), model()).unwrap();
    w.h.state_mut().session.library.install(&mine).unwrap();
    w.open(plan(vec![listed("garden-set", &zip)]));
    assert!(w.sees("You already have a different catalog with this name"));
    w.click("garden-set 1.2");
    w.download();
    assert!(w.sees("Replace your catalog garden-set?") && w.sees("a folder, or an unknown address"));
    w.click("Keep Mine");
    w.h.run_steps(3);
    assert!(!w.h.state().catalogs.asks());
    assert!(w.h.state().session.library.item("g:stool").is_some());
    assert_eq!(w.asked(), Vec::<String>::new());

    assert!(ask(w.h.state_mut(), true));
    w.ripen();
    w.click("garden-set 1.2");
    w.download();
    w.click("Replace");
    w.settle();
    let library = &w.h.state().session.library;
    assert_eq!(w.asked(), [ADDRESS], "{:?}", w.h.state().catalogs.outcome);
    assert!(library.item("g:stool").is_none() && library.item("g:bench").is_some());
}

#[test]
fn a_wish_not_to_be_asked_holds_for_that_plan_and_is_kept() {
    let zip = package();
    let mut w = Window::new("quiet", Some(zip.clone()));
    w.open(plan(vec![listed("garden-set", &zip)]));
    w.click("Do not ask again for this plan");
    w.click("Not Now");
    assert_eq!(w.h.state().catalogs.quiet.len(), 1);
    let kept = w.h.state().prefs_json();
    let mut next = Window::new("quiet-next", Some(zip.clone()));
    next.h.state_mut().load_prefs(&kept);
    next.open(plan(vec![listed("garden-set", &zip)]));
    assert!(!next.h.state().catalogs.asks());
    let other = PlanPack { sha256: "cd".repeat(32), ..listed("garden-set", &zip) };
    next.open(plan(vec![other]));
    assert!(next.h.state().catalogs.asks(), "another package is another question");
    next.click("Not Now");
    // The list still offers it.
    next.h.state_mut().ui.dialog = Some(DIALOG.into());
    next.h.run_steps(3);
    next.click("Download...");
    assert!(next.h.state().catalogs.asks());
}

#[test]
fn a_cancel_ends_a_download_and_keeps_nothing() {
    let zip = package();
    let mut w = Window::new("cancels", None);
    w.open(plan(vec![listed("garden-set", &zip)]));
    w.download();
    assert!(w.sees("Downloading garden-set"));
    assert!(!w.h.state().shows_modal(), "the plan can be worked on meanwhile");
    w.click("Cancel");
    w.settle();
    assert!(w.sees("You cancelled the download of garden-set"));
    let left = std::fs::read_dir(w.dir.join("library/installed")).map(Iterator::count).unwrap_or_default();
    assert_eq!(left, 0);
    assert_eq!(w.arch().stand_ins().len(), 2);
}

/// A plan opened while a download goes on is asked about after it, and not when that brought what it needs.
#[test]
fn a_plan_opened_during_a_download_waits_its_turn() {
    let zip = package();
    let mut w = Window::new("turns", None);
    w.open(plan(vec![listed("garden-set", &zip)]));
    w.download();
    let other = PlanPack { name: "other-set".into(), ..listed("garden-set", &zip) };
    w.open(plan(vec![other]));
    assert!(w.h.state().catalogs.downloads() && !w.h.state().catalogs.asks());
    w.click("Cancel");
    w.settle();
    assert!(w.h.state().catalogs.asks() && w.sees("other-set 1.2"));
}

#[test]
fn a_failed_download_says_why_and_the_plan_stays_as_it_is() {
    let zip = package();
    let mut changed = zip.clone();
    *changed.last_mut().unwrap() ^= 1;
    let mut w = Window::new("fails", Some(changed));
    w.open(plan(vec![listed("garden-set", &zip)]));
    w.download();
    w.settle();
    assert!(w.sees("garden-set was not downloaded") && w.sees("checksum"));
    assert!(w.sees("Ask the person who made the plan"), "it says what to do");
    assert_eq!(w.arch().stand_ins().len(), 2);
}

#[test]
fn a_build_that_cannot_download_says_so() {
    let zip = package();
    let mut w = Window::new("cannot", None);
    w.h.state_mut().services.packs = None;
    w.open(plan(vec![listed("garden-set", &zip)]));
    assert!(w.sees("cannot download catalogs"));
    assert!(w.h.query_by(|n| n.role() == egui::accesskit::Role::Button && n.label().is_some_and(|l| l.starts_with("Download"))).is_none());
    w.click("Close");
    assert!(!w.h.state().catalogs.asks());
}

#[test]
fn a_script_waits_for_the_answer_and_runs_after_it() {
    let mut w = with_a_script("script");
    w.download();
    w.settle();
    assert_eq!(w.arch().furnishings.len(), 1);
    assert!(w.arch().stand_ins().is_empty(), "it was placed from the catalog");
}

/// Not Now for a script is the answer for the drawing it makes too, and only for the catalogs it was about.
#[test]
fn a_drawing_of_a_script_is_not_asked_about_again() {
    let mut w = with_a_script("script-once");
    w.ripen();
    w.click("Not Now");
    w.settle();
    assert_eq!(w.arch().stand_ins().len(), 1, "it ran, with plain shapes");
    assert!(!w.h.state().catalogs.asks());
    // Another plan with the same catalog is another question.
    let zip = package();
    w.open(plan(vec![listed("garden-set", &zip)]));
    assert!(w.h.state().catalogs.asks());
}

/// A window whose question holds a script that lists the catalog and places something of it.
fn with_a_script(name: &str) -> Window {
    let zip = package();
    let mut w = Window::new(name, Some(zip.clone()));
    w.h.state_mut().session.new_drawing(true);
    let entry = serde_json::to_value(listed("garden-set", &zip)).unwrap();
    std::fs::create_dir_all(&w.dir).unwrap();
    let file = w.dir.join("garden.scr");
    std::fs::write(&file, format!("library.pack {entry}\nlibrary.place {{\"item\": \"g:bench\", \"at\": [1, 1]}}\n")).unwrap();
    let app = w.h.state_mut();
    app.start("script");
    app.cmdline(&file.to_string_lossy());
    w.h.run_steps(3);
    assert!(w.sees("garden.scr uses things") && w.sees("The script starts after you answer"));
    assert!(w.arch().furnishings.is_empty());
    w
}
