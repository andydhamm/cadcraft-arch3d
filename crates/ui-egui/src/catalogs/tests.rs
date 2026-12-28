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
    fn get(&self, address: &PackAddress) -> Result<Reply, String> {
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
        self.h.run_steps(3);
    }

    fn sees(&self, text: &str) -> bool {
        self.h.query_all_by(|n| n.label().is_some_and(|l| l.contains(text)) || n.value().is_some_and(|v| v.contains(text))).next().is_some()
    }

    fn click(&mut self, label: &str) {
        self.h.get_by_label(label).click();
        self.h.run_steps(3);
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

/// Input of the control channel, an agent or the guide's player cannot say yes for a person.
#[test]
fn a_program_cannot_press_download() {
    let zip = package();
    let mut w = Window::new("program", Some(zip.clone()));
    w.open(plan(vec![listed("garden-set", &zip)]));
    w.h.state_mut().synthetic.push(egui::Event::Key {
        key: egui::Key::A,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers::default(),
    });
    assert!(w.h.state().catalogs.by_hand());
    assert!(!w.h.state_mut().take_synthetic_batch().is_empty());
    assert!(!w.h.state().catalogs.by_hand(), "the batch is a program's input");
    w.download();
    w.h.run_steps(5);
    assert!(w.sees("Another program pressed Download"));
    assert!(w.h.state().catalogs.asks() && !w.h.state().catalogs.busy());
    assert_eq!(w.asked(), Vec::<String>::new());
    // The same press by a person, a moment later.
    w.h.state_mut().catalogs.program_input = None;
    w.download();
    w.settle();
    assert_eq!(w.asked(), [ADDRESS]);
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
    w.h.run_steps(3);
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
    let zip = package();
    let mut w = Window::new("script", Some(zip.clone()));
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
    w.download();
    w.settle();
    assert_eq!(w.arch().furnishings.len(), 1);
    assert!(w.arch().stand_ins().is_empty(), "it was placed from the catalog");
}
