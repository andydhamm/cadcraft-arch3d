//! The Backdrop tool's File option shows the host's file dialog, once, and enters its answer.
#![allow(clippy::unwrap_used)]

use std::cell::Cell;
use std::rc::Rc;

use cadcraft_engine::doc::arch::Backdrop;
use cadcraft_engine::{Input, Session};
use cadcraft_ui_egui::{CadApp, Services};

fn app(answer: Option<String>) -> (CadApp, Rc<Cell<u32>>) {
    let asked = Rc::new(Cell::new(0));
    let count = Rc::clone(&asked);
    let pick_hdr = move || {
        count.set(count.get() + 1);
        answer.clone()
    };
    let mut app = CadApp::new(Session::new(), Services { pick_hdr: Some(Box::new(pick_hdr)), ..Services::default() });
    app.session.start("backdrop").unwrap();
    app.ask_for_hdr();
    assert_eq!(asked.get(), 0, "not before the tool asks for a file");
    app.session.input(Input::Keyword("File".into())).unwrap();
    (app, asked)
}

#[test]
fn the_file_chosen_becomes_the_backdrop() {
    let dir = std::env::temp_dir().join(format!("cadcraft-backdrop-dialog-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut bytes = b"#?RADIANCE\nFORMAT=32-bit_rle_rgbe\n\n-Y 2 +X 4\n".to_vec();
    bytes.extend([128u8, 128, 128, 129].repeat(8));
    let file = dir.join("dawn.hdr");
    std::fs::write(&file, bytes).unwrap();
    let (mut app, asked) = app(Some(file.to_string_lossy().into()));
    app.ask_for_hdr();
    app.ask_for_hdr();
    assert_eq!(asked.get(), 1);
    assert!(matches!(&app.session.doc().unwrap().arch.backdrop, Some(Backdrop::Hdri { image, .. }) if image == "dawn"));
    assert!(!app.session.prompting());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_cancelled_dialog_leaves_the_name_to_be_typed_and_does_not_come_back() {
    let (mut app, asked) = app(None);
    for _ in 0..3 {
        app.ask_for_hdr();
    }
    assert_eq!(asked.get(), 1);
    assert!(app.session.prompting());
    app.session.input(Input::Cancel).unwrap();
    app.ask_for_hdr();
    assert!(app.session.doc().unwrap().arch.backdrop.is_none());
}
