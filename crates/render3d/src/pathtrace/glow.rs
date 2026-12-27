//! Surfaces that give off light by themselves, and lamps shut inside their own models.
//!
//! **Glow.** The triangles of every glowing material (a model's `emissive` parts) become one more light,
//! [`LIGHT_GLOW`]: a table in the aux buffer from which the kernel draws a point, each triangle as often
//! as it gives off light. A surface so lights the scene without waiting for a path to find it, which a
//! flame of a few centimetres would take thousands of samples for. A path that does meet it counts by
//! multiple importance sampling (`glow_weight` in `pt/kernel.wgsl`), as an area light's rectangle does.
//!
//! **Shut lamps.** The light of a lamp is a point in its model. Where the model is closed around that
//! point nothing would come out, so its faces that near the light ([`shell_of`]) let its own light pass.
//! A shade that is open somewhere keeps its shadow.

use super::scene_gpu::{
    GpuLight, GpuMaterial, GpuScene, LIGHT_GLOW, LIGHT_POINT, LIGHT_SPOT, MAT_CUTOUT, MAT_EMIT_CAMERA_ONLY, MAT_FROSTED, MAT_GLASS, MAT_GLOW,
    MAT_LAMP,
};
use crate::types::{ArchId, Mesh, Scene3d};
use cadcraft_doc::arch::ImageRgba;
use std::collections::{BTreeMap, BTreeSet};

/// Floats of one glowing triangle in the aux buffer: the share of the light given off up to and with it,
/// its corner and edges, its mean radiance, and 1 when it bounds a closed body, whose inside nobody sees,
/// [`VEILED`] more when only frosted glass shows it.
pub const GLOW_FLOATS: usize = 14;
/// Said of the glow of a lamp whose light is a light of its own: it is no second light, but the frosted glass
/// the camera sees shows it.
const VEILED: f32 = 2.0;
/// Most triangles of the table: where there are more, the ones that give off most are in it.
const MAX_GLOWING: usize = 1 << 16;
/// Points along each side at which a triangle's pictures are read.
const READ_AT: usize = 5;
/// Edge of the pictures these are read from.
const PICTURE_EDGE: u32 = 256;

/// One glowing triangle: its corner and edges, and its mean radiance.
struct Glowing {
    at: [[f32; 3]; 3],
    rgb: [f32; 3],
    /// Its luminance times its area.
    weight: f64,
    closed: bool,
    veiled: bool,
}

/// What a material's pictures leave of its glow over a triangle.
struct Pictures {
    glow: Option<ImageRgba>,
    colour: Option<ImageRgba>,
    /// The share of the surface that is there, and whether half and less of it is a hole.
    alpha: f32,
    holes: bool,
    tile: [f32; 2],
}

fn texel(image: &ImageRgba, uv: [f32; 2]) -> [f32; 4] {
    let at = |v: f32, n: u32| ((v - v.floor()) * n as f32) as usize % n.max(1) as usize;
    let i = (at(uv[1], image.height) * image.width as usize + at(uv[0], image.width)) * 4;
    let byte = |k: usize| image.rgba.get(i + k).copied().unwrap_or(0);
    let linear = |b: u8| crate::textures::srgb_to_linear(b);
    [linear(byte(0)), linear(byte(1)), linear(byte(2)), f32::from(byte(3)) / 255.0]
}

impl Pictures {
    fn of(scene: &Scene3d, material: &str) -> Pictures {
        let small = |key: &Option<String>| {
            let image = scene.image(key.as_deref()?)?;
            let edge = crate::texels::natural_edge([image.width, image.height]).min(PICTURE_EDGE);
            Some(ImageRgba::new(edge, edge, crate::texels::resample_to(&image, edge, crate::texels::Texel::Colour)))
        };
        let Some(def) = scene.materials.get(material) else {
            return Pictures { glow: None, colour: None, alpha: 1.0, holes: false, tile: [1.0; 2] };
        };
        Pictures {
            glow: small(&def.emission_texture),
            colour: if def.blend || def.cutout { small(&def.texture) } else { None },
            alpha: if def.blend && def.base_color[3].is_finite() { def.base_color[3].clamp(0.0, 1.0) } else { 1.0 },
            holes: def.cutout,
            tile: def.tile.map(|t| if t.is_finite() && t > 0.0 { t } else { 1.0 }),
        }
    }

    /// What of each colour is left on average over a triangle with these UVs.
    fn mean(&self, uv: Option<[[f32; 2]; 3]>) -> [f32; 3] {
        let (Some(uv), true) = (uv, self.glow.is_some() || self.colour.is_some()) else { return [self.alpha; 3] };
        let mut sum = [0.0f32; 3];
        let mut points = 0.0;
        for i in 0..READ_AT {
            for j in 0..READ_AT - i {
                let [b, c] = [i, j].map(|k| (k as f32 + 1.0 / 3.0) / READ_AT as f32);
                let at = [0, 1].map(|k| ((1.0 - b - c) * uv[0][k] + b * uv[1][k] + c * uv[2][k]) / self.tile[k]);
                let alpha = self.colour.as_ref().map_or(1.0, |i| texel(i, at)[3]);
                let there = if self.holes { f32::from(alpha >= 0.5) } else { alpha * self.alpha };
                let glow = self.glow.as_ref().map_or([1.0; 4], |i| texel(i, at));
                (0..3).for_each(|k| sum[k] += glow[k] * there);
                points += 1.0;
            }
        }
        sum.map(|s| s / points)
    }
}

/// The radiance of a definition's glow without its picture (nits).
pub fn emission_of(def: &cadcraft_arch3d::MaterialDef) -> [f32; 3] {
    let nits = if def.emission.is_finite() { def.emission.max(0.0) } else { 0.0 };
    def.emission_color.map(|c| if c.is_finite() { (c.max(0.0) * nits).min(1e6) } else { 0.0 })
}

/// Say of `materials` (one a mesh of `scene`, in order) which glow, and how: a lamp's own light stands for
/// what its glowing parts give off, so these are only seen, straight or through the frosted glass of the lamp where
/// that light stands outside it, and one that is switched off is dark. The emitters of a calibration are left to the
/// paths, which it measures.
pub fn mark(scene: &Scene3d, materials: &mut [GpuMaterial]) {
    let shaded = lamps_beside_their_glass(scene, materials);
    let of_symbol = |m: &Mesh| m.material.starts_with("sym:");
    for (m, mesh) in materials.iter_mut().zip(&scene.meshes) {
        if m.emission.iter().all(|c| *c <= 0.0) || m.flags & MAT_EMIT_CAMERA_ONLY != 0 || mesh.material.starts_with("calibrate-") {
            continue;
        }
        if of_symbol(mesh) && scene.lamps_off.contains(&mesh.object) {
            m.emission = [0.0; 3];
        } else if of_symbol(mesh) && scene.lights.iter().any(|l| l.owner == Some(mesh.object)) {
            m.flags |= MAT_EMIT_CAMERA_ONLY | if shaded.contains(&mesh.object) { MAT_GLOW } else { 0 };
        } else {
            m.flags |= MAT_GLOW;
        }
    }
}

/// The lit lamps whose light stands outside the frosted glass of their models, on the rod over a globe for one:
/// it leaves that glass dark.
fn lamps_beside_their_glass(scene: &Scene3d, materials: &[GpuMaterial]) -> BTreeSet<ArchId> {
    let mut glass: BTreeMap<ArchId, Vec<[[f64; 3]; 3]>> = BTreeMap::new();
    for (m, mesh) in materials.iter().zip(&scene.meshes) {
        let lit = || scene.lights.iter().any(|l| l.owner == Some(mesh.object));
        if m.flags & MAT_FROSTED != 0 && mesh.material.starts_with("sym:") && lit() {
            glass.entry(mesh.object).or_default().extend(faces_of(mesh));
        }
    }
    glass.retain(|id, faces| {
        let light = scene.lights.iter().find(|l| l.owner == Some(*id)).map(|l| [l.position.x, l.position.y, l.position.z]);
        light.is_some_and(|at| {
            let shut = (0..DIRECTIONS).filter(|i| faces.iter().any(|f| meets(at, direction(*i), f).is_some())).count();
            shut * 2 < DIRECTIONS
        })
    });
    glass.into_keys().collect()
}

/// Add the light of the glowing surfaces of `scene` to `gpu`, whose `materials` [`mark`] has seen.
pub fn add_light(scene: &Scene3d, gpu: &mut GpuScene) {
    let mut pictures: BTreeMap<&str, Pictures> = BTreeMap::new();
    let mut found: Vec<Glowing> = Vec::new();
    let glows = |m: &GpuMaterial| m.flags & MAT_GLOW != 0;
    for (m, mesh) in gpu.materials.iter().zip(&scene.meshes).filter(|(m, _)| glows(m)) {
        let factor = scene.materials.get(&mesh.material).map_or(m.emission, emission_of);
        let shown = pictures.entry(&mesh.material).or_insert_with(|| Pictures::of(scene, &mesh.material));
        let (closed, veiled) = (is_closed(mesh), m.flags & MAT_EMIT_CAMERA_ONLY != 0);
        found.extend(mesh.indices.chunks_exact(3).filter_map(|g| glowing(mesh, g, factor, shown)).map(|t| Glowing { closed, veiled, ..t }));
    }
    if found.len() > MAX_GLOWING {
        found.sort_by(|a, b| b.weight.total_cmp(&a.weight));
        found.truncate(MAX_GLOWING);
    }
    let whole: f64 = found.iter().map(|t| t.weight).sum();
    let (Ok(at), Ok(count)) = (u32::try_from(gpu.ies.len()), u32::try_from(found.len())) else { return };
    if !(whole > 0.0 && whole.is_finite()) {
        return;
    }
    let mut sum = 0.0;
    for t in &found {
        sum += t.weight;
        gpu.ies.push((sum / whole) as f32);
        gpu.ies.extend(t.at.iter().flatten().chain(&t.rgb));
        gpu.ies.push(f32::from(t.closed) + if t.veiled { VEILED } else { 0.0 });
    }
    gpu.lights.push(GpuLight { kind: LIGHT_GLOW, length: whole as f32, ies_offset: at, ies_h: count, ..Default::default() });
}

fn glowing(mesh: &Mesh, corners: &[u32], factor: [f32; 3], pictures: &Pictures) -> Option<Glowing> {
    let v = triangle(mesh, corners)?;
    let edge = |k: usize| [0, 1, 2].map(|c| v[k][c] - v[0][c]);
    let (e1, e2) = (edge(1), edge(2));
    let uv = |k: usize| mesh.uvs.get(*corners.get(k)? as usize).copied().filter(|t| t.iter().all(|c| c.is_finite()));
    let shown = pictures.mean(uv(0).zip(uv(1)).zip(uv(2)).map(|((a, b), c)| [a, b, c]));
    let rgb = [0, 1, 2].map(|c| factor[c] * shown[c]);
    let c = cross(e1.map(f64::from), e2.map(f64::from));
    let weight = 0.5 * dot(c, c).sqrt() * f64::from(super::luminance(rgb));
    (weight.is_finite() && weight > 0.0).then_some(Glowing { at: [v[0], e1, e2], rgb, weight, closed: false, veiled: false })
}

/// Whether `mesh` bounds a body, its triangles facing out: every edge is run through as often one way as the other.
fn is_closed(mesh: &Mesh) -> bool {
    let mut edges: BTreeMap<([u32; 3], [u32; 3]), i32> = BTreeMap::new();
    let mut volume = 0.0;
    for v in mesh.indices.chunks_exact(3).filter_map(|g| triangle(mesh, g)) {
        // -0 and 0 are one place.
        let bits = v.map(|p| p.map(|c| (c + 0.0).to_bits()));
        for (a, b) in [(0, 1), (1, 2), (2, 0)] {
            let (from, to) = (bits[a], bits[b]);
            let (key, way) = if from < to { ((from, to), 1) } else { ((to, from), -1) };
            *edges.entry(key).or_default() += way;
        }
        let [a, b, c] = v.map(|p| p.map(f64::from));
        volume += dot(a, cross(b, c));
    }
    volume > 0.0 && edges.values().all(|n| *n == 0)
}

fn triangle(mesh: &Mesh, corners: &[u32]) -> Option<[[f32; 3]; 3]> {
    let at = |k: usize| mesh.positions.get(*corners.get(k)? as usize).copied().filter(|p| p.iter().all(|c| c.is_finite()));
    Some([at(0)?, at(1)?, at(2)?])
}

fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// Directions in which a lamp's model is tried for a way out, and the share of them that must be shut.
const DIRECTIONS: usize = 256;
const SHUT: f64 = 0.98;
/// Shells one in the other: a bulb in a globe in a lantern.
const MAX_SHELLS: usize = 4;

/// Direction `i`, evenly over the sphere, a few spread over all of it first: an open lamp is told by these.
fn direction(i: usize) -> [f64; 3] {
    let golden = std::f64::consts::PI * (3.0 - 5f64.sqrt());
    let i = (i * 101) % DIRECTIONS;
    let z = 1.0 - (2.0 * i as f64 + 1.0) / DIRECTIONS as f64;
    let (r, a) = ((1.0 - z * z).sqrt(), golden * i as f64);
    [r * a.cos(), r * a.sin(), z]
}

/// The triangles of `mesh`, a corner and two edges each.
fn faces_of(mesh: &Mesh) -> impl Iterator<Item = [[f64; 3]; 3]> + '_ {
    mesh.indices.chunks_exact(3).filter_map(|g| triangle(mesh, g)).map(|v| {
        let [a, b, c] = v.map(|p| p.map(f64::from));
        [a, [b[0] - a[0], b[1] - a[1], b[2] - a[2]], [c[0] - a[0], c[1] - a[1], c[2] - a[2]]]
    })
}

/// How far from `light` the model around it is closed (m); 0 where light finds a way out. `faces` are the
/// opaque triangles of the model, a corner and two edges each.
fn shell_of(light: [f64; 3], faces: &[[[f64; 3]; 3]]) -> f64 {
    let mut hits: Vec<Vec<f64>> = Vec::with_capacity(DIRECTIONS);
    for i in 0..DIRECTIONS {
        let d = direction(i);
        let mut met: Vec<f64> = faces.iter().filter_map(|t| meets(light, d, t)).collect();
        met.sort_by(f64::total_cmp);
        hits.push(met);
        if i == 31 && hits.iter().filter(|h| h.is_empty()).count() > 4 {
            return 0.0;
        }
    }
    let mut shell = 0.0;
    for _ in 0..MAX_SHELLS {
        let next: Vec<f64> = hits.iter().filter_map(|h| h.iter().copied().find(|t| *t > shell)).collect();
        if (next.len() as f64) < SHUT * DIRECTIONS as f64 {
            break;
        }
        // Past the thickness of its wall.
        shell = next.iter().copied().fold(shell, f64::max) * 1.02 + 0.002;
    }
    shell
}

/// Where the ray meets a triangle.
fn meets(o: [f64; 3], d: [f64; 3], [v0, e1, e2]: &[[f64; 3]; 3]) -> Option<f64> {
    let p = cross(d, *e2);
    let det = dot(*e1, p);
    if det.abs() < 1e-14 {
        return None;
    }
    let s = [o[0] - v0[0], o[1] - v0[1], o[2] - v0[2]];
    let u = dot(s, p) / det;
    let q = cross(s, *e1);
    let v = dot(d, q) / det;
    let t = dot(*e2, q) / det;
    (u >= 0.0 && v >= 0.0 && u + v <= 1.0 && t > 1e-6).then_some(t)
}

/// Let the light of each lamp that is shut in its own model through the model around it: its faces get
/// [`MAT_LAMP`] and the light the distance they pass at (`width`). `lights` are the packed `scene.lights`.
pub fn open_shut_lamps(scene: &Scene3d, materials: &mut [GpuMaterial], lights: &mut [GpuLight]) {
    let owned: BTreeMap<ArchId, usize> = scene.lights.iter().enumerate().filter_map(|(i, l)| Some((l.owner?, i))).collect();
    if owned.is_empty() {
        return;
    }
    let mut parts: BTreeMap<ArchId, Vec<usize>> = BTreeMap::new();
    for (i, mesh) in scene.meshes.iter().enumerate().filter(|(_, m)| m.material.starts_with("sym:") && owned.contains_key(&m.object)) {
        parts.entry(mesh.object).or_default().push(i);
    }
    for (id, meshes) in parts {
        let Some(light) = owned.get(&id).and_then(|i| scene.lights.get(*i)) else { continue };
        let at = [light.position.x, light.position.y, light.position.z];
        let opaque = |i: &&usize| materials.get(**i).is_some_and(|m| m.flags & (MAT_GLASS | MAT_CUTOUT) == 0);
        let faces: Vec<[[f64; 3]; 3]> = meshes.iter().filter(opaque).filter_map(|i| scene.meshes.get(*i)).flat_map(faces_of).collect();
        let shell = shell_of(at, &faces);
        if shell <= 0.0 {
            continue;
        }
        let place = [at[0] as f32, at[1] as f32, at[2] as f32];
        for l in lights.iter_mut().filter(|l| l.position == place && matches!(l.kind, LIGHT_POINT | LIGHT_SPOT)) {
            l.width = shell as f32;
        }
        for i in meshes {
            if let Some(m) = materials.get_mut(i) {
                m.flags |= MAT_LAMP;
            }
        }
    }
}

#[cfg(test)]
#[path = "glow_tests.rs"]
mod tests;
