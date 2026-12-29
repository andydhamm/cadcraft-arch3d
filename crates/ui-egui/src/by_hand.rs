//! Whether an answer comes from the person at the computer. A question that only a person may answer has a [`Gate`].
//!
//! Programs drive the window through input of their own: the control channel, an agent, the guide's player. It all goes in
//! through [`CadApp::take_synthetic_batch`](crate::CadApp::take_synthetic_batch), and `synthetic_injected` marks the pass
//! that gets it. An answer counts when the input that gives it is the computer's own: the button of the mouse went down and
//! up again, or a key was pressed, or a screen reader asked for it, in passes without any program's input. It is the origin
//! of the input that decides, and never how long ago a program did something.
//!
//! A question also takes no answer until it has been on the screen unchanged for a moment: a click that was on its way
//! when it came up, or when something in it moved, was meant for something else.

use std::hash::{DefaultHasher, Hash, Hasher};

/// How long a question must be there unchanged before it can be answered (s).
const RIPE_AFTER: f64 = 0.5;
/// And how many frames: what was pressed during the frame that brought it, however long that took, arrives in the next.
const RIPE_FRAMES: u32 = 3;

#[derive(Debug, Default)]
pub(crate) struct Gate {
    /// What was on the screen, as a number.
    face: u64,
    /// When that was first shown, by the clock of the input, and the frames that have shown it.
    since: Option<f64>,
    frames: u32,
    /// The frame looked at last, and the last one with a program's input.
    frame: Option<u64>,
    program_frame: Option<u64>,
    /// The mouse button is down, pressed by a person on a question that could be answered.
    pressed: bool,
    /// The keyboard may be where a program put it.
    program_focus: bool,
    by_hand: bool,
}

impl Gate {
    /// Look at the input of this pass, before the question is drawn. `injected`: a program's input is in it.
    pub(crate) fn look(&mut self, ctx: &egui::Context, injected: bool) {
        let frame = ctx.cumulative_frame_nr();
        if injected {
            self.program_frame = Some(frame);
        }
        // A later pass of the same frame still answers to the frame's input.
        let program = self.program_frame == Some(frame);
        if self.frame != Some(frame) {
            self.frame = Some(frame);
            self.frames = self.frames.saturating_add(1);
        }
        let now = ctx.input(|i| i.time);
        let since = *self.since.get_or_insert(now);
        let ripe = self.frames >= RIPE_FRAMES && now - since >= RIPE_AFTER;
        self.by_hand = false;
        if program {
            (self.pressed, self.program_focus) = (false, true);
        } else {
            ctx.input(|i| i.events.iter().for_each(|e| self.take(e, ripe)));
        }
        if self.program_focus {
            ctx.memory_mut(|m| m.focused().into_iter().for_each(|id| m.surrender_focus(id)));
        }
        if !ripe {
            ctx.request_repaint_after(std::time::Duration::from_millis(60));
        }
    }

    /// An event of the computer's own input.
    fn take(&mut self, event: &egui::Event, ripe: bool) {
        use egui::{Event, Key};
        match event {
            Event::PointerButton { button: egui::PointerButton::Primary, pressed: true, .. } => (self.pressed, self.program_focus) = (ripe, false),
            Event::PointerButton { button: egui::PointerButton::Primary, .. } => self.by_hand |= std::mem::take(&mut self.pressed),
            Event::Key { key: Key::Tab, pressed: true, .. } => self.program_focus = false,
            Event::Key { key: Key::Enter | Key::Space | Key::Escape, pressed: true, repeat: false, .. } => {
                self.by_hand |= ripe && !self.program_focus;
            }
            Event::AccessKitActionRequest(request) if request.action == egui::accesskit::Action::Click => self.by_hand |= ripe,
            _ => {}
        }
    }

    /// Whether the question can be answered now; its buttons are grey until then.
    pub(crate) fn is_ripe(&self, ctx: &egui::Context) -> bool {
        self.frames >= RIPE_FRAMES && self.since.is_some_and(|since| ctx.input(|i| i.time) - since >= RIPE_AFTER)
    }

    /// Whether what is pressed in this pass is pressed by a person.
    pub(crate) fn by_hand(&self) -> bool {
        self.by_hand
    }

    /// Say what is on the screen, after it was drawn. When that is something else than before, the wait begins again.
    pub(crate) fn shows(&mut self, face: impl Hash) {
        let mut h = DefaultHasher::new();
        face.hash(&mut h);
        let face = h.finish();
        if self.face != face {
            (self.face, self.since, self.frames, self.pressed) = (face, None, 0, false);
        }
    }
}
