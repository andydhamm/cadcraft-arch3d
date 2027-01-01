//! The per-frame look of the raster views (phase 19 groundwork): everything a frame decides once
//! (exposure, tone map, ambient, clip box, near plane, Lambert override, the directional light's
//! lux) and the per-draw fill that copies it into each draw's [`PbrUniform`].
//!
//! The default [`FrameLook`] is the pre-phase-19 look: [`fill_draw`] then leaves every draw's block
//! exactly as [`PbrUniform::new`] made it. Later packages fill the stubs below, each labelled with
//! the package that owns it; none of them changes a layout or a signature.

use cadcraft_arch3d::copies::{Finder, WORTH_SHARING};
use cadcraft_arch3d::light::{direct_illuminance, is_light_material};
use cadcraft_arch3d::pick::field::{Field, Trees};
use cadcraft_geom::Vec3;

use crate::camera::{Camera, ray_at};
use crate::exposure::{backdrop_scale, daylight, exposure_scale, tone_code};
use crate::lit_frame::Lighting;
use crate::pathtrace::luminance;
use crate::pipeline::{PBR_FLAG_CLIP, PBR_FLAG_LAMBERT, PBR_FLAG_NORMAL_UP, PbrUniform, STYLE_HIDDEN_LINE, STYLE_TECHNICAL};
use crate::types::{ArchId, Mesh, Scene3d};
use cadcraft_doc::arch::ExposureSetting;
use std::sync::Arc;

/// What one frame looks like, decided once and written into every draw.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FrameLook {
    /// Exposure scale (0 = unset: the pipeline's own).
    pub exposure: f32,
    /// Tone-map code (0 = the pipeline's own; see `PbrUniform::tone_map`).
    pub tone_map: u32,
    /// Ambient illuminance in lux (0 = unset).
    pub ambient_lux: f32,
    /// `PBR_FLAG_*` bits for every draw.
    pub flags: u32,
    /// Clip box `[min, max]` in drawing space, when the view is clipped.
    pub clip: Option<[[f32; 3]; 2]>,
    /// Near plane in metres, when the view sets one.
    pub near: Option<f32>,
    /// Lambert albedo override, when the view draws a plain Lambert look.
    pub lambert: Option<f32>,
    /// Lux of the raster's directional light (0 = none: at night it stays 0).
    pub sun_lux: f32,
    /// How the exposure was chosen: `"auto"`, `"manual"` or `"fixed"` (empty for an unlit frame).
    pub exposure_mode: &'static str,
}

/// Rays the exposure meter casts across the frame.
const METER_COLUMNS: u32 = 32;
pub(crate) const METER_ROWS: u32 = 24;
/// Most fixtures the meter adds up per ray.
const METER_MAX_LIGHTS: usize = 256;

/// What exposure metering remembers between frames: the meshes of the scene (and the ground quad)
/// it casts rays against, gathered only when the scene or the ground flag changes.
pub struct Meter {
    /// The scene key the frame is drawn under (`Offscreen::encode_with` sets it before each frame).
    pub scene_key: u64,
    /// Go on with what it knows while the scene is not whole ([`crate::settle`]).
    pub(crate) hold: bool,
    seen: Option<Seen>,
    /// What is looked at beside the window.
    coming: Option<Seen>,
    trees: Trees,
    finder: Finder,
    /// The radiance SH of the environment with this key, for the ambient term of a ray.
    sh: Option<(u64, [[f32; 3]; 9])>,
    /// The rooms of the scene it knows, for the clip box they were found with.
    indoors: Option<(Option<[[f32; 3]; 2]>, crate::indoors::Indoors)>,
    /// The probe grids solved for this scene and light, so the meter reads the same light
    /// as the shader (the key is the scene, the sun, the moon, the look and the environment).
    probe_grids:
        Option<((u64, u64, usize, Option<[u32; 3]>, Option<([f64; 3], f32)>, bool, u64, bool, bool, Option<u64>), Vec<crate::probes::RoomGrid>)>,
}

impl Default for Meter {
    fn default() -> Self {
        Meter {
            scene_key: 0,
            hold: false,
            seen: None,
            coming: None,
            trees: Trees::default(),
            finder: Finder::default(),
            sh: None,
            indoors: None,
            probe_grids: None,
        }
    }
}

/// A scene as the meter sees it.
struct Seen {
    /// Scene key, ground, mesh count, scene revision.
    key: (u64, bool, usize, u64),
    /// The meshes whose light counts, each with its number here as its object.
    meshes: Vec<Mesh>,
    field: Arc<Field>,
}

/// The rays of a frame's exposure meter.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MeterView {
    pub camera: Camera,
    pub size: (u32, u32),
    /// The direction to a sun that casts shadows.
    pub sun: Option<[f32; 3]>,
}

impl MeterView {
    /// The meter's rays for a frame of `camera` at `size` pixels, lit by `lighting`; `None` when its exposure does not
    /// depend on what it sees.
    pub fn of(camera: &Camera, size: (u32, u32), lighting: &Lighting) -> Option<Self> {
        let sun = lighting.sun.filter(|_| lighting.sun_shadow).map(|l| l.normalized().dir);
        meters(lighting).then_some(MeterView { camera: *camera, size, sun })
    }

    fn rays(self) -> impl Iterator<Item = (Vec3, Vec3)> {
        (0..METER_ROWS).flat_map(move |j| self.row(j))
    }

    fn row(self, j: u32) -> impl Iterator<Item = (Vec3, Vec3)> {
        let MeterView { camera, size, .. } = self;
        (0..METER_COLUMNS).filter_map(move |i| {
            let px = (i as f32 + 0.5) / METER_COLUMNS as f32 * size.0 as f32;
            let py = (j as f32 + 0.5) / METER_ROWS as f32 * size.1 as f32;
            ray_at(&camera, size, [px, py])
        })
    }

    /// Send the rays of row `j` through `field` once: what they come near is looked at now and not in the frame.
    pub(crate) fn warm(&self, field: &Field, j: u32) {
        for (origin, dir) in self.row(j) {
            let hit = field.ray(origin, dir, 1.0e9);
            if let (Some(hit), Some([x, y, z])) = (hit, self.sun) {
                field.ray(hit.point - dir * 1.0e-3, Vec3::new(f64::from(x), f64::from(y), f64::from(z)), 1.0e6);
            }
        }
    }
}

/// Whether a frame lit by `lighting` sets its exposure by the geometry it sees.
fn meters(lighting: &Lighting) -> bool {
    legacy_exposure(lighting).is_none() && lighting.look.exposure == ExposureSetting::Auto && (daylight(lighting) || lighting.meter_night)
}

/// A bare-number exposure of the request, which arrives as a `Lighting::exposure` off the default.
fn legacy_exposure(lighting: &Lighting) -> Option<f64> {
    (lighting.exposure.to_bits() != crate::lights::DEFAULT_EXPOSURE.to_bits() && lighting.exposure.is_finite()).then(|| f64::from(lighting.exposure))
}

impl Meter {
    fn key_of(scene: &Scene3d, scene_key: u64, ground: bool) -> (u64, bool, usize, u64) {
        (scene_key, ground, scene.meshes.len(), scene.revision)
    }

    /// Look at the meshes of `scene` (housings left out), plus the ground quad when `ground` and the
    /// scene's horizon slab.
    fn see(&mut self, scene: &Scene3d, scene_key: u64, ground: bool) -> Seen {
        let usable = |m: &&Mesh| !m.positions.is_empty() && !m.indices.is_empty();
        // What is seen through clear glass sets the exposure, not the glass.
        let counts = |m: &&Mesh| usable(m) && !is_light_material(&m.material) && !crate::pipeline::is_clear_glass(scene, &m.material);
        let ground_quad = ground.then(|| crate::shadow::ground_mesh(&scene.bounds));
        let all = scene.meshes.iter().filter(counts).chain(ground_quad.iter().chain(&scene.horizon).filter(usable));
        let meshes: Vec<Mesh> = (0u32..).zip(all).map(|(i, m)| Mesh { object: ArchId(i), ..m.clone() }).collect();
        let seen = Scene3d { meshes, ..Default::default() };
        let copies = self.finder.find(&seen, WORTH_SHARING);
        let field = Arc::new(self.trees.over(&seen, &copies));
        Seen { key: Self::key_of(scene, scene_key, ground), meshes: seen.meshes, field }
    }

    fn prepare(&mut self, scene: &Scene3d, ground: bool) {
        let key = Self::key_of(scene, self.scene_key, ground);
        if self.seen.as_ref().is_some_and(|s| self.hold || s.key == key) {
            return;
        }
        self.indoors = None;
        self.seen = Some(self.see(scene, self.scene_key, ground));
    }

    /// Get ready for the frames of `scene` under `scene_key`. Returned is what is to be looked at first when that takes
    /// long: more than `at_once` corners. [`Meter::take_field`] then takes it.
    pub(crate) fn look_at(&mut self, scene: &Scene3d, scene_key: u64, ground: bool, at_once: usize) -> Option<Arc<Field>> {
        if self.seen.as_ref().is_some_and(|s| s.key == Self::key_of(scene, scene_key, ground)) {
            return None;
        }
        let seen = self.see(scene, scene_key, ground);
        if seen.field.corners_ahead() > at_once {
            let field = seen.field.clone();
            self.coming = Some(seen);
            return Some(field);
        }
        (self.seen, self.indoors) = (Some(seen), None);
        None
    }

    /// Nobody looks at anything any more.
    pub(crate) fn give_up(&mut self) {
        self.coming = None;
    }

    /// `field` was looked at.
    pub(crate) fn take_field(&mut self, field: &Arc<Field>) {
        if let Some(seen) = self.coming.take_if(|s| Arc::ptr_eq(&s.field, field)) {
            (self.seen, self.indoors) = (Some(seen), None);
        }
    }

    /// Log-average luminance (nits) over a grid of rays through the frame's pixel centres, for a
    /// frame lit as `f` and `lighting` say; `None` when no ray hits anything. Hits outside the
    /// frame's clip box (when set) are skipped.
    pub fn log_average(
        &mut self,
        scene: &Scene3d,
        camera: &Camera,
        size: (u32, u32),
        lighting: &Lighting,
        ground: bool,
        f: &FrameLook,
    ) -> Option<f32> {
        self.prepare(scene, ground);
        match lighting.environment.as_deref().filter(|e| e.is_valid()) {
            Some(env) => {
                if self.sh.as_ref().is_none_or(|(k, _)| *k != env.key) {
                    self.sh = Some((env.key, crate::sh::project(env)));
                }
            }
            None => self.sh = None,
        }
        // Moonlit nights are metered off the moon's directional light, not the sky's ambient term;
        // counting the sky SH here makes the moonlit ground under-meter (too much exposure, too low
        // an EV100) compared with the acceptance check's 22.6 scale.
        let sh = if lighting.moon.is_some() { None } else { self.sh.map(|(_, c)| c) };
        if self.indoors.as_ref().is_none_or(|(clip, _)| *clip != f.clip) {
            self.indoors = Some((f.clip, crate::indoors::Indoors::of(scene, f.clip)));
        }
        // The grids the shader would read, solved once per scene and light. Without spaces
        // there is nothing to solve, and the flat ambient stands.
        let probe_key = (
            self.scene_key,
            scene.revision,
            scene.meshes.len(),
            lighting.sun.map(|l| l.normalized().dir.map(f32::to_bits)),
            lighting.moon,
            lighting.look.sun.on,
            lighting.look.sun.intensity.to_bits(),
            lighting.look.sun.shadows,
            lighting.look.sky.on,
            lighting.environment.as_ref().map(|e| e.key),
        );
        if lighting.look.bounce_light && !scene.spaces.is_empty() && self.probe_grids.as_ref().is_none_or(|(k, _)| *k != probe_key) {
            let (grids, _) = crate::probes::solve_grids(scene, lighting, &crate::probes::ProbeOptions::default(), 0);
            self.probe_grids = Some((probe_key, grids));
        }
        let probe_grids = if lighting.look.bounce_light { self.probe_grids.as_ref().map(|(_, g)| g) } else { None };
        let Seen { meshes, field, .. } = self.seen.as_ref()?;
        let view = MeterView { camera: *camera, size, sun: None };
        let sun = lighting.sun.map(|l| {
            let d = l.normalized().dir;
            Vec3::new(f64::from(d[0]), f64::from(d[1]), f64::from(d[2]))
        });
        let (mut sum, mut count) = (0.0f64, 0usize);
        for (origin, dir) in view.rays() {
            let Some(hit) = field.ray(origin, dir, 1.0e9) else { continue };
            // Skip hits outside the frame's clip box.
            if let Some([lo, hi]) = f.clip {
                let p = hit.point;
                if p.x < f64::from(lo[0])
                    || p.x > f64::from(hi[0])
                    || p.y < f64::from(lo[1])
                    || p.y > f64::from(hi[1])
                    || p.z < f64::from(lo[2])
                    || p.z > f64::from(hi[2])
                {
                    continue;
                }
            }
            let Some(mesh) = meshes.get(hit.object.0 as usize) else { continue };
            let mut n = triangle_normal(mesh, hit.point).unwrap_or(dir * -1.0);
            if n.dot(dir) > 0.0 {
                n = n * -1.0;
            }
            let albedo = lighting.lambert.unwrap_or_else(|| luminance(crate::pipeline::material_albedo(&mesh.material)));
            // In a room with a grid the meter reads the grid, as the shader does: the flat
            // SHARE (or the stand-in ambient) is the fallback for rooms without one.
            let grid_lum = probe_grids.and_then(|grids| {
                let at = hit.point + n * 0.05;
                grids
                    .iter()
                    .find(|g| g.spaces.iter().any(|s| s.holds(cadcraft_geom::Vec2::new(at.x, at.y), at.z)))
                    .and_then(|g| g.interpolate(at))
                    .map(|faces| {
                        let rgb = crate::probes::weighted_faces(&faces, n);
                        0.2126 * rgb[0] + 0.7152 * rgb[1] + 0.0722 * rgb[2]
                    })
            });
            let mut irradiance = match grid_lum {
                Some(lum) => lum,
                None => match &sh {
                    // The environment lights the surface instead of the stand-in ambient.
                    Some(sh) => {
                        let off = hit.point + n * 0.05;
                        let rooms = self.indoors.as_ref().map(|(_, r)| r);
                        let inside = rooms.is_some_and(|r| r.holds([off.x as f32, off.y as f32, off.z as f32]));
                        // As `room_light` in lit.wgsl.
                        let (toward, share) = if inside {
                            ([0.0, 0.0, 1.0], f64::from(crate::indoors::SHARE) * (1.0 + 0.15 * n.z))
                        } else {
                            ([n.x as f32, n.y as f32, n.z as f32], 1.0)
                        };
                        f64::from(luminance(crate::sh::irradiance(sh, toward)).max(0.0)) * share
                    }
                    None => f64::from(f.ambient_lux),
                },
            };
            if let Some(s) = sun {
                let ndl = n.dot(s).max(0.0);
                if ndl > 0.0 && f.sun_lux > 0.0 {
                    // In a room with a grid the shader shadows the direct sun indoors (the
                    // sun map is built for the grids), so the meter does too; outdoors the
                    // meter keeps its unshadowed assumption, as before.
                    let blocked = (lighting.sun_shadow || grid_lum.is_some()) && field.ray(hit.point + n * 1.0e-3, s, 1.0e6).is_some();
                    if !blocked {
                        irradiance += f64::from(f.sun_lux) * ndl;
                    }
                }
            }
            for light in scene.lights.iter().take(METER_MAX_LIGHTS) {
                irradiance += direct_illuminance(light, hit.point, n);
            }
            let l = f64::from(albedo) / std::f64::consts::PI * irradiance;
            if l.is_finite() {
                sum += (1.0e-4 + l.max(0.0)).ln();
                count += 1;
            }
        }
        (count > 0).then(|| (sum / count as f64).exp() as f32)
    }

    /// Log-average environment luminance over the same pixel-centre ray grid as
    /// [`log_average`](Self::log_average): for each pixel-centre ray, the environment's
    /// radiance in the ray direction (intensity, rotation and horizon already applied by
    /// [`Environment::radiance`](crate::environment::Environment::radiance)) read through the
    /// `luminance` helper; only finite, positive luminances enter the log-mean. `None` when
    /// no ray yields a positive finite luminance or the environment is not valid.
    pub fn backdrop_average(&self, camera: &Camera, size: (u32, u32), env: &crate::environment::Environment) -> Option<f32> {
        if !env.is_valid() {
            return None;
        }
        let (mut sum, mut count) = (0.0f64, 0usize);
        for j in 0..METER_ROWS {
            for i in 0..METER_COLUMNS {
                let px = (i as f32 + 0.5) / METER_COLUMNS as f32 * size.0 as f32;
                let py = (j as f32 + 0.5) / METER_ROWS as f32 * size.1 as f32;
                let Some((_origin, dir)) = ray_at(camera, size, [px, py]) else { continue };
                let rad = env.radiance([dir.x as f32, dir.y as f32, dir.z as f32]);
                let lum = luminance(rad);
                if lum.is_finite() && lum > 0.0 {
                    sum += (lum as f64).ln();
                    count += 1;
                }
            }
        }
        (count > 0).then(|| (sum / count as f64).exp() as f32)
    }
}

/// The unit normal of the triangle of `mesh` that contains `p` (the nearest one by plane
/// distance); `None` when no triangle does.
fn triangle_normal(mesh: &Mesh, p: Vec3) -> Option<Vec3> {
    let at = |i: u32| mesh.positions.get(i as usize).map(|v| Vec3::new(f64::from(v[0]), f64::from(v[1]), f64::from(v[2])));
    let mut best: Option<(f64, Vec3)> = None;
    for g in mesh.indices.chunks_exact(3) {
        let (Some(a), Some(b), Some(c)) = (at(g[0]), at(g[1]), at(g[2])) else { continue };
        let n = (b - a).cross(c - a);
        let len2 = n.dot(n);
        if !(len2 > 1.0e-18) {
            continue;
        }
        let nu = n * (1.0 / len2.sqrt());
        let d = nu.dot(p - a).abs();
        if best.as_ref().is_some_and(|(bd, _)| *bd <= d) {
            continue;
        }
        // Inside test with barycentric coordinates, a little slack for the rounded hit point.
        let (v0, v1, v2) = (b - a, c - a, p - a);
        let (d00, d01, d11, d20, d21) = (v0.dot(v0), v0.dot(v1), v1.dot(v1), v2.dot(v0), v2.dot(v1));
        let den = d00 * d11 - d01 * d01;
        if !(den.abs() > 1.0e-18) {
            continue;
        }
        let u = (d11 * d20 - d01 * d21) / den;
        let v = (d00 * d21 - d01 * d20) / den;
        let slack = -1.0e-4;
        if u >= slack && v >= slack && u + v <= 1.0 - slack {
            best = Some((d, nu));
        }
    }
    best.map(|(_, n)| n)
}

/// The look of one frame: the default, then [`exposure_look`], then [`view_look`]. `ground` is the
/// render's ground flag (the raster ground quad exists only at upload, so the meter must be told).
pub fn frame_look(scene: &Scene3d, camera: &Camera, size: (u32, u32), lighting: &Lighting, ground: bool, meter: &mut Meter) -> FrameLook {
    let mut f = FrameLook::default();
    exposure_look(&mut f, scene, camera, size, lighting, ground, meter);
    view_look(&mut f, lighting);
    f
}

/// Exposure, tone map, ambient lux, the Lambert albedo and the sun's lux of a lit frame.
///
/// The sun's lux is the look's only while the frame has a sun (on and above the horizon), else 0;
/// the ambient is 0.25 of it under a sky, 0 without, and at night (no sun) the 0.02 display
/// ambient of the old look expressed in lux at the legacy 0.01 scale (6.2832 lx).
pub fn exposure_look(f: &mut FrameLook, scene: &Scene3d, camera: &Camera, size: (u32, u32), lighting: &Lighting, ground: bool, meter: &mut Meter) {
    let look = &lighting.look;
    f.tone_map = tone_code(look.tone_map);
    f.lambert = lighting.lambert.filter(|a| a.is_finite());
    let intensity = if look.sun.intensity.is_finite() { look.sun.intensity.max(0.0) as f32 } else { 0.0 };
    // The moon as the directional light is not the sun: `sun` is true only for a real sun.
    let sun = lighting.sun.is_some() && lighting.moon.is_none();
    let directional = lighting.directional_lux();
    f.sun_lux = directional;
    // An environment lights through its SH: the stand-in ambient is off, the meter adds the SH.
    let has_env = lighting.environment.as_ref().is_some_and(|e| e.is_valid());
    f.ambient_lux = match (sun, look.sky.on, lighting.moon.is_some()) {
        _ if has_env => 0.0,
        (true, true, _) => 0.25 * intensity,
        (true, false, _) => 0.0,
        // Moonlit nights meter the moon as a directional light; the sky's ambient term is not part of
        // the auto-exposure target, otherwise the moonlit ground comes out too bright and the EV100 is
        // too low compared with the acceptance check's 22.6 scale.
        (false, true, true) => 0.0,
        (false, _, _) => crate::lights::NIGHT_AMBIENT * std::f32::consts::PI / crate::lights::DEFAULT_EXPOSURE,
    };
    let legacy = legacy_exposure(lighting);
    let is_auto = look.exposure == ExposureSetting::Auto;
    // Meter the geometry once, exactly when an automatic exposure would meter today (no
    // legacy number, daylight or night metering); the stored result feeds both the regular
    // auto scale and the backdrop fallback, so no ray is cast twice.
    let geometry = if meters(lighting) { meter.log_average(scene, camera, size, lighting, ground, f) } else { None };
    let (scale, mode) = {
        // A backdrop-only frame (no geometry in view) meters the visible environment instead
        // of falling to the day exposure: auto, no legacy number, daylight, a visible and
        // valid environment and no geometry hit.
        let backdrop = if geometry.is_none() && is_auto && legacy.is_none() && daylight(lighting) {
            if let Some(e) = lighting.environment.as_deref().filter(|e| e.visible && e.is_valid()) {
                meter.backdrop_average(camera, size, e).map(backdrop_scale)
            } else {
                None
            }
        } else {
            None
        };
        match backdrop {
            Some(b) => (b, "auto"),
            None => exposure_scale(look, legacy, || geometry, daylight(lighting), lighting.meter_night),
        }
    };
    f.exposure = if scale.is_finite() && scale >= 0.0 { scale } else { crate::lights::DEFAULT_EXPOSURE };
    f.exposure_mode = mode;
}

/// The clip box of a look as `[min, max]` in drawing space; `None` without one or when a corner is
/// not finite (a hostile box clips nothing rather than everything).
pub fn look_clip(look: &cadcraft_doc::arch::Look) -> Option<[[f32; 3]; 2]> {
    let c = look.clip.as_ref()?;
    if !c.min.iter().chain(c.max.iter()).all(|v| v.is_finite()) {
        return None;
    }
    let f = |v: [f64; 3]| [v[0] as f32, v[1] as f32, v[2] as f32];
    Some([f(c.min), f(c.max)])
}

/// Clip box and near plane of the view: copied from the look (`Look::clip`, `Look::near_clip`). A
/// near clip outside (0, 1000] m is ignored. The Lambert override is `exposure_look`'s.
pub fn view_look(f: &mut FrameLook, lighting: &Lighting) {
    f.clip = look_clip(&lighting.look);
    f.near = lighting.look.near_clip.filter(|n| n.is_finite() && *n > 0.0 && *n <= 1000.0).map(|n| n as f32);
}

/// The environment's radiance SH (nine convolved coefficients) for a valid environment; `None`
/// when there is no environment or it is invalid. Shared by the interactive frame and the raster
/// Finalize so their environment illumination is identical.
pub fn env_sh(env: &crate::environment::Environment) -> Option<[[f32; 3]; 9]> {
    if !env.is_valid() {
        return None;
    }
    Some(crate::sh::convolve(&crate::sh::project(env)))
}

/// Copy the frame's look into one draw's block; `material` is the draw's mesh material name (the
/// ground quad's is `"ground"`).
pub fn fill_draw(p: &mut PbrUniform, f: &FrameLook, scene: &Scene3d, material: &str) {
    fill_exposure(p, f);
    fill_normal_map(p, f, scene, material);
    fill_clip(p, f);
}

/// Exposure, tone map, ambient lux, the sun's lux and the Lambert albedo into the draw. A frame
/// without a tone map (the unlit legacy look) and the keep-as-is styles (hidden-line, technical)
/// are left as they are. The sun's intensity is the frame's lux, never the look's directly: a frame
/// without a sun writes 0.
pub fn fill_exposure(p: &mut PbrUniform, f: &FrameLook) {
    if f.tone_map == 0 || p.style == STYLE_HIDDEN_LINE || p.style == STYLE_TECHNICAL {
        return;
    }
    p.tone_map = f.tone_map;
    p.exposure = f.exposure;
    p.ambient_lux = f.ambient_lux;
    p.sun_intensity = f.sun_lux;
    if let Some(a) = f.lambert {
        p.lambert_albedo = a;
        p.flags |= PBR_FLAG_LAMBERT;
    }
}

/// The draw's normal map layer and strength. A material (a [`crate::types::MaterialDef`] with a
/// `normal_texture`, or a finish with relief) whose map has a layer of the normal array
/// ([`crate::textures::normal_layer_for`]) writes `normal_layer` = layer + 1 and `normal_strength`
/// = its `normal_scale`; anything else writes 0 for both. The unlit legacy look (no tone map, the
/// frame's default look) and the keep-as-is styles (hidden-line, technical) draw flat, so
/// pre-phase-19 pictures do not change.
pub fn fill_normal_map(p: &mut PbrUniform, f: &FrameLook, scene: &Scene3d, material: &str) {
    let up = scene.materials.get(material).is_some_and(|d| d.normal_up);
    put_normal_map(p, f, crate::textures::normal_layer_for(scene, material).map(|(layer, strength)| (layer + 1, strength, up)));
}

/// The normal map `map` (its layer plus one, its strength, whether its green runs up) into the draw, or none.
fn put_normal_map(p: &mut PbrUniform, f: &FrameLook, map: Option<(u32, f32, bool)>) {
    let keep = f.tone_map == 0 || p.style == STYLE_HIDDEN_LINE || p.style == STYLE_TECHNICAL;
    match map.filter(|(layer, s, _)| !keep && *layer > 0 && s.is_finite()) {
        Some((layer, strength, up)) => {
            p.normal_layer = layer;
            p.normal_strength = strength;
            if up {
                p.flags |= PBR_FLAG_NORMAL_UP;
            }
        }
        None => {
            p.normal_layer = 0;
            p.normal_strength = 0.0;
        }
    }
}

/// [`fill_draw`] for draw `d`, which knows its normal map.
pub fn fill_look(p: &mut PbrUniform, f: &FrameLook, d: &crate::pipeline::Draw) {
    fill_exposure(p, f);
    put_normal_map(p, f, Some((d.normal, d.normal_strength, d.normal_up)));
    fill_clip(p, f);
}

/// The clip box and `PBR_FLAG_CLIP` into the draw; a frame without a clip leaves the block as it is.
pub fn fill_clip(p: &mut PbrUniform, f: &FrameLook) {
    if let Some([min, max]) = f.clip {
        p.flags |= PBR_FLAG_CLIP;
        p.clip_min = min;
        p.clip_max = max;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::camera::Orbit;
    use crate::light::Light;
    use crate::lit::{LitParams, frame_uniform};
    use crate::pipeline::{Draw, STYLE_SHADED};
    use crate::types::{ArchId, Mesh};

    use cadcraft_doc::arch::{ExposureSetting, ToneMap};
    use cadcraft_geom::Vec2;
    use std::sync::Arc;

    #[test]
    fn default_frame_look_changes_no_draw() {
        // The unlit frame's look is the default one, and filling it changes nothing.
        let scene = Scene3d::default();
        let look = FrameLook::default();
        let before = PbrUniform::new(&Light::DEFAULT, 1.0, &Draw::default(), STYLE_SHADED, [1.0, 2.0, 3.0]);
        let mut after = before;
        fill_draw(&mut after, &look, &scene, "wall");
        fill_draw(&mut after, &look, &scene, "ground");
        assert_eq!(bytemuck::bytes_of(&before), bytemuck::bytes_of(&after));
    }

    /// A 10 m square slab whose top face is at z = 0.
    fn plane() -> Scene3d {
        let mut m = Mesh::new("floor", ArchId(1));
        m.push_prism(&[Vec2::new(-5.0, -5.0), Vec2::new(5.0, -5.0), Vec2::new(5.0, 5.0), Vec2::new(-5.0, 5.0)], -0.1, 0.0);
        Scene3d { bounds: m.bounds(), meshes: vec![m], ..Default::default() }
    }

    /// Straight down at `target`, a metre above it.
    fn down_at(target: [f64; 3]) -> Camera {
        let mut o = Orbit::at_origin(0.0, 89.0, 1.0, 45.0);
        o.target = Vec3::new(target[0], target[1], target[2]);
        Camera::Orbit(o)
    }

    /// Sun straight overhead, 100 000 lx, no sky.
    fn overhead(albedo: Option<f32>) -> Lighting {
        let mut look = cadcraft_doc::arch::Look::default();
        look.sky.on = false;
        Lighting { sun: Some(Light { dir: [0.0, 0.0, 1.0], ..Light::DEFAULT }), look, lambert: albedo, meter_night: true, ..Lighting::default() }
    }

    #[test]
    fn meter_of_a_uniform_plane_is_its_luminance() {
        let scene = plane();
        let camera = down_at([0.0, 0.0, 0.0]);
        let mut meter = Meter::default();
        // Lambert albedo 0.5 under 100 000 lx: L = 0.5 / pi * 1e5.
        let lighting = overhead(Some(0.5));
        let f = frame_look(&scene, &camera, (64, 48), &lighting, false, &mut meter);
        let l = meter.log_average(&scene, &camera, (64, 48), &lighting, false, &f);
        assert!(l.is_some_and(|l| (l - 15_915.5).abs() < 15_915.5 * 0.01), "{l:?}");
        // Albedo 0.05 and 0.1 auto-expose to middle grey: 0.18 / L.
        for (albedo, want) in [(0.05, 1.131e-4), (0.1, 5.655e-5)] {
            let f = frame_look(&scene, &camera, (64, 48), &overhead(Some(albedo)), false, &mut meter);
            assert_eq!(f.exposure_mode, "auto");
            assert!((f.exposure - want).abs() < want * 0.03, "albedo {albedo}: {}", f.exposure);
        }
        // The material's own albedo when there is no override: the floor's luminance.
        let f = frame_look(&scene, &camera, (64, 48), &overhead(None), false, &mut meter);
        let own = crate::pathtrace::luminance(crate::pipeline::material_albedo("floor"));
        let l = meter.log_average(&scene, &camera, (64, 48), &overhead(None), false, &f);
        assert!(l.is_some_and(|l| (l - own / std::f32::consts::PI * 1.0e5).abs() < l * 0.01), "{l:?} for {own}");
        // A manual exposure never meters.
        let mut lighting = overhead(Some(0.5));
        lighting.look.exposure = ExposureSetting::Manual { ev100: 14.0 };
        let f = frame_look(&scene, &camera, (64, 48), &lighting, false, &mut meter);
        assert_eq!(f.exposure_mode, "manual");
        assert!((f.exposure - 5.086e-5).abs() < 1e-7, "{}", f.exposure);
        assert_eq!(f.tone_map, 1);
    }

    #[test]
    fn meter_sees_the_ground_quad() {
        // The ground quad is in no Scene3d: only the `ground` flag brings it. The camera looks at
        // open ground away from the one cube.
        let mut cube = Mesh::new("wall", ArchId(2));
        cube.push_prism(&[Vec2::new(10.0, 10.0), Vec2::new(11.0, 10.0), Vec2::new(11.0, 11.0), Vec2::new(10.0, 11.0)], 0.0, 1.0);
        let scene = Scene3d { bounds: cube.bounds(), meshes: vec![cube], ..Default::default() };
        let camera = down_at([12.0, 12.0, 0.0]);
        let lighting = overhead(Some(0.5));
        let mut meter = Meter::default();
        let f = frame_look(&scene, &camera, (64, 48), &lighting, true, &mut meter);
        let on = meter.log_average(&scene, &camera, (64, 48), &lighting, true, &f);
        assert!(on.is_some_and(|l| (l - 15_915.5).abs() < 15_915.5 * 0.01), "{on:?}");
        assert_eq!(meter.log_average(&scene, &camera, (64, 48), &lighting, false, &f), None, "no ground, nothing to meter");
        // With nothing hit the daylight scale is the day exposure.
        let f = frame_look(&scene, &camera, (64, 48), &lighting, false, &mut meter);
        assert_eq!(f.exposure, crate::pathtrace::DAY_EXPOSURE);
    }

    /// A window in the view does not set the exposure: what is behind it does.
    #[test]
    fn meter_looks_through_clear_glass() {
        let level = |material: &str, z: f32| {
            let mut m = Mesh::new(material, ArchId(1));
            m.positions = vec![[-50.0, -50.0, z], [50.0, -50.0, z], [50.0, 50.0, z], [-50.0, 50.0, z]].into();
            m.normals = vec![[0.0, 0.0, 1.0]; 4].into();
            m.uvs = vec![[0.0; 2]; 4].into();
            m.indices = vec![0, 1, 2, 0, 2, 3].into();
            m
        };
        let camera = Camera::Orbit(crate::camera::Orbit::at_origin(0.0, 80.0, 6.0, 45.0));
        let look = FrameLook { tone_map: 1, ambient_lux: 5.0e4, ..Default::default() };
        let metered = |glass: Option<&str>| {
            let mut meshes = vec![level("wall", 0.0)];
            meshes.extend(glass.map(|g| level(g, 1.0)));
            let scene = Scene3d { meshes, ..Default::default() };
            Meter::default().log_average(&scene, &camera, (64, 48), &Lighting::default(), false, &look).expect("a hit")
        };
        let open = metered(None);
        for glass in ["window-glass", "glass-shower"] {
            assert!((metered(Some(glass)) / open - 1.0).abs() < 1e-3, "{glass}: {} for {open}", metered(Some(glass)));
        }
        assert!(metered(Some("door")) < 0.8 * open);
    }

    #[test]
    fn meter_uses_sh_ambient() {
        // A plane under a uniform environment of radiance 1 (E = pi) and no sun: L = 0.5 / pi * pi.
        let scene = plane();
        let camera = down_at([0.0, 0.0, 0.0]);
        let env = crate::environment::Environment::uniform([1.0; 3], 32, 16);
        let mut look = cadcraft_doc::arch::Look::default();
        look.exposure = ExposureSetting::Auto;
        let lighting =
            Lighting { sun: None, look, lambert: Some(0.5), meter_night: true, environment: Some(std::sync::Arc::new(env)), ..Lighting::default() };
        let mut meter = Meter::default();
        let f = frame_look(&scene, &camera, (64, 48), &lighting, false, &mut meter);
        let l = meter.log_average(&scene, &camera, (64, 48), &lighting, false, &f);
        assert!(l.is_some_and(|l| (l - 0.5).abs() < 0.5 * 0.01), "{l:?}");
        assert_eq!(f.exposure_mode, "auto");
        assert!((f.exposure - 0.18 / 0.5).abs() < 0.36 * 0.03, "{}", f.exposure);
        assert_eq!(f.ambient_lux, 0.0, "the stand-in ambient is off under an environment");
    }

    #[test]
    fn fill_clip_box_and_flag() {
        use cadcraft_doc::arch::ClipBox;
        let scene = Scene3d::default();
        // The look's box and near reach the frame look.
        let mut lighting = Lighting::default();
        lighting.look.clip = Some(ClipBox { min: [-1.0, -2.0, -3.0], max: [4.0, 5.0, 2.0], ..Default::default() });
        lighting.look.near_clip = Some(0.75);
        let mut f = FrameLook::default();
        view_look(&mut f, &lighting);
        assert_eq!((f.clip, f.near), (Some([[-1.0, -2.0, -3.0], [4.0, 5.0, 2.0]]), Some(0.75)));
        let before = PbrUniform::new(&Light::DEFAULT, 1.0, &Draw::default(), STYLE_SHADED, [0.0; 3]);
        let mut p = before;
        fill_draw(&mut p, &f, &scene, "wall");
        assert_eq!(p.flags & PBR_FLAG_CLIP, PBR_FLAG_CLIP);
        assert_eq!((p.clip_min, p.clip_max), ([-1.0, -2.0, -3.0], [4.0, 5.0, 2.0]));
        // Hidden-line and technical draws are clipped too, and the Lambert bit is untouched.
        let mut h = PbrUniform::new(&Light::DEFAULT, 1.0, &Draw::default(), STYLE_HIDDEN_LINE, [0.0; 3]);
        fill_draw(&mut h, &f, &scene, "wall");
        assert_eq!(h.flags & PBR_FLAG_CLIP, PBR_FLAG_CLIP);
        assert_eq!(p.flags & PBR_FLAG_LAMBERT, 0);
        // No box: the draw is exactly as it was made.
        let mut none = FrameLook::default();
        lighting.look.clip = None;
        lighting.look.near_clip = None;
        view_look(&mut none, &lighting);
        assert_eq!((none.clip, none.near), (None, None));
        let mut q = before;
        fill_draw(&mut q, &none, &scene, "wall");
        assert_eq!(bytemuck::bytes_of(&before), bytemuck::bytes_of(&q));
        // Hostile values are ignored, never clamped.
        lighting.look.clip = Some(ClipBox { min: [f64::NAN, 0.0, 0.0], max: [1.0; 3], ..Default::default() });
        for near in [0.0, -1.0, f64::NAN, 1.0e6] {
            lighting.look.near_clip = Some(near);
            let mut g = FrameLook::default();
            view_look(&mut g, &lighting);
            assert_eq!((g.clip, g.near), (None, None), "near {near}");
        }
    }

    #[test]
    fn technical_and_hidden_line_not_exposed() {
        let scene = Scene3d::default();
        let mut look = FrameLook { tone_map: 1, exposure: 1.0e-4, ambient_lux: 5.0e4, sun_lux: 1.0e5, lambert: Some(0.5), ..Default::default() };
        look.exposure_mode = "auto";
        for style in [crate::pipeline::STYLE_TECHNICAL, crate::pipeline::STYLE_HIDDEN_LINE] {
            let before = PbrUniform::new(&Light::DEFAULT, 0.0, &Draw::default(), style, [0.0; 3]);
            let mut after = before;
            fill_draw(&mut after, &look, &scene, "wall");
            assert_eq!(bytemuck::bytes_of(&before), bytemuck::bytes_of(&after), "style {style}");
        }
        // A shaded draw takes the whole look, and a frame with no tone map takes nothing.
        let before = PbrUniform::new(&Light::DEFAULT, 1.0, &Draw::default(), STYLE_SHADED, [0.0; 3]);
        let mut p = before;
        fill_draw(&mut p, &look, &scene, "wall");
        assert_eq!((p.tone_map, p.exposure, p.ambient_lux, p.sun_intensity, p.lambert_albedo), (1, 1.0e-4, 5.0e4, 1.0e5, 0.5));
        assert_eq!(p.flags & crate::pipeline::PBR_FLAG_LAMBERT, crate::pipeline::PBR_FLAG_LAMBERT);
        look.tone_map = 0;
        let mut q = before;
        fill_draw(&mut q, &look, &scene, "wall");
        assert_eq!(bytemuck::bytes_of(&before), bytemuck::bytes_of(&q));
    }

    #[test]
    fn night_lit_frame_has_no_sun_term() {
        let scene = plane();
        let camera = down_at([0.0, 0.0, 0.0]);
        let mut meter = Meter::default();
        // A frame without a sun: the look's 100 000 lx sun never reaches the draw.
        let night = Lighting { sun: None, ..Lighting::default() };
        let f = frame_look(&scene, &camera, (64, 48), &night, false, &mut meter);
        assert_eq!(f.sun_lux, 0.0);
        assert_eq!(f.tone_map, 1);
        assert!((f.ambient_lux - std::f32::consts::TAU).abs() < 1e-3, "{}", f.ambient_lux);
        // A legacy night keeps the 0.01 scale: the old 0.02 ambient, not metered.
        assert_eq!(f.exposure, 0.01);
        assert_eq!(f.exposure_mode, "auto");
        let mut p = PbrUniform::new(&Light::DEFAULT, 1.0, &Draw::default(), STYLE_SHADED, [0.0; 3]);
        fill_draw(&mut p, &f, &scene, "floor");
        assert_eq!(p.sun_intensity, 0.0);
        assert!((p.ambient_lux * p.exposure - 0.0628).abs() < 1e-3);
        // A metered night (the pane): the same lux, a scale that lifts it, still no sun.
        let metered = Lighting { sun: None, lambert: Some(0.1), meter_night: true, ..Lighting::default() };
        let f = frame_look(&scene, &camera, (64, 48), &metered, false, &mut meter);
        assert_eq!(f.sun_lux, 0.0);
        assert!((f.exposure - 0.9).abs() < 0.9 * 0.03, "{}", f.exposure);
        // The day frame writes the look's sun.
        let f = frame_look(&scene, &camera, (64, 48), &Lighting::default(), false, &mut meter);
        assert_eq!((f.sun_lux, f.ambient_lux), (100_000.0, 25_000.0));
        // A hand-built fixed exposure is used as given.
        let fixed = Lighting { exposure: 0.25, ..Lighting::default() };
        let f = frame_look(&scene, &camera, (64, 48), &fixed, false, &mut meter);
        assert_eq!((f.exposure, f.exposure_mode), (0.25, "fixed"));
    }

    #[test]
    fn fill_normal_map_layer_and_strength() {
        use crate::types::MaterialDef;
        let physical = FrameLook { tone_map: 1, ..Default::default() };
        let mut scene = Scene3d::default();
        let mut image = cadcraft_doc::arch::ImageRgba::default();
        image.width = 2;
        image.height = 2;
        image.rgba = crate::textures::FLAT_NORMAL.repeat(4);
        scene.textures.insert("sym:x:normal".to_string(), image);
        scene
            .materials
            .insert("own".to_string(), MaterialDef { normal_texture: Some("sym:x:normal".to_string()), normal_scale: 0.5, ..Default::default() });
        scene.materials.insert("none".to_string(), MaterialDef::default());
        scene.materials.insert("missing".to_string(), MaterialDef { normal_texture: Some("gone:normal".to_string()), ..Default::default() });
        let base = PbrUniform::new(&Light::DEFAULT, 1.0, &Draw::default(), STYLE_SHADED, [0.0; 3]);
        let filled = |look: &FrameLook, material: &str| {
            let mut p = base;
            fill_draw(&mut p, look, &scene, material);
            (p.normal_layer, p.normal_strength)
        };
        // A def's own map: its layer after the finishes' + 1, its scale.
        assert_eq!(filled(&physical, "own"), (crate::textures::LAYERS + 1, 0.5));
        // A finish with relief: its own layer (siding 1, shingles 2, brick 3, wood 4) + 1, strength 1.
        assert_eq!(filled(&physical, "wall-brick"), (4, 1.0));
        assert_eq!(filled(&physical, "roof-shingles"), (3, 1.0));
        assert_eq!(filled(&physical, "deck"), (5, 1.0));
        // No map, a missing map, a plain material and the ground: zero.
        for m in ["none", "missing", "wall", "ground", "wall-paint"] {
            assert_eq!(filled(&physical, m), (0, 0.0), "{m}");
        }
        // The legacy look and the keep-as-is styles never take one.
        assert_eq!(filled(&FrameLook::default(), "wall-brick"), (0, 0.0));
        let mut technical = PbrUniform::new(&Light::DEFAULT, 0.0, &Draw::default(), crate::pipeline::STYLE_TECHNICAL, [0.0; 3]);
        fill_draw(&mut technical, &physical, &scene, "wall-brick");
        assert_eq!(technical.normal_layer, 0);
    }

    /// A material whose `normal_texture` names no map of the scene — an empty name, a key the scene
    /// does not hold, a key without the `:normal` suffix — draws flat in a physical frame: no layer,
    /// no strength. A key that does name a map still takes its own layer.
    #[test]
    fn a_normal_texture_that_names_nothing_draws_flat() {
        use crate::types::MaterialDef;
        let mut image = cadcraft_doc::arch::ImageRgba::default();
        image.width = 2;
        image.height = 2;
        image.rgba = crate::textures::FLAT_NORMAL.repeat(4);
        let mut scene = Scene3d::default();
        scene.textures.insert("own:normal".to_string(), image);
        for (name, key) in [("empty", ":normal"), ("missing", "gone:normal"), ("no-colon", "own")] {
            scene.materials.insert(name.to_string(), MaterialDef { normal_texture: Some(key.to_string()), ..Default::default() });
        }
        let physical = FrameLook { tone_map: 1, ..Default::default() };
        let base = PbrUniform::new(&Light::DEFAULT, 1.0, &Draw::default(), STYLE_SHADED, [0.0; 3]);
        let mut filled = |name: &str| {
            let mut p = base;
            fill_normal_map(&mut p, &physical, &scene, name);
            (p.normal_layer, p.normal_strength)
        };
        for name in ["empty", "missing", "no-colon"] {
            assert_eq!(filled(name), (0, 0.0), "{name} names no map");
        }
        // A key the scene holds takes the shader's layer after the finishes': the array layer plus
        // one, as `fill_normal_map` documents.
        scene.materials.insert("own".to_string(), MaterialDef { normal_texture: Some("own:normal".to_string()), ..Default::default() });
        let mut p = base;
        fill_normal_map(&mut p, &physical, &scene, "own");
        assert_eq!(p.normal_layer, crate::textures::LAYERS + 1);
    }

    /// Every built-in finish with relief writes its own normal-array layer in a physical frame; the
    /// ones without relief draw flat.
    #[test]
    fn every_finish_with_relief_writes_its_shader_layer() {
        use cadcraft_doc::arch::Finish;
        let physical = FrameLook { tone_map: 1, ..Default::default() };
        let scene = Scene3d::default();
        let base = PbrUniform::new(&Light::DEFAULT, 1.0, &Draw::default(), STYLE_SHADED, [0.0; 3]);
        for (i, finish) in Finish::ALL.iter().enumerate() {
            let mut p = base;
            fill_draw(&mut p, &physical, &scene, &format!("wall-{}", finish.name()));
            if crate::textures::has_relief(*finish) {
                assert_eq!((p.normal_layer, p.normal_strength), (i as u32 + 2, 1.0), "{}", finish.name());
            } else {
                assert_eq!((p.normal_layer, p.normal_strength), (0, 0.0), "{}", finish.name());
            }
        }
    }

    #[test]
    fn tone_map_follows_the_look() {
        let scene = Scene3d::default();
        let camera = Camera::Orbit(Orbit::at_origin(30.0, 30.0, 10.0, 45.0));
        let mut meter = Meter::default();
        for (t, code) in [(ToneMap::Aces, 1), (ToneMap::Hable, 2), (ToneMap::None, 3)] {
            let mut l = Lighting::default();
            l.look.tone_map = t;
            assert_eq!(frame_look(&scene, &camera, (64, 64), &l, true, &mut meter).tone_map, code);
        }
    }

    /// env_sh returns None for an invalid environment.
    #[test]
    fn env_sh_invalid_environment_returns_none() {
        let env = crate::environment::Environment::uniform([1.0; 3], 0, 0);
        assert!(!env.is_valid());
        assert!(env_sh(&env).is_none(), "invalid environment must give no SH");
    }

    /// A NaN exposure produces a finite frame exposure.
    #[test]
    fn frame_look_with_nan_exposure() {
        let scene = plane();
        let camera = down_at([0.0, 0.0, 0.0]);
        let mut meter = Meter::default();
        let lighting = Lighting { exposure: f32::NAN, ..Lighting::default() };
        let f = frame_look(&scene, &camera, (64, 48), &lighting, false, &mut meter);
        assert!(f.exposure.is_finite(), "exposure must be finite: {}", f.exposure);
    }

    /// Metering an empty scene (no meshes, no ground) returns None.
    #[test]
    fn meter_with_empty_scene() {
        let scene = Scene3d::default();
        let camera = Camera::Orbit(Orbit::at_origin(0.0, 89.0, 5.0, 45.0));
        let mut meter = Meter::default();
        let lighting = Lighting::default();
        let f = frame_look(&scene, &camera, (64, 48), &lighting, false, &mut meter);
        let l = meter.log_average(&scene, &camera, (64, 48), &lighting, false, &f);
        assert!(l.is_none(), "empty scene must meter to None");
    }

    /// A camera one metre below the target, pitched up at it.
    fn up_at(target: [f64; 3]) -> Camera {
        let mut o = Orbit::at_origin(0.0, -89.0, 1.0, 45.0);
        o.target = Vec3::new(target[0], target[1], target[2]);
        Camera::Orbit(o)
    }

    /// A valid uniform environment of the given radiance, visible.
    fn uniform_env(v: f32) -> crate::environment::Environment {
        let mut e = crate::environment::Environment::uniform([v, v, v], 32, 16);
        e.visible = true;
        e
    }

    /// A visible uniform environment, light only.
    fn light_only_env(v: f32) -> crate::environment::Environment {
        let mut e = crate::environment::Environment::uniform([v, v, v], 32, 16);
        e.visible = false;
        e
    }

    #[test]
    fn a_backdrop_only_frame_meters_the_visible_environment() {
        let scene = Scene3d::default();
        let camera = up_at([0.0, 0.0, 0.0]);
        let env = uniform_env(2.0);
        let lighting = Lighting { environment: Some(Arc::new(env)), ..Lighting::default() };
        let mut meter = Meter::default();
        let f = frame_look(&scene, &camera, (64, 48), &lighting, false, &mut meter);
        let got = f.exposure;
        assert!((got - 0.09).abs() < 1e-5, "auto exposure of a 2-nit backdrop: {got:?}");
        assert_eq!(f.exposure_mode, "auto");
    }

    #[test]
    fn a_light_only_environment_is_not_metered_as_backdrop() {
        let scene = Scene3d::default();
        let camera = up_at([0.0, 0.0, 0.0]);
        let env = light_only_env(2.0);
        let lighting = Lighting { environment: Some(Arc::new(env)), ..Lighting::default() };
        let mut meter = Meter::default();
        let f = frame_look(&scene, &camera, (64, 48), &lighting, false, &mut meter);
        let got = f.exposure;
        assert_eq!(got, crate::pathtrace::DAY_EXPOSURE, "light-only env must keep the day exposure: {got}");
    }

    #[test]
    fn a_night_backdrop_keeps_the_old_scale() {
        let scene = Scene3d::default();
        let camera = up_at([0.0, 0.0, 0.0]);
        let mut env = uniform_env(2.0);
        env.daylight = false;
        let lighting = Lighting { sun: None, meter_night: true, environment: Some(Arc::new(env)), ..Lighting::default() };
        let mut meter = Meter::default();
        let f = frame_look(&scene, &camera, (64, 48), &lighting, false, &mut meter);
        let got = f.exposure;
        assert_eq!(got, crate::pathtrace::NIGHT_EXPOSURE, "night backdrop must keep the night exposure: {got}");
    }

    #[test]
    fn geometry_in_view_keeps_the_geometry_metering() {
        let mut cube = Mesh::new("wall", ArchId(2));
        cube.push_prism(&[Vec2::new(10.0, 10.0), Vec2::new(11.0, 10.0), Vec2::new(11.0, 11.0), Vec2::new(10.0, 11.0)], 0.0, 1.0);
        let scene = Scene3d { bounds: cube.bounds(), meshes: vec![cube], ..Default::default() };
        let camera = down_at([12.0, 12.0, 0.0]);
        let base = overhead(Some(0.5));
        let mut env = uniform_env(1.0);
        let mut env_look = base.look.clone();
        let env_lighting = Lighting { environment: Some(Arc::new(env)), ..base.clone() };
        let mut meter = Meter::default();
        let without = frame_look(&scene, &camera, (64, 48), &base, true, &mut meter);
        let with = frame_look(&scene, &camera, (64, 48), &env_lighting, true, &mut meter);
        let (w, w2) = (without.exposure, with.exposure);
        assert!((w - w2).abs() < 0.01 * w.abs(), "geometry hit must dominate: {w} vs {w2}");
        assert_eq!((without.exposure_mode, with.exposure_mode), ("auto", "auto"));
    }

    /// backdrop_average returns None for an invalid environment (zero width or height).
    #[test]
    fn backdrop_average_returns_none_for_invalid_environment() {
        let meter = Meter::default();
        let camera = Camera::Orbit(Orbit::at_origin(0.0, 0.0, 5.0, 45.0));
        let env = crate::environment::Environment::uniform([1.0; 3], 0, 0);
        assert!(!env.is_valid(), "environment with zero size must be invalid");
        assert!(meter.backdrop_average(&camera, (64, 48), &env).is_none(), "invalid environment must give None");
    }

    /// backdrop_average returns None when the environment has zero luminance in all directions.
    #[test]
    fn backdrop_average_returns_none_for_zero_luminance_environment() {
        let meter = Meter::default();
        let camera = Camera::Orbit(Orbit::at_origin(0.0, 0.0, 5.0, 45.0));
        let env = crate::environment::Environment::uniform([0.0; 3], 32, 16);
        assert!(env.is_valid(), "zero-value environment must still be valid");
        assert!(meter.backdrop_average(&camera, (64, 48), &env).is_none(), "zero luminance must give None");
    }

    /// backdrop_average does not ray-trace against geometry: the result is the same
    /// whether the scene is empty or full of meshes.
    #[test]
    fn backdrop_average_is_independent_of_scene_geometry() {
        let meter = Meter::default();
        let camera = Camera::Orbit(Orbit::at_origin(0.0, 0.0, 5.0, 45.0));
        let env = uniform_env(2.0);

        let avg_empty = meter.backdrop_average(&camera, (64, 48), &env);

        let mut cube = Mesh::new("wall", ArchId(2));
        cube.push_prism(&[Vec2::new(10.0, 10.0), Vec2::new(11.0, 10.0), Vec2::new(11.0, 11.0), Vec2::new(10.0, 11.0)], 0.0, 1.0);
        let _cube_scene = Scene3d { bounds: cube.bounds(), meshes: vec![cube], ..Default::default() };
        let avg_cube = meter.backdrop_average(&camera, (64, 48), &env);

        assert_eq!(avg_empty, avg_cube, "backdrop_average must not depend on scene geometry");
        assert!(avg_empty.is_some(), "expected some average");
    }

    /// For a uniform environment, looking up and looking down give the same average
    /// (the environment is isotropic).
    #[test]
    fn backdrop_average_is_isotropic_for_uniform_environment() {
        let meter = Meter::default();
        let env = uniform_env(2.0);

        let up = up_at([0.0, 0.0, 0.0]);
        let down = down_at([0.0, 0.0, 0.0]);

        let avg_up = meter.backdrop_average(&up, (64, 48), &env);
        let avg_down = meter.backdrop_average(&down, (64, 48), &env);

        assert!(avg_up.is_some(), "looking up must yield an average");
        assert!(avg_down.is_some(), "looking down must yield an average");
        assert!((avg_up.unwrap() - avg_down.unwrap()).abs() < 1e-6, "uniform env should be isotropic");
    }

    /// look_clip accepts extreme but finite values and rejects any non-finite corner.
    #[test]
    fn look_clip_extreme_finite_values() {
        use cadcraft_doc::arch::ClipBox;
        // Extreme finite values pass through
        let big = ClipBox { min: [-1e15, -1e15, -1e15], max: [1e15, 1e15, 1e15], ..Default::default() };
        let clip = look_clip(&cadcraft_doc::arch::Look { clip: Some(big), ..Default::default() });
        assert!(clip.is_some(), "extreme finite clip must be accepted");
        let [min, max] = clip.unwrap();
        assert_eq!(min, [-1e15 as f32, -1e15 as f32, -1e15 as f32]);
        assert_eq!(max, [1e15 as f32, 1e15 as f32, 1e15 as f32]);

        // One NaN corner rejects the whole box
        let nan_min = ClipBox { min: [f64::NAN, 0.0, 0.0], max: [1.0, 1.0, 1.0], ..Default::default() };
        assert!(look_clip(&cadcraft_doc::arch::Look { clip: Some(nan_min), ..Default::default() }).is_none());

        // One infinite corner rejects the whole box
        let inf_max = ClipBox { min: [0.0, 0.0, 0.0], max: [1.0, f64::INFINITY, 1.0], ..Default::default() };
        assert!(look_clip(&cadcraft_doc::arch::Look { clip: Some(inf_max), ..Default::default() }).is_none());
    }

    /// view_look accepts near_clip at the boundaries: > 0.0 and <= 1000.0.
    #[test]
    fn view_look_near_clip_boundaries() {
        let mut lighting = Lighting::default();
        // Exactly 0.0 is rejected
        lighting.look.near_clip = Some(0.0);
        let mut f = FrameLook::default();
        view_look(&mut f, &lighting);
        assert_eq!(f.near, None, "near_clip 0.0 must be rejected");

        // Just above 0.0 is accepted
        lighting.look.near_clip = Some(0.001);
        view_look(&mut f, &lighting);
        assert_eq!(f.near, Some(0.001), "near_clip 0.001 must be accepted");

        // Exactly 1000.0 is accepted (<= boundary)
        lighting.look.near_clip = Some(1000.0);
        view_look(&mut f, &lighting);
        assert_eq!(f.near, Some(1000.0), "near_clip 1000.0 must be accepted");

        // Just above 1000.0 is rejected
        lighting.look.near_clip = Some(1000.001);
        view_look(&mut f, &lighting);
        assert_eq!(f.near, None, "near_clip 1000.001 must be rejected");
    }

    /// A clip box with min > max in one axis is still accepted (the box is used as given; the
    /// shader's `any(wpos < min) || any(wpos > max)` discards everything in that axis, which is
    /// the same as clipping away the whole scene — not a crash, not a clamp).
    #[test]
    fn look_clip_inverted_axis_is_accepted() {
        use cadcraft_doc::arch::ClipBox;
        let inverted = ClipBox { min: [0.0, 0.0, 5.0], max: [10.0, 10.0, 1.0], ..Default::default() };
        let clip = look_clip(&cadcraft_doc::arch::Look { clip: Some(inverted), ..Default::default() });
        assert!(clip.is_some(), "an inverted box is not rejected, it clips everything in that axis");
        let [min, max] = clip.unwrap();
        assert_eq!(min[2], 5.0);
        assert_eq!(max[2], 1.0);
    }

    /// A clip box with all-zero extent (a point) is accepted; the shader discards everything
    /// except the single point on the box's faces.
    #[test]
    fn look_clip_zero_extent_is_accepted() {
        use cadcraft_doc::arch::ClipBox;
        let point = ClipBox { min: [1.0, 2.0, 3.0], max: [1.0, 2.0, 3.0], ..Default::default() };
        let clip = look_clip(&cadcraft_doc::arch::Look { clip: Some(point), ..Default::default() });
        assert!(clip.is_some());
        let [min, max] = clip.unwrap();
        assert_eq!((min, max), ([1.0, 2.0, 3.0], [1.0, 2.0, 3.0]));
    }

    /// `fill_clip` on a frame with no clip box leaves the draw's flags, clip_min and clip_max
    /// exactly as `PbrUniform::new` made them (the default look is unchanged).
    #[test]
    fn fill_clip_without_box_leaves_draw_unchanged() {
        let scene = Scene3d::default();
        let before = PbrUniform::new(&Light::DEFAULT, 1.0, &Draw::default(), STYLE_SHADED, [0.0; 3]);
        let mut after = before;
        let f = FrameLook::default();
        fill_clip(&mut after, &f);
        assert_eq!(bytemuck::bytes_of(&before), bytemuck::bytes_of(&after));
    }

    /// `fill_clip` with a clip box sets the flag and the box even when the frame's tone_map is 0
    /// (the unlit legacy look): the clip is a view property, not an exposure one, so hidden-line
    /// and technical draws are clipped too.
    #[test]
    fn fill_clip_applies_to_hidden_line_and_technical() {
        use cadcraft_doc::arch::ClipBox;
        let scene = Scene3d::default();
        let mut lighting = Lighting::default();
        lighting.look.clip = Some(ClipBox { min: [-1.0, -2.0, -3.0], max: [4.0, 5.0, 2.0], ..Default::default() });
        let mut f = FrameLook::default();
        view_look(&mut f, &lighting);
        assert!(f.clip.is_some());
        // A hidden-line draw takes the clip flag and box.
        let before = PbrUniform::new(&Light::DEFAULT, 1.0, &Draw::default(), STYLE_HIDDEN_LINE, [0.0; 3]);
        let mut after = before;
        fill_clip(&mut after, &f);
        assert_eq!(after.flags & PBR_FLAG_CLIP, PBR_FLAG_CLIP);
        assert_eq!((after.clip_min, after.clip_max), ([-1.0, -2.0, -3.0], [4.0, 5.0, 2.0]));
        // A technical draw too.
        let before_t = PbrUniform::new(&Light::DEFAULT, 1.0, &Draw::default(), STYLE_TECHNICAL, [0.0; 3]);
        let mut after_t = before_t;
        fill_clip(&mut after_t, &f);
        assert_eq!(after_t.flags & PBR_FLAG_CLIP, PBR_FLAG_CLIP);
        assert_eq!((after_t.clip_min, after_t.clip_max), ([-1.0, -2.0, -3.0], [4.0, 5.0, 2.0]));
    }

    /// `view_look` with a near_clip of exactly f32::MIN_POSITIVE (the smallest positive normal)
    /// is accepted; a denormal or negative is rejected.
    #[test]
    fn view_look_near_clip_smallest_positive() {
        let mut lighting = Lighting::default();
        lighting.look.near_clip = Some(f64::from(f32::MIN_POSITIVE));
        let mut f = FrameLook::default();
        view_look(&mut f, &lighting);
        assert!(f.near.is_some(), "the smallest positive normal is accepted");
        lighting.look.near_clip = Some(-f64::from(f32::MIN_POSITIVE));
        view_look(&mut f, &lighting);
        assert_eq!(f.near, None, "a negative near clip is rejected");
    }

    /// A clip box whose corners are at the f32 extremes is accepted (finite), and `fill_clip`
    /// writes them without clamping.
    #[test]
    fn look_clip_f32_extremes_are_written() {
        use cadcraft_doc::arch::ClipBox;
        let big =
            ClipBox { min: [-f64::from(f32::MAX), -f64::from(f32::MAX), -f64::from(f32::MAX)], max: [f64::from(f32::MAX); 3], ..Default::default() };
        let clip = look_clip(&cadcraft_doc::arch::Look { clip: Some(big), ..Default::default() });
        assert!(clip.is_some());
        let [min, max] = clip.unwrap();
        assert_eq!(min[0], -f32::MAX);
        assert_eq!(max[0], f32::MAX);
    }

    /// Metering respects the frame's clip box: hits outside it are skipped.
    #[test]
    fn meter_respects_clip_box() {
        // A plane with a clip box that excludes half of it: only the inside half is metered.
        let scene = plane();
        let camera = down_at([0.0, 0.0, 0.0]);
        let mut meter = Meter::default();
        let lighting = overhead(Some(0.5));
        // No clip: meter the whole plane.
        let f_no_clip = frame_look(&scene, &camera, (64, 48), &lighting, false, &mut meter);
        let l_full = meter.log_average(&scene, &camera, (64, 48), &lighting, false, &f_no_clip);
        assert!(l_full.is_some(), "full plane meters");
        // Clip to x < 0: only the left half is metered. The plane is symmetric, so the result is the same.
        let mut lighting_clip = lighting.clone();
        lighting_clip.look.clip = Some(cadcraft_doc::arch::ClipBox { min: [-5.0, -5.0, -1.0], max: [0.0, 5.0, 1.0], ..Default::default() });
        let f_clip = frame_look(&scene, &camera, (64, 48), &lighting_clip, false, &mut meter);
        let l_clip = meter.log_average(&scene, &camera, (64, 48), &lighting_clip, false, &f_clip);
        assert!(l_clip.is_some(), "clipped plane meters");
        // The clip box excludes x > 0, so hits at x > 0 are skipped. The plane spans -5..5, so
        // roughly half the rays hit inside the box. The luminance is the same (uniform plane),
        // but the count differs. Verify the clip is applied by checking a box that excludes everything.
        let mut lighting_none = lighting.clone();
        lighting_none.look.clip = Some(cadcraft_doc::arch::ClipBox { min: [10.0, 10.0, 10.0], max: [20.0, 20.0, 20.0], ..Default::default() });
        let f_none = frame_look(&scene, &camera, (64, 48), &lighting_none, false, &mut meter);
        let l_none = meter.log_average(&scene, &camera, (64, 48), &lighting_none, false, &f_none);
        assert!(l_none.is_none(), "a clip box excluding all geometry meters nothing");
    }

    /// frame_uniform with atlas_size = 0 writes 0.0 for the atlas size word.
    #[test]
    fn frame_uniform_atlas_size_zero() {
        let bytes = frame_uniform(None, &LitParams::default(), 0);
        let word = |at: usize| f32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]]);
        assert_eq!(word(92), 0.0, "atlas size 0 is written as 0.0");
    }

    /// frame_uniform with a huge atlas_size writes it as f32 (may lose precision but stays finite).
    #[test]
    fn frame_uniform_atlas_size_huge() {
        let bytes = frame_uniform(None, &LitParams::default(), u32::MAX);
        let word = |at: usize| f32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]]);
        let v = word(92);
        assert!(v.is_finite(), "huge atlas size must stay finite: {v}");
        assert!(v > 0.0, "huge atlas size is positive: {v}");
    }

    /// A moonlit night frames the moon: its lux, no sky ambient, and it is not daylight.
    #[test]
    fn moonlit_frame_lights_with_the_moon_alone() {
        let scene = plane();
        let camera = down_at([0.0, 0.0, 0.0]);
        let mut meter = Meter::default();
        let mut look = cadcraft_doc::arch::Look::default();
        look.sky.on = true;
        look.sun.intensity = 100_000.0;
        let lighting = Lighting { sun: None, moon: Some(([0.0, 0.0, 1.0], 0.25)), look, ..Lighting::default() };
        let f = frame_look(&scene, &camera, (64, 48), &lighting, false, &mut meter);
        assert_eq!(f.sun_lux, 0.25, "the moon's lux, never the look's 100 000: {}", f.sun_lux);
        assert_eq!(f.ambient_lux, 0.0, "a moonlit sky adds no stand-in ambient");
        assert!(!daylight(&lighting), "a moonlit night is not daylight");
        assert_eq!(f.exposure_mode, "auto");
        let mut p = PbrUniform::new(&Light::DEFAULT, 1.0, &Draw::default(), STYLE_SHADED, [0.0; 3]);
        fill_exposure(&mut p, &f);
        assert_eq!(p.sun_intensity, 0.25, "the draw lights with the moon");
    }

    /// The operator's first correction, pinned: `exposure_look` adds no ambient floor of its own on
    /// a moonlit night (phase-19 check 03_sky meters one at exposure 22.6 and counts its stars).
    /// The stand-in night ambient belongs to a frame with no sky, and never to a moonlit one.
    #[test]
    fn a_moonlit_frame_adds_no_ambient_floor() {
        let scene = plane();
        let camera = down_at([0.0, 0.0, 0.0]);
        let mut look = cadcraft_doc::arch::Look::default();
        look.sky.on = true;
        let moonlit = Lighting { sun: None, moon: Some(([0.0, 0.0, 1.0], 0.25)), meter_night: true, look, ..Lighting::default() };
        let mut meter = Meter::default();
        let f = frame_look(&scene, &camera, (64, 48), &moonlit, false, &mut meter);
        assert_eq!(f.ambient_lux, 0.0, "a moonlit night keeps the meter, never a floor");
        assert!(f.exposure.is_finite() && f.exposure > 0.0, "{}", f.exposure);
        // The same frame with the sky off is the old display ambient, unchanged.
        let mut skyless = cadcraft_doc::arch::Look::default();
        skyless.sky.on = false;
        let want = crate::lights::NIGHT_AMBIENT * std::f32::consts::PI / crate::lights::DEFAULT_EXPOSURE;
        let g = frame_look(
            &scene,
            &camera,
            (64, 48),
            &Lighting { sun: None, meter_night: false, look: skyless, ..Lighting::default() },
            false,
            &mut meter,
        );
        assert!(g.ambient_lux > 0.0);
        assert!((g.ambient_lux - want).abs() < want * 1.0e-3, "{} vs {want}", g.ambient_lux);
    }

    /// A moonlit frame's draw lights with the moon's lux alone: the look's sun intensity never
    /// reaches the draw, and the ambient the frame writes stays finite.
    #[test]
    fn the_moon_lights_the_draw_and_nothing_else() {
        let scene = Scene3d::default();
        let camera = Camera::Orbit(Orbit::at_origin(0.0, 0.0, 5.0, 45.0));
        let mut meter = Meter::default();
        let mut look = cadcraft_doc::arch::Look::default();
        look.sky.on = true;
        look.sun.intensity = 100_000.0;
        let lighting = Lighting { sun: None, moon: Some(([0.0, 0.0, 1.0], 0.25)), look, ..Lighting::default() };
        let f = frame_look(&scene, &camera, (32, 24), &lighting, false, &mut meter);
        assert!((f.sun_lux - 0.25).abs() < 1e-6, "the moon's lux, not the look's: {}", f.sun_lux);
        let mut p = PbrUniform::new(&Light::DEFAULT, 1.0, &Draw::default(), STYLE_SHADED, [0.0; 3]);
        fill_exposure(&mut p, &f);
        assert!((p.sun_intensity - 0.25).abs() < 1e-6, "{}", p.sun_intensity);
        assert!(p.ambient_lux.is_finite() && p.exposure.is_finite() && (p.ambient_lux * p.exposure).is_finite());
    }

    /// fill_draw with a FrameLook that has tone_map = 0 but a clip box: the clip is applied even
    /// though exposure is not (the clip is a view property).
    #[test]
    fn fill_draw_applies_clip_without_tone_map() {
        use cadcraft_doc::arch::ClipBox;
        let scene = Scene3d::default();
        let mut lighting = Lighting::default();
        lighting.look.clip = Some(ClipBox { min: [-1.0, -2.0, -3.0], max: [4.0, 5.0, 2.0], ..Default::default() });
        let mut f = FrameLook::default();
        // tone_map = 0 (the default), but clip is set.
        view_look(&mut f, &lighting);
        assert_eq!(f.tone_map, 0);
        assert!(f.clip.is_some());
        let before = PbrUniform::new(&Light::DEFAULT, 1.0, &Draw::default(), STYLE_SHADED, [0.0; 3]);
        let mut after = before;
        fill_draw(&mut after, &f, &scene, "wall");
        // The clip flag and box are set even though tone_map is 0.
        assert_eq!(after.flags & PBR_FLAG_CLIP, PBR_FLAG_CLIP);
        assert_eq!((after.clip_min, after.clip_max), ([-1.0, -2.0, -3.0], [4.0, 5.0, 2.0]));
        // Exposure fields are untouched (tone_map == 0 skips fill_exposure).
        assert_eq!(after.tone_map, 0);
        assert_eq!(after.exposure, 0.0);
    }

    /// The draw's `normal_strength` is the material's `normal_scale` exactly as given (a finite
    /// value, however large or small, is never clamped: decision 12), and one that is not finite
    /// writes no layer and no strength rather than a NaN into the uniform block.
    #[test]
    fn a_hostile_normal_scale_reaches_the_draw_or_nothing() {
        use crate::types::MaterialDef;
        let mut image = cadcraft_doc::arch::ImageRgba::default();
        image.width = 2;
        image.height = 2;
        image.rgba = crate::textures::FLAT_NORMAL.repeat(4);
        let mut scene = Scene3d::default();
        scene.textures.insert("sym:x:normal".to_string(), image);
        let base = PbrUniform::new(&Light::DEFAULT, 1.0, &Draw::default(), STYLE_SHADED, [0.0; 3]);
        let physical = FrameLook { tone_map: 1, ..Default::default() };
        let mut filled = |scale: f32| {
            scene.materials.insert(
                "own".to_string(),
                MaterialDef { normal_texture: Some("sym:x:normal".to_string()), normal_scale: scale, ..Default::default() },
            );
            let mut p = base;
            fill_draw(&mut p, &physical, &scene, "own");
            (p.normal_layer, p.normal_strength)
        };
        // A huge finite scale is written as given, on the layer after the phase-13 ones.
        let huge = 1.0e30f32;
        assert_eq!(filled(huge), (crate::textures::LAYERS + 1, huge));
        // A negative scale is written as given too (it inverts the perturbation, never crashes).
        assert_eq!(filled(-2.0), (crate::textures::LAYERS + 1, -2.0));
        // A scale that is not finite writes nothing: no layer, no strength.
        assert_eq!(filled(f32::NAN), (0, 0.0));
        assert_eq!(filled(f32::NEG_INFINITY), (0, 0.0));
        assert_eq!(filled(f32::INFINITY), (0, 0.0));
    }
}
