//! Work done on several threads at once, where there are threads.

/// `one` of every item of `work`, in order. Off the web several threads share the work out when it is `heavy`; an item
/// whose thread failed is done again here, where a failure is this caller's.
pub fn map<T: Sync, R: Send>(work: &[T], heavy: bool, one: impl Fn(&T) -> R + Sync) -> Vec<R> {
    let threads = if heavy { threads().min(work.len()) } else { 1 };
    if threads < 2 {
        return work.iter().map(one).collect();
    }
    let next = std::sync::atomic::AtomicUsize::new(0);
    let share = || {
        let mut done = Vec::new();
        while let Some((i, item)) = Some(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed)).and_then(|i| Some((i, work.get(i)?))) {
            done.push((i, one(item)));
        }
        done
    };
    let mut out: Vec<Option<R>> = work.iter().map(|_| None).collect();
    std::thread::scope(|scope| {
        let running: Vec<_> = (0..threads).map(|_| scope.spawn(share)).collect();
        for (i, r) in running.into_iter().filter_map(|t| t.join().ok()).flatten() {
            if let Some(slot) = out.get_mut(i) {
                *slot = Some(r);
            }
        }
    });
    out.into_iter().zip(work).map(|(r, item)| r.unwrap_or_else(|| one(item))).collect()
}

/// How many threads do heavy work: half of what the computer has, so that a window beside them keeps answering.
pub fn threads() -> usize {
    if cfg!(target_arch = "wasm32") { 1 } else { std::thread::available_parallelism().map_or(1, |n| (n.get() / 2).clamp(1, 8)) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_order_is_that_of_the_work() {
        let work: Vec<usize> = (0..1000).collect();
        let want: Vec<usize> = work.iter().map(|i| i * i).collect();
        assert_eq!(map(&work, true, |i| i * i), want);
        assert_eq!(map(&work, false, |i| i * i), want);
        assert!(map(&[] as &[usize], true, |i| *i).is_empty());
    }

    #[test]
    fn what_a_failed_thread_left_is_done_by_the_caller() {
        let here = std::thread::current().id();
        let work: Vec<usize> = (0..100).collect();
        let out = map(&work, true, |i| {
            assert!(*i != 17 || std::thread::current().id() == here, "a thread fails");
            i + 1
        });
        assert_eq!(out, (1..101).collect::<Vec<_>>());
    }
}
