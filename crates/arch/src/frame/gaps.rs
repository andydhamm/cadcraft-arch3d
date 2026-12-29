//! Whether boards leave more room between them than was asked for.

use cadcraft_geom::Vec2;

use crate::boards::Board;
use crate::panelling::extent;

/// How far apart the places are that are looked at (m).
const STEP: f64 = 0.15;
/// How much more than half the distance between two boards a place may be from the next one (m).
const MORE: f64 = 0.07;
/// The most places that are looked at.
const MOST: f64 = 4e5;

/// Whether some place in the outline `rings` that `counts` names is further from every one of `boards` than it is where
/// they stand `spacing` apart.
pub(super) fn is_open<'a>(rings: &[Vec<Vec2>], boards: impl Iterator<Item = &'a Board>, spacing: f64, counts: impl Fn(Vec2) -> bool) -> bool {
    let all: Vec<Vec2> = rings.iter().flatten().copied().collect();
    let (x, y) = (extent(&all, Vec2::X), extent(&all, Vec2::Y));
    let size = [(x.1 - x.0) / STEP, (y.1 - y.0) / STEP];
    if !(size[0] > 0.0 && size[1] > 0.0 && size[0] * size[1] < MOST) {
        return false;
    }
    let [wide, high] = size.map(|v| v.floor() as usize + 1);
    let at = |i: usize, j: usize| Vec2::new(x.0 + STEP * (i as f64 + 0.5), y.0 + STEP * (j as f64 + 0.5));
    let mut near = vec![false; wide * high];
    let far = spacing / 2.0 + MORE;
    for b in boards {
        let d = if b.along == Vec2::ZERO { Vec2::X } else { b.along.normalized() };
        let (u, v) = (extent(&b.ring, d), extent(&b.ring, d.perp()));
        let (p, q) = (extent(&b.ring, Vec2::X), extent(&b.ring, Vec2::Y));
        let cells = |(lo, hi): (f64, f64), from: f64, most: usize| {
            let cell = |v: f64| ((v - from) / STEP - 0.5).clamp(0.0, most as f64);
            (cell(lo - far).floor() as usize, (cell(hi + far).ceil() as usize + 1).min(most))
        };
        let ((i0, i1), (j0, j1)) = (cells(p, x.0, wide), cells(q, y.0, high));
        for j in j0..j1 {
            for i in i0..i1 {
                let c = at(i, j);
                let off = |v: f64, (lo, hi): (f64, f64)| (lo - v).max(v - hi).max(0.0);
                if off(c.dot(d), u).hypot(off(c.dot(d.perp()), v)) <= far {
                    near[j * wide + i] = true;
                }
            }
        }
    }
    let inside = |p: Vec2| rings.iter().filter(|r| cadcraft_geom::point_in_polygon(r, p)).count() % 2 == 1;
    near.iter().enumerate().filter(|(_, near)| !**near).any(|(k, _)| {
        let p = at(k % wide, k / wide);
        inside(p) && counts(p)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_board_that_is_missing_leaves_a_gap() {
        let ring = |x: (f64, f64), y: (f64, f64)| [(x.0, y.0), (x.1, y.0), (x.1, y.1), (x.0, y.1)].map(|(x, y)| Vec2::new(x, y)).to_vec();
        let boards: Vec<Board> = (0..=10)
            .map(|k| Board { ring: ring((0.6 * f64::from(k), 0.6 * f64::from(k) + 0.04), (0.0, 4.0)), along: Vec2::Y, ..Default::default() })
            .collect();
        let floor = [ring((0.0, 6.04), (0.0, 4.0))];
        assert!(!is_open(&floor, boards.iter(), 0.6, |_| true));
        let some = || boards.iter().enumerate().filter(|(k, _)| *k != 4).map(|(_, b)| b);
        assert!(is_open(&floor, some(), 0.6, |_| true));
        // Not where nothing is to be, and not where they were to stand that far apart.
        assert!(!is_open(&floor, some(), 0.6, |p| p.x < 1.8) && !is_open(&floor, some(), 1.2, |_| true));
    }
}
