//! A way to stop long work from outside: a reader that goes through a large file looks at [`stopped`] now and then, and
//! gives up when whoever waits for it has said so.

use std::cell::RefCell;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// What a reader says that gave up.
pub const STOPPED: &str = "the work was stopped";

thread_local! {
    static STOP: RefCell<Option<Arc<AtomicBool>>> = const { RefCell::new(None) };
}

/// Puts back what was there before, also when the work panics.
struct Restore(Option<Arc<AtomicBool>>);

impl Drop for Restore {
    fn drop(&mut self) {
        STOP.with(|s| *s.borrow_mut() = self.0.take());
    }
}

/// Do `work` on this thread; it may end early once `stop` is set.
pub fn until<T>(stop: &Arc<AtomicBool>, work: impl FnOnce() -> T) -> T {
    let _restore = Restore(STOP.with(|s| s.replace(Some(Arc::clone(stop)))));
    work()
}

/// Whether the work on this thread is to end.
pub fn stopped() -> bool {
    STOP.with(|s| s.borrow().as_ref().is_some_and(|stop| stop.load(Ordering::Relaxed)))
}

/// `Err` once the work on this thread is to end.
pub fn go_on() -> Result<(), String> {
    if stopped() { Err(STOPPED.into()) } else { Ok(()) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_work_that_was_told_to_stops() {
        let stop = Arc::new(AtomicBool::new(false));
        assert!(!stopped());
        until(&stop, || {
            assert!(go_on().is_ok());
            stop.store(true, Ordering::Relaxed);
            assert!(stopped() && go_on().is_err());
            assert!(!until(&Arc::new(AtomicBool::new(false)), stopped));
            assert!(stopped());
        });
        assert!(!stopped());
    }
}
