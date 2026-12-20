//! The guide's step player: what each step of a UI script or guide section
//! (`docs/arch3d/guide/sections/*/section.json`) does to the window, written once against
//! [`Driver`] and run by two back ends:
//!
//! - the UI test driver (`tests/support/ui_runner.rs`), an egui_kittest harness, where a frame is a
//!   harness step;
//! - the live player (`live`), on its own thread beside the running window, through the same
//!   control requests the control port takes (`ui.input`, `ui.wait`, `ui.elements`...).
//!
//! So a section passes or fails live exactly where the guide test passes or fails it.
//!
//! Step kinds: `run`, `control`, `inspect`, `see`, `drag`, `release`, `click`, `key`, `label`,
//! `keyword`, `plan`, `scroll`, `text`, `shot` (and `restart`, which only the test driver does: it
//! rebuilds the app). `expect` is scored by [`expect_break`] against the result of the step it
//! follows.

#[cfg(not(target_arch = "wasm32"))]
pub mod live;
mod steps;

pub use steps::{
    Cx, click, expect_break, fnv1a_rgb, key, median_at, path_pair, pixel_rect, play, prepare_shot, release, scroll, scroll_to, shot, value_kind,
};

use serde_json::{Value, json};

/// What a back end does for the step player.
pub trait Driver {
    /// A control method, answered `{"ok": true, "reply": ..}` or `{"ok": false, "error": ..}`.
    fn control(&mut self, method: &str, params: Value) -> Value;
    /// Queue one raw input event for the next frames.
    fn event(&mut self, event: egui::Event);
    /// Let `n` frames pass (the queued events go in first). Live, at the replay's pace.
    fn frames(&mut self, n: usize);
    /// Let `n` frames pass with no pacing (the two clicks of a double click).
    fn quick_frames(&mut self, n: usize) {
        self.frames(n);
    }
    /// The rects (points) of the widgets labelled exactly `label` in the last frame's element
    /// tree, in tree order (kittest's matching).
    fn labelled(&mut self, label: &str) -> Vec<egui::Rect>;
    /// The picture of the window.
    fn render(&mut self) -> Result<image::RgbaImage, String>;
    fn pixels_per_point(&mut self) -> f32;
    /// Where egui holds the pointer now.
    fn pointer(&mut self) -> Option<egui::Pos2>;
    /// Run a command; with `quiet` it adds no line to the history. Answered like [`Self::control`].
    fn run(&mut self, id: &str, params: Value, quiet: bool) -> Value;
    /// The longest gap between the clicks of a double click, in seconds (the test driver's frames
    /// are long).
    fn set_double_click_delay(&mut self, _seconds: f64) {}
    /// A click the 3D view at `at` could not take because it draws no picture (no GPU): hand the
    /// pane the pixel it would have struck.
    fn click_3d_without_picture(&mut self, _at: egui::Pos2) {}
    /// The caption shown while a step plays (live only): its `say` text, step number and count.
    fn caption(&mut self, _say: Option<&str>, _step: usize, _of: usize) {}
}

/// A reply of [`Driver::control`] from a result.
pub fn answer(reply: Result<Value, String>) -> Value {
    match reply {
        Ok(reply) => json!({"ok": true, "reply": reply}),
        Err(error) => json!({"ok": false, "error": error}),
    }
}

/// A refused step.
pub fn failed(error: impl Into<String>) -> Value {
    json!({"ok": false, "error": error.into()})
}

/// A control reply as it comes from [`crate::control::handle`] (`{"ok", "result" | "error"}`), in
/// the player's form.
pub fn from_control(reply: &Value) -> Value {
    match reply.get("ok").and_then(Value::as_bool) {
        Some(true) => json!({"ok": true, "reply": reply.get("result").cloned().unwrap_or(Value::Null)}),
        _ => failed(reply.get("error").and_then(Value::as_str).unwrap_or("the control method failed")),
    }
}
