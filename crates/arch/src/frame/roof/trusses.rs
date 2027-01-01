//! Trusses in place of rafters: the rafters are laid as in any other roof, and each pair that meets over the ridge becomes
//! the top chords of a truss. Nothing else decides where a truss stands, but for the skylights it would go through.

use cadcraft_geom::Vec2;

use super::cut::Run;
use super::slope::Slope;
use super::{Lay, Truss};
use crate::frame::MOST;
use crate::frame::member::{Host, Member, MemberKey, MemberRole, Place};
use crate::frame::truss::{Piece, Shape, TrussKind};
use crate::frame::truss_plan::{DOUBLE, TrussPlan, stretches};
use crate::panelling::extent;

/// Rafters this near to one line are a pair (m).
const PAIR: f64 = 0.02;
/// How far short of a bearing or of the ridge a rafter that reaches it may end (m).
const SHORT: f64 = 0.05;
/// The depth chords and webs have at least: a 2x4, or a 45x95 (m).
const BAR: f64 = 0.08;
/// The most pieces one truss has.
const PIECES: usize = 12;

/// A rafter as the chord of a truss.
#[derive(Clone)]
struct Chord {
    member: Member,
    /// Its middle, left of the origin along the trusses, and its stretch along them.
    v: f64,
    u: (f64, f64),
}

impl Chord {
    /// `m` as a chord along `d`; itself when it is none.
    fn of(m: Member, d: Vec2) -> Result<Chord, Member> {
        let runs_along = m.board.along.normalized().cross(d).abs() < 1e-3;
        if m.key.role != MemberRole::Rafter || !runs_along || m.board.tilt.is_none() {
            return Err(m);
        }
        let side = extent(&m.board.ring, d.perp());
        Ok(Chord { v: (side.0 + side.1) / 2.0, u: extent(&m.board.ring, d), member: m })
    }

    /// Its underside and its top along `d`: z = a + b * u.
    fn lines(&self, d: Vec2) -> [(f64, f64); 2] {
        let n = d.perp();
        self.member.board.tilt.unwrap_or_default().map(|[a, b, c]| (c + Vec2::new(a, b).dot(n) * self.v, Vec2::new(a, b).dot(d)))
    }

    /// The height of the plate it lies on at the bearing `u`: in its notch, else under it.
    fn seat(&self, d: Vec2, u: f64) -> f64 {
        let sign = if self.member.board.along.dot(d) < 0.0 { -1.0 } else { 1.0 };
        let lies = |s: &&crate::boards::Seat| {
            let (from, to) = ((s.from * sign).min(s.to * sign), (s.from * sign).max(s.to * sign));
            from < u + 0.2 && to > u - 0.2
        };
        let [(a, b), _] = self.lines(d);
        self.member.board.seats.iter().find(lies).map_or(a + b * u, |s| s.z)
    }

    /// The same chord with its middle at `v`.
    fn moved(&self, d: Vec2, v: f64) -> Chord {
        let by = d.perp() * (v - self.v);
        let mut member = self.member.clone();
        member.board.ring.iter_mut().for_each(|p| *p = *p + by);
        if let Some(tilt) = &mut member.board.tilt {
            tilt.iter_mut().for_each(|[a, b, c]| *c -= *a * by.x + *b * by.y);
        }
        Chord { member, v, ..self.clone() }
    }
}

/// What came of the rafters of a roof with trusses.
#[derive(Default)]
pub(super) struct Done {
    pub trusses: Vec<Truss>,
    pub note: Option<String>,
}

/// Makes trusses of the rafters that lie in `lay`, for the roof `of` with its `slopes` and the `holes` in them.
pub(super) fn lay(lay: &mut Lay, plan: &TrussPlan, (of, slopes): (Host, &[Slope]), holes: &[&[Vec2]]) -> Done {
    let d = plan.d;
    let n = d.perp();
    let Some(first) = slopes.iter().find(|s| s.grad.dot(d) > 0.0) else { return Done::default() };
    let high = first.rings.first().map_or(plan.span.1, |r| extent(r, d).1);
    let mono = plan.kind == TrussKind::Mono;
    let (mut up, mut down, mut rest) = (Vec::new(), Vec::new(), Vec::new());
    for m in std::mem::take(lay.out.all()) {
        match Chord::of(m, d) {
            Ok(c) if c.lines(d)[0].1 > 0.0 => up.push(c),
            Ok(c) => down.push(c),
            Err(m) => rest.push(m),
        }
    }
    *lay.out.all() = rest;
    // From the eave up to the ridge, or to the wall at the high side.
    let whole = |c: &Chord, rises: bool| {
        let (eave, end) = if rises { (plan.span.0 - c.u.0, c.u.1) } else { (c.u.1 - plan.span.1, 2.0 * high - c.u.0) };
        eave > -SHORT && end > if mono { plan.span.1 } else { high } - SHORT
    };
    let mut pairs: Vec<Vec<Chord>> = Vec::new();
    let mut alone: Vec<Chord> = Vec::new();
    for c in up {
        let partner = down.iter().position(|o| (o.v - c.v).abs() < PAIR && whole(o, false)).filter(|_| !mono && whole(&c, true));
        match partner {
            Some(k) => pairs.push(vec![c, down.remove(k)]),
            None if mono && whole(&c, true) => pairs.push(vec![c]),
            None => alone.push(c),
        }
    }
    alone.extend(down);
    let note = match alone.len() {
        0 => None,
        1 => Some("one of its rafters has none across the ridge".to_string()),
        k => Some(format!("{k} of its rafters have none across the ridge")),
    };
    lay.out.all().extend(alone.into_iter().map(|c| c.member));
    beside_holes(lay, &mut pairs, (d, slopes), holes);

    pairs.sort_by(|a, b| a[0].v.total_cmp(&b[0].v));
    let size = super::lines::named(lay.timber.standard, first.size.width, BAR);
    let mut trusses = Vec::with_capacity(pairs.len());
    for chords in pairs {
        if lay.out.len() + PIECES > MOST {
            lay.out.all().extend(chords.into_iter().map(|c| c.member));
            continue;
        }
        let v = chords.iter().map(|c| c.v).sum::<f64>() / chords.len() as f64;
        let key = MemberKey::new(of, MemberRole::Truss, Place::At(d * ((plan.span.0 + plan.span.1) / 2.0) + n * v), 0);
        let bearings = [plan.span.0, plan.span.1];
        let seats = || chords.iter().zip(bearings).map(|(c, u)| c.seat(d, u));
        let foot = plan.foot.unwrap_or_else(|| seats().fold(f64::NEG_INFINITY, f64::max));
        let under = chords.iter().map(|c| c.lines(d)[0]).collect();
        let (top, rise) = chords[0].lines(d)[1];
        trusses.push(Truss {
            key,
            kind: plan.kind,
            span: plan.span.1 - plan.span.0,
            pitch: 12.0 * rise,
            heel: top + rise * plan.span.0 - foot,
            peak: top + rise * if mono { plan.span.1 } else { high },
            foot,
        });
        for m in chords.into_iter().map(|c| c.member) {
            lay.out.add_to(key, MemberRole::TopChord, Place::At(crate::poly::centre(&m.board.ring)), m.size, m.board);
        }
        let shape = Shape { kind: plan.kind, span: plan.span, foot, under, size: size.clone() };
        for bar in shape.bars(d, v) {
            let role = match bar.piece {
                Piece::BottomChord => MemberRole::BottomChord,
                Piece::Web => MemberRole::Web,
                Piece::Heel => MemberRole::Heel,
            };
            let board = crate::boards::Board { material: lay.timber.material.clone(), ..bar.board };
            lay.out.add_to(key, role, Place::At(crate::poly::centre(&board.ring)), size.clone(), board);
        }
    }
    Done { trusses, note }
}

/// No truss goes through a skylight: those that would make room, and on each side of it stand two face to face, with the
/// headers of its short sides between the inner ones.
fn beside_holes(lay: &mut Lay, pairs: &mut Vec<Vec<Chord>>, (d, slopes): (Vec2, &[Slope]), holes: &[&[Vec2]]) {
    let n = d.perp();
    let Some(w) = slopes.first().map(|s| s.size.width) else { return };
    for (from, to) in stretches(holes, n, w) {
        let through = |p: &Vec<Chord>| p[0].v - w / 2.0 < to - 1e-6 && p[0].v + w / 2.0 > from + 1e-6;
        let Some(like) = pairs.iter().find(|p| through(p)).cloned() else { continue };
        let beside: Vec<f64> = (0..DOUBLE).flat_map(|k| [from - w * (k as f64 + 0.5), to + w * (k as f64 + 0.5)]).collect();
        pairs.retain(|p| !through(p) && !beside.iter().any(|v| (p[0].v - v).abs() < DOUBLE as f64 * w - 1e-6));
        pairs.extend(beside.iter().map(|v| like.iter().map(|c| c.moved(d, *v)).collect()));
        // Lookouts end at the first truss, and that stands beside the hole now.
        let crosses = |m: &Member| {
            m.key.role == MemberRole::Lookout
                && holes.iter().any(|h| crate::poly::ring_area(&super::cut::common(&crate::poly::ensure_ccw(h), &m.board.ring)) > 1e-6)
        };
        lay.out.all().retain(|m| !crosses(m));
        for hole in holes.iter().filter(|h| (extent(h, n).0 + extent(h, n).1) / 2.0 > from && (extent(h, n).0 + extent(h, n).1) / 2.0 < to) {
            let mid = crate::poly::centre(hole);
            let Some(s) = slopes.iter().find(|s| s.holds(mid)) else { continue };
            // Up the slope, and across it from the right side of a header to its left one.
            let up = s.along;
            let (low, top) = extent(hole, up);
            let across = {
                let ends = [n * from, n * to].map(|p| p.dot(up.perp()));
                (ends[0].min(ends[1]), ends[0].max(ends[1]))
            };
            for k in 0..DOUBLE {
                for at in [low - (k + 1) as f64 * w, top + k as f64 * w] {
                    // Seen along the header its left is down the slope.
                    let line = |v: f64| vec![Vec2::new(-at - w, v), Vec2::new(-at, v)];
                    lay.piece(MemberRole::Header, s, &Run { d: up.perp(), from: line(across.0), to: line(across.1) });
                }
            }
        }
    }
}
