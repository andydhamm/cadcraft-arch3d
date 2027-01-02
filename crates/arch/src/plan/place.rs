//! Places for labels: next to what they are about and clear of everything drawn already.

use std::collections::BTreeMap;

use cadcraft_geom::{Vec2, point_in_polygon};

/// The side of a cell of the grid the lines are found by (m).
const CELL: f64 = 1.0;
/// A line through more cells than this is tested against every label.
const MOST_CELLS: i64 = 4000;

/// How wide each character from the space to `~` is in the drafting font, in tenths of a sixth of its height.
const WIDTHS: [u8; 95] = [
    32, 20, 32, 42, 40, 48, 52, 20, 28, 28, 32, 52, 20, 52, 20, 44, 40, 40, 40, 40, 40, 40, 40, 40, 40, 40, 20, 20, 48, 52, 48, 36, 54, 36, 42, 42,
    42, 38, 36, 42, 44, 16, 32, 42, 34, 48, 44, 44, 42, 44, 42, 40, 32, 44, 36, 48, 40, 36, 40, 28, 28, 28, 32, 32, 20, 38, 38, 36, 38, 36, 24, 38,
    38, 16, 20, 34, 16, 60, 38, 38, 38, 38, 26, 34, 24, 38, 32, 44, 34, 32, 34, 28, 16, 28, 48,
];
/// The widest letter there is, for a character without a width of its own, and the gap after each.
const WIDEST: u8 = 60;
const GAP: f64 = 16.0;

/// How wide `text` is in the drafting font when it is `height` high.
pub fn text_width(text: &str, height: f64) -> f64 {
    let one = |c: char| u8::try_from(c).ok().and_then(|b| WIDTHS.get(usize::from(b).checked_sub(32)?)).copied().unwrap_or(WIDEST);
    let all: f64 = text.chars().map(|c| f64::from(one(c)) + GAP).sum();
    (all - GAP).max(0.0) / 60.0 * height
}

/// How high `text` is with the strokes that reach past its letters: brackets, slashes and tails go a third of the
/// height below the line. The same on both sides of its middle.
pub fn text_height(text: &str, height: f64) -> f64 {
    if text.contains(['(', ')', '/', '[', ']', '|', '$', 'g', 'j', 'p', 'q', 'y', 'Q', ';']) { height * 5.0 / 3.0 } else { height }
}

/// `rotation` turned so that text along it reads from the left or from below.
pub fn upright(rotation: f64) -> f64 {
    let (s, c) = rotation.sin_cos();
    // A line straight up reads from below, whatever the last digit of its angle.
    if c < -1e-9 || (c.abs() <= 1e-9 && s < 0.0) { (-s).atan2(-c) } else { s.atan2(c) }
}

/// A rectangle for a text or an arrow: its middle, the way it runs, and its sides.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spot {
    pub at: Vec2,
    /// The unit vector along it.
    pub along: Vec2,
    pub width: f64,
    pub height: f64,
}

impl Spot {
    pub fn new(at: Vec2, along: Vec2, (width, height): (f64, f64)) -> Spot {
        Spot { at, along, width, height }
    }

    pub fn corners(&self) -> [Vec2; 4] {
        let (u, v) = (self.along * (self.width / 2.0), self.along.perp() * (self.height / 2.0));
        [self.at - u - v, self.at + u - v, self.at + u + v, self.at - u + v]
    }

    /// Whether the line from `a` to `b` runs through it.
    fn crossed(&self, a: Vec2, b: Vec2) -> bool {
        self.within(a, b).is_some()
    }

    /// The part of the line from `a` to `b` within it, as shares of its length.
    pub fn within(&self, a: Vec2, b: Vec2) -> Option<(f64, f64)> {
        let local = |p: Vec2| (((p - self.at).dot(self.along)), ((p - self.at).dot(self.along.perp())));
        let ((ax, ay), (bx, by)) = (local(a), local(b));
        let (mut t0, mut t1) = (0.0_f64, 1.0_f64);
        for (p, q, half) in [(ax, bx, self.width / 2.0), (ay, by, self.height / 2.0)] {
            let d = q - p;
            if d.abs() < 1e-12 {
                if p.abs() >= half {
                    return None;
                }
                continue;
            }
            let (e, f) = ((-half - p) / d, (half - p) / d);
            t0 = t0.max(e.min(f));
            t1 = t1.min(e.max(f));
        }
        (t0 < t1 - 1e-12).then_some((t0, t1))
    }
}

/// What a place with another text in it counts as, in lines.
pub(super) const TAKEN: usize = 100;

/// What is drawn already.
#[derive(Clone, Debug, Default)]
pub struct Drawn {
    lines: Vec<[Vec2; 2]>,
    cells: BTreeMap<(i64, i64), Vec<usize>>,
    long: Vec<usize>,
    solids: Vec<Vec<Vec2>>,
    /// Floors that a text about something outside them does not go on.
    others: Vec<Vec<Vec2>>,
    bounds: Option<(Vec2, Vec2)>,
}

/// Whether `spot` lies on the shape `ring` or over its edge.
fn meets(ring: &[Vec2], spot: &Spot) -> bool {
    point_in_polygon(ring, spot.at) || ring.iter().zip(ring.iter().cycle().skip(1)).any(|(a, b)| spot.crossed(*a, *b))
}

fn cell(p: Vec2) -> (i64, i64) {
    ((p.x / CELL).floor() as i64, (p.y / CELL).floor() as i64)
}

/// The cells of the box round `points`, or `None` when they are too many.
fn cells(points: &[Vec2]) -> Option<Vec<(i64, i64)>> {
    let lo = points.iter().fold(Vec2::new(f64::INFINITY, f64::INFINITY), |a, p| Vec2::new(a.x.min(p.x), a.y.min(p.y)));
    let hi = points.iter().fold(Vec2::new(f64::NEG_INFINITY, f64::NEG_INFINITY), |a, p| Vec2::new(a.x.max(p.x), a.y.max(p.y)));
    let ((x0, y0), (x1, y1)) = (cell(lo), cell(hi));
    let (w, h) = (x1.saturating_sub(x0).saturating_add(1), y1.saturating_sub(y0).saturating_add(1));
    (w.saturating_mul(h) <= MOST_CELLS).then(|| (x0..=x1).flat_map(|x| (y0..=y1).map(move |y| (x, y))).collect())
}

impl Drawn {
    pub fn line(&mut self, a: Vec2, b: Vec2) {
        if !(a.is_finite() && b.is_finite()) {
            return;
        }
        let (lo, hi) = self.bounds.unwrap_or((a, a));
        let low = |p: Vec2, q: Vec2| Vec2::new(p.x.min(q.x), p.y.min(q.y));
        let high = |p: Vec2, q: Vec2| Vec2::new(p.x.max(q.x), p.y.max(q.y));
        self.bounds = Some((low(low(lo, a), b), high(high(hi, a), b)));
        let k = self.lines.len();
        self.lines.push([a, b]);
        match cells(&[a, b]) {
            Some(cells) => cells.into_iter().for_each(|c| self.cells.entry(c).or_default().push(k)),
            None => self.long.push(k),
        }
    }

    /// The outline of a closed shape.
    pub fn ring(&mut self, ring: &[Vec2]) {
        for (a, b) in ring.iter().zip(ring.iter().cycle().skip(1)) {
            self.line(*a, *b);
        }
    }

    /// A place that is taken as a whole.
    pub fn take(&mut self, spot: &Spot) {
        let corners = spot.corners();
        if corners.iter().all(|p| p.is_finite()) {
            self.ring(&corners);
            self.solids.push(corners.to_vec());
        }
    }

    /// The outline of a floor that only texts about what is on it go on.
    pub fn keep_off(&mut self, ring: Vec<Vec2>) {
        self.others.push(ring);
    }

    /// The box round everything drawn.
    pub fn bounds(&self) -> Option<(Vec2, Vec2)> {
        self.bounds
    }

    /// How many lines run through `spot`, a place that is taken counting as many.
    pub fn hits(&self, spot: &Spot) -> usize {
        let corners = spot.corners();
        let crossed = |k: &usize| self.lines.get(*k).is_some_and(|[a, b]| spot.crossed(*a, *b));
        let mut found: Vec<usize> = match cells(&corners) {
            Some(cells) => cells.iter().filter_map(|c| self.cells.get(c)).flatten().chain(&self.long).copied().filter(|k| crossed(k)).collect(),
            None => (0..self.lines.len()).filter(crossed).collect(),
        };
        found.sort_unstable();
        found.dedup();
        found.len() + TAKEN * self.solids.iter().filter(|s| meets(s, spot)).count()
    }

    /// Whether a line from `a` to `b` runs over a place that is taken.
    pub fn is_taken(&self, a: Vec2, b: Vec2) -> bool {
        a.dist(b) > 1e-6 && {
            let line = Spot::new(a.lerp(b, 0.5), (b - a).normalized(), (a.dist(b), 1e-3));
            self.solids.iter().any(|s| meets(s, &line))
        }
    }

    /// The first of `spots` nothing runs through, else the one with the fewest lines in it, and how many those are. What
    /// the text says is about something at `about`: the floors to keep off that this is not on are taken.
    pub fn best(&self, spots: impl IntoIterator<Item = Spot>, about: Vec2) -> Option<(Spot, usize)> {
        let others: Vec<&Vec<Vec2>> = self.others.iter().filter(|r| !point_in_polygon(r, about)).collect();
        let mut best: Option<(Spot, usize)> = None;
        for spot in spots {
            let hits = self.hits(&spot) + 100 * others.iter().filter(|r| meets(r, &spot)).count();
            if hits == 0 {
                return Some((spot, 0));
            }
            if best.as_ref().is_none_or(|(_, n)| hits < *n) {
                best = Some((spot, hits));
            }
        }
        best
    }
}

/// `wanted` places along a line moved as little as they must so that each is `apart` from the next; in rising order.
pub fn spread(wanted: &[f64], apart: f64) -> Vec<f64> {
    // Runs that touch are moved together, each to the middle of what its members want.
    let mut runs: Vec<(f64, usize)> = Vec::new();
    for (k, u) in wanted.iter().enumerate() {
        runs.push((u - k as f64 * apart, 1));
        while let [.., (a, n), (b, m)] = runs.as_slice()
            && a > b
        {
            let (n, m) = (*n, *m);
            let mean = (a * n as f64 + b * m as f64) / (n + m) as f64;
            runs.truncate(runs.len() - 2);
            runs.push((mean, n + m));
        }
    }
    runs.iter().flat_map(|(at, n)| std::iter::repeat_n(*at, *n)).enumerate().map(|(k, at)| at + k as f64 * apart).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spot(x: f64, y: f64, along: Vec2) -> Spot {
        Spot::new(Vec2::new(x, y), along, (2.0, 0.2))
    }

    #[test]
    fn a_place_is_free_where_no_line_runs_through_it() {
        let mut d = Drawn::default();
        d.line(Vec2::new(-50.0, 0.0), Vec2::new(50.0, 0.0));
        assert_eq!((d.hits(&spot(0.0, 0.05, Vec2::X)), d.hits(&spot(0.0, 0.15, Vec2::X))), (1, 0));
        assert_eq!(d.hits(&spot(0.0, 0.9, Vec2::Y)), 1, "it stands across the line");
        // A label is taken as a whole, also where none of its edges is met.
        let mut d = Drawn::default();
        d.take(&Spot { width: 9.0, height: 5.0, ..spot(0.0, 0.0, Vec2::X) });
        assert!(d.hits(&spot(0.0, 0.0, Vec2::X)) > 0);
        let free = spot(0.0, 3.0, Vec2::X);
        assert_eq!(d.best([spot(0.0, 0.0, Vec2::X), free], Vec2::ZERO), Some((free, 0)));
        // Rather over lines than over a part of a label.
        let over = spot(5.0, 0.0, Vec2::X);
        let lines = spot(20.0, 0.0, Vec2::X);
        (0..6).for_each(|k| d.line(Vec2::new(19.5 + 0.2 * f64::from(k), -1.0), Vec2::new(19.5 + 0.2 * f64::from(k), 1.0)));
        assert_eq!(d.best([over, lines], Vec2::ZERO), Some((lines, 6)));
        // Lines past counting cells are met too.
        d.line(Vec2::new(-1e6, 20.0), Vec2::new(1e6, 20.0));
        d.line(Vec2::new(f64::NAN, 20.0), Vec2::new(1e6, 20.0));
        assert_eq!(d.hits(&spot(7.0, 20.0, Vec2::X)), 1);
    }

    #[test]
    fn labels_are_spread_no_more_than_they_must_and_keep_their_order() {
        let at = spread(&[0.0, 0.1, 0.12, 3.0], 0.5);
        assert!(at.windows(2).all(|w| w[1] - w[0] >= 0.5 - 1e-9), "{at:?}");
        assert!((at[3] - 3.0).abs() < 1e-9 && ((at[0] + at[1] + at[2]) / 3.0 - 0.22 / 3.0).abs() < 1e-9, "{at:?}");
        assert_eq!(spread(&[1.0, 2.0], 0.5), [1.0, 2.0]);
        assert!(spread(&[], 0.5).is_empty());
    }

    #[test]
    fn text_reads_from_the_left_or_from_below() {
        use std::f64::consts::{FRAC_PI_2, PI};
        for (is, want) in
            [(0.0, 0.0), (PI, 0.0), (FRAC_PI_2, FRAC_PI_2), (-FRAC_PI_2, FRAC_PI_2), (3.0 * FRAC_PI_2, FRAC_PI_2), (0.75 * PI, -0.25 * PI)]
        {
            assert!((upright(is) - want).abs() < 1e-9, "{is}");
        }
    }

    #[test]
    fn empty_drawn_is_free_and_unbounded() {
        let d = Drawn::default();
        let s = spot(0.0, 0.0, Vec2::X);
        assert_eq!(d.hits(&s), 0);
        assert!(d.bounds().is_none());
        assert!(!d.is_taken(Vec2::ZERO, Vec2::new(1.0, 0.0)));
        assert_eq!(d.best([s], Vec2::ZERO), Some((s, 0)));
    }

    #[test]
    fn spot_within_covers_a_line_inside_it() {
        let s = Spot::new(Vec2::new(0.5, 0.0), Vec2::X, (4.0, 1.0));
        assert_eq!(s.within(Vec2::ZERO, Vec2::new(1.0, 0.0)), Some((0.0, 1.0)));
    }

    #[test]
    fn spot_within_misses_a_parallel_line() {
        let s = Spot::new(Vec2::ZERO, Vec2::X, (1.0, 1.0));
        assert_eq!(s.within(Vec2::new(10.0, 0.0), Vec2::new(20.0, 0.0)), None);
    }

    #[test]
    fn text_width_is_linear_in_height() {
        assert_eq!(text_width("", 2.0), 0.0);
        let one = text_width("Ab", 1.0);
        assert!((text_width("Ab", 2.0) - 2.0 * one).abs() < 1e-12);
    }

    #[test]
    fn text_height_only_stretches_when_strokes_do() {
        assert_eq!(text_height("AB", 0.2), 0.2);
        assert!((text_height("Ag", 0.2) - 0.2 * 5.0 / 3.0).abs() < 1e-12);
    }

    #[test]
    fn upright_is_non_finite_for_non_finite_rotation() {
        assert!(upright(f64::NAN).is_nan());
    }
}
