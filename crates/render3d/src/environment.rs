//! Environment light in the path tracer (p19-env-path): an `Environment` map the path tracer
//! importance-samples with MIS, used as light and/or as the picture background.
//!
//! Linear nits, row 0 is the zenith. `u = 0.5 + atan2(d.y, d.x)/(2 pi)`,
//! `v = 0.5 - asin(d.z)/pi` (the backdrop.wgsl convention). `rotation_deg` rotates the map
//! counter-clockwise about `+Z`; a positive `horizon_deg` raises the map's horizon.
//! `visible` means the environment also paints the picture background (a Sky/HDRI backdrop)
//! as well as lighting; otherwise it is light only.

use cadcraft_doc::arch::{ArchModel, Backdrop, ImageFile, Look, sky_detail_key};
use std::sync::Arc;

/// An equirect environment map the path tracer importance-samples.
#[derive(Clone, Debug, Default)]
pub struct Environment {
    /// Width in texels.
    pub width: u32,
    /// Height in texels.
    pub height: u32,
    /// Linear nits, row 0 is the zenith.
    pub rgb: Vec<[f32; 3]>,
    /// Scale applied to every texel.
    pub intensity: f32,
    /// Counter-clockwise rotation about +Z, degrees.
    pub rotation_deg: f32,
    /// Degrees the map's horizon is raised (negative lowers it).
    pub horizon_deg: f32,
    /// Also the picture background (a sky/HDRI backdrop), not only light.
    pub visible: bool,
    /// The environment is daylight (exposure treats it like a sun).
    pub daylight: bool,
    /// How a finer source differs from the map ([`cadcraft_doc::arch::detail_ratio`]): what the sky
    /// itself shows, not the light it gives.
    pub detail: Option<ImageFile>,
    /// Fingerprint of the map (set by the producer; see `compute_key`).
    pub key: u64,
}

impl Environment {
    /// Every texel filled with `rgb` at full intensity, visible (so it doubles as background).
    pub fn uniform(rgb: [f32; 3], w: u32, h: u32) -> Self {
        let mut e = Self {
            width: w,
            height: h,
            rgb: vec![rgb; (w as usize).saturating_mul(h as usize).min(1 << 24)],
            intensity: 1.0,
            visible: true,
            ..Default::default()
        };
        e.key = e.compute_key();
        e
    }

    /// Legal size, correct pixel count, finite non-negative radiance everywhere.
    pub fn is_valid(&self) -> bool {
        let ok = |v: &f32| v.is_finite() && *v >= 0.0;
        self.header_ok() && self.rgb.iter().all(|c| c.iter().all(ok))
    }

    /// The same sky in 64 x 32 texels, made in no time: what stands for it until its pictures are there.
    pub(crate) fn coarse(&self) -> Self {
        const SIZE: [u32; 2] = [64, 32];
        let texel = |x: u32, y: u32| {
            // Four texels of the map from each of this one's quarters.
            let at = |i: u32, n: u32, of: u32, half: u32| ((2 * i + half) * of / (2 * n)).min(of - 1) as usize;
            let part = |k: u32| self.rgb.get(at(y, SIZE[1], self.height, k / 2) * self.width as usize + at(x, SIZE[0], self.width, k % 2));
            let sum = (0..4).filter_map(part).fold([0.0; 3], |a, c| [a[0] + c[0], a[1] + c[1], a[2] + c[2]]);
            sum.map(|v| v / 4.0)
        };
        let rgb = (0..SIZE[0] * SIZE[1]).map(|i| texel(i % SIZE[0], i / SIZE[0])).collect();
        Environment { width: SIZE[0], height: SIZE[1], rgb, detail: None, key: self.key.rotate_left(1) ^ 0x5bd1_e995, ..self.clone_plain() }
    }

    /// All but the texels.
    fn clone_plain(&self) -> Self {
        let Environment { width, height, intensity, rotation_deg, horizon_deg, visible, daylight, key, .. } = *self;
        Environment { width, height, intensity, rotation_deg, horizon_deg, visible, daylight, key, ..Default::default() }
    }

    /// The O(1) part of [`is_valid`](Self::is_valid): legal size, pixel count matching it, and
    /// finite parameters. It never looks at the texels.
    pub fn header_ok(&self) -> bool {
        let valid_w = (1..=4096).contains(&self.width);
        let valid_h = (1..=2048).contains(&self.height);
        let len_ok = self.rgb.len() == self.width as usize * self.height as usize;
        valid_w
            && valid_h
            && len_ok
            && self.intensity.is_finite()
            && self.intensity >= 0.0
            && self.rotation_deg.is_finite()
            && self.horizon_deg.is_finite()
    }

    /// Radiance in direction `d` (undo the rotation, shift the elevation by `-horizon_deg`,
    /// bilinear with `u` wrapping and `v` clamping, scale by `intensity`). Zero when the map is
    /// invalid or `d` is not finite.
    pub fn radiance(&self, d: [f32; 3]) -> [f32; 3] {
        if !self.is_valid() {
            return [0.0; 3];
        }
        self.radiance_unchecked(d)
    }

    /// [`radiance`](Self::radiance) for a caller that has checked `is_valid()` once: it never
    /// scans the texels (only the O(1) header), so a bake loop over every texel stays linear.
    pub fn radiance_unchecked(&self, d: [f32; 3]) -> [f32; 3] {
        if !self.header_ok() || !d.iter().all(|v| v.is_finite()) {
            return [0.0; 3];
        }
        let len = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
        if !(len.is_finite() && len > 0.0) {
            return [0.0; 3];
        }
        let d = [d[0] / len, d[1] / len, d[2] / len];
        let pi = std::f32::consts::PI;
        let az = d[1].atan2(d[0]) - self.rotation_deg.to_radians();
        let el = (d[2].clamp(-1.0, 1.0).asin() - self.horizon_deg.to_radians()).clamp(-pi / 2.0, pi / 2.0);
        let (w, h) = (self.width as usize, self.height as usize);
        // Texel centres sit at +0.5.
        let fu = (0.5 + az / (2.0 * pi)) * w as f32 - 0.5;
        let fv = ((0.5 - el / pi) * h as f32 - 0.5).clamp(0.0, (h - 1) as f32);
        let u0f = fu.floor();
        let tu = fu - u0f;
        let u0 = (u0f as i64).rem_euclid(w as i64) as usize;
        let u1 = (u0 + 1) % w;
        let v0 = (fv.floor() as usize).min(h - 1);
        let v1 = (v0 + 1).min(h - 1);
        let tv = fv - v0 as f32;
        let at = |row: usize, col: usize| self.rgb.get(row * w + col).copied().unwrap_or([0.0; 3]);
        let lerp = |a: [f32; 3], b: [f32; 3], t: f32| [a[0] + t * (b[0] - a[0]), a[1] + t * (b[1] - a[1]), a[2] + t * (b[2] - a[2])];
        let col = lerp(lerp(at(v0, u0), at(v0, u1), tu), lerp(at(v1, u0), at(v1, u1), tu), tv);
        let out = [col[0] * self.intensity, col[1] * self.intensity, col[2] * self.intensity];
        if out.iter().all(|v| v.is_finite()) { out } else { [0.0; 3] }
    }

    /// A stable fingerprint of the map content and its parameters, so `PartialEq` is cheap
    /// and the pane can compare `Lighting` every frame. Recompute it after any field mutation.
    pub fn compute_key(&self) -> u64 {
        let mut h: u64 = 0x811c9dc5;
        let mut push = |x: u64| h = (h ^ x).wrapping_mul(0x01000193);
        push(self.width as u64);
        push(self.height as u64);
        push(self.intensity.to_bits() as u64);
        push(self.rotation_deg.to_bits() as u64);
        push(self.horizon_deg.to_bits() as u64);
        push(u64::from(self.visible));
        push(u64::from(self.daylight));
        if let Some(d) = &self.detail {
            push(d.stamp());
        }
        for c in &self.rgb {
            for v in c {
                push(v.to_bits() as u64);
            }
        }
        h
    }

    /// Refreshes the cached fingerprint after mutating the environment map or its transform.
    /// Call this whenever you change `rgb`, `intensity`, `rotation_deg`, `horizon_deg`, or the
    /// visibility/daylight flags.
    pub fn rekey(&mut self) -> u64 {
        self.key = self.compute_key();
        self.key
    }
}

/// The luminance of the sun's disc (cd/m²): nothing in a sky is brighter, whatever a damaged pixel says.
const SUN_DISC: f32 = 2.0e9;

/// An environment built from the effective HDRI backdrop (the look's if it is one, else the
/// model's if it is one): its stored image, intensity, rotation and horizon; visible and
/// daylight, its texels in nits ([`cadcraft_arch::hdr::reading`]). `None` when neither backdrop is an HDRI or its
/// image is missing or invalid (the sky rules then apply).
pub fn hdri_environment(model: &ArchModel, look: &Look) -> Option<Environment> {
    // Prefer the look's HDRI backdrop; if the look has no backdrop or it is not an HDRI,
    // fall back to the model's HDRI backdrop.
    let backdrop = look
        .backdrop
        .as_ref()
        .filter(|b| matches!(b, Backdrop::Hdri { .. }))
        .or_else(|| model.backdrop.as_ref().filter(|b| matches!(b, Backdrop::Hdri { .. })));
    let Some(Backdrop::Hdri { image, intensity, rotation, horizon }) = backdrop else {
        return None;
    };
    let img = model.hdr_images.get(image).filter(|i| i.is_valid())?;
    let nits = cadcraft_arch::hdr::reading(image, img).nits as f32;
    let rgb: Vec<[f32; 3]> = img.to_rgb().iter().map(|c| [c[0] as f32, c[1] as f32, c[2] as f32].map(|v| (v * nits).min(SUN_DISC))).collect();
    let mut e = Environment {
        width: img.width,
        height: img.height,
        rgb,
        intensity: *intensity as f32,
        rotation_deg: *rotation as f32,
        horizon_deg: *horizon as f32,
        visible: true,
        daylight: true,
        detail: model.image_files.get(&sky_detail_key(image)).filter(|f| f.is_valid()).cloned(),
        key: 0,
    };
    e.key = e.compute_key();
    if !look.sky.picture_sun {
        crate::picture_sun::take_out(&mut e);
    }
    Some(e)
}

/// Bakes done since the process started (for tests that check the cache).
thread_local! {
    static SKY_BAKES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}
/// Baked skies kept for the process, oldest first: (sun bits, turbidity bits, stars, visible, map).
type SkyCacheEntry = ([u64; 3], u64, bool, bool, Arc<Environment>);
static SKY_CACHE: std::sync::Mutex<Vec<SkyCacheEntry>> = std::sync::Mutex::new(Vec::new());
const SKY_CACHE_LEN: usize = 24;

/// How many sky maps this thread has baked (not served from the cache).
pub fn sky_bake_count() -> usize {
    SKY_BAKES.with(|c| c.get())
}

/// [p19-sky] The sky environment for the given sun. The 512 x 256 bake is cached per
/// (sun direction, turbidity, stars, visible) for the process: a render that changed none of
/// them reuses the map instead of re-evaluating 131 072 texels.
pub fn sky_environment(model: &ArchModel, look: &Look, sun_dir: Option<[f64; 3]>) -> Option<Arc<Environment>> {
    if !look.sky.on {
        return None;
    }
    let visible = matches!(look.backdrop.as_ref(), Some(Backdrop::Sky)) || matches!(model.backdrop.as_ref(), Some(Backdrop::Sky));
    if !visible {
        return None;
    }
    let sun = sun_dir.unwrap_or_else(|| crate::light::Light::DEFAULT.dir.map(f64::from));
    let key = ([sun[0].to_bits(), sun[1].to_bits(), sun[2].to_bits()], look.sky.turbidity.to_bits(), look.sky.stars, visible);
    let mut cache = SKY_CACHE.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some(hit) = cache.iter().find(|e| (e.0, e.1, e.2, e.3) == key) {
        return Some(Arc::clone(&hit.4));
    }
    let env = bake_sky(sun, look.sky.turbidity, look.sky.stars, visible);
    if cache.len() >= SKY_CACHE_LEN {
        cache.remove(0);
    }
    let env = Arc::new(env);
    cache.push((key.0, key.1, key.2, key.3, Arc::clone(&env)));
    Some(env)
}

/// Evaluate the sky for every texel (the uncached bake).
pub fn bake_sky(sun: [f64; 3], turbidity: f64, stars: bool, visible: bool) -> Environment {
    SKY_BAKES.with(|c| c.set(c.get() + 1));
    let sky = cadcraft_arch3d::sky::SkyModel::new(sun, turbidity);
    let sun_elev = sun[2].clamp(-1.0, 1.0).asin().to_degrees();
    let (width, height) = (512u32, 256u32);
    let mut env =
        Environment { width, height, rgb: Vec::with_capacity(512 * 256), intensity: 1.0, visible, daylight: sun_elev > -6.0, ..Default::default() };
    let (w, h) = (width as f64, height as f64);
    let cols: Vec<(f64, f64)> = (0..width).map(|x| ((((x as f64 + 0.5) / w) - 0.5) * std::f64::consts::TAU).sin_cos()).collect();
    for y in 0..height {
        let el = (0.5 - (y as f64 + 0.5) / h) * std::f64::consts::PI;
        let (se, r) = el.sin_cos();
        for &(sa, ca) in &cols {
            let dir = [r * ca, r * sa, se];
            let mut rgb = sky.radiance(dir);
            if stars {
                let star = cadcraft_arch3d::sky::star_radiance(dir, sun);
                if star.is_finite() {
                    rgb = rgb.map(|c| c + star as f64);
                }
            }
            if !rgb.iter().all(|c| c.is_finite()) {
                rgb = [0.0; 3];
            }
            env.rgb.push([rgb[0] as f32, rgb[1] as f32, rgb[2] as f32]);
        }
    }
    env.key = env.compute_key();
    env
}

/// The sky is darker than this (cd/m²) once the sun has set.
const DUSK_LUMINANCE: f64 = 200.0;

/// The one environment for the drawing and look: an HDRI (if the look names one),
/// else the sky (if the look asks for it), else nothing.
pub fn environment_for(model: &ArchModel, look: &Look, sun_dir: Option<[f64; 3]>) -> Option<Arc<Environment>> {
    if let Some(e) = hdri_environment(model, look) {
        return e.is_valid().then(|| Arc::new(e));
    }
    // An HDRI backdrop whose image is gone shows the sky in its place, not a black void.
    let named = look.backdrop.as_ref().filter(|b| matches!(b, Backdrop::Hdri { .. })).or(model.backdrop.as_ref());
    if let Some(Backdrop::Hdri { image, .. }) = named
        && !model.hdr_images.get(image).is_some_and(|i| i.is_valid())
    {
        let stand_in = Look { backdrop: Some(Backdrop::Sky), ..look.clone() };
        // A sky that is to be this dark is one after sunset: the sun is at the horizon.
        let dusk = model.sky_luminance.get(image).is_some_and(|l| *l < DUSK_LUMINANCE);
        let sun_dir = sun_dir.or_else(|| dusk.then_some([-0.6, -0.799, 0.03]));
        return sky_environment(model, &stand_in, sun_dir).filter(|e| e.is_valid());
    }
    sky_environment(model, look, sun_dir).filter(|e| e.is_valid())
}

// Compare the map's parameters and fingerprint, never its pixels.
impl std::cmp::PartialEq for Environment {
    fn eq(&self, other: &Self) -> bool {
        self.width == other.width
            && self.height == other.height
            && self.intensity == other.intensity
            && self.rotation_deg == other.rotation_deg
            && self.horizon_deg == other.horizon_deg
            && self.visible == other.visible
            && self.daylight == other.daylight
            && self.key == other.key
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    static TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    fn reset_sky_cache_for_test() {
        let mut cache = SKY_CACHE.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        cache.clear();
        SKY_BAKES.with(|c| c.set(0));
    }

    #[test]
    fn hdri_environment_intensity_rotation_horizon() {
        use cadcraft_doc::arch::ImageRgbe;
        // Not an exhaustive literal: other segments may add fields to `ImageRgbe`.
        let image = |width: u32, height: u32, rgbe: Vec<u8>| {
            let mut img = ImageRgbe { width, ..Default::default() };
            img.height = height;
            img.rgbe = rgbe;
            img
        };
        // Red for u < 0.5, blue otherwise; 8 x 4 texels; mantissa 128 with e = 129 is 1.0.
        let mut rgbe = Vec::new();
        for _ in 0..4 {
            for x in 0..8 {
                rgbe.extend_from_slice(if x < 4 { &[128, 0, 0, 129] } else { &[0, 0, 128, 129] });
            }
        }
        let mut model = ArchModel::default();
        model.hdr_images.insert("sky".into(), image(8, 4, rgbe));
        let look = Look::default();
        assert!(hdri_environment(&model, &look).is_none(), "no backdrop, no environment");
        model.backdrop = Some(Backdrop::Hdri { image: "sky".into(), intensity: 2.0, rotation: 180.0, horizon: 10.0 });
        let e = hdri_environment(&model, &look).expect("environment");
        assert!(e.visible && e.daylight && e.is_valid());
        assert_eq!((e.intensity, e.rotation_deg, e.horizon_deg), (2.0, 180.0, 10.0));
        // Looking along -Y is u = 0.25 (red) unrotated; turned 180 degrees it reads blue.
        let mut flat = e.clone();
        flat.rotation_deg = 0.0;
        flat.horizon_deg = 0.0;
        let r = flat.radiance([0.0, -1.0, 0.0]);
        assert!((r[0] - 2.0).abs() < 1e-3 && r[2] < 1e-3, "{r:?}");
        let b = e.radiance([0.0, -1.0, 0.0]);
        assert!(b[2] > 1.9 && b[0] < 0.1, "{b:?}");
        // A missing image falls back to the sky rules.
        model.hdr_images.clear();
        assert!(hdri_environment(&model, &look).is_none());
        // The look's backdrop wins over the model's.
        model.hdr_images.insert("other".into(), image(1, 1, vec![128, 128, 128, 129]));
        let l = Look { backdrop: Some(Backdrop::Hdri { image: "other".into(), intensity: 1.0, rotation: 0.0, horizon: 0.0 }), ..Default::default() };
        assert_eq!(hdri_environment(&model, &l).map(|e| e.width), Some(1));
    }

    #[test]
    fn radiance_applies_rotation_and_horizon() {
        // 9 x 4 map: one bright texel (column 4, row 1): azimuth 0 (+x), elevation 22.5 degrees.
        let mut e = Environment::uniform([0.0; 3], 9, 4);
        e.rgb[9 + 4] = [10.0, 10.0, 10.0];
        let el = 22.5f32.to_radians();
        let dir = |az_deg: f32, el: f32| {
            let a = az_deg.to_radians();
            [el.cos() * a.cos(), el.cos() * a.sin(), el.sin()]
        };
        let at = |e: &Environment, az: f32, el: f32| e.radiance(dir(az, el))[0];
        assert!((at(&e, 0.0, el) - 10.0).abs() < 1e-3);
        assert!(at(&e, 90.0, el) < 1e-3);
        // Rotating counter-clockwise by 90 degrees moves the bright texel to +y.
        e.rotation_deg = 90.0;
        assert!((at(&e, 90.0, el) - 10.0).abs() < 1e-3);
        assert!(at(&e, 0.0, el) < 1e-3);
        // Raising the horizon by 30 degrees lifts it to elevation 52.5.
        e.rotation_deg = 0.0;
        e.horizon_deg = 30.0;
        assert!((at(&e, 0.0, el + 30f32.to_radians()) - 10.0).abs() < 1e-3);
        assert!(at(&e, 0.0, el - 40f32.to_radians()) < 1e-3);
        // Intensity scales, invalid or non-finite input gives zero.
        e.horizon_deg = 0.0;
        e.intensity = 2.0;
        assert!((at(&e, 0.0, el) - 20.0).abs() < 1e-2);
        assert_eq!(e.radiance([f32::NAN, 0.0, 1.0]), [0.0; 3]);
        assert_eq!(Environment::default().radiance([0.0, 0.0, 1.0]), [0.0; 3]);
    }

    #[test]
    fn sky_visible_only_with_sky_backdrop() {
        let _guard = TEST_LOCK.lock().unwrap();
        reset_sky_cache_for_test();

        let mut look = Look::default();
        look.sky.on = true;
        let model = ArchModel::default();
        assert!(sky_environment(&model, &look, None).is_none());
        look.backdrop = Some(cadcraft_doc::arch::Backdrop::Sky);
        let env = sky_environment(&model, &look, None).unwrap();
        assert!(env.visible);
        let mut no_sky_look = look.clone();
        no_sky_look.backdrop = Some(cadcraft_doc::arch::Backdrop::Hdri { image: "sky".into(), intensity: 1.0, rotation: 0.0, horizon: 0.0 });
        assert!(sky_environment(&model, &no_sky_look, None).is_none());
    }

    fn sky_look(turbidity: f64, stars: bool) -> Look {
        let mut look = Look::default();
        look.sky.on = true;
        look.sky.turbidity = turbidity;
        look.sky.stars = stars;
        look.backdrop = Some(Backdrop::Sky);
        look
    }

    #[test]
    fn sky_environment_is_cached_per_sun_and_look() {
        let _guard = TEST_LOCK.lock().unwrap();
        reset_sky_cache_for_test();

        let model = ArchModel::default();
        let sun = Some([0.3, 0.2, 0.9]);
        let look = sky_look(4.25, false);
        let before = sky_bake_count();
        let a = sky_environment(&model, &look, sun).unwrap();
        assert_eq!(sky_bake_count(), before + 1);
        let b = sky_environment(&model, &look, sun).unwrap();
        assert_eq!(sky_bake_count(), before + 1, "same sun and look must not re-bake");
        assert_eq!(a.key, b.key);
        // A different sun, turbidity or stars flag is a different map.
        sky_environment(&model, &look, Some([0.3, 0.2, -0.5])).unwrap();
        assert_eq!(sky_bake_count(), before + 2);
        sky_environment(&model, &sky_look(4.5, false), sun).unwrap();
        assert_eq!(sky_bake_count(), before + 3);
        sky_environment(&model, &sky_look(4.25, true), sun).unwrap();
        assert_eq!(sky_bake_count(), before + 4);
        // Alternating between two suns stays cached.
        sky_environment(&model, &look, sun).unwrap();
        sky_environment(&model, &look, Some([0.3, 0.2, -0.5])).unwrap();
        assert_eq!(sky_bake_count(), before + 4);
    }

    #[test]
    fn cached_sky_equals_a_fresh_bake() {
        let _guard = TEST_LOCK.lock().unwrap();
        reset_sky_cache_for_test();

        let model = ArchModel::default();
        let sun = [0.1, -0.6, 0.2];
        let look = sky_look(5.5, true);
        let first = sky_environment(&model, &look, Some(sun)).unwrap();
        let cached = sky_environment(&model, &look, Some(sun)).unwrap();
        let fresh = bake_sky(sun, 5.5, true, true);
        assert_eq!(cached.rgb, fresh.rgb);
        assert_eq!(first.rgb, fresh.rgb);
        assert_eq!(cached.key, fresh.key);
        assert_eq!(cached.daylight, fresh.daylight);
        assert!(cached.is_valid());
    }

    #[test]
    fn sky_bake_stays_under_its_time_budget() {
        let _guard = TEST_LOCK.lock().unwrap();
        reset_sky_cache_for_test();

        let start = std::time::Instant::now();
        let env = bake_sky([0.2, 0.3, 0.5], 3.0, true, true);
        let first = start.elapsed();
        assert!(env.is_valid());
        // Generous: a debug build bakes 131 072 texels in well under a second.
        assert!(first < std::time::Duration::from_secs(5), "bake took {first:?}");
        // A cache hit is much cheaper than a bake.
        let model = ArchModel::default();
        let look = sky_look(3.0, true);
        sky_environment(&model, &look, Some([0.2, 0.3, 0.5]));
        let hit = std::time::Instant::now();
        sky_environment(&model, &look, Some([0.2, 0.3, 0.5]));
        assert!(hit.elapsed() < std::time::Duration::from_millis(500), "cache hit took {:?}", hit.elapsed());
    }

    #[test]
    fn night_sky_render_terminates_quickly() {
        let _guard = TEST_LOCK.lock().unwrap();
        reset_sky_cache_for_test();

        // Ensure that a night sky (sun below horizon) with stars doesn't hang or take excessively long.
        // This is a sanity check for the sky bake and environment creation.
        let model = ArchModel::default();
        let mut look = Look::default();
        look.sky.on = true;
        look.sky.stars = true;
        look.backdrop = Some(cadcraft_doc::arch::Backdrop::Sky);

        // Sun below horizon (night)
        let sun = [0.0, 0.0, -0.5];

        let start = std::time::Instant::now();
        let env = sky_environment(&model, &look, Some(sun));
        let duration = start.elapsed();

        assert!(env.is_some(), "Night sky environment should be created");
        // Night sky bake should be similar in cost to day sky bake (same number of texels)
        assert!(duration < std::time::Duration::from_secs(5), "Night sky bake took {duration:?}");
    }

    /// The daylight flag is the brief's -6 degree rule: twilight is still daylight, night is not.
    #[test]
    fn bake_sky_daylight_follows_the_elevation_rule() {
        let sun = |el_deg: f64| {
            let e = el_deg.to_radians();
            [0.0, e.cos(), e.sin()]
        };
        assert!(bake_sky(sun(10.0), 3.0, false, true).daylight, "daylight");
        assert!(bake_sky(sun(-5.0), 3.0, false, true).daylight, "twilight is still daylight");
        assert!(!bake_sky(sun(-8.0), 3.0, false, true).daylight, "past -6 degrees is night");
        assert!(!bake_sky(sun(-30.0), 3.0, false, true).daylight, "night");
    }

    /// A baked sky's fingerprint and daylight flag follow its own inputs, and the same inputs bake
    /// the same map twice.
    #[test]
    fn bake_sky_key_and_daylight_follow_its_inputs() {
        let sun = [0.0, 0.6, 0.8];
        let a = bake_sky(sun, 3.0, false, true);
        let b = bake_sky(sun, 3.0, false, true);
        assert_eq!(a.key, b.key, "the same inputs bake the same map");
        assert!(a.is_valid(), "the bake is a valid map");
        assert!(a.daylight, "a sun 53 degrees up is daylight");
        let night = bake_sky([0.0, 0.0, -1.0], 3.0, false, true);
        assert!(!night.daylight, "a sun well below the horizon is night");
        assert_ne!(night.key, a.key, "a different sun is a different map");
        assert_ne!(bake_sky(sun, 4.5, false, true).key, a.key, "the turbidity changes the map");
        // The stars change the map where they are visible: at 53 degrees up the day is at full
        // brightness, the stars are scaled by 1 - twilight_factor = 0 and the map is unchanged.
        let dusk = [0.0, 0.0, -0.5];
        assert_ne!(bake_sky(dusk, 3.0, true, true).key, bake_sky(dusk, 3.0, false, true).key, "the stars change the map");
    }

    /// Stars are scaled by what is left of the day: in full daylight the sky with stars on is
    /// identical to the one without (texels and fingerprint), and at night their texels are there.
    #[test]
    fn bake_sky_stars_show_only_when_the_twilight_has_faded() {
        let day = [0.0, 0.6, 0.8];
        let plain_day = bake_sky(day, 3.0, false, true);
        let star_day = bake_sky(day, 3.0, true, true);
        assert_eq!(plain_day.rgb, star_day.rgb, "no star survives full daylight");
        assert_eq!(plain_day.key, star_day.key, "an unchanged map keeps its fingerprint");

        let night = [0.0, 0.0, -0.5];
        let plain = bake_sky(night, 3.0, false, true);
        let stars = bake_sky(night, 3.0, true, true);
        assert_ne!(plain.rgb, stars.rgb, "stars add texels at night");
        assert_ne!(plain.key, stars.key, "a different map has a different fingerprint");
        assert!(stars.is_valid() && stars.rgb.iter().all(|c| c.iter().all(|v| v.is_finite())), "the starry map is valid");
    }

    /// The sky environment is off with the look's sky off, whatever the backdrop is, and nothing is
    /// baked for it.
    #[test]
    fn sky_environment_is_none_when_the_looks_sky_is_off() {
        let _guard = TEST_LOCK.lock().unwrap();
        reset_sky_cache_for_test();

        let mut model = ArchModel::default();
        model.backdrop = Some(Backdrop::Sky);
        let mut look = Look::default();
        look.sky.on = false;
        look.backdrop = Some(Backdrop::Sky);
        let sun = Some([0.0, -0.6, 0.8]);
        assert!(sky_environment(&model, &look, sun).is_none(), "sky off: no environment");
        assert!(environment_for(&model, &look, sun).is_none(), "sky off: nothing to light with");
        assert_eq!(sky_bake_count(), 0, "the sky off never bakes");
    }

    /// A NaN turbidity must still give a map that passes `is_valid`: every non-finite texel is zeroed.
    #[test]
    fn bake_sky_survives_a_nan_turbidity() {
        let env = bake_sky([0.0, 0.0, 1.0], f64::NAN, false, true);
        assert!(env.is_valid(), "a NaN turbidity must give a valid map");
        assert!(env.rgb.iter().all(|c| c.iter().all(|v| v.is_finite())), "no NaN texel survives");
        assert_eq!(env.key, bake_sky([0.0, 0.0, 1.0], f64::NAN, false, true).key, "the bake is deterministic");
    }

    #[test]
    fn bake_sky_is_deterministic() {
        let _guard = TEST_LOCK.lock().unwrap();
        let a = bake_sky([0.3, 0.2, 0.7], 3.5, true, true);
        let b = bake_sky([0.3, 0.2, 0.7], 3.5, true, true);
        assert_eq!(a.rgb, b.rgb, "same inputs must produce identical texels");
        assert_eq!(a.key, b.key, "same inputs must produce identical keys");
        assert_eq!(a.width, b.width);
        assert_eq!(a.height, b.height);
    }

    #[test]
    fn environment_radiance_normalizes_non_unit_direction() {
        let e = Environment::uniform([1.0, 2.0, 3.0], 8, 4);
        let r1 = e.radiance([0.0, 0.0, 1.0]);
        let r2 = e.radiance([0.0, 0.0, 5.0]);
        let r3 = e.radiance([0.0, 0.0, 0.001]);
        assert_eq!(r1, r2, "non-unit direction must be normalized");
        assert_eq!(r1, r3, "tiny direction must be normalized");
        // Zero direction gives zero radiance
        assert_eq!(e.radiance([0.0, 0.0, 0.0]), [0.0; 3]);
    }

    #[test]
    fn sky_cache_evicts_oldest_entries() {
        let _guard = TEST_LOCK.lock().unwrap();
        reset_sky_cache_for_test();

        let model = ArchModel::default();
        let look = sky_look(3.0, false);
        let before = sky_bake_count();

        // Create 25 different sun positions (more than the cache size of 24)
        for i in 0..25 {
            let sun = Some([i as f64 * 0.01, 0.2, 0.7]);
            sky_environment(&model, &look, sun).unwrap();
        }
        assert_eq!(sky_bake_count(), before + 25, "all 25 must have baked");

        // The first sun was evicted; requesting it again must re-bake
        let first_sun = Some([0.0, 0.2, 0.7]);
        sky_environment(&model, &look, first_sun).unwrap();
        assert_eq!(sky_bake_count(), before + 26, "evicted entry must re-bake");
    }

    #[test]
    fn environment_is_valid_rejects_bad_maps() {
        // Zero width
        let mut e = Environment::default();
        e.width = 0;
        e.height = 4;
        e.rgb = vec![];
        assert!(!e.is_valid(), "zero width must be invalid");

        // Zero height
        e = Environment::default();
        e.width = 4;
        e.height = 0;
        e.rgb = vec![];
        assert!(!e.is_valid(), "zero height must be invalid");

        // Wrong pixel count (too few)
        e = Environment::default();
        e.width = 4;
        e.height = 4;
        e.rgb = vec![[1.0, 1.0, 1.0]; 15];
        assert!(!e.is_valid(), "wrong pixel count must be invalid");

        // Wrong pixel count (too many)
        e.rgb = vec![[1.0, 1.0, 1.0]; 17];
        assert!(!e.is_valid(), "too many pixels must be invalid");

        // Negative radiance
        e = Environment::default();
        e.width = 2;
        e.height = 2;
        e.rgb = vec![[1.0, -1.0, 1.0], [1.0, 1.0, 1.0], [1.0, 1.0, 1.0], [1.0, 1.0, 1.0]];
        assert!(!e.is_valid(), "negative radiance must be invalid");

        // NaN radiance
        e = Environment::default();
        e.width = 2;
        e.height = 2;
        e.rgb = vec![[f32::NAN, 1.0, 1.0], [1.0, 1.0, 1.0], [1.0, 1.0, 1.0], [1.0, 1.0, 1.0]];
        assert!(!e.is_valid(), "NaN radiance must be invalid");

        // Infinity radiance
        e = Environment::default();
        e.width = 2;
        e.height = 2;
        e.rgb = vec![[f32::INFINITY, 1.0, 1.0], [1.0, 1.0, 1.0], [1.0, 1.0, 1.0], [1.0, 1.0, 1.0]];
        assert!(!e.is_valid(), "infinite radiance must be invalid");

        // Negative intensity
        e = Environment::uniform([1.0; 3], 2, 2);
        e.intensity = -1.0;
        assert!(!e.is_valid(), "negative intensity must be invalid");

        // NaN rotation
        e = Environment::uniform([1.0; 3], 2, 2);
        e.rotation_deg = f32::NAN;
        assert!(!e.is_valid(), "NaN rotation must be invalid");
    }

    #[test]
    fn bake_sky_night_has_stars_when_requested() {
        let sun = [0.0, 0.0, -0.5]; // Night
        let no_stars = bake_sky(sun, 3.0, false, true);
        let with_stars = bake_sky(sun, 3.0, true, true);

        // Count texels with any brightness above the night sky floor
        let count_bright = |env: &Environment| -> usize { env.rgb.iter().filter(|c| c[0] > 0.005 || c[1] > 0.005 || c[2] > 0.005).count() };

        let bright_no_stars = count_bright(&no_stars);
        let bright_with_stars = count_bright(&with_stars);
        assert!(bright_with_stars > bright_no_stars, "stars must add bright texels: no_stars={bright_no_stars} with_stars={bright_with_stars}");
    }

    #[test]
    fn environment_key_changes_with_content() {
        let mut e = Environment::uniform([1.0, 2.0, 3.0], 4, 4);
        let k1 = e.key;

        // Change one texel
        e.rgb[5] = [4.0, 5.0, 6.0];
        let k2 = e.compute_key();
        assert_ne!(k1, k2, "changing a texel must change the key");

        // Change intensity
        e.intensity = 2.0;
        let k3 = e.compute_key();
        assert_ne!(k2, k3, "changing intensity must change the key");

        // Change rotation
        e.rotation_deg = 45.0;
        let k4 = e.compute_key();
        assert_ne!(k3, k4, "changing rotation must change the key");
    }

    #[test]
    fn sky_environment_is_shared_not_cloned() {
        let _guard = TEST_LOCK.lock().unwrap();
        reset_sky_cache_for_test();

        let mut model = ArchModel::default();
        model.backdrop = Some(Backdrop::Sky);
        let look = Look::default();
        let sun = Some([0.4, 0.3, 0.8]);
        let before = sky_bake_count();
        let a = sky_environment(&model, &look, sun).unwrap();
        let b = sky_environment(&model, &look, sun).unwrap();
        let c = environment_for(&model, &look, sun).unwrap();
        let d = environment_for(&model, &look, sun).unwrap();
        assert!(Arc::ptr_eq(&a, &b) && Arc::ptr_eq(&a, &c) && Arc::ptr_eq(&a, &d));
        assert_eq!(sky_bake_count(), before + 1);
    }

    #[test]
    fn sky_512_prepares_in_linear_time() {
        let _guard = TEST_LOCK.lock().unwrap();
        let mut elapsed = std::time::Duration::ZERO;
        for el_deg in [62.0f64, -20.0] {
            let (el, az) = (el_deg.to_radians(), 1.2345f64);
            let sun = [el.cos() * az.cos(), el.cos() * az.sin(), el.sin()];
            let env = bake_sky(sun, 3.0, true, true);
            let start = std::time::Instant::now();
            let _key = env.compute_key();
            let valid = env.is_valid();
            let _sh = crate::sh::project(&env);
            let table = crate::pathtrace::env::env_table(&env);
            elapsed += start.elapsed();
            assert!(valid);
            assert!(table.total.is_finite() && table.total > 0.0);
            assert!(table.is_usable());
            for i in 0..1000usize {
                let u = [(i as f32 + 0.5) / 1000.0, ((i * 37 % 1000) as f32 + 0.5) / 1000.0];
                let (dir, pdf) = table.sample(u);
                assert!(dir.iter().all(|v| v.is_finite()), "{dir:?}");
                assert!(pdf.is_finite() && pdf >= 0.0, "{pdf}");
            }
        }
        println!("sky_512_prepares_in_linear_time: {elapsed:?}");
        assert!(elapsed < std::time::Duration::from_secs(3), "took {elapsed:?}");
    }

    #[test]
    fn radiance_unchecked_equals_radiance_on_a_valid_map() {
        let mut e = Environment::uniform([0.0; 3], 8, 4);
        for (i, c) in e.rgb.iter_mut().enumerate() {
            *c = [i as f32 * 0.3, (i * 7 % 5) as f32, 1.0 + (i % 3) as f32];
        }
        e.rotation_deg = 30.0;
        e.horizon_deg = 5.0;
        assert!(e.is_valid());
        for i in 0..50 {
            let t = i as f32;
            let d = [(t * 0.7).sin(), (t * 1.3).cos(), (t * 0.37).sin() * 1.5 - 0.2];
            let (a, b) = (e.radiance(d), e.radiance_unchecked(d));
            assert!(a.iter().zip(&b).all(|(x, y)| x.to_bits() == y.to_bits()), "{d:?}: {a:?} vs {b:?}");
        }
        e.rgb[5] = [f32::NAN, 0.0, 0.0];
        assert_eq!(e.radiance([0.0, 1.0, 0.2]), [0.0; 3]);
    }

    #[test]
    fn sky_environment_same_sun_returns_identical_key() {
        let _guard = TEST_LOCK.lock().unwrap();
        reset_sky_cache_for_test();

        let model = ArchModel::default();
        let look = sky_look(4.0, false);
        let sun = Some([0.1, -0.3, 0.5]);

        let a = sky_environment(&model, &look, sun).unwrap();
        let b = sky_environment(&model, &look, sun).unwrap();
        assert_eq!(a.key, b.key, "cached and fresh must have same key");
        assert_eq!(a.rgb.len(), b.rgb.len());
    }

    #[test]
    fn radiance_at_poles_and_seam() {
        // 4x2 map: red at u<0.5, blue at u>=0.5; top row bright, bottom row dim.
        let mut e = Environment::uniform([0.0; 3], 4, 2);
        e.rgb[0] = [1.0, 0.0, 0.0];
        e.rgb[1] = [1.0, 0.0, 0.0];
        e.rgb[2] = [0.0, 0.0, 1.0];
        e.rgb[3] = [0.0, 0.0, 1.0];
        e.rgb[4] = [0.5, 0.0, 0.0];
        e.rgb[5] = [0.5, 0.0, 0.0];
        e.rgb[6] = [0.0, 0.0, 0.5];
        e.rgb[7] = [0.0, 0.0, 0.5];

        // Zenith: v=0 (top row), u=0.5 (seam between red and blue).
        let zenith = e.radiance([0.0, 0.0, 1.0]);
        assert!(zenith[0] > 0.0 && zenith[2] > 0.0, "zenith should mix red and blue: {:?}", zenith);

        // Nadir: v=1 (bottom row), u=0.5 (seam).
        let nadir = e.radiance([0.0, 0.0, -1.0]);
        assert!(nadir[0] > 0.0 && nadir[2] > 0.0, "nadir should mix red and blue: {:?}", nadir);
        // Nadir is dimmer (bottom row).
        assert!(nadir[0] < zenith[0], "nadir should be dimmer than zenith");

        // -y direction: u=0.25 (left half, red).
        let minus_y = e.radiance([0.0, -1.0, 0.0]);
        assert!(minus_y[0] > minus_y[2], "-y should be redder: {:?}", minus_y);

        // +y direction: u=0.75 (right half, blue).
        let plus_y = e.radiance([0.0, 1.0, 0.0]);
        assert!(plus_y[2] > plus_y[0], "+y should be bluer: {:?}", plus_y);
    }

    #[test]
    fn environment_single_texel() {
        let e = Environment::uniform([2.0, 3.0, 4.0], 1, 1);
        // Any direction should give the same radiance.
        let r1 = e.radiance([1.0, 0.0, 0.0]);
        let r2 = e.radiance([0.0, 1.0, 0.0]);
        let r3 = e.radiance([0.0, 0.0, 1.0]);
        let r4 = e.radiance([0.0, 0.0, -1.0]);
        for r in [r1, r2, r3, r4] {
            assert!((r[0] - 2.0).abs() < 1e-3, "r={:?}", r);
            assert!((r[1] - 3.0).abs() < 1e-3, "g={:?}", r);
            assert!((r[2] - 4.0).abs() < 1e-3, "b={:?}", r);
        }
    }

    #[test]
    fn rekey_updates_key_field() {
        let mut e = Environment::uniform([1.0, 2.0, 3.0], 4, 4);
        let old_key = e.key;
        e.rgb[0] = [5.0, 5.0, 5.0];
        let new_key = e.rekey();
        assert_ne!(old_key, new_key, "rekey must produce a different key after mutation");
        assert_eq!(e.key, new_key, "rekey must update the key field");
        // Rekey again without changes should give the same key.
        let same_key = e.rekey();
        assert_eq!(new_key, same_key, "rekey without changes must give same key");
    }

    #[test]
    fn hdri_environment_missing_image_returns_none() {
        use cadcraft_doc::arch::ImageRgbe;
        let mut model = ArchModel::default();
        // Insert an image but reference a different one.
        let mut rgbe = Vec::new();
        for _ in 0..4 {
            rgbe.extend_from_slice(&[128, 0, 0, 129]);
        }
        model.hdr_images.insert("other".into(), ImageRgbe { width: 2, height: 2, rgbe, ..Default::default() });
        model.backdrop = Some(Backdrop::Hdri { image: "missing".into(), intensity: 1.0, rotation: 0.0, horizon: 0.0 });
        let look = Look::default();
        assert!(hdri_environment(&model, &look).is_none(), "missing image must return None");
    }

    #[test]
    fn only_the_relative_library_sky_is_scaled_and_a_lost_image_falls_back_to_the_sky() {
        use cadcraft_doc::arch::ImageRgbe;
        let mut model = ArchModel::default();
        let mut look = Look::default();
        look.sky.on = true;
        // Four texels of exactly 1.0, under a user's name and under the library sky's.
        let rgbe = [128u8, 128, 128, 129].repeat(4);
        for (name, nits) in [("sky", 1.0), ("polyhaven:kloofendal-puresky", 8000.0)] {
            model.hdr_images.insert(name.into(), ImageRgbe { width: 2, height: 2, rgbe: rgbe.clone(), ..Default::default() });
            model.backdrop = Some(Backdrop::Hdri { image: name.into(), intensity: 0.5, rotation: 0.0, horizon: 0.0 });
            let e = environment_for(&model, &look, None).expect("HDRI");
            assert_eq!((e.rgb[0], e.intensity), ([nits; 3], 0.5), "{name}");
        }

        model.backdrop = Some(Backdrop::Hdri { image: "missing".into(), intensity: 1.0, rotation: 0.0, horizon: 0.0 });
        let e = environment_for(&model, &look, None).expect("the sky stands in");
        assert!(e.visible && e.rgb.iter().any(|c| c[2] > 100.0), "a lit, visible sky");
        let mean = |e: &Environment| e.rgb.iter().map(|c| f64::from(c[1])).sum::<f64>() / e.rgb.len() as f64;
        model.sky_luminance.insert("missing".into(), 5.0);
        let dusk = environment_for(&model, &look, None).expect("the sky stands in");
        assert!(mean(&dusk) < mean(&e) / 2.0, "a sky after sunset: {} and {}", mean(&dusk), mean(&e));
    }

    #[test]
    fn hdri_environment_invalid_image_returns_none() {
        use cadcraft_doc::arch::ImageRgbe;
        let mut model = ArchModel::default();
        // Zero-width image is invalid.
        let img = ImageRgbe { width: 0, height: 2, rgbe: vec![], ..Default::default() };
        model.hdr_images.insert("sky".into(), img);
        model.backdrop = Some(Backdrop::Hdri { image: "sky".into(), intensity: 1.0, rotation: 0.0, horizon: 0.0 });
        let look = Look::default();
        assert!(hdri_environment(&model, &look).is_none(), "invalid image must return None");
    }

    #[test]
    fn hdri_environment_look_wins_over_model() {
        use cadcraft_doc::arch::ImageRgbe;
        let mut model = ArchModel::default();
        // Model has one HDRI, look has another.
        let make_img = |w: u32, h: u32| {
            let mut rgbe = Vec::new();
            for _ in 0..(w * h) {
                rgbe.extend_from_slice(&[128, 0, 0, 129]);
            }
            ImageRgbe { width: w, height: h, rgbe, ..Default::default() }
        };
        model.hdr_images.insert("model-sky".into(), make_img(4, 2));
        model.hdr_images.insert("look-sky".into(), make_img(8, 4));
        model.backdrop = Some(Backdrop::Hdri { image: "model-sky".into(), intensity: 1.0, rotation: 0.0, horizon: 0.0 });
        let look =
            Look { backdrop: Some(Backdrop::Hdri { image: "look-sky".into(), intensity: 2.0, rotation: 90.0, horizon: 5.0 }), ..Default::default() };
        let e = hdri_environment(&model, &look).expect("look's HDRI must win");
        assert_eq!(e.width, 8, "look's image dimensions must be used");
        assert_eq!(e.height, 4);
        assert_eq!(e.intensity, 2.0);
        assert_eq!(e.rotation_deg, 90.0);
        assert_eq!(e.horizon_deg, 5.0);
    }

    #[test]
    fn compute_key_is_stable_for_nan_rgb() {
        let mut e = Environment::uniform([1.0, 2.0, 3.0], 4, 4);
        e.rgb[3] = [f32::NAN, 0.0, 0.0];
        let k1 = e.compute_key();
        let k2 = e.compute_key();
        assert_eq!(k1, k2, "same NaN bits must produce the same key");
        e.rgb[3] = [f32::NAN, 0.0, 0.0];
        let k3 = e.compute_key();
        assert_eq!(k1, k3, "reassigning the same NaN must not change the key");
    }

    #[test]
    fn environment_with_zero_intensity_is_valid() {
        let mut e = Environment::uniform([1.0, 2.0, 3.0], 4, 4);
        e.intensity = 0.0;
        assert!(e.is_valid(), "zero intensity must be valid");
        let r = e.radiance([0.0, 0.0, 1.0]);
        assert_eq!(r, [0.0, 0.0, 0.0], "zero intensity must give zero radiance");
    }

    #[test]
    fn environment_rotation_360_equals_zero() {
        let mut e = Environment::uniform([0.0; 3], 8, 4);
        e.rgb[5] = [10.0, 10.0, 10.0];
        let r0 = e.radiance([0.0, -1.0, 0.0]);
        e.rotation_deg = 360.0;
        let r360 = e.radiance([0.0, -1.0, 0.0]);
        for (a, b) in r0.iter().zip(&r360) {
            assert_eq!(a, b, "360 degree rotation must equal zero rotation");
        }
    }

    #[test]
    fn environment_for_prefers_hdri_over_sky() {
        use cadcraft_doc::arch::ImageRgbe;
        let mut model = ArchModel::default();
        let mut rgbe = Vec::new();
        for _ in 0..8 {
            rgbe.extend_from_slice(&[128, 0, 0, 129]);
        }
        let image = ImageRgbe { width: 4, height: 2, rgbe, ..Default::default() };
        model.hdr_images.insert("sky".into(), image);
        model.backdrop = Some(Backdrop::Hdri { image: "sky".into(), intensity: 1.0, rotation: 0.0, horizon: 0.0 });

        let mut look = Look::default();
        look.sky.on = true;
        look.backdrop = Some(Backdrop::Sky);

        // environment_for should prefer the HDRI over the sky.
        let env = environment_for(&model, &look, None);
        assert!(env.is_some(), "environment_for should return the HDRI");
        let env = env.unwrap();
        assert_eq!(env.width, 4);
        assert_eq!(env.height, 2);

        // Without the HDRI backdrop, it should fall back to the sky.
        model.backdrop = None;
        let env2 = environment_for(&model, &look, None);
        assert!(env2.is_some());
        let env2 = env2.unwrap();
        assert_eq!(env2.width, 512);
        assert_eq!(env2.height, 256);
    }

    /// A hostile transform never produces a non-finite radiance: rotations and horizon shifts far
    /// outside a turn stay finite and non-negative, and an intensity that would overflow the colour
    /// answers zero rather than infinity.
    #[test]
    fn environment_radiance_stays_finite_under_a_hostile_transform() {
        let mut e = Environment::uniform([1.0, 2.0, 3.0], 8, 4);
        assert!(e.is_valid());
        for (rotation, horizon) in [(1.0e9f32, 0.0), (-1.0e9, 0.0), (360.0 * 1000.0, -1.0e9), (0.0, 1.0e9)] {
            e.rotation_deg = rotation;
            e.horizon_deg = horizon;
            assert!(e.is_valid(), "{rotation} {horizon}");
            for d in [[0.0, 0.0, 1.0], [0.0, -1.0, 0.0], [1.0, 1.0, 1.0], [f32::MAX, 0.0, 0.0]] {
                let r = e.radiance(d);
                assert!(r.iter().all(|v| v.is_finite() && *v >= 0.0), "{rotation} {horizon} {d:?}: {r:?}");
            }
        }
        // An intensity that overflows the colour answers zero, not infinity.
        e.rotation_deg = 0.0;
        e.horizon_deg = 0.0;
        e.intensity = f32::MAX;
        assert!(e.is_valid(), "an overflowing intensity is a finite parameter");
        assert_eq!(e.radiance([0.0, -1.0, 0.0]), [0.0; 3]);
        // A non-finite intensity is not a valid map at all.
        e.intensity = f32::INFINITY;
        assert!(!e.is_valid());
        assert_eq!(e.radiance([0.0, -1.0, 0.0]), [0.0; 3]);
    }

    /// The pane compares `Lighting` every frame: equality follows the parameters and the
    /// fingerprint and never the pixels.
    #[test]
    fn environment_equality_follows_the_fingerprint_not_the_pixels() {
        let a = Environment::uniform([1.0, 2.0, 3.0], 8, 4);
        let mut b = a.clone();
        b.rgb[5] = [9.0, 9.0, 9.0];
        assert_eq!(a, b, "the pixels are not compared");
        assert_ne!(a.key, b.compute_key(), "but the content is fingerprinted");
        b.rekey();
        assert_ne!(a, b, "a re-keyed map is a different environment");
        for (rotation, horizon, visible, daylight) in
            [(0.5, 0.0, true, false), (0.0, 0.5, true, false), (0.0, 0.0, false, false), (0.0, 0.0, true, true)]
        {
            let mut c = a.clone();
            c.rotation_deg = rotation;
            c.horizon_deg = horizon;
            c.visible = visible;
            c.daylight = daylight;
            c.rekey();
            assert_ne!(a, c, "{rotation} {horizon} {visible} {daylight}");
        }
    }
}
