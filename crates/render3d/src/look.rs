//! Turning a render look into the lighting a frame is drawn with (phase 19).

use cadcraft_doc::arch::photo::{Materials, PhotoSettings};
use cadcraft_doc::arch::{Film, Look};

use crate::lens::LensOptions;
use crate::light::{Light, Sun};
use crate::lights::DEFAULT_EXPOSURE;
use crate::lit_frame::Lighting;
use crate::pathtrace::PathOptions;

/// The lighting for `look` with an optional explicit toward-sun direction (drawing space).
/// No sun when the look has it off or the direction points at or below the horizon; the default
/// light when there is no direction; the shadow map is built only for an explicit direction.
pub fn lighting_for(look: &Look, sun_dir: Option<[f64; 3]>, budget: usize) -> Lighting {
    let sun = if !look.sun.on {
        None
    } else {
        match sun_dir {
            None => Some(Light::DEFAULT),
            // Every component must be finite, not only the height, and every component must stay
            // finite through the f32 cast: a NaN, infinite or merely f64-sized x or y would reach
            // the frame's directional light as an f32 infinity.
            Some(d) if d.iter().all(|v| v.is_finite()) && d.iter().all(|v| (*v as f32).is_finite()) && d[2] > 0.0 => {
                Some(Light::from_sun(&Sun { dir: [d[0] as f32, d[1] as f32, d[2] as f32], ..Sun::default() }, Light::DEFAULT.ambient))
            }
            Some(_) => None,
        }
    };
    Lighting {
        sun_shadow: sun.is_some() && sun_dir.is_some() && look.sun.shadows,
        sun,
        budget,
        exposure: DEFAULT_EXPOSURE,
        look: look.clone(),
        sun_dir,
        lens: LensOptions::from_look(&look.lens),
        film: look.film.clone(),
        sun_disc_deg: sun_disc_deg(look),
        ..Default::default()
    }
}

/// The sun's angular diameter in degrees as a non-negative finite f32: a hostile one is a point
/// sun, so no NaN reaches the frame's disc cosine or the reply's `sunDisc`.
fn sun_disc_deg(look: &Look) -> f32 {
    let d = look.sun.disc as f32;
    if d.is_finite() && d > 0.0 { d } else { 0.0 }
}

/// Apply a still's photo settings to the path options and the lighting. The CLI hook and the pane
/// both call this, so they cannot disagree.
pub fn apply_photo(opts: &mut PathOptions, lighting: &mut Lighting, p: &PhotoSettings) {
    opts.edges = p.edges;
    opts.materials_full = p.materials == Materials::Full;
    opts.variation = p.variation;
    opts.clamp = p.clamp.map(|c| c as f32);
    opts.adaptive = p.adaptive;
    opts.noise_target = p.noise_target.map(|v| v as f32);
    opts.time_budget = p.time_budget.map(|v| v as f32);
    opts.roughness_guide = p.roughness_guide;
    opts.denoise_mode = p.denoise;
    opts.denoise_model = p.denoise_model;
    opts.bounces = p.bounces;
    opts.spp = p.spp;
    if !p.lens {
        lighting.lens = LensOptions::default();
    }
    if let Some(f) = &p.film {
        lighting.film = f.clone();
    }
    if let Some(d) = p.sun_disc {
        lighting.sun_disc_deg = d as f32;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lighting_for_default_matches_old_hook() {
        let l = lighting_for(&Look::default(), None, 8);
        assert_eq!(l.sun, Some(Light::DEFAULT));
        assert!(!l.sun_shadow);
        assert_eq!(l.budget, 8);
        assert_eq!(l.exposure, DEFAULT_EXPOSURE);
        // An explicit direction: the old SunChoice::Dir meaning, shadows on.
        let d = [0.0, 0.0, 1.0];
        let l = lighting_for(&Look::default(), Some(d), 8);
        let old = Light::from_sun(&Sun { dir: [0.0, 0.0, 1.0], ..Sun::default() }, Light::DEFAULT.ambient);
        assert_eq!(l.sun, Some(old));
        assert!(l.sun_shadow);
        // Night: sun off, or a direction below the horizon.
        let mut off = Look::default();
        off.sun.on = false;
        assert_eq!(lighting_for(&off, Some(d), 8).sun, None);
        assert_eq!(lighting_for(&Look::default(), Some([0.0, 0.0, -1.0]), 8).sun, None);
    }

    #[test]
    fn lighting_for_carries_lens_film_and_disc() {
        let n = lighting_for(&Look::default(), None, 8);
        assert!(n.lens.is_neutral() && n.film.is_neutral() && n.sun_disc_deg == 0.0);
        let mut look = Look::default();
        look.lens.shift = 0.2;
        look.film = Film::photoreal();
        look.sun.disc = 0.53;
        let l = lighting_for(&look, None, 8);
        assert_eq!(l.lens.shift, 0.2);
        assert_eq!(l.film, Film::photoreal());
        assert!((l.sun_disc_deg - 0.53).abs() < 1e-6);
    }

    #[test]
    fn apply_photo_maps_every_setting() {
        use cadcraft_doc::arch::photo::{DenoiseMode, DenoiseModel, EdgeMode};
        let mut look = Look::default();
        look.lens.shift = 0.3;
        let mut lighting = lighting_for(&look, None, 8);
        let mut opts = PathOptions::default();
        let p = PhotoSettings {
            lens: false,
            edges: EdgeMode::Radius(0.01),
            materials: Materials::Full,
            variation: true,
            bounces: 12,
            sun_disc: Some(0.53),
            clamp: Some(32.0),
            film: Some(Film::photoreal()),
            adaptive: true,
            noise_target: Some(0.02),
            time_budget: Some(60.0),
            roughness_guide: true,
            denoise: DenoiseMode::Learned,
            denoise_model: DenoiseModel::Small,
            spp: 512,
            ..PhotoSettings::default()
        };
        apply_photo(&mut opts, &mut lighting, &p);
        assert_eq!(opts.edges, EdgeMode::Radius(0.01));
        assert!(opts.materials_full && opts.variation && opts.adaptive && opts.roughness_guide);
        assert_eq!((opts.clamp, opts.noise_target, opts.time_budget), (Some(32.0), Some(0.02), Some(60.0)));
        assert_eq!((opts.denoise_mode, opts.denoise_model), (DenoiseMode::Learned, DenoiseModel::Small));
        assert_eq!((opts.bounces, opts.spp), (12, 512));
        assert!(lighting.lens.is_neutral());
        assert_eq!(lighting.film, Film::photoreal());
        assert!((lighting.sun_disc_deg - 0.53).abs() < 1e-6);
        // Defaults leave the lens, film and disc of the look alone.
        let mut lighting = lighting_for(&look, None, 8);
        apply_photo(&mut PathOptions::default(), &mut lighting, &PhotoSettings::default());
        assert_eq!(lighting.lens.shift, 0.3);
        assert!(lighting.film.is_neutral() && lighting.sun_disc_deg == 0.0);
    }

    #[test]
    fn lighting_for_honours_shadows_and_on() {
        let d = [0.0, 0.0, 1.0];
        let mut look = Look::default();
        look.sun.shadows = false;
        let l = lighting_for(&look, Some(d), 8);
        assert!(l.sun.is_some() && !l.sun_shadow, "sun on, shadows off");
        look.sun.shadows = true;
        assert!(lighting_for(&look, Some(d), 8).sun_shadow);
        look.sun.on = false;
        let l = lighting_for(&look, Some(d), 8);
        assert!(l.sun.is_none() && !l.sun_shadow, "sun off");
    }

    /// `lighting_for` carries the sky and the moon settings of the look into the frame, and the
    /// moon lights only where the rules say: the sky on, no sun up.
    #[test]
    fn lighting_for_keeps_the_sky_and_moon_settings_of_the_look() {
        let mut look = Look::default();
        look.sky.on = true;
        look.sky.moon.lux = 0.5;
        let l = lighting_for(&look, None, 4);
        assert!(l.look.sky.on, "the sky travels with the look");
        assert!((f64::from(l.look.sky.moon.lux) - 0.5).abs() < 1e-9);
        // `lighting_for` never resolves the moon: only `with_moon` sets it.
        assert!(l.moon.is_none(), "no moon until a direction is resolved");
        // With the sun off the resolved moon lights at the look's own lux.
        let mut night_look = look.clone();
        night_look.sun.on = false;
        let night = lighting_for(&night_look, None, 4).with_moon(Some([0.0, 0.0, 1.0]));
        assert_eq!(night.moon.map(|(_, lux)| lux), Some(0.5), "the look's moon lux");
        // With the sun up the moon never lights, whatever direction is resolved for it.
        let day = l.with_moon(Some([0.0, 0.0, 1.0]));
        assert!(day.sun.is_some(), "the default light stands in without a direction");
        assert!(day.moon.is_none(), "the sun up outranks the moon");
        let sun_up = lighting_for(&look, Some([0.0, 0.0, 1.0]), 4);
        assert!(sun_up.moon.is_none(), "a sun above the horizon outranks the moon");
    }

    /// A sun never casts a shadow map without a direction to cast it from, and a direction at or
    /// below the horizon is no sun at all whatever `shadows` says.
    #[test]
    fn lighting_for_never_casts_a_shadow_without_a_direction() {
        let mut look = cadcraft_doc::arch::Look::default();
        look.sun.shadows = true;
        let l = lighting_for(&look, None, 8);
        assert!(l.sun.is_some(), "the default light stands in without a direction");
        assert!(!l.sun_shadow, "no direction, no shadow map");
        let down = lighting_for(&look, Some([0.0, 0.0, -1.0]), 8);
        assert!(down.sun.is_none() && !down.sun_shadow, "below the horizon: no sun and no shadow");
        let up = lighting_for(&look, Some([0.0, 0.0, 1.0]), 8);
        assert!(up.sun.is_some() && up.sun_shadow, "above the horizon with cast shadows on");
    }

    /// A NaN sun direction is treated as night (no sun).
    #[test]
    fn lighting_for_nan_sun_direction_is_night() {
        let d = [f64::NAN, f64::NAN, f64::NAN];
        let l = lighting_for(&Look::default(), Some(d), 8);
        assert!(l.sun.is_none(), "NaN sun direction must be night");
    }

    /// The sun's disc diameter is a look value that can carry a hostile number, and it reaches
    /// both the frame and the render reply: a non-finite or non-positive one is a point sun and a
    /// finite one travels unchanged.
    #[test]
    fn lighting_for_carries_a_finite_sun_disc_only() {
        let mut look = Look::default();
        look.sun.disc = 0.53;
        let l = lighting_for(&look, None, 4);
        assert!((l.sun_disc_deg - 0.53).abs() < 1e-6, "{}", l.sun_disc_deg);
        for hostile in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY, -1.0, -0.0, 0.0] {
            look.sun.disc = hostile;
            let d = lighting_for(&look, None, 4).sun_disc_deg;
            assert!(d.is_finite() && d >= 0.0, "{hostile} gives {d}");
            assert_eq!(d, 0.0, "{hostile} is not a disc");
        }
    }

    /// Every direction that does not point above the horizon is no sun, whatever the axes hold:
    /// a zero length, a signed zero height, a subnormal one and a direction with a NaN component.
    #[test]
    fn lighting_for_takes_no_sun_from_a_degenerate_direction() {
        let hostile = [
            [0.0, 0.0, 0.0],
            [-0.0, -0.0, -0.0],
            [0.0, 0.0, -0.0],
            [1.0, f64::NAN, 1.0],
            [f64::NAN, 0.0, 1.0],
            [1.0, 1.0, f64::NAN],
            [f64::INFINITY, 0.0, 1.0],
            [1.0e-320, 0.0, 0.0],
        ];
        for dir in hostile {
            let l = lighting_for(&Look::default(), Some(dir), 4);
            assert!(l.sun.is_none(), "{dir:?} must be night");
            assert!(!l.sun_shadow, "{dir:?} casts no shadow map");
        }
        // A direction exactly on the horizon is not above it.
        let horizon = lighting_for(&Look::default(), Some([1.0, 0.0, 0.0]), 4);
        assert!(horizon.sun.is_none(), "a sun on the horizon is no sun");
    }

    /// Only the height decides whether a direction is a sun, so a non-finite horizontal component
    /// is the hole: it is refused too, and a finite direction above the horizon still lights.
    #[test]
    fn lighting_for_rejects_a_direction_with_a_non_finite_horizontal_component() {
        for dir in [
            [1.0, f64::NAN, 1.0],
            [f64::NAN, 1.0, 1.0],
            [1.0, 1.0, f64::NAN],
            [f64::INFINITY, 0.0, 1.0],
            [0.0, f64::NEG_INFINITY, 1.0],
            [f64::MAX, f64::MAX, 1.0],
        ] {
            let l = lighting_for(&Look::default(), Some(dir), 4);
            assert!(l.sun.is_none(), "{dir:?} must be night");
            assert!(!l.sun_shadow, "{dir:?} casts no shadow map");
        }
        let up = lighting_for(&Look::default(), Some([0.5, -0.5, std::f64::consts::FRAC_1_SQRT_2]), 4);
        assert!(up.sun.is_some() && up.sun_shadow, "a finite direction above the horizon is a sun");
    }

    /// A look whose sky is off still carries its own sun switch, and `look`/`sun_dir` travel with
    /// the lighting so the frame and the pane read the same answer.
    #[test]
    fn lighting_for_copies_the_look_and_direction_it_was_made_for() {
        let mut look = Look::default();
        look.sun.on = false;
        let dir = [0.25, -0.5, 0.75];
        let l = lighting_for(&look, Some(dir), 3);
        assert!(l.look == look, "the look travels with the lighting");
        assert_eq!(l.sun_dir, Some(dir));
        assert_eq!(l.budget, 3);
        // With no direction the default light stands in and no direction is recorded.
        let n = lighting_for(&Look::default(), None, 8);
        assert!(n.sun.is_some() && n.sun_dir.is_none());
        assert_eq!(n.look, Look::default(), "the default look is the default lighting's");
    }
}
