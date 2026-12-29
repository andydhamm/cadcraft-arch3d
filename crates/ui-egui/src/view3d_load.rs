//! The models of the 3D view, made beside the window. A house is there at once; its garden can hold thousands of plants,
//! whose meshes take seconds ([`cadcraft_arch3d::arrivals`]). A thread makes them, one kind after the other, and the view
//! takes in what is finished a few times a second. The web build has no threads: there every frame makes a few.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, PoisonError};

use cadcraft_arch3d::arrivals::{Arrival, Order, Work};
use web_time::Instant;

use cadcraft_render3d::settle::{FrameShare, PAUSES, Wake};

/// Seconds between two frames that show more models than the one before, at least.
const PAUSE: f64 = 0.4;
/// Seconds of a frame that go into making models where there are no threads.
const SHARE: f64 = 0.012;

type Queue = Arc<Mutex<VecDeque<Order>>>;

/// How the work beside the window is done.
#[derive(Clone)]
pub(crate) struct Beside {
    /// Told from any thread when there is something new to show.
    pub wake: Wake,
    pub threads: bool,
    /// Corners of models and what else the window does itself while it waits.
    pub at_once: usize,
    pub share: FrameShare,
}

pub(crate) struct Loader {
    pub beside: Beside,
    queue: Queue,
    /// A thread is at work on `queue`; it clears this when it finds it empty.
    at_work: Arc<AtomicBool>,
    given_up: Arc<AtomicBool>,
    sender: Sender<Arrival>,
    receiver: Receiver<Arrival>,
    /// What arrived and is not shown yet, and when something was shown last.
    here: Vec<Arrival>,
    last: Option<Instant>,
    /// Seconds a frame takes that draws the view anew.
    pub redraw: f64,
    /// The order the frames work on.
    work: Option<Work>,
}

impl std::fmt::Debug for Loader {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Loader").field("threads", &self.beside.threads).finish_non_exhaustive()
    }
}

impl Drop for Loader {
    fn drop(&mut self) {
        self.given_up.store(true, Ordering::Relaxed);
    }
}

impl Loader {
    /// `wake` is told from any thread when there is something to take in.
    pub fn new(wake: Wake, threads: bool) -> Self {
        let threads = threads && !cfg!(target_arch = "wasm32");
        Loader::of(Beside { wake, threads, at_once: cadcraft_arch3d::arrivals::AT_ONCE, share: FrameShare::default() })
    }

    pub fn of(beside: Beside) -> Self {
        let (sender, receiver) = channel();
        Loader {
            beside,
            queue: Queue::default(),
            at_work: Arc::default(),
            given_up: Arc::default(),
            sender,
            receiver,
            here: Vec::new(),
            last: None,
            redraw: 0.0,
            work: None,
        }
    }

    /// A loader like this one that knows nothing of its orders; dropped, this one gives them up.
    pub fn anew(&self) -> Self {
        let mut anew = Loader::of(self.beside.clone());
        anew.redraw = self.redraw;
        anew
    }

    /// Leave the orders alone, as a thread does that takes long, until [`Loader::go_on`].
    #[cfg(test)]
    pub fn hold(&self) {
        self.at_work.store(true, Ordering::SeqCst);
    }

    /// Make in the frames what was held.
    #[cfg(test)]
    pub fn go_on(&mut self) {
        self.at_work.store(false, Ordering::SeqCst);
        self.beside.threads = false;
    }

    /// Have `orders` made.
    pub fn send(&mut self, orders: Vec<Order>) {
        if orders.is_empty() {
            return;
        }
        self.queue.lock().unwrap_or_else(PoisonError::into_inner).extend(orders);
        if self.beside.threads && !self.at_work.swap(true, Ordering::SeqCst) {
            let (queue, at_work, given_up, sender, wake) =
                (self.queue.clone(), self.at_work.clone(), self.given_up.clone(), self.sender.clone(), self.beside.wake.clone());
            let work = move || make_all(&queue, &at_work, &given_up, &sender, &wake);
            if let Err(e) = std::thread::Builder::new().name("cadcraft-models".into()).spawn(work) {
                log::warn!("3D view: no thread for its models ({e}); they are made in the window's");
                self.at_work.store(false, Ordering::SeqCst);
                self.beside.threads = false;
            }
        }
        if !self.beside.threads {
            (self.beside.wake)();
        }
    }

    /// What is finished and may be shown now, a few times a second and at the end.
    pub fn arrivals(&mut self) -> Vec<Arrival> {
        if !self.beside.threads {
            self.work_a_little();
        }
        self.here.extend(self.receiver.try_iter());
        if self.here.is_empty() {
            return Vec::new();
        }
        let more =
            self.at_work.load(Ordering::SeqCst) || self.work.is_some() || !self.queue.lock().unwrap_or_else(PoisonError::into_inner).is_empty();
        if more && self.last.is_some_and(|t| t.elapsed().as_secs_f64() < PAUSE.max(PAUSES * self.redraw)) {
            return Vec::new();
        }
        self.last = Some(Instant::now());
        std::mem::take(&mut self.here)
    }

    fn work_a_little(&mut self) {
        let start = Instant::now();
        while start.elapsed().as_secs_f64() < SHARE {
            if self.work.is_none() {
                self.work = self.queue.lock().unwrap_or_else(PoisonError::into_inner).pop_front().map(Work::new);
            }
            let Some(work) = &mut self.work else { return };
            if let Some(arrival) = work.step() {
                self.here.push(arrival);
                self.work = None;
            }
        }
        (self.beside.wake)();
    }
}

/// Make the orders of `queue` until it is empty or nobody waits for them any more.
fn make_all(queue: &Queue, at_work: &AtomicBool, given_up: &AtomicBool, sender: &Sender<Arrival>, wake: &Wake) {
    while !given_up.load(Ordering::Relaxed) {
        let next = {
            let mut queue = queue.lock().unwrap_or_else(PoisonError::into_inner);
            let next = queue.pop_front();
            // Under the lock: an order that comes now finds that nobody is at work.
            at_work.store(next.is_some(), Ordering::SeqCst);
            next
        };
        let Some(order) = next else { break };
        let made = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| order.make()));
        let arrival = made.unwrap_or_else(|_| {
            log::warn!("3D view: a model could not be made; its box is shown");
            order.boxes()
        });
        if sender.send(arrival).is_err() {
            return;
        }
        wake();
    }
    // The last arrivals wait for nothing more.
    wake();
}
