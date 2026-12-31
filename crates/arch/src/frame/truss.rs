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
}
