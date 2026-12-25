//! For tests: one house, its walls drawn every way round.

use cadcraft_doc::ArchModel;

/// `m` with the walls `which` drawn from their other end, their openings where they were.
pub(crate) fn turned(m: &ArchModel, which: impl Fn(usize) -> bool) -> ArchModel {
    let mut m = m.clone();
    for (_, w) in m.walls.iter_mut().enumerate().filter(|(i, _)| which(*i)) {
        std::mem::swap(&mut w.start, &mut w.end);
        let len = w.start.dist(w.end);
        m.openings.iter_mut().filter(|o| o.host == w.id).for_each(|o| o.offset = len - o.offset);
    }
    m
}

/// `m` with all its walls turned, then with each of them turned by itself.
pub(crate) fn every_way(m: &ArchModel) -> Vec<ArchModel> {
    std::iter::once(turned(m, |_| true)).chain((0..m.walls.len()).map(|k| turned(m, |i| i == k))).collect()
}
