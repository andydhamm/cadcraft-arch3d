//! The boards in the lines a roof bends in: ridges, hips and valleys, the ledgers along walls and the boards along edges
//! at a slant. Each is cut where it meets the ones before it.

use cadcraft_doc::arch::{LUMBER, LumberSize, LumberStandard};
use cadcraft_geom::Vec2;

use super::cut::{common, left_of};
use super::slope::{Fold, Meeting, ONE_CORNER, SAME_WAY, Side, Slope, What};
use super::{Ceiling, SHEATHING};
use crate::frame::member::MemberRole;

/// A line shorter than this gets no board (m).
const SHORTEST: f64 = 0.1;
/// How far a board goes on past its line before it is cut, by its thickness.
const PAST: f64 = 6.0;
/// The least depth of a lookout (m).
const LEAST_FLAT: f64 = 0.06;
/// The least rise between two ends that makes one the upper one (m).
const RISES: f64 = 0.01;

/// A board in a line.
#[derive(Clone, Debug)]
pub(super) struct Beam {
    pub fold: Fold,
    /// Its middle, from end to end.
    pub a: Vec2,
    pub b: Vec2,
    pub slopes: Vec<usize>,
    pub size: LumberSize,
    /// The heights of its foot and its top at the drawing's zero and how they rise over the plan.
    pub foot: f64,
    pub top: f64,
    pub grad: Vec2,
    pub ring: Vec<Vec2>,
    /// Whether a valley goes on past its line, up the slope beside it.
    on: bool,
}

impl Beam {
    pub fn dir(&self) -> Vec2 {
        (self.b - self.a).normalized()
    }

    /// How far a hip or a valley hangs under the flatter one of its slopes: those of unlike pitch are not as deep.
    pub fn hangs(&self, slopes: &[Slope]) -> f64 {
        if !matches!(self.fold, Fold::Hip | Fold::Valley) {
            return 0.0;
        }
        let out = |s: &Slope| [self.a, self.b].map(|p| s.under(p) - self.foot - self.grad.dot(p)).into_iter().fold(0.0, f64::max);
        self.slopes.iter().filter_map(|k| slopes.get(*k)).map(out).fold(0.0, f64::max)
    }

    pub fn role(&self) -> MemberRole {
        match self.fold {
            Fold::Ridge => MemberRole::Ridge,
            Fold::Knee => MemberRole::Purlin,
            Fold::Valley => MemberRole::Valley,
            Fold::Hip => MemberRole::Hip,
            Fold::Edge => MemberRole::Rafter,
            Fold::Ledger => MemberRole::Ledger,
            Fold::Rim => MemberRole::Rim,
            Fold::Fascia => MemberRole::SubFascia,
        }
    }

    /// What is laid first runs on where two meet.
    fn order(&self) -> (Fold, bool, i64, i64, i64, i64) {
        let um = |v: f64| (v * 1e4).round() as i64;
        let mid = self.a.mid(self.b);
        (self.fold, !self.on, -um(self.foot + self.grad.dot(mid)) / 100, -um(self.a.dist(self.b)) / 100, um(mid.x), um(mid.y))
    }
}

/// `lines` with those that go on in one another as one: at a corner where several meet only one pair does.
pub(super) fn merged(slopes: &mut [Slope], mut lines: Vec<Meeting>) -> Vec<Meeting> {
    let mut of: Vec<usize> = (0..lines.len()).collect();
    let mut done: Vec<Vec2> = Vec::new();
    let mut order: Vec<usize> = (0..lines.len()).collect();
    order.sort_by(|i, j| lines[*i].fold.cmp(&lines[*j].fold).then(lines[*j].a.dist(lines[*j].b).total_cmp(&lines[*i].a.dist(lines[*i].b))));
    let rise = |l: &Meeting, from: Vec2, to: Vec2| {
        let s = &slopes[l.slopes[0]];
        (s.under(to) - s.under(from)) / from.dist(to).max(1e-9)
    };
    loop {
        let mut found = None;
        'search: for (n, i) in order.iter().enumerate() {
            for j in order.iter().skip(n + 1).filter(|j| lines[**j].fold == lines[*i].fold && of[**j] == **j && of[*i] == *i) {
                let (p, q) = (&lines[*i], &lines[*j]);
                for (from, at) in [(p.a, p.b), (p.b, p.a)] {
                    for (on, to) in [(q.a, q.b), (q.b, q.a)] {
                        let (d, e) = ((at - from).normalized(), (to - on).normalized());
                        let straight = at.dist(on) < ONE_CORNER && d.cross(e).abs() < SAME_WAY && d.dot(e) > 0.0;
                        let level = |a: Vec2, b: Vec2| slopes[p.slopes[0]].under(a) - slopes[q.slopes[0]].under(b);
                        if straight
                            && (rise(p, from, at) - rise(q, on, to)).abs() < 0.01
                            && level(at, on).abs() < 0.02
                            && !done.iter().any(|c| c.dist(at) < ONE_CORNER)
                        {
                            found = Some((*i, *j, from, to, at));
                            break 'search;
                        }
                    }
                }
            }
        }
        let Some((i, j, from, to, at)) = found else { break };
        done.push(at);
        let more = std::mem::take(&mut lines[j].slopes);
        lines[i].slopes.extend(more);
        (lines[i].a, lines[i].b) = (from, to);
        of[j] = i;
        for k in &mut of {
            if *k == j {
                *k = i;
            }
        }
    }
    let kept: Vec<usize> = (0..lines.len()).filter(|k| of[*k] == *k).collect();
    for side in slopes.iter_mut().flat_map(|s| s.sides.iter_mut().flatten()) {
        if let What::Line(k) = &mut side.what {
            *k = kept.iter().position(|n| *n == of[*k]).unwrap_or(0);
        }
    }
    kept.into_iter()
        .map(|k| std::mem::replace(&mut lines[k], Meeting { fold: Fold::Ridge, a: Vec2::ZERO, b: Vec2::ZERO, slopes: Vec::new() }))
        .collect()
}

/// Where a lower ridge ends in the middle of a slope only the two valleys beside it hold it: the longer one goes on up
/// that slope to the next board, and the slope is cut in two there. Which of `lines` those are.
pub(super) fn carried_on(slopes: &mut [Slope], lines: &mut [Meeting]) -> Vec<usize> {
    let mut out = Vec::new();
    let nodes: Vec<Vec2> = lines.iter().filter(|l| l.fold == Fold::Ridge).flat_map(|l| [l.a, l.b]).collect();
    for node in nodes {
        let ends_here = |l: &Meeting| l.a.dist(node) < ONE_CORNER || l.b.dist(node) < ONE_CORNER;
        let passes = |l: &Meeting| !ends_here(l) && crate::poly::point_segment_dist(node, l.a, l.b) < ONE_CORNER;
        if lines.iter().any(|l| passes(l) || (ends_here(l) && !matches!(l.fold, Fold::Valley | Fold::Ridge)))
            || lines.iter().filter(|l| ends_here(l) && l.fold == Fold::Ridge).count() != 1
        {
            continue;
        }
        let mut valleys: Vec<usize> = (0..lines.len()).filter(|k| lines[*k].fold == Fold::Valley && ends_here(&lines[*k])).collect();
        valleys.sort_by(|i, j| {
            let (p, q) = (&lines[*i], &lines[*j]);
            let longer = ((q.a.dist(q.b) - p.a.dist(p.b)) * 100.0).round();
            longer.partial_cmp(&0.0).unwrap_or(std::cmp::Ordering::Equal).then(p.a.mid(p.b).x.total_cmp(&q.a.mid(q.b).x))
        });
        for k in valleys {
            let from = if lines[k].a.dist(node) < ONE_CORNER { lines[k].b } else { lines[k].a };
            let dir = (node - from).normalized();
            let into = lines[k]
                .slopes
                .iter()
                .copied()
                .find(|s| slopes[*s].holds(node + dir * 0.05) && slopes[*s].under(node) > slopes[*s].under(from) + RISES);
            let Some(into) = into else { continue };
            if let Some(to) = split(&mut slopes[into], k, node, dir) {
                (lines[k].a, lines[k].b) = (from, to);
                out.push(k);
                break;
            }
        }
    }
    out
}

/// Cuts the slope in two along the line `k` from its corner at `node` on; where that line ends.
fn split(s: &mut Slope, k: usize, node: Vec2, dir: Vec2) -> Option<Vec2> {
    let n = s.sides.iter().position(|r| r.iter().any(|side| side.a.dist(node) < ONE_CORNER))?;
    let ring = s.sides.get(n)?.clone();
    let start = ring.iter().position(|side| side.a.dist(node) < ONE_CORNER)?;
    // The nearest side ahead.
    let hit = |side: &Side| {
        let (p, q) = (dir.cross(side.a - node), dir.cross(side.b - node));
        let on = ((p > 0.0) != (q > 0.0)).then(|| side.a.lerp(side.b, p / (p - q)))?;
        Some((on, (on - node).dot(dir))).filter(|h| h.1 > 0.05)
    };
    let all = ring.iter().enumerate().filter_map(|(i, side)| hit(side).map(|(p, u)| (i, p, u)));
    let (end, to, _) = all.min_by(|a, b| a.2.total_cmp(&b.2))?;
    let here = ring[start].a;
    let cut = |a: Vec2, b: Vec2| Side { a, b, what: What::Line(k), ..Default::default() };
    let len = ring.len();
    let walk = |from: usize, last: usize| (0..len).map(move |i| (from + i) % len).take_while(move |i| *i != last);
    let mut right: Vec<Side> = walk(start, end).map(|i| ring[i]).collect();
    right.extend([Side { b: to, ..ring[end] }, cut(to, here)]);
    let mut left: Vec<Side> = vec![cut(here, to), Side { a: to, ..ring[end] }];
    left.extend(walk((end + 1) % len, start).map(|i| ring[i]));
    let whole = |r: &Vec<Side>| r.len() >= 3 && r.iter().all(|side| side.len() > 1e-6 || side.what != What::Line(k));
    if !whole(&right) || !whole(&left) {
        return None;
    }
    for r in [&mut right, &mut left] {
        r.retain(|side| side.len() > 1e-6);
    }
    s.sides[n] = right;
    s.sides.push(left);
    Some(to)
}

/// A board `width` thick that is at least `deep`: the next one of the table.
pub(super) fn named(standard: LumberStandard, width: f64, deep: f64) -> LumberSize {
    let boards = LUMBER.iter().filter(|(s, _, w, d)| *s == standard && (w / 1000.0 - width).abs() < 0.01 && d / 1000.0 >= deep - 1e-6);
    let next = boards.min_by(|a, b| a.3.total_cmp(&b.3)).and_then(|(_, name, ..)| LumberSize::named(name));
    next.map_or_else(|| LumberSize::new(width, deep), |s| LumberSize { width, ..s })
}

/// `size` and the boards of its thickness that are less deep, the deepest first.
pub(super) fn shallower(standard: LumberStandard, size: &LumberSize) -> Vec<LumberSize> {
    let fits = |(s, _, w, d): &&(LumberStandard, &str, f64, f64)| {
        *s == standard && (w / 1000.0 - size.width).abs() < 0.01 && d / 1000.0 < size.depth - 1e-6 && d / 1000.0 > LEAST_FLAT
    };
    let mut less: Vec<LumberSize> = LUMBER.iter().filter(fits).filter_map(|(_, name, ..)| LumberSize::named(name)).collect();
    less.sort_by(|a, b| b.depth.total_cmp(&a.depth));
    less.dedup_by(|a, b| (a.depth - b.depth).abs() < 1e-6);
    std::iter::once(size.clone()).chain(less).collect()
}

/// The size and the place a line's board gets, `None` where it is too short. `vaults` are the rooms whose ceiling is the
/// underside of the roof: nothing hangs under it there.
pub(super) fn beam(
    slopes: &[Slope],
    (k, line): (usize, &Meeting),
    on: bool,
    own: (Option<&LumberSize>, LumberStandard),
    (vaults, ceilings): (&[Vec<Vec2>], &[Ceiling]),
) -> Option<Beam> {
    let (a, b) = (line.a, line.b);
    let len = a.dist(b);
    let dir = (b - a).normalized();
    if len < SHORTEST || line.slopes.is_empty() {
        return None;
    }
    // Which slopes are on its left and on its right.
    let mut beside: Vec<(&Slope, f64)> = Vec::new();
    for s in line.slopes.iter().filter_map(|i| slopes.get(*i)) {
        for side in s.sides.iter().flatten().filter(|side| side.what == What::Line(k)) {
            beside.push((s, (side.dir().perp().dot(dir.perp())).signum()));
        }
    }
    // As deep as the deepest rafters that end at it, where the thinnest of the slopes has room for that.
    let deepest = beside.iter().map(|(s, _)| &s.size).max_by(|p, q| p.depth.total_cmp(&q.depth))?;
    let room = beside.iter().map(|(s, _)| (s.thickness - SHEATHING).max(s.size.depth)).fold(f64::INFINITY, f64::min);
    let board = deepest.fitting(own.1, room)?;
    let w = board.width;
    // Flush with the tops of rafters of that size that end at its two faces.
    // One with a slope on one side alone lies all in that.
    if let [(s, side)] = beside.as_slice() {
        beside = vec![(*s, *side), (*s, -*side)];
    }
    let top_at = |p: Vec2| {
        beside
            .iter()
            .map(|(s, side)| s.under(p + dir.perp() * (side * w / 2.0)) + board.depth * s.grad.len().hypot(1.0))
            .fold(f64::INFINITY, f64::min)
    };
    let (za, zb) = (top_at(a), top_at(b));
    let rise = if (zb - za).abs() / len < 1e-6 { 0.0 } else { (zb - za) / len };
    let mut size = LumberSize { plies: 1, ..board.clone() };
    if line.fold == Fold::Ridge {
        let deep = beside.iter().map(|(s, _)| s.deep()).fold(0.0, f64::max);
        size = own.0.cloned().map_or_else(|| named(own.1, w, deep), |s| LumberSize { plies: 1, ..s });
        let under = |p: Vec2| beside.iter().map(|(s, _)| s.under(p)).fold(f64::INFINITY, f64::min);
        let mid = a.mid(b);
        let on =
            |rings: &[Vec<Vec2>]| (0..=8).map(|t| a.lerp(b, f64::from(t) / 8.0)).any(|p| rings.iter().any(|r| cadcraft_geom::point_in_polygon(r, p)));
        // Down to the underside of the roof over a vault, and to the ceiling joists elsewhere.
        let joists = ceilings.iter().filter(|(rings, _)| on(rings)).map(|(_, top)| *top).fold(f64::NEG_INFINITY, f64::max);
        let least = if on(vaults) { under(mid) } else { joists.min(under(mid)) };
        let room = top_at(mid) - least;
        if size.depth > room {
            size = LumberSize::new(size.width, room.max(0.03));
        }
    }
    let grad = dir * rise;
    // Beside one slope it goes up into the boards on the rafters as far as its foot hangs under the roof.
    let lift = beside.first().filter(|_| line.slopes.len() == 1).map_or(0.0, |(s, _)| {
        let under = [1.0, -1.0].map(|side| s.under(a + dir.perp() * (side * w / 2.0))).into_iter().fold(f64::NEG_INFINITY, f64::max);
        (under - (za - size.depth * rise.hypot(1.0))).clamp(0.0, (s.whole_depth() - s.deep()).max(0.0))
    });
    let top = za + lift - grad.dot(a);
    let foot = top - size.depth * rise.hypot(1.0);
    Some(Beam { fold: line.fold, a, b, slopes: line.slopes.clone(), size, foot, top, grad, ring: Vec::new(), on })
}

/// How `k` is cut at its end `at` by the board `o`, laid before it: along a line, what is left of it stays. `None` where
/// they do not meet; the second is how `o` is cut in turn.
fn meets(k: &Beam, at: Vec2, o: &Beam) -> Option<((Vec2, Vec2), Option<(Vec2, Vec2)>)> {
    let away = if at == k.a { k.dir() } else { -k.dir() };
    let keep = |m: Vec2| -m.perp();
    let (d, len, half) = (o.dir(), o.a.dist(o.b), o.size.width / 2.0);
    let (u, v) = ((at - o.a).dot(d), (at - o.a).dot(d.perp()));
    if v.abs() > half + k.size.width + ONE_CORNER || u < -half - k.size.width || u > len + half + k.size.width {
        return None;
    }
    let near = [o.a, o.b].into_iter().find(|e| e.dist(at) < ONE_CORNER);
    let alike = k.fold == o.fold && matches!(k.fold, Fold::Hip | Fold::Valley);
    if let Some(node) = near.filter(|_| alike) {
        // Two of a kind share the corner.
        let other = if node == o.a { d } else { -d };
        let m = (away - other).normalized();
        return (m != Vec2::ZERO).then(|| ((node, keep(m)), Some((node, keep(-m)))));
    }
    let end = [(o.a, -d), (o.b, d)].into_iter().find(|(e, _)| (at - *e).dot(d).abs() < half + k.size.width);
    if let Some((e, out)) = end
        && away.dot(out) > 0.2
    {
        return Some(((e + out * past(o, e), keep(out)), None));
    }
    let side = if away.dot(d.perp()).abs() > SAME_WAY { away.dot(d.perp()).signum() } else { v.signum() };
    Some(((o.a + d.perp() * (side * half), keep(d.perp() * side)), None))
}

/// How far the board `o` goes on past its end `e`, as it was laid.
fn past(o: &Beam, e: Vec2) -> f64 {
    let out = if e == o.a { -o.dir() } else { o.dir() };
    o.ring.iter().map(|p| (*p - e).dot(out)).fold(f64::NEG_INFINITY, f64::max).max(0.0)
}

/// Cuts all `beams` to one another and to the edges of their slopes; they come back in the order they are laid.
pub(super) fn cut(slopes: &[Slope], mut beams: Vec<Beam>) -> Vec<Beam> {
    beams.sort_by_key(Beam::order);
    let mut out: Vec<Beam> = Vec::new();
    for k in 0..beams.len() {
        let mut me = beams[k].clone();
        let (d, half) = (me.dir(), me.size.width / 2.0);
        // At a corner with another one of its kind that is square to it, it goes on to the far face of that.
        let corner = |e: Vec2, outward: Vec2| {
            let turns = |o: &Beam| {
                let there = [(o.a, o.dir()), (o.b, -o.dir())].into_iter().find(|(p, _)| p.dist(e) < ONE_CORNER);
                there.is_some_and(|(_, way)| way.dot(outward).abs() < 0.2 && o.fold == me.fold)
            };
            !matches!(me.fold, Fold::Hip | Fold::Valley) && beams.iter().enumerate().any(|(n, o)| n > k && turns(o))
        };
        let (more_a, more_b) = (corner(me.a, -d), corner(me.b, d));
        let ends = [(me.a, -d, more_a), (me.b, d, more_b)];
        let held = |e: Vec2| out.iter().any(|o| meets(&me, e, o).is_some());
        let on_edge = |e: Vec2| border(slopes, &me, e).next().is_some();
        let by = ends.map(|(e, _, more)| {
            if held(e) || on_edge(e) {
                PAST * me.size.width
            } else if more {
                half
            } else {
                0.0
            }
        });
        let (from, to) = (me.a - d * by[0], me.b + d * by[1]);
        let n = d.perp() * half;
        let mut ring = vec![from - n, to - n, to + n, from + n];
        for e in [me.a, me.b] {
            for side in border(slopes, &me, e) {
                ring = left_of(&ring, side.a, side.b - side.a);
            }
            // At an inside corner it keeps out of the rafter along the next edge.
            for side in inside_corner(slopes, &me, e) {
                ring = left_of(&ring, side.b, side.a - side.b);
            }
            let cuts: Vec<_> = out.iter().enumerate().filter_map(|(i, o)| Some((i, meets(&me, e, o)?))).collect();
            for (i, (mine, theirs)) in cuts {
                ring = left_of(&ring, mine.0, mine.1);
                if let Some((at, way)) = theirs {
                    out[i].ring = left_of(&out[i].ring, at, way);
                }
            }
        }
        let (long, wide) = (crate::panelling::extent(&ring, d), crate::panelling::extent(&ring, d.perp()));
        if ring.len() >= 3 && long.1 - long.0 > SHORTEST && wide.1 - wide.0 > half {
            // A stretch of another one in its place is left to that.
            let deep = out.iter().map(|o| crate::poly::ring_area(&common(&ring, &o.ring))).fold(0.0, f64::max);
            if deep < 0.5 * crate::poly::ring_area(&ring) {
                me.ring = ring;
                out.iter_mut().for_each(|o| ends_on(o, &me));
                out.push(me);
            }
        }
    }
    out.retain(|b| b.ring.len() >= 3);
    out
}

/// Cuts the board `o`, laid before `me`, where it ends on the side of that one.
fn ends_on(o: &mut Beam, me: &Beam) {
    let (d, half) = (me.dir(), me.size.width / 2.0);
    for (e, away) in [(o.a, o.dir()), (o.b, -o.dir())] {
        let (u, v) = ((e - me.a).dot(d), (e - me.a).dot(d.perp()));
        let inside = u > half + ONE_CORNER && u < me.a.dist(me.b) - half - ONE_CORNER && v.abs() < half + ONE_CORNER;
        let side = away.dot(d.perp());
        if inside && side.abs() > SAME_WAY {
            let m = d.perp() * side.signum();
            o.ring = left_of(&o.ring, me.a + m * half, -m.perp());
        }
    }
}

/// The edges with a rafter along them that the board `me` along an edge at a slant begins behind with its end `e`.
fn inside_corner<'a>(slopes: &'a [Slope], me: &'a Beam, e: Vec2) -> impl Iterator<Item = &'a Side> + 'a {
    let away = if e == me.a { me.dir() } else { -me.dir() };
    let of = me.slopes.iter().filter(|_| me.fold == Fold::Edge).filter_map(|i| slopes.get(*i)).flat_map(|s| s.sides.iter().flatten());
    of.filter(move |side| {
        let near = [side.a, side.b].iter().any(|p| p.dist(e) < ONE_CORNER + 1.5 * me.size.width);
        side.outer && side.what == What::Rake && near && side.dir().perp().dot(away) < -0.05
    })
}

/// The edges of the roof that the board `me` ends at with its end `e`.
fn border<'a>(slopes: &'a [Slope], me: &'a Beam, e: Vec2) -> impl Iterator<Item = &'a Side> + 'a {
    let away = if e == me.a { me.dir() } else { -me.dir() };
    let of = me.slopes.iter().filter_map(|i| slopes.get(*i)).flat_map(|s| s.sides.iter().flatten());
    of.filter(move |side| {
        side.outer && crate::poly::point_segment_dist(e, side.a, side.b) < ONE_CORNER + me.size.width && side.dir().perp().dot(away) > 0.05
    })
}

/// A beam cut at the dormer holes of the slopes it lies on: the parts that stand
/// outside every hole, each with its own ring. A knee (purlin) over a bent roof
/// runs along a bend, and a dormer in its way would otherwise take it through
/// the hole with it.
pub(super) fn cut_at_holes(beams: &[Beam], slopes: &[Slope], holes: &[(usize, Vec<Vec2>)]) -> Vec<Beam> {
    let mut out = Vec::with_capacity(beams.len());
    for b in beams {
        let rings: Vec<&[Vec2]> = holes
            .iter()
            .filter(|(k, _)| b.slopes.iter().any(|s| slopes.get(*s).is_some_and(|s| s.planes.contains(k))))
            .map(|(_, h)| h.as_slice())
            .collect();
        if rings.is_empty() {
            out.push(b.clone());
            continue;
        }
        let (d, len) = (b.dir(), b.a.dist(b.b));
        let mut cuts = vec![0.0, 1.0];
        for ring in &rings {
            for (a, c) in ring.iter().zip(ring.iter().cycle().skip(1)) {
                let e = *c - *a;
                let (den, t) = (d.cross(e), (*a - b.a).cross(e));
                if den.abs() > 1e-12 {
                    let s = t / (den * len);
                    // The crossing must lie on the hole's edge, not on its extension.
                    let u = (b.a + d * (len * s) - *a).dot(e) / e.len().powi(2);
                    if (0.0..1.0).contains(&s) && (0.0..=1.0).contains(&u) {
                        cuts.push(s);
                    }
                }
            }
        }
        cuts.sort_by(f64::total_cmp);
        cuts.dedup_by(|a, b| (*a - *b).abs() < 1e-9);
        let half = b.size.width / 2.0;
        let n = d.perp() * half;
        for pair in cuts.windows(2) {
            let (t0, t1) = (pair[0], pair[1]);
            if t1 - t0 < 1e-9 {
                continue;
            }
            let mid = b.a + d * (b.a.dist(b.b) * (t0 + t1) / 2.0);
            if rings.iter().any(|r| cadcraft_geom::point_in_polygon(r, mid)) {
                continue;
            }
            let (from, to) = (b.a + d * (b.a.dist(b.b) * t0), b.a + d * (b.a.dist(b.b) * t1));
            if from.dist(to) < 0.15 {
                // SHORTEST: the least rafter there is (m)
                continue;
            }
            out.push(Beam { a: from, b: to, ring: vec![from - n, to - n, to + n, from + n], ..b.clone() });
        }
    }
    out
}
