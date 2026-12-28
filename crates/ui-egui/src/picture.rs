//! Render This Picture: the picture a saved camera describes (its size, samples, bounces and denoiser), made beside
//! the window on a thread of its own by the function behind `render`, so it is the picture `render` writes.
//!
//! While it is made the 3D view shows it whole, whatever the size of the panel; the rest of the window goes on.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use cadcraft_doc::arch::{Camera3d, DenoiseMode, PictureSettings};
use cadcraft_engine::library::packs::pack_status;
use cadcraft_engine::{PictureError, PictureStep, Session};
use egui::{RichText, vec2};
use serde_json::{Value, json};

use crate::CadApp;
use crate::theme::Tokens;

/// The picture between frames.
#[derive(Default)]
pub struct State {
    /// What the 3D panel shows instead of the 3D view.
    stage: Option<Stage>,
    /// The 3D view is shown although there is a picture.
    put_away: bool,
    /// The settings as they are typed, and the camera they were taken from.
    form: Option<(Camera3d, Form)>,
}

enum Stage {
    /// The plan has things that are not downloaded: go on without them?
    Models(Order),
    Made(Job),
    /// Why there is no picture, and whether a simple one can be made instead.
    Refused {
        order: Order,
        why: String,
        simple: bool,
    },
}

/// Which picture.
#[derive(Clone)]
struct Order {
    camera: String,
    size: [u32; 2],
    /// The normal picture, which needs no graphics card that can trace light.
    simple: bool,
}

/// A picture that is being made, or is made.
struct Job {
    order: Order,
    shared: Arc<Shared>,
    #[cfg(not(target_arch = "wasm32"))]
    thread: Option<std::thread::JoinHandle<()>>,
    shown: Option<egui::TextureHandle>,
    /// What came of saving it.
    note: String,
}

#[derive(Default)]
struct Shared {
    stop: AtomicBool,
    now: Mutex<Now>,
}

#[derive(Default)]
struct Now {
    /// 0..1.
    progress: f32,
    samples: Option<(u32, u32)>,
    /// Width, height and sRGB pixels of the picture so far.
    image: Option<(u32, u32, Vec<u8>)>,
    /// `image` is newer than the texture.
    fresh: bool,
    end: Option<Result<(), PictureError>>,
}

impl Shared {
    fn now(&self) -> MutexGuard<'_, Now> {
        self.now.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Take what the renderer reports; whether it is to go on.
    fn take(&self, step: PictureStep<'_>) -> bool {
        let mut now = self.now();
        match step {
            PictureStep::Progress(p) => now.progress = p,
            PictureStep::Samples(done, of) => (now.samples, now.progress) = (Some((done, of)), done as f32 / of.max(1) as f32),
            PictureStep::Image(w, h, rgba) => (now.image, now.fresh) = (Some((w, h, rgba.to_vec())), true),
        }
        !self.stop.load(Ordering::Relaxed)
    }
}

impl State {
    /// Whether the 3D panel shows a picture, or a question about one.
    pub(crate) fn is_shown(&self) -> bool {
        self.stage.is_some() && !self.put_away
    }

    /// Stop the picture that is being made and wait a moment for its thread. For the program's last step.
    pub fn end(&mut self) {
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(Stage::Made(mut job)) = self.stage.take() {
            job.shared.stop.store(true, Ordering::Relaxed);
            let until = std::time::Instant::now() + std::time::Duration::from_secs(3);
            while job.thread.as_ref().is_some_and(|t| !t.is_finished()) && std::time::Instant::now() < until {
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            drop(job.thread.take());
        }
    }
}

impl Drop for Job {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::Relaxed);
    }
}

/// The active camera of the drawing.
fn active(session: &Session) -> Option<&Camera3d> {
    let arch = &session.doc().ok()?.arch;
    arch.camera_by_name(arch.active_camera.as_deref()?)
}

/// What stands on the 3D view's button; `None` while the active camera has no picture settings.
pub(crate) fn button_label(app: &CadApp) -> Option<&'static str> {
    if app.picture.stage.is_some() && app.picture.put_away {
        return Some(crate::tl!("Show the Picture"));
    }
    active(&app.session).filter(|c| !c.picture.is_empty()).map(|_| crate::tl!("Render This Picture"))
}

/// The button was pressed.
pub(crate) fn pressed(app: &mut CadApp, ctx: &egui::Context) {
    if app.picture.stage.is_some() {
        app.picture.put_away = false;
        return;
    }
    let Some(order) = active(&app.session).map(|c| Order { camera: c.name.clone(), size: c.picture.size.unwrap_or(DEFAULT_SIZE), simple: false })
    else {
        return;
    };
    let waits = app.session.doc().is_ok_and(|d| pack_status(&d.arch, &app.session.library).iter().any(|p| p.is_missing() && p.stand_ins > 0));
    app.picture.put_away = false;
    if waits {
        app.picture.stage = Some(Stage::Models(order));
    } else {
        start(app, ctx, order);
    }
}

#[cfg(target_arch = "wasm32")]
fn start(app: &mut CadApp, _ctx: &egui::Context, order: Order) {
    let why = crate::tl!("This picture cannot be made in the browser. Open the plan in the CADCraft program on your computer.").to_string();
    app.picture.stage = Some(Stage::Refused { order, why, simple: false });
}

#[cfg(not(target_arch = "wasm32"))]
fn start(app: &mut CadApp, ctx: &egui::Context, order: Order) {
    let (Some(make), Ok(doc)) = (app.services.picture, app.session.doc()) else {
        let why = crate::tl!("This version of CADCraft cannot make pictures.").to_string();
        app.picture.stage = Some(Stage::Refused { order, why, simple: false });
        return;
    };
    let mut params = json!({"camera": order.camera});
    let most = cadcraft_engine::MAX_CAMERA_SPP;
    let capped = !order.simple && active(&app.session).is_some_and(|c| c.name == order.camera && c.picture.spp.is_some_and(|n| n > most));
    let note = if capped {
        crate::tf!("The camera asks for more samples than {most}, so the picture is made with {most}.", most = most)
    } else {
        String::new()
    };
    if order.simple {
        params["final"] = json!("raster");
    }
    let (doc, shared, ctx) = (doc.clone(), Arc::new(Shared::default()), ctx.clone());
    let theirs = Arc::clone(&shared);
    let thread = std::thread::Builder::new().name("picture".into()).spawn(move || {
        let end = cadcraft_engine::picture_request(&doc, &params).map_err(|e| PictureError::Failed(e.to_string())).and_then(|request| {
            make(&request, &mut |step| {
                let on = theirs.take(step);
                ctx.request_repaint();
                on
            })
        });
        theirs.now().end = Some(end);
        ctx.request_repaint();
    });
    app.picture.stage = Some(match thread {
        Ok(thread) => Stage::Made(Job { order, shared, thread: Some(thread), shown: None, note }),
        Err(e) => Stage::Refused { order, why: e.to_string(), simple: false },
    });
}

/// What a press in the picture view means.
enum Act {
    Download,
    Make(Order),
    Close,
    PutAway,
    #[cfg(not(target_arch = "wasm32"))]
    Save,
}

/// The 3D panel while there is a picture: a line about it, its buttons, and the picture as large as it fits.
pub(crate) fn body(app: &mut CadApp, ui: &mut egui::Ui) {
    let mut act = None;
    settle(app);
    match &mut app.picture.stage {
        None => {}
        Some(Stage::Models(order)) => card(ui, |ui| {
            ui.label(RichText::new(crate::tl!("Some things in this plan are not downloaded yet")).strong().size(15.0));
            ui.label(crate::tl!("The picture will show simple shapes in their place."));
            ui.horizontal_wrapped(|ui| {
                if main_button(ui, crate::tl!("Download First")).clicked() {
                    act = Some(Act::Download);
                }
                if ui.button(crate::tl!("Render Anyway")).clicked() {
                    act = Some(Act::Make(order.clone()));
                }
                if ui.button(crate::tl!("Cancel")).clicked() {
                    act = Some(Act::Close);
                }
            });
        }),
        Some(Stage::Refused { order, why, simple }) => card(ui, |ui| {
            ui.label(RichText::new(crate::tl!("There is no picture")).strong().size(15.0));
            ui.label(why.as_str());
            if *simple {
                ui.label(crate::tl!("A simple picture has the same size and view, but plainer light and shadows. It takes a few seconds."));
            }
            ui.horizontal_wrapped(|ui| {
                if *simple && main_button(ui, crate::tl!("Make a Simple Picture")).clicked() {
                    act = Some(Act::Make(Order { simple: true, ..order.clone() }));
                }
                if ui.button(crate::tl!("Close")).clicked() {
                    act = Some(Act::Close);
                }
            });
        }),
        Some(Stage::Made(job)) => made(ui, job, &mut act),
    }
    match act {
        None => {}
        Some(Act::Close) => app.picture.stage = None,
        Some(Act::PutAway) => app.picture.put_away = true,
        Some(Act::Make(order)) => start(app, ui.ctx(), order),
        Some(Act::Download) => {
            app.picture.stage = None;
            crate::catalogs::ask(app, true);
        }
        #[cfg(not(target_arch = "wasm32"))]
        Some(Act::Save) => {
            if let Some(path) = rfd::FileDialog::new().add_filter("PNG", &["png"]).set_file_name("picture.png").save_file()
                && let Some(Stage::Made(job)) = &mut app.picture.stage
            {
                job.note = match save(job, &path) {
                    Ok(()) => crate::tf!("Saved as {name}", name = path.display()),
                    Err(e) => crate::tf!("The picture was not saved: {reason}", reason = e),
                };
            }
        }
    }
    if let Some(Stage::Made(job)) = &app.picture.stage
        && job.shared.now().end.is_none()
    {
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(250));
    }
}

/// Turn a picture that failed into the card that says so.
fn settle(app: &mut CadApp) {
    let Some(Stage::Made(job)) = &app.picture.stage else { return };
    let (order, end) = (job.order.clone(), job.shared.now().end.clone());
    let (why, simple) = match end {
        None | Some(Ok(())) => return,
        Some(Err(PictureError::Cancelled)) => {
            app.picture.stage = None;
            return;
        }
        Some(Err(PictureError::NoCard)) => {
            let why = crate::tl!(
                "This computer has no graphics card that can make this picture. A newer graphics card, or a newer driver for the one you have, may help."
            );
            (why.to_string(), true)
        }
        Some(Err(PictureError::Failed(why))) => (why, !order.simple),
    };
    app.picture.stage = Some(Stage::Refused { order, why, simple });
}

fn card(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::NONE.inner_margin(egui::Margin::symmetric(16, 24)).show(ui, |ui| {
        ui.set_max_width(460.0_f32.min(ui.available_width()));
        ui.spacing_mut().item_spacing.y = 8.0;
        add(ui);
    });
}

fn main_button(ui: &mut egui::Ui, text: &str) -> egui::Response {
    let t = Tokens::get();
    ui.add(egui::Button::new(RichText::new(text).color(t.text)).fill(t.accent))
}

fn made(ui: &mut egui::Ui, job: &mut Job, act: &mut Option<Act>) {
    let (progress, samples, done, size) = {
        let mut now = job.shared.now();
        if std::mem::take(&mut now.fresh)
            && let Some((w, h, rgba)) = &now.image
        {
            let image = fitting(*w, *h, rgba, ui.input(|i| i.max_texture_side));
            match &mut job.shown {
                Some(t) => t.set(image, egui::TextureOptions::LINEAR),
                None => job.shown = Some(ui.ctx().load_texture("picture", image, egui::TextureOptions::LINEAR)),
            }
        }
        (now.progress, now.samples, now.end.is_some(), now.image.as_ref().map(|(w, h, _)| [*w, *h]))
    };
    let [w, h] = size.unwrap_or(job.order.size);
    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new(crate::tf!("Picture of {camera}, {w} x {h}", camera = job.order.camera, w = w, h = h)).strong());
        if done {
            #[cfg(not(target_arch = "wasm32"))]
            if main_button(ui, crate::tl!("Save PNG")).clicked() {
                *act = Some(Act::Save);
            }
            if ui.button(crate::tl!("Close")).clicked() {
                *act = Some(Act::Close);
            }
        } else {
            let text = match samples {
                Some((n, of)) => crate::tf!("{done} of {count} samples", done = n, count = of),
                None => crate::tl!("Getting ready").to_string(),
            };
            let label = ui.label(text);
            ui.add(egui::ProgressBar::new(progress.clamp(0.0, 1.0)).desired_width(140.0)).labelled_by(label.id);
            if ui.button(crate::tl!("Cancel")).clicked() {
                *act = Some(Act::Close);
            }
        }
        if ui.button(crate::tl!("Back to the 3D View")).clicked() {
            *act = Some(Act::PutAway);
        }
    });
    if !job.note.is_empty() {
        ui.label(&job.note);
    }
    let (rect, _) = ui.allocate_exact_size(ui.available_size(), egui::Sense::hover());
    let whole = vec2(w as f32, h as f32);
    let scale = (rect.width() / whole.x).min(rect.height() / whole.y);
    let place = egui::Rect::from_center_size(rect.center(), whole * scale.max(0.0));
    match &job.shown {
        Some(texture) => {
            let image = egui::Image::new(texture).fit_to_exact_size(place.size());
            ui.put(place, image.alt_text(crate::tl!("The picture so far")));
        }
        None => {
            ui.painter().rect_filled(place, 0.0, ui.visuals().extreme_bg_color);
        }
    }
}

/// The pixels as an image no side of which is longer than `most`.
fn fitting(w: u32, h: u32, rgba: &[u8], most: usize) -> egui::ColorImage {
    let (w, h) = (w as usize, h as usize);
    let step = w.max(h).div_ceil(most.max(1)).max(1);
    let size = [w.div_ceil(step), h.div_ceil(step)];
    let row = |y: usize| rgba.get(y * w * 4..(y + 1) * w * 4).unwrap_or_default();
    let pixels: Vec<egui::Color32> = (0..h)
        .step_by(step)
        .flat_map(|y| {
            row(y)
                .chunks_exact(4)
                .step_by(step)
                .map(|p| p.try_into().map_or(egui::Color32::BLACK, |[r, g, b, _]: [u8; 4]| egui::Color32::from_rgb(r, g, b)))
        })
        .collect();
    if pixels.len() == size[0] * size[1] { egui::ColorImage::new(size, pixels) } else { egui::ColorImage::filled([1, 1], egui::Color32::BLACK) }
}

/// Write the picture in its full size.
#[cfg(not(target_arch = "wasm32"))]
fn save(job: &Job, path: &std::path::Path) -> Result<(), String> {
    let now = job.shared.now();
    let (w, h, rgba) = now.image.as_ref().ok_or("there is no picture")?;
    let png = cadcraft_io::png::encode_rgba8(*w, *h, rgba).map_err(|e| e.to_string())?;
    cadcraft_engine::atomic_write::write_atomic(path, &png).map_err(|e| e.to_string())
}

/// What `render` makes when nothing names a size.
const DEFAULT_SIZE: [u32; 2] = [1200, 800];

/// The picture settings as they are typed.
struct Form {
    size: [u32; 2],
    spp: u32,
    bounces: u32,
    denoise: DenoiseMode,
}

impl Form {
    /// The camera's own settings, and good ones where it has none.
    fn of(p: &PictureSettings) -> Form {
        Form {
            size: p.size.unwrap_or([1600, 900]),
            spp: p.spp.unwrap_or(256),
            bounces: p.bounces.unwrap_or(6),
            denoise: p.denoise.unwrap_or(DenoiseMode::Learned),
        }
    }
}

fn denoiser_label(mode: DenoiseMode) -> &'static str {
    match mode {
        DenoiseMode::None => crate::tl!("No denoiser"),
        DenoiseMode::Filter => crate::tl!("Filter denoiser"),
        DenoiseMode::Learned => crate::tl!("Learned denoiser"),
    }
}

/// The picture settings of the active camera, in the 3D view's More menu.
pub(crate) fn settings(ui: &mut egui::Ui, session: &mut Session, state: &mut State) {
    ui.add_space(4.0);
    ui.label(RichText::new(crate::tl!("Picture of This Camera")).strong());
    let Some(camera) = active(session).cloned() else {
        state.form = None;
        ui.label(crate::tl!("Save a camera first. It keeps the size and quality of its picture."));
        return;
    };
    if state.form.as_ref().is_none_or(|(of, _)| of.name != camera.name || of.picture != camera.picture) {
        state.form = Some((camera.clone(), Form::of(&camera.picture)));
    }
    let Some((_, form)) = state.form.as_mut() else { return };
    let mut said: Option<Value> = None;
    ui.horizontal_wrapped(|ui| {
        let mut number = |ui: &mut egui::Ui, name: &str, value: &mut u32, range| {
            let label = ui.label(name);
            ui.add(egui::DragValue::new(value).range(range)).labelled_by(label.id);
        };
        number(ui, crate::tl!("Width"), &mut form.size[0], 1..=8192);
        number(ui, crate::tl!("Height"), &mut form.size[1], 1..=8192);
        number(ui, crate::tl!("Samples"), &mut form.spp, 1..=65536);
        number(ui, crate::tl!("Bounces"), &mut form.bounces, 0..=32);
        let label = ui.label(crate::tl!("Denoiser"));
        let combo = egui::ComboBox::from_id_salt("picture-denoiser").selected_text(denoiser_label(form.denoise)).show_ui(ui, |ui| {
            for mode in [DenoiseMode::None, DenoiseMode::Filter, DenoiseMode::Learned] {
                ui.selectable_value(&mut form.denoise, mode, denoiser_label(mode));
            }
        });
        combo.response.labelled_by(label.id);
    });
    ui.horizontal_wrapped(|ui| {
        if ui.button(crate::tf!("Save with Camera {name}", name = camera.name)).clicked() {
            let denoise = match form.denoise {
                DenoiseMode::None => json!(false),
                DenoiseMode::Filter => json!("filter"),
                DenoiseMode::Learned => json!("learned"),
            };
            said = Some(json!({"name": camera.name, "size": form.size, "spp": form.spp, "bounces": form.bounces, "denoise": denoise}));
        }
        if !camera.picture.is_empty() && ui.button(crate::tl!("Remove from Camera")).clicked() {
            said = Some(json!({"name": camera.name, "size": null, "spp": null, "bounces": null, "denoise": null}));
        }
    });
    if let Some(params) = said
        && let Err(e) = session.execute("camera.edit", &params)
    {
        session.echo(e.to_string());
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests;
