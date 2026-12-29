//! A scene whose copies share one geometry looks as it does with every copy drawn from its own.

use crate::camera::{Camera, FullCamera};
use crate::light::Light;
use crate::lit_frame::Lighting;
use crate::offscreen::{Offscreen, RenderOptions, Style};
use crate::types::{ArchId, Mesh, Scene3d};
use cadcraft_arch3d::copies::Copies;
use cadcraft_doc::ArchModel;
use cadcraft_doc::arch::{Furnishing, ImageRgba, MaterialRef, Paint, PartImages, SymbolMesh, SymbolPart};
use cadcraft_geom::Vec3;

/// A bush: a stem and `leaves` slanting leaves around it, whose picture has a hole in each corner.
fn bush(leaves: u32) -> SymbolMesh {
    let mut crown = SymbolPart { texture: Some(0), name: "leaves".into(), roughness: 0.8, base_color: [1.0; 4], ..Default::default() };
    for k in 0..leaves {
        let (turn, up) = (k as f32 * 2.4, 0.3 + 1.2 * k as f32 / leaves as f32);
        let r = 0.15 + 0.45 * (1.6 - up);
        let at = |along: f32, side: f32, z: f32| {
            let (s, c) = turn.sin_cos();
            [c * along - s * side, s * along + c * side, z]
        };
        let base = crown.positions.len() as u32;
        crown.positions.extend([at(0.05, -0.08, up), at(r, -0.08, up + 0.1), at(r, 0.08, up + 0.13), at(0.05, 0.08, up + 0.02)]);
        crown.normals.extend([[0.0, 0.0, 1.0]; 4]);
        crown.uvs.extend([[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]]);
        crown.indices.extend([0, 1, 2, 0, 2, 3].map(|i| base + i));
    }
    let mut stem = SymbolPart { name: "stem".into(), roughness: 0.9, base_color: [0.4, 0.2, 0.1, 1.0], ..Default::default() };
    for k in 0..8u32 {
        let (s, c) = (k as f32 * std::f32::consts::FRAC_PI_4).sin_cos();
        stem.positions.extend([[0.06 * c, 0.06 * s, 0.0], [0.03 * c, 0.03 * s, 1.4]]);
        stem.normals.extend([[c, s, 0.0]; 2]);
        let (a, b) = (2 * k, 2 * ((k + 1) % 8));
        stem.indices.extend([a, b, b + 1, a, b + 1, a + 1]);
    }
    let texels = (0..64u32).flat_map(|i| if (i % 8 < 2) && i / 8 < 2 { [0, 0, 0, 0] } else { [60 + (i % 8) as u8 * 20, 160, 50, 255] });
    let picture = ImageRgba { width: 8, height: 8, rgba: texels.collect(), ..Default::default() };
    SymbolMesh { key: "bush".into(), parts: vec![stem, crown], textures: vec![picture], ..Default::default() }
}

/// Ten bushes of three sizes, turned and mirrored, one of them painted.
pub(crate) fn garden(leaves: u32) -> Scene3d {
    let mut m = ArchModel::default();
    let bush = bush(leaves);
    let e = bush.extents();
    m.symbols.insert("bush".into(), bush);
    for k in 0..10u32 {
        let size = [[1.0, 1.0, 1.0], [1.3, 0.9, 1.1], [0.8, 0.8, 1.5]][k as usize % 3];
        m.furnishings.push(Furnishing {
            id: ArchId(k),
            symbol: "bush".into(),
            name: "Bush".into(),
            at: [f64::from(k % 5) * 1.1 - 2.2, f64::from(k / 5) * 1.6],
            rotation: f64::from(k) * 37.0,
            size: [0, 1, 2].map(|i| e[i] * size[i]),
            mirrored: k % 4 == 1,
            ..Default::default()
        });
    }
    m.paints.insert("furnishing/f3/0".into(), Paint { material: Some(MaterialRef::Colour([200, 40, 40])), ..Default::default() });
    Scene3d::build(&m)
}

pub(crate) fn garden_camera() -> Camera {
    Camera::Full(FullCamera::new(Vec3::new(1.5, -5.0, 2.2), Vec3::new(0.0, 0.6, 0.6), 50.0))
}

/// The share of pixels whose largest channel difference is above `more`, and the largest of all.
pub(crate) fn differing(a: &[u8], b: &[u8], more: u8) -> (f64, u8) {
    assert_eq!(a.len(), b.len());
    let most = |(p, q): (&[u8], &[u8])| p.iter().zip(q).map(|(x, y)| x.abs_diff(*y)).max().unwrap_or(0);
    let all: Vec<u8> = a.chunks_exact(4).zip(b.chunks_exact(4)).map(most).collect();
    (all.iter().filter(|d| **d > more).count() as f64 / all.len() as f64, all.iter().copied().max().unwrap_or(0))
}

/// The view of `scene` with a geometry shared when that saves `worth` triangles, and the vertices held.
fn view(scene: &Scene3d, worth: usize, style: Style, sun: bool) -> Option<(Vec<u8>, u32)> {
    let (device, queue) = crate::gputest::shared_device()?;
    let mut off = Offscreen::with_device(device, queue, (320, 240));
    off.worth_sharing = worth;
    let camera = garden_camera();
    let light = Light { dir: [0.4, -0.5, 0.77], ..Light::DEFAULT };
    let lighting = Lighting { sun: Some(light), sun_shadow: sun, ..Default::default() };
    let frame = if sun { off.lit_frame(scene, 1, [1.5, -5.0, 2.2], &lighting, true) } else { None };
    off.render_with(scene, 1, &camera, &light, &RenderOptions { lit: frame.as_ref(), style, ground: true, ..Default::default() });
    let vertices = off.meshes.as_ref().map(|(_, m)| m.vertex_count)?;
    Some((off.read_rgba().unwrap(), vertices))
}

#[test]
fn shared_copies_look_like_their_own_in_every_style() {
    let scene = garden(60);
    assert_eq!(Copies::of(&scene, 1).copies.len(), 10);
    for (style, sun) in [
        (Style::Shaded, true),
        (Style::Shaded, false),
        (Style::ShadedEdges, true),
        (Style::HiddenLine, false),
        (Style::GlassHouse, false),
        (Style::Clay, true),
        (Style::Technical, false),
        (Style::LineDrawing, false),
        (Style::Vector, true),
        (Style::Watercolor, true),
        (Style::Duotone, true),
    ] {
        let Some((own, all)) = view(&scene, usize::MAX, style, sun) else { return };
        let Some((shared, once)) = view(&scene, 1, style, sun) else { return };
        assert_eq!(all - 4, 10 * (once - 4), "the ground's four corners and one bush instead of ten");
        assert!(!crate::offscreen::pixels_are_uniform(&own));
        let (share, most) = differing(&own, &shared, 2);
        eprintln!("{style:?} sun {sun}: {share:.5} of the pixels differ, by {most} at most");
        assert!(share < 0.002, "{style:?}: {share} of the pixels differ, by {most} at most");
    }
}

#[test]
fn shared_copies_look_like_their_own_in_a_final_still() {
    let mut scene = garden(60);
    scene.lights = Vec::new();
    let Some((device, queue)) = crate::gputest::shared_device() else { return };
    let mut still = |worth: usize| {
        let mut off = Offscreen::with_device(device.clone(), queue.clone(), (16, 16));
        off.worth_sharing = worth;
        let light = Light { dir: [0.4, -0.5, 0.77], ..Light::DEFAULT };
        let lighting = Lighting { sun: Some(light), sun_shadow: true, ..Default::default() };
        let png = crate::final_render::render_final(&mut off, &scene, 1, &garden_camera(), &lighting, true, (160, 120)).unwrap();
        crate::offscreen::png_rgba(&png).unwrap()
    };
    let (share, most) = differing(&still(usize::MAX), &still(1), 2);
    assert!(share < 0.002, "{share} of the pixels differ, by {most} at most");
}

/// The corners and triangles of the box from `a` to `b`, closed, its faces turned outward.
fn block(a: [f32; 3], b: [f32; 3]) -> (Vec<[f32; 3]>, Vec<[f32; 3]>, Vec<u32>) {
    let (mut positions, mut normals, mut indices) = (Vec::new(), Vec::new(), Vec::new());
    for axis in 0..3 {
        for (at, out) in [(a[axis], -1.0f32), (b[axis], 1.0)] {
            let (u, v) = ((axis + 1) % 3, (axis + 2) % 3);
            let base = positions.len() as u32;
            for (p, q) in [(a[u], a[v]), (b[u], a[v]), (b[u], b[v]), (a[u], b[v])] {
                let mut c = [0.0; 3];
                (c[axis], c[u], c[v]) = (at, p, q);
                positions.push(c);
                let mut n = [0.0; 3];
                n[axis] = out;
                normals.push(n);
            }
            let ring = if out > 0.0 { [0, 1, 2, 0, 2, 3] } else { [0, 2, 1, 0, 3, 2] };
            indices.extend(ring.map(|k| base + k));
        }
    }
    (positions, normals, indices)
}

fn block_mesh(material: &str, object: u32, a: [f32; 3], b: [f32; 3]) -> Mesh {
    let (positions, normals, indices) = block(a, b);
    let uvs = vec![[0.0; 2]; positions.len()];
    Mesh { positions: positions.into(), normals: normals.into(), uvs: uvs.into(), indices: indices.into(), ..Mesh::new(material, ArchId(object)) }
}

/// `scene` in a room with a window toward the camera: a pane before it, a ceiling and a floor.
fn behind_a_window(mut scene: Scene3d) -> Scene3d {
    scene.meshes.push(block_mesh("window-glass", 50, [-4.0, -1.21, -0.5], [4.0, -1.2, 3.0]));
    scene.meshes.push(block_mesh("ceiling", 51, [-4.0, -1.0, 2.9], [4.0, 3.0, 2.95]));
    let around = [[-4.0, -1.0], [4.0, -1.0], [4.0, 3.0], [-4.0, 3.0]].map(|[x, y]| cadcraft_geom::Vec2::new(x, y));
    scene.spaces.extend(cadcraft_arch3d::spaces::Space::new(ArchId(51), &[&around], -0.1, [0.0, 0.0, 2.97]));
    scene.meshes.push(block_mesh("floor", 51, [-4.0, -1.0, -0.02], [4.0, 3.0, 0.01]));
    scene
}

/// Ten lanterns, turned, of three sizes and some mirrored, clear of the ground: a clear glass box, a rod
/// in it and, over it, a shade that lets a share of the light through.
fn lanterns(shade_alpha: f32) -> Scene3d {
    let part = |name: &str, base_color, a, b| {
        let (positions, normals, indices) = block(a, b);
        SymbolPart {
            name: name.into(),
            roughness: 0.6,
            base_color,
            uvs: vec![[0.0; 2]; positions.len()],
            positions,
            normals,
            indices,
            ..Default::default()
        }
    };
    let rod = part("rod", [0.8, 0.1, 0.1, 1.0], [-0.05, -0.08, 0.05], [0.05, 0.08, 0.8]);
    let case = part("case", [1.0; 4], [-0.3, -0.2, 0.0], [0.3, 0.25, 0.9]);
    let shade = SymbolPart {
        images: PartImages { blend: true, ..Default::default() },
        ..part("shade", [0.2, 0.3, 0.9, shade_alpha], [-0.35, -0.3, 0.95], [0.35, 0.3, 1.1])
    };
    let lantern = SymbolMesh { key: "lantern".into(), parts: vec![rod, case, shade], ..Default::default() };
    let e = lantern.extents();
    let mut m = ArchModel::default();
    m.symbols.insert("lantern".into(), lantern);
    for k in 0..10u32 {
        let size = [[1.0, 1.0, 1.0], [1.3, 0.9, 1.1], [0.8, 0.8, 1.5]][k as usize % 3];
        m.furnishings.push(Furnishing {
            id: ArchId(k),
            symbol: "lantern".into(),
            name: "Lantern".into(),
            at: [f64::from(k % 5) * 1.0 - 2.0, f64::from(k / 5) * 1.3],
            rotation: f64::from(k) * 37.0,
            size: [0, 1, 2].map(|i| e[i] * size[i]),
            mirrored: k % 4 == 1,
            elevation: 0.05,
            ..Default::default()
        });
    }
    let mut scene = Scene3d::build(&m);
    for mesh in scene.meshes.iter_mut().filter(|m| m.material.ends_with(":1")) {
        mesh.material = "glass".into();
    }
    scene
}

/// The view of `scene` by day under a blue sky, with a geometry shared when that saves `worth` triangles.
fn view_by_day(scene: &Scene3d, worth: usize) -> Option<Vec<u8>> {
    let (device, queue) = crate::gputest::shared_device()?;
    let mut off = Offscreen::with_device(device, queue, (320, 240));
    off.worth_sharing = worth;
    let light = Light { dir: [0.4, -0.5, 0.77], ..Light::DEFAULT };
    let env = std::sync::Arc::new(crate::environment::Environment::uniform([3000.0, 5000.0, 12_000.0], 32, 16));
    let lighting = Lighting { sun: Some(light), environment: Some(env), ..Default::default() };
    let frame = off.lit_frame(scene, 1, [1.5, -5.0, 2.2], &lighting, true).expect("a lit frame");
    off.render_with(scene, 1, &garden_camera(), &light, &RenderOptions { lit: Some(&frame), ground: true, ..Default::default() });
    Some(off.read_rgba().unwrap())
}

#[test]
fn shared_copies_behind_a_window_and_of_glass_look_like_their_own() {
    for (name, scene, copies) in [
        ("bushes behind a window", behind_a_window(garden(60)), 10),
        ("lanterns", lanterns(0.4), 10),
        ("lanterns in a room", behind_a_window(lanterns(0.4)), 10),
    ] {
        assert_eq!(Copies::of(&scene, 1).copies.len(), copies, "{name}");
        let (Some(own), Some(shared)) = (view_by_day(&scene, usize::MAX), view_by_day(&scene, 1)) else { return };
        assert!(!crate::offscreen::pixels_are_uniform(&own));
        let (share, most) = differing(&own, &shared, 2);
        eprintln!("{name}: {share:.5} of the pixels differ, by {most} at most");
        assert!(share < 0.002, "{name}: {share} of the pixels differ, by {most} at most");
    }
    // The window and the room do show: with neither, the picture is another.
    let (Some(open), Some(room)) = (view_by_day(&garden(60), 1), view_by_day(&behind_a_window(garden(60)), 1)) else { return };
    assert!(differing(&open, &room, 8).0 > 0.2);
}

mod path {
    use super::{differing, garden, garden_camera};
    use crate::gputest::{shared_compute, shared_compute_rq};
    use crate::light::Light;
    use crate::lit_frame::Lighting;
    use crate::pathtrace::maps::MapPlan;
    use crate::pathtrace::scene_gpu::{GpuFrame, GpuProbe, GpuScene, build_with};
    use crate::pathtrace::tracer::{run_entry, run_entry_rq, upload_scene};
    use crate::pathtrace::{ComputeGpu, PathOptions, PathStatus, PathTracer};
    use crate::types::Scene3d;
    use cadcraft_arch3d::copies::{Copies, off_by};

    /// Rays from all around the garden into it, a few along its axes.
    fn rays() -> Vec<GpuProbe> {
        let mut out = Vec::new();
        for k in 0..2000u32 {
            let (turn, up) = (k as f32 * 2.399_963, (k % 41) as f32 / 20.0 - 0.6);
            let point = [6.0 * turn.cos(), 0.8 + 6.0 * turn.sin(), 1.0 + 2.0 * up];
            let to = [(k % 23) as f32 * 0.2 - 2.2, (k % 11) as f32 * 0.16, (k % 7) as f32 * 0.2];
            let d = [0, 1, 2].map(|i| to[i] - point[i]);
            let len = d.iter().map(|v| v * v).sum::<f32>().sqrt();
            out.push(GpuProbe { point, normal: d.map(|v| v / len), ..Default::default() });
        }
        for x in 0..12 {
            out.push(GpuProbe { point: [x as f32 * 0.4 - 2.2, 0.0, 5.0], normal: [0.0, 0.0, -1.0], ..Default::default() });
            out.push(GpuProbe { point: [x as f32 * 0.4 - 2.2, -5.0, 0.7], normal: [0.0, 1.0, 0.0], ..Default::default() });
        }
        out
    }

    /// The scene with every copy's triangles and with them held once.
    fn both(scene: &Scene3d) -> (GpuScene, GpuScene) {
        let build = |worth| build_with(scene, true, None, &MapPlan::default(), &Copies::of(scene, worth));
        (build(usize::MAX), build(1))
    }

    /// The rays `hits` (distance, or below 0) answers otherwise than the plain tree does.
    fn unlike(own: &GpuScene, hits: &[f32]) -> usize {
        let near = 4.0 * off_by(6.0) as f32;
        let agree = |(ray, t): (&GpuProbe, &f32)| match own.trace_cpu(ray.point, ray.normal, f32::MAX) {
            // A grazed leaf lies nearly along the ray: a small step across it is a long one along.
            Some(h) => (h.t - t).abs() <= near * 50.0,
            None => *t < 0.0,
        };
        rays().iter().zip(hits).filter(|p| !agree(*p)).count()
    }

    #[test]
    fn a_ray_strikes_a_shared_copy_where_it_strikes_its_own() {
        let scene = garden(60);
        let (own, shared) = both(&scene);
        assert_eq!((own.copies.len(), own.shared.len()), (0, 0));
        assert_eq!((shared.copies.len(), shared.shared.len()), (10, 1));
        // Two of the triangles are the ground's.
        assert_eq!(own.tris.len() - 2, 10 * (shared.tris.len() - 2));
        assert_eq!(shared.shared[0], 2..shared.tris.len());
        let hits: Vec<_> = rays().iter().map(|r| shared.trace_cpu(r.point, r.normal, f32::MAX)).collect();
        let t: Vec<f32> = hits.iter().map(|h| h.map_or(-1.0, |h| h.t)).collect();
        assert!(hits.iter().flatten().filter(|h| h.copy > 0).count() > 500);
        assert!(unlike(&own, &t) <= 2, "{} rays of {} strike elsewhere", unlike(&own, &t), t.len());
        // Every copy is struck, and what is struck has the copy's own material.
        for k in 1..=10u32 {
            assert!(hits.iter().flatten().any(|h| h.copy == k), "copy {k}");
        }
        for (ray, h) in rays().iter().zip(&hits).filter_map(|(r, h)| Some((r, (*h)?))).filter(|(_, h)| h.copy > 0) {
            let Some(plain) = own.trace_cpu(ray.point, ray.normal, f32::MAX).filter(|p| (p.t - h.t).abs() < 1e-5) else { continue };
            let base = shared.nodes[shared.nodes.len() - 4 * h.copy as usize + 3].count;
            assert_eq!(own.tris[plain.tri as usize].material, base + shared.tris[h.tri as usize].material);
        }
    }

    fn traced(gpu: &ComputeGpu, scene: &GpuScene, rq: bool) -> Vec<f32> {
        traced_rays(gpu, scene, rq, &rays())
    }

    /// The distance each of `rays` goes in a kernel, or below 0.
    fn traced_rays(gpu: &ComputeGpu, scene: &GpuScene, rq: bool, rays: &[GpuProbe]) -> Vec<f32> {
        let buffers = upload_scene(gpu, scene);
        let frame = GpuFrame { probe_count: rays.len() as u32, ..Default::default() };
        let run = if rq {
            run_entry_rq(gpu, scene, &buffers, "traverse_test_main", &frame, rays)
        } else {
            run_entry(gpu, &buffers, "traverse_test_main", &frame, rays)
        };
        run.unwrap().iter().map(|h| h[0]).collect()
    }

    #[test]
    fn both_kernels_strike_shared_copies_where_the_cpu_does() {
        let scene = garden(60);
        let (own, shared) = both(&scene);
        if let Some(gpu) = shared_compute() {
            let got = unlike(&own, &traced(&gpu, &shared, false));
            assert!(got <= 2, "{got} rays strike elsewhere");
        }
        if let Some(gpu) = shared_compute_rq().filter(|g| g.ray_query) {
            for s in [&own, &shared] {
                let got = unlike(&own, &traced(&gpu, s, true));
                assert!(got <= 6, "{got} ray queries strike elsewhere");
            }
        } else {
            eprintln!("SKIP: no ray queries on this device");
        }
    }

    #[test]
    fn what_is_weighed_is_what_is_held() {
        use crate::pathtrace::scene_gpu::{GpuTri, build_fitting};
        let mut scene = garden(60);
        let size = std::mem::size_of::<GpuTri>() as u64;
        // Room for 200 triangles: one bush of 136 fits, two do not.
        let limits = wgpu::Limits { max_storage_buffer_binding_size: 200 * size, ..Default::default() };
        let build = |scene: &Scene3d| build_fitting(scene, false, None, &MapPlan::default(), &Copies::of(scene, 1), &limits);
        let one = build(&scene).unwrap();
        assert_eq!((one.tris.len(), one.kept.iter().sum::<usize>()), (136, 136));
        // Bushes with panes for leaves carry other flags, so theirs is a geometry of its own.
        for m in scene.meshes.iter_mut().filter(|m| m.object.0 >= 7 && m.material.ends_with(":1")) {
            m.material = "glass".into();
        }
        let why = build(&scene).unwrap_err();
        assert!(why.starts_with("the scene is too big") && why.contains("triangles take"), "{why}");
        // 272 triangles, among which the panes count as openings.
        assert!(why.contains("take 17,408 bytes") && why.contains("10 x Bush (152 triangles, held once for their copies)"), "{why}");
        let all = build_with(&scene, false, None, &MapPlan::default(), &Copies::of(&scene, 1));
        assert_eq!((all.tris.len(), all.shared.len()), (272, 2));
    }

    /// Five wavy panels 0.48 m wide of 28,800 triangles each, 4 mm a side, whose symbol is drawn at `unit`
    /// to the metre.
    fn fine_panels(unit: f64) -> Scene3d {
        use cadcraft_doc::arch::{Furnishing, SymbolMesh, SymbolPart};
        let n = 120u32;
        let mut part = SymbolPart { name: "p".into(), base_color: [0.8, 0.3, 0.2, 1.0], ..Default::default() };
        for k in 0..(n + 1) * (n + 1) {
            let (x, z) = (f64::from(k % (n + 1)) / f64::from(n) - 0.5, f64::from(k / (n + 1)) / f64::from(n));
            part.positions.push([x * 0.48, 0.02 * (x * 40.0).sin(), z * 0.48].map(|v| (v * unit) as f32));
            part.normals.push([0.0, -1.0, 0.0]);
            part.uvs.push([0.0, 0.0]);
            if k % (n + 1) < n && k / (n + 1) < n {
                part.indices.extend([k, k + 1, k + n + 2, k, k + n + 2, k + n + 1]);
            }
        }
        let symbol = SymbolMesh { key: "s".into(), parts: vec![part], ..Default::default() };
        let size = symbol.extents().map(|v| v / unit);
        let mut m = cadcraft_doc::ArchModel::default();
        m.symbols.insert("s".into(), symbol);
        for k in 0..5u32 {
            let at = [f64::from(k) * 0.55 - 1.1, 0.0];
            let id = cadcraft_doc::ArchId(k);
            m.furnishings.push(Furnishing { id, symbol: "s".into(), at, rotation: f64::from(k) * 9.0, size, ..Default::default() });
        }
        Scene3d::build(&m)
    }

    #[test]
    fn a_finely_meshed_symbol_loses_nothing_whatever_unit_it_is_drawn_in() {
        use cadcraft_arch3d::pick::Bvh;
        use cadcraft_geom::Vec3;
        let d = Vec3::new(0.05, 1.0, 0.01);
        let d = d * (1.0 / d.len());
        let rays: Vec<GpuProbe> = (0..2000u32)
            .map(|k| {
                let point = [(k % 100) as f32 * 0.027 - 1.35, -2.0, (k / 100) as f32 * 0.0234 + 0.003];
                GpuProbe { point, normal: [d.x as f32, d.y as f32, d.z as f32], ..Default::default() }
            })
            .collect();
        for unit in [1.0, 0.1, 0.01, 0.001, 39.37, 1000.0] {
            let scene = fine_panels(unit);
            let (own, shared) = both(&scene);
            assert_eq!(shared.copies.len(), 5, "unit {unit}");
            assert_eq!(shared.tris.len() - 2, 28_800, "unit {unit}: no triangle is too small to keep");
            let strikes = |g: &GpuScene| rays.iter().filter(|r| r.normal[1] > 0.0 && g.trace_cpu(r.point, r.normal, 2.5).is_some()).count();
            let (a, b) = (strikes(&own), strikes(&shared));
            assert!(a > 1500 && a.abs_diff(b) <= 2, "unit {unit}: {a} rays strike the panels and {b} the shared one");
            let (pa, pb) = (Bvh::sharing(&scene, usize::MAX), Bvh::sharing(&scene, 1));
            let picks =
                |t: &Bvh| rays.iter().filter(|r| t.ray(Vec3::new(r.point[0].into(), r.point[1].into(), r.point[2].into()), d, 2.5).is_some()).count();
            assert!(picks(&pa).abs_diff(picks(&pb)) <= 2, "unit {unit}: {} picks and {}", picks(&pa), picks(&pb));
            for (gpu, rq) in [(shared_compute(), false), (shared_compute_rq().filter(|g| g.ray_query), true)] {
                let Some(gpu) = gpu else { continue };
                let struck = traced_rays(&gpu, &shared, rq, &rays).iter().filter(|t| (0.0..2.5).contains(*t)).count();
                assert!(struck.abs_diff(a) <= 2, "unit {unit}, ray queries {rq}: {struck} rays strike, not {a}");
            }
        }
    }

    fn still(gpu: &ComputeGpu, scene: &Scene3d, opts: &PathOptions) -> Vec<u8> {
        let light = Light { dir: [0.4, -0.5, 0.77], ..Light::DEFAULT };
        let lighting = Lighting { sun: Some(light), ..Default::default() };
        let mut t = PathTracer::new(gpu, scene, &garden_camera(), &lighting, true, (96, 72), opts, None).unwrap();
        loop {
            match t.step(gpu) {
                PathStatus::Running { .. } => {}
                PathStatus::Done { rgba, .. } => return rgba,
                other => panic!("{other:?}"),
            }
        }
    }

    #[test]
    fn a_path_traced_still_of_shared_copies_is_the_one_of_their_own() {
        let scene = garden(40);
        for rt in [false, true] {
            let Some(gpu) = (if rt { shared_compute_rq().filter(|g| g.ray_query) } else { shared_compute() }) else { continue };
            for edges in [cadcraft_doc::arch::EdgeMode::Off, cadcraft_doc::arch::EdgeMode::Radius(0.02)] {
                let opts = PathOptions { spp: 16, bounces: 2, denoise: false, rt, edges, ..Default::default() };
                let own = still(&gpu, &scene, &PathOptions { worth_sharing: usize::MAX, ..opts.clone() });
                let shared = still(&gpu, &scene, &PathOptions { worth_sharing: 1, ..opts });
                let (share, most) = differing(&own, &shared, 2);
                eprintln!("rt {rt} {edges:?}: {share:.4} of the pixels differ, by {most} at most");
                assert!(share < 0.005, "rt {rt} {edges:?}: {share} of the pixels differ, by {most} at most");
                let mean = |p: &[u8]| p.chunks_exact(4).map(|c| c[..3].iter().map(|v| f64::from(*v)).sum::<f64>()).sum::<f64>() / p.len() as f64;
                assert!((mean(&own) - mean(&shared)).abs() < 0.1, "{} {}", mean(&own), mean(&shared));
            }
        }
    }

    /// Mean light and the guides of the first sample, of the garden's view.
    fn seen(gpu: &ComputeGpu, scene: &Scene3d, opts: &PathOptions) -> (Vec<[f32; 4]>, Vec<[f32; 4]>) {
        let light = Light { dir: [0.4, -0.5, 0.77], ..Light::DEFAULT };
        let lighting = Lighting { sun: Some(light), ..Default::default() };
        let mut t = PathTracer::new(gpu, scene, &garden_camera(), &lighting, true, (96, 72), opts, None).unwrap();
        while let PathStatus::Running { .. } = t.step(gpu) {}
        let light = t.accum_snapshot(gpu).unwrap().into_iter().take(96 * 72).map(|p| p.map(|v| v / p[3])).collect();
        (light, t.aov_snapshot(gpu).unwrap())
    }

    /// The share of pixels whose guides (albedo, roughness, normal, distance) are not the same.
    fn other_guides(a: &[[f32; 4]], b: &[[f32; 4]]) -> f64 {
        let near = |(p, q): (&[f32; 4], &[f32; 4])| p.iter().zip(q).all(|(x, y)| (x - y).abs() < 2e-3 * (1.0 + x.abs()));
        let pixels = a.chunks_exact(2).zip(b.chunks_exact(2));
        let all = pixels.len() as f64;
        pixels.filter(|(p, q)| !p.iter().zip(q.iter()).all(near)).count() as f64 / all
    }

    #[test]
    fn paths_through_glass_meet_shared_copies_as_their_own() {
        use super::{behind_a_window, lanterns};
        for rt in [false, true] {
            let Some(gpu) = (if rt { shared_compute_rq().filter(|g| g.ray_query) } else { shared_compute() }) else { continue };
            for (name, scene) in [
                ("bushes behind a window", behind_a_window(garden(40))),
                ("lanterns", lanterns(1.0)),
                ("lanterns in a room", behind_a_window(lanterns(1.0))),
                ("half-clear shades", lanterns(0.4)),
            ] {
                for edges in [cadcraft_doc::arch::EdgeMode::Off, cadcraft_doc::arch::EdgeMode::Radius(0.02)] {
                    let opts = PathOptions { spp: 32, bounces: 2, denoise: false, rt, edges, ..Default::default() };
                    let (own, own_guides) = seen(&gpu, &scene, &PathOptions { worth_sharing: usize::MAX, ..opts.clone() });
                    let (shared, guides) = seen(&gpu, &scene, &PathOptions { worth_sharing: 1, ..opts });
                    let other = other_guides(&own_guides, &guides);
                    let mean = |p: &[[f32; 4]]| [0, 1, 2].map(|c| p.iter().map(|v| f64::from(v[c])).sum::<f64>() / p.len() as f64);
                    let (a, b) = (mean(&own), mean(&shared));
                    eprintln!("rt {rt} {edges:?} {name}: {other:.4} of the guides differ, mean light {a:.1?} and {b:.1?}");
                    // Which rays a half-clear face stops is drawn by the number of its triangle.
                    assert!(other < 0.005 || name == "half-clear shades", "rt {rt} {edges:?} {name}: {other} of the guides differ");
                    assert!((0..3).all(|c| (a[c] - b[c]).abs() < 0.02 * a[c]), "rt {rt} {edges:?} {name}: mean light {a:?} and {b:?}");
                }
            }
        }
    }

    /// What the guides show of shared copies through a pane is what they show without it.
    #[test]
    fn the_guides_find_a_shared_copy_behind_glass() {
        use super::block_mesh;
        let open = garden(40);
        let mut glazed = garden(40);
        glazed.meshes.push(block_mesh("window-glass", 50, [-30.0, -1.21, -30.0], [30.0, -1.2, 30.0]));
        for rt in [false, true] {
            let Some(gpu) = (if rt { shared_compute_rq().filter(|g| g.ray_query) } else { shared_compute() }) else { continue };
            let opts = PathOptions { spp: 1, bounces: 1, denoise: false, rt, worth_sharing: 1, ..Default::default() };
            let ((_, plain), (_, through)) = (seen(&gpu, &open, &opts), seen(&gpu, &glazed, &opts));
            // Where the open view meets something behind the pane's plane; a pixel of sky shows the pane.
            let met: Vec<usize> = (0..plain.len() / 2).filter(|i| plain[2 * i][3] > 0.0 && plain[2 * i + 1][3] > 5.0).collect();
            assert!(met.len() > 1000, "{}", met.len());
            let pick = |g: &[[f32; 4]]| met.iter().flat_map(|i| [g[2 * i], g[2 * i + 1]]).collect::<Vec<_>>();
            let other = other_guides(&pick(&plain), &pick(&through));
            assert!(other < 0.01, "rt {rt}: {other} of the guides behind the glass differ");
        }
    }
}
