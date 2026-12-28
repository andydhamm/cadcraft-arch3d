//! The picture view, with a stand-in for the renderer.
#![allow(clippy::unwrap_used, clippy::panic)]

use std::time::Duration;

use cadcraft_doc::arch::{PackItem, PlanPack};
use cadcraft_engine::doc::Drawing;
use cadcraft_engine::{PictureFn, RenderRequest};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;

use super::*;
use crate::Services;

/// Red while it is made; green when done, at the size and samples that were asked for.
fn good(r: &RenderRequest, watch: &mut dyn FnMut(PictureStep) -> bool) -> Result<(), PictureError> {
    let (w, h) = r.size;
    let filled = |c: [u8; 4]| c.repeat((w * h) as usize);
    watch(PictureStep::Samples(1, r.path.spp));
    watch(PictureStep::Image(w, h, &filled([255, 0, 0, 255])));
    // Until the camera's last sample is allowed: `spp` 2 waits to be stopped.
    if r.path.spp == 2 {
        while watch(PictureStep::Samples(1, 2)) {
            std::thread::sleep(Duration::from_millis(2));
        }
        return Err(PictureError::Cancelled);
    }
    watch(PictureStep::Image(w, h, &filled([0, 255, 0, 255])));
    Ok(())
}

/// No graphics card that traces light; the simple picture works.
fn poor(r: &RenderRequest, watch: &mut dyn FnMut(PictureStep) -> bool) -> Result<(), PictureError> {
    if r.final_mode == cadcraft_engine::FinalMode::Path { Err(PictureError::NoCard) } else { good(r, watch) }
}

fn window(make: Option<PictureFn>, spp: u32) -> Harness<'static, CadApp> {
    let mut app = CadApp::new(Session::empty(), Services { picture: make, ..Services::default() });
    app.session.open_drawing(Drawing::new_metric(), "House", None);
    let camera = json!({"name": "Main", "kind": "full", "eye": [9, -9, 2], "target": [0, 0, 1], "size": [64, 36], "spp": spp, "bounces": 6});
    app.session.execute("camera", &camera).unwrap();
    Harness::builder().with_size(egui::vec2(700.0, 500.0)).build_ui_state(
        |ui, app: &mut CadApp| {
            if app.picture.is_shown() {
                body(app, ui);
            } else {
                if let Some(label) = button_label(app)
                    && ui.button(label).clicked()
                {
                    pressed(app, ui.ctx());
                }
                let (session, state) = (&mut app.session, &mut app.picture);
                settings(ui, session, state);
            }
        },
        app,
    )
}

fn click(h: &mut Harness<'static, CadApp>, label: &str) {
    h.get_by_label(label).click();
    h.run_steps(3);
}

fn sees(h: &Harness<'static, CadApp>, text: &str) -> bool {
    h.query_all_by(|n| n.label().is_some_and(|l| l.contains(text)) || n.value().is_some_and(|v| v.contains(text))).next().is_some()
}

fn wait(h: &mut Harness<'static, CadApp>, text: &str) {
    for _ in 0..1000 {
        h.run_steps(1);
        if sees(h, text) {
            return;
        }
        std::thread::sleep(Duration::from_millis(3));
    }
    panic!("{text:?} does not appear");
}

#[test]
fn the_button_makes_the_cameras_picture_and_it_is_saved_in_full_size() {
    let mut h = window(Some(good), 3);
    click(&mut h, "Render This Picture");
    wait(&mut h, "Save PNG");
    assert!(sees(&h, "Picture of Main, 64 x 36"));
    let file = std::env::temp_dir().join(format!("cadcraft-picture-ui-{}.png", std::process::id()));
    let Some(Stage::Made(job)) = &h.state().picture.stage else { panic!("no picture") };
    save(job, &file).unwrap();
    let saved = image::open(&file).unwrap().to_rgba8();
    let _ = std::fs::remove_file(&file);
    assert_eq!((saved.dimensions(), saved.get_pixel(63, 35).0), ((64, 36), [0, 255, 0, 255]));
    click(&mut h, "Close");
    assert!(sees(&h, "Render This Picture"));
}

#[test]
fn a_picture_in_the_making_can_be_put_away_and_cancelled() {
    let mut h = window(Some(good), 2);
    click(&mut h, "Render This Picture");
    wait(&mut h, "1 of 2 samples");
    click(&mut h, "Back to the 3D View");
    assert!(!h.state().picture.is_shown());
    // The plan can be changed meanwhile.
    h.state_mut().session.execute("camera.edit", &json!({"spp": 5})).unwrap();
    click(&mut h, "Show the Picture");
    let Some(Stage::Made(job)) = &h.state().picture.stage else { panic!("no picture") };
    let theirs = Arc::clone(&job.shared);
    click(&mut h, "Cancel");
    assert!(h.state().picture.stage.is_none());
    for _ in 0..1000 {
        if theirs.now().end.is_some() {
            break;
        }
        std::thread::sleep(Duration::from_millis(3));
    }
    assert_eq!(theirs.now().end, Some(Err(PictureError::Cancelled)));
}

#[test]
fn without_a_graphics_card_the_simple_picture_is_offered() {
    let mut h = window(Some(poor), 3);
    click(&mut h, "Render This Picture");
    wait(&mut h, "no graphics card that can make this picture");
    click(&mut h, "Make a Simple Picture");
    wait(&mut h, "Save PNG");
    let mut h = window(None, 3);
    click(&mut h, "Render This Picture");
    assert!(sees(&h, "cannot make pictures") && !sees(&h, "Make a Simple Picture"));
}

#[test]
fn missing_models_are_offered_for_download_first() {
    let mut h = window(Some(good), 3);
    let doc = h.state_mut().session.doc_mut().unwrap();
    let furnishing = cadcraft_doc::arch::Furnishing { item: "g:bench".into(), symbol: "k".into(), size: [1.6, 0.6, 0.8], ..Default::default() };
    doc.arch.push_furnishing(furnishing);
    let item = PackItem { kind: "symbol".into(), size: Some([1.6, 0.6, 0.8]), ..Default::default() };
    doc.arch.packs = vec![PlanPack { name: "garden-set".into(), items: [("g:bench".to_string(), item)].into(), ..Default::default() }];
    doc.touch_arch();
    h.run_steps(1);
    click(&mut h, "Render This Picture");
    assert!(sees(&h, "Some things in this plan are not downloaded yet") && sees(&h, "simple shapes"));
    click(&mut h, "Download First");
    assert!(h.state().catalogs.asks() && !h.state().picture.is_shown());
    click(&mut h, "Render This Picture");
    click(&mut h, "Render Anyway");
    wait(&mut h, "Save PNG");
}

#[test]
fn the_settings_of_a_picture_are_saved_with_the_camera_and_removed() {
    let mut h = window(Some(good), 3);
    let picture = |h: &Harness<'static, CadApp>| h.state().session.doc().unwrap().arch.cameras[0].picture;
    click(&mut h, "Remove from Camera");
    assert!(picture(&h).is_empty() && button_label(h.state()).is_none(), "no settings, no button");
    click(&mut h, "Save with Camera Main");
    let p = picture(&h);
    assert_eq!((p.size, p.spp, p.bounces, p.denoise), (Some([1600, 900]), Some(256), Some(6), Some(DenoiseMode::Learned)));
    assert!(sees(&h, "Render This Picture"));
}

#[test]
fn a_picture_larger_than_a_texture_is_shown_smaller() {
    let rgba: Vec<u8> = (0..10u8 * 6).flat_map(|i| [i, 0, 0, 255]).collect();
    let image = fitting(10, 6, &rgba, 4);
    assert_eq!((image.size, image.pixels[1].r(), image.pixels[4].r()), ([4, 2], 3, 30));
}

/// A plan of somebody else cannot keep the graphics card busy for hours: its samples are capped, and the window says so.
#[test]
fn the_samples_of_a_camera_are_capped_and_the_window_says_so() {
    let mut h = window(Some(good), 60_000);
    click(&mut h, "Render This Picture");
    wait(&mut h, "Save PNG");
    assert!(sees(&h, "The camera asks for more samples than 4096, so the picture is made with 4096."));
    let doc = h.state().session.doc().unwrap();
    let spp = |v: serde_json::Value| cadcraft_engine::picture_request(doc, &v).unwrap().path.spp;
    assert_eq!((spp(json!({"camera": "Main"})), spp(json!({"camera": "Main", "spp": 9000}))), (4096, 9000));
    let mut h = window(Some(good), 300);
    click(&mut h, "Render This Picture");
    wait(&mut h, "Save PNG");
    assert!(!sees(&h, "more samples"));
}
