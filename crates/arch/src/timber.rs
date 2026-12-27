//! The curves of timber arches, and the room between a beam's posts for an arch or braces.

use cadcraft_doc::ArchModel;
use cadcraft_doc::arch::{ArchShape, Beam, BeamArch};
use cadcraft_geom::Vec2;
use std::f64::consts::FRAC_PI_2;

/// Steps over one arch.
pub const ARCH_STEPS: usize = 48;
/// The least height left open under the springing of an arch, and between two braces (m).
const LEAST_OPEN: f64 = 0.1;

/// The underside of an arch of `shape` over `span`, `rise` high, from (`-span / 2`, 0) over the
/// crown to (`span / 2`, 0). `None` when the numbers make no arch; a round arch ignores `rise`.
pub fn arch_curve(shape: ArchShape, span: f64, rise: f64) -> Option<Vec<Vec2>> {
    let a = span / 2.0;
    let h = if shape == ArchShape::Round { a } else { rise };
    if !(a.is_finite() && h.is_finite() && a > 1e-6 && h > 1e-6 && h <= a + 1e-9) {
        return None;
    }
    // From the right springing to the crown, then mirrored.
    let half = ARCH_STEPS / 2;
    let t = |i: usize| i as f64 / half as f64;
    let right: Vec<Vec2> = match shape {
        ArchShape::Segment => {
            let radius = (a * a + h * h) / (2.0 * h);
            let sweep = (a / radius).clamp(-1.0, 1.0).asin();
            (0..=half).map(|i| (sweep * (1.0 - t(i))).sin_cos()).map(|(s, c)| Vec2::new(radius * s, radius * c - radius + h)).collect()
        }
        ArchShape::Round | ArchShape::Ellipse => (0..=half).map(|i| (FRAC_PI_2 * t(i)).sin_cos()).map(|(s, c)| Vec2::new(a * c, h * s)).collect(),
        ArchShape::Tudor => tudor(a, h, half)?,
    };
    let mut out: Vec<Vec2> = right.iter().rev().skip(1).rev().map(|p| Vec2::new(-p.x, p.y)).collect();
    out.push(Vec2::new(0.0, h));
    out.extend(right.iter().rev().skip(1));
    // The springing sits exactly on the line.
    if let Some(p) = out.first_mut() {
        *p = Vec2::new(-a, 0.0);
    }
    if let Some(p) = out.last_mut() {
        *p = Vec2::new(a, 0.0);
    }
    Some(out)
}

/// The right half of a four-centred arch: a tight arc at the haunch running into a wide one that
/// meets its mirror image in a point at the crown.
fn tudor(a: f64, h: f64, steps: usize) -> Option<Vec<Vec2>> {
    let small = 0.6 * h.min(a);
    let run = a - small;
    // For a haunch turning by `th`: what is left between the wide arc's two radii.
    let gap = |th: f64| run * th.cos() - h * th.sin() + small;
    let reach = |th: f64| (run * run + h * h - small * small) / (2.0 * gap(th)) * th.cos() - run;
    let bisect = |f: &dyn Fn(f64) -> bool, mut lo: f64, mut hi: f64| {
        for _ in 0..60 {
            let mid = (lo + hi) / 2.0;
            if f(mid) { lo = mid } else { hi = mid }
        }
        lo
    };
    // Between the turn that makes the crown round and the one that makes the sides straight.
    let straight = bisect(&|th| gap(th) > 1e-9, 0.0, FRAC_PI_2);
    let round = bisect(&|th| reach(th) < 0.0, 0.0, straight);
    let th = (round + straight) / 2.0;
    let wide = (run * run + h * h - small * small) / (2.0 * gap(th));
    if !(wide.is_finite() && wide > 0.0) {
        return None;
    }
    let (s, c) = th.sin_cos();
    let centre = Vec2::new(run - wide * c, -wide * s);
    let radius = wide + small;
    let crown = (h - centre.y).atan2(-centre.x);
    let haunch = steps / 3;
    let mut out: Vec<Vec2> =
        (0..=haunch).map(|i| (th * i as f64 / haunch as f64).sin_cos()).map(|(s, c)| Vec2::new(run + small * c, small * s)).collect();
    let rest = steps - haunch;
    out.extend((1..=rest).map(|i| centre + Vec2::new(1.0, 0.0).rotate(th + (crown - th) * i as f64 / rest as f64) * radius));
    out.iter().all(|p| p.is_finite()).then_some(out)
}

/// Where the inner faces of the posts under `beam`'s ends stand, along it from its start. An end
/// without a post stands at the end itself.
pub fn clear_span(model: &ArchModel, beam: &Beam) -> (f64, f64) {
    let (dir, len) = ((beam.end - beam.start).normalized(), beam.start.dist(beam.end));
    let face = |p: Vec2| {
        let posts = model.posts.iter().filter(|x| x.level == beam.level && x.covers(p));
        posts.map(|x| x.head_reach(dir)).fold(0.0, f64::max)
    };
    (face(beam.start), len - face(beam.end))
}

/// The rise `arch` has over a clear width of `span`.
pub fn arch_rise(arch: &BeamArch, span: f64) -> f64 {
    if arch.shape == ArchShape::Round { span / 2.0 } else { arch.rise }
}

/// What does not fit between the posts of `beam`, if anything.
pub fn check_parts(model: &ArchModel, beam: &Beam) -> Result<(), String> {
    let (u0, u1) = clear_span(model, beam);
    let (span, below) = (u1 - u0, model.beam_bottom(beam));
    if let Some(a) = &beam.parts.arch {
        let rise = arch_rise(a, span);
        if arch_curve(a.shape, span, rise).is_none() {
            return Err(format!("an arch over {:.3} m between the posts may rise at most {:.3} m", span.max(0.0), (span / 2.0).max(0.0)));
        }
        if below - a.depth - rise < LEAST_OPEN {
            return Err(format!("the arch needs {:.3} m under the beam, which is only {below:.3} m up", a.depth + rise + LEAST_OPEN));
        }
        if a.keystone > span / 2.0 {
            return Err("`keystoneWidth` must not pass half the arch's width".to_string());
        }
    }
    if let Some(b) = &beam.parts.brace {
        if 2.0 * b.reach + LEAST_OPEN > span {
            return Err(format!("two braces reaching {:.3} m do not fit in {:.3} m between the posts", b.reach, span.max(0.0)));
        }
        if below - b.drop < 0.0 {
            return Err(format!("`braceDrop` must not pass the beam's height, {below:.3} m"));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use cadcraft_doc::arch::{BeamParts, Brace, Post};

    #[test]
    fn every_arch_springs_at_its_ends_peaks_at_its_rise_and_never_dips() {
        for shape in ArchShape::ALL {
            for (span, rise) in [(3.0, 0.5), (1.0, 0.5), (6.0, 0.3), (2.0, 0.9)] {
                let c = arch_curve(shape, span, rise).expect("an arch");
                let top = if shape == ArchShape::Round { span / 2.0 } else { rise };
                assert_eq!(c.len(), ARCH_STEPS + 1, "{shape:?}");
                assert!(c[0].near(Vec2::new(-span / 2.0, 0.0), 1e-9) && c[ARCH_STEPS].near(Vec2::new(span / 2.0, 0.0), 1e-9));
                assert!(c[ARCH_STEPS / 2].near(Vec2::new(0.0, top), 1e-9), "{shape:?} {span} {rise}: {:?}", c[ARCH_STEPS / 2]);
                for w in c[..=ARCH_STEPS / 2].windows(2) {
                    assert!(w[1].x > w[0].x && w[1].y > w[0].y - 1e-12, "{shape:?} {span} {rise}: {w:?}");
                    // No kink away from the crown: a step is never far longer than the arch over the steps.
                    assert!(w[0].dist(w[1]) < 0.12 * (span + 2.0 * top), "{shape:?} {w:?}");
                }
            }
        }
        let x = |s| arch_curve(s, 3.0, 0.5).expect("an arch")[ARCH_STEPS / 4];
        assert!(x(ArchShape::Ellipse).y > x(ArchShape::Segment).y - 0.2);
        // The crown of a Tudor arch is a point, of a segment it is not.
        let turn = |s| {
            let c = arch_curve(s, 3.0, 0.8).expect("an arch");
            let m = ARCH_STEPS / 2;
            (c[m] - c[m - 1]).normalized().dot((c[m + 1] - c[m]).normalized())
        };
        assert!(turn(ArchShape::Tudor) < 0.995 && turn(ArchShape::Segment) > 0.995, "{}", turn(ArchShape::Tudor));
    }

    #[test]
    fn numbers_that_make_no_arch_make_none() {
        for (span, rise) in [(0.0, 0.1), (2.0, 1.5), (2.0, 0.0), (f64::NAN, 0.2), (2.0, f64::INFINITY), (-1.0, 0.2)] {
            assert!(arch_curve(ArchShape::Segment, span, rise).is_none(), "{span} {rise}");
        }
    }

    #[test]
    fn an_arch_and_braces_are_measured_between_the_posts() {
        let mut m = ArchModel::default();
        for x in [0.0, 3.0] {
            m.push_post(Post { at: Vec2::new(x, 0.0), size: 0.2, height: 2.4, ..Default::default() });
        }
        let arch = BeamArch { rise: 0.6, ..Default::default() };
        let beam = |parts| Beam { end: Vec2::new(3.0, 0.0), parts, ..Default::default() };
        let b = beam(BeamParts { arch: Some(arch.clone()), ..Default::default() });
        let (u0, u1) = clear_span(&m, &b);
        assert!((u0 - 0.1).abs() < 1e-9 && (u1 - 2.9).abs() < 1e-9);
        assert!(check_parts(&m, &b).is_ok());
        for a in [
            BeamArch { rise: 1.41, ..arch.clone() },
            BeamArch { keystone: 1.5, ..arch.clone() },
            BeamArch { shape: ArchShape::Round, depth: 1.0, ..arch },
        ] {
            assert!(check_parts(&m, &beam(BeamParts { arch: Some(a.clone()), ..Default::default() })).is_err(), "{a:?}");
        }
        let brace = |reach, drop| beam(BeamParts { brace: Some(Brace { reach, drop, ..Default::default() }), ..Default::default() });
        assert!(check_parts(&m, &brace(0.6, 0.6)).is_ok());
        assert!(check_parts(&m, &brace(1.36, 0.6)).is_err() && check_parts(&m, &brace(0.6, 2.5)).is_err());
    }
}
