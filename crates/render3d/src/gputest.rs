//! Test-only helpers for GPU tests that must not hang the test binary.

use std::collections::BTreeSet;
use std::future::Future;
use std::io::Write;
use std::task::{Context, Poll};
use std::time::{Duration, Instant};

/// Adds `test` to the skipped set and, the first time it is seen, gives the line to print.
fn skip_line(skipped: &mut BTreeSet<String>, test: &str) -> Option<String> {
    // This module's own tests ask for devices without being GPU tests.
    (!test.contains("gputest::") && skipped.insert(test.to_string()))
        .then(|| format!("GPU tests skipped so far: {} (no adapter; latest {test})", skipped.len()))
}

/// Passes a device through; when there is none, counts the calling test as skipped. The line goes
/// straight to stderr, which the test harness does not capture, so the last one is the total.
fn noted<T>(found: Option<T>) -> Option<T> {
    static SKIPPED: std::sync::Mutex<BTreeSet<String>> = std::sync::Mutex::new(BTreeSet::new());
    if found.is_none() {
        let mut skipped = SKIPPED.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(line) = skip_line(&mut skipped, std::thread::current().name().unwrap_or("unnamed")) {
            let _ = writeln!(std::io::stderr(), "{line}");
        }
    }
    found
}

/// Try to obtain a wgpu device and queue without blocking for longer than one poll.
///
/// Returns `None` when no adapter is available or the adapter/device request future
/// is not ready after a single poll.
pub(crate) fn device_and_queue() -> Option<(wgpu::Device, wgpu::Queue)> {
    noted(new_device_and_queue())
}

fn new_device_and_queue() -> Option<(wgpu::Device, wgpu::Queue)> {
    let instance = crate::offscreen::headless_instance();
    // A held turn is Pending, so bound the wait instead of reading a busy turn as no adapter.
    let request = async {
        let _turn = crate::adapter::adapter_turn().await;
        let adapter = instance.request_adapter(&wgpu::RequestAdapterOptions::default()).await.ok()?;
        adapter.request_device(&wgpu::DeviceDescriptor::default()).await.ok()
    };
    let (device, queue) = poll_bounded(request, SHARED_DEVICE_BUDGET)??;
    Some((crate::offscreen::kept_for_the_process(device), queue))
}

/// One device for every GPU test in this binary, created once on a helper thread and given
/// [`SHARED_DEVICE_BUDGET`] to appear. `None` (tests skip) without an adapter or when the driver
/// does not answer in time. Sharing one device keeps parallel tests from each opening their own,
/// which is what made test binaries hang on a busy GPU.
pub(crate) fn shared_device() -> Option<(wgpu::Device, wgpu::Queue)> {
    static SHARED: std::sync::OnceLock<Option<(wgpu::Device, wgpu::Queue)>> = std::sync::OnceLock::new();
    noted(SHARED.get_or_init(|| crate::offscreen::device_within(SHARED_DEVICE_BUDGET)).clone())
}

/// One compute device (the software adapter) for every path-tracer test in this binary; `None`
/// (tests skip) without one.
pub(crate) fn shared_compute() -> Option<crate::pathtrace::ComputeGpu> {
    static SHARED: std::sync::OnceLock<Option<crate::pathtrace::ComputeGpu>> = std::sync::OnceLock::new();
    noted(SHARED.get_or_init(|| crate::pathtrace::request_compute(crate::adapter::AdapterChoice::Fallback, false).ok().flatten()).clone())
}

/// One compute device on the software adapter with ray queries asked for (llvmpipe offers them), for the
/// hardware-ray-query path's tests; `None` without one. Its `ray_query` is false where the adapter has none.
pub(crate) fn shared_compute_rq() -> Option<crate::pathtrace::ComputeGpu> {
    static SHARED: std::sync::OnceLock<Option<crate::pathtrace::ComputeGpu>> = std::sync::OnceLock::new();
    noted(SHARED.get_or_init(|| crate::pathtrace::request_compute(crate::adapter::AdapterChoice::Fallback, true).ok().flatten()).clone())
}

/// How long [`shared_device`] waits for the adapter and device.
pub(crate) const SHARED_DEVICE_BUDGET: Duration = Duration::from_secs(30);

/// Poll `fut` until it resolves or `budget` elapses, sleeping 5 ms between polls.
pub(crate) fn poll_bounded<F: Future>(fut: F, budget: Duration) -> Option<F::Output> {
    let mut fut = Box::pin(fut);
    let waker = futures::task::noop_waker();
    let mut cx = Context::from_waker(&waker);
    let start = Instant::now();
    loop {
        match fut.as_mut().poll(&mut cx) {
            Poll::Ready(output) => return Some(output),
            Poll::Pending => {}
        }
        if Instant::now().duration_since(start) >= budget {
            return None;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shared_device_is_created_once() {
        let start = Instant::now();
        let a = shared_device();
        let b = shared_device();
        assert_eq!(a.is_some(), b.is_some());
        assert!(start.elapsed() < SHARED_DEVICE_BUDGET + Duration::from_secs(5));
    }

    #[test]
    fn gputest_helper_returns_none_or_a_device_without_hanging() {
        let _ = device_and_queue();

        let start = Instant::now();
        let val = poll_bounded(async { 42u32 }, Duration::from_secs(1));
        assert_eq!(val, Some(42));
        assert!(start.elapsed() < Duration::from_secs(5));

        let start = Instant::now();
        let val = poll_bounded(futures::future::pending::<u32>(), Duration::from_millis(20));
        assert!(val.is_none());
        assert!(start.elapsed() >= Duration::from_millis(15));
    }

    #[test]
    fn poll_bounded_resolves_after_polls() {
        let fut = async { 99u32 };
        let val = poll_bounded(fut, Duration::from_secs(1));
        assert_eq!(val, Some(99));
    }

    #[test]
    fn each_skipped_test_is_counted_once() {
        let mut skipped = BTreeSet::new();
        assert!(skip_line(&mut skipped, "a::one").is_some_and(|l| l.starts_with("GPU tests skipped so far: 1 ")));
        assert_eq!(skip_line(&mut skipped, "a::one"), None);
        assert_eq!(skip_line(&mut skipped, "gputest::tests::helper"), None);
        assert!(skip_line(&mut skipped, "a::two").is_some_and(|l| l.starts_with("GPU tests skipped so far: 2 ")));
    }

    #[test]
    fn poll_bounded_zero_budget() {
        let start = Instant::now();
        let val = poll_bounded(futures::future::pending::<u32>(), Duration::from_secs(0));
        assert!(val.is_none());
        assert!(start.elapsed() < Duration::from_secs(1));
    }

    #[test]
    fn shared_device_consistent_multiple_calls() {
        let results: Vec<bool> = (0..5).map(|_| shared_device().is_some()).collect();
        assert!(results.iter().all(|&r| r == results[0]));
    }
}
