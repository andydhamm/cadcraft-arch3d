//! The UI script runner shared by the demo test: replays a JSON script (the format of
//! `tests/acceptance/phase-23/p23lib.inc`) against `CadApp` in an egui_kittest harness and records
//! what the app answered. The same behaviour as the driver in `ui_script.rs`.
//!
//! `{"keyword": "Save"}` or `{"keyword": 1}` clicks a keyword of the running prompt where the
//! command line draws it: by name (exactly, else ignoring ASCII case) or by position from 0. It is
//! refused without a prompt, for a keyword the prompt doesn't offer, or when the widget is drawn
//! outside the command line or the window. Answers `{"at": [x, y], "keyword": k}`.
//!
//! `{"see": "tr0"}` or `{"see": "wall/w0/right"}` asks the control method `view3d.see` whether a pick
//! at the target's projected centre strikes it in the 3D view as it is now. Answers with that
//! method's reply when it is visible; otherwise the step fails with an error saying the target is
//! `not visible`, and what the pick struck.
#[path = "kept_gpu.rs"]
mod kept_gpu;
use cadcraft_engine::Session;
use cadcraft_ui_egui::control::{self, ControlRequest, Outcome};
use cadcraft_ui_egui::replay::{self, Driver};
#[allow(unused_imports)]
pub use cadcraft_ui_egui::replay::{fnv1a_rgb, median_at, path_pair, pixel_rect, value_kind};
use cadcraft_ui_egui::{CadApp, Services, UiState, workspace_file};
use egui::vec2;
use egui_kittest::Harness;
use serde_json::{Value, json};

type App = Harness<'static, CadApp>;

/// A software-or-hardware wgpu render state on the primary backends (Vulkan/Metal/DX12).
/// A fresh one per run: kittest refuses a render state that has been used before. Its device is
/// kept for the process (the Vulkan loader race, see `kept_gpu`).
fn render_state() -> egui_wgpu::RenderState {
    kept_gpu::render_state(Default::default())
}

/// How the app starts, the script's `launch` key.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Launch {
    /// No file on the command line: no drawing open, the start page.
    None,
    /// An empty Drawing1 open, as the interface before phase 23 started.
    Drawing,
    /// As `--sample`.
    Sample,
    /// As the desktop app starts with no arguments: the first drawing only outside Home Design.
    Desktop,
}

impl Launch {
    fn from_script(script: &Value) -> Result<Self, String> {
        match script.get("launch") {
            None | Some(Value::Null) => Ok(Self::None),
            Some(v) => match v.as_str() {
                Some("none") => Ok(Self::None),
                Some("drawing") => Ok(Self::Drawing),
                Some("sample") => Ok(Self::Sample),
                Some("desktop") => Ok(Self::Desktop),
                Some(other) => Err(format!("unknown launch {other:?}")),
                None => Err(format!("the launch key must be a string, not {}", value_kind(v))),
            },
        }
    }
}

/// What a script's header says about the run: the window, the measurement system, the host and how
/// the app starts. A key holding a value the driver cannot use is refused, not silently defaulted,
/// so a script that asks for something the driver does not do is not quietly run some other way.
struct ScriptHeader {
    /// The window in points.
    size: [f32; 2],
    /// Metric measurements, unless the script says imperial.
    metric: bool,
    /// The host, `native` or `web`.
    host: String,
    /// How the app starts.
    launch: Launch,
}

fn script_header(script: &Value) -> Result<ScriptHeader, String> {
    let size = match script.get("size") {
        None | Some(Value::Null) => [1600.0, 900.0],
        Some(v) => {
            let a = v.as_array().ok_or_else(|| format!("size must be [width, height], not {}", value_kind(v)))?;
            if a.len() != 2 {
                return Err(format!("size must be [width, height], not {} numbers", a.len()));
            }
            let one = |i: usize| {
                a.get(i)
                    .and_then(Value::as_f64)
                    .filter(|x| x.is_finite())
                    .ok_or_else(|| format!("size needs two finite numbers, not {}", value_kind(a.get(i).unwrap_or(&Value::Null))))
            };
            let s = [one(0)? as f32, one(1)? as f32];
            if !(s[0] >= 16.0 && s[0] <= 8192.0 && s[1] >= 16.0 && s[1] <= 8192.0) {
                return Err(format!("size must be two numbers from 16 to 8192 points, not [{}, {}]", s[0], s[1]));
            }
            s
        }
    };
    let metric = match script.get("measurement") {
        None | Some(Value::Null) => true,
        Some(Value::String(s)) if s == "metric" => true,
        Some(Value::String(s)) if s == "imperial" => false,
        Some(Value::String(s)) => return Err(format!("the measurement key must be \"metric\" or \"imperial\", not {s:?}")),
        Some(v) => return Err(format!("the measurement key must be \"metric\" or \"imperial\", not {}", value_kind(v))),
    };
    let host = match script.get("host") {
        None | Some(Value::Null) => "native".to_owned(),
        Some(Value::String(s)) if s == "native" || s == "web" => s.clone(),
        Some(v) => return Err(format!("the host key must be \"native\" or \"web\", not {}", value_kind(v))),
    };
    Ok(ScriptHeader { size, metric, host, launch: Launch::from_script(script)? })
}

/// The native app for one run of the script, as apps/cadcraft starts: from `ui` (a loaded
/// workspace file) or, with none, a first run. `Launch::Drawing` opens Drawing1 first and
/// `Launch::Sample` the sample.
pub fn build(ui: Option<UiState>, launch: Launch, metric: bool, size: [f32; 2], rs: Option<&egui_wgpu::RenderState>) -> App {
    build_in(ui, launch, metric, size, rs, None)
}

/// The first frames, then a text cursor that does not blink (the first frame sets the app's own styles): two
/// pictures of the same window are the same picture whenever they are taken.
fn settle(h: &mut App) {
    h.run_steps(3);
    h.ctx.all_styles_mut(|style| style.visuals.text_cursor.blink = false);
}

/// A user library folder of one script run: new and empty, shared by its restarts, removed when
/// the run ends. Every run of this process gets a folder of its own, so tests running in parallel
/// never see each other's user items and no process-wide environment variable is touched.
struct UserLibrary(std::path::PathBuf);

impl UserLibrary {
    /// A folder of its own for the next run of this process.
    #[allow(clippy::new_without_default)]
    fn new() -> Result<Self, String> {
        static RUNS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        Self::under(std::env::temp_dir(), RUNS.fetch_add(1, std::sync::atomic::Ordering::Relaxed))
    }

    /// The folder for run `n` under `base`: emptied first (a crashed run, or a hand-made folder of
    /// the same name, leaves nothing behind) and created empty.
    fn under(base: std::path::PathBuf, n: u32) -> Result<Self, String> {
        // Each test file includes this module, so each has its own counter: the module path keeps
        // two files' runs from sharing a folder when they run side by side.
        let owner = module_path!().replace("::", "-");
        let dir = base.join(format!("cadcraft-ui-library-{}-{owner}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).map_err(|e| format!("the run's library folder cannot be made: {e}"))?;
        Ok(Self(dir))
    }

    /// The folder this run's session was handed, the way the app hands `CADCRAFT_LIBRARY_USER_DIR`.
    fn path(&self) -> &std::path::Path {
        &self.0
    }

    /// Whether the folder is on disk.
    fn exists(&self) -> bool {
        self.0.is_dir()
    }

    /// Removes the icon cache path a run may create under its library folder. The user catalog
    /// stays; the cache is rebuilt from the same items on the next run.
    fn clear_cache(&self) -> Result<(), String> {
        let path = self.0.join("icons");
        let remove_file = |path: &std::path::Path| -> Result<(), String> {
            std::fs::remove_file(path).map(|_| ()).map_err(|e| format!("the run's icon cache cannot be removed: {e}"))
        };
        match std::fs::symlink_metadata(&path) {
            Ok(md) if md.file_type().is_symlink() => remove_file(&path),
            Ok(md) if md.is_dir() => std::fs::remove_dir_all(&path).map(|_| ()).map_err(|e| format!("the run's icon cache cannot be removed: {e}")),
            Ok(_) => remove_file(&path),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(format!("the run's icon cache cannot be read: {e}")),
        }
    }

    /// The file names in the folder, sorted, so a test can read what a run left there.
    fn entries(&self) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(&self.0)
            .map(|d| d.filter_map(Result::ok).map(|e| e.file_name().to_string_lossy().into_owned()).collect())
            .unwrap_or_default();
        names.sort();
        names
    }
}

impl Drop for UserLibrary {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// The window can ask for catalogs here as in the program, but nobody answers: a script never says yes, and no test
/// asks a real host.
struct NoServer;

impl cadcraft_packs::Transport for NoServer {
    fn get(&self, address: &cadcraft_engine::doc::arch::PackAddress, _: u64) -> Result<cadcraft_packs::Answer, String> {
        Err(format!("a test asked for {}", address.as_str()))
    }
}

/// Installs the library file readers once (the first installer wins, as in the app), and gives
/// `session` the user folder `dir` names (none keeps the environment's).
fn prepare_library(session: &mut Session, dir: Option<&std::path::Path>) {
    cadcraft_ui_egui::start_page::install_library_readers();
    if let Some(dir) = dir {
        session.library = cadcraft_engine::library::Library::with_user_dir(Some(dir.to_path_buf()));
    }
}

/// As [`build`], with the session's user library folder `user_dir`.
pub fn build_in(
    ui: Option<UiState>,
    launch: Launch,
    metric: bool,
    size: [f32; 2],
    rs: Option<&egui_wgpu::RenderState>,
    user_dir: Option<&std::path::Path>,
) -> App {
    let mut session = if launch == Launch::Drawing { Session::new() } else { Session::empty() };
    prepare_library(&mut session, user_dir);
    let mut app = CadApp::new(session, Services { packs: Some(std::sync::Arc::new(NoServer)), ..Services::default() });
    // The setting File > New reads for metric or feet and inches.
    app.session.settings.measureinit = metric;
    match ui {
        Some(ui) => app.ui = ui,
        None => app.start_first_run(),
    }
    if let Some(rs) = rs {
        app.set_wgpu(rs, None);
    }
    if launch == Launch::Sample {
        // A failed sample shows in the first inspect; the script's own steps report it.
        let _ = app.run("ui.sample", json!({}));
    }
    if launch == Launch::Desktop {
        let _ = cadcraft_ui_egui::start_page::open_at_start(&mut app, &cadcraft_ui_egui::start_page::StartArgs { sample: false, files: &[] });
    }
    let mut builder = Harness::builder()
        .with_context_setup(cadcraft_ui_egui::framework::install_headless)
        .with_pixels_per_point(1.0)
        .with_size(vec2(size[0], size[1]));
    if let Some(rs) = rs {
        builder = builder.renderer(egui_kittest::wgpu::WgpuTestRenderer::from_render_state(rs.clone()));
    }
    let mut h = builder.build_ui_state(
        |ui, app: &mut CadApp| {
            app.logic(ui.ctx());
            app.ui(ui);
        },
        app,
    );
    // The step player finds widgets in the app's capture of each frame's element tree.
    cadcraft_ui_egui::a11y_tree::want(&h.ctx, true);
    settle(&mut h);
    h
}

/// The app for a web-host script: from a stored layout string (or `None` for a first run), as
/// apps/cadcraft-web starts it. `Launch::Drawing` always opens Drawing1.
/// The user library folder of the session is `user_dir` (none keeps the environment's).
pub fn build_web_in(
    stored_layout: Option<&str>,
    launch: Launch,
    metric: bool,
    size: [f32; 2],
    rs: Option<&egui_wgpu::RenderState>,
    user_dir: Option<&std::path::Path>,
) -> App {
    let mut session = if launch == Launch::Drawing { Session::new() } else { CadApp::web_start_session(stored_layout, false) };
    prepare_library(&mut session, user_dir);
    let mut app = CadApp::for_web(session, Services::default(), stored_layout);
    // The setting File > New reads for metric or feet and inches.
    app.session.settings.measureinit = metric;
    if let Some(rs) = rs {
        app.set_wgpu(rs, None);
    }
    if launch == Launch::Sample {
        // A failed sample shows in the first inspect; the script's own steps report it.
        let _ = app.run("ui.sample", json!({}));
    }
    let mut builder = Harness::builder()
        .with_context_setup(cadcraft_ui_egui::framework::install_headless)
        .with_pixels_per_point(1.0)
        .with_size(vec2(size[0], size[1]));
    if let Some(rs) = rs {
        builder = builder.renderer(egui_kittest::wgpu::WgpuTestRenderer::from_render_state(rs.clone()));
    }
    let mut h = builder.build_ui_state(
        |ui, app: &mut CadApp| {
            app.logic(ui.ctx());
            app.ui(ui);
        },
        app,
    );
    // The step player finds widgets in the app's capture of each frame's element tree.
    cadcraft_ui_egui::a11y_tree::want(&h.ctx, true);
    settle(&mut h);
    h
}

/// The harness as the step player's back end ([`cadcraft_ui_egui::replay`]): a frame is a harness
/// step, the element tree is the app's own capture of the frame's AccessKit tree.
struct Kit<'h>(&'h mut App);

impl Driver for Kit<'_> {
    fn control(&mut self, method: &str, params: Value) -> Value {
        control_call(self.0, method, params)
    }

    fn event(&mut self, event: egui::Event) {
        self.0.event(event);
    }

    fn frames(&mut self, n: usize) {
        self.0.run_steps(n);
    }

    fn labelled(&mut self, label: &str) -> Vec<egui::Rect> {
        cadcraft_ui_egui::a11y_tree::labelled(&self.0.ctx, label)
    }

    fn render(&mut self) -> Result<image::RgbaImage, String> {
        self.0.render()
    }

    fn pixels_per_point(&mut self) -> f32 {
        self.0.ctx.pixels_per_point()
    }

    fn pointer(&mut self) -> Option<egui::Pos2> {
        self.0.ctx.input(|i| i.pointer.latest_pos())
    }

    fn run(&mut self, id: &str, params: Value, quiet: bool) -> Value {
        run_step(self.0, id, params, quiet)
    }

    fn set_double_click_delay(&mut self, seconds: f64) {
        self.0.ctx.options_mut(|o| o.input_options.max_double_click_delay = seconds);
    }

    fn click_3d_without_picture(&mut self, p: egui::Pos2) {
        // Without a GPU the pane draws no picture, so the click never reaches it: hand it the
        // pixel the click struck, as the drawn pane would.
        let h = &mut *self.0;
        let state = h.state();
        if !state.pane3d.available
            && let Some(rect) = state.pane3d.picture_rect()
        {
            let ppp = h.ctx.pixels_per_point();
            let size = ((rect.width() * ppp).round().max(1.0) as u32, (rect.height() * ppp).round().max(1.0) as u32);
            let pixel = [(p.x - rect.min.x) * ppp, (p.y - rect.min.y) * ppp];
            h.state_mut().pane3d.click_pixel(size, pixel);
            h.run_steps(1);
        }
    }
}

fn failed(error: impl Into<String>) -> Value {
    replay::failed(error)
}

/// A control-interface method through the dispatcher `--control` uses.
fn control_call(h: &mut App, method: &str, params: Value) -> Value {
    let ctx = h.ctx.clone();
    let (req, _pending) = ControlRequest::new(method, params);
    match control::handle(h.state_mut(), &ctx, &req) {
        Outcome::Done(reply) => replay::from_control(&reply),
        Outcome::Screenshot { .. } => failed("that method takes a screenshot; use the shot step"),
        Outcome::Deferred => failed("that method answers in a later frame; the runner cannot wait for it"),
    }
}

pub fn click(h: &mut App, step: &Value) -> Result<Value, String> {
    replay::click(&mut Kit(h), step)
}

pub fn key(h: &mut App, name: &str) -> Result<Value, String> {
    replay::key(&mut Kit(h), name)
}

#[allow(dead_code)]
fn prepare_shot(h: &mut App, held: bool, keep: bool) -> Option<[f32; 2]> {
    replay::prepare_shot(&mut Kit(h), held, keep)
}

#[allow(dead_code)]
fn shot(h: &mut App, step: &Value, name: &str, out: Option<&std::path::Path>, render: bool, held: bool) -> Result<Value, String> {
    replay::shot(&mut Kit(h), step, name, out, render, held)
}

/// A `run` step: with `"quiet": true` the command adds no line to the session log, pass or fail.
fn run_step(h: &mut App, id: &str, params: Value, quiet: bool) -> Value {
    let before = h.state().session.log.len();
    let reply = h.state_mut().run(id, params);
    if quiet {
        h.state_mut().session.log.truncate(before);
    }
    replay::answer(reply)
}

/// Runs `script`; the `result.json` content: `{"steps": [..], "profile": ..}`. An unreadable
/// profile is the only error. The run's user library folder is new, empty and removed by the call.
pub fn run_script(script: &Value, out: Option<&std::path::Path>) -> Result<Value, String> {
    let library = UserLibrary::new()?;
    // The folder goes when the run ends, whatever the run answered.
    let result = run_script_in(script, out, &library);
    drop(library);
    result
}

/// As [`run_script`], with the user library folder `library` kept by the caller, so a test can read
/// what the run did with it. The icon cache is removed before this returns, so the kept folder holds
/// only user catalog files.
#[allow(dead_code)]
fn run_script_in(script: &Value, out: Option<&std::path::Path>, library: &UserLibrary) -> Result<Value, String> {
    let ScriptHeader { size, metric, host, launch } = script_header(script)?;
    let render = script.get("render").and_then(Value::as_bool).unwrap_or(false);
    let profile_value = script.get("profile");
    let profile = if host == "web" {
        None
    } else {
        match profile_value {
            None | Some(Value::Null) => None,
            Some(v) => Some(workspace_file::from_file_value(v).map_err(|e| format!("the profile does not load: {e}"))?),
        }
    };
    // Once per run: the render state outlives a restart.
    let rs = render.then(render_state);
    // The user library of this run, empty at the start and kept across its restarts.
    let user_dir = Some(library.path());
    let mut h = if host == "web" {
        let stored = profile_value.and_then(|v| if v.is_null() { None } else { Some(serde_json::to_string(v).unwrap_or_default()) });
        build_web_in(stored.as_deref(), launch, metric, size, rs.as_ref(), user_dir)
    } else {
        build_in(profile, launch, metric, size, rs.as_ref(), user_dir)
    };
    match script.get("steps") {
        None | Some(Value::Null) => {}
        Some(v) if v.is_array() => {}
        Some(v) => return Err(format!("steps must be an array of step objects, not {}", value_kind(v))),
    }
    let empty = Vec::new();
    let steps = script.get("steps").and_then(Value::as_array).unwrap_or(&empty);
    let mut results = Vec::with_capacity(steps.len());
    let mut held: Option<egui::Pos2> = None;
    for step in steps {
        let played = {
            let mut cx = replay::Cx { size, render, out, held };
            let played = replay::play(&mut Kit(&mut h), step, &mut cx);
            held = cx.held;
            played
        };
        let result = match played {
            Some(result) => result,
            // A restart rebuilds the app, which only this driver can do.
            None => {
                let map = step.as_object().cloned().unwrap_or_default();
                if host == "web" {
                    let stored = if let Some(profile) = map.get("profile") {
                        if profile.is_null() {
                            json!({
                                "version": 4,
                                "docking": h.state().ui.docking,
                                "showToolsets": h.state().ui.show_toolsets,
                                "showPalettes": h.state().ui.show_palettes,
                                "workspace": h.state().ui.workspace,
                                "inactive": h.state().ui.inactive,
                            })
                        } else {
                            match workspace_file::to_file_value(&h.state().ui) {
                                Ok(mut file) => {
                                    if let Some(obj) = file.get_mut("workspace").and_then(Value::as_object_mut) {
                                        if let Some(p) = profile.as_object() {
                                            for (k, v) in p {
                                                obj.insert(k.clone(), v.clone());
                                            }
                                        }
                                    }
                                    file
                                }
                                Err(e) => return Ok(failed(format!("the profile does not load: {e}"))),
                            }
                        }
                    } else {
                        json!({
                            "version": 4,
                            "docking": h.state().ui.docking,
                            "showToolsets": h.state().ui.show_toolsets,
                            "showPalettes": h.state().ui.show_palettes,
                            "workspace": h.state().ui.workspace,
                            "inactive": h.state().ui.inactive,
                        })
                    };
                    drop(h);
                    let text = stored.to_string();
                    h = build_web_in(Some(&text), Launch::None, metric, size, rs.as_ref(), user_dir);
                    json!({"ok": true, "reply": {}})
                } else {
                    let loaded = match map.get("profile").filter(|p| !p.is_null()) {
                        Some(profile) => workspace_file::from_file_value(profile).map_err(|e| format!("the profile does not load: {e}")),
                        None => workspace_file::to_file_value(&h.state().ui)
                            .and_then(|v| workspace_file::from_file_value(&v))
                            .map_err(|e| format!("the workspace file could not be written: {e}")),
                    };
                    match loaded {
                        Ok(ui) => {
                            drop(h);
                            h = build_in(Some(ui), Launch::None, metric, size, rs.as_ref(), user_dir);
                            json!({"ok": true, "reply": {}})
                        }
                        Err(e) => failed(e),
                    }
                }
            }
        };
        h.run_steps(3);
        results.push(result);
    }
    let profile = workspace_file::to_file_value(&h.state().ui).unwrap_or(Value::Null);
    library.clear_cache()?;
    Ok(json!({"steps": results, "profile": profile}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fnv1a_rgb_of_a_known_block() {
        // A 3x2 picture; the block is the right two pixels of the second row, alpha ignored.
        let mut px = vec![0u8; 3 * 2 * 4];
        for (i, v) in [(4usize, [1u8, 2, 3]), (5, [4, 5, 6])] {
            px[i * 4..i * 4 + 3].copy_from_slice(&v);
            px[i * 4 + 3] = 200;
        }
        let mut want: u64 = 0xcbf29ce484222325;
        for b in [1u8, 2, 3, 4, 5, 6] {
            want = (want ^ u64::from(b)).wrapping_mul(0x100000001b3);
        }
        assert_eq!(fnv1a_rgb(&px, 3, [1, 1, 3, 2]), want);
        px[4 * 4 + 3] = 7;
        assert_eq!(fnv1a_rgb(&px, 3, [1, 1, 3, 2]), want, "alpha is not hashed");
        assert_ne!(fnv1a_rgb(&px, 3, [0, 1, 3, 2]), want);
    }

    /// A rect with no pixels in it hashes to the offset basis alone, and so does an empty picture.
    #[test]
    fn fnv1a_rgb_of_an_empty_or_outside_rect_is_the_offset_basis() {
        let basis: u64 = 0xcbf29ce484222325;
        let px = vec![7u8; 4 * 4];
        assert_eq!(fnv1a_rgb(&px, 4, [2, 2, 2, 2]), basis, "an empty rect hashes nothing");
        assert_eq!(fnv1a_rgb(&px, 4, [3, 0, 1, 4]), basis, "corners the wrong way round hash nothing");
        assert_eq!(fnv1a_rgb(&px, 4, [4, 0, 9, 9]), basis, "a rect outside the picture hashes nothing");
        assert_eq!(fnv1a_rgb(&px, 0, [0, 0, 4, 4]), basis, "a picture no pixels wide hashes nothing");
        assert_eq!(fnv1a_rgb(&[], 4, [0, 0, 4, 4]), basis, "an empty picture hashes nothing");
        assert_eq!(fnv1a_rgb(&px, 4, [0, 4, 4, 4]), basis, "a rect past the last row hashes nothing");
    }

    /// A panel rect is clipped to the picture, and the part outside it is skipped, alpha and all.
    #[test]
    fn fnv1a_rgb_clips_a_rect_to_the_picture() {
        // A 3 x 2 picture: every pixel carries a colour, and every alpha is something other than
        // 255 so a hash that read alpha could not match.
        let mut px = vec![0u8; 3 * 2 * 4];
        for (i, v) in [(0usize, [1u8, 2, 3]), (1, [4, 5, 6]), (2, [7, 8, 9]), (3, [10, 11, 12]), (4, [13, 14, 15]), (5, [16, 17, 18])] {
            px[i * 4..i * 4 + 3].copy_from_slice(&v);
        }
        // Every alpha is something other than 255, and no RGB byte is touched.
        for a in px.chunks_exact_mut(4) {
            a[3] = 99;
        }
        // `[2, 0, 9, 9]` asks for more than the picture holds: of its pixels only the third
        // column of each row lies inside, so those two are the ones hashed, row by row.
        let mut want: u64 = 0xcbf29ce484222325;
        for b in [7u8, 8, 9, 16, 17, 18] {
            want = (want ^ u64::from(b)).wrapping_mul(0x100000001b3);
        }
        assert_eq!(fnv1a_rgb(&px, 3, [2, 0, 9, 9]), want);
        // The same two pixels read straight out of a 2-wide picture, one column, give the same
        // bytes row by row: a rect is a stream of rows, not of columns.
        let mut two_wide = vec![0u8; 2 * 2 * 4];
        two_wide[0..3].copy_from_slice(&[7, 8, 9]);
        two_wide[(2 * 4)..(2 * 4 + 3)].copy_from_slice(&[16, 17, 18]);
        assert_eq!(fnv1a_rgb(&two_wide, 2, [0, 0, 1, 2]), want, "rows are read as one stream of RGB");
    }

    /// The median of a 7x7 patch, including where the patch hangs off a corner of the picture.
    #[test]
    fn median_at_reads_its_patch_and_a_corner() {
        let mut img = image::RgbaImage::from_pixel(9, 9, image::Rgba([10, 10, 10, 255]));
        // In the patch round (4, 4) the pixels with an even x + y are black, the rest white-ish.
        // The patch is 7 x 7 here, so all 49 of its pixels are painted: 25 dark and 24 light, and
        // the median (the 25th) is one of the dark ones.
        for y in 1..8 {
            for x in 1..8 {
                let v = if (x + y) % 2 == 0 { 0 } else { 200 };
                img.put_pixel(x, y, image::Rgba([v, v, v, 255]));
            }
        }
        // 25 of the 49 patch pixels are the dark ones, so the median (the 25th) is dark.
        assert_eq!(median_at(&img, egui::pos2(4.0, 4.0), 1.0), [0, 0, 0]);
        // A whole-picture patch of one colour answers that colour at any point, including a corner.
        let flat = image::RgbaImage::from_pixel(9, 9, image::Rgba([7, 7, 7, 255]));
        assert_eq!(median_at(&flat, egui::pos2(0.0, 0.0), 1.0), [7, 7, 7]);
        assert_eq!(median_at(&flat, egui::pos2(0.5, 0.25), 2.0), [7, 7, 7]);
    }

    /// A point off the picture answers the fallback, and a non-finite one answers it too.
    #[test]
    fn median_at_off_the_picture_or_not_finite_never_panics() {
        let flat = image::RgbaImage::from_pixel(9, 9, image::Rgba([7, 7, 7, 255]));
        assert_eq!(median_at(&flat, egui::pos2(100.0, 100.0), 1.0), [0, 0, 0], "no pixel in the patch");
        assert_eq!(median_at(&flat, egui::pos2(-4.0, -4.0), 1.0), [0, 0, 0], "no pixel in the patch");
        assert_eq!(median_at(&flat, egui::pos2(-1.0, -1.0), 1.0), [7, 7, 7], "the corner patch is clipped");
        assert_eq!(median_at(&flat, egui::pos2(f32::NAN, 2.0), 1.0), [7, 7, 7], "a non-finite point is not a crash");
        assert_eq!(median_at(&flat, egui::pos2(2.0, f32::NAN), 1.0), [7, 7, 7]);
    }

    /// A shot's panel rect is scaled by pixels per point, rounded inward and clipped; a degenerate
    /// or missing one is refused (so the panel answers `null`), never an empty or inverted block.
    #[test]
    fn pixel_rect_rounds_inward_and_refuses_degenerate() {
        assert_eq!(pixel_rect(&json!([0.0, 0.0, 10.0, 10.0]), 2.0, 40, 40), Some([0, 0, 20, 20]));
        assert_eq!(pixel_rect(&json!([0.5, 0.5, 2.0, 2.0]), 1.0, 10, 10), Some([1, 1, 2, 2]), "rounded inward");
        assert_eq!(pixel_rect(&json!([-1.0, -1.0, 2.0, 2.0]), 1.0, 10, 10), Some([0, 0, 1, 1]), "clipped to the picture");
        assert_eq!(pixel_rect(&json!([8.0, 8.0, 100.0, 100.0]), 1.0, 10, 10), Some([8, 8, 10, 10]));
        assert_eq!(pixel_rect(&json!([0.0, 0.0, 1e6, 10.0]), 1.0, 10, 10), Some([0, 0, 10, 10]), "a huge rect is clipped");
        assert_eq!(pixel_rect(&json!([0.0, 0.0, 0.0, 10.0]), 1.0, 10, 10), None, "no width");
        assert_eq!(pixel_rect(&json!([0.0, 0.0, 10.0, 0.0]), 1.0, 10, 10), None, "no height");
        assert_eq!(pixel_rect(&json!([0.0, 0.0, -4.0, 10.0]), 1.0, 10, 10), None, "a negative width");
        assert_eq!(pixel_rect(&json!([10.0, 0.0, 4.0, 4.0]), 1.0, 10, 10), None, "past the right edge");
        assert_eq!(pixel_rect(&json!("rect"), 1.0, 10, 10), None, "not an array");
        assert_eq!(pixel_rect(&json!([0.0, 0.0, null, 4.0]), 1.0, 10, 10), None, "a number it is not");
    }

    /// One point of a drag path: two finite numbers, or a refusal that names no value back.
    #[test]
    fn path_pair_refuses_hostile_points() {
        assert_eq!(path_pair(&json!([1.5, -2.5])), Ok((1.5, -2.5)));
        assert_eq!(path_pair(&json!([0, 0])), Ok((0.0, 0.0)), "whole numbers are points");
        assert!(path_pair(&json!([])).is_err(), "no numbers");
        assert!(path_pair(&json!([1])).is_err(), "one number");
        assert!(path_pair(&json!([1, 2, 3])).is_err(), "three numbers");
        assert!(path_pair(&json!("1,2")).is_err(), "not an array");
        assert!(path_pair(&json!(null)).is_err(), "not an array");
        assert!(path_pair(&json!([null, 2])).is_err(), "a null coordinate");
        assert!(path_pair(&json!(["1", "2"])).is_err(), "numbers as strings");
        assert!(path_pair(&json!([true, false])).is_err(), "booleans");
    }

    /// Every kind of value the driver can be handed is named in a refusal.
    #[test]
    fn value_kind_names_every_kind() {
        assert_eq!(value_kind(&Value::Null), "null");
        assert_eq!(value_kind(&json!(true)), "a boolean");
        assert_eq!(value_kind(&json!(1)), "a number");
        assert_eq!(value_kind(&json!("x")), "a string");
        assert_eq!(value_kind(&json!([])), "an array");
        assert_eq!(value_kind(&json!({})), "an object");
    }

    #[test]
    fn shot_reports_no_pointer_after_a_click() {
        let mut h = build(None, Launch::Drawing, true, [800.0, 600.0], None);
        click(&mut h, &json!({"click": [400.0, 300.0]})).expect("click");
        assert!(prepare_shot(&mut h, false, true).is_some(), "keepPointer leaves the pointer where it is");
        assert!(prepare_shot(&mut h, false, false).is_none(), "the pointer is gone before the picture");
    }

    #[test]
    fn shot_panel_rects_are_x_y_w_h() {
        let mut h = build(None, Launch::Drawing, true, [1600.0, 900.0], None);
        let out = std::env::temp_dir().join("cadcraft-shot-test");
        let _ = std::fs::remove_dir_all(&out);
        std::fs::create_dir_all(&out).expect("test output dir");

        let step = json!({"shot": "test.png"});
        let result = shot(&mut h, &step, "test.png", Some(&out), true, false).expect("shot");

        let width = result["width"].as_u64().expect("width") as f64;
        let height = result["height"].as_u64().expect("height") as f64;

        for name in ["canvas", "view3d"] {
            let panel = &result["panels"][name];
            let rect = panel["rect"].as_array().expect("panel rect is an array");
            assert_eq!(rect.len(), 4, "{name} rect has 4 numbers");
            let x = rect[0].as_f64().expect("x");
            let y = rect[1].as_f64().expect("y");
            let w = rect[2].as_f64().expect("w");
            let hh = rect[3].as_f64().expect("h");
            assert!(x >= 0.0 && y >= 0.0, "{name}: non-negative origin");
            assert!(w > 0.0 && hh > 0.0, "{name}: positive size");
            assert!(x + w <= width, "{name}: x + w <= width");
            assert!(y + hh <= height, "{name}: y + h <= height");
            let digest = panel["digest"].as_str().expect("digest");
            assert_eq!(digest.len(), 16, "{name}: digest is 16 hex chars");
        }

        // Canvas rect matches ui.inspect's canvasRect converted to pixels (within rounding)
        let inspect = control_call(&mut h, "ui.inspect", json!({}));
        let canvas_rect = &inspect["reply"]["canvasRect"];
        let ppp = h.ctx.pixels_per_point();
        let n = |i: usize| canvas_rect.get(i).and_then(Value::as_f64).map(|x| x as f32 * ppp);
        let (cx, cy, cw, ch) = (n(0).unwrap(), n(1).unwrap(), n(2).unwrap(), n(3).unwrap());
        let shot_canvas = &result["panels"]["canvas"]["rect"];
        let sx = shot_canvas[0].as_f64().unwrap();
        let sy = shot_canvas[1].as_f64().unwrap();
        let sw = shot_canvas[2].as_f64().unwrap();
        let sh = shot_canvas[3].as_f64().unwrap();
        assert!((sx - cx as f64).abs() < 3.0, "canvas x matches (shot={sx}, inspect={cx})");
        assert!((sy - cy as f64).abs() < 3.0, "canvas y matches (shot={sy}, inspect={cy})");
        assert!((sw - cw as f64).abs() < 3.0, "canvas w matches (shot={sw}, inspect={cw})");
        assert!((sh - ch as f64).abs() < 3.0, "canvas h matches (shot={sh}, inspect={ch})");
    }

    /// A shot's panel rects are [x, y, w, h] and match ui.inspect's rects within rounding.
    #[test]
    fn shot_panel_rects_match_ui_inspect() {
        let mut h = build(None, Launch::Drawing, true, [1600.0, 900.0], None);
        let out = std::env::temp_dir().join("cadcraft-shot-test-inspect");
        let _ = std::fs::remove_dir_all(&out);
        std::fs::create_dir_all(&out).expect("test output dir");

        let step = json!({"shot": "test.png"});
        let result = shot(&mut h, &step, "test.png", Some(&out), true, false).expect("shot");

        let inspect = control_call(&mut h, "ui.inspect", json!({}));
        let ppp = h.ctx.pixels_per_point();

        // Check canvas
        let canvas_rect = &inspect["reply"]["canvasRect"];
        let shot_canvas = &result["panels"]["canvas"]["rect"];
        let n = |v: &Value, i: usize| v.get(i).and_then(Value::as_f64).map(|x| x as f32 * ppp);

        let (cx, cy, cw, ch) = (n(canvas_rect, 0).unwrap(), n(canvas_rect, 1).unwrap(), n(canvas_rect, 2).unwrap(), n(canvas_rect, 3).unwrap());
        let (sx, sy, sw, sh) =
            (shot_canvas[0].as_f64().unwrap(), shot_canvas[1].as_f64().unwrap(), shot_canvas[2].as_f64().unwrap(), shot_canvas[3].as_f64().unwrap());

        assert!((sx - cx as f64).abs() < 3.0, "canvas x matches");
        assert!((sy - cy as f64).abs() < 3.0, "canvas y matches");
        assert!((sw - cw as f64).abs() < 3.0, "canvas w matches");
        assert!((sh - ch as f64).abs() < 3.0, "canvas h matches");

        // Check view3d
        let view3d_rect = &inspect["reply"]["workspaceView"]["view3d"]["pictureRect"];
        let shot_view3d = &result["panels"]["view3d"]["rect"];
        let (vx, vy, vw, vh) = (n(view3d_rect, 0).unwrap(), n(view3d_rect, 1).unwrap(), n(view3d_rect, 2).unwrap(), n(view3d_rect, 3).unwrap());
        let (sx2, sy2, sw2, sh2) =
            (shot_view3d[0].as_f64().unwrap(), shot_view3d[1].as_f64().unwrap(), shot_view3d[2].as_f64().unwrap(), shot_view3d[3].as_f64().unwrap());

        assert!((sx2 - vx as f64).abs() < 3.0, "view3d x matches");
        assert!((sy2 - vy as f64).abs() < 3.0, "view3d y matches");
        assert!((sw2 - vw as f64).abs() < 3.0, "view3d w matches");
        assert!((sh2 - vh as f64).abs() < 3.0, "view3d h matches");
    }

    /// A shot's panel rects are positive and inside the picture bounds.
    #[test]
    fn shot_panel_rects_are_positive_and_inside_picture() {
        let mut h = build(None, Launch::Drawing, true, [1600.0, 900.0], None);
        let out = std::env::temp_dir().join("cadcraft-shot-test-bounds");
        let _ = std::fs::remove_dir_all(&out);
        std::fs::create_dir_all(&out).expect("test output dir");

        let step = json!({"shot": "test.png"});
        let result = shot(&mut h, &step, "test.png", Some(&out), true, false).expect("shot");

        let width = result["width"].as_u64().expect("width") as f64;
        let height = result["height"].as_u64().expect("height") as f64;

        for name in ["canvas", "view3d"] {
            let panel = &result["panels"][name];
            let rect = panel["rect"].as_array().expect("panel rect is an array");
            assert_eq!(rect.len(), 4, "{name} rect has 4 numbers");
            let x = rect[0].as_f64().expect("x");
            let y = rect[1].as_f64().expect("y");
            let w = rect[2].as_f64().expect("w");
            let hh = rect[3].as_f64().expect("h");

            assert!(x >= 0.0, "{name}: x >= 0");
            assert!(y >= 0.0, "{name}: y >= 0");
            assert!(w > 0.0, "{name}: w > 0");
            assert!(hh > 0.0, "{name}: h > 0");
            assert!(x + w <= width, "{name}: x + w <= width");
            assert!(y + hh <= height, "{name}: y + h <= height");
        }
    }

    /// The shot's digest is unchanged by the rect format fix (it depends on pixels, not rect format).
    #[test]
    fn shot_digest_is_stable_across_rect_format_fix() {
        let mut h = build(None, Launch::Drawing, true, [1600.0, 900.0], None);
        let out = std::env::temp_dir().join("cadcraft-shot-test-digest");
        let _ = std::fs::remove_dir_all(&out);
        std::fs::create_dir_all(&out).expect("test output dir");

        let step = json!({"shot": "test.png"});
        let result = shot(&mut h, &step, "test.png", Some(&out), true, false).expect("shot");

        // The digest should be a 16-char hex string for each panel
        for name in ["canvas", "view3d"] {
            let panel = &result["panels"][name];
            let digest = panel["digest"].as_str().expect("digest");
            assert_eq!(digest.len(), 16, "{name}: digest is 16 hex chars");
            assert!(digest.chars().all(|c| c.is_ascii_hexdigit()), "{name}: digest is hex");
        }
    }

    /// The number of user items a `library {}` step answered, or the failure.
    fn user_items(step: &Value) -> Result<u64, String> {
        step["reply"]["categories"].get(8).and_then(|c| c["items"].as_u64()).ok_or_else(|| format!("library did not answer: {step}"))
    }

    /// The id of a stock item, asked of a first run.
    fn stock_item() -> String {
        let r = run_script(&json!({"launch": "drawing", "size": [400, 300], "steps": [{"run": "library", "params": {}}]}), None).expect("run");
        r["steps"][0]["reply"]["items"][0]["id"].as_str().expect("the library lists a stock item").to_owned()
    }

    /// The id of the `n`th stock item, so a test can copy two different items.
    fn stock_item_at(n: usize) -> String {
        let r = run_script(&json!({"launch": "drawing", "size": [400, 300], "steps": [{"run": "library", "params": {}}]}), None).expect("run");
        r["steps"][0]["reply"]["items"][n]["id"].as_str().expect("the library lists a stock item").to_owned()
    }

    #[test]
    fn driver_gives_each_run_an_empty_user_library() {
        let item = stock_item();
        let script = json!({"launch": "drawing", "size": [400, 300], "steps": [
            {"run": "library", "params": {}},
            {"run": "library.copy", "params": {"item": item}},
            {"run": "library", "params": {}},
        ]});
        let mut slugs = Vec::new();
        for _ in 0..2 {
            let r = run_script(&script, None).expect("run");
            let steps = &r["steps"];
            assert_eq!(user_items(&steps[0]), Ok(0), "a run starts with no user items");
            assert_eq!(steps[1]["ok"], true, "the copy works in a script: {}", steps[1]);
            assert_eq!(user_items(&steps[2]), Ok(1), "exactly the copy is in the user catalog");
            slugs.push(steps[1]["reply"]["item"].clone());
        }
        assert_eq!(slugs[0], slugs[1], "user ids are the same on every replay");
    }

    #[test]
    fn user_catalog_survives_a_restart_within_one_run() {
        let item = stock_item();
        let r = run_script(
            &json!({"launch": "drawing", "size": [400, 300], "steps": [
                {"run": "library.copy", "params": {"item": item}},
                {"restart": true},
                {"run": "library", "params": {}},
            ]}),
            None,
        )
        .expect("run");
        assert_eq!(r["steps"][1]["ok"], true, "{}", r["steps"][1]);
        assert_eq!(user_items(&r["steps"][2]), Ok(1), "the restart keeps the run's user items");
    }

    #[test]
    fn quiet_run_adds_no_history_line() {
        let mut h = build(None, Launch::Drawing, true, [800.0, 600.0], None);
        let before = h.state().session.log.len();
        let ok = run_step(&mut h, "line", json!({"points": [[0, 0], [10, 10]]}), true);
        let bad = run_step(&mut h, "no-such-command", json!({}), true);
        assert_eq!(h.state().session.log.len(), before);
        assert_eq!(bad["ok"], false, "a failure is still reported: {ok}");
    }

    /// Quiet runs add no history line, sound and failed. A command that answers the same whatever
    /// the drawing holds is compared reply for reply; `line` is not, since it names a new handle
    /// every call, so what it costs the log is measured on the log.
    #[test]
    fn quiet_run_leaves_one_line_per_loud_command() {
        let mut h = build(None, Launch::Drawing, true, [800.0, 600.0], None);
        let before = h.state().session.log.len();
        let quiet = json!({"points": [[0, 0], [10, 10]]});
        let _ = run_step(&mut h, "line", quiet.clone(), true);
        let _ = run_step(&mut h, "line", quiet.clone(), true);
        let _ = run_step(&mut h, "no-such-command", json!({}), true);
        assert_eq!(h.state().session.log.len(), before, "quiet runs, sound and failed, add nothing");
        // A refusal is state-independent, so its quiet answer is exactly its loud answer.
        let refused = run_step(&mut h, "no-such-command", json!({}), false);
        let after_refused = h.state().session.log.len();
        assert_eq!(run_step(&mut h, "no-such-command", json!({}), true), refused, "a refusal answers the same either way");
        assert_eq!(h.state().session.log.len(), after_refused, "and is quiet in the same way");
        // A sound run is measured on the log: quiet leaves it where the loud one left it.
        let loud = run_step(&mut h, "line", quiet.clone(), false);
        assert_eq!(loud["ok"], true, "the loud run succeeds: {loud}");
        let after_loud = h.state().session.log.len();
        let quiet_reply = run_step(&mut h, "line", quiet.clone(), true);
        assert_eq!(quiet_reply["ok"], true, "and so does the quiet one: {quiet_reply}");
        assert_eq!(h.state().session.log.len(), after_loud, "a quiet run adds no line of its own");
    }

    #[test]
    fn user_library_folders_are_new_and_empty_per_run() {
        let mut seen = std::collections::HashSet::new();
        let mut libs: Vec<UserLibrary> = Vec::new();
        for _ in 0..8 {
            let lib = UserLibrary::new().expect("a run's folder is made");
            let path = lib.path().to_path_buf();
            assert!(lib.exists(), "the folder is on disk: {}", path.display());
            assert!(lib.entries().is_empty(), "a run starts with an empty library folder: {}", path.display());
            assert!(seen.insert(path.clone()), "every run of the process gets a folder of its own: {}", path.display());
            assert_ne!(path, std::env::temp_dir(), "the folder is the run's own, not the temporary folder itself");
            libs.push(lib);
        }
        assert_eq!(seen.len(), 8, "eight runs, eight folders");
    }

    #[test]
    fn user_library_folder_is_removed_when_the_run_ends() {
        let lib = UserLibrary::new().expect("a run's folder is made");
        let path = lib.path().to_path_buf();
        // Whatever a run left there goes with it, even a file it was not asked to write.
        std::fs::write(path.join("left-behind.json"), br#"{"items":[]}"#).expect("write");
        assert_eq!(lib.entries(), vec!["left-behind.json".to_string()]);
        drop(lib);
        assert!(!path.exists(), "the folder is gone when the run ends");
        let next = UserLibrary::new().expect("a run's folder is made");
        assert_ne!(next.path(), path.as_path(), "the next run does not reuse the removed folder");
        assert!(next.entries().is_empty());
        drop(next);
        assert!(!path.exists(), "the removed folder stays removed");
    }

    #[test]
    fn a_runs_user_items_survive_its_restarts_and_stay_in_its_folder() {
        let item = stock_item();
        let script = json!({"launch": "drawing", "size": [400, 300], "steps": [
            {"run": "library", "params": {}},
            {"run": "library.copy", "params": {"item": item}},
            {"restart": true},
            {"run": "library", "params": {}},
        ]});
        let lib = UserLibrary::new().expect("a run's folder is made");
        let r = run_script_in(&script, None, &lib).expect("run");
        assert_eq!(user_items(&r["steps"][0]), Ok(0), "the run starts with no user items");
        assert_eq!(r["steps"][1]["ok"], true, "the copy works: {}", r["steps"][1]);
        assert_eq!(r["steps"][2]["ok"], true, "the restart runs: {}", r["steps"][2]);
        assert_eq!(user_items(&r["steps"][3]), Ok(1), "the restart keeps the run's own user items");
        assert!(lib.exists(), "the run leaves the caller's folder alone");
        // Another run, in a folder of its own, starts with none and sees only what it copies.
        let other = run_script(&script, None).expect("run");
        assert_eq!(user_items(&other["steps"][0]), Ok(0), "another run starts with no user items");
        assert_eq!(user_items(&other["steps"][3]), Ok(1), "and copies its own");
    }

    #[test]
    fn two_runs_side_by_side_keep_their_items_to_themselves() {
        let item = stock_item();
        let script = json!({"launch": "drawing", "size": [400, 300], "steps": [
            {"run": "library", "params": {}},
            {"run": "library.copy", "params": {"item": item}},
            {"run": "library", "params": {}},
        ]});
        let a = UserLibrary::new().expect("a run's folder is made");
        let b = UserLibrary::new().expect("a run's folder is made");
        assert_ne!(a.path(), b.path(), "the two runs are handed different folders");
        let ra = run_script_in(&script, None, &a).expect("run");
        let rb = run_script_in(&script, None, &b).expect("run");
        for r in [ra, rb] {
            assert_eq!(user_items(&r["steps"][0]), Ok(0), "a run starts with no user items");
            assert_eq!(r["steps"][1]["ok"], true, "the copy works: {}", r["steps"][1]);
            assert_eq!(user_items(&r["steps"][2]), Ok(1), "and sees exactly its own copy");
        }
    }

    #[test]
    fn a_refused_script_header_never_touches_the_runs_folder() {
        let lib = UserLibrary::new().expect("a run's folder is made");
        let refused = run_script_in(&json!({"launch": "nonesuch", "steps": []}), None, &lib);
        assert!(refused.is_err(), "a launch the driver cannot use is refused");
        assert_eq!(lib.entries(), Vec::<String>::new(), "the refused run left the folder as it found it");
        drop(lib);
    }

    #[test]
    fn a_copy_lands_in_the_runs_own_folder_and_nowhere_else() {
        let item = stock_item();
        let lib = UserLibrary::new().expect("a run's folder is made");
        let before = lib.entries();
        let script = json!({"launch": "drawing", "size": [400, 300], "steps": [
            {"run": "library.copy", "params": {"item": item}},
            {"run": "library", "params": {}},
        ]});
        let r = run_script_in(&script, None, &lib).expect("run");
        assert_eq!(r["steps"][0]["ok"], true, "the copy works: {}", r["steps"][0]);
        assert_eq!(user_items(&r["steps"][1]), Ok(1), "the run sees exactly its own copy");
        let entries = lib.entries();
        assert_eq!(entries.len(), before.len() + 1, "one file in the run's folder: {entries:?}");
        for name in &entries {
            assert!(lib.path().join(name).exists(), "{name} is a file of the run's own folder");
        }
        drop(lib);
    }

    #[test]
    fn the_runs_folder_is_the_same_across_restarts_and_gone_at_the_end() {
        let lib = UserLibrary::new().expect("a run's folder is made");
        let path = lib.path().to_path_buf();
        let item = stock_item();
        let script = json!({"launch": "drawing", "size": [400, 300], "steps": [
            {"run": "library.copy", "params": {"item": item}},
            {"restart": true},
            {"run": "library", "params": {}},
        ]});
        let r = run_script_in(&script, None, &lib).expect("run");
        assert_eq!(r["steps"][1]["ok"], true, "the restart runs: {}", r["steps"][1]);
        assert_eq!(user_items(&r["steps"][2]), Ok(1), "the restart reads the same folder");
        assert_eq!(lib.path(), path.as_path(), "every launch of the run is handed the same folder");
        drop(lib);
        assert!(!path.exists(), "the folder is gone when the run ends");
    }

    #[test]
    fn a_runs_folder_entries_are_listed_sorted_and_without_duplicates() {
        let lib = UserLibrary::new().expect("a run's folder is made");
        for name in ["z.json", "a.json", "m.json"] {
            std::fs::write(lib.path().join(name), b"{}").expect("write");
        }
        assert_eq!(lib.entries(), vec!["a.json".to_string(), "m.json".to_string(), "z.json".to_string()]);
        std::fs::create_dir(lib.path().join("sub")).expect("a subfolder");
        assert_eq!(lib.entries().len(), 4, "a subfolder is listed once, beside the files");
        drop(lib);
    }

    /// The driver takes both spellings the interface scripts use, and nothing else.
    #[test]
    fn the_measurement_key_takes_metric_and_imperial() {
        let metric = script_header(&json!({"measurement": "metric"})).expect("metric");
        assert!(metric.metric, "\"metric\" is the drawing's measurement system");
        let imperial = script_header(&json!({"measurement": "imperial"})).expect("imperial");
        assert!(!imperial.metric, "imperial is feet and inches");
        // A run of each is measured the way its header says.
        for (key, want) in [("metric", true), ("imperial", false)] {
            let r = run_script(
                &json!({"launch": "drawing", "size": [400, 300], "measurement": key, "steps": [
                    {"inspect": true},
                ]}),
                None,
            )
            .expect("run");
            assert_eq!(r["steps"][0]["ok"], true, "the {key} script runs: {}", r["steps"][0]);
            assert_eq!(script_header(&json!({"measurement": key})).expect("header").metric, want);
        }
        // Neither accepted spelling is close to another value the driver takes.
        for bad in [json!("METRIC"), json!("Imperial"), json!(""), json!("metric "), json!("metric, imperial")] {
            assert!(script_header(&json!({"measurement": bad.clone()})).is_err(), "measurement {bad} is refused");
        }
    }

    /// Several restarts of one run are all handed the same folder, so the item is read back once.
    #[test]
    fn a_run_with_two_restarts_reads_the_same_folder_each_time() {
        let item = stock_item();
        let lib = UserLibrary::new().expect("a run's folder is made");
        let path = lib.path().to_path_buf();
        let script = json!({"launch": "drawing", "size": [400, 300], "steps": [
            {"run": "library", "params": {}},
            {"run": "library.copy", "params": {"item": item}},
            {"restart": true},
            {"restart": true},
            {"run": "library", "params": {}},
        ]});
        let r = run_script_in(&script, None, &lib).expect("run");
        assert_eq!(user_items(&r["steps"][0]), Ok(0), "the run starts with no user items");
        assert_eq!(user_items(&r["steps"][4]), Ok(1), "two restarts still read the run's own catalog");
        assert_eq!(lib.path(), path.as_path(), "every launch is handed the same folder");
        assert_eq!(lib.entries().len(), 1, "the folder holds exactly the run's item file: {:?}", lib.entries());
        drop(lib);
        assert!(!path.exists(), "the folder is gone when the run ends");
    }

    /// Two runs of one script, one after the other, never see each other's user items.
    #[test]
    fn two_runs_interleaved_keep_their_user_items_apart() {
        let item = stock_item();
        let a = UserLibrary::new().expect("a run's folder is made");
        let b = UserLibrary::new().expect("a run's folder is made");
        let script = json!({"launch": "drawing", "size": [400, 300], "steps": [
            {"run": "library", "params": {}},
            {"run": "library.copy", "params": {"item": item}},
            {"run": "library", "params": {}},
        ]});
        let ra = run_script_in(&script, None, &a).expect("run a");
        let rb = run_script_in(&script, None, &b).expect("run b");
        for r in [ra, rb] {
            assert_eq!(user_items(&r["steps"][0]), Ok(0), "a run starts with no user items");
            assert_eq!(user_items(&r["steps"][2]), Ok(1), "and ends with exactly its own copy");
        }
        assert_ne!(a.path(), b.path(), "the two runs are handed different folders");
        let ea = a.entries();
        let eb = b.entries();
        assert_eq!(ea.len(), eb.len(), "both runs wrote the same number of files: {ea:?} {eb:?}");
        assert_eq!(ea, eb, "user ids are the same on every replay: {ea:?}");
        drop((a, b));
    }

    /// A run that has nothing to do still gets a folder of its own, and it goes with the run.
    #[test]
    fn a_run_with_no_steps_creates_and_removes_its_folder() {
        let lib = UserLibrary::new().expect("a run's folder is made");
        let path = lib.path().to_path_buf();
        let r = run_script_in(&json!({"launch": "drawing", "size": [400, 300]}), None, &lib).expect("run");
        assert_eq!(r["steps"], json!([]), "a script with no steps runs clean");
        assert!(lib.entries().is_empty(), "nothing was written to the run's folder: {:?}", lib.entries());
        assert_eq!(lib.path(), path.as_path(), "the run read its own folder");
        drop(lib);
        assert!(!path.exists(), "the folder is gone when the run ends");
    }

    #[test]
    fn a_script_header_the_driver_cannot_use_is_refused() {
        // An absent, null or usable header is the driver's own default and is not an error.
        let d = script_header(&json!({})).expect("the default header");
        assert_eq!(d.size, [1600.0, 900.0]);
        assert!(d.metric);
        assert_eq!(d.host, "native");
        assert_eq!(d.launch, Launch::None);
        assert!(script_header(&json!({"size": null, "measurement": null, "host": null, "launch": null})).is_ok());
        let imperial = script_header(&json!({"measurement": "imperial"})).expect("imperial");
        assert!(!imperial.metric);
        assert_eq!(script_header(&json!({"host": "web"})).expect("web").host, "web");
        // Hostile input: a key holding another kind of value, or a value the driver cannot use.
        for bad in [json!(true), json!(1), json!([]), json!({}), json!("nonesuch")] {
            assert!(Launch::from_script(&json!({"launch": bad.clone()})).is_err(), "launch {bad} is refused");
        }
        for bad in [json!(true), json!(1), json!([]), json!({}), json!("wasm")] {
            assert!(script_header(&json!({"host": bad.clone()})).is_err(), "host {bad} is refused");
        }
        for bad in [json!(true), json!(1), json!([]), json!({})] {
            assert!(script_header(&json!({"measurement": bad.clone()})).is_err(), "measurement {bad} is refused");
        }
        for bad in [
            json!(true),
            json!(1),
            json!("400x300"),
            json!([400]),
            json!([400, 300, 900]),
            json!([400, "300"]),
            json!([null, 300]),
            json!([0, 0]),
            json!([16.0, 8193.0]),
            json!([1e300, 300.0]),
            json!([f64::NAN, 300.0]),
        ] {
            assert!(script_header(&json!({"size": bad.clone()})).is_err(), "size {bad} is refused");
        }
        // A size the driver can use is taken as it is.
        assert_eq!(script_header(&json!({"size": [400, 300]})).expect("size").size, [400.0, 300.0]);
    }

    /// Two items copied by two runs side by side: each run reads exactly its own two, and the two
    /// folders hold the same names, so `user:<slug>` ids do not depend on the replay.
    #[test]
    fn a_run_sees_both_of_its_copies_and_nothing_of_another_runs() {
        let first = stock_item_at(0);
        let second = stock_item_at(1);
        assert_ne!(first, second, "two stock items are two different items");
        let script = json!({"launch": "drawing", "size": [400, 300], "steps": [
            {"run": "library.copy", "params": {"item": first}},
            {"run": "library.copy", "params": {"item": second}},
            {"run": "library", "params": {}},
        ]});
        let a = UserLibrary::new().expect("a run's folder is made");
        let b = UserLibrary::new().expect("a run's folder is made");
        assert_ne!(a.path(), b.path(), "the two runs are handed different folders");
        let ra = run_script_in(&script, None, &a).expect("run a");
        let rb = run_script_in(&script, None, &b).expect("run b");
        assert_eq!(user_items(&ra["steps"][2]), Ok(2), "run a reads both of its copies: {}", ra["steps"][2]);
        assert_eq!(user_items(&rb["steps"][2]), Ok(2), "run b reads both of its copies: {}", rb["steps"][2]);
        assert_eq!(a.entries(), b.entries(), "the same item names on every replay: {:?}", a.entries());
        assert_eq!(a.entries().len(), 1, "one catalog file holds both of the run's copies: {:?}", a.entries());
        drop((a, b));
    }

    /// A restart with nothing copied still starts from an empty catalog, and the folder stays empty.
    #[test]
    fn a_restart_before_any_copy_sees_no_user_items() {
        let lib = UserLibrary::new().expect("a run's folder is made");
        let script = json!({"launch": "drawing", "size": [400, 300], "steps": [
            {"run": "library", "params": {}},
            {"restart": true},
            {"run": "library", "params": {}},
        ]});
        let r = run_script_in(&script, None, &lib).expect("run");
        assert_eq!(user_items(&r["steps"][0]), Ok(0), "the run starts with no user items");
        assert_eq!(r["steps"][1]["ok"], true, "the restart runs: {}", r["steps"][1]);
        assert_eq!(user_items(&r["steps"][2]), Ok(0), "the restart still reads an empty catalog");
        assert_eq!(lib.entries(), Vec::<String>::new(), "nothing was written: {:?}", lib.entries());
        drop(lib);
    }

    /// Hostile parameters at the library commands are answered as failures and write nothing into
    /// the run's folder, so the run ends as it began.
    #[test]
    fn a_run_of_hostile_steps_leaves_its_folder_empty() {
        let lib = UserLibrary::new().expect("a run's folder is made");
        let script = json!({"launch": "drawing", "size": [400, 300], "steps": [
            {"run": "library.copy", "params": {"item": "not-an-item"}},
            {"run": "library.copy", "params": {}},
            {"run": "library.item", "params": {"item": json!(null)}},
            {"run": "no-such-command", "params": {}},
            {"run": "library", "params": {}},
        ]});
        let r = run_script_in(&script, None, &lib).expect("run");
        let steps = r["steps"].as_array().expect("every step answers").to_vec();
        assert_eq!(steps.len(), 5, "every hostile step answered");
        for (i, step) in steps.iter().enumerate().take(4) {
            assert_eq!(step["ok"], false, "step {i} is refused, not quietly applied: {step}");
        }
        assert_eq!(user_items(&steps[4]), Ok(0), "and the run still reads an empty catalog");
        assert_eq!(lib.entries(), Vec::<String>::new(), "no hostile step wrote a file: {:?}", lib.entries());
        drop(lib);
    }

    #[test]
    fn clear_cache_removes_the_icon_cache_directory_and_keeps_user_entries() {
        let lib = UserLibrary::new().expect("a run's folder is made");
        let path = lib.path().to_path_buf();
        let icons = lib.path().join("icons");
        std::fs::create_dir(&icons).expect("icon cache");
        std::fs::write(icons.join("tile.png"), b"png").expect("cache file");
        std::fs::write(lib.path().join("user"), b"{}").expect("user entry");
        assert_eq!(lib.entries(), vec!["icons".to_string(), "user".to_string()]);

        lib.clear_cache().expect("the cache is removed");

        assert_eq!(lib.entries(), vec!["user".to_string()]);
        assert!(!icons.exists(), "the cache directory is gone");
        drop(lib);
        assert!(!path.exists(), "the run folder is gone when the caller drops it");
    }

    #[test]
    fn clear_cache_removes_a_file_named_icons() {
        let lib = UserLibrary::new().expect("a run's folder is made");
        let path = lib.path().to_path_buf();
        std::fs::write(lib.path().join("icons"), b"not a directory").expect("icon cache file");
        std::fs::write(lib.path().join("user"), b"{}").expect("user entry");
        assert_eq!(lib.entries(), vec!["icons".to_string(), "user".to_string()]);

        lib.clear_cache().expect("the cache is removed");

        assert_eq!(lib.entries(), vec!["user".to_string()]);
        assert!(!lib.path().join("icons").exists(), "the cache path is gone");
        drop(lib);
        assert!(!path.exists(), "the run folder is gone when the caller drops it");
    }

    #[test]
    fn clear_cache_is_ok_when_there_is_no_icon_cache() {
        let lib = UserLibrary::new().expect("a run's folder is made");
        assert_eq!(lib.entries(), Vec::<String>::new());

        lib.clear_cache().expect("an absent cache is not an error");

        assert_eq!(lib.entries(), Vec::<String>::new());
        drop(lib);
    }

    /// The spec: the folder is handed to the session the way the app does for
    /// `CADCRAFT_LIBRARY_USER_DIR`, never published through a process-wide environment variable,
    /// and gone when the run ends.
    #[test]
    fn no_run_of_the_driver_publishes_its_library_folder_in_the_environment() {
        let key = "CADCRAFT_LIBRARY_USER_DIR";
        let before = std::env::var_os(key);
        let item = stock_item();
        let script = json!({"launch": "drawing", "size": [400, 300], "steps": [
            {"run": "library.copy", "params": {"item": item}},
            {"run": "library", "params": {}},
        ]});
        let lib = UserLibrary::new().expect("a run's folder is made");
        let path = lib.path().to_path_buf();
        let r = run_script_in(&script, None, &lib).expect("run");
        assert_eq!(user_items(&r["steps"][1]), Ok(1), "the copy works: {}", r["steps"][1]);
        assert_eq!(std::env::var_os(key), before, "the driver never sets or clears {key}");
        drop(lib);
        assert!(!path.exists(), "the run's folder is gone when the run ends");
    }

    /// The folder belongs to the caller of `run_script_in`: a second run handed the same folder
    /// reads what the first wrote, and only dropping the folder removes it.
    #[test]
    fn a_second_run_of_the_same_library_folder_reads_what_the_first_wrote() {
        let item = stock_item();
        let lib = UserLibrary::new().expect("a run's folder is made");
        let path = lib.path().to_path_buf();
        let copy = json!({"launch": "drawing", "size": [400, 300], "steps": [
            {"run": "library.copy", "params": {"item": item}},
        ]});
        let read = json!({"launch": "drawing", "size": [400, 300], "steps": [
            {"run": "library", "params": {}},
        ]});
        let first = run_script_in(&copy, None, &lib).expect("run a");
        assert_eq!(first["steps"][0]["ok"], true, "the first run copies: {}", first["steps"][0]);
        let second = run_script_in(&read, None, &lib).expect("run b");
        assert_eq!(user_items(&second["steps"][0]), Ok(1), "the second run reads the first run's item");
        assert_eq!(lib.path(), path.as_path(), "both runs were handed the caller's folder");
        drop(lib);
        assert!(!path.exists(), "the folder goes when the caller drops it");
    }

    /// `user:<slug>` ids do not depend on the replay, for two different items copied by two runs.
    #[test]
    fn two_user_items_keep_their_ids_across_replays() {
        let first = stock_item_at(0);
        let second = stock_item_at(1);
        assert_ne!(first, second, "two stock items are two different items");
        let script = json!({"launch": "drawing", "size": [400, 300], "steps": [
            {"run": "library.copy", "params": {"item": first}},
            {"run": "library.copy", "params": {"item": second}},
            {"run": "library", "params": {}},
        ]});
        let mut ids: Vec<Value> = Vec::new();
        for _ in 0..2 {
            let lib = UserLibrary::new().expect("a run's folder is made");
            let r = run_script_in(&script, None, &lib).expect("run");
            assert_eq!(r["steps"][0]["ok"], true, "the first copy works: {}", r["steps"][0]);
            assert_eq!(r["steps"][1]["ok"], true, "the second copy works: {}", r["steps"][1]);
            assert_eq!(user_items(&r["steps"][2]), Ok(2), "the run reads both of its copies: {}", r["steps"][2]);
            ids.push(json!([r["steps"][0]["reply"]["item"].clone(), r["steps"][1]["reply"]["item"].clone()]));
            drop(lib);
        }
        assert_eq!(ids[0], ids[1], "the same user ids on every replay: {:?}", ids);
    }

    /// A `library.copy` whose item is the wrong kind of value is refused whatever the kind, and
    /// writes nothing into the run's folder.
    #[test]
    fn a_hostile_copy_item_kind_writes_nothing_into_the_runs_folder() {
        let lib = UserLibrary::new().expect("a run's folder is made");
        let path = lib.path().to_path_buf();
        let script = json!({"launch": "drawing", "size": [400, 300], "steps": [
            {"run": "library.copy", "params": {"item": []}},
            {"run": "library.copy", "params": {"item": {}}},
            {"run": "library.copy", "params": {"item": true}},
            {"run": "library.copy", "params": {"item": 1.5}},
            {"run": "library", "params": {}},
        ]});
        let r = run_script_in(&script, None, &lib).expect("run");
        let steps = r["steps"].as_array().expect("every step answers").to_vec();
        for (i, step) in steps.iter().take(4).enumerate() {
            assert_eq!(step["ok"], false, "step {i} is refused, not quietly applied: {step}");
        }
        assert_eq!(user_items(&steps[4]), Ok(0), "and the catalog is still empty");
        assert_eq!(lib.entries(), Vec::<String>::new(), "nothing was written: {:?}", lib.entries());
        drop(lib);
        assert!(!path.exists(), "the folder is gone when the run ends");
    }

    #[test]
    fn a_library_script_leaves_only_user_entries_after_its_icon_cache_is_cleared() {
        let item = stock_item();
        let lib = UserLibrary::new().expect("a run's folder is made");
        let script = json!({"launch": "drawing", "size": [400, 300], "steps": [
            {"run": "library.copy", "params": {"item": item}},
            {"run": "library", "params": {}},
        ]});

        let r = run_script_in(&script, None, &lib).expect("run");

        assert_eq!(user_items(&r["steps"][1]), Ok(1), "the run reads its own item");
        assert!(!lib.path().join("icons").exists(), "the icon cache is not left in the run folder");
        assert_eq!(lib.entries(), vec!["user".to_string()]);
        drop(lib);
    }

    #[test]
    fn prepare_shot_with_a_held_button_keeps_the_pointer() {
        let mut h = build(None, Launch::Drawing, true, [800.0, 600.0], None);
        click(&mut h, &json!({"click": [400.0, 300.0]})).expect("click");
        assert!(prepare_shot(&mut h, true, false).is_some(), "a held drag keeps the pointer");
        assert!(prepare_shot(&mut h, false, false).is_none(), "the pointer is gone before the picture");
    }

    /// The digest reads the named rows in order, skips alpha, and a different row is a different
    /// picture even when the pixels are the same colours.
    #[test]
    fn fnv1a_rgb_reads_rows_in_the_order_the_spec_names() {
        fn hash(bytes: &[u8]) -> u64 {
            let mut h = 0xcbf29ce484222325;
            for b in bytes {
                h = (h ^ u64::from(*b)).wrapping_mul(0x100000001b3);
            }
            h
        }
        let px = vec![1u8, 2, 3, 255, 4, 5, 6, 255, 7, 8, 9, 255, 10, 11, 12, 255];
        assert_eq!(fnv1a_rgb(&px, 2, [0, 0, 1, 1]), hash(&[1, 2, 3]));
        assert_eq!(fnv1a_rgb(&px, 2, [0, 1, 1, 2]), hash(&[7, 8, 9]));
        assert_eq!(fnv1a_rgb(&px, 2, [1, 0, 2, 2]), hash(&[4, 5, 6, 10, 11, 12]));
        assert_ne!(fnv1a_rgb(&px, 2, [0, 0, 1, 1]), fnv1a_rgb(&px, 2, [0, 1, 1, 2]));
    }

    /// Rows past the last one hold nothing, and a rect that covers the picture hashes every RGB
    /// byte of it in row order.
    #[test]
    fn fnv1a_rgb_hashes_only_the_rows_the_picture_holds() {
        // A 2 x 3 picture of six distinct colours.
        let mut px = vec![0u8; 2 * 3 * 4];
        for (i, v) in [(0usize, [1u8, 2, 3]), (1, [4, 5, 6]), (2, [7, 8, 9]), (3, [10, 11, 12]), (4, [13, 14, 15]), (5, [16, 17, 18])] {
            px[i * 4..i * 4 + 3].copy_from_slice(&v);
        }
        let hash_of = |bytes: &[u8]| {
            let mut h: u64 = 0xcbf29ce484222325;
            for b in bytes {
                h = (h ^ u64::from(*b)).wrapping_mul(0x100000001b3);
            }
            h
        };
        let all = [1u8, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18];
        assert_eq!(fnv1a_rgb(&px, 2, [0, 0, 2, 3]), hash_of(&all), "the whole picture, row by row");
        assert_eq!(fnv1a_rgb(&px, 2, [0, 0, 2, 9]), hash_of(&all), "rows the picture does not hold add nothing");
        assert_eq!(fnv1a_rgb(&px, 2, [0, 3, 2, 9]), hash_of(&[]), "a rect starting past the last row holds nothing");
        assert_eq!(fnv1a_rgb(&px, 2, [1, 1, 2, 2]), hash_of(&[10, 11, 12]), "a one-pixel rect hashes its three bytes");
    }

    /// A rect scaled by a pixels-per-point other than one is rounded inward and clipped.
    #[test]
    fn pixel_rect_scales_by_the_pixels_per_point() {
        assert_eq!(pixel_rect(&json!([1.0, 1.0, 2.0, 2.0]), 4.0, 40, 40), Some([4, 4, 12, 12]));
        assert_eq!(pixel_rect(&json!([1.25, 1.25, 1.0, 1.0]), 4.0, 40, 40), Some([5, 5, 9, 9]), "rounded inward");
        assert_eq!(pixel_rect(&json!([-1.0, -1.0, 3.0, 3.0]), 4.0, 40, 40), Some([0, 0, 8, 8]), "clipped at the top left");
        assert_eq!(pixel_rect(&json!([0.0, 0.0, 1000.0, 2.0]), 4.0, 40, 40), Some([0, 0, 40, 8]), "clipped at the right edge");
        assert_eq!(pixel_rect(&json!([0.0, 0.0, 1e30, 1.0]), 1.0, 40, 40), Some([0, 0, 40, 1]), "a huge width saturates, not panics");
        assert_eq!(pixel_rect(&json!([10.5, 10.5, 2.0, 2.0]), 4.0, 40, 40), None, "past the bottom right corner");
    }

    /// The median is the pixel the majority agrees on, and a corner patch that is mostly light
    /// still answers the middle of the patch, not its darkest pixel.
    #[test]
    fn median_at_takes_the_majority_of_its_patch() {
        let mut img = image::RgbaImage::from_pixel(5, 5, image::Rgba([30, 30, 30, 255]));
        // A 4 x 4 dark block in a 5 x 5 field: round (2, 2) the patch is clipped to the picture,
        // so 25 pixels are read and 16 of them are dark, making the median (the 12th) dark.
        for y in 0..4 {
            for x in 0..4 {
                img.put_pixel(x, y, image::Rgba([0, 0, 0, 255]));
            }
        }
        assert_eq!(median_at(&img, egui::pos2(2.0, 2.0), 1.0), [0, 0, 0]);
        // One dark pixel of a light 2 x 2 corner patch: the median is the light one.
        let corner = image::RgbaImage::from_pixel(5, 5, image::Rgba([7, 7, 7, 255]));
        assert_eq!(median_at(&corner, egui::pos2(0.0, 0.0), 1.0), [7, 7, 7]);
    }

    /// Preparing a shot answers the pointer the window holds afterwards, and a second call
    /// changes nothing.
    #[test]
    fn prepare_shot_answers_the_pointer_the_window_holds() {
        let mut h = build(None, Launch::Drawing, true, [800.0, 600.0], None);
        click(&mut h, &json!({"click": [400.0, 300.0]})).expect("click");
        let kept = prepare_shot(&mut h, false, true);
        assert!(kept.is_some(), "keepPointer leaves the pointer where the click put it");
        assert_eq!(kept, prepare_shot(&mut h, false, true), "a second call answers the same pointer");
        assert_eq!(prepare_shot(&mut h, false, false), None, "PointerGone leaves the window with no pointer");
    }

    /// A median patch that hangs off the top-left corner is clipped to the picture before sorting.
    #[test]
    fn median_at_clips_a_patch_at_the_top_left_corner() {
        let mut img = image::RgbaImage::from_pixel(5, 5, image::Rgba([0, 0, 0, 255]));
        for y in 0..5 {
            for x in 0..5 {
                let v = (10 * x + y) as u8;
                img.put_pixel(x, y, image::Rgba([v, v, v, 255]));
            }
        }
        assert_eq!(median_at(&img, egui::pos2(-1.0, -1.0), 1.0), [11, 11, 11]);
    }

    /// A rect that rounds to a zero-area pixel block is refused, and a finite non-zero one is taken.
    #[test]
    fn pixel_rect_refuses_a_rect_that_rounds_to_nothing() {
        assert_eq!(pixel_rect(&json!([0.9, 0.9, 0.2, 0.2]), 1.0, 10, 10), None);
        assert_eq!(pixel_rect(&json!([0.0, 0.0, 1.5, 1.5]), 1.0, 10, 10), Some([0, 0, 1, 1]));
        assert_eq!(pixel_rect(&json!([null, 0.0, 2.0, 2.0]), 1.0, 10, 10), None);
        assert_eq!(pixel_rect(&json!(["0", 0.0, 2.0, 2.0]), 1.0, 10, 10), None);
    }

    /// A rect one pixel wide reads a column of the picture, top row to bottom row, and never runs
    /// on into the next row.
    #[test]
    fn fnv1a_rgb_of_a_one_pixel_wide_rect_reads_a_column() {
        // A 3 x 3 picture of nine distinct colours.
        let mut px = vec![0u8; 3 * 3 * 4];
        for (i, v) in [
            (0usize, [1u8, 2, 3]),
            (1, [4, 5, 6]),
            (2, [7, 8, 9]),
            (3, [10, 11, 12]),
            (4, [13, 14, 15]),
            (5, [16, 17, 18]),
            (6, [19, 20, 21]),
            (7, [22, 23, 24]),
            (8, [25, 26, 27]),
        ] {
            px[i * 4..i * 4 + 3].copy_from_slice(&v);
        }
        let hash_of = |bytes: &[u8]| {
            let mut h: u64 = 0xcbf29ce484222325;
            for b in bytes {
                h = (h ^ u64::from(*b)).wrapping_mul(0x100000001b3);
            }
            h
        };
        assert_eq!(fnv1a_rgb(&px, 3, [2, 0, 3, 3]), hash_of(&[7, 8, 9, 16, 17, 18, 25, 26, 27]), "the right-hand column, top to bottom");
        assert_eq!(fnv1a_rgb(&px, 3, [1, 1, 2, 2]), hash_of(&[13, 14, 15]), "the middle pixel of the middle row");
        assert_eq!(fnv1a_rgb(&px, 3, [0, 0, 1, 1]), hash_of(&[1, 2, 3]), "one pixel alone");
    }

    /// Every RGB byte of the block is read, and no alpha is; the same picture always hashes the
    /// same, so a shot's digest is the picture's identity.
    #[test]
    fn fnv1a_rgb_reads_every_rgb_byte_and_never_an_alpha() {
        let px = vec![0u8; 2 * 2 * 4];
        let first = fnv1a_rgb(&px, 2, [0, 0, 2, 2]);
        assert_eq!(fnv1a_rgb(&px, 2, [0, 0, 2, 2]), first, "the same picture hashes the same");
        for i in 0..16 {
            let mut one = px.clone();
            one[i] = 1;
            let hash = fnv1a_rgb(&one, 2, [0, 0, 2, 2]);
            if i % 4 == 3 {
                assert_eq!(hash, first, "the alpha byte at {i} is not read");
            } else {
                assert_ne!(hash, first, "the byte at {i} is read");
            }
        }
    }

    /// A picture of no pixels answers the median fallback, and a one-pixel picture answers itself
    /// whatever point of it the patch hangs over.
    #[test]
    fn median_at_of_a_tiny_picture_never_panics() {
        let none = image::RgbaImage::new(0, 0);
        assert_eq!(median_at(&none, egui::pos2(0.0, 0.0), 1.0), [0, 0, 0], "no pixels at all");
        let one = image::RgbaImage::from_pixel(1, 1, image::Rgba([3, 5, 8, 255]));
        assert_eq!(median_at(&one, egui::pos2(0.0, 0.0), 1.0), [3, 5, 8], "a one-pixel picture is its own median");
        assert_eq!(median_at(&one, egui::pos2(0.4, 0.4), 1.0), [3, 5, 8], "the patch is clipped to that pixel");
    }

    /// The digest reads the RGB bytes and no alpha at all, whatever any one pixel's alpha is: a
    /// picture whose alphas all differ hashes exactly like the same picture with them zeroed. A
    /// set-up that wrote one byte per pixel instead of the fourth of each would pass a weaker test
    /// and fail this one.
    #[test]
    fn fnv1a_rgb_ignores_every_pixels_alpha_byte() {
        // A 4 x 1 picture of four distinct colours.
        let mut px = vec![0u8; 4 * 4];
        for (i, v) in [(0usize, [1u8, 2, 3]), (1, [250, 251, 252]), (2, [9, 9, 250]), (3, [0, 255, 255])] {
            px[i * 4..i * 4 + 3].copy_from_slice(&v);
        }
        let plain = fnv1a_rgb(&px, 4, [0, 0, 4, 1]);
        for (i, alpha) in [(0usize, 0u8), (1, 1), (2, 128), (3, 255)] {
            px[i * 4 + 3] = alpha;
        }
        assert_eq!(fnv1a_rgb(&px, 4, [0, 0, 4, 1]), plain, "no pixel's alpha is read");
        for a in px.chunks_exact_mut(4) {
            a[3] = 255;
        }
        assert_eq!(fnv1a_rgb(&px, 4, [0, 0, 4, 1]), plain, "an opaque picture is the same picture");
    }

    /// A rect that hangs off the right edge and the bottom at once keeps only the block that is
    /// really there, and that block is read row by row: never down a column.
    #[test]
    fn fnv1a_rgb_clips_a_rect_at_the_right_edge_and_the_bottom_together() {
        // A 2 x 2 picture of four colours.
        let mut px = vec![0u8; 2 * 2 * 4];
        for (i, v) in [(0usize, [1u8, 2, 3]), (1, [4, 5, 6]), (2, [7, 8, 9]), (3, [10, 11, 12])] {
            px[i * 4..i * 4 + 3].copy_from_slice(&v);
        }
        let hash_of = |bytes: &[u8]| {
            let mut h: u64 = 0xcbf29ce484222325;
            for b in bytes {
                h = (h ^ u64::from(*b)).wrapping_mul(0x100000001b3);
            }
            h
        };
        // The only pixel of `[1, 1, 9, 9]` is the bottom-right one.
        assert_eq!(fnv1a_rgb(&px, 2, [1, 1, 9, 9]), hash_of(&[10, 11, 12]), "the corner pixel alone");
        // `[0, 1, 9, 9]` is the second row, left to right.
        assert_eq!(fnv1a_rgb(&px, 2, [0, 1, 9, 9]), hash_of(&[7, 8, 9, 10, 11, 12]), "the last row, in order");
        // The whole picture is one stream of its rows, so the two rows are not read column-wise.
        assert_eq!(fnv1a_rgb(&px, 2, [0, 0, 9, 9]), hash_of(&[1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12]));
        assert_ne!(fnv1a_rgb(&px, 2, [0, 0, 9, 9]), hash_of(&[1, 2, 3, 7, 8, 9, 4, 5, 6, 10, 11, 12]), "not down the columns");
    }

    /// A pixels per point far beyond any real display still answers a block inside the picture, or
    /// none at all: the digest never reads a pixel that is not there, and an unrepresentable origin
    /// is refused rather than wrapped.
    #[test]
    fn pixel_rect_at_a_huge_pixels_per_point_stays_inside_the_picture() {
        let ppp = 1e9;
        let block = pixel_rect(&json!([0.0, 0.0, 1.0, 1.0]), ppp, 40, 40).expect("a rect at the origin is inside");
        assert_eq!(block, [0, 0, 40, 40], "clipped at the picture's far edges");
        assert_eq!(pixel_rect(&json!([2.0, 2.0, 1.0, 1.0]), ppp, 40, 40), None, "its origin is already past the picture");
        assert_eq!(pixel_rect(&json!([f32::MAX as f64, 0.0, 1.0, 1.0]), 1.0, 40, 40), None, "an unrepresentable origin is not wrapped");
        assert_eq!(pixel_rect(&json!([0.0, 0.0, f32::MAX as f64, f32::MAX as f64]), 1.0, 40, 40), Some([0, 0, 40, 40]), "a huge size is clipped");
    }

    /// The pixel a `see` lands on is a median of RGB bytes: two pictures that agree in every RGB
    /// byte and differ in every alpha answer the same median.
    #[test]
    fn median_at_of_pictures_that_differ_only_in_alpha_is_the_same() {
        let paint = |alpha: u8| {
            let mut img = image::RgbaImage::from_pixel(9, 9, image::Rgba([0, 0, 0, 255]));
            for y in 1..8 {
                for x in 1..8 {
                    let v = if (x + y) % 2 == 0 { 0 } else { 200 };
                    img.put_pixel(x, y, image::Rgba([v, v, v, alpha]));
                }
            }
            img
        };
        let clear = paint(0);
        let opaque = paint(255);
        assert_eq!(median_at(&clear, egui::pos2(4.0, 4.0), 1.0), median_at(&opaque, egui::pos2(4.0, 4.0), 1.0), "alpha is not read");
        assert_eq!(median_at(&opaque, egui::pos2(4.0, 4.0), 1.0), [0, 0, 0], "25 of the 49 patch pixels are the dark ones");
    }
}
