//! A stair's meshes: for each flight its treads, risers, stringers or skirt boards, and the
//! landings.
//!
//! Every part is its own closed mesh (never two overlapping solids in one mesh) built in the frame
//! of its [`Flight`]: `u` along travel from the centre of the flight's bottom nosing line, `t`
//! across to the left, `v` up from the floor or landing the flight starts from.

use cadcraft_arch::stair_geom::{
    CENTRE_STRINGER_WIDTH, Flight, NOSING, RISER_THICKNESS, SKIRT_ABOVE, SKIRT_BELOW, SKIRT_THICKNESS, STRINGER_ABOVE, STRINGER_THICKNESS,
    TREAD_THICKNESS,
};
use cadcraft_arch::stair_layout::{Landing, StairParts};
use cadcraft_doc::arch::{Stair, Stringers};
use cadcraft_geom::Vec2;

use crate::mesh::Mesh;
use crate::solid::{self, Frame};
use crate::stairs;

/// A side board: material, `t` range, and its band about the nosing line (`below` under it,
/// `above` over it; `above` may be negative).
struct Side {
    material: &'static str,
    t0: f64,
    t1: f64,
    below: f64,
    above: f64,
}

/// Every mesh of `stair` standing on a level at `base`. `against` says for each flight which sides
/// ([left, right]) stand against a wall. Order: per flight its treads, risers, stringers / skirts
/// and the landing it climbs to. Nothing for a stair that cannot be built.
pub(crate) fn stair_meshes(stair: &Stair, base: f64, against: &[[bool; 2]]) -> Vec<Mesh> {
    let mut out = Vec::new();
    if stair.turn_radius != 0.0 {
        if let Some((twin, arc)) = stairs::curved(stair) {
            out.extend(stair_meshes(&twin, base, &[]).into_iter().map(|m| crate::bend::bend(&arc, None, m)));
        }
        return out;
    }
    let Some(parts) = StairParts::new(stair, base) else { return out };
    for (i, f) in parts.flights.iter().enumerate() {
        let sides = against.get(i).copied().unwrap_or_default();
        let foot = (i > 0).then(|| parts.landings.get(i - 1)).flatten();
        let landing = parts.landings.get(i);
        flight_meshes(stair, f, sides, foot, landing, &mut out);
        if let Some(landing) = landing {
            landing_meshes(stair, f, landing, sides, &mut out);
        }
    }
    if !parts.turns()
        && let Some(mut landing) = stairs::landing_mesh(stair, base)
    {
        landing.material = "stair-landing".to_string();
        keep(landing, &mut out);
    }
    // The upper parts belong to the from-level like the rest.
    out.iter_mut().for_each(|m| m.level_elevation = base);
    out
}

/// Add `m` unless it is empty.
fn keep(m: Mesh, out: &mut Vec<Mesh>) {
    if !m.indices.is_empty() {
        out.push(m);
    }
}

/// The `t` range of the treads of a flight: its width less the boards at its sides.
fn tread_span(stair: &Stair, width: f64, against: [bool; 2]) -> (f64, f64) {
    let h = width / 2.0;
    let skirt = |on: bool| if on { SKIRT_THICKNESS } else { 0.0 };
    let (left, right) = match stair.stringers {
        Stringers::Two => (STRINGER_THICKNESS, STRINGER_THICKNESS),
        Stringers::Centre => (0.0, 0.0),
        Stringers::None => (skirt(against[0]), skirt(against[1])),
    };
    (-h + right, h - left)
}

/// The landing `f` climbs to: its slab, the board on its front that is the flight's last riser, and
/// the nosing over the flight's last tread.
fn landing_meshes(stair: &Stair, f: &Flight, l: &Landing, against: [bool; 2], out: &mut Vec<Mesh>) {
    let Some(frame) = Frame::new(f.line.origin, f.line.dir, l.top) else { return };
    let mut made = |material: &str, ring: &[Vec2], t: (f64, f64)| {
        let mut m = Mesh::new(material, stair.id);
        m.level_elevation = l.top;
        solid::push_profile(&mut m, ring, t.0, t.1, &frame);
        keep(m, out);
    };
    let (u0, u1) = l.u;
    let boxed = |u0: f64, u1: f64, v0: f64, v1: f64| [Vec2::new(u0, v0), Vec2::new(u1, v0), Vec2::new(u1, v1), Vec2::new(u0, v1)];
    // The board stands in a rebate, so its face is where the riser's belongs.
    let board = !stair.open_risers && l.thickness > TREAD_THICKNESS + 1e-6 && u1 - u0 > 2.0 * RISER_THICKNESS;
    if board {
        let u = u0 + RISER_THICKNESS;
        made("stair-riser", &boxed(u0, u, -l.thickness, -TREAD_THICKNESS), l.t);
        let slab = [
            Vec2::new(u, -l.thickness),
            Vec2::new(u1, -l.thickness),
            Vec2::new(u1, 0.0),
            Vec2::new(u0, 0.0),
            Vec2::new(u0, -TREAD_THICKNESS),
            Vec2::new(u, -TREAD_THICKNESS),
        ];
        made("stair-landing", &slab, l.t);
    } else {
        made("stair-landing", &boxed(u0, u1, -l.thickness, 0.0), l.t);
    }
    made("stair-landing", &boxed(u0 - NOSING, u0, -TREAD_THICKNESS, 0.0), tread_span(stair, f.width, against));
}

/// The treads, risers and side boards of one flight. `foot` is the landing it starts from, `head`
/// the one it climbs to (whose front is its last riser).
fn flight_meshes(stair: &Stair, f: &Flight, against: [bool; 2], foot: Option<&Landing>, head: Option<&Landing>, out: &mut Vec<Mesh>) {
    let base = f.line.base;
    let Some(frame) = Frame::new(f.line.origin, f.line.dir, base) else { return };
    let (rh, td) = (f.line.riser, f.line.tread);
    let h = f.width / 2.0;
    let (t0, t1) = tread_span(stair, f.width, against);

    // A plan box over u in [ua, ub], the treads' t range, v in [va, vb] (v from the from-level).
    let board = |mesh: &mut Mesh, ua: f64, ub: f64, va: f64, vb: f64| {
        if t1 - t0 <= 1e-9 || ub - ua <= 1e-9 {
            return;
        }
        let centre = f.at((ua + ub) / 2.0, (t0 + t1) / 2.0);
        solid::push_box(mesh, centre, f.line.dir, ub - ua, t1 - t0, base + va, base + vb);
    };

    for k in 1..=f.line.treads {
        let mut m = Mesh::new("stair-tread", stair.id);
        m.level_elevation = base;
        let top = k as f64 * rh;
        board(&mut m, f.nosing_u(k), k as f64 * td, top - TREAD_THICKNESS, top);
        keep(m, out);
    }
    if !stair.open_risers {
        let last = f.line.treads + usize::from(head.is_none());
        for k in 1..=stair.risers.min(last) {
            let mut m = Mesh::new("stair-riser", stair.id);
            m.level_elevation = base;
            let u = (k - 1) as f64 * td;
            let top = if k <= f.line.treads { k as f64 * rh - TREAD_THICKNESS } else { f.line.rise };
            board(&mut m, u, u + RISER_THICKNESS, (k - 1) as f64 * rh, top);
            keep(m, out);
        }
    }

    let under = f.underside;
    let mut sides: Vec<Side> = Vec::new();
    match stair.stringers {
        Stringers::Two => {
            sides.push(Side { material: "stair-stringer", t0: h - STRINGER_THICKNESS, t1: h, below: under, above: STRINGER_ABOVE });
            sides.push(Side { material: "stair-stringer", t0: -h, t1: -h + STRINGER_THICKNESS, below: under, above: STRINGER_ABOVE });
        }
        Stringers::Centre => sides.push(Side {
            material: "stair-stringer",
            t0: -CENTRE_STRINGER_WIDTH / 2.0,
            t1: CENTRE_STRINGER_WIDTH / 2.0,
            below: under,
            above: -rh - TREAD_THICKNESS,
        }),
        Stringers::None => {
            if against[0] {
                sides.push(Side { material: "stair-skirt", t0: h - SKIRT_THICKNESS, t1: h, below: SKIRT_BELOW, above: SKIRT_ABOVE });
            }
            if against[1] {
                sides.push(Side { material: "stair-skirt", t0: -h, t1: -h + SKIRT_THICKNESS, below: SKIRT_BELOW, above: SKIRT_ABOVE });
            }
        }
    }
    // From a floor the boards start under the first nosing; from a landing they hang on its side.
    let (ua, low) = foot.map_or((-NOSING, 0.0), |l| (0.0, -l.thickness));
    let ub = f.line.run;
    for side in sides {
        // The band nosing_v - below <= v <= nosing_v + above, cut to u in [ua, ub], v in [low, rise].
        let boxed = [Vec2::new(ua, low), Vec2::new(ub, low), Vec2::new(ub, f.line.rise), Vec2::new(ua, f.line.rise)];
        let lo = |u: f64| Vec2::new(u, f.nosing_v(u) - side.below);
        let hi = |u: f64| Vec2::new(u, f.nosing_v(u) + side.above);
        let cut = solid::clip_left(&boxed, lo(ua), lo(ub));
        let cut = if cut.is_empty() { cut } else { solid::clip_left(&cut, hi(ub), hi(ua)) };
        let mut m = Mesh::new(side.material, stair.id);
        m.level_elevation = base;
        solid::push_profile(&mut m, &cut, side.t0, side.t1, &frame);
        keep(m, out);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cadcraft_doc::arch::{StairShape, StairTurn};

    /// The phase-5 stair: start (2, 1), +x, width 1.0, level 0 to 1 at 2.7.
    fn phase5_stair() -> Stair {
        Stair {
            start: Vec2::new(2.0, 1.0),
            width: 1.0,
            rise: 2.7,
            risers: 16,
            riser_height: 0.16875,
            treads: 15,
            tread_depth: 0.254,
            run: 3.81,
            landing_depth: 1.0,
            ..Default::default()
        }
    }

    fn of<'a>(ms: &'a [Mesh], material: &str) -> Vec<&'a Mesh> {
        ms.iter().filter(|m| m.material == material).collect()
    }

    /// Bounds as [minx, miny, minz, maxx, maxy, maxz].
    fn bb(m: &Mesh) -> [f64; 6] {
        let b = m.bounds();
        [b.min[0], b.min[1], b.min[2], b.max[0], b.max[1], b.max[2]]
    }

    fn near(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-4
    }

    /// Is `p` strictly inside some mesh of `ms` (axis-aligned bounds of boxes; fine for boxes).
    fn inside(ms: &[Mesh], material: &str, p: [f64; 3]) -> bool {
        of(ms, material).iter().any(|m| {
            let b = bb(m);
            (0..3).all(|i| p[i] > b[i] && p[i] < b[i + 3])
        })
    }

    /// The stub once equalled the legacy solid; now only the landing still does.
    #[test]
    fn stub_matches_the_legacy_solid() {
        let s = phase5_stair();
        let got = stair_meshes(&s, 0.0, &[[false, false]]);
        assert!(!got.is_empty());
        let want = stairs::landing_mesh(&s, 0.0).expect("landing");
        let last = got.last().expect("last");
        assert_eq!(last.positions, want.positions);
        assert_eq!(last.indices, want.indices);
        assert_eq!(last.material, "stair-landing");
    }

    #[test]
    fn phase5_stair_parts() {
        let ms = stair_meshes(&phase5_stair(), 0.0, &[[false, false]]);
        assert_eq!(of(&ms, "stair-tread").len(), 15);
        assert_eq!(of(&ms, "stair-riser").len(), 16);
        assert_eq!(of(&ms, "stair-stringer").len(), 2);
        assert_eq!(of(&ms, "stair-landing").len(), 1);
        // Order: treads, risers, stringers, landing.
        assert_eq!(ms.first().map(|m| m.material.as_str()), Some("stair-tread"));
        assert_eq!(ms.last().map(|m| m.material.as_str()), Some("stair-landing"));
        assert_eq!(ms.len(), 15 + 16 + 2 + 1);
    }

    #[test]
    fn tread_and_nosing_probes() {
        let ms = stair_meshes(&phase5_stair(), 0.0, &[[false, false]]);
        let t1 = bb(of(&ms, "stair-tread")[0]);
        assert!(near(t1[0], 1.975) && near(t1[3], 2.254), "{t1:?}");
        assert!(near(t1[2], 0.14375) && near(t1[5], 0.16875), "{t1:?}");
        assert!(inside(&ms, "stair-tread", [2.1, 1.0, 0.16]));
        assert!(inside(&ms, "stair-tread", [1.99, 1.0, 0.16]));
    }

    #[test]
    fn riser_probe() {
        let ms = stair_meshes(&phase5_stair(), 0.0, &[[false, false]]);
        let r1 = bb(of(&ms, "stair-riser")[0]);
        assert!(near(r1[0], 2.0) && near(r1[3], 2.019) && near(r1[2], 0.0) && near(r1[5], 0.14375), "{r1:?}");
        assert!(inside(&ms, "stair-riser", [2.01, 1.0, 0.07]));
    }

    #[test]
    fn open_risers_build_none() {
        let s = Stair { open_risers: true, ..phase5_stair() };
        let ms = stair_meshes(&s, 0.0, &[[false, false]]);
        assert!(of(&ms, "stair-riser").is_empty());
        assert_eq!(of(&ms, "stair-tread").len(), 15);
    }

    #[test]
    fn stringer_band() {
        let ms = stair_meshes(&phase5_stair(), 0.0, &[[false, false]]);
        let st = of(&ms, "stair-stringer");
        assert!(st.iter().all(|m| m.is_manifold()));
        let right = st.iter().find(|m| bb(m)[1] < 0.9).map(|m| bb(m)).unwrap_or([0.0; 6]);
        assert!(near(right[1], 0.5) && near(right[4], 0.538), "{right:?}");
        // Over the whole flight the band stays within [0, rise] (the probes live in p17_stairs.rs).
        assert!(near(right[2], 0.0) && near(right[5], 2.7), "{right:?}");
    }

    #[test]
    fn treads_stop_at_the_stringers() {
        let ms = stair_meshes(&phase5_stair(), 0.0, &[[false, false]]);
        let t = bb(of(&ms, "stair-tread")[0]);
        assert!(near(t[1], 0.538) && near(t[4], 1.462), "{t:?}");
        let r = bb(of(&ms, "stair-riser")[0]);
        assert!(near(r[1], 0.538) && near(r[4], 1.462), "{r:?}");
    }

    #[test]
    fn centre_stringer() {
        let s = Stair { stringers: Stringers::Centre, ..phase5_stair() };
        let ms = stair_meshes(&s, 0.0, &[[false, false]]);
        let st = of(&ms, "stair-stringer");
        assert_eq!(st.len(), 1);
        let b = bb(st[0]);
        assert!(near(b[1], 0.981) && near(b[4], 1.019), "{b:?}");
        let t = bb(of(&ms, "stair-tread")[0]);
        assert!(near(t[1], 0.5) && near(t[4], 1.5), "{t:?}");
        assert!(st[0].is_manifold());
    }

    #[test]
    fn no_stringers_with_a_wall_side_gets_a_skirt() {
        let s = Stair { stringers: Stringers::None, start: Vec2::new(2.0, 0.6), ..phase5_stair() };
        let ms = stair_meshes(&s, 0.0, &[[false, true]]);
        let sk = of(&ms, "stair-skirt");
        assert_eq!(sk.len(), 1);
        let b = bb(sk[0]);
        assert!(near(b[1], 0.1) && near(b[4], 0.119), "{b:?}");
        assert!(inside(&ms, "stair-skirt", [2.6, 0.11, 0.5]));
        assert!(of(&ms, "stair-stringer").is_empty());
        let t = bb(of(&ms, "stair-tread")[0]);
        assert!(near(t[1], 0.119) && near(t[4], 1.1), "{t:?}");
    }

    #[test]
    fn no_stringers_in_the_open_gets_nothing() {
        let s = Stair { stringers: Stringers::None, ..phase5_stair() };
        let ms = stair_meshes(&s, 0.0, &[[false, false]]);
        assert!(of(&ms, "stair-skirt").is_empty() && of(&ms, "stair-stringer").is_empty());
        let t = bb(of(&ms, "stair-tread")[0]);
        assert!(near(t[1], 0.5) && near(t[4], 1.5), "{t:?}");
    }

    #[test]
    fn under_a_flight_is_air() {
        let ms = stair_meshes(&phase5_stair(), 0.0, &[[false, false]]);
        for m in &ms {
            assert!(m.is_manifold(), "{}", m.material);
        }
        // Under tread 3 at the centre line there is no solid.
        let any = ms.iter().any(|m| {
            let b = bb(m);
            let p = [2.6, 1.0, 0.3];
            (0..3).all(|i| p[i] > b[i] && p[i] < b[i + 3])
        });
        assert!(!any);
    }

    #[test]
    fn the_flight_is_centred() {
        let ms = stair_meshes(&phase5_stair(), 0.0, &[[false, false]]);
        let (mut lo, mut hi) = (f64::MAX, f64::MIN);
        for m in ms.iter().filter(|m| m.material != "stair-landing") {
            let b = bb(m);
            lo = lo.min(b[1]);
            hi = hi.max(b[4]);
        }
        assert!(near(lo, 0.5) && near(hi, 1.5), "{lo} {hi}");
    }

    #[test]
    fn direction_90_rotates_everything() {
        let s = Stair { direction: std::f64::consts::FRAC_PI_2, start: Vec2::new(4.0, 0.0), ..phase5_stair() };
        let ms = stair_meshes(&s, 0.0, &[[false, false]]);
        let t = bb(of(&ms, "stair-tread")[0]);
        // Left of +y travel is -x: the flight spans x 3.5..4.5 less the stringers, y -0.025..0.254.
        assert!(near(t[0], 3.538) && near(t[3], 4.462), "{t:?}");
        assert!(near(t[1], -0.025) && near(t[4], 0.254), "{t:?}");
    }

    #[test]
    fn top_riser_reaches_the_rise() {
        let ms = stair_meshes(&phase5_stair(), 0.0, &[[false, false]]);
        let rs = of(&ms, "stair-riser");
        let top = bb(rs[15]);
        assert!(near(top[5], 2.7), "{top:?}");
        assert!(near(top[0], 15.0 * 0.254 + 2.0), "{top:?}");
    }

    fn turned(shape: StairShape, turn: StairTurn) -> Stair {
        Stair { turn, ..phase5_stair() }.with_shape(shape)
    }

    /// Lowest and highest z of every mesh of `material`.
    fn heights(ms: &[Mesh], material: &str) -> (f64, f64) {
        of(ms, material).iter().map(|m| bb(m)).fold((f64::MAX, f64::MIN), |a, b| (a.0.min(b[2]), a.1.max(b[5])))
    }

    #[test]
    fn a_turned_stair_climbs_by_its_landing_to_the_upper_floor() {
        for shape in [StairShape::L, StairShape::U] {
            for turn in [StairTurn::Left, StairTurn::Right] {
                for stringers in [Stringers::Two, Stringers::Centre, Stringers::None] {
                    for open_risers in [false, true] {
                        let s = Stair { stringers, open_risers, ..turned(shape, turn) };
                        let ms = stair_meshes(&s, 0.5, &[[true, true], [true, true]]);
                        assert!(ms.iter().all(Mesh::is_manifold));
                        assert_eq!(of(&ms, "stair-tread").len(), 14, "7 in each flight");
                        assert_eq!(of(&ms, "stair-riser").len(), if open_risers { 0 } else { 16 });
                        let (_, top) = heights(&ms, "stair-landing");
                        assert!(near(top, 0.5 + 8.0 * 0.16875), "the landing is the eighth level: {top}");
                        if !open_risers {
                            assert!(near(heights(&ms, "stair-riser").1, 0.5 + 2.7), "the last riser reaches the floor above");
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn the_second_flight_leaves_the_landing_where_it_turns() {
        // The first flight runs x 2 to 3.778 at y 0.5 to 1.5; the landing goes on to 4.778.
        let ms = stair_meshes(&turned(StairShape::L, StairTurn::Left), 0.0, &[]);
        let slab = bb(of(&ms, "stair-landing")[0]);
        assert!(near(slab[0], 3.778) && near(slab[3], 4.778) && near(slab[1], 0.5) && near(slab[4], 1.5), "{slab:?}");
        assert!(near(slab[5], 1.35) && slab[2] < 1.35 - 0.25, "the slab has a depth: {slab:?}");
        let t = bb(of(&ms, "stair-tread")[7]);
        assert!(near(t[1], 1.475) && near(t[4], 1.754) && near(t[5], 1.35 + 0.16875), "{t:?}");
        assert!(near(t[0], 3.816) && near(t[3], 4.74), "{t:?}");
        let ms = stair_meshes(&turned(StairShape::U, StairTurn::Right), 0.0, &[]);
        let slab = bb(of(&ms, "stair-landing")[0]);
        assert!(near(slab[1], -0.6) && near(slab[4], 1.5), "the landing spans both flights: {slab:?}");
        let last = bb(of(&ms, "stair-tread")[13]);
        assert!(near(last[0], 2.0) && near(last[1], -0.562) && near(last[4], 0.362) && near(last[5], 2.7 - 0.16875), "{last:?}");
    }

    #[test]
    fn the_upper_stringers_hang_on_the_landings_side() {
        let ms = stair_meshes(&turned(StairShape::L, StairTurn::Right), 0.0, &[]);
        let st = of(&ms, "stair-stringer");
        assert_eq!(st.len(), 4);
        let up = bb(st[2]);
        assert!(near(up[4], 0.5) && near(up[1], 0.5 - 7.0 * 0.254), "it starts at the landing's side: {up:?}");
        assert!(up[2] < 1.35 && up[2] > 1.05 && near(up[5], 2.7), "from beside the slab to the floor above: {up:?}");
    }

    #[test]
    fn huge_and_nan_stairs_build_nothing_or_capped() {
        let nan = Stair { width: f64::NAN, ..phase5_stair() };
        assert!(stair_meshes(&nan, 0.0, &[[false, false]]).is_empty());
        assert!(stair_meshes(&phase5_stair(), f64::NAN, &[[false, false]]).is_empty());
        let huge = Stair { treads: usize::MAX, risers: usize::MAX, run: 1.0e9, rise: 1.0e9, ..phase5_stair() };
        let ms = stair_meshes(&huge, 0.0, &[[true, true]]);
        assert!(ms.len() <= 1024 * 2 + 8, "{}", ms.len());
        let zero = Stair { riser_height: 0.0, ..phase5_stair() };
        assert!(stair_meshes(&zero, 0.0, &[[false, false]]).is_empty());
    }

    #[test]
    fn every_part_is_a_closed_mesh() {
        for stringers in [Stringers::Two, Stringers::Centre, Stringers::None] {
            for open_risers in [false, true] {
                let s = Stair { stringers, open_risers, ..phase5_stair() };
                for m in stair_meshes(&s, 1.5, &[[true, true]]) {
                    assert!(m.is_manifold(), "{} {stringers:?}", m.material);
                    assert!(near(m.level_elevation, 1.5));
                }
            }
        }
    }

    /// A one-tread stair (two risers) builds exactly one tread and two risers.
    #[test]
    fn minimal_stair_one_tread() {
        let s = Stair { treads: 1, risers: 2, riser_height: 0.15, tread_depth: 0.3, run: 0.3, rise: 0.3, ..phase5_stair() };
        let ms = stair_meshes(&s, 0.0, &[[false, false]]);
        assert_eq!(of(&ms, "stair-tread").len(), 1);
        assert_eq!(of(&ms, "stair-riser").len(), 2);
        // Tread 1: u in [nosing_u(1)= -0.025, 0.3], z in [0.15 - 0.025, 0.15].
        let t = bb(of(&ms, "stair-tread")[0]);
        assert!(near(t[0], 1.975) && near(t[3], 2.3), "{t:?}");
        assert!(near(t[2], 0.125) && near(t[5], 0.15), "{t:?}");
        // Top riser reaches the full rise.
        let rs = of(&ms, "stair-riser");
        assert!(near(bb(rs[1])[5], 0.3));
    }

    /// A narrow stair (0.1 m) leaves a sliver for treads between two stringers.
    #[test]
    fn narrow_stair_stringers_dont_overlap() {
        let s = Stair { width: 0.1, ..phase5_stair() };
        let ms = stair_meshes(&s, 0.0, &[[false, false]]);
        // sL = sR = 0.038, so t0 = -0.05 + 0.038 = -0.012, t1 = 0.05 - 0.038 = 0.012.
        // The flight is centred on start.y = 1.0.
        let t = bb(of(&ms, "stair-tread")[0]);
        assert!(near(t[1], 1.0 - 0.012) && near(t[4], 1.0 + 0.012), "{t:?}");
        assert_eq!(of(&ms, "stair-stringer").len(), 2);
        for m in of(&ms, "stair-stringer") {
            assert!(m.is_manifold());
        }
    }

    /// A stair travelling -x (direction 180°) places treads behind `start`.
    #[test]
    fn stair_direction_180() {
        let s = Stair { direction: std::f64::consts::PI, start: Vec2::new(4.0, 1.0), ..phase5_stair() };
        let ms = stair_meshes(&s, 0.0, &[[false, false]]);
        let t = bb(of(&ms, "stair-tread")[0]);
        // Tread 1 spans u [-0.025, 0.254] along -x: x in [3.746, 4.025], y in [0.538, 1.462].
        assert!(near(t[0], 3.746) && near(t[3], 4.025), "{t:?}");
        assert!(near(t[1], 0.538) && near(t[4], 1.462), "{t:?}");
    }

    /// Riser meshes are capped at treads + 1 even when `risers` is larger.
    #[test]
    fn riser_count_capped_at_treads_plus_one() {
        let s = Stair { risers: 20, treads: 15, ..phase5_stair() };
        let ms = stair_meshes(&s, 0.0, &[[false, false]]);
        assert_eq!(of(&ms, "stair-riser").len(), 16);
    }
}
