//! The plan symbol of a stair (phase 17): nosing lines solid up to the plan cut, a break line,
//! the lines beyond dashed and a walk arrow UP on the lower level; the part seen through the
//! well, solid, with an arrow DN on the upper level. An L or U stair also shows its landing, and
//! its arrow follows the turn. Pure 2D, centred on the stair's `start`.

use cadcraft_doc::{ArchModel, Stair};
use cadcraft_geom::Vec2;

use crate::stair_geom::{Flight, MAX_FLIGHT_TREADS, NOSING};
use crate::stair_layout::{Landing, StairParts, stair_parts};

/// Plan cut used when a stair's own is not a positive finite number.
const DEFAULT_CUT: f64 = 1.2;
/// Length of the arrowhead strokes.
const HEAD: f64 = 0.1;
/// Distance of the UP / DN label from the flight end.
const LABEL_GAP: f64 = 0.15;
/// Height of the UP / DN label.
const LABEL_HEIGHT: f64 = 0.15;

/// What a symbol line is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SymbolRole {
    /// A nosing line across the width.
    Nosing,
    /// The diagonal break line at the plan cut.
    Break,
    /// A side line along the flight.
    Side,
    /// The walk arrow (shaft and head strokes).
    Arrow,
    /// The free edges of a landing.
    Landing,
    /// The outline of the well.
    Well,
    /// The UP / DN text (never a line).
    Label,
}

impl SymbolRole {
    /// The lower-case role name.
    pub fn name(self) -> &'static str {
        match self {
            SymbolRole::Nosing => "nosing",
            SymbolRole::Break => "break",
            SymbolRole::Side => "side",
            SymbolRole::Arrow => "arrow",
            SymbolRole::Landing => "landing",
            SymbolRole::Well => "well",
            SymbolRole::Label => "label",
        }
    }
}

/// One polyline of the symbol.
#[derive(Clone, Debug, PartialEq)]
pub struct SymbolLine {
    /// What the line is for.
    pub role: SymbolRole,
    /// Drawn dashed (above the plan cut).
    pub dashed: bool,
    /// Plan points; a closed line repeats its first point.
    pub points: Vec<Vec2>,
}

/// The UP / DN text.
#[derive(Clone, Debug, PartialEq)]
pub struct SymbolLabel {
    /// The text.
    pub text: String,
    /// Centre of the text.
    pub at: Vec2,
    /// Reading direction in radians (along the flight).
    pub angle: f64,
    /// Text height in metres.
    pub height: f64,
}

/// A stair's plan symbol.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct StairSymbol {
    /// The lines.
    pub lines: Vec<SymbolLine>,
    /// The UP / DN label.
    pub label: Option<SymbolLabel>,
}

impl StairSymbol {
    fn line(&mut self, role: SymbolRole, dashed: bool, points: Vec<Vec2>) {
        if points.len() >= 2 && points.iter().all(|p| p.is_finite()) && self.lines.len() < 4 * MAX_FLIGHT_TREADS {
            self.lines.push(SymbolLine { role, dashed, points });
        }
    }

    /// An arrow along `t = 0` from `u0` to `u1`; the head points toward `u1`.
    fn arrow(&mut self, f: &Flight, u0: f64, u1: f64) {
        if !(u0.is_finite() && u1.is_finite()) || (u1 - u0).abs() < 1e-9 {
            return;
        }
        self.line(SymbolRole::Arrow, false, f.line.line(u0, 0.0, u1, 0.0));
        self.head(f, u1, if u1 > u0 { -1.0 } else { 1.0 });
    }

    /// The two head strokes of an arrow at `u`, drawn back along `back` (1 or -1).
    fn head(&mut self, f: &Flight, u: f64, back: f64) {
        let (c, s) = (std::f64::consts::FRAC_PI_6.cos() * HEAD, std::f64::consts::FRAC_PI_6.sin() * HEAD);
        for side in [-1.0, 1.0] {
            self.line(SymbolRole::Arrow, false, vec![f.at(u, 0.0), f.at(u + back * c, side * s)]);
        }
    }

    /// The edges of `landing` no flight meets: `above` is the flight that leaves it.
    fn landing(&mut self, dashed: bool, landing: &Landing, below: &Flight, above: &Flight) {
        let (half, ring) = (below.width / 2.0, landing.ring());
        // The stretch of an edge a flight's end covers, as distances from the edge's start.
        let met = |a: Vec2, b: Vec2, f: &Flight, u: f64| {
            let (len, along) = ((b - a).len(), (b - a).normalized());
            let (p, q) = (f.at(u, -half), f.at(u, half));
            let on = [p, q].iter().all(|p| (*p - a).cross(along).abs() < 1e-6);
            let (d, e) = ((p - a).dot(along), (q - a).dot(along));
            (on && d.min(e) > -1e-6 && d.max(e) < len + 1e-6).then_some((d.min(e), d.max(e)))
        };
        for (a, b) in ring.iter().zip(ring.iter().cycle().skip(1)) {
            let along = (*b - *a).normalized();
            let mut gaps: Vec<(f64, f64)> = [met(*a, *b, below, below.line.run), met(*a, *b, above, 0.0)].into_iter().flatten().collect();
            gaps.sort_by(|x, y| x.0.total_cmp(&y.0));
            let mut from = 0.0;
            for (lo, hi) in gaps.into_iter().chain([((*b - *a).len(), f64::INFINITY)]) {
                if lo - from > 1e-6 {
                    self.line(SymbolRole::Landing, dashed, vec![*a + along * from, *a + along * lo]);
                }
                from = hi;
            }
        }
    }
}

/// The plan symbol of `s` for the plan showing `level` (`None`: all levels, which draws the lower
/// symbol and the well). `None` for a stair without a flight, or a level the stair does not touch.
pub fn stair_symbol(model: &ArchModel, s: &Stair, level: Option<u32>) -> Option<StairSymbol> {
    let parts = stair_parts(model, s)?;
    let well = well_ring(s);
    match level {
        None => {
            let mut sym = lower(&parts, s)?;
            if let Some(ring) = well {
                sym.line(SymbolRole::Well, false, ring);
            }
            Some(sym)
        }
        Some(l) if l == s.from_level => lower(&parts, s),
        Some(l) if l == s.to_level => upper(&parts, s, well),
        Some(_) => None,
    }
}

/// The closed well outline, when the well has three or more finite points.
fn well_ring(s: &Stair) -> Option<Vec<Vec2>> {
    if s.well.len() < 3 || !s.well.iter().all(|p| p.is_finite()) {
        return None;
    }
    let mut ring = s.well.clone();
    ring.push(s.well[0]);
    Some(ring)
}

/// Where the plan cut crosses a stair.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Cut {
    /// Below every tread, or above the last: no break line.
    None,
    /// On flight `.0`, over the tread's depth that starts at `u` = `.1`.
    At(usize, f64),
}

/// The break line's right end, middle and left end, as parts of the tread it crosses.
const BREAK: [f64; 3] = [0.2, 0.5, 0.8];

/// The break of a stair cut at height `cut`: between the last tread at or under it and the next.
fn find_cut(parts: &StairParts, cut: f64) -> (usize, Cut) {
    let mut below = 0;
    let mut solid = 0;
    let mut at = Cut::None;
    for (i, f) in parts.flights.iter().enumerate() {
        let (l, treads) = (&f.line, f.line.treads.min(MAX_FLIGHT_TREADS));
        let n = (1..=treads).take_while(|k| (below + *k) as f64 * l.riser <= cut + 1e-9).count();
        solid += n;
        if n >= 1 && n < treads || n == treads && i + 1 < parts.flights.len() {
            at = Cut::At(i, f.nosing_u(n));
        }
        // The landing past this flight is the next level.
        if n < treads || i + 1 == parts.flights.len() {
            break;
        }
        below += treads + 1;
        if below as f64 * l.riser > cut + 1e-9 {
            break;
        }
        solid += 1;
        // The break crosses the landing, just before the flight that leaves it.
        at = Cut::At(i + 1, -l.tread);
    }
    let levels: usize = parts.flights.iter().map(|f| f.line.treads.min(MAX_FLIGHT_TREADS)).sum::<usize>() + parts.landings.len();
    (solid, if solid == levels { Cut::None } else { at })
}

fn lower(parts: &StairParts, s: &Stair) -> Option<StairSymbol> {
    let mut sym = StairSymbol::default();
    let cut = if s.plan_cut.is_finite() && s.plan_cut > 0.0 { s.plan_cut } else { DEFAULT_CUT };
    let (solid, at) = find_cut(parts, cut);
    let mut level = 0;
    for (i, f) in parts.flights.iter().enumerate() {
        let (l, w) = (&f.line, f.width / 2.0);
        for k in 1..=l.treads.min(MAX_FLIGHT_TREADS) {
            level += 1;
            let u = f.nosing_u(k);
            sym.line(SymbolRole::Nosing, level > solid, vec![f.at(u, -w), f.at(u, w)]);
        }
        if let Some((landing, above)) = parts.landings.get(i).zip(parts.flights.get(i + 1)) {
            // The landing's own nosing, and its free edges.
            level += 1;
            sym.line(SymbolRole::Nosing, level > solid, vec![f.at(l.run - NOSING, -w), f.at(l.run - NOSING, w)]);
            sym.landing(level > solid, landing, f, above);
        }
        let start = if i == 0 { -NOSING } else { 0.0 };
        match at {
            Cut::At(on, us) if on == i => {
                let (ua, ub) = (us + BREAK[0] * l.tread, us + BREAK[2] * l.tread);
                sym.line(SymbolRole::Break, false, l.line(ua, -w, ub, w));
                for (t, u) in [(-w, ua), (w, ub)] {
                    if u > start {
                        sym.line(SymbolRole::Side, false, l.line(start, t, u, t));
                    }
                    sym.line(SymbolRole::Side, true, l.line(u.max(start), t, l.run, t));
                }
            }
            _ => {
                let past = matches!(at, Cut::At(on, _) if on < i) || solid == 0 && parts.turns();
                sym.line(SymbolRole::Side, past, l.line(start, -w, l.run, -w));
                sym.line(SymbolRole::Side, past, l.line(start, w, l.run, w));
            }
        }
    }
    let first = parts.first()?;
    if parts.turns() {
        walk_arrow(&mut sym, parts, at);
    } else {
        let end = match at {
            Cut::At(_, us) => us + BREAK[1] * first.line.tread,
            Cut::None => first.line.run - HEAD,
        };
        sym.arrow(first, -NOSING + 0.1, end);
    }
    sym.label = label("UP", first, s.direction, -NOSING - LABEL_GAP);
    Some(sym)
}

/// The UP arrow of a stair that turns: along every flight and round the landings to the top,
/// dashed past the break, with its head at the arrival.
fn walk_arrow(sym: &mut StairSymbol, parts: &StairParts, at: Cut) {
    let (Some(first), Some(last)) = (parts.first(), parts.last()) else { return };
    let (tail, tip) = (first.at(-NOSING + 0.1, 0.0), last.line.run - HEAD);
    let corners = parts.corners();
    // Where the shaft crosses the break, and how many corners come before it.
    let (cross, turned) = match at {
        Cut::At(i, us) => (parts.flights.get(i).map(|f| f.at(us + BREAK[1] * f.line.tread, 0.0)), if i == 0 { 0 } else { corners.len() }),
        Cut::None => (None, corners.len()),
    };
    let (before, after) = corners.split_at(turned.min(corners.len()));
    let mut shaft = vec![tail];
    shaft.extend(before);
    match cross {
        Some(p) => {
            shaft.push(p);
            sym.line(SymbolRole::Arrow, false, shaft);
            let mut rest = vec![p];
            rest.extend(after);
            rest.push(last.at(tip, 0.0));
            sym.line(SymbolRole::Arrow, true, rest);
        }
        None => {
            shaft.push(last.at(tip, 0.0));
            sym.line(SymbolRole::Arrow, false, shaft);
        }
    }
    sym.head(last, tip, -1.0);
}

/// Where flight `i` comes into view through the well, as a `u` on it; `None` when none of it does.
fn seen_from(parts: &StairParts, i: usize, well: Option<&[Vec2]>) -> Option<f64> {
    let f = parts.flights.get(i)?;
    let start = if i == 0 { -NOSING } else { 0.0 };
    let Some(ring) = well else { return Some(start) };
    if !parts.turns() {
        return Some(ring.iter().map(|p| f.local(*p).0).fold(f64::INFINITY, f64::min)).filter(|u| u.is_finite());
    }
    // The first point up the flight, in steps finer than a tread, that is in the well.
    let steps = 4 * f.line.treads;
    let step = f.line.run / steps as f64;
    let open = |k: &usize| cadcraft_geom::point_in_polygon(ring, f.at((*k as f64 + 0.5) * step, 0.0));
    (0..steps).find(open).map(|k| k as f64 * step)
}

fn upper(parts: &StairParts, s: &Stair, well: Option<Vec<Vec2>>) -> Option<StairSymbol> {
    let mut sym = StairSymbol::default();
    let ring = well.as_deref();
    let mut route: Vec<Vec2> = Vec::new();
    for (i, f) in parts.flights.iter().enumerate() {
        let (l, w) = (&f.line, f.width / 2.0);
        let seen = seen_from(parts, i, ring);
        if let Some(u_w) = seen {
            for k in 1..=l.treads.min(MAX_FLIGHT_TREADS) {
                let u = f.nosing_u(k);
                // An upper flight's first nosing is over its landing, which is seen before it.
                if u >= u_w - 1e-9 || (i > 0 && k == 1 && u_w < 1e-9) {
                    sym.line(SymbolRole::Nosing, false, vec![f.at(u, -w), f.at(u, w)]);
                }
            }
            if u_w < l.run {
                sym.line(SymbolRole::Side, false, l.line(u_w, -w, l.run, -w));
                sym.line(SymbolRole::Side, false, l.line(u_w, w, l.run, w));
            }
            if route.is_empty() {
                route.push(f.at(u_w + 0.1, 0.0));
            }
        }
        let Some((landing, above)) = parts.landings.get(i).zip(parts.flights.get(i + 1)) else { continue };
        if ring.is_none_or(|r| cadcraft_geom::point_in_polygon(r, landing.centre())) {
            if seen.is_some() {
                sym.line(SymbolRole::Nosing, false, vec![f.at(l.run - NOSING, -w), f.at(l.run - NOSING, w)]);
            }
            sym.landing(false, landing, f, above);
            route.extend(parts.corners());
        }
    }
    if let Some(ring) = well.clone() {
        sym.line(SymbolRole::Well, false, ring);
    }
    let top = parts.last()?;
    let run = top.line.run;
    if parts.turns() {
        // Down the way it climbs, to where the stair goes out of sight.
        route.push(top.at(run - 0.1, 0.0));
        route.reverse();
        let next = route.iter().copied().rev().nth(1);
        if let (Some(tip), Some(from)) = (route.last().copied(), next)
            && from.dist(tip) > HEAD
        {
            sym.line(SymbolRole::Arrow, false, route);
            let back = (from - tip).normalized();
            for side in [-1.0, 1.0] {
                let stroke = back * std::f64::consts::FRAC_PI_6.cos() + back.perp() * (side * std::f64::consts::FRAC_PI_6.sin());
                sym.line(SymbolRole::Arrow, false, vec![tip, tip + stroke * HEAD]);
            }
        }
    } else {
        let u_w = seen_from(parts, 0, ring).unwrap_or(-NOSING);
        if u_w + 0.1 < run - 0.1 {
            sym.arrow(top, run - 0.1, u_w + 0.1);
        }
    }
    let angle = if parts.turns() { top.line.dir.angle() } else { s.direction };
    sym.label = label("DN", top, angle, run + LABEL_GAP);
    Some(sym)
}

fn label(text: &str, f: &Flight, direction: f64, u: f64) -> Option<SymbolLabel> {
    let at = f.at(u, 0.0);
    (at.is_finite() && direction.is_finite()).then(|| SymbolLabel {
        text: text.into(),
        at,
        angle: direction + f.line.turned(u),
        height: LABEL_HEIGHT,
    })
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;
    use cadcraft_doc::Level;
    use cadcraft_doc::arch::{StairShape, StairTurn};

    fn model(stair: Stair) -> (ArchModel, Stair) {
        let mut m = ArchModel::default();
        m.levels.push(Level { index: 0, elevation: 0.0, ..Default::default() });
        m.levels.push(Level { index: 1, elevation: 2.7, ..Default::default() });
        let id = m.push_stair(stair);
        let s = m.stairs.iter().find(|s| s.id == id).cloned().unwrap();
        (m, s)
    }

    fn phase5() -> Stair {
        Stair {
            start: Vec2::new(2.0, 1.0),
            well: vec![Vec2::new(2.508, 0.5), Vec2::new(5.81, 0.5), Vec2::new(5.81, 1.5), Vec2::new(2.508, 1.5)],
            ..Stair::default()
        }
    }

    fn of(sym: &StairSymbol, role: SymbolRole, dashed: bool) -> Vec<&SymbolLine> {
        sym.lines.iter().filter(|l| l.role == role && l.dashed == dashed).collect()
    }

    #[test]
    fn lower_symbol_brief_numbers() {
        let (m, s) = model(phase5());
        let sym = stair_symbol(&m, &s, Some(0)).unwrap();
        let solid = of(&sym, SymbolRole::Nosing, false);
        let dashed = of(&sym, SymbolRole::Nosing, true);
        assert_eq!((solid.len(), dashed.len()), (7, 8));
        for (k, l) in solid.iter().enumerate() {
            assert!((l.points[0].x - (1.975 + 0.254 * k as f64)).abs() < 1e-9);
            assert!((l.points[0].y - 0.5).abs() < 1e-9 && (l.points[1].y - 1.5).abs() < 1e-9);
        }
        assert!((dashed[0].points[0].x - 3.753).abs() < 1e-9);
        assert!((dashed[7].points[0].x - 5.531).abs() < 1e-9);
        let brk = of(&sym, SymbolRole::Break, false);
        assert_eq!(brk.len(), 1);
        assert!((brk[0].points[0].x - 3.5498).abs() < 1e-9 && (brk[0].points[1].x - 3.7022).abs() < 1e-9);
        assert!((brk[0].points[0].y - 0.5).abs() < 1e-9 && (brk[0].points[1].y - 1.5).abs() < 1e-9);
        assert_eq!(of(&sym, SymbolRole::Side, false).len(), 2);
        assert_eq!(of(&sym, SymbolRole::Side, true).len(), 2);
        assert_eq!(of(&sym, SymbolRole::Arrow, false).len(), 3);
        assert!(of(&sym, SymbolRole::Well, false).is_empty());
        let label = sym.label.unwrap();
        assert_eq!(label.text, "UP");
        assert!((label.at.x - 1.825).abs() < 1e-9 && (label.at.y - 1.0).abs() < 1e-9);
    }

    #[test]
    fn plan_cut_moves_the_break() {
        let (m, s) = model(Stair { plan_cut: 1.5, ..phase5() });
        let sym = stair_symbol(&m, &s, Some(0)).unwrap();
        assert_eq!((of(&sym, SymbolRole::Nosing, false).len(), of(&sym, SymbolRole::Nosing, true).len()), (8, 7));
        // Non-finite or non-positive cuts fall back to 1.2.
        for bad in [f64::NAN, 0.0, -1.0] {
            let (m, s) = model(Stair { plan_cut: bad, ..phase5() });
            let sym = stair_symbol(&m, &s, Some(0)).unwrap();
            assert_eq!(of(&sym, SymbolRole::Nosing, false).len(), 7);
        }
    }

    #[test]
    fn a_short_flight_has_no_break() {
        let (m, s) = model(Stair { plan_cut: 10.0, ..phase5() });
        let sym = stair_symbol(&m, &s, Some(0)).unwrap();
        assert!(of(&sym, SymbolRole::Break, false).is_empty());
        assert_eq!(of(&sym, SymbolRole::Nosing, false).len(), 15);
        assert!(sym.lines.iter().all(|l| !l.dashed));
        assert_eq!(of(&sym, SymbolRole::Side, false).len(), 2);
    }

    #[test]
    fn upper_symbol_shows_the_well_part() {
        let (m, s) = model(phase5());
        let sym = stair_symbol(&m, &s, Some(1)).unwrap();
        let solid = of(&sym, SymbolRole::Nosing, false);
        assert_eq!(solid.len(), 12);
        assert!((solid[0].points[0].x - 2.737).abs() < 1e-9);
        assert!(sym.lines.iter().all(|l| !l.dashed));
        assert_eq!(of(&sym, SymbolRole::Well, false).len(), 1);
        assert_eq!(sym.label.as_ref().unwrap().text, "DN");
        let arrow = of(&sym, SymbolRole::Arrow, false);
        assert_eq!(arrow.len(), 3);
        // The shaft points down the flight: from the run end toward the well start.
        assert!(arrow[0].points[0].x > arrow[0].points[1].x);
    }

    #[test]
    fn all_levels_draws_the_lower_symbol_and_the_well() {
        let (m, s) = model(phase5());
        let all = stair_symbol(&m, &s, None).unwrap();
        let low = stair_symbol(&m, &s, Some(0)).unwrap();
        assert_eq!(all.lines.len(), low.lines.len() + 1);
        assert_eq!(of(&all, SymbolRole::Well, false).len(), 1);
        assert_eq!(all.label.unwrap().text, "UP");
    }

    #[test]
    fn other_levels_draw_nothing() {
        let (m, s) = model(phase5());
        assert!(stair_symbol(&m, &s, Some(2)).is_none());
    }

    #[test]
    fn direction_90_rotates() {
        let (m, s) = model(Stair { direction: std::f64::consts::FRAC_PI_2, ..phase5() });
        let sym = stair_symbol(&m, &s, Some(0)).unwrap();
        let first = &of(&sym, SymbolRole::Nosing, false)[0].points;
        // Travel is +y; left of travel is -x: the line spans x 1.5 to 0.5 at y = 1 - 0.025.
        assert!((first[0].y - 0.975).abs() < 1e-9 && (first[0].x - 2.5).abs() < 1e-9, "{first:?}");
        assert!((first[1].x - 1.5).abs() < 1e-9);
        let label = sym.label.unwrap();
        assert!((label.angle - std::f64::consts::FRAC_PI_2).abs() < 1e-12);
    }

    /// An L or U stair of the phase-5 size with its landing at riser 8, seen on the lower level.
    fn turned(shape: StairShape, turn: StairTurn, plan_cut: f64) -> (Stair, StairParts, StairSymbol) {
        let (m, s) = model(Stair { turn, plan_cut, well: Vec::new(), ..phase5() }.with_shape(shape));
        let sym = stair_symbol(&m, &s, Some(0)).unwrap();
        (s.clone(), stair_parts(&m, &s).unwrap(), sym)
    }

    fn length(lines: &[&SymbolLine]) -> f64 {
        lines.iter().flat_map(|l| l.points.windows(2)).map(|w| w[0].dist(w[1])).sum()
    }

    #[test]
    fn a_turned_stair_shows_its_landing_and_the_arrow_goes_round_it() {
        for (shape, corners, free) in [(StairShape::L, 1, 2.0), (StairShape::U, 2, 2.1 + 2.0 + 0.1)] {
            for turn in [StairTurn::Left, StairTurn::Right] {
                let (_, parts, sym) = turned(shape, turn, 10.0);
                // 7 + 7 treads and the landing's own nosing, all under a cut this high.
                assert_eq!((of(&sym, SymbolRole::Nosing, false).len(), of(&sym, SymbolRole::Nosing, true).len()), (15, 0));
                assert!(of(&sym, SymbolRole::Break, false).is_empty() && of(&sym, SymbolRole::Side, true).is_empty());
                let edges = of(&sym, SymbolRole::Landing, false);
                assert!((length(&edges) - free).abs() < 1e-9, "the edges no flight meets: {edges:?}");
                let arrow = of(&sym, SymbolRole::Arrow, false);
                assert_eq!((arrow.len(), arrow[0].points.len()), (3, corners + 2));
                let top = parts.last().unwrap();
                let tip = *arrow[0].points.last().unwrap();
                assert!(tip.dist(top.at(top.line.run - HEAD, 0.0)) < 1e-9, "it ends at the arrival");
                assert!(arrow[1].points[0].dist(tip) < 1e-9);
            }
        }
    }

    #[test]
    fn the_cut_line_moves_from_flight_to_landing_to_flight() {
        for shape in [StairShape::L, StairShape::U] {
            // Riser 0.16875: 7 treads below the landing at 1.35, then 7 more.
            for (cut, solid, on) in [(0.5, 2, 0), (1.2, 7, 0), (1.4, 8, 1), (2.0, 11, 1)] {
                let (_, parts, sym) = turned(shape, StairTurn::Left, cut);
                let count = |dashed| of(&sym, SymbolRole::Nosing, dashed).len();
                assert_eq!((count(false), count(true)), (solid, 15 - solid), "{shape:?} {cut}");
                let landing = of(&sym, SymbolRole::Landing, false);
                assert_eq!(landing.is_empty(), solid < 8, "the landing is dashed above the cut");
                let brk = of(&sym, SymbolRole::Break, false);
                assert_eq!(brk.len(), 1);
                let middle = (brk[0].points[0] + brk[0].points[1]) / 2.0;
                assert!(parts.flights[on].local(middle).1.abs() < 1e-9, "the break crosses flight {on}");
                // The shaft is solid to the break and dashed beyond.
                let beyond = of(&sym, SymbolRole::Arrow, true);
                assert!(beyond.len() == 1 && beyond[0].points[0].dist(middle) < 1e-9);
            }
        }
        // Under the first tread everything is above the cut.
        let (_, _, sym) = turned(StairShape::L, StairTurn::Left, 0.1);
        assert!(of(&sym, SymbolRole::Nosing, false).is_empty() && of(&sym, SymbolRole::Side, false).is_empty());
    }

    #[test]
    fn the_upper_symbol_of_a_turned_stair_shows_what_the_well_opens() {
        for shape in [StairShape::L, StairShape::U] {
            let (mut m, s) = model(Stair { shape, ..phase5() });
            let well = crate::stair_well::stair_well(&m, &s).unwrap().ring;
            m.stairs[0].well = well;
            let parts = stair_parts(&m, &s).unwrap();
            let sym = stair_symbol(&m, &m.stairs[0], Some(1)).unwrap();
            // As on a straight stair the well starts at tread 3, so nosing 4 is the first seen.
            assert_eq!(of(&sym, SymbolRole::Nosing, false).len(), 4 + 1 + 7);
            assert!(!of(&sym, SymbolRole::Landing, false).is_empty());
            assert!(sym.lines.iter().all(|l| !l.dashed));
            let top = parts.last().unwrap();
            let label = sym.label.unwrap();
            assert!(label.text == "DN" && label.at.dist(top.at(top.line.run + LABEL_GAP, 0.0)) < 1e-9);
            assert!((label.angle - top.line.dir.angle()).abs() < 1e-12);
            let shaft = &sym.lines.iter().find(|l| l.role == SymbolRole::Arrow).unwrap().points;
            assert!(shaft[0].dist(top.at(top.line.run - 0.1, 0.0)) < 1e-9 && shaft.last().unwrap().dist(Vec2::new(2.608, 1.0)) < 1e-9, "{shaft:?}");
        }
    }

    #[test]
    fn hostile_stairs_give_none() {
        for bad in [
            Stair { width: f64::NAN, ..phase5() },
            Stair { tread_depth: 0.0, ..phase5() },
            Stair { start: Vec2::new(f64::INFINITY, 0.0), ..phase5() },
            Stair { riser_height: -1.0, ..phase5() },
        ] {
            let (m, s) = model(bad);
            assert!(stair_symbol(&m, &s, Some(0)).is_none());
            assert!(stair_symbol(&m, &s, None).is_none());
        }
        // A NaN in the well draws no well and cannot move the upper start.
        let (m, s) = model(Stair { well: vec![Vec2::ZERO, Vec2::new(f64::NAN, 0.0), Vec2::new(2.0, 1.0)], ..phase5() });
        let sym = stair_symbol(&m, &s, None).unwrap();
        assert!(of(&sym, SymbolRole::Well, false).is_empty());
        let up = stair_symbol(&m, &s, Some(1)).unwrap();
        assert_eq!(of(&up, SymbolRole::Nosing, false).len(), 15);
        // A tiny tread depth is capped.
        let (m, s) = model(Stair { run: 10.0, tread_depth: 0.001, treads: usize::MAX, ..phase5() });
        let sym = stair_symbol(&m, &s, Some(0)).unwrap();
        assert!(sym.lines.len() <= 4 * MAX_FLIGHT_TREADS);
    }
}
