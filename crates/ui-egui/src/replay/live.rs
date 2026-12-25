//! The live back end of the step player: a guide section replayed in the running window.
//!
//! A player thread runs the steps against [`LiveDriver`], which sends the window the same control
//! requests the control port takes, on a channel of its own ([`Replay::drain`]): `ui.input` for
//! each raw event, `ui.wait` to let frames pass, `ui.elements` to find a label, `ui.screenshot`
//! for a picture. Between steps it waits for an idle frame and for the pace, and the window paints
//! the step's `say` text as a caption ([`paint_caption`]).
//!
//! Started by the control method `guide.play` (and `cadcraft --play`); `guide.status` reads the
//! progress, `guide.stop` stops after the current step. `ui.scroll_to` is a one-step replay.

use super::{Cx, Driver, expect_break, failed, from_control, play};
use crate::control::ControlRequest;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// The longest a single request of the player may take (a screenshot has its own 8 s deadline).
const REQUEST_TIMEOUT: Duration = Duration::from_secs(60);

/// The most frames the player waits for a labelled widget to stand still.
const STILL_FRAMES: usize = 240;

/// How long the last caption stays after the replay ended.
const CAPTION_LINGER: Duration = Duration::from_millis(1500);

/// Where a replay stands, shared by the player thread and the window.
#[derive(Clone, Debug, Default)]
pub struct Status {
    pub running: bool,
    pub section: String,
    pub title: String,
    /// The step playing now (its index in the section) and the section's step count.
    pub step: usize,
    pub of: usize,
    /// The caption on screen: the playing step's `say` text.
    pub say: Option<String>,
    pub ok: usize,
    pub failed: Vec<(usize, String)>,
    /// Every step's result (`{"step", "result"}`), in order.
    pub results: Vec<Value>,
    pub stopped: bool,
    /// The steps played before this replay and the count to show them out of, when it is one part of
    /// a longer run ([`Options::part`]).
    pub part: Option<(usize, usize)>,
    /// When the replay ended: its caption stays for [`CAPTION_LINGER`], so one that follows at once
    /// takes over without a blink.
    pub ended: Option<std::time::Instant>,
}

impl Status {
    pub fn to_json(&self) -> Value {
        json!({
            "running": self.running,
            "section": self.section,
            "title": self.title,
            "step": self.step,
            "of": self.of,
            "ok": self.ok,
            "failed": self.failed.iter().map(|(i, e)| json!({"step": i, "error": e})).collect::<Vec<_>>(),
            "stopped": self.stopped,
            "passed": !self.running && self.failed.is_empty() && !self.stopped,
        })
    }
}

/// How a replay runs.
#[derive(Clone, Debug)]
pub struct Options {
    /// The wait after each step that shows something, so a person can follow it.
    pub pace: Duration,
    /// The least time a frame of the player takes (the test driver's frames are 0.25 s apart, which
    /// drags and double clicks are timed against).
    pub frame: Duration,
    /// Run the section's `setup` steps too.
    pub setup: bool,
    /// Where shots and `result.json` go.
    pub out: Option<PathBuf>,
    /// The window size the section was written for (the guide's 1600 × 900).
    pub size: [f32; 2],
    /// For a replay that is one part of a longer run: the steps played before it, and the run's step
    /// count. The caption counts through the whole run.
    pub part: Option<(usize, usize)>,
    /// The caption to show until a step brings its own: the last one of the part before.
    pub say: Option<String>,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            pace: Duration::from_millis(600),
            frame: Duration::from_millis(250),
            setup: true,
            out: None,
            size: [1600.0, 900.0],
            part: None,
            say: None,
        }
    }
}

/// A replay the window runs: the player's request channel, its status and its stop switch.
pub struct Replay {
    pub status: Arc<Mutex<Status>>,
    stop: Arc<AtomicBool>,
    rx: Receiver<ControlRequest>,
    /// The agent folders of the request that started it, in force for every request it sends.
    pub roots: Option<Arc<cadcraft_engine::file_access::AutomationRoots>>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Replay {
    /// Plays `steps` of a section on a new player thread. `done` is called on that thread with the
    /// final status.
    pub fn start(
        ctx: &egui::Context,
        section: &str,
        title: &str,
        steps: Vec<Value>,
        options: Options,
        done: impl FnOnce(&Status) + Send + 'static,
    ) -> Result<Self, String> {
        let (tx, rx) = std::sync::mpsc::channel();
        let status = Arc::new(Mutex::new(Status {
            running: true,
            section: section.to_owned(),
            title: title.to_owned(),
            of: steps.len(),
            part: options.part,
            say: options.say.clone(),
            ..Status::default()
        }));
        let stop = Arc::new(AtomicBool::new(false));
        let mut driver = LiveDriver { tx, ctx: ctx.clone(), frame: options.frame, status: status.clone(), pending: Vec::new() };
        let (stop2, status2) = (stop.clone(), status.clone());
        let thread = std::thread::Builder::new()
            .name("cadcraft-replay".into())
            .spawn(move || {
                run(&mut driver, &steps, &options, &stop2);
                let finished = {
                    let mut s = status2.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                    s.running = false;
                    s.ended = Some(std::time::Instant::now());
                    s.clone()
                };
                if let Some(out) = &options.out {
                    let file = json!({"section": finished.section, "status": finished.to_json(), "steps": finished.results});
                    let _ = std::fs::write(out.join("result.json"), serde_json::to_vec_pretty(&file).unwrap_or_default());
                }
                done(&finished);
                driver.ctx.request_repaint();
            })
            .map_err(|e| format!("the replay could not start: {e}"))?;
        Ok(Self { status, stop, rx, roots: None, thread: Some(thread) })
    }

    /// The player's requests waiting for the window.
    pub fn drain(&self) -> Vec<ControlRequest> {
        self.rx.try_iter().collect()
    }

    pub fn running(&self) -> bool {
        self.status.lock().map(|s| s.running).unwrap_or(false)
    }

    /// Stop after the current step.
    pub fn stop(&self) {
        self.stop.store(true, Ordering::Release);
    }

    pub fn status_json(&self) -> Value {
        self.status.lock().map(|s| s.to_json()).unwrap_or(Value::Null)
    }

    /// The caption to paint now: step number, count, title and `say` text.
    pub fn caption(&self) -> Option<(usize, usize, String, String)> {
        let s = self.status.lock().ok()?;
        let say = s.say.clone()?;
        let shown = s.running || s.ended.is_some_and(|t| t.elapsed() < CAPTION_LINGER);
        let (before, of) = s.part.unwrap_or((0, s.of));
        shown.then(|| (before + s.step + 1, of, s.title.clone(), say))
    }
}

impl Drop for Replay {
    fn drop(&mut self) {
        self.stop();
        // The thread ends on its own once its channel is gone; never block the window on it.
        drop(self.thread.take());
    }
}

/// Whether a step only reads (it shows nothing to wait for): an `expect`, or a quiet inspection.
fn hidden(step: &Value) -> bool {
    step.get("expect").is_some() || step.get("quiet").and_then(Value::as_bool) == Some(true) || step.get("inspect").is_some()
}

fn lock(status: &Mutex<Status>) -> std::sync::MutexGuard<'_, Status> {
    status.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// The player loop: every step through the shared player, each `expect` scored against the result
/// of the step before it (as the guide test scores it), paced, until done or stopped.
pub fn run(d: &mut LiveDriver, steps: &[Value], options: &Options, stop: &AtomicBool) {
    // The guide is written for a 1600 × 900 window: ask the window for that size, then go by the
    // size it has (a window manager or a small screen may refuse it).
    d.control("ui.resize", json!({"width": options.size[0], "height": options.size[1]}));
    d.frames(3);
    let window = d.control("ui.inspect", json!({}))["reply"]["window"].clone();
    let size = match (window[0].as_f64(), window[1].as_f64()) {
        (Some(w), Some(h)) if w > 16.0 && h > 16.0 => [w as f32, h as f32],
        _ => options.size,
    };
    let mut cx = Cx { size, render: options.out.is_some(), out: options.out.as_deref(), held: None };
    let mut last: Option<Value> = None;
    for (i, step) in steps.iter().enumerate() {
        if stop.load(Ordering::Acquire) {
            lock(&d.status).stopped = true;
            break;
        }
        if !options.setup && step.get("setup").and_then(Value::as_bool) == Some(true) {
            continue;
        }
        let result = if let Some(expect) = step.get("expect") {
            match last.as_ref() {
                Some(target) => match expect_break(expect, target) {
                    Some(why) => failed(why),
                    None => json!({"ok": true, "reply": {}}),
                },
                None => failed("an expect needs a step before it"),
            }
        } else {
            {
                let mut s = lock(&d.status);
                s.step = i;
                s.say = step.get("say").and_then(Value::as_str).map(str::to_owned).or_else(|| s.say.take());
            }
            d.caption(step.get("say").and_then(Value::as_str), i, steps.len());
            // Wait for an idle frame: nothing queued, nothing building.
            d.control("ui.wait", json!({"frames": 0, "idle": true}));
            // A shot is written as `<name>.png`, as the guide test writes it.
            let step = match step.get("shot").and_then(Value::as_str) {
                Some(name) if !name.ends_with(".png") => {
                    let mut named = step.clone();
                    named["shot"] = json!(format!("{name}.png"));
                    std::borrow::Cow::Owned(named)
                }
                _ => std::borrow::Cow::Borrowed(step),
            };
            let r = play(d, &step, &mut cx).unwrap_or_else(|| failed("a restart is not replayed in the window"));
            d.frames(3);
            if step.get("shot").is_none() {
                last = Some(r.clone());
            }
            r
        };
        {
            let mut s = lock(&d.status);
            if result["ok"] == true {
                s.ok += 1;
            } else {
                let why = result["error"].as_str().unwrap_or("refused").to_owned();
                s.failed.push((i, why));
            }
            s.results.push(json!({"step": i, "result": result}));
        }
        if !hidden(step) && !options.pace.is_zero() {
            std::thread::sleep(options.pace);
        }
    }
    // A drag the section left held is let go.
    if cx.held.is_some() {
        let _ = super::release(d, &mut cx.held);
    }
}

/// The window, through its control requests.
pub struct LiveDriver {
    tx: Sender<ControlRequest>,
    ctx: egui::Context,
    frame: Duration,
    status: Arc<Mutex<Status>>,
    /// Input events not sent yet: they go in one `ui.input` before the next wait or query, so the
    /// window takes them on consecutive frames (one pointer event a frame), as the test driver's
    /// frames do, with no round trip between them.
    pending: Vec<Value>,
}

impl LiveDriver {
    /// Send the input events waiting in [`Self::pending`].
    fn flush(&mut self) {
        if self.pending.is_empty() {
            return;
        }
        let events = std::mem::take(&mut self.pending);
        self.send("ui.input", json!({"events": events}));
    }

    /// A control request as the window answers it (`{"ok", "result" | "error"}`), after the
    /// input waiting to go in.
    fn request(&mut self, method: &str, params: Value) -> Value {
        self.flush();
        self.send(method, params)
    }

    fn send(&mut self, method: &str, params: Value) -> Value {
        let (req, pending) = ControlRequest::new(method, params);
        if self.tx.send(req).is_err() {
            return json!({"ok": false, "error": "the window closed"});
        }
        self.ctx.request_repaint();
        pending.wait(REQUEST_TIMEOUT)
    }

    fn inspect(&mut self) -> Value {
        self.request("ui.inspect", json!({}))
    }

    /// Where the widgets labelled `label` are in the last frame.
    fn label_rects(&mut self, label: &str) -> Vec<egui::Rect> {
        let reply = self.request("ui.elements", json!({"label": label}));
        reply["result"]
            .as_array()
            .map(|a| a.iter().filter(|e| e["source"] == "tree").filter_map(|e| crate::regions::rect_of(&e["rect"])).collect())
            .unwrap_or_default()
    }
}

/// An input event as a `ui.input` entry.
pub fn event_json(event: &egui::Event) -> Option<Value> {
    let button = |b: &egui::PointerButton| match b {
        egui::PointerButton::Secondary => "right",
        egui::PointerButton::Middle => "middle",
        _ => "left",
    };
    Some(match event {
        egui::Event::PointerMoved(p) => json!({"move": [p.x, p.y]}),
        egui::Event::PointerButton { pos, button: b, pressed, modifiers } => {
            json!({(if *pressed { "press" } else { "release" }): [pos.x, pos.y], "button": button(b), "shift": modifiers.shift, "ctrl": modifiers.ctrl})
        }
        egui::Event::MouseWheel { unit, delta, .. } => match unit {
            egui::MouseWheelUnit::Line => json!({"wheel": null, "lines": delta.y}),
            _ => json!({"wheel": null, "dy": delta.y}),
        },
        egui::Event::Key { key, pressed, .. } => json!({"key": key.name(), "pressed": pressed}),
        egui::Event::Text(text) => json!({"text": text}),
        egui::Event::PointerGone => json!({"gone": true}),
        _ => return None,
    })
}

impl Driver for LiveDriver {
    fn control(&mut self, method: &str, params: Value) -> Value {
        from_control(&self.request(method, params))
    }

    fn event(&mut self, event: egui::Event) {
        let Some(mut entry) = event_json(&event) else { return };
        if entry.get("wheel").is_some() {
            // A wheel turns where the pointer is: the step moved it there first.
            let at = self.pointer().map_or([0.0, 0.0], |p| [p.x, p.y]);
            entry["wheel"] = json!(at);
        }
        self.pending.push(entry);
    }

    fn frames(&mut self, n: usize) {
        // The frame that takes the queued input counts as the first.
        self.request("ui.wait", json!({"frames": n.saturating_sub(1).min(600)}));
        // Then the frames' time passes in full, after the input went in: what reads the clock (a
        // right-click held long enough for the menu, the delay that turns a press into a drag) sees
        // at least the test driver's time between two events.
        std::thread::sleep(self.frame.saturating_mul(u32::try_from(n).unwrap_or(u32::MAX)));
    }

    fn quick_frames(&mut self, _n: usize) {
        // The window takes queued pointer events one a frame, so the frames between the events of a
        // double click pass as they go in: the events wait in `pending` for the next wait.
    }

    fn labelled(&mut self, label: &str) -> Vec<egui::Rect> {
        // A panel glides on for a while after a turn of the wheel: a rectangle read meanwhile is not
        // where the click lands. Read until two frames in a row agree.
        let mut rects = self.label_rects(label);
        for _ in 0..STILL_FRAMES {
            self.request("ui.wait", json!({"frames": 1}));
            let next = self.label_rects(label);
            let still = next == rects;
            rects = next;
            if still {
                break;
            }
        }
        rects
    }

    fn render(&mut self) -> Result<image::RgbaImage, String> {
        let reply = self.request("ui.screenshot", json!({"inline": true}));
        if reply["ok"] != true {
            return Err(reply["error"].as_str().unwrap_or("the screenshot failed").to_owned());
        }
        let png = cadcraft_engine::cmd::file::base64_decode(reply["result"]["pngBase64"].as_str().unwrap_or_default())
            .ok_or("the screenshot is not base64")?;
        Ok(image::load_from_memory(&png).map_err(|e| e.to_string())?.to_rgba8())
    }

    fn pixels_per_point(&mut self) -> f32 {
        self.inspect()["result"]["pixelsPerPoint"].as_f64().map_or(1.0, |p| p as f32)
    }

    fn pointer(&mut self) -> Option<egui::Pos2> {
        let p = self.inspect()["result"]["pointer"].clone();
        let n = |i: usize| p.get(i).and_then(Value::as_f64).filter(|x| x.is_finite()).map(|x| x as f32);
        Some(egui::pos2(n(0)?, n(1)?))
    }

    fn run(&mut self, id: &str, params: Value, quiet: bool) -> Value {
        self.control("engine.execute", json!({"command": id, "params": params, "quiet": quiet}))
    }
}

/// The section a `guide.play` request names: `steps` given inline, a section `path` (a folder or a
/// `section.json`), or a section name looked up under `CADCRAFT_GUIDE_SECTIONS` or the guide of
/// the source tree this app was built from. Answers (name, title, steps).
pub fn section_of(p: &Value) -> Result<(String, String, Vec<Value>), String> {
    if let Some(steps) = p.get("steps").and_then(Value::as_array) {
        let name = p.get("section").and_then(Value::as_str).unwrap_or("steps").to_owned();
        return Ok((name, String::new(), steps.clone()));
    }
    let path = match (p.get("path").and_then(Value::as_str), p.get("section").and_then(Value::as_str)) {
        (Some(path), _) => PathBuf::from(path),
        (None, Some(name)) => {
            if name.is_empty() || name.contains(['/', '\\']) || name.starts_with('.') {
                return Err(format!("{name:?} is not a section name"));
            }
            let root = std::env::var_os("CADCRAFT_GUIDE_SECTIONS")
                .map(PathBuf::from)
                .unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/arch3d/guide/sections"));
            root.join(name)
        }
        (None, None) => return Err("guide.play needs `section`, `path` or `steps`".into()),
    };
    let file = if path.is_dir() { path.join("section.json") } else { path.clone() };
    cadcraft_engine::file_access::check_read(&file)?;
    let text = std::fs::read_to_string(&file).map_err(|e| format!("cannot read {}: {e}", file.display()))?;
    let section: Value = serde_json::from_str(&text).map_err(|e| format!("{} is not JSON: {e}", file.display()))?;
    let steps = section.get("steps").and_then(Value::as_array).cloned().ok_or("the section has no steps")?;
    let name = file.parent().and_then(|d| d.file_name()).and_then(|n| n.to_str()).unwrap_or("section").to_owned();
    let title = section.get("title").and_then(Value::as_str).unwrap_or_default().to_owned();
    Ok((name, title, steps))
}

/// The [`Options`] of a `guide.play` request.
pub fn options_of(p: &Value) -> Result<Options, String> {
    let ms = |k: &str, default: Duration| match p.get(k) {
        None | Some(Value::Null) => Ok(default),
        Some(v) => {
            v.as_u64().filter(|n| *n <= 60_000).map(Duration::from_millis).ok_or(format!("{k} must be a whole number of milliseconds up to 60000"))
        }
    };
    let count = |k: &str| match p.get(k) {
        None | Some(Value::Null) => Ok(None),
        Some(v) => v.as_u64().and_then(|n| usize::try_from(n).ok()).map(Some).ok_or(format!("{k} must be a whole number")),
    };
    let defaults = Options::default();
    let out = match p.get("out").and_then(Value::as_str) {
        Some(out) => {
            let dir = PathBuf::from(out);
            cadcraft_engine::file_access::check_write(dir.join("result.json"))?;
            std::fs::create_dir_all(&dir).map_err(|e| format!("cannot make {out}: {e}"))?;
            Some(dir)
        }
        None => None,
    };
    Ok(Options {
        pace: ms("pace_ms", defaults.pace)?,
        frame: ms("frame_ms", defaults.frame)?,
        setup: p.get("setup").and_then(Value::as_bool).unwrap_or(true),
        out,
        size: defaults.size,
        part: match (count("before")?, count("total")?) {
            (Some(before), Some(total)) => Some((before, total)),
            (None, None) => None,
            _ => return Err("`before` and `total` go together".into()),
        },
        say: None,
    })
}

/// Paints the caption of a running replay over the bottom of the window: the step counter, then
/// the `say` text with its `**bold**` spans in the accent colour. Paint only: no widget, no
/// AccessKit node, nothing to click, so it never takes a step's click or shows in `ui.elements`.
pub fn paint_caption(ctx: &egui::Context, caption: Option<(usize, usize, String, String)>, area: egui::Rect) {
    let Some((step, of, title, say)) = caption else { return };
    let t = crate::theme::Tokens::get();
    let mut job = egui::text::LayoutJob::default();
    let font = egui::FontId::proportional(16.0);
    let plain = egui::TextFormat { font_id: font.clone(), color: t.text, ..Default::default() };
    let strong = egui::TextFormat { font_id: font, color: t.accent, ..Default::default() };
    let small = egui::TextFormat { font_id: egui::FontId::proportional(13.0), color: t.text_dim, ..Default::default() };
    let head = if step == 1 && !title.is_empty() { format!("{title}   {step} / {of}\n") } else { format!("{step} / {of}   ") };
    job.append(&head, 0.0, small);
    for (i, part) in say.split("**").enumerate() {
        job.append(part, 0.0, if i % 2 == 1 { strong.clone() } else { plain.clone() });
    }
    job.wrap.max_width = (area.width() - 64.0).clamp(120.0, 900.0);
    let galley = ctx.fonts_mut(|f| f.layout_job(job));
    let pad = egui::vec2(16.0, 10.0);
    let size = galley.size() + pad * 2.0;
    let rect = egui::Rect::from_center_size(egui::pos2(area.center().x, area.bottom() - 24.0 - size.y / 2.0), size);
    let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Tooltip, egui::Id::unique("cadcraft-replay-caption")));
    painter.rect_filled(rect, 8.0, t.panel.gamma_multiply(0.94));
    painter.rect_stroke(rect, 8.0, egui::Stroke::new(1.0, t.border), egui::StrokeKind::Inside);
    painter.galley(rect.min + pad, galley, t.text);
}

/// Paints a pointer where a running replay's pointer is (its events never move the system's own),
/// with a ring while the button is down. Paint only, as the caption is.
pub fn paint_pointer(ctx: &egui::Context) {
    let (at, down) = ctx.input(|i| (i.pointer.latest_pos(), i.pointer.any_down()));
    let Some(at) = at else { return };
    let t = crate::theme::Tokens::get();
    let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Tooltip, egui::Id::unique("cadcraft-replay-pointer")));
    if down {
        painter.circle(at, 14.0, t.accent.gamma_multiply(0.25), egui::Stroke::new(2.0, t.accent));
    }
    let tip = |x: f32, y: f32| at + egui::vec2(x, y);
    let outline = [tip(0.0, 0.0), tip(0.0, 17.0), tip(4.0, 13.2), tip(7.0, 19.5), tip(9.6, 18.3), tip(6.8, 12.2), tip(12.0, 12.0)];
    // The arrow filled in three convex parts, its outline over them.
    for part in [vec![0, 1, 2, 5], vec![0, 5, 6], vec![2, 3, 4, 5]] {
        painter.add(egui::Shape::convex_polygon(part.iter().map(|i: &usize| outline[*i]).collect(), egui::Color32::WHITE, egui::Stroke::NONE));
    }
    painter.add(egui::Shape::closed_line(outline.to_vec(), egui::Stroke::new(1.2, egui::Color32::BLACK)));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_part_of_a_longer_run_counts_through_it() {
        let options = options_of(&json!({"before": 120, "total": 3600})).unwrap();
        assert_eq!(options.part, Some((120, 3600)));
        assert!(options_of(&json!({"before": 120})).is_err());
        let status = Status { step: 4, of: 9, say: Some("Click.".into()), running: true, part: options.part, ..Status::default() };
        let (_tx, rx) = std::sync::mpsc::channel();
        let replay = Replay { status: Arc::new(Mutex::new(status)), stop: Arc::default(), rx, roots: None, thread: None };
        assert_eq!(replay.caption().map(|c| (c.0, c.1)), Some((125, 3600)));
        // Ended: the caption stays a moment, then goes.
        lock(&replay.status).running = false;
        assert!(replay.caption().is_none());
        lock(&replay.status).ended = Some(std::time::Instant::now());
        assert!(replay.caption().is_some());
    }

    /// A panel that still glides: the player's label lookup answers where it comes to rest.
    #[test]
    fn a_label_is_read_once_it_stands_still() {
        let (tx, rx) = std::sync::mpsc::channel::<ControlRequest>();
        let window = std::thread::spawn(move || {
            let mut y = 100.0_f64;
            while let Ok(req) = rx.recv() {
                let answer = match req.method.as_str() {
                    "ui.elements" => json!([{"source": "tree", "rect": [8.0, y, 40.0, 40.0]}]),
                    _ => {
                        y = (y + 30.0).min(376.0);
                        Value::Null
                    }
                };
                let _ = req.reply.send(json!({"ok": true, "result": answer}));
            }
        });
        let status = Arc::new(Mutex::new(Status::default()));
        let mut d = LiveDriver { tx, ctx: egui::Context::default(), frame: Duration::ZERO, status, pending: Vec::new() };
        let rects = d.labelled("Roof Automatic");
        assert_eq!(rects, vec![egui::Rect::from_min_size(egui::pos2(8.0, 376.0), egui::vec2(40.0, 40.0))]);
        drop(d);
        assert!(window.join().is_ok());
    }

    #[test]
    fn every_event_the_player_sends_is_one_ui_input_takes() {
        let events = [
            egui::Event::PointerMoved(egui::pos2(1.0, 2.0)),
            egui::Event::PointerButton {
                pos: egui::pos2(1.0, 2.0),
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            },
            egui::Event::PointerButton {
                pos: egui::pos2(1.0, 2.0),
                button: egui::PointerButton::Secondary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            },
            egui::Event::Key { key: egui::Key::Enter, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::NONE },
            egui::Event::Text("Blue glass".into()),
            egui::Event::PointerGone,
        ];
        for event in &events {
            let entry = event_json(event).expect("sent");
            let back = crate::control::input_events(&entry).expect("taken");
            assert_eq!(back.len(), 1, "{entry}");
            match (event, &back[0]) {
                (egui::Event::Key { key, pressed, .. }, egui::Event::Key { key: k, pressed: p, .. }) => assert_eq!((key, pressed), (k, p)),
                (a, b) => assert_eq!(a, b, "{entry}"),
            }
        }
        let wheel = json!({"wheel": [5.0, 6.0], "lines": -3.0});
        assert_eq!(crate::control::input_events(&wheel).map(|e| e.len()), Ok(2), "a wheel moves the pointer there first");
    }

    #[test]
    fn a_section_name_cannot_climb_out_of_the_guide() {
        for bad in ["../secret", "a/b", ".hidden", ""] {
            assert!(section_of(&json!({"section": bad})).is_err(), "{bad:?}");
        }
        assert!(section_of(&json!({})).is_err());
        let inline = section_of(&json!({"steps": [{"key": "Escape"}]})).expect("inline steps");
        assert_eq!(inline.2.len(), 1);
    }

    #[test]
    fn pacing_options_are_bounded() {
        assert!(options_of(&json!({"pace_ms": 60_001})).is_err());
        assert!(options_of(&json!({"frame_ms": -1})).is_err());
        let o = options_of(&json!({"pace_ms": 0, "frame_ms": 0, "setup": false})).expect("options");
        assert!(o.pace.is_zero() && o.frame.is_zero() && !o.setup);
    }
}
