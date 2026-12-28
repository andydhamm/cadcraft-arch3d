//! Double joists under inside walls that run along the joists: a wall that stands between two of them has nothing but
//! the boards of the floor under it, and one right over a joist has that joist alone.
//!
//! Where a joist of the layout lies under the wall, a second one goes beside it. Elsewhere two lie side by side in the
//! middle under the wall. The joists beside them stay where the layout has them. A double joist goes from one place the
//! joists rest on to the next, as they do, in every such stretch the wall covers a good part of.

use cadcraft_doc::arch::{ArchId, ArchModel, Level, Wall};
use cadcraft_geom::Vec2;

use super::area::STRAIGHT;
use super::field::{Bay, cut_over};
use super::{Below, reaches};
use crate::frame::meet::{Bounds, bounds, near};
use crate::frame::storeys::{OVER, runs_on, without};

/// The least of a wall over one stretch of the joists that gets a double joist (m).
const LEAST_WALL: f64 = 0.6;
/// A joist whose middle is nearer than this to that of the wall is the one that is doubled, by the thickness of a joist:
/// two boards in the middle of the wall would stand in it.
const SAME_JOIST: f64 = 1.5;
/// How far beside a wall or a beam under the floor the wall over it may stand and still be right over it (m).
const RIGHT_OVER: f64 = 0.02;

/// An inside wall on a floor: the line in its middle.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Standing {
    pub a: Vec2,
    pub b: Vec2,
    half: f64,
    /// Where a bearing wall or a beam lies right under it all along: from and to, from `a`, and how high that reaches.
    held: Vec<(f64, f64, f64)>,
}

impl Standing {
    /// Whether it runs along joists along `d`.
    pub fn runs_along(&self, d: Vec2) -> bool {
        (self.b - self.a).normalized().cross(d).abs() <= STRAIGHT
    }

    fn over(&self, b: &Below) -> Option<(f64, f64, f64)> {
        let (dir, len) = ((self.b - self.a).normalized(), self.a.dist(self.b));
        let (u, v) = ((b.a - self.a).dot(dir), (b.b - self.a).dot(dir));
        let (from, to) = (u.min(v).max(0.0), u.max(v).min(len));
        let off = dir.cross(b.a.mid(b.b) - self.a).abs();
        let along = dir.cross((b.b - b.a).normalized()).abs() <= STRAIGHT;
        (along && off <= b.half + RIGHT_OVER && to - from > 1e-3).then_some((from, to, b.z.1))
    }
}

/// The inside walls that stand on the floor of `l`, in an order that does not depend on how they were drawn. A wall whose
/// studs come up through the floor from the storey under it stands on none, and a railing weighs next to nothing.
pub(super) fn standing(model: &ArchModel, l: &Level, below: &[Below]) -> Vec<Standing> {
    let through: Vec<ArchId> = model.walls.iter().filter_map(|w| runs_on(model, w)).map(|o| o.id).collect();
    // Most walls are nowhere near each other.
    let carry: Vec<(Bounds, &Below)> = below.iter().filter(|b| carries(b)).map(|b| (bounds(b.a, b.b, b.half + RIGHT_OVER), b)).collect();
    let stands = |w: &&Wall| {
        let light = w.wall_type.eq_ignore_ascii_case("railing");
        let inside = !(w.exterior || w.divider || w.retaining || light || w.is_curved()) && w.base_level == l.index;
        inside && w.start.is_finite() && w.end.is_finite() && !through.contains(&w.id) && (w.bottom_z(&model.levels) - l.elevation).abs() < OVER
    };
    let one = |w: &Wall| {
        let (a, b) = if (w.start.x, w.start.y) > (w.end.x, w.end.y) { (w.end, w.start) } else { (w.start, w.end) };
        let (one, here) = (Standing { a, b, half: w.thickness / 2.0, held: Vec::new() }, bounds(a, b, 0.0));
        let held = carry.iter().filter(|(round, _)| near(&here, round)).filter_map(|(_, b)| one.over(b)).collect();
        Standing { held, ..one }
    };
    let mut out: Vec<Standing> = model.walls.iter().filter(stands).map(one).collect();
    out.sort_by(|p, q| {
        p.a.x
            .total_cmp(&q.a.x)
            .then(p.a.y.total_cmp(&q.a.y))
            .then(p.b.x.total_cmp(&q.b.x))
            .then(p.b.y.total_cmp(&q.b.y))
            .then(p.half.total_cmp(&q.half))
    });
    out
}

/// Whether `b` carries a wall right over it: a wall that nobody says carries something carries no other one either.
fn carries(b: &Below) -> bool {
    (b.bears == Some(true) || b.concrete || b.beam.is_some()) && !b.curved && !b.through
}

/// Walls in one line, or so near each other that their joists would stand in one another, as the joists see them.
struct Line {
    /// How far left of the origin its middle is, at its least and at its greatest.
    s: (f64, f64),
    /// Half the width of the widest of them.
    half: f64,
    /// The stretches along the joists that walls stand on, and those of them with nothing but the floor under them.
    all: Vec<(f64, f64)>,
    free: Vec<(f64, f64)>,
}

impl Line {
    fn of(w: &Standing, d: Vec2, z: f64) -> Line {
        let (n, u, v) = (d.perp(), w.a.dot(d), w.b.dot(d));
        let s = w.a.mid(w.b).dot(n);
        let on = |t: f64| if v > u { u + t } else { u - t };
        let held = w.held.iter().filter(|h| reaches(h.2, z)).map(|h| (on(h.0).min(on(h.1)), on(h.0).max(on(h.1))));
        let all = vec![(u.min(v), u.max(v))];
        Line { s: (s, s), half: w.half, free: without(all.clone(), &held.collect::<Vec<_>>()), all }
    }

    fn middle(&self) -> f64 {
        (self.s.0 + self.s.1) / 2.0
    }

    fn join(&mut self, o: Line) {
        self.s = (self.s.0.min(o.s.0), self.s.1.max(o.s.1));
        self.half = self.half.max(o.half);
        let more = without(o.all, &self.all);
        self.all.extend(more);
        let more = without(o.free, &self.free);
        self.free.extend(more);
    }
}

/// How much of `list` lies between `from` and `to`.
fn covered(list: &[(f64, f64)], (from, to): (f64, f64)) -> f64 {
    list.iter().map(|(a, b)| (b.min(to) - a.max(from)).max(0.0)).sum()
}

impl Bay<'_> {
    /// Lays the double joists under those of `walls` that run along the joists; the underside of these is at `z`. Where a
    /// bearing wall or a beam right under the wall carries it one joist between the two is enough.
    pub fn under_walls(&mut self, walls: &[Standing], z: f64) {
        let (d, w) = (self.d, self.field.width);
        let mut lines: Vec<Line> = walls.iter().filter(|s| s.runs_along(d)).map(|s| Line::of(s, d, z)).collect();
        lines.sort_by(|a, b| a.s.0.total_cmp(&b.s.0).then(a.all[0].0.total_cmp(&b.all[0].0)));
        let mut joined: Vec<Line> = Vec::with_capacity(lines.len());
        for l in lines {
            match joined.last_mut().filter(|o| l.middle() - o.middle() < 2.0 * w - 1e-6) {
                Some(o) => o.join(l),
                None => joined.push(l),
            }
        }
        for line in &joined {
            self.under_line(line);
        }
    }

    /// The middle between the two boards of a double joist under `line`, and which joist of the layout is one of them.
    /// `None` where two boards lie there already or have no room.
    fn place_for_two(&self, line: &Line) -> Option<(f64, Option<usize>)> {
        let (w, s) = (self.field.width, line.middle());
        let meets = |span: &(f64, f64)| covered(&line.all, *span) > 0.0;
        // Further off nothing stands in the way of two boards under it.
        let close = |mid: f64| (mid - s).abs() < line.half + 4.0 * w;
        let there: Vec<f64> = self.laid.iter().filter(|l| close(l.0) && meets(&l.1)).map(|l| l.0).collect();
        if there.iter().filter(|m| (**m - s).abs() <= line.half + w / 2.0).count() > 1 {
            return None;
        }
        let off = |k: &usize| (self.lines[*k].0 - s).abs();
        let own = (0..self.lines.len())
            .filter(|k| off(k) < SAME_JOIST * w && !self.doubled.iter().any(|(n, span)| n == k && meets(span)))
            .min_by(|a, b| off(a).total_cmp(&off(b)));
        // What two boards must not stand in.
        let of_layout = self.lines.iter().enumerate().filter(|(k, l)| Some(*k) != own && close(l.0)).map(|(_, l)| l.0);
        let others: Vec<f64> = of_layout.chain(there).collect();
        let is_free = |c: &f64| others.iter().all(|o| (c - w / 2.0 - o).abs() > w - 1e-6 && (c + w / 2.0 - o).abs() > w - 1e-6);
        let mut places: Vec<f64> = match own {
            Some(k) => vec![self.lines[k].0 + w / 2.0, self.lines[k].0 - w / 2.0],
            None => std::iter::once(s).chain(others.iter().flat_map(|o| [o + 1.5 * w, o - 1.5 * w])).collect(),
        };
        places.retain(|c| (c - s).abs() <= line.half + w && is_free(c));
        places.into_iter().min_by(|a, b| (a - s).abs().total_cmp(&(b - s).abs())).map(|c| (c, own))
    }

    fn under_line(&mut self, line: &Line) {
        let (d, w, s) = (self.d, self.field.width, line.middle());
        let there = self.lines.iter().any(|l| (l.0 - s).abs() <= line.half + w / 2.0);
        let Some((middle, own)) = self.place_for_two(line) else { return };
        for gap in self.plan.gaps(d, (middle - w, middle + w)) {
            // What runs nearly along them there, as the double boards at the edge of a room do, is under the wall already.
            if self.ends_alongside(middle, &gap) {
                continue;
            }
            let cuts = cut_over(&self.crossed(middle, &gap, |k| self.bears[k]), gap);
            let ends: Vec<f64> = [gap.from].into_iter().chain(cuts.iter().map(|c| c.1)).chain([gap.to]).collect();
            for span in ends.windows(2).map(|e| (e[0], e[1])) {
                if covered(&line.free, span) >= LEAST_WALL {
                    for mid in [middle - w / 2.0, middle + w / 2.0] {
                        let there = self.under(mid, span, (gap.from, gap.to));
                        // The joist of the layout goes on past what stands in the place of the other alone.
                        if let Some((k, there)) = own.filter(|k| (self.lines[*k].0 - mid).abs() < 1e-6).zip(there) {
                            self.doubled.push((k, there));
                        }
                    }
                } else if !there && covered(&line.all, span) >= LEAST_WALL {
                    self.under(s, span, (gap.from, gap.to));
                }
            }
        }
    }

    /// Keeps the place for the joist `mid` left of the origin from one end of `span` to the other; one that ends at the
    /// edge of what was free for both, `most`, goes on to its own. From where to where it lies then.
    fn under(&mut self, mid: f64, span: (f64, f64), most: (f64, f64)) -> Option<(f64, f64)> {
        let half_way = (span.0 + span.1) / 2.0;
        let own = self.plan.gaps(self.d, self.across(mid)).into_iter().find(|g| g.from < half_way && g.to > half_way)?;
        let from = if span.0 > most.0 { span.0 } else { own.from };
        let to = if span.1 < most.1 { span.1 } else { own.to };
        let mut slants = self.slants(mid, (own.from, own.to));
        if from > own.from {
            slants[0] = [0.0; 2];
        }
        if to < own.to {
            slants[1] = [0.0; 2];
        }
        // The other stretch of a pair that is parted on one side alone finds it there.
        if self.laid.iter().any(|(m, there, _)| (m - mid).abs() < 1e-6 && there.1.min(to) - there.0.max(from) > 1e-3) {
            return None;
        }
        self.laid.push((mid, (from, to), slants));
        Some((from, to))
    }
}
