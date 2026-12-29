//! The joists of one field: a piece of floor in which they all run one way, are of one size and lie at one height.
//!
//! Boards go along the edges first, then the double joists beside holes, then the joists on their layout. A joist is
//! cut over every wall and beam that carries it, and goes on beside the one before it.

use cadcraft_geom::Vec2;

use super::area::{Along, Band, Edge, Gap, Plan, SHORTEST, along_edge, sides};
use crate::frame::MOST;
use crate::frame::member::MemberRole;

/// The furthest joists run free over a wall that is not said to carry them: 16 feet (m).
const FREE_SPAN: f64 = 4.9;
/// The longest board there is in one piece, 20 feet (m): joists that run further with nothing under them are named.
const LONGEST_BOARD: f64 = 6.1;
/// A joist is not cut nearer than this to an end that rests on something (m).
const LEAST_PIECE: f64 = 0.6;
/// The least angle between a joist and what it crosses, as a sine.
const CROSSES: f64 = 0.3;
/// Joists stand at least this many times their thickness apart, for two of them to lie side by side.
const NEAREST: f64 = 2.3;
/// Half the width of a line along a joist (m), and the most the longer side of one cut at a slant goes on past the
/// shorter one, by its thickness.
const LINE: f64 = 5e-5;
const STEEPEST_CUT: f64 = 20.0;
/// Boards round a hole.
const ROUND_A_HOLE: usize = 2;

/// What joists rest on in the middle of a floor: the middle of its timber, and half its width.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(in crate::frame) struct Carrier {
    pub a: Vec2,
    pub b: Vec2,
    pub half: f64,
    /// Whether they rest on it; `None` where only the length of the joists says.
    pub bears: Option<bool>,
}

impl Carrier {
    pub fn new((a, b): (Vec2, Vec2), half: f64, bears: Option<bool>) -> Carrier {
        Carrier { a, b, half, bears }
    }

    /// The same seen from joists along `d` that are `width` thick; `None` when it runs too much their way to carry them.
    fn seen(&self, d: Vec2, width: f64) -> Option<Crossing> {
        let n = d.perp();
        let (p, q) = (self.a.dot(n), self.b.dot(n));
        let way = (self.b - self.a).normalized();
        let (sin, cos) = (way.dot(n).abs(), way.dot(d).abs());
        let across = (p.min(q) - 1e-6, p.max(q) + 1e-6);
        let rise = (self.b - self.a).dot(d) / (q - p);
        (sin > CROSSES).then(|| Crossing { across, from: (p, self.a.dot(d)), rise, half: (self.half + cos * width / 2.0) / sin })
    }
}

/// A carrier as the joists cross it.
#[derive(Clone, Copy, Debug)]
struct Crossing {
    /// The joists it is under, by how far left of the origin their middle is: at its end at least half of one lies on it.
    across: (f64, f64),
    /// One end of it, across the joists and along them, and how much it goes along them for each metre across.
    from: (f64, f64),
    rise: f64,
    /// How far a joist lies on it, to both sides.
    half: f64,
}

impl Crossing {
    /// Where the joist `s` left of the origin crosses it, and how far to both sides it lies on it.
    fn at(&self, s: f64) -> Option<(f64, f64)> {
        (s >= self.across.0 && s <= self.across.1).then(|| (self.from.1 + self.rise * (s - self.from.0), self.half))
    }
}

/// A piece of floor to be framed.
#[derive(Clone, Debug, Default)]
pub(in crate::frame) struct Field {
    pub rings: Vec<Vec<Edge>>,
    /// What joists end at: beams between them, and walls that run on up, which get a ledger on both sides.
    pub solid: Vec<(Carrier, bool)>,
    pub carriers: Vec<Carrier>,
    /// The boards of the pieces of floor beside it, at the same height.
    pub beside: Vec<Vec<Vec2>>,
    /// The thickness of a joist and the distance between their centres.
    pub width: f64,
    pub spacing: f64,
}

/// A board of a field in plan, and the way it runs.
#[derive(Clone, Debug, PartialEq)]
pub(in crate::frame) struct Piece {
    pub role: MemberRole,
    pub ring: Vec<Vec2>,
    pub along: Vec2,
}

/// The least and the greatest distance of `rings` along `d`.
fn extent(rings: &[Vec<Edge>], d: Vec2) -> (f64, f64) {
    rings.iter().flatten().map(|e| e.a.dot(d)).fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), v| (a.min(v), b.max(v)))
}

/// How much further the right and the left side of a joist go at its start and at its end.
pub(in crate::frame) type Slants = [[f64; 2]; 2];

/// A field with its joists running along `d`.
pub(in crate::frame) struct Bay<'a> {
    pub(in crate::frame) field: &'a Field,
    pub(in crate::frame) d: Vec2,
    pub(in crate::frame) plan: Plan,
    pub out: Vec<Piece>,
    /// The middles of the double joists beside holes, and what is free along each.
    beside_holes: Vec<(f64, Gap, Slants)>,
    /// The middles of the joists on their layout, and what is free along each.
    pub(in crate::frame) lines: Vec<(f64, Vec<Gap>)>,
    /// The joists under walls that run along them: their middle, from where to where, and how they are cut.
    pub(in crate::frame) laid: Vec<(f64, (f64, f64), Slants)>,
    /// The joists on their layout that have two boards there, by their place in `lines`, and from where to where.
    pub(in crate::frame) doubled: Vec<(usize, (f64, f64))>,
    /// The carriers they cross, by their place in the field.
    crossings: Vec<(usize, Crossing)>,
    /// Which carriers the joists rest on.
    pub bears: Vec<bool>,
    /// The longest joists run free.
    pub longest: f64,
    /// How far those run free that are longer than any board, and the middle of that stretch of each.
    pub far: Vec<(f64, Vec2)>,
    /// Whether there are more than fit in one floor.
    pub full: bool,
    /// Whether something they can end at runs at a slant to them.
    slanted: bool,
}

impl<'a> Bay<'a> {
    /// The boards round `field` and the places of its joists along `d`, the first one `spacing` from `start` across them.
    pub fn new(field: &'a Field, d: Vec2, start: f64) -> Bay<'a> {
        let body = |c: &Carrier| {
            let side = (c.b - c.a).normalized().perp() * c.half;
            vec![c.a - side, c.b - side, c.b + side, c.a + side]
        };
        let mut plan = Plan { edges: field.rings.iter().flatten().copied().collect(), ..Default::default() };
        plan.taken.extend(field.solid.iter().map(|(c, _)| body(c)).chain(field.beside.iter().cloned()).map(|shape| (shape, true)));
        let slanted = plan.edges.iter().map(|e| (e.a, e.b)).chain(plan.taken.iter().flat_map(|(shape, _)| sides(shape))).any(|(a, b)| {
            let way = (b - a).normalized();
            way.dot(d).abs() > 1e-6 && way.cross(d).abs() > 1e-6
        });
        let free = plan.taken.is_empty() && !slanted;
        let bears = field.carriers.iter().map(|c| c.bears == Some(true)).collect();
        let seen = |(k, c): (usize, &Carrier)| c.seen(d, field.width).filter(|_| c.bears != Some(false)).map(|x| (k, x));
        let crossings = field.carriers.iter().enumerate().filter_map(seen).collect();
        let mut bay = Bay {
            field,
            d,
            plan,
            out: Vec::new(),
            beside_holes: Vec::new(),
            lines: Vec::new(),
            laid: Vec::new(),
            doubled: Vec::new(),
            crossings,
            bears,
            longest: 0.0,
            far: Vec::new(),
            full: false,
            slanted,
        };
        bay.edges(free);
        bay.ledgers();
        let w = field.width;
        let (lo, hi) = extent(&field.rings, d.perp());
        let step = field.spacing.max(NEAREST * w);
        if hi.is_finite() && lo.is_finite() && start.is_finite() {
            let first = ((lo - start) / step).floor().max(-1e9);
            for k in 0.. {
                let s = start + step * (first + k as f64);
                if hi - s <= 1.6 * w {
                    break;
                }
                if k > MOST {
                    bay.full = true;
                    break;
                }
                let gaps = bay.plan.gaps(d, (s - w / 2.0, s + w / 2.0));
                if !gaps.is_empty() {
                    bay.lines.push((s, gaps));
                }
            }
        }
        bay.choose();
        bay
    }

    pub(in crate::frame) fn across(&self, s: f64) -> (f64, f64) {
        (s - self.field.width / 2.0, s + self.field.width / 2.0)
    }

    /// The boards along the edges, then the double joists beside the holes; `free` when nothing stands in the floor yet.
    fn edges(&mut self, free: bool) {
        let (field, d, w) = (self.field, self.d, self.field.width);
        let mut beside: Vec<(Edge, f64)> = Vec::new();
        // The boards of the headers with their edges: they go beside all the rims.
        let mut headers: Vec<(Vec<Vec2>, Edge)> = Vec::new();
        for ring in &field.rings {
            // On a step less deep than a board is thick the boards of its three edges would stand in one another.
            let free = free && !ring.iter().any(|e| e.a.dist(e.b) < w);
            let plies = |e: &Edge| match e.along {
                Along::Nothing => 0,
                Along::Rim | Along::Ledger => 1,
                Along::Header if (e.b - e.a).normalized().dot(d.perp()).abs() < 1e-4 => 0,
                Along::Header => ROUND_A_HOLE,
            };
            let band = |e: &Edge| {
                let ends_joists = (e.b - e.a).normalized().dot(d).abs() < 0.7;
                Band::new((e.a, e.b), plies(e) as f64 * w, if e.along == Along::Header { 0 } else { 1 + u8::from(ends_joists) })
            };
            let bands: Vec<Band> = ring.iter().map(band).collect();
            // A header ends at the double joists beside it where they meet in a corner of the floor.
            let double = |(e, b): (&Edge, &Band)| {
                if e.along == Along::Header && plies(e) == 0 { Band::new((e.a, e.b), ROUND_A_HOLE as f64 * w, 1) } else { *b }
            };
            let round_headers: Vec<Band> = ring.iter().zip(&bands).map(double).collect();
            for (k, e) in ring.iter().enumerate() {
                for ply in 0..plies(e) {
                    let bands = if e.along == Along::Header { &round_headers } else { &bands };
                    let Some(ring) = along_edge(bands, k, (ply as f64 * w, (ply + 1) as f64 * w)) else { continue };
                    match e.along {
                        Along::Header => headers.push((ring, *e)),
                        _ => self.edge_board(ring, e, free),
                    }
                }
                if e.along == Along::Header && plies(e) == 0 {
                    beside.push((*e, if (e.b - e.a).dot(d) > 0.0 { 1.0 } else { -1.0 }));
                }
            }
        }
        headers.into_iter().for_each(|(ring, e)| self.edge_board(ring, &e, false));
        for (e, side) in beside {
            let (s, u) = ((e.a.dot(d.perp()) + e.b.dot(d.perp())) / 2.0, (e.a.dot(d).min(e.b.dot(d)), e.a.dot(d).max(e.b.dot(d))));
            for ply in 0..ROUND_A_HOLE {
                let mid = s + side * w * (ply as f64 + 0.5);
                let there = self.plan.gaps(d, self.across(mid));
                for gap in there.into_iter().filter(|g| g.from.max(u.0) < g.to.min(u.1) - 1e-3 && g.to - g.from > 4.0 * w) {
                    let slants = self.slants(mid, (gap.from, gap.to));
                    self.plan.taken.push((self.cut_shape(mid, (gap.from, gap.to), &slants), true));
                    self.beside_holes.push((mid, gap, slants));
                }
            }
        }
    }

    /// Lays the board `ring` along the edge `e`, as far as it has room; all of it when the floor is `free`.
    fn edge_board(&mut self, ring: Vec<Vec2>, e: &Edge, free: bool) {
        let role = match e.along {
            Along::Header => MemberRole::Header,
            Along::Ledger => MemberRole::Ledger,
            _ => MemberRole::Rim,
        };
        // A wall that runs on up through the floor stands in it, or the rim is nearer to a hole than its boards need.
        let parts = if free || self.has_room(&ring) { vec![ring] } else { self.plan.parts_of(&ring) };
        // A header too short to nail joists to is none.
        let long = |ring: &Vec<Vec2>| e.along != Along::Header || ring[0].dist(ring[1]).max(ring[2].dist(ring[3])) > 2.0 * SHORTEST;
        for ring in parts.into_iter().filter(long) {
            self.plan.taken.push((ring.clone(), e.held || e.along != Along::Rim));
            self.out.push(Piece { role, ring, along: (e.b - e.a).normalized() });
        }
    }

    /// A ledger along both sides of every wall that runs on up and that joists end at.
    fn ledgers(&mut self) {
        let w = self.field.width;
        for (c, _) in self.field.solid.iter().filter(|(_, ledger)| *ledger) {
            let along = (c.b - c.a).normalized();
            if along.dot(self.d.perp()).abs() < CROSSES {
                continue;
            }
            for side in [-1.0, 1.0] {
                let s = c.a.dot(along.perp()) + side * (c.half + w / 2.0);
                for g in self.plan.gaps(along, (s - w / 2.0, s + w / 2.0)) {
                    let (from, to) = (g.from.max(c.a.dot(along)), g.to.min(c.b.dot(along)));
                    if to - from > LEAST_PIECE {
                        let at = |u: f64, v: f64| along * u + along.perp() * (s + v * w / 2.0);
                        let ring = vec![at(from, -1.0), at(to, -1.0), at(to, 1.0), at(from, 1.0)];
                        self.plan.taken.push((ring.clone(), true));
                        self.out.push(Piece { role: MemberRole::Ledger, ring, along });
                    }
                }
            }
        }
    }

    /// Whether `ring` lies in the floor and beside everything that stands there.
    fn has_room(&self, ring: &[Vec2]) -> bool {
        let [a, b, c, e] = ring else { return false };
        let d = (*b - *a).normalized();
        let (s, t) = (a.dot(d.perp()), c.dot(d.perp()));
        let (from, to) = (a.dot(d).max(e.dot(d)), b.dot(d).min(c.dot(d)));
        if self.plan.taken.iter().any(|(shape, _)| into(ring, shape) > 2e-3) {
            return false;
        }
        let free = self.plan.gaps(d, (s.min(t), s.max(t)));
        // A mitred end reaches past what is free over the whole width.
        free.iter().any(|g| g.from <= from + 2e-3 + (a.dot(d) - e.dot(d)).abs() && g.to >= to - 2e-3 - (b.dot(d) - c.dot(d)).abs())
    }

    /// A joist `mid` left of the origin in plan.
    fn shape(&self, mid: f64, (from, to): (f64, f64)) -> Vec<Vec2> {
        let (s, t) = self.across(mid);
        let at = |u: f64, v: f64| self.d * u + self.d.perp() * v;
        vec![at(from, s), at(to, s), at(to, t), at(from, t)]
    }

    /// How much further than `span` both sides of the joist `mid` left of the origin go at its two ends, to be cut along
    /// what it ends at where that runs at a slant across it.
    pub(in crate::frame) fn slants(&self, mid: f64, span: (f64, f64)) -> Slants {
        let mut out = Slants::default();
        if !self.slanted {
            return out;
        }
        let (s, t) = self.across(mid);
        let inside = (span.0 + span.1) / 2.0;
        // How much further it is free on the line `v` left of the origin.
        let free = |v: f64, at_end: bool| {
            let gap = self.plan.gaps(self.d, (v - LINE, v + LINE)).into_iter().find(|g| g.from < inside && g.to > inside)?;
            Some(if at_end { gap.to - span.1 } else { span.0 - gap.from })
        };
        for at_end in [false, true] {
            let more = [s + 2.0 * LINE, t - 2.0 * LINE, mid].map(|v| free(v, at_end));
            let [Some(right), Some(left), Some(middle)] = more else { continue };
            let straight = (right + left - 2.0 * middle).abs() < 1e-3;
            let (less, most) = (right.min(left), right.max(left));
            if straight && less.abs() < 1e-3 && most > 1e-3 && most < STEEPEST_CUT * self.field.width {
                out[usize::from(at_end)] = [right.max(0.0), left.max(0.0)];
            }
        }
        out
    }

    /// Whether the joist `mid` left of the origin ends against something that runs nearly along it, on one side of it before
    /// the other.
    pub(in crate::frame) fn ends_alongside(&self, mid: f64, gap: &Gap) -> bool {
        if !self.slanted {
            return false;
        }
        let half_way = (gap.from + gap.to) / 2.0;
        let (s, t) = self.across(mid);
        let free = |v: f64| self.plan.gaps(self.d, (v - LINE, v + LINE)).into_iter().find(|g| g.from < half_way && g.to > half_way);
        let Some((right, left)) = free(s + 2.0 * LINE).zip(free(t - 2.0 * LINE)) else { return true };
        (right.from - left.from).abs().max((right.to - left.to).abs()) > STEEPEST_CUT * self.field.width
    }

    /// The joist `mid` left of the origin in plan with its ends cut as `slants` says.
    fn cut_shape(&self, mid: f64, span: (f64, f64), slants: &Slants) -> Vec<Vec2> {
        let mut ring = self.shape(mid, span);
        for (corner, by) in [(0, -slants[0][0]), (3, -slants[0][1]), (1, slants[1][0]), (2, slants[1][1])] {
            ring[corner] = ring[corner] + self.d * by;
        }
        ring
    }

    fn board(&mut self, role: MemberRole, mid: f64, span: (f64, f64), slants: &Slants) {
        if span.1 - span.0 >= SHORTEST {
            let ring = self.cut_shape(mid, span, slants);
            self.out.push(Piece { role, ring, along: self.d });
        }
    }

    /// The carriers that `count` a joist crosses in `gap`, in order: which one, where, and how far it lies on it.
    pub(in crate::frame) fn crossed(&self, mid: f64, gap: &Gap, count: impl Fn(usize) -> bool) -> Vec<(usize, f64, f64)> {
        let on = |(k, c): &(usize, Crossing)| c.at(mid).map(|(u, half)| (*k, u, half));
        let within = |x: &(usize, f64, f64)| count(x.0) && x.1 > gap.from + 0.05 && x.1 < gap.to - 0.05;
        let mut out: Vec<_> = self.crossings.iter().filter_map(on).filter(within).collect();
        out.sort_by(|a, b| a.1.total_cmp(&b.1));
        out
    }

    /// Takes walls that are neither said to carry the joists nor to leave them, one by one, where a joist runs free too
    /// far without them: the one nearest to the middle.
    fn choose(&mut self) {
        let lines = std::mem::take(&mut self.lines);
        for (mid, gap) in lines.iter().flat_map(|(mid, gaps)| gaps.iter().map(move |g| (*mid, g))) {
            let all = self.crossed(mid, gap, |_| true);
            loop {
                let free = |from: f64, to: f64| {
                    let off = |u: f64| (u - (from + to) / 2.0).abs();
                    let inside = all.iter().filter(|c| !self.bears[c.0] && c.1 - from >= LEAST_PIECE && to - c.1 >= LEAST_PIECE);
                    inside.min_by(|a, b| off(a.1).total_cmp(&off(b.1))).map(|c| c.0)
                };
                let spans = self.spans(gap, &all);
                let Some(found) = spans.iter().filter(|(a, b)| b - a > FREE_SPAN).find_map(|(a, b)| free(*a, *b)) else { break };
                self.bears[found] = true;
            }
        }
        // A wall taken for one joist carries the others too.
        for (mid, gap) in lines.iter().flat_map(|(mid, gaps)| gaps.iter().map(move |g| (*mid, g))) {
            let on = self.crossed(mid, gap, |k| self.bears[k]);
            for (a, b) in self.spans(gap, &on) {
                self.longest = self.longest.max(b - a);
                if b - a > LONGEST_BOARD {
                    self.far.push((b - a, self.d * ((a + b) / 2.0) + self.d.perp() * mid));
                }
            }
        }
        self.lines = lines;
    }

    /// The stretches of a joist in `gap` between the places it rests on: the ends of it that do, and those of `all`
    /// that carry it.
    fn spans(&self, gap: &Gap, all: &[(usize, f64, f64)]) -> Vec<(f64, f64)> {
        let ends = [gap.held[0].then_some(gap.from), gap.held[1].then_some(gap.to)];
        let on = all.iter().filter(|c| self.bears[c.0]).map(|c| c.1);
        let rests: Vec<f64> = ends[0].into_iter().chain(on).chain(ends[1]).collect();
        rests.windows(2).map(|w| (w[0], w[1])).collect()
    }

    /// How far the longest joists run free, when that is further than they are meant to.
    pub fn too_long(&self) -> Option<f64> {
        (self.longest > FREE_SPAN).then_some(self.longest)
    }

    /// The joists, with blocking over what carries them, and half way along them where `blocked` says so.
    pub fn joists(&mut self, blocked: Option<impl Fn(Vec2) -> bool>) {
        let w = self.field.width;
        // A double joist beside a hole goes on end to end.
        for (mid, gap, slants) in std::mem::take(&mut self.beside_holes) {
            let cuts = cut_over(&self.crossed(mid, &gap, |k| self.bears[k]), gap);
            let mut from = gap.from;
            for to in cuts.iter().map(|c| c.1).chain([gap.to]) {
                let ends = [if from == gap.from { slants[0] } else { [0.0; 2] }, if to == gap.to { slants[1] } else { [0.0; 2] }];
                self.board(MemberRole::Trimmer, mid, (from, to), &ends);
                from = to;
            }
        }
        let mut pieces: Vec<(f64, (f64, f64))> = Vec::new();
        let mut on = vec![Vec::new(); self.field.carriers.len()];
        let mut all: Vec<f64> = Vec::with_capacity(self.lines.len());
        // Those under walls lie end to end; the others lap beside them where there is room.
        let laid = std::mem::take(&mut self.laid);
        for (mid, span, slants) in &laid {
            let gap = Gap::new(span.0 - 0.1, span.1 + 0.1, [true; 2]);
            self.crossed(*mid, &gap, |k| self.bears[k]).iter().for_each(|c| on[c.0].push(*mid));
            all.push(*mid);
            // Only a joist beside it could lap into it.
            if self.lines.iter().any(|l| (l.0 - mid).abs() < 3.0 * w) {
                self.plan.taken.push((self.cut_shape(*mid, *span, slants), true));
            }
            self.board(MemberRole::Joist, *mid, *span, slants);
        }
        for (k, (mid, gaps)) in std::mem::take(&mut self.lines).into_iter().enumerate() {
            all.push(mid);
            for gap in &gaps {
                let crossed = self.crossed(mid, gap, |k| self.bears[k]);
                crossed.iter().for_each(|c| on[c.0].push(mid));
                let cuts = cut_over(&crossed, *gap);
                if self.doubled.iter().any(|(n, span)| *n == k && span.0 < gap.to && span.1 > gap.from) {
                    pieces.extend(self.beside_the_doubled(k, (mid, *gap), &cuts));
                } else {
                    pieces.extend(self.lapped(mid, *gap, &cuts));
                }
            }
        }
        if pieces.len() > MOST {
            pieces.truncate(MOST);
            self.full = true;
        }
        for (s, span) in &pieces {
            let slants = self.slants(*s, *span);
            self.board(MemberRole::Joist, *s, *span, &slants);
        }
        self.over(&on, &all);
        let Some(blocked) = blocked else { return };
        if !laid.is_empty() {
            // Of two side by side the one further left has the next gap beside it.
            let next_to = |a: f64| laid.iter().any(|o| (o.0 - a - w).abs() < 1e-6);
            pieces.extend(laid.iter().filter(|l| !next_to(l.0)).map(|l| (l.0, l.1)));
            pieces.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.0.total_cmp(&b.1.0)));
        }
        for (k, (s, span)) in pieces.iter().enumerate() {
            let next = pieces.iter().skip(k + 1).find(|(t, other)| *t > s + 1.5 * w && other.0.max(span.0) < other.1.min(span.1) - LEAST_PIECE);
            let Some((_, other)) = next else { continue };
            let u = (other.0.max(span.0) + other.1.min(span.1)) / 2.0;
            if blocked(self.d * u + self.d.perp() * (s + self.field.spacing / 2.0)) {
                // Only in the nearest gap.
                let mut first = true;
                self.fill(u, (s + w / 2.0, s + 1.6 * self.field.spacing), |_| std::mem::take(&mut first));
            }
        }
    }

    /// The pieces of the joist `mid` left of the origin in `gap`, cut at `cuts`: every second one goes beside the ones
    /// before and after it and laps over them; with no room for that they meet end to end.
    fn lapped(&self, mid: f64, gap: Gap, cuts: &[(usize, f64, f64)]) -> Vec<(f64, (f64, f64))> {
        let w = self.field.width;
        let around = |n: usize| (n.checked_sub(1).and_then(|k| cuts.get(k)), cuts.get(n));
        let moved = |n: usize| {
            let (before, after) = around(n);
            let span = (before.map_or(gap.from, |c| c.1 - c.2), after.map_or(gap.to, |c| c.1 + c.2));
            // Beside the joist it still lies on every wall it is cut over.
            let on = |c: &(usize, f64, f64), by: f64| self.crossings.iter().any(|(k, x)| *k == c.0 && x.at(mid + by).is_some());
            let there = |by: &f64| before.into_iter().chain(after).all(|c| on(c, *by));
            [w, -w].into_iter().filter(there).find_map(|by| self.beside(mid + by, span, (before.is_some(), after.is_some())))
        };
        let odd: Vec<Option<(f64, (f64, f64))>> = (0..=cuts.len()).map(|n| if n % 2 == 1 { moved(n) } else { None }).collect();
        let laps = |n: usize| odd.get(n).is_some_and(Option::is_some);
        let one = |n: usize| {
            let (before, after) = around(n);
            let from = before.map_or(gap.from, |c| if n > 0 && laps(n - 1) { c.1 - c.2 } else { c.1 });
            let to = after.map_or(gap.to, |c| if laps(n + 1) { c.1 + c.2 } else { c.1 });
            odd[n].unwrap_or((mid, (from, to)))
        };
        (0..=cuts.len()).map(one).collect()
    }

    /// The pieces of the joist `mid` left of the origin in `gap`, the `k`th of the layout, that are not doubled: they end at
    /// those that are, over the middle of what carries both.
    fn beside_the_doubled(&self, k: usize, (mid, gap): (f64, Gap), cuts: &[(usize, f64, f64)]) -> Vec<(f64, (f64, f64))> {
        let ends: Vec<f64> = [gap.from].into_iter().chain(cuts.iter().map(|c| c.1)).chain([gap.to]).collect();
        let is_doubled = |s: &(f64, f64)| {
            let half_way = (s.0 + s.1) / 2.0;
            self.doubled.iter().any(|(n, span)| *n == k && span.0 < half_way && span.1 > half_way)
        };
        ends.windows(2).map(|e| (e[0], e[1])).filter(|s| !is_doubled(s)).map(|s| (mid, s)).collect()
    }

    /// The place of a joist over `span` with its middle at `mid`, when there is room; where it is not cut it goes to the
    /// end of what is free there.
    fn beside(&self, mid: f64, span: (f64, f64), cut: (bool, bool)) -> Option<(f64, (f64, f64))> {
        let half = (span.0 + span.1) / 2.0;
        let gap = self.plan.gaps(self.d, self.across(mid)).into_iter().find(|g| g.from < half && g.to > half)?;
        let from = if cut.0 { span.0 } else { gap.from };
        let to = if cut.1 { span.1 } else { gap.to };
        if !self.plan.avoid.is_empty() {
            let place = self.shape(mid, (from, to));
            if self.plan.avoid.iter().any(|r| into(r, &place) > 1e-4) {
                return None;
            }
        }
        (gap.from <= from + 1e-6 && gap.to >= to - 1e-6).then_some((mid, (from, to)))
    }

    /// Blocking between the joists over the carriers they cross squarely; `on` are the middles of those that cross each
    /// carrier, `all` those of every joist.
    fn over(&mut self, on: &[Vec<f64>], all: &[f64]) {
        let (d, n) = (self.d, self.d.perp());
        // Where along the joists, from and to across them, and the joists that go over it.
        let mut rows: Vec<(f64, (f64, f64), Vec<f64>)> = Vec::new();
        for (c, on) in self.field.carriers.iter().zip(on).filter(|(_, on)| !on.is_empty()) {
            if (c.b - c.a).normalized().dot(d).abs() <= 0.02 {
                let (s, t) = (c.a.dot(n), c.b.dot(n));
                rows.push(((c.a.dot(d) + c.b.dot(d)) / 2.0, (s.min(t), s.max(t)), on.clone()));
            }
        }
        // Walls in one line are one row.
        rows.sort_by(|a, b| ((a.0 * 100.0).round()).total_cmp(&(b.0 * 100.0).round()).then(a.1.0.total_cmp(&b.1.0)));
        rows.dedup_by(|b, a| {
            let on = (a.0 - b.0).abs() < 0.01 && b.1.0 <= a.1.1 + LEAST_PIECE;
            if on {
                a.1.1 = a.1.1.max(b.1.1);
                a.2.append(&mut b.2);
            }
            on
        });
        let near = 1.6 * self.field.width;
        for (u, across, on) in rows {
            // One that ends at a rim over that wall has nothing to be held against.
            let ends: Vec<f64> = all.iter().filter(|s| !on.contains(s)).copied().collect();
            self.fill(u, across, |g| !ends.iter().any(|s| (s - g.from).abs() < near || (s - g.to).abs() < near));
        }
    }

    /// Short pieces in the gaps between joists `u` along them, from `across.0` to `across.1` left of the origin, where
    /// `wanted`.
    fn fill(&mut self, u: f64, across: (f64, f64), mut wanted: impl FnMut(&Gap) -> bool) {
        let (d, n, w) = (self.d, self.d.perp(), self.field.width);
        let shapes: Vec<&[Vec2]> = self.out.iter().map(|p| p.ring.as_slice()).collect();
        // Seen along the wall, the joists' own way is across it.
        let free = self.plan.free(n, (-u - w / 2.0, -u + w / 2.0), &shapes);
        let within = free.iter().filter(|g| (across.0..across.1).contains(&((g.from + g.to) / 2.0)));
        let small = within.filter(|g| g.to - g.from >= SHORTEST && g.to - g.from <= 1.6 * self.field.spacing.max(NEAREST * w));
        let made: Vec<Piece> = small
            .filter(|g| wanted(g))
            .take(MOST)
            .map(|g| {
                let at = |s: f64, v: f64| d * v + n * s;
                let ring = vec![at(g.from, u + w / 2.0), at(g.to, u + w / 2.0), at(g.to, u - w / 2.0), at(g.from, u - w / 2.0)];
                Piece { role: MemberRole::Blocking, ring, along: n }
            })
            .collect();
        self.out.extend(made);
    }
}

/// How deep the boards `a` and `b` lie in one another; not above zero when they do not.
pub(in crate::frame) fn into(a: &[Vec2], b: &[Vec2]) -> f64 {
    // Most lie nowhere near one another.
    let apart = |d: Vec2| {
        let ((s, t), (u, v)) = (crate::panelling::extent(a, d), crate::panelling::extent(b, d));
        Some(t.min(v) - s.max(u)).filter(|by| *by <= 0.0)
    };
    if let Some(by) = apart(Vec2::X).or_else(|| apart(Vec2::Y)) {
        return by;
    }
    let over = |(p, q): (Vec2, Vec2)| {
        let n = (q - p).normalized().perp();
        let ((s, t), (u, v)) = (crate::panelling::extent(a, n), crate::panelling::extent(b, n));
        t.min(v) - s.max(u)
    };
    sides(a).chain(sides(b)).filter(|(p, q)| p.dist(*q) > 1e-6).map(over).fold(f64::INFINITY, f64::min)
}

/// Which of the carriers `all` a joist crosses in `gap` cut it: one with another place it rests on to both sides of it.
pub(in crate::frame) fn cut_over(all: &[(usize, f64, f64)], gap: Gap) -> Vec<(usize, f64, f64)> {
    let mut out: Vec<(usize, f64, f64)> = Vec::new();
    let mut last = gap.held[0].then_some(gap.from);
    for (n, c) in all.iter().enumerate() {
        let after = if gap.held[1] { Some(gap.to) } else { all.last().filter(|_| n + 1 < all.len()).map(|c| c.1) };
        let Some(before) = last else {
            last = Some(c.1);
            continue;
        };
        if c.1 - before >= LEAST_PIECE && after.is_some_and(|a| a - c.1 >= LEAST_PIECE) {
            out.push(*c);
            last = Some(c.1);
        }
    }
    out
}
