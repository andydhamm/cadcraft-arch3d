//! A scene whose copies share one geometry looks as it does with every copy drawn from its own.

use crate::camera::{Camera, FullCamera};
use crate::light::Light;
use crate::lit_frame::Lighting;
use crate::offscreen::{Offscreen, RenderOptions, Style};
use crate::types::{ArchId, Scene3d};
use cadcraft_arch3d::copies::Copies;
use cadcraft_doc::ArchModel;
use cadcraft_doc::arch::{Furnishing, ImageRgba, MaterialRef, Paint, SymbolMesh, SymbolPart};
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
}
