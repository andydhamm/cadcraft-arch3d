//! The pieces of one truss in its own upright plane.
//!
//! This module knows nothing about a model: a [`Shape`] says where the truss stands and what it fills, and
//! [`Shape::bars`] gives the bottom chords, webs and heels of the truss. The top chords are the roof's rafters and are
//! laid out by [`super::roof`], not here.

use cadcraft_doc::arch::LumberSize;
use cadcraft_geom::Vec2;

use crate::boards::{Board, Seat, Trim};

/// The kind of truss, which says which webs fill it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum TrussKind {
    KingPost,
    Fink,
    Howe,
    Scissor,
    Mono,
}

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

const EPS: f64 = 1e-9;
const MIN_BAR: f64 = 1e-6;
const MIN_HEEL: f64 = 0.04;
const MIN_THICK: f64 = 0.005;
const MONO_TOP_INSET: f64 = 0.045;

fn finite(v: f64) -> bool {
    v.is_finite()
}

fn unit(d: Vec2) -> Option<Vec2> {
    let len = (d.x * d.x + d.y * d.y).sqrt();
    (finite(d.x) && finite(d.y) && finite(len) && len > EPS).then(|| Vec2::new(d.x / len, d.y / len))
}

fn perp(d: Vec2) -> Vec2 {
    Vec2::new(-d.y, d.x)
}

fn point(d: Vec2, p: Vec2, n: f64, u: f64, across: f64) -> Vec2 {
    Vec2::new(d.x * u + p.x * n + p.x * across, d.y * u + p.y * n + p.y * across)
}

fn ring(d: Vec2, p: Vec2, n: f64, u0: f64, u1: f64, width: f64) -> Vec<Vec2> {
    let half = width / 2.0;
    vec![point(d, p, n, u0, -half), point(d, p, n, u1, -half), point(d, p, n, u1, half), point(d, p, n, u0, half)]
}

fn plane(slope: f64, d: Vec2, u0: f64, z0: f64) -> [f64; 3] {
    [slope * d.x, slope * d.y, z0 - slope * u0]
}

fn z_on(plane: &[f64; 3], p: Vec2) -> f64 {
    plane[0] * p.x + plane[1] * p.y + plane[2]
}

fn plane_from_u(slope: f64, d: Vec2, u: f64, z: f64) -> [f64; 3] {
    [slope * d.x, slope * d.y, z - slope * u]
}

fn under_plane(a: f64, b: f64, d: Vec2) -> [f64; 3] {
    [b * d.x, b * d.y, a]
}

fn slope_depth(depth: f64, slope: f64) -> f64 {
    depth * (1.0 + slope * slope).sqrt()
}

fn clip(a: f64, b: f64, lo: f64, hi: f64) -> Option<(f64, f64)> {
    let from = a.max(lo);
    let to = b.min(hi);
    (finite(from) && finite(to) && to - from > MIN_BAR).then_some((from, to))
}

fn below_span(slope: f64, z0: f64, level: f64, lo: f64, hi: f64) -> Option<(f64, f64)> {
    if slope > EPS {
        clip(lo, (level - z0) / slope, lo, hi)
    } else if slope < -EPS {
        clip((level - z0) / slope, hi, lo, hi)
    } else if z0 < level {
        Some((lo, hi))
    } else {
        None
    }
}

fn make_board(part: &'static str, ring: Vec<Vec2>, z: (f64, f64), along: Vec2, seats: Vec<Seat>, trims: Vec<Trim>) -> Board {
    let mut board = Board { part, ring, z, along, ..Board::default() };
    board.bevel = 0.0;
    board.seats = seats;
    board.trims = trims;
    board.material = None;
    board
}

impl Shape {
    fn usable(&self) -> bool {
        let width = f64::from(self.size.width);
        let depth = f64::from(self.size.depth);
        let (lo, hi) = (self.span.0, self.span.1);
        finite(lo)
            && finite(hi)
            && finite(self.foot)
            && finite(width)
            && finite(depth)
            && width > EPS
            && depth > EPS
            && hi - lo > 1e-4
            && !self.under.is_empty()
            && self.under.len() <= 2
            && self.under.iter().all(|(a, b)| finite(*a) && finite(*b))
    }

    fn under_line(&self, u: f64) -> Option<(f64, f64)> {
        if self.under.len() == 1 || u <= (self.span.0 + self.span.1) / 2.0 { self.under.first().copied() } else { self.under.get(1).copied() }
    }

    fn under_at(&self, u: f64) -> f64 {
        self.under_line(u).map_or(self.foot, |(a, b)| a + b * u)
    }

    fn under_range(&self, k: usize) -> (f64, f64) {
        if self.under.len() == 1 {
            (self.span.0, self.span.1)
        } else if k == 0 {
            (self.span.0, (self.span.0 + self.span.1) / 2.0)
        } else {
            ((self.span.0 + self.span.1) / 2.0, self.span.1)
        }
    }

    fn chord_slope(&self, _u: f64) -> f64 {
        if self.kind == TrussKind::Scissor {
            self.under.first().map_or(0.0, |(_, b)| 0.5 * b)
        } else {
            // A level bottom chord has no slope of its own.
            0.0
        }
    }

    fn chord_foot(&self, u: f64) -> f64 {
        if self.kind != TrussKind::Scissor {
            return self.foot;
        }
        let mid = (self.span.0 + self.span.1) / 2.0;
        let bearing = if u <= mid { self.span.0 } else { self.span.1 };
        let slope = self.under_line(u).map_or(0.0, |(a, b)| 0.5 * b);
        self.foot + slope * (u - bearing)
    }

    fn chord_top(&self, u: f64) -> f64 {
        if self.kind != TrussKind::Scissor {
            return self.foot + f64::from(self.size.depth);
        }
        let slope = self.under_line(u).map_or(0.0, |(a, b)| 0.5 * b);
        let depth = slope_depth(f64::from(self.size.depth), slope);
        self.chord_foot(u) + depth
    }

    fn bottom_top(&self, u: f64) -> f64 {
        // A scissor's bottom chord rises with the roof, so its top is what its webs stand on; a level chord's top is
        // clipped by the top chord's underside where that lies lower.
        if self.kind == TrussKind::Scissor {
            self.chord_top(u)
        } else {
            (self.foot + f64::from(self.size.depth)).min(self.under_at(u)).max(self.foot)
        }
    }

    fn trim_intervals(&self, d: Vec2, slope: f64, z0: f64, u0: f64, u1: f64) -> Vec<Trim> {
        let c = z0 - slope * u0;
        let (u_lo, u_hi) = if u0 <= u1 { (u0, u1) } else { (u1, u0) };
        let mut out = Vec::new();
        for k in 0..self.under.len() {
            let (lo, hi) = self.under_range(k);
            let (a, b) = self.under[k];
            let ds = slope - b;
            let dc = a - c;
            let (from, to) = if ds > EPS {
                (dc / ds, f64::MAX)
            } else if ds < -EPS {
                (f64::MIN, dc / ds)
            } else if c > a {
                (f64::MIN, f64::MAX)
            } else {
                continue;
            };
            // A corner can measure a hair inside the intended stretch after the plan rotation; trim a little past
            // both ends so no corner is left above the top chord's underside.
            if let Some((from, to)) = clip(from, to, lo.max(u_lo) - EPS, hi.min(u_hi) + EPS) {
                out.push(Trim::new((from, to), under_plane(a, b, d)));
            }
        }
        out
    }

    fn bottom_bar(&self, d: Vec2, n: f64, u0: f64, u1: f64, slope: f64, z0: f64) -> Option<Bar> {
        let p = perp(d);
        let upright = slope_depth(f64::from(self.size.depth), slope);
        let foot = plane(slope, d, u0, z0);
        let top = plane(slope, d, u0, z0 + upright);
        let trims = self.trim_intervals(d, slope, z0 + upright, u0, u1);
        let mut board = make_board(
            "truss-bottom-chord",
            ring(d, p, n, u0, u1, f64::from(self.size.width)),
            (z_on(&foot, point(d, p, n, u0, 0.0)), z_on(&top, point(d, p, n, u0, 0.0))),
            d,
            Vec::new(),
            trims,
        );
        board.tilt = Some([foot, top]);
        Some(Bar { piece: Piece::BottomChord, board })
    }

    fn heel(&self, d: Vec2, n: f64, outer: f64, inner: f64, always: bool) -> Option<Bar> {
        let p = perp(d);
        let bottom = self.bottom_top(inner);
        let top = self.under_at(inner);
        if !(always || top - bottom >= MIN_HEEL) || top <= bottom + MIN_BAR {
            return None;
        }
        let (u0, u1) = if outer <= inner { (outer, inner) } else { (inner, outer) };
        let foot = plane(0.0, d, u0, bottom);
        let top_plane = plane(0.0, d, u0, top);
        let trims = self.trim_intervals(d, 0.0, top, u0, u1);
        Some(Bar {
            piece: Piece::Heel,
            board: make_board("truss-heel", ring(d, p, n, u0, u1, f64::from(self.size.width)), (bottom, top), d, Vec::new(), trims),
        })
    }

    fn high_end(&self) -> f64 {
        if self.under_at(self.span.1) >= self.under_at(self.span.0) { self.span.1 } else { self.span.0 }
    }

    fn panel(&self, t: f64) -> f64 {
        let (lo, hi) = (self.span.0, self.span.1);
        lo + t.clamp(0.0, 1.0) * (hi - lo)
    }

    fn web(&self, d: Vec2, n: f64, bt: f64, tt: f64) -> Option<Bar> {
        let p = perp(d);
        let bu = self.panel(bt);
        let tu = if tt.is_nan() { self.mono_top_panel() } else { self.panel(tt) };
        let bottom = self.bottom_top(bu);
        let top = self.under_at(tu);
        if top <= bottom + 1e-3 {
            return None;
        }
        let (u0, u1) = if bu <= tu { (bu, tu) } else { (tu, bu) };
        if self.kind == TrussKind::Scissor && u1 - u0 > EPS {
            // The foot plane follows the rising bottom chord, then the top plane is cut by the top chord's underside.
            let z0 = self.bottom_top(u0);
            let z1 = self.bottom_top(u1);
            let slope = (z1 - z0) / (u1 - u0);
            let upright = slope_depth(f64::from(self.size.depth), slope);
            let foot = plane(slope, d, u0, z0);
            let top_plane = plane(slope, d, u0, z0 + upright);
            let mut board = Board {
                part: "truss-web",
                ring: ring(d, p, n, u0, u1, f64::from(self.size.width)),
                z: (z0, z0 + upright),
                along: d,
                ..Board::default()
            };
            board.bevel = 0.0;
            board.material = None;
            board.tilt = Some([foot, top_plane]);
            board.trims.extend(self.trim_intervals(d, slope, z0 + upright, u0, u1));
            return Some(Bar { piece: Piece::Web, board });
        }
        let mut board =
            Board { part: "truss-web", ring: ring(d, p, n, u0, u1, f64::from(self.size.width)), z: (bottom, top), along: d, ..Board::default() };
        board.bevel = 0.0;
        board.material = None;
        // A web stands on a level bottom chord, so its foot is cut level with a seat. A scissor truss's chords rise to
        // the middle; its diagonal webs follow the bottom chord's top instead.
        if self.kind != TrussKind::Scissor {
            board.seats.push(Seat::new((u0, u1), bottom));
        }
        board.trims.extend(self.trim_intervals(d, 0.0, top, u0, u1));
        Some(Bar { piece: Piece::Web, board })
    }

    fn mono_top_panel(&self) -> f64 {
        let high = self.high_end();
        if high == self.span.1 { self.span.1 - MONO_TOP_INSET } else { self.span.0 + MONO_TOP_INSET }
    }

    /// The bottom chords, webs and heels of the truss; the top chords are the roof's rafters.
    pub(super) fn bars(&self, d: Vec2, n: f64) -> Vec<Bar> {
        if !self.usable() || !finite(n) {
            return Vec::new();
        }
        let Some(d) = unit(d) else { return Vec::new() };
        let p = perp(d);
        let (lo, hi) = (self.span.0, self.span.1);
        let mid = (lo + hi) / 2.0;
        if self.under_at(lo) < self.foot - EPS || self.under_at(hi) < self.foot - EPS {
            return Vec::new();
        }
        let mut out = Vec::new();
        if self.kind == TrussKind::Scissor {
            for side in [0usize, 1] {
                let Some((a, b)) = self.under.get(side).copied() else { continue };
                let bearing = if side == 0 { lo } else { hi };
                let dir = if side == 0 { 1.0 } else { -1.0 };
                // The top chord's underside at the bearing, not at the plane's intercept: the right half's intercept
                // is above the bearing.
                let diff0 = a + b * bearing - self.foot;
                let rate = 0.5 * b * dir;
                let start = if diff0 >= MIN_THICK {
                    bearing
                } else if rate > EPS {
                    let v = (MIN_THICK - diff0) / rate;
                    if v <= hi - lo || !finite(v) {
                        bearing + dir * v
                    } else {
                        continue;
                    }
                } else {
                    continue;
                };
                let end = mid;
                if (end - start).abs() <= MIN_BAR || (end - start) * dir < MIN_BAR {
                    continue;
                }
                let slope = 0.5 * b;
                let z0 = self.foot + slope * (start - bearing);
                if let Some(bar) = self.bottom_bar(d, n, start, end, slope, z0) {
                    out.push(bar);
                }
            }
        } else if let Some(bar) = self.bottom_bar(d, n, lo, hi, 0.0, self.foot) {
            out.push(bar);
        }

        // A web that cannot stand (nothing between the two chords) is left out.
        let mut web = |bt: f64, tt: f64| {
            if let Some(bar) = self.web(d, n, bt, tt) {
                out.push(bar);
            }
        };
        match self.kind {
            TrussKind::KingPost => web(0.5, 0.5),
            TrussKind::Fink => {
                web(1.0 / 3.0, 1.0 / 4.0);
                web(1.0 / 3.0, 0.5);
                web(2.0 / 3.0, 3.0 / 4.0);
                web(2.0 / 3.0, 0.5);
            }
            TrussKind::Howe => {
                web(0.25, 0.25);
                web(0.5, 0.5);
                web(0.75, 0.75);
                web(0.5, 0.25);
                web(0.5, 0.75);
            }
            // Both chords rise at half the top chord's slope, so the foot of each lies on the top chord's underside at
            // the quarter points: a web down from the chords' middle to those points would be inverted. The diagonals
            // go up from the chords at 1/4 and 3/4 to the middle of the top chord.
            TrussKind::Scissor => {
                web(0.5, 0.5);
                web(0.25, 0.5);
                web(0.75, 0.5);
            }
            TrussKind::Mono => {
                web(0.5, 0.5);
                // To the high end, a little inside it.
                web(0.5, f64::NAN);
            }
        }

        let depth = f64::from(self.size.depth);
        if depth < (hi - lo) / 2.0 {
            if let Some(bar) = self.heel(d, n, lo, lo + depth, false) {
                out.push(bar);
            }
            if self.kind == TrussKind::Mono {
                let high = self.high_end();
                let inner = if high == hi { hi - depth } else { lo + depth };
                if let Some(bar) = self.heel(d, n, high, inner, true) {
                    out.push(bar);
                }
            } else if let Some(bar) = self.heel(d, n, hi, hi - depth, false) {
                out.push(bar);
            }
        }
        out
    }

    /// The peak of the top chord underside.
    pub(super) fn peak(&self) -> f64 {
        if !self.usable() {
            return 0.0;
        }
        let mid = (self.span.0 + self.span.1) / 2.0;
        if self.under.len() == 1 {
            self.under_at(self.high_end())
        } else {
            self.under_at(mid).max(self.under_at(self.span.0)).max(self.under_at(self.span.1))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Board, Piece, Shape, TrussKind};
    use cadcraft_doc::arch::{LumberSize, LumberStandard};
    use cadcraft_geom::Vec2;

    /// A real 2x4, so every fixture has a board that can stand.
    /// A real 2x4 (38 × 89 mm), used when the standard's name is not found.
    fn size() -> LumberSize {
        LumberSize::named("2x4").unwrap_or(LumberSize { plies: 1, width: 0.038, depth: 0.089, ..LumberSize::default() })
    }

    fn shape(kind: TrussKind, span: f64, foot: f64, pitch: f64) -> Shape {
        let hi = span;
        let mid = hi / 2.0;
        let rise = pitch * mid;
        let slope = if hi > 0.0 { rise / mid } else { 0.0 };
        let under = if kind == TrussKind::Mono {
            vec![(foot, if hi > 0.0 { rise / hi } else { 0.0 })]
        } else {
            vec![(foot, slope), (foot + 2.0 * rise, -slope)]
        };
        Shape { kind, span: (0.0, hi), foot, under, size: size() }
    }

    fn bars(kind: TrussKind, span: f64, foot: f64, pitch: f64) -> Vec<super::Bar> {
        shape(kind, span, foot, pitch).bars(Vec2::X, 0.0)
    }

    fn count(bars: &[super::Bar], piece: Piece) -> usize {
        bars.iter().filter(|b| b.piece == piece).count()
    }

    fn u(b: &Board) -> f64 {
        b.ring.iter().map(|p| p.x).sum::<f64>() / b.ring.len() as f64
    }

    /// A board's foot over the point `p`, at its own `along` coordinate `u`, cut level by its seats.
    fn foot_z(b: &Board, p: Vec2, u: f64) -> f64 {
        let plain = b.tilt.map_or(b.z.0, |t| t[0][0] * p.x + t[0][1] * p.y + t[0][2]);
        b.seats.iter().filter(|s| u >= s.from && u <= s.to).map(|s| plain.max(s.z)).fold(plain, f64::max)
    }

    /// A board's top over the point `p`, at its own `along` coordinate `u`, cut by its trims.
    fn top_z(b: &Board, p: Vec2, u: f64) -> f64 {
        let plain = b.tilt.map_or(b.z.1, |t| t[1][0] * p.x + t[1][1] * p.y + t[1][2]);
        b.trims.iter().filter(|t| u >= t.from && u <= t.to).map(|t| plain.min(t.plane[0] * p.x + t.plane[1] * p.y + t.plane[2])).fold(plain, f64::min)
    }

    #[test]
    fn the_five_kinds_have_the_webs_their_names_say() {
        for (kind, webs) in [(TrussKind::KingPost, 1usize), (TrussKind::Fink, 4), (TrussKind::Howe, 5), (TrussKind::Scissor, 3), (TrussKind::Mono, 2)]
        {
            let bars = bars(kind, 7.106, 0.3, 6.0 / 12.0);
            assert_eq!(count(&bars, Piece::Web), webs, "{kind:?}");
            assert!(count(&bars, Piece::BottomChord) >= 1, "{kind:?}");
        }
    }

    #[test]
    fn every_bar_lies_between_the_chords() {
        let d = Vec2::new(0.6, 0.8);
        for kind in [TrussKind::KingPost, TrussKind::Fink, TrussKind::Howe, TrussKind::Scissor, TrussKind::Mono] {
            for span in [3.0, 7.106, 12.0] {
                for pitch in [3.0 / 12.0, 6.0 / 12.0, 12.0 / 12.0] {
                    for foot in [0.0, 0.3] {
                        let s = shape(kind, span, foot, pitch);
                        let bars = s.bars(d, 0.25);
                        assert!(!bars.is_empty(), "{kind:?} {span} {pitch} {foot}");
                        for bar in &bars {
                            assert_eq!(bar.board.ring.len(), 4);
                            for p in &bar.board.ring {
                                assert!(p.x.is_finite() && p.y.is_finite(), "{p:?}");
                                let at = p.x * d.x + p.y * d.y;
                                let under = s.under_at(at);
                                let bottom = match bar.piece {
                                    Piece::BottomChord => s.foot,
                                    _ => s.bottom_top(at),
                                };
                                assert!(foot_z(&bar.board, *p, at) >= bottom - 1e-3, "{kind:?} {bar:?}");
                                assert!(top_z(&bar.board, *p, at) <= under + 1e-3, "{kind:?} {bar:?} {under}");
                                assert!(foot_z(&bar.board, *p, at) <= top_z(&bar.board, *p, at) + 1e-3, "{kind:?} {bar:?}");
                            }
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn a_bottom_chord_is_cut_to_a_low_heel() {
        let bars = bars(TrussKind::KingPost, 7.0, 0.0, 3.0 / 12.0);
        let chord = bars.iter().find(|b| b.piece == Piece::BottomChord).map(|b| &b.board);
        let Some(chord) = chord else {
            assert!(false, "no bottom chord");
            return;
        };
        assert!(!chord.trims.is_empty());
        assert!(chord.trims.iter().any(|t| t.from <= 1e-6));
    }

    #[test]
    fn hostile_shapes_give_nothing() {
        let d = Vec2::X;
        let mut s = shape(TrussKind::Howe, 7.0, 0.0, 6.0 / 12.0);
        assert!(s.bars(d, 0.0).is_empty() == false);
        s.span = (0.0, 0.0);
        assert!(s.bars(d, 0.0).is_empty());
        s = shape(TrussKind::Howe, 7.0, 0.0, 6.0 / 12.0);
        s.foot = s.under[0].0 + 1.0;
        assert!(s.bars(d, 0.0).is_empty());
        s = shape(TrussKind::Howe, f64::NAN, 0.0, 6.0 / 12.0);
        assert!(s.bars(d, 0.0).is_empty());
    }

    #[test]
    fn degenerate_inputs_produce_no_bars() {
        let d = Vec2::X;
        let zero_vec = Vec2::ZERO;
        let huge = 1e10;

        // Zero length direction vector
        let s = shape(TrussKind::KingPost, 7.0, 0.0, 6.0 / 12.0);
        assert!(s.bars(zero_vec, 0.0).is_empty(), "zero direction vector");

        // NaN in span
        let mut s_nan = shape(TrussKind::KingPost, 7.0, 0.0, 6.0 / 12.0);
        s_nan.span.0 = f64::NAN;
        assert!(s_nan.bars(d, 0.0).is_empty(), "NaN in span start");

        s_nan = shape(TrussKind::KingPost, 7.0, 0.0, 6.0 / 12.0);
        s_nan.span.1 = f64::NAN;
        assert!(s_nan.bars(d, 0.0).is_empty(), "NaN in span end");

        // Infinity in span
        let mut s_inf = shape(TrussKind::KingPost, 7.0, 0.0, 6.0 / 12.0);
        s_inf.span.1 = f64::INFINITY;
        assert!(s_inf.bars(d, 0.0).is_empty(), "Infinity in span end");

        // Negative span (hi < lo)
        let mut s_neg = shape(TrussKind::KingPost, 7.0, 0.0, 6.0 / 12.0);
        s_neg.span = (7.0, 0.0);
        assert!(s_neg.bars(d, 0.0).is_empty(), "reversed span");

        // Zero width or depth
        let mut s_size = shape(TrussKind::KingPost, 7.0, 0.0, 6.0 / 12.0);
        s_size.size.width = 0.0;
        assert!(s_size.bars(d, 0.0).is_empty(), "zero width");

        s_size = shape(TrussKind::KingPost, 7.0, 0.0, 6.0 / 12.0);
        s_size.size.depth = 0.0;
        assert!(s_size.bars(d, 0.0).is_empty(), "zero depth");

        // Foot above top chord
        let mut s_high = shape(TrussKind::KingPost, 7.0, 0.0, 6.0 / 12.0);
        s_high.foot = s_high.under[0].0 + 1.0; // Foot above underside
        assert!(s_high.bars(d, 0.0).is_empty(), "foot above top chord");
    }

    #[test]
    fn scissor_truss_chords_rise_and_webs_connect() {
        let d = Vec2::X;
        let span = 8.0;
        let foot = 0.0;
        let pitch = 6.0 / 12.0;
        let s = shape(TrussKind::Scissor, span, foot, pitch);
        let bars = s.bars(d, 0.0);

        // Should have 2 bottom chords
        let chords: Vec<_> = bars.iter().filter(|b| b.piece == Piece::BottomChord).collect();
        assert_eq!(chords.len(), 2, "scissor truss has two bottom chords");

        // Check that chords rise towards the middle
        // Left chord: starts at lo, ends at mid
        let left = chords.iter().find(|b| b.board.ring[0].x < span / 2.0).expect("left chord");
        let right = chords.iter().find(|b| b.board.ring[0].x >= span / 2.0).expect("right chord");

        // The ring points are in the local u coordinate (x here since d=X)
        // Left chord ring x values should be roughly 0 to 4
        let l_min = left.board.ring.iter().map(|p| p.x).fold(f64::INFINITY, f64::min);
        let l_max = left.board.ring.iter().map(|p| p.x).fold(f64::NEG_INFINITY, f64::max);
        assert!(l_min < 0.1 && l_max > 3.9, "left chord spans 0..4");

        // Check z values: foot at bearing, rising to middle
        // The board's z.0 is the Z of the foot plane at the first ring point (u0).
        // For a scissor truss, the chord may start slightly inset from the bearing to ensure minimum thickness.
        // We verify the Z at the bearing (u=0) using the tilt plane.
        if let Some([foot_plane, _]) = left.board.tilt {
            // z = a*x + b*y + c. At u=0, y=0, z = c.
            let z_at_bearing = foot_plane[2];
            assert!((z_at_bearing - foot).abs() < 1e-3, "left chord foot at bearing matches shape foot");

            // At u=4 (middle), z should be higher.
            let z_mid = foot_plane[0] * 4.0 + foot_plane[2];
            assert!(z_mid > 0.1, "left chord rises to middle");
        } else {
            panic!("scissor truss bottom chord must have tilt");
        }

        // Webs
        let webs: Vec<_> = bars.iter().filter(|b| b.piece == Piece::Web).collect();
        assert_eq!(webs.len(), 3, "scissor truss has 3 webs");

        // The central web is upright at 0.5 (u=4)
        let central = webs
            .iter()
            .find(|w| {
                let u = w.board.ring.iter().map(|p| p.x).sum::<f64>() / 4.0;
                (u - 4.0).abs() < 0.1
            })
            .expect("central web");

        // Its foot should be on the top of the bottom chords
        // Its top should be on the underside of the top chord
        // We just verify it exists and has finite coordinates
        assert!(central.board.ring.iter().all(|p| p.x.is_finite() && p.y.is_finite()));
    }

    #[test]
    fn truss_zero_span_and_degenerate_sizes() {
        let d = Vec2::X;
        // Zero span
        let s = Shape { kind: TrussKind::KingPost, span: (0.0, 0.0), foot: 0.0, under: vec![(0.0, 0.0)], size: size() };
        assert!(s.bars(d, 0.0).is_empty(), "zero span gives no bars");

        // Negative span
        let s = Shape { kind: TrussKind::KingPost, span: (10.0, 0.0), foot: 0.0, under: vec![(0.0, 0.0)], size: size() };
        assert!(s.bars(d, 0.0).is_empty(), "negative span gives no bars");

        // Zero width
        let mut s = shape(TrussKind::KingPost, 7.0, 0.0, 6.0 / 12.0);
        s.size.width = 0.0;
        assert!(s.bars(d, 0.0).is_empty(), "zero width gives no bars");

        // Zero depth
        let mut s = shape(TrussKind::KingPost, 7.0, 0.0, 6.0 / 12.0);
        s.size.depth = 0.0;
        assert!(s.bars(d, 0.0).is_empty(), "zero depth gives no bars");
    }

    #[test]
    fn truss_extreme_pitches_and_heights() {
        let d = Vec2::X;
        // Very steep pitch
        let s = shape(TrussKind::KingPost, 7.0, 0.0, 12.0 / 12.0);
        let bars = s.bars(d, 0.0);
        assert!(!bars.is_empty(), "steep pitch produces bars");
        for bar in &bars {
            assert!(bar.board.ring.iter().all(|p| p.x.is_finite() && p.y.is_finite()));
        }

        // Foot above top chord (should be empty)
        let mut s = shape(TrussKind::KingPost, 7.0, 0.0, 6.0 / 12.0);
        s.foot = 10.0; // Under is around 0-3.5
        assert!(s.bars(d, 0.0).is_empty(), "foot above top chord gives no bars");

        // Huge span
        let s = shape(TrussKind::Howe, 100.0, 0.0, 6.0 / 12.0);
        let bars = s.bars(d, 0.0);
        assert!(!bars.is_empty(), "huge span produces bars");
    }

    #[test]
    fn truss_web_and_heel_geometry_invariants() {
        let d = Vec2::X;
        let span = 8.0;
        let foot = 0.0;
        let pitch = 6.0 / 12.0;

        // Test Scissor Truss webs specifically for penetration
        let s = shape(TrussKind::Scissor, span, foot, pitch);
        let bars = s.bars(d, 0.0);

        let webs: Vec<_> = bars.iter().filter(|b| b.piece == Piece::Web).collect();
        assert!(!webs.is_empty());

        for web in webs {
            let board = &web.board;
            for p in &board.ring {
                let u = p.x;
                let bottom_top = s.bottom_top(u);
                let under = s.under_at(u);

                let web_foot = foot_z(board, *p, u);
                let web_top = top_z(board, *p, u);

                // Web must be between bottom chord top and top chord underside
                assert!(web_foot >= bottom_top - 1e-3, "web foot below bottom chord top at u={u}");
                assert!(web_top <= under + 1e-3, "web top above top chord underside at u={u}");
            }
        }

        // Test King Post Heel
        let s_kp = shape(TrussKind::KingPost, span, foot, pitch);
        let bars_kp = s_kp.bars(d, 0.0);
        let heels: Vec<_> = bars_kp.iter().filter(|b| b.piece == Piece::Heel).collect();

        // With standard shape, under at bearing is foot, bottom top is foot+depth.
        // So heel is skipped.
        assert!(heels.is_empty(), "standard king post heel skipped due to lack of space");

        // Raise under to create space for heel
        let mut s_raised = shape(TrussKind::KingPost, span, foot, pitch);
        s_raised.under[0].0 += 0.5;
        s_raised.under[1].0 += 0.5;
        let bars_raised = s_raised.bars(d, 0.0);
        let heels_raised: Vec<_> = bars_raised.iter().filter(|b| b.piece == Piece::Heel).collect();
        assert_eq!(heels_raised.len(), 2, "raised king post has heels");

        for heel in heels_raised {
            let board = &heel.board;
            for p in &board.ring {
                let u = p.x;
                let bottom_top = s_raised.bottom_top(u);
                let under = s_raised.under_at(u);

                let heel_foot = foot_z(board, *p, u);
                let heel_top = top_z(board, *p, u);

                assert!(heel_foot >= bottom_top - 1e-3, "heel foot below bottom chord top");
                assert!(heel_top <= under + 1e-3, "heel top above top chord underside");
            }
        }
    }

    #[test]
    fn truss_handles_nan_and_infinity_inputs() {
        let d = Vec2::X;
        let mut s = shape(TrussKind::KingPost, 7.0, 0.0, 6.0 / 12.0);

        // NaN in span
        s.span.0 = f64::NAN;
        assert!(s.bars(d, 0.0).is_empty(), "NaN in span start");

        s.span.0 = 0.0;
        s.span.1 = f64::NAN;
        assert!(s.bars(d, 0.0).is_empty(), "NaN in span end");

        // Infinity in span
        s.span.1 = f64::INFINITY;
        assert!(s.bars(d, 0.0).is_empty(), "Infinity in span end");

        // NaN in foot
        s = shape(TrussKind::KingPost, 7.0, 0.0, 6.0 / 12.0);
        s.foot = f64::NAN;
        assert!(s.bars(d, 0.0).is_empty(), "NaN in foot");

        // NaN in under
        s = shape(TrussKind::KingPost, 7.0, 0.0, 6.0 / 12.0);
        s.under[0].0 = f64::NAN;
        assert!(s.bars(d, 0.0).is_empty(), "NaN in under a");

        s.under[0].0 = 0.0;
        s.under[0].1 = f64::NAN;
        assert!(s.bars(d, 0.0).is_empty(), "NaN in under b");

        // NaN in direction
        s = shape(TrussKind::KingPost, 7.0, 0.0, 6.0 / 12.0);
        assert!(s.bars(Vec2::new(f64::NAN, 0.0), 0.0).is_empty(), "NaN in direction x");
        assert!(s.bars(Vec2::new(0.0, f64::NAN), 0.0).is_empty(), "NaN in direction y");

        // NaN in n
        assert!(s.bars(d, f64::NAN).is_empty(), "NaN in n");
    }

    #[test]
    fn truss_heel_respects_minimum_height() {
        let d = Vec2::X;
        let span = 10.0;
        let foot = 0.0;
        let pitch = 6.0 / 12.0;

        // Create a shape where the heel is very small
        let mut s = shape(TrussKind::KingPost, span, foot, pitch);

        // The heel height is under_at(inner) - bottom_top(inner).
        // bottom_top is foot + depth (approx 0.089).
        // under_at(inner) is roughly foot + slope * inner.
        // If we make the roof very flat or the foot very high, we can force the heel to be small.
        // Let's set foot such that under_at(inner) - bottom_top(inner) < MIN_HEEL (0.04).

        // inner is span.0 + depth = 0 + 0.089 = 0.089.
        // slope = 0.5. under_at(0.089) = 0.5 * 0.089 = 0.0445.
        // bottom_top(0.089) = 0.089.
        // Gap = 0.0445 - 0.089 < 0. So no heel.

        // Let's try to make it JUST above MIN_HEEL.
        // We need under_at(inner) - bottom_top(inner) >= 0.04.
        // under_at(inner) >= 0.089 + 0.04 = 0.129.
        // 0.5 * 0.089 = 0.0445. This is too low.
        // We need a steeper pitch or a different setup.

        // Let's use a high foot to reduce the gap? No, foot raises both.
        // Let's use a very low pitch.
        // pitch = 1/12. slope = 1/24 = 0.0416.
        // under_at(0.089) = 0.0416 * 0.089 = 0.0037.
        // bottom_top = 0.089.
        // Gap is negative. No heel.

        // To get a heel, we need under > bottom_top.
        // This happens when the roof is high above the plate.
        // In the standard shape(), under[0].0 = foot. So at u=0, under=foot.
        // bottom_top = foot + depth.
        // So under < bottom_top at u=0.
        // The heel is skipped.

        // To test the MIN_HEEL logic, we need a shape where under > bottom_top at the inner side.
        // This implies the top chord starts higher than the plate.
        let mut s_raised = shape(TrussKind::KingPost, span, foot, pitch);
        // Raise the top chord underside at the bearings
        s_raised.under[0].0 += 0.5;
        s_raised.under[1].0 += 0.5;

        // inner = 0.089.
        // under_at(0.089) = 0.5 + 0.5 * 0.089 = 0.5445.
        // bottom_top(0.089) = 0.089.
        // Gap = 0.4555 > 0.04. Heel exists.

        let bars_raised = s_raised.bars(d, 0.0);
        let heels_raised: Vec<_> = bars_raised.iter().filter(|b| b.piece == Piece::Heel).collect();
        assert_eq!(heels_raised.len(), 2, "heels generated when space allows");

        // Now reduce the raise so the gap is < 0.04 at the inner side.
        // We need under_at(inner) - bottom_top(inner) < 0.04.
        // under_at(inner) < 0.089 + 0.04 = 0.129.
        // under_at(inner) = raise + slope * inner.
        // raise + 0.5 * 0.089 < 0.129 => raise < 0.129 - 0.0445 = 0.0845.

        let mut s_small = shape(TrussKind::KingPost, span, foot, pitch);
        s_small.under[0].0 += 0.08;
        s_small.under[1].0 += 0.08;

        let bars_small = s_small.bars(d, 0.0);
        let heels_small: Vec<_> = bars_small.iter().filter(|b| b.piece == Piece::Heel).collect();
        assert_eq!(heels_small.len(), 0, "heels skipped when space is too small");
    }

    #[test]
    fn scissor_truss_webs_do_not_penetrate_chords() {
        let d = Vec2::X;
        let span = 8.0;
        let foot = 0.0;
        let pitch = 6.0 / 12.0;
        let s = shape(TrussKind::Scissor, span, foot, pitch);
        let bars = s.bars(d, 0.0);

        let webs: Vec<_> = bars.iter().filter(|b| b.piece == Piece::Web).collect();
        assert!(!webs.is_empty());

        for web in webs {
            let board = &web.board;
            // Check that the web's foot is not below the bottom chord's top,
            // and its top is not above the top chord's underside.
            // We use the helper functions foot_z and top_z which account for seats and trims.

            for p in &board.ring {
                let u = p.x; // Since d=X, u is x

                // The bottom chord top at u
                let bottom_top = s.bottom_top(u);
                // The top chord underside at u
                let under = s.under_at(u);

                let web_foot = foot_z(board, *p, u);
                let web_top = top_z(board, *p, u);

                // Allow small tolerance for floating point errors
                assert!(web_foot >= bottom_top - 1e-3, "web foot below bottom chord top at u={u}: {web_foot} < {bottom_top}");
                assert!(web_top <= under + 1e-3, "web top above top chord underside at u={u}: {web_top} > {under}");
            }
        }
    }

    #[test]
    fn mono_truss_has_single_slope_and_inset_top() {
        let d = Vec2::X;
        let span = 6.0;
        let foot = 0.0;
        let pitch = 4.0 / 12.0;
        let s = shape(TrussKind::Mono, span, foot, pitch);
        let bars = s.bars(d, 0.0);

        // Mono has one bottom chord
        let chords: Vec<_> = bars.iter().filter(|b| b.piece == Piece::BottomChord).collect();
        assert_eq!(chords.len(), 1, "mono truss has one bottom chord");

        // Mono has 2 webs: upright at 1/2, and one to the high end
        let webs: Vec<_> = bars.iter().filter(|b| b.piece == Piece::Web).collect();
        assert_eq!(webs.len(), 2, "mono truss has 2 webs");

        // The web to the high end should be inset by MONO_TOP_INSET (0.045)
        // High end is span.1 (6.0) because slope is positive (foot=0, under goes up)
        let high_web = webs.iter().find(|w| {
            let max_u = w.board.ring.iter().map(|p| p.x).fold(f64::NEG_INFINITY, f64::max);
            max_u < 6.0 - 0.04 && max_u > 5.0
        });
        assert!(high_web.is_some(), "web to high end is inset");
    }

    #[test]
    fn heels_are_generated_at_bearings_when_space_allows() {
        let d = Vec2::X;
        let span = 10.0;
        let foot = 0.0;
        let pitch = 6.0 / 12.0;
        let s = shape(TrussKind::KingPost, span, foot, pitch);
        let bars = s.bars(d, 0.0);

        let heels: Vec<_> = bars.iter().filter(|b| b.piece == Piece::Heel).collect();

        // With a standard 2x4 depth (0.089) and a 6/12 pitch over 10m span,
        // the rise at the bearing is 0. The top chord underside is at foot (0).
        // The bottom chord top is at foot + depth (0.089).
        // The space between bottom chord top and top chord underside is negative or zero?
        // Wait, `under` is the UNDERSIDE of the top chord.
        // At the bearing (u=0), under = foot.
        // Bottom chord top = foot + depth.
        // So top chord underside (0) is BELOW bottom chord top (0.089).
        // The heel goes from bottom chord top to top chord underside.
        // If top < bottom, heel is skipped (unless Mono).

        // Let's adjust the shape so there IS space.
        // We need the top chord underside to be higher than the bottom chord top at the bearing.
        // This happens if the roof is raised (e.g. vaulted ceiling) or if we look at the inner side?
        // No, the spec says: "Heel: ... from the bottom chord's top to the top chord's underside; left out where that is less than 0.04 high at its inner side."

        // In the standard shape() helper, under[0].0 is foot. So at u=0, under=foot.
        // Bottom chord top = foot + depth.
        // So under < bottom_top. Heel is skipped.

        // To test heels, we need a shape where under > bottom_top at the bearing.
        // This implies the top chord starts higher than the plate.
        let mut s_raised = shape(TrussKind::KingPost, span, foot, pitch);
        // Raise the top chord underside at the bearings
        s_raised.under[0].0 += 0.5;
        s_raised.under[1].0 += 0.5;

        let bars_raised = s_raised.bars(d, 0.0);
        let heels_raised: Vec<_> = bars_raised.iter().filter(|b| b.piece == Piece::Heel).collect();

        assert_eq!(heels_raised.len(), 2, "heels generated when space allows");

        // Check they are at the ends
        let left_heel = heels_raised.iter().find(|h| h.board.ring[0].x < 1.0).expect("left heel");
        let right_heel = heels_raised.iter().find(|h| h.board.ring[0].x > 9.0).expect("right heel");

        // Left heel should start near u=0
        assert!(left_heel.board.ring.iter().any(|p| p.x < 0.1));
        // Right heel should end near u=10
        assert!(right_heel.board.ring.iter().any(|p| p.x > 9.9));
    }
}
