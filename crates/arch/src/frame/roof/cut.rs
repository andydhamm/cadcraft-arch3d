//! Straight pieces cut out of an outline: a strip as wide as a board, cut at both ends along what it meets there.

use cadcraft_geom::Vec2;

/// How far beside a line it is looked at, so that what only touches it does not count (m).
const BESIDE: f64 = 1e-6;
/// The least length of a piece (m).
const SHORTEST: f64 = 0.02;
/// A corner this near to the line between its neighbours is none (m).
const IN_LINE: f64 = 1.5e-3;
/// How far the end of a piece can jump at a side of the outline that runs along it (m).
const JUMP: f64 = 2e-3;

/// The edges of `ring`, each from its corner to the next.
pub(in crate::frame) fn sides(ring: &[Vec2]) -> impl Iterator<Item = (Vec2, Vec2)> + '_ {
    ring.iter().copied().zip(ring.iter().copied().cycle().skip(1))
}

/// A piece along `d`, `across` left of the origin: its foot and its far end, each from its right side to its left one as
/// `(left, along)`.
#[derive(Clone, Debug, PartialEq)]
pub(in crate::frame) struct Run {
    pub d: Vec2,
    pub from: Vec<Vec2>,
    pub to: Vec<Vec2>,
}

impl Run {
    /// Its outline, counter-clockwise, its right side first.
    pub fn ring(&self) -> Vec<Vec2> {
        let at = |p: &Vec2| self.d * p.y + self.d.perp() * p.x;
        let first = self.from.first();
        first.into_iter().chain(&self.to).chain(self.from.iter().skip(1).rev()).map(at).collect()
    }

    /// The stretch all of its width covers.
    pub fn along(&self) -> (f64, f64) {
        let from = self.from.iter().map(|p| p.y).fold(f64::NEG_INFINITY, f64::max);
        (from, self.to.iter().map(|p| p.y).fold(f64::INFINITY, f64::min))
    }

    /// The part between `a` and `b`, cut square there; `None` when nothing is left.
    pub fn between(&self, (a, b): (f64, f64)) -> Option<Run> {
        let (from, to) = self.along();
        let flat = |line: &[Vec2], u: f64| line.iter().map(|p| Vec2::new(p.x, u)).collect::<Vec<_>>();
        let ends = |line: &[Vec2]| [line.first(), line.last()].into_iter().flatten().copied().collect::<Vec<_>>();
        let out = Run {
            d: self.d,
            from: if a > from { flat(&ends(&self.from), a) } else { self.from.clone() },
            to: if b < to { flat(&ends(&self.to), b) } else { self.to.clone() },
        };
        let (from, to) = out.along();
        (to - from > SHORTEST).then_some(out)
    }
}

/// Where the line `v` left of the origin along `d` is inside the outline `edges`, by even and odd crossings.
pub(in crate::frame) fn inside(edges: &[(Vec2, Vec2)], d: Vec2, v: f64) -> Vec<(f64, f64)> {
    let n = d.perp();
    let mut at: Vec<f64> = Vec::new();
    for (p, q) in edges {
        let (a, b) = (p.dot(n) - v, q.dot(n) - v);
        if (a > 0.0) != (b > 0.0) {
            at.push(p.lerp(*q, a / (a - b)).dot(d));
        }
    }
    at.sort_by(f64::total_cmp);
    let mut out: Vec<(f64, f64)> = Vec::new();
    for w in at.chunks_exact(2) {
        match out.last_mut().filter(|last| w[0] - last.1 < BESIDE) {
            Some(last) => last.1 = w[1],
            None => out.push((w[0], w[1])),
        }
    }
    out
}

/// One end of a piece as it is cut, `line` from right to left over `across`; `up` for the far one. A cut that would leave
/// a hollow end is square.
fn ends(mut line: Vec<Vec2>, across: (f64, f64), up: bool) -> Vec<Vec2> {
    let least = |line: &[Vec2]| {
        let u = line.iter().map(|p| p.y);
        if up { u.fold(f64::INFINITY, f64::min) } else { u.fold(f64::NEG_INFINITY, f64::max) }
    };
    let square = |u: f64| vec![Vec2::new(across.0, u), Vec2::new(across.1, u)];
    if line.windows(2).any(|w| (w[1].x - w[0].x).abs() < 4.0 * BESIDE && (w[1].y - w[0].y).abs() > JUMP) {
        return square(least(&line));
    }
    if let Some(p) = line.first_mut() {
        p.x = across.0;
    }
    if let Some(p) = line.last_mut() {
        p.x = across.1;
    }
    let mut out: Vec<Vec2> = Vec::with_capacity(line.len());
    for p in line {
        while let [.., a, b] = out.as_slice() {
            // On the line between its neighbours, or a point that another one lies on.
            let off = (*b - *a).cross(p - *a).abs() / a.dist(p).max(1e-9);
            if off > IN_LINE && b.dist(p) > 1e-5 {
                break;
            }
            out.pop();
        }
        out.push(p);
    }
    // The far end is an arch over the piece, the near one hangs under it.
    let sign = if up { 1.0 } else { -1.0 };
    let hollow = out.windows(3).any(|w| (w[1] - w[0]).cross(w[2] - w[1]) * sign > 1e-9);
    if hollow { square(least(&out)) } else { out }
}

/// The pieces of the strip from `across.0` to `across.1` left of the origin along `d` that lie within the outline
/// `edges` with their whole width.
pub(in crate::frame) fn runs(edges: &[(Vec2, Vec2)], d: Vec2, across: (f64, f64)) -> Vec<Run> {
    let n = d.perp();
    let (lo, hi) = (across.0 + BESIDE, across.1 - BESIDE);
    if !(hi > lo) || !d.is_finite() || !lo.is_finite() || !hi.is_finite() {
        return Vec::new();
    }
    // What crosses the strip at all.
    let near: Vec<(Vec2, Vec2)> =
        edges.iter().copied().filter(|(p, q)| p.dot(n).max(q.dot(n)) > across.0 && p.dot(n).min(q.dot(n)) < across.1).collect();
    let mut at = vec![lo, hi];
    for p in near.iter().flat_map(|(p, q)| [p, q]) {
        let v = p.dot(n);
        at.extend([v - BESIDE, v + BESIDE].into_iter().filter(|v| *v > lo && *v < hi));
    }
    at.sort_by(f64::total_cmp);
    let lines: Vec<(f64, Vec<(f64, f64)>)> = at.into_iter().map(|v| (v, inside(&near, d, v))).collect();
    let mut whole: Vec<(f64, f64)> = vec![(f64::NEG_INFINITY, f64::INFINITY)];
    for (_, free) in &lines {
        whole = whole.iter().flat_map(|a| free.iter().map(move |b| (a.0.max(b.0), a.1.min(b.1)))).filter(|s| s.1 - s.0 > SHORTEST).collect();
    }
    let run = |(from, to): (f64, f64)| {
        let mid = (from + to) / 2.0;
        let on = lines.iter().filter_map(|(v, free)| free.iter().find(|s| s.0 < mid && s.1 > mid).map(|s| (*v, *s)));
        let (from, to): (Vec<Vec2>, Vec<Vec2>) = on.map(|(v, s)| (Vec2::new(v, s.0), Vec2::new(v, s.1))).unzip();
        Run { d, from: ends(from, across, false), to: ends(to, across, true) }
    };
    whole.into_iter().map(run).collect()
}

/// What is left of the convex `ring` on the left of the line from `at` along `way`.
pub(in crate::frame) fn left_of(ring: &[Vec2], at: Vec2, way: Vec2) -> Vec<Vec2> {
    let off = |p: Vec2| way.cross(p - at);
    let mut out = Vec::with_capacity(ring.len() + 1);
    for (p, q) in sides(ring) {
        let (a, b) = (off(p), off(q));
        if a >= 0.0 {
            out.push(p);
        }
        if (a >= 0.0) != (b >= 0.0) {
            out.push(p.lerp(q, a / (a - b)));
        }
    }
    out.dedup_by(|p, q| p.dist(*q) < 1e-6);
    while out.len() > 1 && out[0].dist(out[out.len() - 1]) < 1e-6 {
        out.pop();
    }
    if out.len() < 3 { Vec::new() } else { out }
}

/// What two convex rings have in common.
pub(in crate::frame) fn common(a: &[Vec2], b: &[Vec2]) -> Vec<Vec2> {
    sides(b).filter(|(p, q)| p.dist(*q) > 1e-9).fold(a.to_vec(), |out, (p, q)| if out.is_empty() { out } else { left_of(&out, p, q - p) })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ring(points: &[(f64, f64)]) -> Vec<(Vec2, Vec2)> {
        sides(&points.iter().map(|(x, y)| Vec2::new(*x, *y)).collect::<Vec<_>>()).collect()
    }

    /// Along +y: `left` is -x.
    fn along(points: &[(f64, f64)], x: (f64, f64)) -> Vec<(f64, f64)> {
        runs(&ring(points), Vec2::Y, (-x.1, -x.0)).iter().map(Run::along).collect()
    }

    #[test]
    fn a_strip_is_cut_along_what_it_meets() {
        let trapezoid = [(0.0, 0.0), (10.0, 0.0), (6.0, 4.0), (4.0, 4.0)];
        let near = |a: &[(f64, f64)], b: &[(f64, f64)]| {
            a.len() == b.len() && a.iter().zip(b).all(|(a, b)| (a.0 - b.0).abs() < 1e-5 && (a.1 - b.1).abs() < 1e-5)
        };
        assert!(near(&along(&trapezoid, (4.9, 5.0)), &[(0.0, 4.0)]));
        let jack = runs(&ring(&trapezoid), Vec2::Y, (-2.1, -2.0));
        assert!(near(&[jack[0].along()], &[(0.0, 2.0)]), "{jack:?}");
        let area = crate::poly::ring_area(&jack[0].ring());
        assert!((area - 0.1 * 2.05).abs() < 1e-6, "one end at a slant: {area}");
        // Half outside, and past it.
        assert!(along(&trapezoid, (-0.05, 0.05)).is_empty() && along(&trapezoid, (11.0, 11.1)).is_empty());
        // Under the point where both slants meet the end is pointed.
        let gable = runs(&ring(&[(0.0, 0.0), (10.0, 0.0), (5.0, 5.0)]), Vec2::Y, (-5.05, -4.95));
        assert_eq!(gable[0].ring().len(), 5, "{gable:?}");
    }

    #[test]
    fn a_strip_ends_where_the_outline_steps_in() {
        // Narrow over 3.0 on the right of x = 2.
        let step = [(0.0, 0.0), (5.0, 0.0), (5.0, 3.0), (2.0, 3.0), (2.0, 6.0), (0.0, 6.0)];
        let to = |x: (f64, f64)| along(&step, x).iter().map(|s| s.1).collect::<Vec<_>>();
        assert!((to((1.0, 1.1))[0] - 6.0).abs() < 1e-5 && (to((1.95, 2.05))[0] - 3.0).abs() < 1e-5);
        // A slot across it leaves two pieces.
        let slot = [(0.0, 0.0), (4.0, 0.0), (4.0, 2.0), (1.0, 2.0), (1.0, 3.0), (4.0, 3.0), (4.0, 5.0), (0.0, 5.0)];
        assert_eq!(along(&slot, (2.0, 2.1)).len(), 2);
        assert_eq!(along(&slot, (0.98, 1.02)).len(), 2);
    }

    #[test]
    fn a_ring_is_cut_by_a_line_and_by_another_one() {
        let square = [(0.0, 0.0), (2.0, 0.0), (2.0, 2.0), (0.0, 2.0)].map(|(x, y)| Vec2::new(x, y));
        let half = left_of(&square, Vec2::new(0.5, 0.0), -Vec2::Y);
        assert!((crate::poly::ring_area(&half) - 3.0).abs() < 1e-9, "{half:?}");
        assert!(left_of(&square, Vec2::new(-1.0, 0.0), Vec2::Y).is_empty());
        let by = square.map(|p| p + Vec2::new(1.5, 1.5));
        assert!((crate::poly::ring_area(&common(&square, &by)) - 0.25).abs() < 1e-9);
    }
}
