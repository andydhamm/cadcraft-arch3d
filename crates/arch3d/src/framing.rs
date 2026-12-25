//! Posts and beams: each a prism between two levels, or that prism with the parts it carries. A
//! post's meshes are `column`, `column-pier`, `column-cap` and `column-trim`, a beam's `girder`,
//! `girder-arch`, `girder-key` and `girder-brace`, each with `:<material key>` when it has a
//! material, so neither is taken for a deck's or a railing's posts and beams.

use cadcraft_arch::timber::{arch_curve, arch_rise, clear_span};
use cadcraft_doc::arch::{Beam, BeamArch, BeamEnd, Brace, BraceShape, Level, MaterialRef, Post, PostShape};
use cadcraft_doc::{ArchId, ArchModel};
use cadcraft_geom::Vec2;

use crate::mesh::Mesh;
use crate::planar::{PlaneZ, push_between};
use crate::solid::Frame;
use crate::timber::{Grain, along_axis, push_stack, push_strip};
use crate::{MaterialDef, Scene3d};

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct PostIn {
    pub post: Post,
    pub level: Level,
    /// The floor under it, above the level's. The post's height is its top above the level's floor.
    pub floor: f64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct BeamIn {
    pub beam: Beam,
    pub level: Level,
    /// The height of the underside above the level's floor.
    pub bottom: f64,
    /// Where the faces of the posts at its ends stand, along it; (0, 0) when nothing hangs between them.
    pub clear: (f64, f64),
}

pub(crate) fn post_input(model: &ArchModel, p: &Post) -> PostIn {
    PostIn { post: p.clone(), level: crate::level_for(model, p.level), floor: cadcraft_arch::floor::offset_at(model, p.level, p.at) }
}

pub(crate) fn beam_input(model: &ArchModel, b: &Beam) -> BeamIn {
    let clear = if b.parts.arch.is_some() || b.parts.brace.is_some() { clear_span(model, b) } else { (0.0, 0.0) };
    BeamIn { beam: b.clone(), level: crate::level_for(model, b.level), bottom: model.beam_bottom(b), clear }
}

fn material_of(base: &str, key: Option<&str>) -> String {
    key.and_then(MaterialRef::parse).map_or_else(|| base.to_string(), |m| format!("{base}:{}", m.key()))
}

/// A mesh of the part `base` in material `key`, standing on `level`.
fn part(base: &str, key: Option<&str>, id: ArchId, level: &Level) -> Mesh {
    let mut mesh = Mesh::new(&material_of(base, key), id);
    mesh.level_elevation = level.elevation;
    mesh
}

fn prism(mut mesh: Mesh, level: &Level, ring: &[Vec2], from: f64, height: f64) -> Mesh {
    let z = level.elevation + from;
    push_between(&mut mesh, ring, &[], PlaneZ::flat(z), PlaneZ::flat(z + height));
    mesh
}

fn built(meshes: Vec<Mesh>) -> Vec<Mesh> {
    meshes.into_iter().filter(|m| !m.indices.is_empty() && crate::mesh_is_finite(m)).collect()
}

pub(crate) fn post_meshes(i: &PostIn) -> Vec<Mesh> {
    let height = i.post.height - i.floor;
    if i.post.check().is_err() || height <= 0.0 {
        return Vec::new();
    }
    if !i.post.parts.is_plain() {
        return dressed_post(i);
    }
    let key = i.post.material.as_deref();
    let mut mesh = prism(part("column", key, i.post.id, &i.level), &i.level, &i.post.outline(), i.floor, height);
    if key.is_some() {
        along_axis(&mut mesh, [0.0, 0.0, 1.0]);
    }
    built(vec![mesh])
}

/// How far the trim round a shaft stands out, by height (both as shares): from the floor up for a
/// base, from the top down for a capital.
const TRIM_SQUARE: [(f64, f64); 4] = [(0.0, 1.0), (0.72, 1.0), (0.82, 0.45), (1.0, 0.45)];
/// The same for a round shaft above its square plinth: a half round and a fillet.
const TRIM_ROUND: [(f64, f64); 9] =
    [(0.4, 0.4), (0.44, 0.62), (0.5, 0.76), (0.58, 0.82), (0.66, 0.76), (0.72, 0.62), (0.76, 0.4), (0.76, 0.2), (1.0, 0.2)];
/// The share of a round shaft's trim its plinth or abacus takes.
const PLINTH: f64 = 0.4;

/// A post with a pier, a taper, trim or a second shaft: pier, cap, shafts and trim, each part a mesh
/// of its own per solid.
fn dressed_post(i: &PostIn) -> Vec<Mesh> {
    let (post, parts) = (&i.post, &i.post.parts);
    let (floor, top) = (i.level.elevation + i.floor, i.level.elevation + post.height);
    let mut out = Vec::new();
    let mut foot = floor;
    if let Some(p) = &parts.pier {
        let mut pier = part("column-pier", p.material.as_deref(), post.id, &i.level);
        let ring = post.pier_ring(p.width / 2.0);
        push_stack(&mut pier, &[(ring.clone(), foot), (ring, foot + p.height)], false, false);
        foot += p.height;
        let mut cap = part("column-cap", p.cap_material.as_deref(), post.id, &i.level);
        let half = p.width / 2.0 + p.cap_overhang;
        // The edge of the cap falls away to the outside, so water runs off it.
        let edge = [(half, 0.0), (half, 0.7), (half - p.cap / 2.0, 1.0)];
        let ring = |(half, share): (f64, f64)| (post.pier_ring(half.max(0.005)), foot + p.cap * share);
        push_stack(&mut cap, &edge.map(ring), false, false);
        foot += p.cap;
        out.extend([pier, cap]);
    }
    let (low, high) = (foot + parts.base, top - parts.capital);
    if high - low < 1e-3 {
        return Vec::new();
    }
    let round = post.shape == PostShape::Round;
    let top_size = if parts.top_size > 0.0 { parts.top_size } else { post.size };
    for at in post.shafts() {
        let ring = |size: f64| Post { at, size, ..post.clone() }.outline();
        let mut shaft = part("column", post.material.as_deref(), post.id, &i.level);
        push_stack(&mut shaft, &[(ring(post.size), low), (ring(top_size), high)], round, true);
        out.push(shaft);
        for (height, size, from, up) in [(parts.base, post.size, foot, 1.0), (parts.capital, top_size, top, -1.0)] {
            if height <= 0.0 {
                continue;
            }
            let key = parts.trim_material.as_deref().or(post.material.as_deref());
            let outline = |shares: &[(f64, f64)]| {
                let mut stack: Vec<_> = shares.iter().map(|(z, e)| (ring(size + 2.0 * parts.projection * e), from + up * height * z)).collect();
                if up < 0.0 {
                    stack.reverse();
                }
                stack
            };
            let mut trim = part("column-trim", key, post.id, &i.level);
            if round {
                push_stack(&mut trim, &outline(&TRIM_ROUND), true, false);
                let mut plinth = part("column-trim", key, post.id, &i.level);
                let square = Post { at, shape: PostShape::Square, size: size + 2.0 * parts.projection, ..post.clone() }.outline();
                let (a, b) = (from, from + up * height * PLINTH);
                push_stack(&mut plinth, &[(square.clone(), a.min(b)), (square, a.max(b))], false, false);
                out.push(plinth);
            } else {
                push_stack(&mut trim, &outline(&TRIM_SQUARE), false, false);
            }
            out.push(trim);
        }
    }
    built(out)
}

pub(crate) fn beam_meshes(i: &BeamIn) -> Vec<Mesh> {
    if i.beam.check().is_err() || !i.bottom.is_finite() {
        return Vec::new();
    }
    if !i.beam.parts.is_plain() {
        return dressed_beam(i);
    }
    let key = i.beam.material.as_deref();
    let mut mesh = prism(part("girder", key, i.beam.id, &i.level), &i.level, &i.beam.outline(), i.bottom, i.beam.depth);
    let dir = (i.beam.end - i.beam.start).normalized();
    if key.is_some() && i.beam.curve.is_none() {
        along_axis(&mut mesh, [dir.x, dir.y, 0.0]);
    }
    built(vec![mesh])
}

/// How far the underside of a beam's end is lifted, as a share of its depth, `t` of the way (0 to 1)
/// along the shaped length to its tip.
fn end_lift(end: BeamEnd, t: f64) -> f64 {
    match end {
        BeamEnd::Square => 0.0,
        BeamEnd::Bevel => 0.5 * t,
        BeamEnd::CloudLift => {
            let s = ((t - 0.3) / 0.4).clamp(0.0, 1.0);
            s * s * (3.0 - 2.0 * s) / 3.0
        }
        BeamEnd::Scroll if t < 0.5 => 0.3 * (1.0 - (1.0 - 4.0 * t * t).max(0.0).sqrt()),
        BeamEnd::Scroll => 0.3 + 0.3 * (1.0 - 4.0 * (1.0 - t) * (1.0 - t)).max(0.0).sqrt(),
    }
}

/// Steps along the shaped end of a beam, and along a brace.
const STEPS: usize = 16;

/// A beam with shaped ends, an arch below it or braces: the beam, then each part as a mesh of its own.
fn dressed_beam(i: &BeamIn) -> Vec<Mesh> {
    let (beam, parts) = (&i.beam, &i.beam.parts);
    let Some(frame) = Frame::new(beam.start, beam.end - beam.start, i.level.elevation + i.bottom) else { return Vec::new() };
    let (len, half) = (beam.start.dist(beam.end), beam.width / 2.0);
    let mut out = vec![part("girder", beam.material.as_deref(), beam.id, &i.level)];
    // From the middle of one shaped end to the other, the underside lifted towards both tips.
    let (tip0, tip1) = (-parts.overhang, len + parts.overhang);
    let shaped = if parts.ends == BeamEnd::Square { 0.0 } else { beam.depth.min((tip1 - tip0) / 2.0) };
    let steps = if shaped > 0.0 { STEPS } else { 0 };
    let tail: Vec<(f64, f64)> =
        (0..=steps).map(|k| 1.0 - k as f64 / steps.max(1) as f64).map(|t| (shaped * (1.0 - t), end_lift(parts.ends, t) * beam.depth)).collect();
    let lower: Vec<Vec2> =
        tail.iter().map(|(u, lift)| Vec2::new(tip0 + u, *lift)).chain(tail.iter().rev().map(|(u, lift)| Vec2::new(tip1 - u, *lift))).collect();
    let upper: Vec<Vec2> = lower.iter().map(|p| Vec2::new(p.x, beam.depth)).collect();
    if let Some(m) = out.first_mut() {
        push_strip(m, &lower, &upper, (-half, half), &frame, Grain::Straight);
    }
    if let Some(a) = &parts.arch {
        out.extend(arch_meshes(i, a, &frame));
    }
    if let Some(b) = &parts.brace {
        let key = b.material.as_deref().or(beam.material.as_deref());
        let (lower, upper) = brace_lines(b);
        for (from, way) in [(i.clear.0, 1.0), (i.clear.1, -1.0)] {
            let at = |line: &[Vec2]| line.iter().map(|p| Vec2::new(from + way * p.x, p.y)).collect::<Vec<_>>();
            let grain = if matches!(b.shape, BraceShape::Bracket | BraceShape::Corbel) { Grain::Straight } else { Grain::Along };
            let mut mesh = part("girder-brace", key, beam.id, &i.level);
            push_strip(&mut mesh, &at(&lower), &at(&upper), (-b.width / 2.0, b.width / 2.0), &frame, grain);
            out.push(mesh);
        }
    }
    built(out)
}

/// The arch under a beam and the block at its crown.
fn arch_meshes(i: &BeamIn, a: &BeamArch, frame: &Frame) -> Vec<Mesh> {
    let (u0, u1) = i.clear;
    let rise = arch_rise(a, u1 - u0);
    let Some(curve) = arch_curve(a.shape, u1 - u0, rise) else { return Vec::new() };
    let mid = (u0 + u1) / 2.0;
    let half = if a.width > 0.0 { a.width } else { i.beam.width } / 2.0;
    let place = |c: &[Vec2]| c.iter().map(|p| Vec2::new(mid + p.x, p.y - rise - a.depth)).collect::<Vec<_>>();
    let lower = place(&curve);
    let upper: Vec<Vec2> = if a.open {
        // The same timber all round, square to its curve, cut off at the posts and the beam.
        bend_out(&lower, a.depth).iter().map(|p| Vec2::new(p.x.clamp(u0, u1), p.y.min(0.0))).collect()
    } else {
        lower.iter().map(|p| Vec2::new(p.x, 0.0)).collect()
    };
    let key = a.material.as_deref().or(i.beam.material.as_deref());
    let mut arch = part("girder-arch", key, i.beam.id, &i.level);
    push_strip(&mut arch, &lower, &upper, (-half, half), frame, if a.open { Grain::Along } else { Grain::Straight });
    let mut block = part("girder-key", a.keystone_material.as_deref().or(key), i.beam.id, &i.level);
    if a.keystone > 0.0 {
        // A wedge a little proud of the arch on every side.
        let proud = (0.12 * a.keystone).min(0.03);
        let (low, wide) = (-a.depth - proud, a.keystone / 2.0);
        let ends = |z: f64, w: f64| [Vec2::new(mid - w, z), Vec2::new(mid + w, z)];
        push_strip(&mut block, &ends(low, 0.78 * wide), &ends(0.0, wide), (-half - proud, half + proud), frame, Grain::Straight);
    }
    vec![arch, block]
}

/// `line` moved `by` to the left of travel, square to it at every point.
fn bend_out(line: &[Vec2], by: f64) -> Vec<Vec2> {
    let last = line.len().saturating_sub(1);
    let at = |k: usize| line.get(k.min(last)).copied().unwrap_or_default();
    (0..line.len()).map(|k| at(k) + (at(k + 1) - at(k.saturating_sub(1))).normalized().perp() * by).collect()
}

/// The lower and the upper line of a brace from the face of its post (x = 0) along the beam's
/// underside (y = 0).
fn brace_lines(b: &Brace) -> (Vec<Vec2>, Vec<Vec2>) {
    let (r, d) = (b.reach, b.drop);
    let share = |k: usize| k as f64 / STEPS as f64;
    let quarter = |r: f64, d: f64| {
        move |k: usize| {
            let (s, c) = (std::f64::consts::FRAC_PI_2 * share(k)).sin_cos();
            Vec2::new(b.reach - r * c, d * s - b.drop)
        }
    };
    match b.shape {
        BraceShape::Straight => {
            let long = r.hypot(d);
            let (up, along) = (b.size * long / r, b.size * long / d);
            let lower = vec![Vec2::new(0.0, -d), Vec2::new(r, 0.0)];
            (lower, vec![Vec2::new(0.0, (up - d).min(0.0)), Vec2::new((r - along).max(0.0), 0.0)])
        }
        BraceShape::Curved => {
            let inner = quarter(r - b.size, d - b.size);
            ((0..=STEPS).map(inner).collect(), (0..=STEPS).map(quarter(r, d)).collect())
        }
        BraceShape::Bracket => {
            let lower: Vec<Vec2> = (0..=STEPS).map(quarter(r, d)).collect();
            let upper = lower.iter().map(|p| Vec2::new(p.x, 0.0)).collect();
            (lower, upper)
        }
        BraceShape::Corbel => {
            // From a short foot, a hollow under a round, to a short square nose.
            let lift = |t: f64| end_lift(BeamEnd::Scroll, t) / 0.6;
            let lower: Vec<Vec2> = (0..=STEPS).map(|k| Vec2::new(r * share(k), -d + 0.8 * d * lift(share(k)))).collect();
            let upper = lower.iter().map(|p| Vec2::new(p.x, 0.0)).collect();
            (lower, upper)
        }
    }
}

/// The plain look of a part with no material of its own; `None` for the timber parts, which the
/// renderers know by name.
fn plain_def(base: &str) -> Option<MaterialDef> {
    let stone = |c: [f32; 4]| Some(MaterialDef { base_color: c, roughness: 0.9, ..Default::default() });
    match base {
        "column-pier" => stone([0.32, 0.29, 0.26, 1.0]),
        "column-cap" => stone([0.5, 0.49, 0.46, 1.0]),
        _ => None,
    }
}

/// Add the definitions, with their pictures, of the materials of the posts' and beams' parts to
/// `scene`.
pub(crate) fn materials(model: &ArchModel, scene: &mut Scene3d) {
    let ours = |n: &&String| n.starts_with("column") || n.starts_with("girder");
    let names: std::collections::BTreeSet<String> = scene.meshes.iter().map(|m| &m.material).filter(ours).cloned().collect();
    for name in names {
        let (base, key) = name.split_once(':').unwrap_or((&name, ""));
        let Some(def) = MaterialRef::parse(key).map(|m| crate::paint::ref_def(model, &m)).or_else(|| plain_def(base)) else { continue };
        for key in [&def.texture, &def.normal_texture].into_iter().flatten() {
            if !scene.textures.contains_key(key)
                && let Some(image) = crate::roof_skin::image_of(model, key)
            {
                scene.textures.insert(key.clone(), image);
            }
        }
        scene.materials.insert(name, def);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::incremental::SceneCache;

    fn z_range(meshes: &[Mesh], material: &str) -> (f32, f32) {
        let zs = meshes.iter().filter(|m| m.material == material).flat_map(|m| m.positions.iter().map(|p| p[2]));
        zs.fold((f32::INFINITY, f32::NEG_INFINITY), |(lo, hi), z| (lo.min(z), hi.max(z)))
    }

    #[test]
    fn a_beam_sits_on_its_posts_and_follows_them() {
        let mut m = ArchModel::default();
        for x in [0.0, 3.0] {
            m.push_post(Post { at: Vec2::new(x, 0.0), height: 2.0, ..Default::default() });
        }
        m.push_beam(Beam { start: Vec2::ZERO, end: Vec2::new(3.0, 0.0), ..Default::default() });
        let scene = Scene3d::build(&m);
        assert_eq!(z_range(&scene.meshes, "column"), (0.0, 2.0));
        let (lo, hi) = z_range(&scene.meshes, "girder");
        assert!((lo - 2.0).abs() < 1e-5 && hi > lo, "{lo} {hi}");
        assert!(scene.meshes.iter().all(Mesh::is_manifold));
        let beam = scene.meshes.iter().find(|m| m.material == "girder").map(crate::object_key);
        assert_eq!(beam, Some(crate::ObjectKey::new(crate::ObjectKind::Beam, ArchId(0))));

        // Raising the posts raises the beam in an incremental update too.
        let mut cache = SceneCache::new(&m).0;
        for p in &mut m.posts {
            p.height = 2.5;
        }
        cache.update(&m);
        assert!((z_range(&cache.scene().meshes, "girder").0 - 2.5).abs() < 1e-5);
    }

    use crate::timber::tests::{normals_agree, volume};
    use cadcraft_doc::arch::{ArchShape, BeamParts, Pier, PostParts};

    fn craftsman(at: Vec2) -> Post {
        let pier = Pier { width: 0.5, height: 0.8, cap: 0.1, cap_overhang: 0.05, material: Some("brick".into()), cap_material: None };
        let parts = PostParts { pier: Some(pier), top_size: 0.2, capital: 0.15, projection: 0.03, ..Default::default() };
        Post { at, size: 0.36, height: 2.4, parts, ..Default::default() }
    }

    fn meshes_of(m: &ArchModel) -> Vec<Mesh> {
        let scene = Scene3d::build(m);
        for x in &scene.meshes {
            assert!(x.is_manifold() && volume(x) > 0.0, "{}", x.material);
            assert!(x.uvs.len() == x.positions.len() && x.normals.len() == x.positions.len());
        }
        scene.meshes
    }

    #[test]
    fn a_craftsman_post_stands_on_its_pier_and_tapers_to_its_capital() {
        let mut m = ArchModel::default();
        m.push_post(craftsman(Vec2::new(1.0, 2.0)));
        let all = meshes_of(&m);
        let names: Vec<&str> = all.iter().map(|m| m.material.as_str()).collect();
        assert_eq!(names, ["column-pier:finish:brick", "column-cap", "column", "column-trim"]);
        assert!(all.iter().all(normals_agree));
        for (name, z) in [("column-pier:finish:brick", (0.0, 0.8)), ("column-cap", (0.8, 0.9)), ("column", (0.9, 2.25)), ("column-trim", (2.25, 2.4))]
        {
            let (lo, hi) = z_range(&all, name);
            assert!((f64::from(lo) - z.0).abs() < 1e-6 && (f64::from(hi) - z.1).abs() < 1e-6, "{name} {lo} {hi}");
        }
        let shaft = &all[2];
        let wide = |top: bool| {
            let level = shaft.positions.iter().filter(|p| (p[2] > 2.0) == top).map(|p| p[0]);
            level.clone().fold(f32::MIN, f32::max) - level.fold(f32::MAX, f32::min)
        };
        assert!((wide(false) - 0.36).abs() < 1e-5 && (wide(true) - 0.2).abs() < 1e-5);
        // The grain runs up the shaft, the courses of the pier lie level.
        let axis = |m: &Mesh, k: usize| m.positions.iter().zip(&m.uvs).filter(|(p, uv)| (p[2] - uv[k]).abs() < 1e-5).count();
        assert!(axis(shaft, 0) >= 16 && axis(&all[0], 1) >= 16);
        let bricks = Scene3d::build(&m);
        assert!(bricks.materials.contains_key("column-pier:finish:brick") && bricks.textures.contains_key("finish:brick"));
    }

    #[test]
    fn round_boxed_and_paired_posts_are_closed_and_as_wide_as_they_say() {
        let mut m = ArchModel::default();
        let trimmed = PostParts { base: 0.2, capital: 0.2, projection: 0.05, ..Default::default() };
        m.push_post(Post { shape: PostShape::Round, size: 0.3, parts: PostParts { top_size: 0.25, ..trimmed.clone() }, ..Default::default() });
        m.push_post(Post { at: Vec2::new(3.0, 0.0), size: 0.2, parts: PostParts { pair: 0.4, ..trimmed }, rotation: 90.0, ..Default::default() });
        let all = meshes_of(&m);
        let of = |id: u32| all.iter().filter(move |m| m.object == ArchId(id));
        assert_eq!((of(0).count(), of(1).count()), (5, 6), "a round post has a plinth and an abacus of their own");
        let y = of(1).map(|m| m.bounds().max[1]).fold(f64::MIN, f64::max);
        assert!((y - (0.2 + 0.1 + 0.05)).abs() < 1e-6, "the pair stands along the post's turned axis: {y}");
        assert!(of(0).all(|m| m.bounds().max[0] < 0.2001));
        let top = all.iter().map(|m| m.bounds().max[2]).fold(f64::MIN, f64::max);
        assert!((top - 2.4).abs() < 1e-6);
    }

    fn porch(parts: BeamParts) -> ArchModel {
        let mut m = ArchModel::default();
        for x in [0.0, 3.0] {
            m.push_post(Post { at: Vec2::new(x, 0.0), size: 0.2, height: 2.4, ..Default::default() });
        }
        m.push_beam(Beam { end: Vec2::new(3.0, 0.0), width: 0.1, depth: 0.2, parts, ..Default::default() });
        m
    }

    #[test]
    fn an_arch_fills_the_clear_width_between_the_posts() {
        for shape in ArchShape::ALL {
            for open in [false, true] {
                let arch = BeamArch { shape, rise: 0.6, depth: 0.12, open, keystone: 0.2, ..Default::default() };
                let all = meshes_of(&porch(BeamParts { arch: Some(arch), ..Default::default() }));
                let arch = all.iter().find(|m| m.material == "girder-arch").expect("an arch");
                assert!(normals_agree(arch), "{shape:?} {open}");
                let b = arch.bounds();
                let rise = if shape == ArchShape::Round { 1.4 } else { 0.6 };
                assert!((b.min[0] - 0.1).abs() < 1e-5 && (b.max[0] - 2.9).abs() < 1e-5, "{shape:?} {b:?}");
                assert!((b.min[2] - (2.4 - 0.12 - rise)).abs() < 1e-5 && (b.max[2] - 2.4).abs() < 1e-5, "{shape:?} {b:?}");
                // Open under the crown, solid over it.
                assert!(!crate::probe::probe_mesh(arch, cadcraft_geom::Vec3::new(1.5, 0.0, 2.27)));
                assert!(crate::probe::probe_mesh(arch, cadcraft_geom::Vec3::new(1.5, 0.0, 2.29)));
                // The corner over the haunch is filled or left open.
                assert_eq!(crate::probe::probe_mesh(arch, cadcraft_geom::Vec3::new(0.15, 0.0, 2.38)), !open, "{shape:?} {open}");
                let block = all.iter().find(|m| m.material == "girder-key").expect("a keystone");
                assert!(block.bounds().max[1] > b.max[1] && block.bounds().min[2] < 2.4 - 0.12);
            }
        }
    }

    #[test]
    fn braces_stand_in_both_corners_and_shaped_ends_run_past_the_posts() {
        for shape in BraceShape::ALL {
            let brace = Brace { shape, reach: 0.5, drop: 0.7, ..Default::default() };
            let all = meshes_of(&porch(BeamParts { brace: Some(brace), ..Default::default() }));
            let braces: Vec<&Mesh> = all.iter().filter(|m| m.material == "girder-brace").collect();
            assert_eq!(braces.len(), 2);
            for (m, x) in braces.iter().zip([(0.1, 0.6), (2.4, 2.9)]) {
                let b = m.bounds();
                assert!(normals_agree(m), "{shape:?}");
                assert!((b.min[0] - x.0).abs() < 1e-5 && (b.max[0] - x.1).abs() < 1e-5, "{shape:?} {b:?}");
                assert!((b.min[2] - 1.7).abs() < 1e-5 && (b.max[2] - 2.4).abs() < 1e-5, "{shape:?} {b:?}");
            }
        }
        for ends in BeamEnd::ALL {
            let all = meshes_of(&porch(BeamParts { ends, overhang: 0.4, ..Default::default() }));
            let beam = all.iter().find(|m| m.material == "girder").expect("the beam");
            let b = beam.bounds();
            assert!((b.min[0] + 0.4).abs() < 1e-5 && (b.max[0] - 3.4).abs() < 1e-5 && normals_agree(beam), "{ends:?} {b:?}");
            let low_tip = crate::probe::probe_mesh(beam, cadcraft_geom::Vec3::new(-0.395, 0.0, 2.42));
            assert_eq!(low_tip, ends == BeamEnd::Square, "{ends:?}");
        }
    }

    #[test]
    fn the_cache_follows_a_change_to_the_parts_and_to_the_post_under_an_arch() {
        let mut m = porch(BeamParts { arch: Some(BeamArch::default()), ..Default::default() });
        let mut cache = SceneCache::new(&m).0;
        m.posts[0].size = 0.3;
        cache.update(&m);
        assert_eq!(cache.scene().digest(), Scene3d::build(&m).digest());
        m.posts[1] = Post { id: ArchId(1), ..craftsman(Vec2::new(3.0, 0.0)) };
        m.beams[0].parts = BeamParts { ends: BeamEnd::Scroll, brace: Some(Brace::default()), ..Default::default() };
        cache.update(&m);
        assert_eq!(cache.scene().digest(), Scene3d::build(&m).digest());
    }
}
