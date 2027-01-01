//! How high the walls under a roof end: the rafters lie on their plates with a notch, and the plates of all walls under
//! one eave are at one height where their notches allow it.

use std::collections::BTreeMap;

use cadcraft_doc::arch::{ArchId, ArchModel};
use cadcraft_geom::Vec2;

use super::cut::inside;
use super::slope::Slope;
use crate::frame::WallAt;
use crate::frame::storeys::Cap;

/// The least and the greatest length of a notch (m), and the share of a rafter it may go into.
const LEAST_SEAT: f64 = 0.038;
const MOST_SEAT: f64 = 0.089;
const SHARE: f64 = 0.25;
/// Ceiling joists stand on plates up to this far over the ceiling (m).
pub(in crate::frame) const ON_PLATES: f64 = 0.089;
/// A slope that rises less than this along a wall lies level on it.
const ALONG: f64 = 4e-3;
/// Eaves nearer than this in height are one (m).
const ONE_EAVE: f64 = 5e-3;
/// The least stretch of a wall under a slope that gets a height of its own (m).
const STRETCH: f64 = 0.3;

/// What is left of a wall beside such a stretch does not get plates of its own below this (m).
const REST: f64 = 0.5;

/// The slopes of one roof with the level it is on.
pub(in crate::frame) type Slopes = (u32, Vec<Slope>);

/// A stretch of a wall with the foot of a slope lying level across it.
struct Head {
    wall: ArchId,
    u: (f64, f64),
    /// The heights its top can have: a rafter lies on it by the least and by the greatest notch.
    lo: f64,
    hi: f64,
    /// The roof and the height of its underside at the lower face of the wall.
    eave: (usize, f64),
}

/// The heights the framed outside walls end at under the foot of a slope: for a roof with trusses at its one of `feet`,
/// where their bottom chords lie. `ceilings` gives the flat ceilings beside a
/// stretch of a wall.
pub(in crate::frame) fn caps(
    model: &ArchModel,
    walls: &[WallAt],
    roofs: &[Slopes],
    feet: &[Option<f64>],
    ceilings: impl Fn(&WallAt, Vec2) -> Option<f64>,
) -> BTreeMap<ArchId, Vec<Cap>> {
    let mut heads: Vec<Head> = Vec::new();
    let mut under: Vec<(usize, f64, f64)> = Vec::new();
    for w in walls.iter().filter(|w| w.wall.exterior && w.stud.is_some()) {
        let [strip] = w.strips.as_slice() else { continue };
        for (r, (level, slopes)) in roofs.iter().enumerate() {
            if !crate::wall_top::wall_reaches_level(w.wall, *level) {
                continue;
            }
            for s in slopes {
                for h in heads_under(s, r, w, strip.timber()) {
                    let mid = w.wall.start + (w.wall.end - w.wall.start).normalized() * ((h.u.0 + h.u.1) / 2.0);
                    under.extend(ceilings(w, mid).map(|c| (r, h.eave.1, c)));
                    heads.push(h);
                }
            }
        }
    }
    let level = |id: ArchId| model.wall(id).map_or(0, |w| w.base_level);
    let asked = |h: &Head| {
        let same = |o: (usize, f64)| o.0 == h.eave.0 && (o.1 - h.eave.1).abs() < ONE_EAVE;
        let alike = || heads.iter().filter(|o| same(o.eave));
        let (lo, hi) = (alike().map(|o| o.lo).fold(f64::NEG_INFINITY, f64::max), alike().map(|o| o.hi).fold(f64::INFINITY, f64::min));
        let ceiling = under.iter().filter(|(r, z, c)| same((*r, *z)) && *c <= hi).map(|(.., c)| *c).fold(f64::NEG_INFINITY, f64::max);
        // Low enough for the ceiling joists to stand on it, where that can be.
        let one = if hi > ceiling + ON_PLATES && lo <= ceiling + ON_PLATES { lo.max(ceiling + ON_PLATES) } else { hi };
        (one.clamp(h.lo, h.hi), ceiling)
    };
    let tops: Vec<(f64, f64)> = heads.iter().map(asked).collect();
    let mut out: BTreeMap<ArchId, Vec<Cap>> = BTreeMap::new();
    for (h, (top, ceiling)) in heads.iter().zip(&tops) {
        if let Some(z) = feet.get(h.eave.0).copied().flatten() {
            out.entry(h.wall).or_default().push(Cap::new(h.u, z, level(h.wall)));
            continue;
        }
        // The plates under slopes of unlike pitch lie at one height where the notches of all allow it.
        let others = heads.iter().zip(&tops).filter(|(o, _)| o.eave.0 == h.eave.0).map(|(_, t)| t.0);
        let one = others.filter(|z| *z >= h.lo && *z >= *ceiling).fold(*top, f64::min);
        out.entry(h.wall).or_default().push(Cap::new(h.u, one, level(h.wall)));
    }
    // Under two roofs a wall ends at the lower one.
    out.values_mut().for_each(Cap::part);
    out
}

/// The stretches of the wall `w` that the slope `s` of the roof `r` lies level across; `timber` is the middle of its studs
/// and half their depth.
fn heads_under(s: &Slope, r: usize, w: &WallAt, (a, b, half): (Vec2, Vec2, f64)) -> Vec<Head> {
    let d = (b - a).normalized();
    let n = d.perp();
    if s.grad.dot(d).abs() > ALONG || d == Vec2::ZERO {
        return Vec::new();
    }
    let edges: Vec<(Vec2, Vec2)> = s.rings.iter().flat_map(|r| super::cut::sides(r)).collect();
    let (from, len) = (a.dot(d), a.dist(b));
    let rise = s.grad.dot(n);
    // Towards the low side.
    let down = if rise > 0.0 { -n } else { n };
    let sine = s.grad.len() / s.grad.len().hypot(1.0);
    let seat = if sine > 1e-6 { (SHARE * s.size.depth / sine).min(MOST_SEAT) } else { MOST_SEAT };
    let seat = seat.max(LEAST_SEAT).min(2.0 * half);
    let line = w.wall.start.mid(w.wall.end);
    let stretch = |(u0, u1): (f64, f64)| {
        // A little left over at a corner of the walls goes with it.
        let u = (if u0 - from < REST { 0.0 } else { u0 - from }, if u1 - from > len - REST { len } else { u1 - from });
        (u.1 - u.0 > STRETCH.min(len / 2.0)).then(|| {
            let mid = a + d * ((u.0 + u.1) / 2.0);
            let low = s.under(mid + down * half);
            let face = line + down * (w.wall.thickness / 2.0);
            let eave = s.under(mid + down * (face - mid).dot(down));
            Head { wall: w.wall.id, u, lo: low + rise.abs() * LEAST_SEAT.min(seat), hi: low + rise.abs() * seat, eave: (r, eave) }
        })
    };
    inside(&edges, d, a.dot(n)).into_iter().filter_map(stretch).collect()
}
