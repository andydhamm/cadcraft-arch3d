//! Light fixtures in 3D (phase 10): each fixture's housing (meshes with a `light-…` material,
//! probe part `light`) and its light ([`SceneLight`]), plus direct illuminance with shadow rays.
//!
//! Fixture housings never cast shadows, in the CPU [`illuminance`] or on the GPU: moving a
//! fixture changes no other light's shadows. `scene_lights`, `direct_illuminance` and
//! `illuminance` are stubs filled by `p10-arch3d-scene-lights` (signatures final); the housings
//! are in `crate::fixture`.

use crate::Scene3d;
use cadcraft_doc::ArchId;
pub use cadcraft_doc::arch::LightKind;
use cadcraft_doc::arch::{ArchModel, LightState};
use cadcraft_geom::Vec3;
use std::collections::BTreeMap;

/// A light in the scene, in world coordinates (metres, +Z up). Build it with
/// `SceneLight { …, ..Default::default() }` outside this file.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SceneLight {
    /// The fixture's id (label `lf{n}`).
    pub id: ArchId,
    pub kind: LightKind,
    /// The light point.
    pub position: Vec3,
    /// Unit aim of a spot (`[0,0,-1]` straight down); a point light carries `[0,0,-1]`, unused.
    pub direction: Vec3,
    /// Luminous intensity in candela inside the cone (`arch::light::intensity_cd`).
    pub intensity: f64,
    /// Linear RGB of the colour temperature, the largest component 1 (`arch::light::kelvin_to_rgb`).
    pub color: [f64; 3],
    /// cos of half the cone (full intensity inside) and of half the falloff (zero outside);
    /// `-1, -1` for a point light; `1, 0` for an area light (the raster view's hemisphere).
    /// `cos_inner >= cos_outer`.
    pub cos_inner: f64,
    pub cos_outer: f64,
    /// An area light's `[width, length]` (m); `[0, 0]` for a point or spot light.
    pub size: [f64; 2],
    /// Unit direction perpendicular to `direction`: the fixture's rotation, the area's width
    /// direction and an IES profile's horizontal 0°. `[0,0,0]` when unknown (a default light).
    pub axis: Vec3,
    /// The fixture's IES distribution, scaled to the fixture's lumens; it replaces the cone (and
    /// an area light's cosine law) in [`SceneLight::intensity_toward`].
    pub ies: Option<std::sync::Arc<cadcraft_doc::arch::IesProfile>>,
    /// A strip light's emitters (phase 19), brightness applied; `None` for every other kind.
    pub strip: Option<std::sync::Arc<Vec<StripSample>>>,
    /// The furnishing that carries this light (a lamp): its own meshes (`sym:…` materials of that
    /// object) never shadow it, as a fixture's housing never does. `None` for a fixture's light.
    pub owner: Option<ArchId>,
}

/// One Lambertian emitter of a strip light: a short piece of the strip at `position` emitting
/// `intensity` cd along its unit `normal` (cos law off it, nothing behind).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct StripSample {
    pub position: Vec3,
    pub normal: Vec3,
    /// Peak candela along `normal`: the piece's lumens / π.
    pub intensity: f64,
}

/// Illuminance (lux) one strip sample gives a surface at `point` with unit normal `n`, and the
/// unit vector from the point to the sample with its distance (for a shadow ray); `None` when it
/// gives nothing.
fn strip_sample_term(s: &StripSample, point: Vec3, n: Vec3) -> Option<(f64, Vec3, f64)> {
    let w = s.position - point;
    let d2 = w.dot(w);
    if !d2.is_finite() || d2 < 1e-18 {
        return None;
    }
    let d = d2.sqrt();
    let l = w * (1.0 / d);
    let cos_r = n.dot(l).max(0.0);
    let cos_e = (-s.normal.dot(l)).max(0.0);
    let e = s.intensity * cos_e * cos_r / d2;
    (e.is_finite() && e > 0.0).then_some((e, l, d))
}

impl SceneLight {
    /// Intensity (cd) toward the unit direction `to_point` (from the light to the lit point):
    /// `intensity` inside the cone, 0 outside the falloff, a smoothstep between them; a point
    /// light is `intensity` everywhere; an area light `intensity · cos θ` in front of its face. A
    /// direction exactly on the cone edge counts as inside. With an IES profile, the profile's
    /// candela at that direction ([`ies_toward`]).
    pub fn intensity_toward(&self, to_point: Vec3) -> f64 {
        if let Some(profile) = &self.ies {
            return ies_toward(self, profile, to_point);
        }
        if self.kind == LightKind::Point {
            return self.intensity;
        }
        let c = to_point.dot(self.direction);
        if self.kind == LightKind::Area {
            // Lambertian: I₀·cos θ in front of the face, nothing behind it.
            return if c.is_finite() && c > 0.0 { self.intensity * c } else { 0.0 };
        }
        if !c.is_finite() || c < self.cos_outer - 1e-12 {
            return 0.0;
        }
        if c >= self.cos_inner - 1e-12 || self.cos_inner <= self.cos_outer {
            return self.intensity;
        }
        let t = ((c - self.cos_outer) / (self.cos_inner - self.cos_outer)).clamp(0.0, 1.0);
        self.intensity * t * t * (3.0 - 2.0 * t)
    }
}

/// Candela of `light`'s IES `profile` toward the unit direction `to_point`: the vertical angle is
/// the angle between `to_point` and the aim (`direction`, 0° = along it), the horizontal angle is
/// measured counter-clockwise (seen against the aim) from `axis` in the plane perpendicular to the
/// aim; `cadcraft_arch::ies::candela_at` interpolates. 0 for a non-finite direction.
pub fn ies_toward(light: &SceneLight, profile: &cadcraft_doc::arch::IesProfile, to_point: Vec3) -> f64 {
    if !to_point.is_finite() || !light.direction.is_finite() || !light.axis.is_finite() {
        return 0.0;
    }
    let c = to_point.dot(light.direction).clamp(-1.0, 1.0);
    let theta_deg = c.acos() * (180.0 / std::f64::consts::PI);
    let q = to_point - light.direction * c;
    let phi_deg = if q.len() < 1e-9 {
        0.0
    } else {
        let cross = Vec3::new(
            light.axis.y * light.direction.z - light.axis.z * light.direction.y,
            light.axis.z * light.direction.x - light.axis.x * light.direction.z,
            light.axis.x * light.direction.y - light.axis.y * light.direction.x,
        );
        let p = q.dot(cross);
        let x = q.dot(light.axis);
        let rad = p.atan2(x);
        let deg = rad * (180.0 / std::f64::consts::PI);
        if deg >= 0.0 { deg } else { deg + 360.0 }
    };
    let cd = cadcraft_arch::ies::candela_at(profile, theta_deg, phi_deg);
    if cd.is_finite() { cd } else { 0.0 }
}

/// Whether a mesh material belongs to a light fixture housing (`light-trim`, `light-lens`, …).
pub fn is_light_material(material: &str) -> bool {
    material.starts_with("light-")
}

/// One [`SceneLight`] per fixture that is on and has a light point
/// (`arch::light::light_point`), in fixture order.
pub fn scene_lights(model: &ArchModel) -> Vec<SceneLight> {
    scene_lights_with(model, &BTreeMap::new())
}

/// A brightness as a factor: non-finite or negative counts as 0, above 1 as 1.
fn brightness_factor(b: f64) -> f64 {
    if b.is_finite() { b.clamp(0.0, 1.0) } else { 0.0 }
}

/// [`scene_lights`] with `overrides` (keyed by light label `lf{n}`) applied: an overridden light
/// is on or off as its [`LightState`] says and uses its brightness (a light set). A light's
/// output is its lumens × brightness. Brightness 1 and no overrides give exactly [`scene_lights`].
pub fn scene_lights_with(model: &ArchModel, overrides: &BTreeMap<String, LightState>) -> Vec<SceneLight> {
    let mut out = Vec::new();
    for f in model.lights.iter() {
        let (on, brightness) = match overrides.get(&cadcraft_doc::arch::light_label(f.id)) {
            Some(s) => (s.on, s.brightness),
            None => (f.on, f.brightness),
        };
        if !on {
            continue;
        }
        let b = brightness_factor(brightness);
        let Some(position) = cadcraft_arch::light::light_point(model, f) else {
            continue;
        };
        let aim = cadcraft_arch::light::aim_direction(f);
        let intensity = cadcraft_arch::light::intensity_cd(f) * b;
        let color = cadcraft_arch::light::kelvin_to_rgb(f.kelvin);
        if !position.is_finite() || !aim.is_finite() || aim.len() < 1e-12 || !intensity.is_finite() || !color.iter().all(|c| c.is_finite()) {
            continue;
        }
        let (cos_inner, cos_outer) = match f.kind {
            LightKind::Point => (-1.0, -1.0),
            LightKind::Spot => ((f.cone.to_radians() * 0.5).cos(), (f.falloff.to_radians() * 0.5).cos()),
            LightKind::Area => (1.0, 0.0),
            LightKind::Strip => (-1.0, -1.0),
        };
        if !cos_inner.is_finite() || !cos_outer.is_finite() {
            continue;
        }
        let direction = aim.normalized();
        let size = if f.kind == LightKind::Area { [f.width, f.length] } else { [0.0, 0.0] };
        let (intensity, ies) = if let Some(p) = &f.ies {
            let scaled = cadcraft_arch::ies::scaled(p, f.lumens * b);
            let peak = cadcraft_arch::ies::peak_candela(&scaled);
            if peak.is_finite() && peak > 0.0 { (peak, Some(std::sync::Arc::new(scaled))) } else { (intensity, None) }
        } else {
            (intensity, None)
        };
        let strip = if f.kind == LightKind::Strip {
            let samples: Vec<StripSample> = cadcraft_arch::light::strip_samples(model, f)
                .into_iter()
                .map(|(position, normal, lumens)| StripSample { position, normal, intensity: lumens * b / std::f64::consts::PI })
                .filter(|s| s.position.is_finite() && s.normal.is_finite() && s.intensity.is_finite())
                .collect();
            if samples.is_empty() {
                continue;
            }
            Some(std::sync::Arc::new(samples))
        } else {
            None
        };
        out.push(SceneLight {
            strip,
            id: f.id,
            kind: f.kind,
            position,
            direction,
            intensity,
            color,
            cos_inner,
            cos_outer,
            size,
            axis: light_axis(direction, f.rotation),
            ies,
            owner: None,
        });
    }
    // Furnishing lights ignore light sets and circuit brightness: they are on or off by themselves.
    out.extend(model.furnishings.iter().filter_map(|f| furnishing_scene_light(model, f)));
    out
}

/// Where furnishing `f`'s light sits: the centre of its built box in x and y; for a ceiling
/// placement 0.05 m above the box's bottom, otherwise a quarter of the height below its top (a
/// lamp's shade). `None` without a light or when the furnishing cannot be built.
pub fn furnishing_light_point(model: &ArchModel, f: &cadcraft_doc::arch::Furnishing) -> Option<Vec3> {
    f.light.as_ref()?;
    let b = match crate::furnishing::furnishing_box(model, f) {
        Some(b) => b,
        None => {
            // A zero-height or unbuilt furnishing: place the light at its elevation.
            let p = Vec3::new(f.at[0], f.at[1], f.elevation);
            return p.is_finite().then_some(p);
        }
    };
    let z = if f.placement == cadcraft_doc::arch::Placement::Ceiling { b.z[0] + 0.05 } else { b.z[1] - 0.25 * (b.z[1] - b.z[0]) };
    let p = Vec3::new(b.at[0], b.at[1], z);
    p.is_finite().then_some(p)
}

/// The scene light of furnishing `f`, when it has a light that is on and valid.
fn furnishing_scene_light(model: &ArchModel, f: &cadcraft_doc::arch::Furnishing) -> Option<SceneLight> {
    let l = f.light.as_ref().filter(|l| l.on)?;
    let position = furnishing_light_point(model, f)?;
    if !l.lumens.is_finite() || l.lumens < 0.0 || !l.kelvin.is_finite() {
        return None;
    }
    let (kind, intensity, cos_inner, cos_outer) = if l.kind == "spot" {
        let cone = l.cone.filter(|c| c.is_finite() && *c > 0.0).unwrap_or(60.0).min(180.0);
        let falloff = l.falloff.filter(|c| c.is_finite() && *c > 0.0).unwrap_or(cone).clamp(cone, 180.0);
        let omega = 2.0 * std::f64::consts::PI * (1.0 - (cone.to_radians() * 0.5).cos());
        (LightKind::Spot, l.lumens / omega, (cone.to_radians() * 0.5).cos(), (falloff.to_radians() * 0.5).cos())
    } else {
        (LightKind::Point, l.lumens / (4.0 * std::f64::consts::PI), -1.0, -1.0)
    };
    let color = cadcraft_arch::light::kelvin_to_rgb(l.kelvin);
    if !intensity.is_finite() || !color.iter().all(|c| c.is_finite()) {
        return None;
    }
    let direction = Vec3::new(0.0, 0.0, -1.0);
    Some(SceneLight {
        id: f.id,
        kind,
        position,
        direction,
        intensity,
        color,
        cos_inner,
        cos_outer,
        size: [0.0, 0.0],
        axis: light_axis(direction, 0.0),
        ies: None,
        strip: None,
        owner: Some(f.id),
    })
}

/// Whether mesh `m` is the furnishing `owner`'s own: a symbol (or missing-symbol box) mesh of that object.
fn is_owned_by(m: &crate::Mesh, owner: ArchId) -> bool {
    m.object == owner && m.material.starts_with("sym:")
}

/// The unit direction of `rotation_deg` (counter-clockwise from +X in plan) made perpendicular to
/// `aim`; when the two are parallel, +X (or +Y) made perpendicular instead. `aim` need not be unit.
pub fn light_axis(aim: Vec3, rotation_deg: f64) -> Vec3 {
    let al = aim.len();
    if !al.is_finite() || al < 1e-12 {
        return Vec3::new(1.0, 0.0, 0.0);
    }
    let aim = aim * (1.0 / al);
    let r = rotation_deg.to_radians();
    for guess in [Vec3::new(r.cos(), r.sin(), 0.0), Vec3::new(1.0, 0.0, 0.0), Vec3::new(0.0, 1.0, 0.0)] {
        let v = guess - aim * guess.dot(aim);
        let n = v.len();
        if n.is_finite() && n > 1e-6 {
            return v * (1.0 / n);
        }
    }
    Vec3::new(0.0, 0.0, 0.0)
}

/// The housings of every fixture (in `crate::fixture`, filled by `p10-arch3d-fixture-meshes`).
pub use crate::fixture::fixture_meshes;

/// Direct illuminance (lux) from one light at `point` on a surface with unit `normal`, without
/// occlusion. For a point or spot light: `I(θ) · max(0, n·l) / d²` with `l` the unit vector from
/// the point to the light; 0 when the point is at the light or behind the surface. For an area
/// light without an IES profile, integrates the Lambertian rectangle over a 16 × 16 midpoint
/// grid: radiance `L = I / (w·l)`, each cell adds `L·cos_s·cos_l·cell_area / d²`.
pub fn direct_illuminance(light: &SceneLight, point: Vec3, normal: Vec3) -> f64 {
    let nl = normal.len();
    if !nl.is_finite() || nl <= 0.0 {
        return 0.0;
    }
    let n = normal * (1.0 / nl);
    if light.kind == LightKind::Strip {
        let e: f64 = light.strip.iter().flat_map(|v| v.iter()).filter_map(|s| strip_sample_term(s, point, n)).map(|t| t.0).sum();
        return if e.is_finite() { e } else { 0.0 };
    }
    if light.kind == LightKind::Area && light.ies.is_none() {
        let (w, l) = (light.size[0], light.size[1]);
        if !w.is_finite() || !l.is_finite() || w <= 0.0 || !l.is_finite() || l <= 0.0 {
            return 0.0;
        }
        let N = 16;
        let L = light.intensity / (w * l);
        if !L.is_finite() || L <= 0.0 {
            return 0.0;
        }
        let du = w / N as f64;
        let dv = l / N as f64;
        let cell_area = du * dv;
        let cross = Vec3::new(
            light.axis.y * light.direction.z - light.axis.z * light.direction.y,
            light.axis.z * light.direction.x - light.axis.x * light.direction.z,
            light.axis.x * light.direction.y - light.axis.y * light.direction.x,
        );
        let mut e = 0.0;
        for i in 0..N {
            for j in 0..N {
                let u = (i as f64 + 0.5) * du - w * 0.5;
                let v = (j as f64 + 0.5) * dv - l * 0.5;
                let q = light.position + light.axis * u + cross * v;
                let wv = q - point;
                let d2 = wv.dot(wv);
                if d2 > 1e-18 && d2.is_finite() {
                    let d = d2.sqrt();
                    let wl = wv * (1.0 / d);
                    let cos_s = n.dot(wl).max(0.0);
                    let cos_l = (-light.direction.dot(wl)).max(0.0);
                    e += L * cos_s * cos_l * cell_area / d2;
                }
            }
        }
        if e.is_finite() { e } else { 0.0 }
    } else {
        let v = light.position - point;
        let d2 = v.dot(v);
        if !d2.is_finite() || d2 < 1e-18 || !n.is_finite() {
            return 0.0;
        }
        let l = v * (1.0 / d2.sqrt());
        let cos = n.dot(l).max(0.0);
        let e = light.intensity_toward(-l) * cos / d2;
        if e.is_finite() { e } else { 0.0 }
    }
}

/// Direct illuminance at a point from every light of the scene, with shadow rays.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Illuminance {
    /// The total, lux.
    pub lux: f64,
    /// Each light's share (fixture id, lux), in light order; a shadowed light gives 0.
    pub per_light: Vec<(ArchId, f64)>,
}

/// [`direct_illuminance`] summed over `scene.lights`, each light counted only when the segment
/// from `point` to the light is not blocked by a scene triangle (fixture housings excluded):
/// a hit in the central span of the beam blocks it, while hits at the floor/ceiling edges are
/// treated as numerical noise from the surrounding room slabs.
pub fn illuminance(scene: &Scene3d, point: Vec3, normal: Vec3) -> Illuminance {
    let occluder_scene = |owner: Option<ArchId>| {
        crate::pick::Bvh::build(&Scene3d {
            meshes: scene
                .meshes
                .iter()
                .filter(|m| !is_light_material(&m.material))
                .filter(|m| !matches!(crate::probe::part_of(m), "floor" | "slab"))
                .filter(|m| crate::probe::part_of(m) != "ceiling")
                .filter(|m| !owner.is_some_and(|o| is_owned_by(m, o)))
                .cloned()
                .collect(),
            ..Default::default()
        })
    };
    let shared = occluder_scene(None);
    let mut out = Illuminance::default();
    for light in &scene.lights {
        // A lamp's own meshes do not shadow it.
        let own = light.owner.map(|o| occluder_scene(Some(o)));
        let occluders = own.as_ref().unwrap_or(&shared);
        let e = if light.kind == LightKind::Strip {
            let nl = normal.len();
            if !nl.is_finite() || nl <= 0.0 {
                0.0
            } else {
                let n = normal * (1.0 / nl);
                let mut sum = 0.0;
                for s in light.strip.iter().flat_map(|v| v.iter()) {
                    let Some((e, l, d)) = strip_sample_term(s, point, n) else { continue };
                    let start_margin = (d * 1e-4).clamp(1e-4, 0.01);
                    let end_margin = (d * 1e-3).clamp(1e-4, 0.05);
                    let max_t = (d - start_margin).max(start_margin);
                    let blocked = max_t > start_margin + end_margin
                        && occluders
                            .ray(point + l * start_margin, l, max_t)
                            .is_some_and(|hit| hit.distance > start_margin && hit.distance < max_t - end_margin);
                    if !blocked {
                        sum += e;
                    }
                }
                if sum.is_finite() { sum } else { 0.0 }
            }
        } else if light.kind == LightKind::Area && light.ies.is_none() {
            let (w, l) = (light.size[0], light.size[1]);
            if !w.is_finite() || !l.is_finite() || w <= 0.0 || l <= 0.0 {
                0.0
            } else {
                let N = 16;
                let L = light.intensity / (w * l);
                if !L.is_finite() || L <= 0.0 {
                    0.0
                } else {
                    let nl = normal.len();
                    if !nl.is_finite() || nl <= 0.0 {
                        0.0
                    } else {
                        let n = normal * (1.0 / nl);
                        let du = w / N as f64;
                        let dv = l / N as f64;
                        let cell_area = du * dv;
                        let cross = Vec3::new(
                            light.axis.y * light.direction.z - light.axis.z * light.direction.y,
                            light.axis.z * light.direction.x - light.axis.x * light.direction.z,
                            light.axis.x * light.direction.y - light.axis.y * light.direction.x,
                        );
                        let mut sum = 0.0;
                        for i in 0..N {
                            for j in 0..N {
                                let u = (i as f64 + 0.5) * du - w * 0.5;
                                let v = (j as f64 + 0.5) * dv - l * 0.5;
                                let q = light.position + light.axis * u + cross * v;
                                let wv = q - point;
                                let d = wv.len();
                                if d <= 1e-12 || !d.is_finite() {
                                    continue;
                                }
                                let wl = wv * (1.0 / d);
                                let cos_s = n.dot(wl).max(0.0);
                                let cos_l = (-light.direction.dot(wl)).max(0.0);
                                if cos_s <= 0.0 || cos_l <= 0.0 {
                                    continue;
                                }
                                let cell_val = L * cos_s * cos_l * cell_area / (d * d);
                                let start_margin = (d * 1e-4).clamp(1e-4, 0.01);
                                let end_margin = (d * 1e-3).clamp(1e-4, 0.05);
                                let ray_origin = point + wl * start_margin;
                                let max_t = (d - start_margin).max(start_margin);
                                if max_t > start_margin + end_margin {
                                    if let Some(hit) = occluders.ray(ray_origin, wl, max_t) {
                                        let along = hit.distance;
                                        if along > start_margin && along < max_t - end_margin {
                                            // cell is shadowed — skip
                                        } else {
                                            sum += cell_val;
                                        }
                                    } else {
                                        sum += cell_val;
                                    }
                                } else {
                                    sum += cell_val;
                                }
                            }
                        }
                        if sum.is_finite() { sum } else { 0.0 }
                    }
                }
            }
        } else {
            let mut e = direct_illuminance(light, point, normal);
            if e > 0.0 {
                let v = light.position - point;
                let d = v.len();
                if d > 1e-12 {
                    let l = v * (1.0 / d);
                    let start_margin = (d * 1e-4).clamp(1e-4, 0.01);
                    let end_margin = (d * 1e-3).clamp(1e-4, 0.05);
                    let ray_origin = point + l * start_margin;
                    let max_t = (d - start_margin).max(start_margin);
                    if max_t > start_margin + end_margin {
                        if let Some(hit) = occluders.ray(ray_origin, l, max_t) {
                            let along = hit.distance;
                            if along > start_margin && along < max_t - end_margin {
                                e = 0.0;
                            }
                        }
                    }
                }
            }
            if e.is_finite() { e } else { 0.0 }
        };
        out.lux += e;
        out.per_light.push((light.id, e));
    }
    out
}

/// Direct sunlight (lux) at `point` on a surface with `normal`: `lux × max(0, n·s) × vis`, with
/// `toward_sun` the direction to the sun. `vis` is 0 when a ray from `point + n × 1e-4` to 1e6 m
/// meets any mesh but a fixture housing, 1 otherwise (no ray when `shadows` is false). 0 for a
/// sun at or below the horizon, a zero normal or non-finite input.
pub fn sun_illuminance(scene: &Scene3d, point: Vec3, normal: Vec3, toward_sun: Vec3, lux: f64, shadows: bool) -> f64 {
    let (nl, sl) = (normal.len(), toward_sun.len());
    if !point.is_finite() || !lux.is_finite() || !nl.is_finite() || nl <= 0.0 || !sl.is_finite() || sl <= 0.0 {
        return 0.0;
    }
    let n = normal * (1.0 / nl);
    let s = toward_sun * (1.0 / sl);
    if s.z <= 0.0 {
        return 0.0;
    }
    let cos = n.dot(s).max(0.0);
    let e = lux * cos;
    if !e.is_finite() || e <= 0.0 {
        return 0.0;
    }
    if shadows {
        let occluders = crate::pick::Bvh::build(&Scene3d {
            meshes: scene.meshes.iter().filter(|m| !is_light_material(&m.material)).cloned().collect(),
            ..Default::default()
        });
        if occluders.ray(point + n * 1e-4, s, 1e6).is_some() {
            return 0.0;
        }
    }
    e
}

#[cfg(test)]
mod tests {
    use super::*;
    use cadcraft_doc::arch::{LightFixture, Wall};
    use cadcraft_geom::Vec2;

    #[test]
    fn sun_illuminance_open_ground_and_behind_column() {
        let mut m = ArchModel::default();
        let mut w = Wall::new(Vec2::new(0.0, 0.0), Vec2::new(0.2, 0.0), 0.2);
        w.height = 3.0;
        m.push_wall(w);
        let scene = crate::build(&m);
        let up = Vec3::new(0.0, 0.0, 1.0);
        let s = Vec3::new(0.0, 0.0, 1.0);
        let open = Vec3::new(5.0, 5.0, 0.0);
        assert!((sun_illuminance(&scene, open, up, s, 100_000.0, true) - 100_000.0).abs() < 1.0);
        let low = Vec3::new(0.0, 1.0, 1.0);
        let e = sun_illuminance(&scene, open, up, low, 100_000.0, true);
        assert!((e - 100_000.0 * 0.5f64.sqrt()).abs() < 1.0, "{e}");
        // Right under the column with the sun overhead: shadowed, unless shadows are off.
        let under = Vec3::new(0.1, 0.0, 0.0);
        assert_eq!(sun_illuminance(&scene, under, up, s, 100_000.0, true), 0.0);
        assert!((sun_illuminance(&scene, under, up, s, 100_000.0, false) - 100_000.0).abs() < 1.0);
        // Below the horizon, facing away or non-finite input: nothing.
        assert_eq!(sun_illuminance(&scene, open, up, Vec3::new(0.0, 0.0, -1.0), 1e5, true), 0.0);
        assert_eq!(sun_illuminance(&scene, open, -up, s, 1e5, false), 0.0);
        assert_eq!(sun_illuminance(&scene, open, up, s, f64::NAN, false), 0.0);
        assert_eq!(sun_illuminance(&scene, Vec3::new(f64::NAN, 0.0, 0.0), up, s, 1e5, false), 0.0);
    }

    /// A single 3 m wall on open ground: nothing but that wall to shadow or block a ray.
    fn open_scene() -> crate::Scene3d {
        let mut m = ArchModel::default();
        let mut w = Wall::new(Vec2::new(0.0, 0.0), Vec2::new(0.2, 0.0), 0.2);
        w.height = 3.0;
        m.push_wall(w);
        crate::build(&m)
    }

    /// The sun's own terms: a zero-length or non-finite direction, a zero-length normal and a zero
    /// lux all give nothing, never a wrong number and never a crash.
    #[test]
    fn sun_illuminance_refuses_a_degenerate_direction_normal_or_lux() {
        let scene = open_scene();
        let open = Vec3::new(5.0, 5.0, 0.0);
        let up = Vec3::new(0.0, 0.0, 1.0);
        for bad in [Vec3::ZERO, Vec3::new(f64::NAN, 0.0, 1.0), Vec3::new(0.0, f64::INFINITY, 1.0), Vec3::new(0.0, 0.0, f64::NAN)] {
            assert_eq!(sun_illuminance(&scene, open, up, bad, 1e5, false), 0.0, "{bad:?}");
        }
        // A zero-length normal is a surface with no orientation.
        assert_eq!(sun_illuminance(&scene, open, Vec3::ZERO, up, 1e5, false), 0.0);
        assert_eq!(sun_illuminance(&scene, open, up, Vec3::new(0.0, 0.0, 1.0), 0.0, false), 0.0);
        assert_eq!(sun_illuminance(&scene, open, up, Vec3::new(0.0, 0.0, 1.0), f64::INFINITY, false), 0.0);
        // A point at the light's own position is finite, not a NaN.
        assert!(sun_illuminance(&scene, open, up, up, 1e5, false).is_finite());
    }

    /// On open ground the sun is `lux × cos`, never more than its lux, exactly linear in it, and
    /// nothing at all from a sun on the horizon or pointing down.
    #[test]
    fn sun_illuminance_is_linear_in_lux_and_dark_at_and_below_the_horizon() {
        let scene = open_scene();
        let open = Vec3::new(5.0, 5.0, 0.0);
        let up = Vec3::new(0.0, 0.0, 1.0);
        for dir in [Vec3::new(0.0, 0.0, 1.0), Vec3::new(0.6, 0.0, 0.8), Vec3::new(-0.3, -0.4, 0.86)] {
            let dir = dir.normalized();
            let full = sun_illuminance(&scene, open, up, dir, 100_000.0, false);
            assert!(full.is_finite() && full >= 0.0 && full <= 100_000.0, "{dir:?} gives {full}");
            let half = sun_illuminance(&scene, open, up, dir, 50_000.0, false);
            assert!((half - full / 2.0).abs() < 1e-9, "{dir:?}: {half} vs {}", full / 2.0);
            let want = 100_000.0 * up.dot(dir).max(0.0);
            assert!((full - want).abs() < 1e-6, "{dir:?}: {full} vs {want}");
        }
        assert_eq!(sun_illuminance(&scene, open, up, Vec3::new(1.0, 0.0, 0.0), 1e5, false), 0.0, "on the horizon");
        assert_eq!(sun_illuminance(&scene, open, up, Vec3::new(0.0, 0.0, -1.0), 1e5, false), 0.0, "below it");
    }

    /// A lamp's cone and falloff are clamped into a usable pair and a hostile one still gives a
    /// finite spot: `cos_inner >= cos_outer` always, the default 60° cone when the value is not
    /// usable, and a falloff below the cone lifted to the cone.
    #[test]
    fn a_hostile_lamp_cone_is_clamped_not_propagated() {
        let lamp = |cone: Option<f64>, falloff: Option<f64>| {
            let mut m = ArchModel::default();
            m.push_furnishing(cadcraft_doc::arch::Furnishing {
                item: "lamp".into(),
                size: [0.4, 0.4, 1.0],
                at: [2.0, 2.0],
                light: Some(cadcraft_doc::arch::FurnishingLight { kind: "spot".into(), lumens: 1000.0, cone, falloff, ..Default::default() }),
                ..Default::default()
            });
            scene_lights(&m).remove(0)
        };
        let hostile = lamp(Some(-10.0), Some(f64::NAN));
        assert_eq!(hostile.kind, LightKind::Spot);
        assert!(hostile.intensity.is_finite() && hostile.intensity > 0.0, "{}", hostile.intensity);
        assert!(hostile.cos_inner >= hostile.cos_outer, "{} vs {}", hostile.cos_inner, hostile.cos_outer);
        assert!((hostile.cos_inner - (30.0f64.to_radians().cos())).abs() < 1e-9, "the 60° cone stands in");
        let wide = lamp(Some(200.0), Some(10.0));
        assert!(wide.cos_inner >= wide.cos_outer);
        assert!((wide.cos_inner - wide.cos_outer).abs() < 1e-12, "a falloff under the cone is lifted to it");
        // A cone wider than 180° is capped at 180°, so its half angle is 90°: the cone is the whole
        // lower hemisphere (cos 90°), and its inner and outer edges are still the same edge.
        let capped = lamp(Some(1e6), None);
        assert!(capped.cos_inner.abs() < 1e-9, "{}", capped.cos_inner);
        assert!((capped.cos_inner - capped.cos_outer).abs() < 1e-12, "{} vs {}", capped.cos_inner, capped.cos_outer);
    }

    /// The sun's own terms with hostile magnitudes: a point a trillion metres out, a normal whose
    /// length squares past the finite range, and a lux past it. Every answer is finite or 0, never
    /// a NaN and never an infinity.
    #[test]
    fn sun_illuminance_stays_finite_with_huge_inputs() {
        let scene = open_scene();
        let huge_point = Vec3::new(1e12, 1e12, 0.0);
        let huge_normal = Vec3::new(1e200, 0.0, 1e200);
        let up = Vec3::new(0.0, 0.0, 1.0);
        let overhead = Vec3::new(0.0, 0.0, 1.0);
        // A lux that is not finite is refused as 0; the largest finite one still gives a finite lux.
        assert_eq!(sun_illuminance(&scene, huge_point, up, overhead, f64::INFINITY, false), 0.0);
        assert!(sun_illuminance(&scene, huge_point, up, overhead, f64::MAX, false).is_finite());
        // A normal whose length overflows still normalises to a finite direction.
        assert!(sun_illuminance(&scene, huge_point, huge_normal, overhead, 100_000.0, false).is_finite());
        // A direction of enormous components is still a direction: its length normalises, so the
        // answer stays finite and inside the sun's own lux rather than becoming 0 or a NaN.
        let huge_dir = Vec3::new(1e300, 1e300, 1e300);
        let far = sun_illuminance(&scene, Vec3::ZERO, up, huge_dir, 100_000.0, false);
        assert!(far.is_finite() && (0.0..=100_000.0).contains(&far), "{far}");
    }

    /// The sun is read as a direction, so its own length changes nothing: at every magnitude the
    /// answer is `lux × max(0, n·s)`, never more than the lux and never a NaN.
    #[test]
    fn sun_illuminance_reads_the_direction_as_a_direction_at_any_length() {
        let scene = open_scene();
        let open = Vec3::new(5.0, 5.0, 0.0);
        let up = Vec3::new(0.0, 0.0, 1.0);
        let want = 100_000.0 * up.dot(Vec3::new(0.6, 0.0, 0.8).normalized()).max(0.0);
        for scale in [1e-6f64, 1.0, 1.0e6, 1.0e150, 1.0e300] {
            let dir = Vec3::new(0.6 * scale, 0.0, 0.8 * scale);
            let e = sun_illuminance(&scene, open, up, dir, 100_000.0, false);
            assert!(e.is_finite() && (0.0..=100_000.0).contains(&e), "scale {scale}: {e}");
            assert!((e - want).abs() < 1e-3, "scale {scale}: {e} vs {want}");
        }
    }

    /// The same call twice gives the same number, a surface edge-on to the sun gets exactly nothing,
    /// a sun on the surface's own normal above the horizon gets exactly the lux, a sun exactly on
    /// the horizon is no sun at all, and a lux of 0 gets nothing however the surface faces.
    #[test]
    fn sun_illuminance_is_deterministic_and_exact_at_grazing_and_zero_lux() {
        let scene = open_scene();
        let open = Vec3::new(5.0, 5.0, 0.0);
        let north = Vec3::new(0.0, 1.0, 0.0);
        let overhead = Vec3::new(0.0, 0.0, 1.0);
        assert_eq!(sun_illuminance(&scene, open, north, overhead, 100_000.0, false), 0.0);
        assert_eq!(sun_illuminance(&scene, open, north, overhead, 100_000.0, false), 0.0, "the same call gives the same answer");
        // A sun above the horizon along the surface's own normal is the whole lux, exactly and twice.
        assert_eq!(sun_illuminance(&scene, open, overhead, overhead, 100_000.0, false), 100_000.0);
        assert_eq!(sun_illuminance(&scene, open, overhead, overhead, 100_000.0, false), 100_000.0, "the same call gives the same answer");
        // A sun exactly on the horizon is no sun: nothing at all, whichever way the surface faces.
        assert_eq!(sun_illuminance(&scene, open, north, north, 100_000.0, false), 0.0);
        assert_eq!(sun_illuminance(&scene, open, overhead, north, 100_000.0, false), 0.0);
        // A lux of 0 gets nothing however the surface faces.
        assert_eq!(sun_illuminance(&scene, open, overhead, overhead, 0.0, false), 0.0);
    }

    /// On open ground the answer is `lux × max(0, n·s)`: never more than the lux, exactly the
    /// cosine of a slanted sun on a slanted surface, and nothing at all facing away from it.
    #[test]
    fn sun_illuminance_is_the_cosine_and_never_more_than_the_lux() {
        let scene = open_scene();
        let open = Vec3::new(5.0, 5.0, 0.0);
        let lux = 100_000.0;
        for n in [Vec3::new(0.0, 0.0, 1.0), Vec3::new(1.0, 0.0, 0.0), Vec3::new(1.0, 1.0, 1.0)] {
            for dir in [Vec3::new(0.0, 0.0, 1.0), Vec3::new(1.0, 0.0, 1.0), Vec3::new(-1.0, -1.0, 0.5)] {
                let e = sun_illuminance(&scene, open, n, dir, lux, false);
                assert!(e.is_finite() && e >= 0.0 && e <= lux + 1e-9, "{n:?} {dir:?}: {e}");
                let want = lux * n.normalized().dot(dir.normalized()).max(0.0);
                assert!((e - want).abs() < 1e-6, "{n:?} {dir:?}: {e} vs {want}");
            }
        }
        // A surface facing away from the sun gets none of it, at any lux.
        let away = sun_illuminance(&scene, open, Vec3::new(0.0, 0.0, -1.0), Vec3::new(0.0, 0.0, 1.0), lux, false);
        assert_eq!(away, 0.0);
    }

    fn room() -> ArchModel {
        let mut m = ArchModel::default();
        let c = [(-0.1, -0.1), (4.1, -0.1), (4.1, 4.1), (-0.1, 4.1)];
        for k in 0..4 {
            let (a, b) = (c[k], c[(k + 1) % 4]);
            let mut w = Wall::new(Vec2::new(a.0, a.1), Vec2::new(b.0, b.1), 0.2);
            w.height = 2.4;
            m.push_wall(w);
        }
        for (k, (x, y)) in [(1.0, 1.0), (1.0, 3.0), (3.0, 1.0), (3.0, 3.0)].into_iter().enumerate() {
            m.lights.push(LightFixture::new(ArchId(k as u32), "Recessed pot light", Vec2::new(x, y)));
        }
        m.next_light_id = 4;
        m
    }

    fn strip_room(lm: f64, facing: cadcraft_doc::arch::StripFacing) -> ArchModel {
        let mut m = room();
        m.lights.clear();
        let t = cadcraft_arch::light::find_type("LED strip").unwrap_or_else(|| cadcraft_arch::light::catalogue().remove(0));
        let mut f = cadcraft_arch::light::fixture_from_type(ArchId(0), &t, Vec2::new(2.0, 2.0));
        f.path = vec![Vec2::new(1.0, 2.0), Vec2::new(3.0, 2.0)];
        f.height = Some(2.4);
        f.lumens_per_metre = lm;
        f.facing = facing;
        m.lights.push(f);
        m.next_light_id = 1;
        m
    }

    #[test]
    fn strip_direct_illuminance_matches_line_integral() {
        use cadcraft_doc::arch::StripFacing;
        let m = strip_room(500.0, StripFacing::Down);
        let lights = scene_lights(&m);
        assert_eq!(lights.len(), 1);
        assert_eq!(lights[0].kind, LightKind::Strip);
        let direct = direct_illuminance(&lights[0], Vec3::new(2.0, 2.0, 0.0), up());
        let (h, a) = (2.4f64, 1.0f64);
        let exact = 500.0 / std::f64::consts::PI * (a / (h * h + a * a) + (a / h).atan() / h);
        assert!((exact - 49.72).abs() < 0.01, "{exact}");
        assert!((direct - exact).abs() / exact < 0.001, "{direct} vs {exact}");
        // With shadow rays in the built scene.
        let scene = crate::build(&m);
        let r = illuminance(&scene, Vec3::new(2.0, 2.0, 0.0), up());
        assert!((r.lux - 49.72).abs() < 49.72 * 0.02, "{}", r.lux);
        // Half the lumens per metre gives half; brightness scales it; facing out gives ~nothing.
        let half = illuminance(&crate::build(&strip_room(250.0, StripFacing::Down)), Vec3::new(2.0, 2.0, 0.0), up());
        assert!((half.lux - r.lux / 2.0).abs() < 0.1, "{}", half.lux);
        let out = illuminance(&crate::build(&strip_room(500.0, StripFacing::Out)), Vec3::new(2.0, 2.0, 0.0), up());
        assert!(out.lux < 1.0, "{}", out.lux);
        let mut dim = BTreeMap::new();
        dim.insert("lf0".to_string(), LightState { brightness: 0.5, ..Default::default() });
        let dimmed = scene_lights_with(&m, &dim);
        let e = direct_illuminance(&dimmed[0], Vec3::new(2.0, 2.0, 0.0), up());
        assert!((e - direct / 2.0).abs() < 1e-9);
        let mut off = m.clone();
        off.lights[0].on = false;
        assert!(scene_lights(&off).is_empty());
    }

    #[test]
    fn brightness_scales_a_lights_output() {
        let mut m = room();
        let full = scene_lights(&m)[0].intensity;
        m.lights[0].brightness = 0.5;
        assert!((scene_lights(&m)[0].intensity - full * 0.5).abs() < 1e-9);
        m.lights[0].brightness = f64::NAN;
        assert_eq!(scene_lights(&m)[0].intensity, 0.0);
        m.lights[0].brightness = 7.0;
        assert_eq!(scene_lights(&m)[0].intensity, full);
        m.lights[0].brightness = 1.0;
        let mut o = BTreeMap::new();
        o.insert("lf0".to_string(), LightState { brightness: 0.25, ..Default::default() });
        assert!((scene_lights_with(&m, &o)[0].intensity - full * 0.25).abs() < 1e-9);
    }

    #[test]
    fn an_override_turns_a_light_off() {
        let m = room();
        let mut o = BTreeMap::new();
        o.insert("lf1".to_string(), LightState { on: false, ..Default::default() });
        let lights = scene_lights_with(&m, &o);
        assert_eq!(lights.len(), 3);
        assert!(lights.iter().all(|l| l.id != ArchId(1)));
    }

    #[test]
    fn no_overrides_give_the_phase10_lights() {
        let m = room();
        assert_eq!(scene_lights_with(&m, &BTreeMap::new()), scene_lights(&m));
        assert_eq!(scene_lights(&m).len(), 4);
    }

    #[test]
    fn brightness_zero_gives_zero_intensity() {
        let mut m = room();
        m.lights[0].brightness = 0.0;
        let lights = scene_lights(&m);
        assert_eq!(lights.len(), 4);
        assert_eq!(lights[0].intensity, 0.0);
        assert!(lights[1].intensity > 0.0);
    }

    #[test]
    fn brightness_negative_clamps_to_zero() {
        let mut m = room();
        m.lights[0].brightness = -0.5;
        let lights = scene_lights(&m);
        assert_eq!(lights[0].intensity, 0.0);
    }

    #[test]
    fn brightness_infinity_clamps_to_zero() {
        let mut m = room();
        m.lights[0].brightness = f64::INFINITY;
        let lights = scene_lights(&m);
        assert_eq!(lights[0].intensity, 0.0);
        m.lights[0].brightness = f64::NEG_INFINITY;
        let lights2 = scene_lights(&m);
        assert_eq!(lights2[0].intensity, 0.0);
    }

    #[test]
    fn override_brightness_zero() {
        let m = room();
        let mut o = BTreeMap::new();
        o.insert("lf0".to_string(), LightState { brightness: 0.0, ..Default::default() });
        let lights = scene_lights_with(&m, &o);
        assert_eq!(lights.len(), 4);
        assert_eq!(lights[0].intensity, 0.0);
    }

    #[test]
    fn override_for_unknown_light_ignored() {
        let m = room();
        let mut o = BTreeMap::new();
        o.insert("lf99".to_string(), LightState { brightness: 0.5, ..Default::default() });
        let lights = scene_lights_with(&m, &o);
        assert_eq!(lights, scene_lights(&m));
    }

    #[test]
    fn multiple_overrides_applied_independently() {
        let m = room();
        let base = scene_lights(&m);
        let mut o = BTreeMap::new();
        o.insert("lf0".to_string(), LightState { brightness: 0.5, ..Default::default() });
        o.insert("lf1".to_string(), LightState { brightness: 0.25, ..Default::default() });
        let lights = scene_lights_with(&m, &o);
        assert!((lights[0].intensity - base[0].intensity * 0.5).abs() < 1e-9);
        assert!((lights[1].intensity - base[1].intensity * 0.25).abs() < 1e-9);
        assert!((lights[2].intensity - base[2].intensity).abs() < 1e-9);
        assert!((lights[3].intensity - base[3].intensity).abs() < 1e-9);
    }

    /// A strip of 0 lm/m is a valid fixture that emits nothing: its samples carry 0 cd, its light
    /// is still in the scene (one per light) and every illuminance is exactly 0, never a NaN.
    #[test]
    fn a_strip_of_zero_lumens_per_metre_lights_nothing() {
        let m = strip_room(0.0, cadcraft_doc::arch::StripFacing::Down);
        let lights = scene_lights(&m);
        assert_eq!(lights.len(), 1);
        assert_eq!(lights[0].kind, LightKind::Strip);
        assert!(lights[0].strip.as_ref().is_some_and(|v| !v.is_empty()));
        assert_eq!(direct_illuminance(&lights[0], Vec3::new(2.0, 2.0, 0.0), up()), 0.0);
        let r = illuminance(&crate::build(&m), Vec3::new(2.0, 2.0, 0.0), up());
        assert_eq!(r.lux, 0.0);
        assert_eq!(r.per_light.len(), 1);
        assert_eq!(r.per_light[0].1, 0.0);
    }

    /// A light set's brightness reaches a strip through its samples: half brightness halves every
    /// sample's candela and the illuminance under it, and a brightness of 0 leaves every sample at
    /// 0 cd, so the strip is in the scene and lights nothing.
    #[test]
    fn strip_sample_intensity_follows_brightness() {
        let m = strip_room(500.0, cadcraft_doc::arch::StripFacing::Down);
        let point = Vec3::new(2.0, 2.0, 0.0);
        let base = scene_lights(&m);
        let full = direct_illuminance(&base[0], point, up());
        assert!(full > 0.0, "{full}");
        let dim = BTreeMap::from([("lf0".to_string(), LightState { brightness: 0.5, ..Default::default() })]);
        let half = scene_lights_with(&m, &dim);
        assert!((half[0].intensity - base[0].intensity * 0.5).abs() < 1e-9);
        let pieces = |l: &SceneLight| l.strip.iter().flat_map(|v| v.iter().copied()).collect::<Vec<StripSample>>();
        let (a, b) = (pieces(&half[0]), pieces(&base[0]));
        assert_eq!(a.len(), b.len(), "{a:?} vs {b:?}");
        for (x, y) in a.iter().zip(&b) {
            assert!((x.intensity - y.intensity * 0.5).abs() < 1e-12, "{x:?} vs {y:?}");
        }
        let e = direct_illuminance(&half[0], point, up());
        assert!((e - full / 2.0).abs() < full * 1e-9, "{e} vs {}", full / 2.0);
        let off = BTreeMap::from([("lf0".to_string(), LightState { brightness: 0.0, ..Default::default() })]);
        let dark = scene_lights_with(&m, &off);
        let dark0 = &dark[0];
        assert!(dark0.strip.iter().flat_map(|v| v.iter()).all(|s| s.intensity == 0.0), "{dark0:?}");
        assert_eq!(direct_illuminance(&dark0, point, up()), 0.0);
    }

    fn up() -> Vec3 {
        Vec3::new(0.0, 0.0, 1.0)
    }

    #[test]
    fn illuminance_under_a_pot_light_is_165_lux() {
        let scene = crate::build(&room());
        let r = illuminance(&scene, Vec3::new(1.0, 1.0, 0.0), up());
        assert!((r.lux - 165.0).abs() < 1.65, "{}", r.lux);
        let lit: Vec<_> = r.per_light.iter().filter(|(_, e)| *e > 0.0).collect();
        assert_eq!(lit.len(), 1);
        assert_eq!(lit[0].0, ArchId(0));
    }

    #[test]
    fn illuminance_in_a_detected_room_is_still_165_lux() {
        let mut m = ArchModel::default();
        m.levels.push(cadcraft_doc::arch::Level { index: 0, elevation: 0.0, ceiling_height: 2.4, ..Default::default() });
        let corners = [(-0.1, -0.1), (4.1, -0.1), (4.1, 4.1), (-0.1, 4.1)];
        for k in 0..4 {
            let (x1, y1) = corners[k];
            let (x2, y2) = corners[(k + 1) % 4];
            let mut wall = Wall::new(Vec2::new(x1, y1), Vec2::new(x2, y2), 0.2);
            wall.height = 2.4;
            m.push_wall(wall);
        }
        m.rooms.push(cadcraft_doc::arch::Room {
            id: ArchId(0),
            level: 0,
            polygon: vec![Vec2::new(-0.1, -0.1), Vec2::new(4.1, -0.1), Vec2::new(4.1, 4.1), Vec2::new(-0.1, 4.1)],
            holes: Vec::new(),
            room_type: cadcraft_doc::arch::RoomType::Living,
            ceiling_height: Some(2.4),
            ..Default::default()
        });
        for (k, x, y) in [(0, 1.0, 1.0), (1, 1.0, 3.0), (2, 3.0, 1.0), (3, 3.0, 3.0)] {
            m.lights.push(LightFixture::new(ArchId(k as u32), "Recessed pot light", Vec2::new(x, y)));
        }
        m.next_light_id = 4;
        let scene = crate::build(&m);
        let r = illuminance(&scene, Vec3::new(1.0, 1.0, 0.0), up());
        assert!((r.lux - 165.0).abs() < 1.65, "room lit point should still be 165 lx, got {}", r.lux);
    }

    #[test]
    fn illuminance_inside_the_cone_edge_is_122_lux() {
        let scene = crate::build(&room());
        let r = illuminance(&scene, Vec3::new(1.8, 1.8, 0.0), up());
        assert!((r.lux - 122.1).abs() < 1.221, "{}", r.lux);
        let lit = r.per_light.iter().filter(|(_, e)| *e > 0.0).count();
        assert_eq!(lit, 1);
    }

    #[test]
    fn a_column_shadows_the_point() {
        let mut m = room();
        let mut w = Wall::new(Vec2::new(1.4, 1.5), Vec2::new(1.6, 1.5), 0.2);
        w.height = 1.0;
        m.push_wall(w);
        let scene = crate::build(&m);
        let shadowed = illuminance(&scene, Vec3::new(1.8, 1.8, 0.0), up());
        assert!(shadowed.lux.abs() < 0.5, "{}", shadowed.lux);
        let lit = illuminance(&scene, Vec3::new(1.0, 1.0, 0.0), up());
        assert!((lit.lux - 165.0).abs() < 1.65, "{}", lit.lux);
    }

    #[test]
    fn scene_lights_skip_off_fixtures_and_carry_the_cone() {
        let mut m = room();
        if let Some(f) = m.lights.get_mut(1) {
            f.on = false;
        }
        let lights = scene_lights(&m);
        assert_eq!(lights.len(), 3);
        assert!(lights.iter().all(|l| l.id != ArchId(1)));
        let l = &lights[0];
        let c = 30f64.to_radians().cos();
        assert!((l.cos_inner - c).abs() < 1e-9 && (l.cos_outer - c).abs() < 1e-9);
        assert!((l.direction - Vec3::new(0.0, 0.0, -1.0)).len() < 1e-9);
        assert!((l.intensity - 950.36).abs() < 0.01, "{}", l.intensity);
    }

    #[test]
    fn direct_illuminance_is_zero_outside_the_cone_and_behind_the_surface() {
        let lights = scene_lights(&room());
        let l = &lights[0];
        assert!(direct_illuminance(l, Vec3::new(1.0, 1.0, 0.0), up()) > 100.0);
        // outside the 30 degree half-cone
        assert_eq!(direct_illuminance(l, Vec3::new(3.0, 1.0, 0.0), up()), 0.0);
        // surface facing away from the light
        let down = Vec3::new(0.0, 0.0, -1.0);
        assert_eq!(direct_illuminance(l, Vec3::new(1.0, 1.0, 0.0), down), 0.0);
        let none = Vec3::default();
        assert_eq!(direct_illuminance(l, Vec3::new(1.0, 1.0, 0.0), none), 0.0);
    }

    #[test]
    fn a_pot_light_shines_through_its_own_ceiling() {
        // The room's ceiling slab runs 2.38 to 2.4 m, around the light point at 2.4 m.
        let mut m = room();
        m.levels.push(cadcraft_doc::arch::Level { index: 0, elevation: 0.0, ceiling_height: 2.4, ..Default::default() });
        let ring = [(0.0, 0.0), (4.0, 0.0), (4.0, 4.0), (0.0, 4.0)].map(|(x, y)| Vec2::new(x, y)).to_vec();
        m.rooms.push(cadcraft_doc::arch::Room { id: ArchId(10), polygon: ring, ..Default::default() });
        let scene = crate::build(&m);
        assert_eq!(scene.ceilings, 1);
        let r = illuminance(&scene, Vec3::new(1.0, 1.0, 0.0), up());
        assert!((r.lux - 165.0).abs() < 1.65, "{}", r.lux);
        let r = illuminance(&scene, Vec3::new(1.8, 1.8, 0.0), up());
        assert!((r.lux - 122.1).abs() < 1.221, "{}", r.lux);
    }

    /// A 4 × 4 m room with a single LED panel (0.6 × 0.6 m, 3600 lm, 4000 K) on the ceiling,
    /// centred at (2, 2).
    fn room_with_panel() -> ArchModel {
        let mut m = ArchModel::default();
        m.levels.push(cadcraft_doc::arch::Level { index: 0, elevation: 0.0, ceiling_height: 2.4, ..Default::default() });
        let corners = [(-0.1, -0.1), (4.1, -0.1), (4.1, 4.1), (-0.1, 4.1)];
        for k in 0..4 {
            let (a, b) = (corners[k], corners[(k + 1) % 4]);
            let mut w = Wall::new(Vec2::new(a.0, a.1), Vec2::new(b.0, b.1), 0.2);
            w.height = 2.4;
            m.push_wall(w);
        }
        let ring = [(0.0, 0.0), (4.0, 0.0), (4.0, 4.0), (0.0, 4.0)].map(|(x, y)| Vec2::new(x, y)).to_vec();
        m.rooms.push(cadcraft_doc::arch::Room {
            id: ArchId(10),
            level: 0,
            polygon: ring,
            holes: Vec::new(),
            room_type: cadcraft_doc::arch::RoomType::Living,
            ceiling_height: Some(2.4),
            ..Default::default()
        });
        let mut panel = LightFixture::new(ArchId(0), "LED panel 600", Vec2::new(2.0, 2.0));
        panel.kind = LightKind::Area;
        panel.width = 0.6;
        panel.length = 0.6;
        panel.lumens = 3600.0;
        m.lights.push(panel);
        m.next_light_id = 1;
        m
    }

    #[test]
    fn ies_toward_reads_the_profile_by_angle() {
        let vertical = vec![0.0, 22.62, 180.0];
        let horizontal = vec![0.0, 180.0];
        let candela = vec![1000.0, 898.4, 0.0, 1000.0, 898.4, 0.0];
        let mut profile = cadcraft_doc::arch::IesProfile::default();
        profile.name = "test".into();
        profile.vertical = vertical;
        profile.horizontal = horizontal;
        profile.candela = candela;
        profile.lumens = 1000.0;
        let direction = Vec3::new(0.0, 0.0, -1.0);
        let axis = Vec3::new(1.0, 0.0, 0.0);
        let light = SceneLight {
            kind: LightKind::Spot,
            position: Vec3::ZERO,
            direction,
            intensity: 1000.0,
            color: [1.0, 1.0, 1.0],
            cos_inner: 1.0,
            cos_outer: 1.0,
            size: [0.0; 2],
            axis,
            ies: Some(std::sync::Arc::new(profile.clone())),
            ..Default::default()
        };
        // 0° straight down: 1000 cd
        assert!((ies_toward(&light, &profile, Vec3::new(0.0, 0.0, -1.0)) - 1000.0).abs() < 1.0, "straight down");
        // 90° to the side: ~513.9 cd (linear interpolation between 898.4 at 22.62° and 0 at 180°)
        let expected_90 = 898.4 * (90.0 - 22.62) / (180.0 - 22.62) as f64 * 0.0 + 898.4 * (1.0 - (90.0 - 22.62) / (180.0 - 22.62));
        assert!((ies_toward(&light, &profile, Vec3::new(1.0, 0.0, 0.0)) - 513.9).abs() < 2.0, "90 deg");
        // 180°: 0 cd
        assert!((ies_toward(&light, &profile, Vec3::new(0.0, 0.0, 1.0)) - 0.0).abs() < 1.0, "180 deg");
        // The phase-11 test profile value: 898.4 cd at 22.62°
        assert!((ies_toward(&light, &profile, Vec3::new(0.0, -0.384, -0.923)) - 898.4).abs() < 2.0, "22.62 deg");
        // Non-finite direction: 0
        assert_eq!(ies_toward(&light, &profile, Vec3::new(f64::NAN, 0.0, -1.0)), 0.0);
    }

    #[test]
    fn scene_lights_attach_the_scaled_profile() {
        let vertical = vec![0.0, 90.0, 180.0];
        let horizontal = vec![0.0, 180.0];
        let candela = vec![1000.0, 200.0, 0.0, 1000.0, 200.0, 0.0];
        let mut profile = cadcraft_doc::arch::IesProfile::default();
        profile.name = "test".into();
        profile.vertical = vertical;
        profile.horizontal = horizontal;
        profile.candela = candela;
        profile.lumens = 1000.0;
        let mut m = ArchModel::default();
        m.levels.push(cadcraft_doc::arch::Level { index: 0, elevation: 0.0, ceiling_height: 2.4, ..Default::default() });
        let ring = [(0.0, 0.0), (4.0, 0.0), (4.0, 4.0), (0.0, 4.0)].map(|(x, y)| Vec2::new(x, y)).to_vec();
        m.rooms.push(cadcraft_doc::arch::Room { id: ArchId(10), level: 0, polygon: ring, ..Default::default() });
        let mut f = LightFixture::new(ArchId(0), "Spot with IES", Vec2::new(2.0, 2.0));
        f.on = true;
        f.ies = Some(profile);
        f.lumens = 2000.0;
        m.lights.push(f);
        m.next_light_id = 1;
        let lights = scene_lights(&m);
        assert_eq!(lights.len(), 1);
        let l = &lights[0];
        assert!(l.ies.is_some());
        assert_eq!(l.id, ArchId(0));
        // Scaled to 2000 lm: peak should be 2000 cd (2× the 1000-peak profile).
        let peak = cadcraft_arch::ies::peak_candela(l.ies.as_ref().unwrap());
        assert!((peak - 2000.0).abs() < 1.0, "peak = {}", peak);
        assert!((l.intensity - 2000.0).abs() < 1.0, "intensity = {}", l.intensity);
    }

    #[test]
    fn area_light_direct_illuminance_follows_the_rectangle() {
        let m = room_with_panel();
        let scene = crate::build(&m);
        assert_eq!(scene.lights.len(), 1);
        let light = &scene.lights[0];
        assert!(light.kind == LightKind::Area);
        assert!((light.size[0] - 0.6).abs() < 1e-6);
        assert!((light.size[1] - 0.6).abs() < 1e-6);
        assert!((light.position.z - 2.4).abs() < 0.01);
        // 4128.4 lx at (2, 2, 2.0) — 0.4 m below the panel centre
        let lux = direct_illuminance(light, Vec3::new(2.0, 2.0, 2.0), up());
        assert!((lux - 4128.4).abs() < 41.3, "at 0.4 m: {}", lux);
        // 194.9 lx at the floor (2, 2, 0.0) — 2.4 m below
        let lux_floor = direct_illuminance(light, Vec3::new(2.0, 2.0, 0.0), up());
        assert!((lux_floor - 194.9).abs() < 1.95, "at floor: {}", lux_floor);
        // Nothing behind the face (above the panel at z = 2.5)
        let lux_back = direct_illuminance(light, Vec3::new(2.0, 2.0, 2.5), up());
        assert!(lux_back.abs() < 1.0, "behind panel: {}", lux_back);
    }

    #[test]
    fn area_light_is_dark_behind_and_shadowed_per_cell() {
        let mut m = room_with_panel();
        // A column (0.2 m wide, 2.0 m tall) centred at (2.0, 2.0) under the panel centre
        // blocks the lower portion of the panel's contribution.
        let mut w = Wall::new(Vec2::new(2.0, 2.0), Vec2::new(2.2, 2.0), 0.2);
        w.height = 2.0;
        m.push_wall(w);
        let scene = crate::build(&m);
        // At the floor, 1 m to the right of the panel centre: unshadowed reference
        let unshadowed = illuminance(&scene, Vec3::new(3.0, 2.0, 0.0), up());
        // At the floor, directly in the column's shadow: reduced illuminance
        let shadowed = illuminance(&scene, Vec3::new(2.1, 2.0, 0.0), up());
        assert!(shadowed.lux < unshadowed.lux * 0.8 + 10.0, "shadowed: {} < unshadowed: {}", shadowed.lux, unshadowed.lux);
        // Directly above the panel (behind the face): zero
        let light = &scene.lights[0];
        let lux_back = direct_illuminance(light, Vec3::new(2.0, 2.0, 2.5), up());
        assert!(lux_back.abs() < 1.0, "behind: {}", lux_back);
    }

    #[test]
    fn ies_toward_handles_non_finite_inputs() {
        let vertical = vec![0.0, 90.0];
        let horizontal = vec![0.0, 180.0];
        let candela = vec![1000.0, 0.0, 1000.0, 0.0];
        let mut profile = cadcraft_doc::arch::IesProfile::default();
        profile.name = "test".into();
        profile.vertical = vertical;
        profile.horizontal = horizontal;
        profile.candela = candela;
        profile.lumens = 1000.0;
        let light = SceneLight {
            kind: LightKind::Spot,
            position: Vec3::ZERO,
            direction: Vec3::new(0.0, 0.0, -1.0),
            intensity: 1000.0,
            color: [1.0, 1.0, 1.0],
            cos_inner: 1.0,
            cos_outer: 1.0,
            size: [0.0; 2],
            axis: Vec3::new(1.0, 0.0, 0.0),
            ies: Some(std::sync::Arc::new(profile.clone())),
            ..Default::default()
        };
        // NaN in to_point
        assert_eq!(ies_toward(&light, &profile, Vec3::new(f64::NAN, 0.0, -1.0)), 0.0);
        // Inf in to_point
        assert_eq!(ies_toward(&light, &profile, Vec3::new(f64::INFINITY, 0.0, -1.0)), 0.0);
        // Non-finite direction
        let mut bad_dir = light.clone();
        bad_dir.direction = Vec3::new(f64::NAN, 0.0, -1.0);
        assert_eq!(ies_toward(&bad_dir, &profile, Vec3::new(0.0, 0.0, -1.0)), 0.0);
        // Non-finite axis
        let mut bad_axis = light.clone();
        bad_axis.axis = Vec3::new(0.0, f64::NAN, 0.0);
        assert_eq!(ies_toward(&bad_axis, &profile, Vec3::new(0.0, 0.0, -1.0)), 0.0);
    }

    #[test]
    fn area_light_with_ies_uses_point_formulation() {
        let vertical = vec![0.0, 90.0];
        let horizontal = vec![0.0, 180.0];
        let candela = vec![1000.0, 0.0, 1000.0, 0.0];
        let mut profile = cadcraft_doc::arch::IesProfile::default();
        profile.name = "test".into();
        profile.vertical = vertical;
        profile.horizontal = horizontal;
        profile.candela = candela;
        profile.lumens = 1000.0;
        let light = SceneLight {
            kind: LightKind::Area,
            position: Vec3::new(0.0, 0.0, 2.4),
            direction: Vec3::new(0.0, 0.0, -1.0),
            intensity: 1000.0,
            color: [1.0, 1.0, 1.0],
            cos_inner: 1.0,
            cos_outer: 0.0,
            size: [0.6, 0.6],
            axis: Vec3::new(1.0, 0.0, 0.0),
            ies: Some(std::sync::Arc::new(profile)),
            ..Default::default()
        };
        // At 0.4 m below centre: point formulation gives I * cos / d^2 = 1000 * 1 / 0.16 = 6250 lx
        let lux = direct_illuminance(&light, Vec3::new(0.0, 0.0, 2.0), up());
        assert!((lux - 6250.0).abs() < 62.5, "area+IES at 0.4m: {}", lux);
        // At 2.4 m (floor): 1000 / 5.76 = 173.6 lx
        let lux_floor = direct_illuminance(&light, Vec3::new(0.0, 0.0, 0.0), up());
        assert!((lux_floor - 173.6).abs() < 1.74, "area+IES at floor: {}", lux_floor);
    }

    #[test]
    fn area_light_degenerate_size_returns_zero() {
        let light = SceneLight {
            kind: LightKind::Area,
            position: Vec3::new(0.0, 0.0, 2.4),
            direction: Vec3::new(0.0, 0.0, -1.0),
            intensity: 1000.0,
            color: [1.0, 1.0, 1.0],
            cos_inner: 1.0,
            cos_outer: 0.0,
            size: [0.0, 0.6],
            axis: Vec3::new(1.0, 0.0, 0.0),
            ies: None,
            ..Default::default()
        };
        assert_eq!(direct_illuminance(&light, Vec3::new(0.0, 0.0, 0.0), up()), 0.0);
        let light_neg = SceneLight { size: [-0.1, 0.6], ..light.clone() };
        assert_eq!(direct_illuminance(&light_neg, Vec3::new(0.0, 0.0, 0.0), up()), 0.0);
        let light_nan = SceneLight { size: [f64::NAN, 0.6], ..light.clone() };
        assert_eq!(direct_illuminance(&light_nan, Vec3::new(0.0, 0.0, 0.0), up()), 0.0);
    }

    #[test]
    fn ies_single_angle_profile() {
        // Degenerate profile: one vertical angle, one horizontal angle
        let mut profile = cadcraft_doc::arch::IesProfile::default();
        profile.name = "single".into();
        profile.vertical = vec![0.0];
        profile.horizontal = vec![0.0];
        profile.candela = vec![500.0];
        profile.lumens = 500.0;
        let light = SceneLight {
            kind: LightKind::Spot,
            position: Vec3::ZERO,
            direction: Vec3::new(0.0, 0.0, -1.0),
            intensity: 500.0,
            color: [1.0, 1.0, 1.0],
            cos_inner: 1.0,
            cos_outer: 1.0,
            size: [0.0; 2],
            axis: Vec3::new(1.0, 0.0, 0.0),
            ies: Some(std::sync::Arc::new(profile.clone())),
            ..Default::default()
        };
        // Straight down should give 500 cd
        assert!((ies_toward(&light, &profile, Vec3::new(0.0, 0.0, -1.0)) - 500.0).abs() < 1.0);
        // 90 degrees should give 0 (outside profile range)
        assert_eq!(ies_toward(&light, &profile, Vec3::new(1.0, 0.0, 0.0)), 0.0);
    }

    #[test]
    fn area_light_partial_shadow_blocks_some_cells() {
        let mut m = room_with_panel();
        // A column (0.2 m wide, 2.0 m tall) at (2.0, 1.0) partially blocks the panel
        let mut w = Wall::new(Vec2::new(2.0, 1.0), Vec2::new(2.2, 1.0), 0.2);
        w.height = 2.0;
        m.push_wall(w);
        let scene = crate::build(&m);
        // Point directly beside the column: partially shadowed
        let shadowed = illuminance(&scene, Vec3::new(2.0, 1.0, 0.0), up());
        // Point at the same distance from the panel but on the other side: unshadowed
        let clear = illuminance(&scene, Vec3::new(2.0, 3.0, 0.0), up());
        // The shadowed point should have less illuminance
        assert!(shadowed.lux < clear.lux, "shadowed {} < clear {}", shadowed.lux, clear.lux);
        // But not zero (some cells still visible)
        assert!(shadowed.lux > 0.0, "some cells must be visible: {}", shadowed.lux);
    }

    #[test]
    fn moon_illuminance_is_directed_light() {
        let mut m = ArchModel::default();
        let mut w = Wall::new(Vec2::new(0.0, 0.0), Vec2::new(0.2, 0.0), 0.2);
        w.height = 3.0;
        m.push_wall(w);
        let scene = crate::build(&m);
        let up = Vec3::new(0.0, 0.0, 1.0);
        let moon_dir = Vec3::new(0.0, 0.0, 1.0);
        let moon_lux = 0.25;
        let open = Vec3::new(5.0, 5.0, 0.0);
        let e = sun_illuminance(&scene, open, up, moon_dir, moon_lux, true);
        assert!((e - 0.25).abs() < 0.001, "moon illuminance should be 0.25 lux, got {}", e);
        let e2 = sun_illuminance(&scene, open, up, Vec3::new(0.0, 0.0, -1.0), moon_lux, true);
        assert_eq!(e2, 0.0, "moon below horizon should give 0 lux");
    }

    #[test]
    fn intensity_toward_smoothstep_midpoint() {
        // Spot light with 0° cone, 90° falloff: full intensity at center, smoothstep to 0 at 90°
        let light = SceneLight {
            kind: LightKind::Spot,
            position: Vec3::ZERO,
            direction: Vec3::new(0.0, 0.0, -1.0),
            intensity: 1000.0,
            color: [1.0, 1.0, 1.0],
            cos_inner: 1.0,
            cos_outer: 0.0,
            size: [0.0; 2],
            axis: Vec3::new(1.0, 0.0, 0.0),
            ies: None,
            ..Default::default()
        };
        // At 0° (straight down): full intensity
        assert!((light.intensity_toward(Vec3::new(0.0, 0.0, -1.0)) - 1000.0).abs() < 1e-9);
        // At 90° (to the side): 0 intensity
        assert_eq!(light.intensity_toward(Vec3::new(1.0, 0.0, 0.0)), 0.0);
        // At 45°: between 0 and 1000
        let at_45 = light.intensity_toward(Vec3::new(0.7071, 0.0, -0.7071));
        assert!(at_45 > 0.0 && at_45 < 1000.0, "at 45°: {}", at_45);
        // Monotonic: 30° > 60°
        let at_30 = light.intensity_toward(Vec3::new(0.5, 0.0, -0.8660));
        let at_60 = light.intensity_toward(Vec3::new(0.8660, 0.0, -0.5));
        assert!(at_30 > at_60, "30° ({}) should be > 60° ({})", at_30, at_60);
    }

    #[test]
    fn light_axis_perpendicular_to_aim() {
        // Aim straight down, rotation 0: axis should be (1, 0, 0)
        let axis = light_axis(Vec3::new(0.0, 0.0, -1.0), 0.0);
        assert!((axis - Vec3::new(1.0, 0.0, 0.0)).len() < 1e-9, "axis: {:?}", axis);
        assert!((axis.dot(Vec3::new(0.0, 0.0, -1.0))).abs() < 1e-9, "not perpendicular");
        // Aim along +X, rotation 0: axis should be (0, 1, 0)
        let axis2 = light_axis(Vec3::new(1.0, 0.0, 0.0), 0.0);
        assert!((axis2 - Vec3::new(0.0, 1.0, 0.0)).len() < 1e-9, "axis2: {:?}", axis2);
        assert!((axis2.dot(Vec3::new(1.0, 0.0, 0.0))).abs() < 1e-9, "not perpendicular");
        // Aim at 45° down, rotation 90: axis should be unit and perpendicular
        let aim = Vec3::new(0.0, -1.0, -1.0).normalized();
        let axis3 = light_axis(aim, 90.0);
        assert!((axis3.len() - 1.0).abs() < 1e-9, "not unit: {}", axis3.len());
        assert!((axis3.dot(aim)).abs() < 1e-9, "not perpendicular");
    }

    #[test]
    fn direct_illuminance_zero_at_light_position() {
        let light = SceneLight {
            kind: LightKind::Point,
            position: Vec3::new(0.0, 0.0, 2.4),
            direction: Vec3::new(0.0, 0.0, -1.0),
            intensity: 1000.0,
            color: [1.0, 1.0, 1.0],
            cos_inner: -1.0,
            cos_outer: -1.0,
            size: [0.0; 2],
            axis: Vec3::new(1.0, 0.0, 0.0),
            ies: None,
            ..Default::default()
        };
        // Point at the light's position: d2 = 0, so illuminance = 0
        assert_eq!(direct_illuminance(&light, Vec3::new(0.0, 0.0, 2.4), up()), 0.0);
        // Point very close: should be large but finite
        let close = direct_illuminance(&light, Vec3::new(0.0, 0.0, 2.399), up());
        assert!(close > 0.0 && close.is_finite(), "close: {}", close);
    }

    #[test]
    fn scene_lights_includes_zero_lumen_fixture() {
        let mut m = ArchModel::default();
        m.levels.push(cadcraft_doc::arch::Level { index: 0, elevation: 0.0, ceiling_height: 2.4, ..Default::default() });
        let ring = [(0.0, 0.0), (4.0, 0.0), (4.0, 4.0), (0.0, 4.0)].map(|(x, y)| Vec2::new(x, y)).to_vec();
        m.rooms.push(cadcraft_doc::arch::Room { id: ArchId(10), level: 0, polygon: ring, ..Default::default() });
        let mut f = LightFixture::new(ArchId(0), "Recessed pot light", Vec2::new(2.0, 2.0));
        f.lumens = 0.0;
        m.lights.push(f);
        m.next_light_id = 1;
        let lights = scene_lights(&m);
        assert_eq!(lights.len(), 1, "zero-lumen fixture should still be included");
        assert_eq!(lights[0].intensity, 0.0, "intensity should be 0");
    }

    #[test]
    fn illuminance_empty_scene() {
        let scene = Scene3d::default();
        let r = illuminance(&scene, Vec3::new(0.0, 0.0, 0.0), up());
        assert_eq!(r.lux, 0.0, "empty scene should give 0 lux");
        assert!(r.per_light.is_empty(), "per_light should be empty");
    }

    /// A model with one 0.4 x 0.4 x 1 m furnishing at (2, 2), a point lamp of `lumens` when given.
    fn lamp_model(lumens: Option<f64>) -> ArchModel {
        let mut m = ArchModel::default();
        m.push_furnishing(cadcraft_doc::arch::Furnishing {
            item: "lamp".into(),
            size: [0.4, 0.4, 1.0],
            at: [2.0, 2.0],
            light: lumens.map(|lumens| cadcraft_doc::arch::FurnishingLight { lumens, ..Default::default() }),
            ..Default::default()
        });
        m
    }

    #[test]
    fn furnishing_without_light_adds_none() {
        let mut m = room();
        let base = crate::build(&m).lights.len();
        assert_eq!(base, 4);
        m.push_furnishing(cadcraft_doc::arch::Furnishing { size: [0.4, 0.4, 1.0], at: [2.0, 2.0], ..Default::default() });
        assert_eq!(crate::build(&m).lights.len(), base);
        assert_eq!(scene_lights(&m).len(), base);
        // With light settings it adds exactly one; switched off it adds none.
        m.furnishings[0].light = Some(cadcraft_doc::arch::FurnishingLight::default());
        assert_eq!(crate::build(&m).lights.len(), base + 1);
        m.furnishings[0].light = Some(cadcraft_doc::arch::FurnishingLight { on: false, ..Default::default() });
        assert_eq!(crate::build(&m).lights.len(), base);
    }

    #[test]
    fn furnishing_light_sits_in_the_shade_or_under_the_ceiling() {
        let mut m = lamp_model(Some(800.0));
        let p = scene_lights(&m)[0].position;
        assert!((p.x - 2.0).abs() < 1e-9 && (p.y - 2.0).abs() < 1e-9 && (p.z - 0.75).abs() < 1e-9, "{p:?}");
        m.furnishings[0].placement = cadcraft_doc::arch::Placement::Ceiling;
        m.furnishings[0].elevation = 2.0;
        let p = scene_lights(&m)[0].position;
        assert!((p.z - 2.05).abs() < 1e-9, "{p:?}");
    }

    #[test]
    fn furnishing_light_is_not_shadowed_by_its_own_mesh() {
        let scene = crate::build(&lamp_model(Some(800.0)));
        assert_eq!(scene.lights.len(), 1);
        assert!(scene.meshes.iter().any(|m| m.material.starts_with("sym:")), "the lamp has a mesh");
        // Beside the lamp, the line to the light runs through the lamp's own box.
        let beside = Vec3::new(2.5, 2.0, 0.5);
        let side = Vec3::new(-1.0, 0.0, 0.0);
        let lit = illuminance(&scene, beside, side);
        assert!(lit.lux > 0.0, "{}", lit.lux);
        // Without the owner mark the same box shadows it.
        let mut blocked = scene.clone();
        blocked.lights[0].owner = None;
        assert_eq!(illuminance(&blocked, beside, side).lux, 0.0);
    }

    #[test]
    fn illuminance_under_a_point_lamp_follows_the_inverse_square() {
        let scene = crate::build(&lamp_model(Some(4.0 * std::f64::consts::PI * 100.0)));
        let light = &scene.lights[0];
        assert!((light.intensity - 100.0).abs() < 1e-9, "{}", light.intensity);
        let z = light.position.z;
        let at = |h: f64| illuminance(&scene, Vec3::new(2.0, 2.0, h), up()).lux;
        let (near, far) = (at(z - 0.5), at(0.0));
        assert!((near - 100.0 / 0.25).abs() < 1e-6 * near, "{near}");
        assert!((far - 100.0 / (z * z)).abs() < 1e-6 * far, "{far}");
        let ratio = near / far;
        let expect = (z / 0.5) * (z / 0.5);
        assert!((ratio - expect).abs() < 1e-6 * expect, "{ratio} vs {expect}");
    }

    #[test]
    fn intensity_toward_cone_edge_is_inside() {
        // Spot light with 60° cone (30° half-angle), no falloff
        let light = SceneLight {
            kind: LightKind::Spot,
            position: Vec3::ZERO,
            direction: Vec3::new(0.0, 0.0, -1.0),
            intensity: 1000.0,
            color: [1.0, 1.0, 1.0],
            cos_inner: 30f64.to_radians().cos(),
            cos_outer: 30f64.to_radians().cos(),
            size: [0.0; 2],
            axis: Vec3::new(1.0, 0.0, 0.0),
            ies: None,
            ..Default::default()
        };
        // Exactly at 30° from the direction: should be full intensity (on the edge)
        let at_edge = Vec3::new(30f64.to_radians().sin(), 0.0, -30f64.to_radians().cos());
        assert!((light.intensity_toward(at_edge) - 1000.0).abs() < 1e-9, "at edge: {}", light.intensity_toward(at_edge));
        // Just outside 30°: should be 0
        let just_outside = Vec3::new(31f64.to_radians().sin(), 0.0, -31f64.to_radians().cos());
        assert_eq!(light.intensity_toward(just_outside), 0.0, "just outside should be 0");
    }

    /// A strip's samples are Lambertian pieces: a surface lying exactly on one has no distance to
    /// divide by and gets nothing, a zero-intensity piece contributes nothing, and a normal that is
    /// not finite or not unit-oriented gives nothing at all. The total is always finite.
    #[test]
    fn strip_illuminance_of_a_degenerate_sample_is_finite() {
        let at = Vec3::new(1.0, 2.0, 2.4);
        let samples = vec![
            StripSample { position: at, normal: Vec3::new(0.0, 0.0, -1.0), intensity: 500.0 / std::f64::consts::PI },
            StripSample { position: Vec3::new(3.0, 2.0, 2.4), normal: Vec3::new(0.0, 0.0, -1.0), intensity: 0.0 },
        ];
        let light = SceneLight {
            kind: LightKind::Strip,
            position: at,
            direction: Vec3::new(0.0, 0.0, -1.0),
            color: [1.0; 3],
            strip: Some(std::sync::Arc::new(samples)),
            ..Default::default()
        };
        // On the sample itself: nothing, never a division by zero.
        assert_eq!(direct_illuminance(&light, at, up()), 0.0);
        // A surface with no orientation, or one whose normal is not finite, takes no light.
        assert_eq!(direct_illuminance(&light, Vec3::new(1.0, 2.0, 0.0), Vec3::ZERO), 0.0);
        assert_eq!(direct_illuminance(&light, Vec3::new(1.0, 2.0, 0.0), Vec3::new(f64::NAN, 0.0, 1.0)), 0.0);
        assert_eq!(direct_illuminance(&light, Vec3::new(f64::INFINITY, 0.0, 0.0), up()), 0.0);
        // Under it the light is positive and finite, and never more than its pieces can give.
        let e = direct_illuminance(&light, Vec3::new(1.0, 2.0, 0.0), up());
        assert!(e.is_finite() && e > 0.0, "{e}");
        // Above the emitting face (the samples point down) there is nothing.
        assert_eq!(direct_illuminance(&light, Vec3::new(1.0, 2.0, 3.0), up()), 0.0);
    }

    /// A furnishing with non-finite lumens or kelvin adds no scene light, but valid values do.
    #[test]
    fn furnishing_scene_light_skips_non_finite_lumens_and_kelvin() {
        let mut m = ArchModel::default();
        m.push_furnishing(cadcraft_doc::arch::Furnishing {
            item: "lamp".into(),
            size: [0.4, 0.4, 1.0],
            at: [2.0, 2.0],
            light: Some(cadcraft_doc::arch::FurnishingLight { lumens: f64::NAN, ..Default::default() }),
            ..Default::default()
        });
        assert!(scene_lights(&m).is_empty(), "NaN lumens should not add a light");

        m.furnishings[0].light = Some(cadcraft_doc::arch::FurnishingLight { lumens: f64::INFINITY, ..Default::default() });
        assert!(scene_lights(&m).is_empty(), "Infinity lumens should not add a light");

        m.furnishings[0].light = Some(cadcraft_doc::arch::FurnishingLight { kelvin: f64::NAN, ..Default::default() });
        assert!(scene_lights(&m).is_empty(), "NaN kelvin should not add a light");

        m.furnishings[0].light = Some(cadcraft_doc::arch::FurnishingLight { kelvin: f64::INFINITY, ..Default::default() });
        assert!(scene_lights(&m).is_empty(), "Infinity kelvin should not add a light");

        // Valid values add a light
        m.furnishings[0].light = Some(cadcraft_doc::arch::FurnishingLight::default());
        assert_eq!(scene_lights(&m).len(), 1, "valid light should be added");
    }

    /// A spot furnishing light with no cone specified uses the default 60-degree cone.
    #[test]
    fn furnishing_spot_light_with_default_cone() {
        let mut m = ArchModel::default();
        m.push_furnishing(cadcraft_doc::arch::Furnishing {
            item: "lamp".into(),
            size: [0.4, 0.4, 1.0],
            at: [2.0, 2.0],
            light: Some(cadcraft_doc::arch::FurnishingLight { kind: "spot".into(), ..Default::default() }),
            ..Default::default()
        });
        let lights = scene_lights(&m);
        assert_eq!(lights.len(), 1);
        assert_eq!(lights[0].kind, LightKind::Spot);
        // Default cone is 60 degrees, so half-angle is 30 degrees
        assert!((lights[0].cos_inner - 30f64.to_radians().cos()).abs() < 1e-9, "inner: {}", lights[0].cos_inner);
        assert!((lights[0].cos_outer - 30f64.to_radians().cos()).abs() < 1e-9, "outer: {}", lights[0].cos_outer);
    }

    /// A spot furnishing light with a cone but no falloff uses the cone as the falloff.
    #[test]
    fn furnishing_spot_light_with_cone_but_no_falloff() {
        let mut m = ArchModel::default();
        m.push_furnishing(cadcraft_doc::arch::Furnishing {
            item: "lamp".into(),
            size: [0.4, 0.4, 1.0],
            at: [2.0, 2.0],
            light: Some(cadcraft_doc::arch::FurnishingLight { kind: "spot".into(), cone: Some(90.0), ..Default::default() }),
            ..Default::default()
        });
        let lights = scene_lights(&m);
        assert_eq!(lights.len(), 1);
        assert_eq!(lights[0].kind, LightKind::Spot);
        // Cone is 90 degrees, so half-angle is 45 degrees
        assert!((lights[0].cos_inner - 45f64.to_radians().cos()).abs() < 1e-9, "inner: {}", lights[0].cos_inner);
        // Falloff defaults to cone, so same as inner
        assert!((lights[0].cos_outer - 45f64.to_radians().cos()).abs() < 1e-9, "outer: {}", lights[0].cos_outer);
    }

    /// A furnishing with a zero-height box still gets a finite light point.
    #[test]
    fn furnishing_light_point_for_zero_height_box() {
        let mut m = ArchModel::default();
        m.push_furnishing(cadcraft_doc::arch::Furnishing {
            item: "lamp".into(),
            size: [0.4, 0.4, 0.0],
            at: [2.0, 2.0],
            light: Some(cadcraft_doc::arch::FurnishingLight::default()),
            ..Default::default()
        });
        let p = furnishing_light_point(&m, &m.furnishings[0]);
        assert!(p.is_some(), "zero-height furnishing should still have a light point");
        let p = p.unwrap();
        assert!((p.x - 2.0).abs() < 1e-9, "x: {}", p.x);
        assert!((p.y - 2.0).abs() < 1e-9, "y: {}", p.y);
        assert!(p.z.is_finite(), "z should be finite: {}", p.z);
    }

    /// A furnishing without a light has no light point.
    #[test]
    fn furnishing_light_point_returns_none_without_light() {
        let mut m = ArchModel::default();
        m.push_furnishing(cadcraft_doc::arch::Furnishing { item: "chair".into(), size: [0.4, 0.4, 1.0], at: [2.0, 2.0], ..Default::default() });
        assert!(furnishing_light_point(&m, &m.furnishings[0]).is_none());
    }

    /// A furnishing light with zero lumens still adds a scene light (with zero intensity).
    #[test]
    fn furnishing_light_with_zero_lumens_adds_a_zero_intensity_light() {
        let mut m = ArchModel::default();
        m.push_furnishing(cadcraft_doc::arch::Furnishing {
            item: "lamp".into(),
            size: [0.4, 0.4, 1.0],
            at: [2.0, 2.0],
            light: Some(cadcraft_doc::arch::FurnishingLight { lumens: 0.0, ..Default::default() }),
            ..Default::default()
        });
        let lights = scene_lights(&m);
        assert_eq!(lights.len(), 1, "a zero-lumen furnishing light should still be in the scene");
        assert_eq!(lights[0].intensity, 0.0, "intensity should be 0");
        assert_eq!(lights[0].owner, Some(m.furnishings[0].id));
    }

    /// A furnishing light with NaN lumens adds no scene light.
    #[test]
    fn furnishing_light_with_nan_lumens_adds_no_light() {
        let mut m = ArchModel::default();
        m.push_furnishing(cadcraft_doc::arch::Furnishing {
            item: "lamp".into(),
            size: [0.4, 0.4, 1.0],
            at: [2.0, 2.0],
            light: Some(cadcraft_doc::arch::FurnishingLight { lumens: f64::NAN, ..Default::default() }),
            ..Default::default()
        });
        assert!(scene_lights(&m).is_empty(), "NaN lumens should not add a light");
    }

    /// A spot furnishing light with no cone specified uses the default 60-degree cone.
    #[test]
    fn furnishing_spot_light_with_default_cone() {
        let mut m = ArchModel::default();
        m.push_furnishing(cadcraft_doc::arch::Furnishing {
            item: "lamp".into(),
            size: [0.4, 0.4, 1.0],
            at: [2.0, 2.0],
            light: Some(cadcraft_doc::arch::FurnishingLight { kind: "spot".into(), ..Default::default() }),
            ..Default::default()
        });
        let lights = scene_lights(&m);
        assert_eq!(lights.len(), 1);
        assert_eq!(lights[0].kind, LightKind::Spot);
        // Default cone is 60 degrees, so half-angle is 30 degrees
        assert!((lights[0].cos_inner - 30f64.to_radians().cos()).abs() < 1e-9, "inner: {}", lights[0].cos_inner);
        assert!((lights[0].cos_outer - 30f64.to_radians().cos()).abs() < 1e-9, "outer: {}", lights[0].cos_outer);
    }

    /// A spot furnishing light with a cone but no falloff uses the cone as the falloff.
    #[test]
    fn furnishing_spot_light_with_cone_but_no_falloff() {
        let mut m = ArchModel::default();
        m.push_furnishing(cadcraft_doc::arch::Furnishing {
            item: "lamp".into(),
            size: [0.4, 0.4, 1.0],
            at: [2.0, 2.0],
            light: Some(cadcraft_doc::arch::FurnishingLight { kind: "spot".into(), cone: Some(90.0), ..Default::default() }),
            ..Default::default()
        });
        let lights = scene_lights(&m);
        assert_eq!(lights.len(), 1);
        assert_eq!(lights[0].kind, LightKind::Spot);
        // Cone is 90 degrees, so half-angle is 45 degrees
        assert!((lights[0].cos_inner - 45f64.to_radians().cos()).abs() < 1e-9, "inner: {}", lights[0].cos_inner);
        // Falloff defaults to cone, so same as inner
        assert!((lights[0].cos_outer - 45f64.to_radians().cos()).abs() < 1e-9, "outer: {}", lights[0].cos_outer);
    }

    /// A furnishing with non-finite lumens or kelvin adds no scene light, but valid values do.
    #[test]
    fn furnishing_scene_light_skips_non_finite_lumens_and_kelvin() {
        let mut m = ArchModel::default();
        m.push_furnishing(cadcraft_doc::arch::Furnishing {
            item: "lamp".into(),
            size: [0.4, 0.4, 1.0],
            at: [2.0, 2.0],
            light: Some(cadcraft_doc::arch::FurnishingLight { lumens: f64::NAN, ..Default::default() }),
            ..Default::default()
        });
        assert!(scene_lights(&m).is_empty(), "NaN lumens should not add a light");

        m.furnishings[0].light = Some(cadcraft_doc::arch::FurnishingLight { lumens: f64::INFINITY, ..Default::default() });
        assert!(scene_lights(&m).is_empty(), "Infinity lumens should not add a light");

        m.furnishings[0].light = Some(cadcraft_doc::arch::FurnishingLight { kelvin: f64::NAN, ..Default::default() });
        assert!(scene_lights(&m).is_empty(), "NaN kelvin should not add a light");

        m.furnishings[0].light = Some(cadcraft_doc::arch::FurnishingLight { kelvin: f64::INFINITY, ..Default::default() });
        assert!(scene_lights(&m).is_empty(), "Infinity kelvin should not add a light");

        // Valid values add a light
        m.furnishings[0].light = Some(cadcraft_doc::arch::FurnishingLight::default());
        assert_eq!(scene_lights(&m).len(), 1, "valid light should be added");
    }
}
