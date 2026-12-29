//! How far a fetch is, and its cancel.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering};

/// What a fetch is doing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Stage {
    #[default]
    Connecting,
    Downloading,
    Checking,
    Unpacking,
    Installing,
}

const STAGES: [Stage; 5] = [Stage::Connecting, Stage::Downloading, Stage::Checking, Stage::Unpacking, Stage::Installing];

#[derive(Debug, Default)]
struct Shared {
    stage: AtomicU8,
    done: AtomicU64,
    of: AtomicU64,
    cancelled: Arc<AtomicBool>,
}

/// Shared between the fetch and whoever shows it; clones are the same one.
#[derive(Clone, Debug, Default)]
pub struct Progress(Arc<Shared>);

impl Progress {
    /// Begin `stage`, which has `of` parts.
    pub(crate) fn enter(&self, stage: Stage, of: u64) {
        let i = STAGES.iter().position(|s| *s == stage).unwrap_or_default();
        if self.0.stage.swap(i as u8, Ordering::Relaxed) != i as u8 {
            self.0.done.store(0, Ordering::Relaxed);
        }
        self.0.of.store(of, Ordering::Relaxed);
    }

    pub(crate) fn reach(&self, done: u64) {
        self.0.done.store(done, Ordering::Relaxed);
    }

    pub fn stage(&self) -> Stage {
        STAGES.get(usize::from(self.0.stage.load(Ordering::Relaxed))).copied().unwrap_or_default()
    }

    /// The parts of the stage that are done, and how many there are.
    pub fn parts(&self) -> (u64, u64) {
        (self.0.done.load(Ordering::Relaxed), self.0.of.load(Ordering::Relaxed))
    }

    /// Stop the fetch: it ends within a moment and leaves nothing.
    pub fn cancel(&self) {
        self.0.cancelled.store(true, Ordering::Relaxed);
    }

    /// What long work on another thread looks at ([`cadcraft_doc::work::until`]).
    pub(crate) fn stop(&self) -> Arc<AtomicBool> {
        Arc::clone(&self.0.cancelled)
    }

    pub fn cancelled(&self) -> bool {
        self.0.cancelled.load(Ordering::Relaxed)
    }
}
