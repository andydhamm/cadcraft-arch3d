//! The pieces of one truss in its own upright plane: `u` along it, `z` up.
//!
//! This module knows nothing about a model: a [`Shape`] says where the truss stands and what it fills, and
//! [`Shape::bars`] gives the bottom chords, webs and heels of the truss. The top chords are the roof's rafters and are
//! laid out by [`super::roof`], not here.

use cadcraft_doc::arch::LumberSize;
pub(super) use cadcraft_doc::arch::TrussKind;
use cadcraft_geom::Vec2;

use crate::boards::{Board, Seat, Trim};

/// What a truss piece is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum Piece {
    BottomChord,
    Web,
    Heel,
}

/// One bar of a truss.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Bar {
    pub piece: Piece,
    pub board: Board,
}

/// Where a truss stands and what it fills.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Shape {
    pub kind: TrussKind,
    /// From the outer face of the plate at one bearing to that at the other.
    pub span: (f64, f64),
    /// The tops of the plates: the underside of a level bottom chord. For a scissor truss the plates under its rafters.
    pub foot: f64,
    /// The UNDERSIDE of the top chord over each half, z = a + b * u: up from the low bearing, and down to the other. A
    /// mono truss has one.
    pub under: Vec<(f64, f64)>,
    /// Bottom chords and webs are this (2x4, metric 45x95).
    pub size: LumberSize,
}

/// The least height of a heel at its inner side, of a bottom chord at its end, and the least length of a web (m).
const LEAST_HEEL: f64 = 0.04;
const LEAST_END: f64 = 5e-3;
const LEAST_WEB: f64 = 0.05;
/// The least rise of a top chord that bars can stand under (m per m).
const LEAST_RISE: f64 = 1e-3;
/// Lengths below this are nothing (m).
const NOTHING: f64 = 1e-9;

/// A straight line in the plane of the truss.
#[derive(Clone, Copy, Debug)]
struct Line {
    a: f64,
    b: f64,
}

impl Line {
    fn level(z: f64) -> Line {
        Line { a: z, b: 0.0 }
    }

    fn through((u, z): (f64, f64), b: f64) -> Line {
        Line { a: z - b * u, b }
    }

    fn at(self, u: f64) -> f64 {
        self.a + self.b * u
    }

    fn up(self, by: f64) -> Line {
        Line { a: self.a + by, ..self }
    }

    /// The part of the stretch `on` where this line is no higher than `o`.
    fn below(self, o: Line, (from, to): (f64, f64)) -> Option<(f64, f64)> {
        let (d, rise) = (self.a - o.a, self.b - o.b);
        let (from, to) = match rise {
            r if r > 1e-12 => (from, to.min(-d / r)),
            r if r < -1e-12 => (from.max(-d / r), to),
            _ if d <= 0.0 => (from, to),
            _ => return None,
        };
        (to - from > NOTHING).then_some((from, to))
    }
}

/// The plane of a truss in the house: along it, and where its middle is.
#[derive(Clone, Copy)]
struct Stand {
    d: Vec2,
    n: f64,
    width: f64,
}

impl Stand {
    fn ring(&self, (from, to): (f64, f64)) -> Vec<Vec2> {
        let side = self.width / 2.0;
        [(from, -side), (to, -side), (to, side), (from, side)].map(|(u, v)| self.d * u + self.d.perp() * (self.n + v)).to_vec()
    }

    fn plane(&self, l: Line) -> [f64; 3] {
        [l.b * self.d.x, l.b * self.d.y, l.a]
    }

    /// A board along the truss from `foot` to `top` over the stretch `u`.
    fn along(&self, u: (f64, f64), (foot, top): (Line, Line)) -> Board {
        let z = (foot.at(u.0).min(foot.at(u.1)), top.at(u.0).max(top.at(u.1)));
        let tilt = (foot.b != 0.0 || top.b != 0.0).then(|| [self.plane(foot), self.plane(top)]);
        Board { ring: self.ring(u), z, along: self.d, tilt, ..Default::default() }
    }

    /// The same with its grain upright.
    fn upright(&self, u: (f64, f64), on: (Line, Line)) -> Board {
        Board { along: Vec2::ZERO, ..self.along(u, on) }
    }

    fn trim(&self, u: (f64, f64), to: Line) -> Trim {
        Trim::new(u, self.plane(to))
    }
}

impl Shape {
    /// The middle, under the ridge.
    fn mid(&self) -> f64 {
        (self.span.0 + self.span.1) / 2.0
    }

    /// The underside of the top chord over `u`.
    fn under(&self, u: f64) -> Line {
        let (a, b) = match self.under.as_slice() {
            [_, right] if u > self.mid() => *right,
            [first, ..] => *first,
            [] => (self.foot, 0.0),
        };
        Line { a, b }
    }

    /// The top of the bottom chord over `u`; a scissor truss has one that rises half as steep as the roof.
    fn floor(&self, u: f64) -> Line {
        let (foot, deep) = self.chord(u);
        foot.up(deep)
    }

    /// The underside of the bottom chord over `u`, and how deep it is upright.
    fn chord(&self, u: f64) -> (Line, f64) {
        if self.kind != TrussKind::Scissor {
            return (Line::level(self.foot), self.size.depth);
        }
        let rise = self.under(u).b / 2.0;
        let bearing = if u > self.mid() { self.span.1 } else { self.span.0 };
        (Line::through((bearing, self.foot), rise), self.size.depth * rise.hypot(1.0))
    }

    /// Whether bars can stand in it at all.
    fn is_sound(&self) -> bool {
        let numbers = [self.span.0, self.span.1, self.foot, self.size.width, self.size.depth];
        let halves = if self.kind == TrussKind::Mono { 1 } else { 2 };
        let rises = |k: usize, sign: f64| self.under.get(k).is_some_and(|(a, b)| a.is_finite() && b.is_finite() && b * sign > LEAST_RISE);
        numbers.iter().all(|v| v.is_finite())
            && self.size.width > 0.0
            && self.size.depth > 0.0
            && self.span.1 - self.span.0 > 2.0 * self.size.depth
            && self.under.len() == halves
            && rises(0, 1.0)
            && (halves == 1 || rises(1, -1.0))
            // Over the whole of a level chord there is room for it.
            && (self.kind == TrussKind::Scissor || [self.span.0, self.span.1].iter().all(|u| self.under(*u).at(*u) - self.foot > LEAST_END - 1e-6))
    }

    /// The bottom chords, webs and heels, the truss standing along the unit vector `d` with its middle `n` left of the
    /// origin; nothing for a shape no truss fits in.
    pub(super) fn bars(&self, d: Vec2, n: f64) -> Vec<Bar> {
        if !self.is_sound() || !n.is_finite() || !d.is_finite() || (d.len() - 1.0).abs() > 1e-6 {
            return Vec::new();
        }
        let on = Stand { d, n, width: self.size.width };
        let mut out: Vec<Bar> = self.chords(&on).into_iter().map(|board| Bar { piece: Piece::BottomChord, board }).collect();
        if out.is_empty() {
            return out;
        }
        out.extend(self.webs(&on).into_iter().map(|board| Bar { piece: Piece::Web, board }));
        out.extend(self.heels(&on).into_iter().map(|board| Bar { piece: Piece::Heel, board }));
        out
    }

    fn chords(&self, on: &Stand) -> Vec<Board> {
        let ((lo, hi), mid) = (self.span, self.mid());
        let parts = if self.kind == TrussKind::Scissor { vec![(lo, mid), (mid, hi)] } else { vec![(lo, hi)] };
        let one = |part: (f64, f64)| {
            let middle = (part.0 + part.1) / 2.0;
            let (foot, deep) = self.chord(middle);
            let top = foot.up(deep);
            // Where the roof leaves room for the end of a board.
            let whole = if self.kind == TrussKind::Scissor { foot.up(LEAST_END).below(self.under(middle), part)? } else { part };
            let mut board = on.along(whole, (foot, top));
            let halves: &[(f64, f64)] = if self.under.len() == 2 { &[(lo, mid), (mid, hi)] } else { &[(lo, hi)] };
            for half in halves {
                let stretch = (half.0.max(whole.0), half.1.min(whole.1));
                let under = self.under((half.0 + half.1) / 2.0);
                board.trims.extend(under.below(top, stretch).filter(|_| stretch.1 > stretch.0).map(|u| on.trim(u, under)));
            }
            Some(board)
        };
        parts.into_iter().filter_map(one).collect()
    }

    fn webs(&self, on: &Stand) -> Vec<Board> {
        let ((lo, hi), mid, deep) = (self.span, self.mid(), self.size.depth);
        let at = |t: f64| lo + (hi - lo) * t;
        // Beside a post there is half of it less room.
        let post = deep / 2.0;
        let mut out = Vec::new();
        match self.kind {
            TrussKind::KingPost => out.extend(self.post(on, mid)),
            TrussKind::Fink => {
                for (foot, head, room) in [
                    (at(1.0 / 3.0), at(0.25), (lo, at(1.0 / 3.0))),
                    (at(1.0 / 3.0), mid, (at(1.0 / 3.0), mid)),
                    (at(2.0 / 3.0), mid, (mid, at(2.0 / 3.0))),
                    (at(2.0 / 3.0), at(0.75), (at(2.0 / 3.0), hi)),
                ] {
                    out.extend(self.slanted(on, (foot, head), room));
                }
            }
            TrussKind::Howe => {
                out.extend([at(0.25), mid, at(0.75)].into_iter().filter_map(|u| self.post(on, u)));
                out.extend(self.slanted(on, (mid, at(0.25)), (at(0.25) + post, mid - post)));
                out.extend(self.slanted(on, (mid, at(0.75)), (mid + post, at(0.75) - post)));
            }
            // Its bottom chords come near the top ones at their ends: the webs lean in, from the quarters to the ridge.
            TrussKind::Scissor => {
                out.extend(self.post(on, mid));
                out.extend(self.slanted(on, (at(0.25), mid), (lo, mid - post)));
                out.extend(self.slanted(on, (at(0.75), mid), (mid + post, hi)));
            }
            TrussKind::Mono => {
                out.extend(self.post(on, mid));
                // To the middle of the post at the high end, and up to its face.
                out.extend(self.slanted(on, (mid, hi - post), (mid + post, hi - deep)));
            }
        }
        out
    }

    /// An upright web with its middle at `u`. Under the ridge it is cut level where its corners meet the chords.
    fn post(&self, on: &Stand, u: f64) -> Option<Board> {
        let side = self.size.depth / 2.0;
        let (from, to) = (u - side, u + side);
        let ridge = self.under.len() == 2 && (u - self.mid()).abs() < side;
        let top = if ridge { Line::level(self.under(from).at(from).min(self.under(to).at(to))) } else { self.under(u) };
        let foot = if ridge { Line::level(self.floor(u).at(self.mid())) } else { self.floor(u) };
        ([from, to].iter().all(|u| top.at(*u) - foot.at(*u) > LEAST_WEB)).then(|| on.upright((from, to), (foot, top)))
    }

    /// A web whose middle line goes from the top of the bottom chord at `foot` to the underside of the top chord at
    /// `head`, as far as it lies in `room`.
    fn slanted(&self, on: &Stand, (foot, head): (f64, f64), room: (f64, f64)) -> Option<Board> {
        // Both ends are in one half.
        let half = (room.0 + room.1) / 2.0;
        let (floor, under) = (self.floor(half), self.under(half));
        let (low, high) = (floor.at(foot), under.at(head));
        if !(room.1 - room.0 > LEAST_WEB && high - low > LEAST_WEB && (head - foot).abs() > NOTHING) {
            return None;
        }
        let middle = Line::through((foot, low), (high - low) / (head - foot));
        let side = self.size.depth * middle.b.hypot(1.0) / 2.0;
        let (under_side, upper_side) = (middle.up(-side), middle.up(side));
        // A seat is level: over a sloping chord the web begins where all of it is clear.
        let clear = if floor.b == 0.0 { floor.below(upper_side, room) } else { floor.below(under_side, room) }?;
        let u = floor.below(under, under_side.below(under, clear)?)?;
        if u.1 - u.0 < LEAST_WEB / 2.0 {
            return None;
        }
        let mut board = on.along(u, (under_side, upper_side));
        if floor.b == 0.0 {
            board.seats.extend(under_side.below(floor, u).map(|u| Seat::new(u, floor.a)));
        }
        board.trims.extend(under.below(upper_side, u).map(|u| on.trim(u, under)));
        board.z = (board.z.0.max(low.min(floor.at(u.0)).min(floor.at(u.1))), board.z.1.min(under.at(u.0).max(under.at(u.1))));
        Some(board)
    }

    fn heels(&self, on: &Stand) -> Vec<Board> {
        let ((lo, hi), deep) = (self.span, self.size.depth);
        let one = |u: (f64, f64), inner: f64, always: bool| {
            let half = (u.0 + u.1) / 2.0;
            let (floor, under) = (self.floor(half), self.under(half));
            if !always && under.at(inner) - floor.at(inner) < LEAST_HEEL {
                return None;
            }
            // Over the cut end of a chord there is less of it.
            let u = floor.up(1e-3).below(under, u)?;
            Some(on.upright(u, (floor, under)))
        };
        let high = one((hi - deep, hi), hi - deep, self.kind == TrussKind::Mono);
        one((lo, lo + deep), lo + deep, false).into_iter().chain(high).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const KINDS: [TrussKind; 5] = TrussKind::ALL;

    /// A truss `span` long that starts at 1.0, its plates `low` under the underside of the top chord.
    fn shape(kind: TrussKind, span: f64, rise: f64, low: f64) -> Shape {
        let (lo, hi) = (1.0, 1.0 + span);
        let eave = 2.5;
        let up = Line::through((lo, eave), rise);
        let down = Line::through((hi, eave), -rise);
        let under = if kind == TrussKind::Mono { vec![(up.a, up.b)] } else { vec![(up.a, up.b), (down.a, down.b)] };
        Shape { kind, span: (lo, hi), foot: eave - low, under, size: LumberSize::named("2x4").expect("a 2x4") }
    }

    /// The foot and the top of a board over `u`, as the mesh is made: a notch and a cut take the place of its own.
    fn heights(b: &Board, d: Vec2, n: f64, u: f64) -> Option<(f64, f64)> {
        let (from, to) = crate::panelling::extent(&b.ring, d);
        if u < from || u > to {
            return None;
        }
        let p = d * u + d.perp() * n;
        let on = |plane: [f64; 3]| plane[0] * p.x + plane[1] * p.y + plane[2];
        let [foot, top] = b.tilt.unwrap_or([[0.0, 0.0, b.z.0], [0.0, 0.0, b.z.1]]);
        let seat = b.seats.iter().find(|s| s.from <= u && u <= s.to).map(|s| s.z);
        let trim = b.trims.iter().find(|t| t.from <= u && u <= t.to).map(|t| on(t.plane));
        Some((seat.unwrap_or(on(foot)), trim.unwrap_or(on(top))))
    }

    fn of(bars: &[Bar], piece: Piece) -> Vec<&Board> {
        bars.iter().filter(|b| b.piece == piece).map(|b| &b.board).collect()
    }

    #[test]
    fn the_five_kinds_have_the_webs_their_names_say() {
        for (kind, chords, webs) in
            [(TrussKind::KingPost, 1, 1), (TrussKind::Fink, 1, 4), (TrussKind::Howe, 1, 5), (TrussKind::Scissor, 2, 3), (TrussKind::Mono, 1, 2)]
        {
            for rise in [0.25, 0.5, 1.0] {
                let bars = shape(kind, 7.106, rise, if kind == TrussKind::Scissor { 0.0 } else { 0.3 }).bars(Vec2::X, 0.0);
                assert_eq!((of(&bars, Piece::BottomChord).len(), of(&bars, Piece::Web).len()), (chords, webs), "{kind:?} {rise}");
            }
        }
        // A web is a board of its own depth, not what fills the space between the chords: a fink's inner one is steep.
        let bars = shape(TrussKind::Fink, 7.2, 0.5, 0.3).bars(Vec2::X, 0.0);
        let inner = of(&bars, Piece::Web)[1];
        let (u0, u1) = crate::panelling::extent(&inner.ring, Vec2::X);
        let (foot, top) = heights(inner, Vec2::X, 0.0, (u0 + u1) / 2.0).expect("over its middle");
        let rise = inner.tilt.expect("it is slanted")[0][0];
        assert!(((top - foot) / rise.hypot(1.0) - 0.089).abs() < 1e-9 && rise > 1.0, "{rise} {foot} {top}");
    }

    #[test]
    fn every_bar_lies_between_the_chords() {
        let (d, n) = (Vec2::new(0.6, 0.8), 0.25);
        for kind in KINDS {
            for (span, rise, low) in
                [3.0, 7.106, 12.0].into_iter().flat_map(|s| [0.25, 0.5, 1.0].map(|r| (s, r))).flat_map(|(s, r)| [(s, r, 0.0), (s, r, 0.3)])
            {
                let low = if low == 0.0 && kind != TrussKind::Scissor { LEAST_END } else { low };
                let s = shape(kind, span, rise, low);
                let bars = s.bars(d, n);
                let what = format!("{kind:?} {span} m, {rise}, {low}");
                assert!(!of(&bars, Piece::BottomChord).is_empty() && !of(&bars, Piece::Web).is_empty(), "{what}");
                let steps = 4000;
                for k in 0..=steps {
                    // Not right on a cut, where either side counts.
                    let u = s.span.0 + (s.span.1 - s.span.0) * (f64::from(k) + 0.37) / (f64::from(steps) + 1.0);
                    let mut here: Vec<(f64, f64, usize)> =
                        bars.iter().enumerate().filter_map(|(i, b)| heights(&b.board, d, n, u).map(|(f, t)| (f, t, i))).collect();
                    here.sort_by(|a, b| a.0.total_cmp(&b.0));
                    for (f, t, i) in &here {
                        let bar = &bars[*i];
                        assert!(*t - *f > -1e-6, "{what}: {:?} is turned over at {u}: {f} {t}", bar.piece);
                        assert!(*t <= s.under(u).at(u) + 1e-6, "{what}: {:?} goes into the top chord at {u}", bar.piece);
                        let least = if bar.piece == Piece::BottomChord { s.chord(u).0.at(u) } else { s.floor(u).at(u).min(s.under(u).at(u)) };
                        assert!(*f >= least - 1e-6, "{what}: {:?} goes into the bottom chord at {u}: {f} {least}", bar.piece);
                        assert!(*f >= bar.board.z.0 - 1e-6 && *t <= bar.board.z.1 + 1e-6, "{what}: {:?} leaves its own heights", bar.piece);
                    }
                    // No two stand in one place.
                    for w in here.windows(2) {
                        assert!(w[1].0 >= w[0].1 - 1e-6, "{what}: {:?} and {:?} meet at {u}", bars[w[0].2].piece, bars[w[1].2].piece);
                    }
                }
                let wide = |b: &Bar| crate::panelling::extent(&b.board.ring, d.perp());
                assert!(bars.iter().all(|b| (wide(b).0 - (n - 0.019)).abs() < 1e-9 && (wide(b).1 - (n + 0.019)).abs() < 1e-9), "{what}");
            }
        }
    }

    #[test]
    fn a_bottom_chord_is_cut_to_a_low_heel() {
        // Walls that end at the ceiling: 23.5 mm are left of the chord at its ends, and there is no room for a heel.
        let bars = shape(TrussKind::Fink, 7.106, 0.5, 0.0235).bars(Vec2::X, 0.0);
        let chord = of(&bars, Piece::BottomChord)[0];
        let end = heights(chord, Vec2::X, 0.0, 1.0 + 1e-9).expect("its end");
        assert!((end.1 - end.0 - 0.0235).abs() < 1e-6 && chord.trims.len() == 2, "{end:?}");
        assert!(of(&bars, Piece::Heel).is_empty());
        // With higher walls it is whole, and a heel stands at each end.
        let bars = shape(TrussKind::Fink, 7.106, 0.5, 0.3).bars(Vec2::X, 0.0);
        assert!(of(&bars, Piece::BottomChord)[0].trims.is_empty());
        let heels = of(&bars, Piece::Heel);
        assert_eq!(heels.len(), 2);
        let (from, to) = crate::panelling::extent(&heels[1].ring, Vec2::X);
        assert!((to - 8.106).abs() < 1e-9 && (to - from - 0.089).abs() < 1e-9 && heels[1].along == Vec2::ZERO);
        // The high end of a mono truss has one whatever the low one is like.
        assert_eq!(of(&shape(TrussKind::Mono, 5.0, 0.25, 0.01).bars(Vec2::X, 0.0), Piece::Heel).len(), 1);
    }

    #[test]
    fn hostile_shapes_give_nothing() {
        let good = shape(TrussKind::Howe, 7.0, 0.5, 0.3);
        assert!(!good.bars(Vec2::X, 0.0).is_empty());
        let none = |s: Shape| assert!(s.bars(Vec2::X, 0.0).is_empty(), "{s:?}");
        none(Shape { span: (1.0, 1.0), ..good.clone() });
        none(Shape { span: (8.0, 1.0), ..good.clone() });
        none(Shape { span: (1.0, f64::NAN), ..good.clone() });
        none(Shape { foot: 9.0, ..good.clone() });
        none(Shape { foot: f64::INFINITY, ..good.clone() });
        none(Shape { under: Vec::new(), ..good.clone() });
        none(Shape { under: vec![(2.0, 0.0), (2.0, 0.0)], ..good.clone() });
        none(Shape { under: good.under[..1].to_vec(), ..good.clone() });
        none(Shape { size: LumberSize { depth: 0.0, ..good.size.clone() }, ..good.clone() });
        assert!(good.bars(Vec2::ZERO, 0.0).is_empty() && good.bars(Vec2::X, f64::NAN).is_empty());
        // Small ones and steep ones have what fits, and nothing panics.
        for kind in KINDS {
            for (span, rise) in [(0.1, 0.5), (0.3, 0.5), (1.0, 0.1), (100.0, 0.5), (7.0, 5.0), (7.0, 0.01)] {
                for bar in shape(kind, span, rise, 0.1).bars(Vec2::X, 0.0) {
                    assert!(bar.board.ring.iter().all(|p| p.is_finite()) && bar.board.z.1 > bar.board.z.0, "{kind:?} {span} {rise}");
                }
            }
        }
    }
}
