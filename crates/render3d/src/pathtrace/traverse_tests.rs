use crate::pathtrace::scene_gpu::{GpuFrame, GpuProbe, build_gpu_scene};
use crate::pathtrace::tracer::{run_entry, run_entry_rq, upload_scene};
use crate::types::{ArchId, Mesh, Scene3d};

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        ((self.0 >> 40) as f32) / (1u64 << 24) as f32
    }

    fn between(&mut self, lo: f32, hi: f32) -> f32 {
        lo + (hi - lo) * self.next()
    }
}

fn prism(material: &str, object: u32, min: [f32; 3], max: [f32; 3]) -> Mesh {
    let mut m = Mesh::new(material, ArchId(object));
    for k in 0..8 {
        m.positions.push([
            if k & 1 == 0 { min[0] } else { max[0] },
            if k & 2 == 0 { min[1] } else { max[1] },
            if k & 4 == 0 { min[2] } else { max[2] },
        ]);
    }
    let quads: [[u32; 4]; 6] = [[0, 1, 3, 2], [4, 6, 7, 5], [0, 4, 5, 1], [2, 3, 7, 6], [0, 2, 6, 4], [1, 5, 7, 3]];
    for q in quads {
        m.indices.extend([q[0], q[1], q[2], q[0], q[2], q[3]]);
    }
    m
}

fn random_prisms(rng: &mut Rng, count: usize) -> Scene3d {
    let mut scene = Scene3d::default();
    for i in 0..count {
        let c = [rng.between(-10.0, 10.0), rng.between(-10.0, 10.0), rng.between(-10.0, 10.0)];
        let h = [rng.between(0.25, 2.0), rng.between(0.25, 2.0), rng.between(0.25, 2.0)];
        let material = ["wall", "glass", "floor", "light-lens-lit"][i % 4];
        scene.meshes.push(prism(material, i as u32 + 1, [c[0] - h[0], c[1] - h[1], c[2] - h[2]], [c[0] + h[0], c[1] + h[1], c[2] + h[2]]));
    }
    scene
}

#[cfg(test)]
mod traverse_tests {
    use super::*;
    use crate::pathtrace::ComputeGpu;
    use crate::pathtrace::scene_gpu::{GpuMaterial, GpuScene, MAT_GLASS, MAT_NO_SHADOW, material_for};

    /// What `faces` faces of glass panes pass of a ray at cosine `c`: each its tint and, for the exact
    /// reflectance F of the face, the root of (1 - F) / (1 + F), so that two are a pane with all the
    /// reflections inside it.
    fn passes(c: f32, faces: i32) -> [f32; 3] {
        face_of(&material_for("glass"), c).map(|a| a.powi(faces))
    }

    /// What one face of `glass` passes at cosine `c`.
    fn face_of(glass: &GpuMaterial, c: f32) -> [f32; 3] {
        let t = (1.0 - (1.0 - c * c) / (glass.ior * glass.ior)).sqrt();
        let (s, p) = ((c - glass.ior * t) / (c + glass.ior * t), (t - glass.ior * c) / (t + glass.ior * c));
        let f = 0.5 * (s * s + p * p);
        glass.albedo.map(|a| a * glass.transmission * ((1.0 - f) / (1.0 + f)).sqrt())
    }

    #[test]
    fn gpu_traversal_matches_trace_cpu() {
        let Some(gpu) = crate::gputest::shared_compute() else {
            eprintln!("SKIP: no compute device");
            return;
        };
        let mut rng = Rng(42);
        let scene = random_prisms(&mut rng, 40);
        let gpu_scene = build_gpu_scene(&scene, false, None);
        let buffers = upload_scene(&gpu, &gpu_scene);

        let mut probes = Vec::with_capacity(256);
        for _ in 0..256 {
            let origin = [rng.between(-12.0, 12.0), rng.between(-12.0, 12.0), rng.between(-12.0, 12.0)];
            let target = [rng.between(-10.0, 10.0), rng.between(-10.0, 10.0), rng.between(-10.0, 10.0)];
            let mut dir = [target[0] - origin[0], target[1] - origin[1], target[2] - origin[2]];
            let len = (dir[0] * dir[0] + dir[1] * dir[1] + dir[2] * dir[2]).sqrt();
            if len <= 1e-6 {
                dir = [1.0, 0.0, 0.0];
            } else {
                dir = [dir[0] / len, dir[1] / len, dir[2] / len];
            }
            probes.push(GpuProbe { point: origin, normal: dir, ..Default::default() });
        }
        let frame = GpuFrame { probe_count: probes.len() as u32, ..Default::default() };
        let out = run_entry(&gpu, &buffers, "traverse_test_main", &frame, &probes).unwrap();

        for (probe, got) in probes.iter().zip(out.iter()) {
            let want = gpu_scene.trace_cpu(probe.point, probe.normal, 1e30);
            let got_t = got[0];
            let got_tri = got[1].to_bits() as u32;
            match want {
                Some(w) => {
                    assert!((got_t - w.t).abs() < 1e-3, "ray {:?} => got {got_t}, want {}", probe.point, w.t);
                    if (got_t - w.t).abs() > 1e-5 {
                        assert_eq!(got_tri, w.tri, "ray {:?}: got tri {got_tri}, want {}", probe.point, w.tri);
                    }
                }
                None => assert!(got_t < 0.0, "miss expected: {got:?}"),
            }
        }
    }

    /// Rays along the axes, from places in the planes of the boxes, beside them and between them, meet what
    /// `trace_cpu` says: a part of a direction that is 0 has no number to multiply by.
    #[test]
    fn rays_along_the_axes_meet_what_trace_cpu_says() {
        let Some(gpu) = crate::gputest::shared_compute() else {
            eprintln!("SKIP: no compute device");
            return;
        };
        // Whole numbers, so every card reckons without rounding.
        let boxes = (0..27).map(|k| [k % 3, k / 3 % 3, k / 9].map(|c| c as f32 * 6.0 - 7.0));
        let meshes = boxes.enumerate().map(|(k, c)| prism("wall", k as u32 + 1, c, c.map(|v| v + 2.0))).collect();
        let gpu_scene = build_gpu_scene(&Scene3d { meshes, ..Default::default() }, false, None);
        let buffers = upload_scene(&gpu, &gpu_scene);
        let mut probes = Vec::new();
        for axis in 0..3 {
            for way in [1.0f32, -1.0] {
                for (a, b) in (0..20).flat_map(|a| (0..20).map(move |b| (a as f32 - 9.0, b as f32 - 9.0))) {
                    for from in [-20.0f32, -2.0] {
                        let (mut point, mut normal) = ([a, b, from * way], [0.0, -0.0, way]);
                        point.rotate_right(axis);
                        normal.rotate_right(axis);
                        probes.push(GpuProbe { point, normal, ..Default::default() });
                    }
                }
            }
        }
        let frame = GpuFrame { probe_count: probes.len() as u32, ..Default::default() };
        let out = run_entry(&gpu, &buffers, "traverse_test_main", &frame, &probes).unwrap();
        let mut hits = 0;
        for (p, got) in probes.iter().zip(&out) {
            let want = gpu_scene.trace_cpu(p.point, p.normal, 1e30).map_or(-1.0, |h| h.t);
            hits += usize::from(want > 0.0);
            assert_eq!(got[0], want, "from {:?} along {:?}", p.point, p.normal);
        }
        assert!(hits > 500 && hits < probes.len() - 500, "{hits} of {}", probes.len());
    }

    /// A shadow ray that stops at the first opaque triangle it finds lets through what a walk from each face to
    /// the next nearest does.
    #[test]
    fn a_shadow_ray_agrees_with_a_walk_from_face_to_face() {
        let Some(gpu) = crate::gputest::shared_compute() else {
            eprintln!("SKIP: no compute device");
            return;
        };
        let mut rng = Rng(7);
        let gpu_scene = build_gpu_scene(&random_prisms(&mut rng, 100), false, None);
        let buffers = upload_scene(&gpu, &gpu_scene);
        let probes = random_rays(&mut rng, 512, |rng| rng.between(2.0, 14.0));
        let frame = GpuFrame { probe_count: probes.len() as u32, ..Default::default() };
        let out = run_entry(&gpu, &buffers, "visibility_test_main", &frame, &probes).unwrap();
        let (mut shut, mut clear, mut tinted) = (0, 0, 0);
        for (probe, got) in probes.iter().zip(&out) {
            let (mut want, mut done) = ([1.0f32; 3], 0.0);
            while want != [0.0; 3] {
                let from = [0, 1, 2].map(|k| probe.point[k] + probe.normal[k] * done);
                let Some(hit) = gpu_scene.trace_cpu(from, probe.normal, probe._a - done) else { break };
                let tri = &gpu_scene.tris[hit.tri as usize];
                if tri.flags & MAT_GLASS != 0 {
                    let c: f32 = (0..3).map(|k| probe.normal[k] * tri.n[k]).sum();
                    let face = passes(c.abs(), 1);
                    want = [0, 1, 2].map(|k| want[k] * face[k]);
                } else if tri.flags & MAT_NO_SHADOW == 0 {
                    want = [0.0; 3];
                }
                done += hit.t + 1e-4 * from.iter().fold(1.0f32, |m, v| m.max(v.abs()));
            }
            match want {
                [0.0, ..] => shut += 1,
                [1.0, ..] => clear += 1,
                _ => tinted += 1,
            }
            assert!((0..3).all(|k| (got[k] - want[k]).abs() < 2e-3), "{:?} along {:?}: {got:?}, not {want:?}", probe.point, probe.normal);
        }
        assert!(shut > 50 && clear > 50 && tinted > 20, "{shut} shut, {clear} clear, {tinted} tinted");
    }

    /// A label on a jar: a sheet that lies on glass, nearer than a ray's step off a face, throws the whole of its
    /// shadow whatever the order of the triangles, and one just past the light throws none.
    #[test]
    fn a_sheet_on_glass_keeps_its_whole_shadow() {
        let Some(gpu) = crate::gputest::shared_compute() else {
            eprintln!("SKIP: no compute device");
            return;
        };
        for (at, gap) in [0.0f32, 40.0].into_iter().flat_map(|at| [0.0f32, 5e-5, 1e-4, 3e-4, 2e-3].map(|gap| (at, gap))) {
            for sheet_first in [true, false] {
                let board = prism("glass", 2, [at, -1.0, -1.0], [at + 0.02, 1.0, 1.0]);
                let x = at + 0.02 + gap;
                let mut sheet = Mesh::new("wall", ArchId(3));
                sheet.positions = vec![[x, -0.5, -0.5], [x, 0.5, -0.5], [x, 0.5, 0.5], [x, -0.5, 0.5]].into();
                sheet.indices = vec![0, 1, 2, 0, 2, 3].into();
                let meshes = if sheet_first { vec![sheet, board] } else { vec![board, sheet] };
                let gpu_scene = build_gpu_scene(&Scene3d { meshes, ..Default::default() }, false, None);
                let buffers = upload_scene(&gpu, &gpu_scene);
                let mut probes = Vec::new();
                for (y, z) in (0..12).flat_map(|y| (0..12).map(move |z| (y as f32 * 0.08 - 0.45, z as f32 * 0.08 - 0.43))) {
                    // Past the sheet, and to a light between the glass and the sheet where there is room for one.
                    probes.push(GpuProbe { point: [at - 2.0, y, z], normal: [1.0, 0.0, 0.0], _a: 10.0, ..Default::default() });
                    probes.push(GpuProbe { point: [at - 2.0, y, z], normal: [1.0, 0.0, 0.0], _a: 2.021, ..Default::default() });
                }
                let frame = GpuFrame { probe_count: probes.len() as u32, ..Default::default() };
                let out = run_entry(&gpu, &buffers, "visibility_test_main", &frame, &probes).unwrap();
                let pane = passes(1.0, 2);
                for (p, seen) in probes.iter().zip(&out) {
                    let want = if p._a > 3.0 || gap < 1e-3 { [0.0; 3] } else { pane };
                    let near = (0..3).all(|k| (seen[k] - want[k]).abs() < 1e-3);
                    assert!(near, "{gap} m off the glass at {at}, sheet first {sheet_first}: {:?} to {} passes {seen:?}", p.point, p._a);
                }
            }
        }
    }

    /// A model whose glass has every face twice, one for each side, tints a shadow ray like one with single faces, also
    /// where the ray runs through the common edge of two triangles.
    #[test]
    fn a_glass_face_modelled_twice_tints_once() {
        let Some(gpu) = crate::gputest::shared_compute() else {
            eprintln!("SKIP: no compute device");
            return;
        };
        let mut pane = prism("glass", 1, [0.0, -1.0, -1.0], [0.02, 1.0, 1.0]);
        let backs: Vec<u32> = pane.indices.chunks(3).flat_map(|t| [t[0], t[2], t[1]]).collect();
        pane.indices.extend(backs);
        let gpu_scene = build_gpu_scene(&Scene3d { meshes: vec![pane], ..Default::default() }, false, None);
        let buffers = upload_scene(&gpu, &gpu_scene);
        let at = [[0.0f32, 0.0], [0.5, 0.5], [0.5, -0.5], [0.3, 0.1], [-0.2, 0.7]];
        let probes: Vec<_> =
            at.iter().map(|[y, z]| GpuProbe { point: [-2.0, *y, *z], normal: [1.0, 0.0, 0.0], _a: 10.0, ..Default::default() }).collect();
        let frame = GpuFrame { probe_count: probes.len() as u32, ..Default::default() };
        let out = run_entry(&gpu, &buffers, "visibility_test_main", &frame, &probes).unwrap();
        let want = passes(1.0, 2);
        for (p, seen) in probes.iter().zip(&out) {
            assert!((0..3).all(|k| (seen[k] - want[k]).abs() < 1e-3), "{:?}: {seen:?}, not {want:?}", p.point);
        }
    }

    /// A round plate of `material` round `centre`, square to the unit vector `axis`: a fan of `cuts` triangles below and
    /// one above, turned by `turn`, and a rim. `twice` adds every face from the other side, after all the first ones.
    fn plate(material: &str, centre: [f32; 3], axis: [f32; 3], [radius, thick, turn]: [f32; 3], cuts: u32, twice: bool) -> Mesh {
        let dot = |a: [f32; 3], b: [f32; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
        let cross = |a: [f32; 3], b: [f32; 3]| [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
        let side = cross(axis, [0.0, 1.0, 0.0]);
        let side = side.map(|v| v / dot(side, side).sqrt());
        let up = cross(axis, side);
        let mut m = Mesh::new(material, ArchId(1));
        for at in [-0.5 * thick, 0.5 * thick] {
            m.positions.push([0, 1, 2].map(|k| centre[k] + axis[k] * at));
            for i in 0..cuts {
                let (s, c) = (turn + i as f32 * std::f32::consts::TAU / cuts as f32).sin_cos();
                m.positions.push([0, 1, 2].map(|k| centre[k] + axis[k] * at + radius * (side[k] * c + up[k] * s)));
            }
        }
        for i in 0..cuts {
            let (a, b, top) = (1 + i, 1 + (i + 1) % cuts, cuts + 1);
            m.indices.extend([0, b, a, top, top + a, top + b, a, b, top + b, a, top + b, top + a]);
        }
        if twice {
            let backs: Vec<u32> = m.indices.chunks(3).flat_map(|t| [t[0], t[2], t[1]]).collect();
            m.indices.extend(backs);
        }
        m
    }

    /// `n` rays through a plate round `centre`, from `away` metres before it to 5 m past it, no more than 50 degrees off
    /// its axis and so far from its rim that they pass its two faces only.
    fn rays_through(rng: &mut Rng, n: usize, centre: [f32; 3], axis: [f32; 3], radius: f32, away: f32) -> Vec<GpuProbe> {
        let unit = |v: [f32; 3]| v.map(|c| c / (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt());
        (0..n)
            .map(|_| {
                let off = [0; 3].map(|_| rng.between(-0.45, 0.45) * radius);
                let along: f32 = (0..3).map(|k| off[k] * axis[k]).sum();
                let to = [0, 1, 2].map(|k| centre[k] + off[k] - axis[k] * along);
                let normal = unit(axis.map(|a| a + rng.between(-0.45, 0.45)));
                GpuProbe { point: [0, 1, 2].map(|k| to[k] - normal[k] * away), normal, _a: away + 5.0, ..Default::default() }
            })
            .collect()
    }

    /// What reaches the end of a shadow ray, reckoned in double precision from every triangle of the scene without a
    /// tree: faces less than 0.2 mm apart are at one place, and of those the darkest counts for each colour.
    fn passes_all(scene: &GpuScene, ray: &GpuProbe) -> [f32; 3] {
        let dot = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
        let cross = |a: [f64; 3], b: [f64; 3]| [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
        let d = ray.normal.map(f64::from);
        let mut faces: Vec<(f64, [f32; 3])> = Vec::new();
        for tri in &scene.tris {
            let (e1, e2) = (tri.e1.map(f64::from), tri.e2.map(f64::from));
            let s = [0, 1, 2].map(|k| f64::from(ray.point[k]) - f64::from(tri.v0[k]));
            let (p, q) = (cross(d, e2), cross(s, e1));
            let det = dot(e1, p);
            let (u, v, t) = (dot(s, p) / det, dot(d, q) / det, dot(e2, q) / det);
            if det.abs() < 1e-12 || u < 0.0 || v < 0.0 || u + v > 1.0 || t < 1e-4 || t >= f64::from(ray._a) {
                continue;
            }
            let through = match tri.flags {
                f if f & MAT_NO_SHADOW != 0 => [1.0; 3],
                f if f & MAT_GLASS != 0 => face_of(&scene.materials[tri.material as usize], dot(d, tri.n.map(f64::from)).abs() as f32),
                _ => [0.0; 3],
            };
            faces.push((t, through));
        }
        faces.sort_by(|a, b| a.0.total_cmp(&b.0));
        let places = faces.chunk_by(|a, b| b.0 - a.0 < 2e-4);
        places.fold([1.0; 3], |all, place| [0, 1, 2].map(|c| all[c] * place.iter().map(|f| f.1[c]).fold(1.0, f32::min)))
    }

    /// The shadow rays `probes` through `meshes` that do not let through what `passes_all` says, and the first of them.
    fn wrong_rays(gpu: &ComputeGpu, meshes: Vec<Mesh>, probes: &[GpuProbe]) -> (usize, String) {
        let scene = build_gpu_scene(&Scene3d { meshes, ..Default::default() }, false, None);
        let frame = GpuFrame { probe_count: probes.len() as u32, ..Default::default() };
        let out = run_entry(gpu, &upload_scene(gpu, &scene), "visibility_test_main", &frame, probes).unwrap();
        let wrong = probes.iter().zip(&out).map(|(p, got)| (p, got, passes_all(&scene, p)));
        let wrong: Vec<_> = wrong.filter(|(_, got, want)| (0..3).any(|k| (got[k] - want[k]).abs() > 2e-3)).collect();
        let first = wrong.first().map(|(p, got, want)| format!("{:?} along {:?}: {got:?}, not {want:?}", p.point, p.normal));
        (wrong.len(), first.unwrap_or_default())
    }

    /// Round glass on a slant: the triangles that lie in one place are not found one after the other there, and yet count
    /// once. A plate with every face twice, and plates that touch, each turned a little on the one below.
    #[test]
    fn faces_at_one_place_count_once_in_whatever_order_they_are_found() {
        let Some(gpu) = crate::gputest::shared_compute() else {
            eprintln!("SKIP: no compute device");
            return;
        };
        let (mut rng, axis) = (Rng(11), [0.36f32, 0.48, 0.8]);
        for at in [0.0f32, 40.0] {
            for (count, twice) in [(1u32, false), (1, true), (2, false), (2, true), (6, false), (12, true)] {
                for (radius, cuts) in [(0.6f32, 24u32), (0.4, 12)] {
                    let (thick, low) = (0.01f32, [at + 0.3, at + 0.2, 1.1]);
                    let centre = |k: f32| [0, 1, 2].map(|i| low[i] + axis[i] * thick * k);
                    let turned = |k: u32| plate("glass", centre(k as f32), axis, [radius, thick, 0.11 * k as f32], cuts, twice);
                    let stack = (0..count).map(turned).collect();
                    let rays = rays_through(&mut rng, 512, centre(0.5 * (count - 1) as f32), axis, radius, 1.5);
                    let (wrong, first) = wrong_rays(&gpu, stack, &rays);
                    assert_eq!(wrong, 0, "{count} plates of {radius} m, {cuts} cuts, twice {twice}, at {at} m: {first}");
                }
            }
        }
    }

    /// A row of folded glass doors stays clear when every face is modelled twice, and more faces than a shadow ray can
    /// write down stop it.
    #[test]
    fn a_row_of_panes_modelled_twice_stays_clear() {
        let Some(gpu) = crate::gputest::shared_compute() else {
            eprintln!("SKIP: no compute device");
            return;
        };
        let (mut rng, axis) = (Rng(14), [0.36f32, 0.48, 0.8]);
        for (panes, clear) in [(31u32, true), (40, false)] {
            let pane = |k: u32| plate("glass", axis.map(|a| a * 0.05 * k as f32), axis, [6.0, 0.01, 0.0], 24, true);
            let meshes: Vec<Mesh> = (0..panes).map(pane).collect();
            let rays = rays_through(&mut rng, 128, axis.map(|a| a * 0.025 * panes as f32), axis, 6.0, 4.0);
            if clear {
                let (wrong, first) = wrong_rays(&gpu, meshes, &rays);
                assert_eq!(wrong, 0, "{panes} panes: {first}");
            } else {
                let scene = build_gpu_scene(&Scene3d { meshes, ..Default::default() }, false, None);
                let frame = GpuFrame { probe_count: rays.len() as u32, ..Default::default() };
                let out = run_entry(&gpu, &upload_scene(&gpu, &scene), "visibility_test_main", &frame, &rays).unwrap();
                assert!(out.iter().all(|v| v[..3] == [0.0; 3]), "{panes} panes let light by");
            }
        }
    }

    /// A distance is the less exact the longer the ray is: a face modelled twice counts once from far away too.
    #[test]
    fn a_glass_face_modelled_twice_tints_a_long_ray_once() {
        let Some(gpu) = crate::gputest::shared_compute() else {
            eprintln!("SKIP: no compute device");
            return;
        };
        let (mut rng, axis) = (Rng(12), [0.36f32, 0.48, 0.8]);
        for centre in [[0.3f32, 0.2, 1.1], [150.0, 90.0, 6.0]] {
            for away in [30.0f32, 100.0, 300.0] {
                let rays = rays_through(&mut rng, 512, centre, axis, 0.6, away);
                let (wrong, first) = wrong_rays(&gpu, vec![plate("glass", centre, axis, [0.6, 0.02, 0.0], 24, true)], &rays);
                assert_eq!(wrong, 0, "from {away} m at {centre:?}: {first}");
            }
        }
    }

    /// The distance to a face is the less exact the flatter the ray meets it: 75 to 87 degrees off the axis of a plate with
    /// every face twice, and of two that touch, the faces at one place count once as well.
    #[test]
    fn faces_at_one_place_count_once_for_a_ray_that_meets_them_at_a_slant() {
        let Some(gpu) = crate::gputest::shared_compute() else {
            eprintln!("SKIP: no compute device");
            return;
        };
        // The axis of the plates and two directions in their plane.
        let (axis, side, up) = ([0.36f32, 0.48, 0.8], [0.8f32, -0.6, 0.0], [0.48f32, 0.64, -0.6]);
        let mut rng = Rng(15);
        for centre in [[0.3f32, 0.2, 1.1], [40.0, 25.0, 8.0]] {
            for (count, twice) in [(1u32, false), (1, true), (2, false), (2, true)] {
                for away in [3.0f32, 40.0, 120.0] {
                    let middle = |k: f32| [0, 1, 2].map(|i| centre[i] + axis[i] * 0.02 * k);
                    let plates = (0..count).map(|k| plate("glass", middle(k as f32), axis, [3.0, 0.02, 0.11 * k as f32], 24, twice)).collect();
                    let mut rays = rays_through(&mut rng, 512, middle(0.5 * (count - 1) as f32), axis, 2.0, 0.0);
                    for ray in &mut rays {
                        let (cos, (s, c)) = (rng.between(0.05, 0.26), rng.between(0.0, std::f32::consts::TAU).sin_cos());
                        let flat = (1.0 - cos * cos).sqrt();
                        ray.normal = [0, 1, 2].map(|k| axis[k] * cos + (side[k] * c + up[k] * s) * flat);
                        ray.point = [0, 1, 2].map(|k| ray.point[k] - ray.normal[k] * away);
                        ray._a = away + 5.0;
                    }
                    let (wrong, first) = wrong_rays(&gpu, plates, &rays);
                    assert_eq!(wrong, 0, "{count} plates, twice {twice}, from {away} m at {centre:?}: {first}");
                }
            }
        }
    }

    /// Of faces at one place the darkest counts: a part that throws no shadow does not take away that of the glass it
    /// lies on, and two colours give the same light whichever comes first.
    #[test]
    fn the_darkest_of_the_faces_at_one_place_counts() {
        let Some(gpu) = crate::gputest::shared_compute() else {
            eprintln!("SKIP: no compute device");
            return;
        };
        let (mut rng, axis, centre) = (Rng(13), [0.36f32, 0.48, 0.8], [0.3f32, 0.2, 1.1]);
        let rays = rays_through(&mut rng, 256, centre, axis, 0.6, 1.5);
        let [glass, housing] = ["glass", "light-housing"].map(|m| plate(m, centre, axis, [0.6, 0.02, 0.0], 24, false));
        let [pane, sheet] = ["window-glass", "glass"].map(|m| plate(m, centre, axis, [0.6, 0.02, 0.0], 24, false));
        for (case, a, b) in [("a housing on glass", glass, housing), ("two kinds of glass", pane, sheet)] {
            for meshes in [vec![a.clone(), b.clone()], vec![b, a]] {
                let (wrong, first) = wrong_rays(&gpu, meshes, &rays);
                assert_eq!(wrong, 0, "{case}: {first}");
            }
        }
    }

    #[test]
    fn visibility_skips_fixture_housings_and_tints_through_glass() {
        let Some(gpu) = crate::gputest::shared_compute() else {
            eprintln!("SKIP: no compute device");
            return;
        };
        // A single glass triangle is one face of a pane.
        let expected_glass = passes(1.0, 1);
        let glass_pane = {
            let mut m = Mesh::new("glass", ArchId(2));
            m.positions = vec![[0.0, -1.0, -1.0], [0.0, 1.0, -1.0], [0.0, 1.0, 1.0]].into();
            m.indices = vec![0, 1, 2].into();
            m
        };
        let cases = [
            (Scene3d { meshes: vec![prism("light-housing", 1, [0.0, -0.5, -0.5], [1.0, 0.5, 0.5])], ..Default::default() }, [1.0, 1.0, 1.0]),
            (Scene3d { meshes: vec![glass_pane], ..Default::default() }, expected_glass),
            (Scene3d { meshes: vec![prism("wall", 3, [0.0, -0.5, -0.5], [1.0, 0.5, 0.5])], ..Default::default() }, [0.0, 0.0, 0.0]),
        ];

        for (scene, expected) in cases {
            let gpu_scene = build_gpu_scene(&scene, false, None);
            let buffers = upload_scene(&gpu, &gpu_scene);
            let probes = vec![GpuProbe { point: [-2.0, 0.0, 0.0], normal: [1.0, 0.0, 0.0], _a: 10.0, ..Default::default() }];
            let frame = GpuFrame { probe_count: 1, ..Default::default() };
            let out = run_entry(&gpu, &buffers, "visibility_test_main", &frame, &probes).unwrap();
            assert!(out[0][0..3].iter().zip(expected).all(|(a, b)| (a - b).abs() < 1e-5), "expected {expected:?}, got {:?}", out[0]);
            assert_eq!(out[0][3], 0.0);
        }
    }

    /// The sun does not come in through a recessed lamp, though its rays pass the lamp's own parts, near the origin
    /// and in a house far from it.
    #[test]
    fn no_light_comes_through_a_recessed_lamp() {
        use cadcraft_doc::arch::{ArchModel, Room};
        use cadcraft_geom::Vec2;
        let Some(gpu) = crate::gputest::shared_compute() else {
            eprintln!("SKIP: no compute device");
            return;
        };
        for at in [2.0, 150.0] {
            let mut m = ArchModel::default();
            let corner = |x: f64, y: f64| Vec2::new(at + x, at + y);
            m.rooms.push(Room { polygon: vec![corner(-2.0, -2.0), corner(2.0, -2.0), corner(2.0, 2.0), corner(-2.0, 2.0)], ..Default::default() });
            let pot = cadcraft_arch::light::find_type("Recessed pot light").expect("the type");
            m.lights.push(cadcraft_arch::light::fixture_from_type(ArchId(0), &pot, corner(0.0, 0.0)));
            let gpu_scene = build_gpu_scene(&Scene3d::build(&m), false, None);
            let buffers = upload_scene(&gpu, &gpu_scene);
            let mut probes = Vec::new();
            for k in -9..=9i8 {
                for lean in [0.0f32, 0.5] {
                    // Through the lens, the trim and the edge of the opening, at the ceiling's height.
                    let through = [at as f32 + f32::from(k) * 0.01, at as f32 + 0.003, 2.395];
                    let len = (1.0 + lean * lean).sqrt();
                    let dir = [lean / len, 0.0, 1.0 / len];
                    let back = 2.0 * len;
                    probes.push(GpuProbe { point: [0, 1, 2].map(|i| through[i] - dir[i] * back), normal: dir, _a: 1e6, ..Default::default() });
                }
            }
            let frame = GpuFrame { probe_count: probes.len() as u32, ..Default::default() };
            let out = run_entry(&gpu, &buffers, "visibility_test_main", &frame, &probes).unwrap();
            for (p, seen) in probes.iter().zip(&out) {
                assert!(seen[..3].iter().all(|v| *v == 0.0), "{at}: {:?} toward {:?} sees the sky: {seen:?}", p.point, p.normal);
            }
        }
    }

    /// 2026-11-03: `trace` took the first triangle of a leaf whatever its distance, so a wall past the light
    /// (beyond `t_max`) shadowed it whenever that wall shared a leaf whose box starts before the light.
    /// `trace_cpu` only keeps hits nearer than `t_max`; the GPU must agree.
    #[test]
    fn visibility_ignores_a_wall_beyond_t_max_in_the_same_leaf() {
        let Some(gpu) = crate::gputest::shared_compute() else {
            eprintln!("SKIP: no compute device");
            return;
        };
        let mut wall = Mesh::new("wall", ArchId(1));
        // A wall at x = 2 across the ray, and a sliver near the ray's origin but off its line (y 4..5): one leaf
        // whose box begins at x = -1.9, well before t_max.
        wall.positions =
            vec![[2.0, -1.0, -1.0], [2.0, 1.0, -1.0], [2.0, 1.0, 1.0], [2.0, -1.0, 1.0], [-1.9, 4.0, 0.0], [-1.8, 5.0, 0.0], [-1.9, 5.0, 0.5]].into();
        wall.indices = vec![0, 1, 2, 0, 2, 3, 4, 5, 6].into();
        let scene = Scene3d { meshes: vec![wall], ..Default::default() };
        let gpu_scene = build_gpu_scene(&scene, false, None);
        let (o, d, t_max) = ([-2.0f32, 0.0, 0.0], [1.0f32, 0.0, 0.0], 1.0f32);
        assert_eq!(gpu_scene.trace_cpu(o, d, t_max), None, "the CPU reference sees nothing nearer than t_max");
        let buffers = upload_scene(&gpu, &gpu_scene);
        let probes = vec![GpuProbe { point: o, normal: d, _a: t_max, ..Default::default() }];
        let frame = GpuFrame { probe_count: 1, ..Default::default() };
        let out = run_entry(&gpu, &buffers, "visibility_test_main", &frame, &probes).unwrap();
        assert!(out[0][0..3].iter().all(|v| (v - 1.0).abs() < 1e-6), "the wall 4 m away is past t_max 1 m: {:?}", out[0]);
    }

    /// The ray-query device the gates have (llvmpipe offers ray queries); `None` to skip the test.
    fn rq_gpu() -> Option<crate::pathtrace::ComputeGpu> {
        match crate::gputest::shared_compute_rq() {
            Some(g) if g.ray_query => Some(g),
            Some(g) => {
                eprintln!("SKIP: no ray queries on {}", g.info.name);
                None
            }
            None => {
                eprintln!("SKIP: no compute device");
                None
            }
        }
    }

    fn random_rays(rng: &mut Rng, n: usize, t_max: impl Fn(&mut Rng) -> f32) -> Vec<GpuProbe> {
        (0..n)
            .map(|_| {
                let origin = [rng.between(-12.0, 12.0), rng.between(-12.0, 12.0), rng.between(-12.0, 12.0)];
                let target = [rng.between(-10.0, 10.0), rng.between(-10.0, 10.0), rng.between(-10.0, 10.0)];
                let d = [target[0] - origin[0], target[1] - origin[1], target[2] - origin[2]];
                let len = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt().max(1e-6);
                GpuProbe { point: origin, normal: [d[0] / len, d[1] / len, d[2] / len], _a: t_max(rng), ..Default::default() }
            })
            .collect()
    }

    /// The hardware ray-query traversal finds what `trace_cpu` finds (same t, same triangle, same barycentrics
    /// as the compute path's `trace`).
    #[test]
    fn rq_traversal_matches_trace_cpu() {
        let Some(gpu) = rq_gpu() else { return };
        let mut rng = Rng(42);
        let scene = random_prisms(&mut rng, 40);
        let gpu_scene = build_gpu_scene(&scene, false, None);
        let buffers = upload_scene(&gpu, &gpu_scene);
        let probes = random_rays(&mut rng, 256, |_| 0.0);
        let frame = GpuFrame { probe_count: probes.len() as u32, ..Default::default() };
        let rq = run_entry_rq(&gpu, &gpu_scene, &buffers, "traverse_test_main", &frame, &probes).unwrap();
        let compute = run_entry(&gpu, &buffers, "traverse_test_main", &frame, &probes).unwrap();
        let mut hits = 0;
        for ((probe, got), comp) in probes.iter().zip(rq.iter()).zip(compute.iter()) {
            match gpu_scene.trace_cpu(probe.point, probe.normal, 1e30) {
                Some(w) => {
                    hits += 1;
                    assert!((got[0] - w.t).abs() < 1e-3, "ray {:?}: rq t {}, cpu {}", probe.point, got[0], w.t);
                    if (got[0] - w.t).abs() > 1e-5 {
                        assert_eq!(got[1].to_bits(), w.tri, "ray {:?}: rq tri", probe.point);
                    }
                    if got[1].to_bits() == comp[1].to_bits() {
                        assert!((got[2] - comp[2]).abs() < 1e-3 && (got[3] - comp[3]).abs() < 1e-3, "barycentrics rq {got:?} vs compute {comp:?}");
                    }
                }
                None => assert!(got[0] < 0.0, "miss expected, rq gave {got:?}"),
            }
        }
        assert!(hits > 50, "the rays hit something: {hits}");
    }

    /// As visibility_ignores_a_wall_beyond_t_max_in_the_same_leaf, through the ray-query traversal.
    #[test]
    fn rq_visibility_ignores_a_wall_beyond_t_max() {
        let Some(gpu) = rq_gpu() else { return };
        let mut wall = Mesh::new("wall", ArchId(1));
        wall.positions =
            vec![[2.0, -1.0, -1.0], [2.0, 1.0, -1.0], [2.0, 1.0, 1.0], [2.0, -1.0, 1.0], [-1.9, 4.0, 0.0], [-1.8, 5.0, 0.0], [-1.9, 5.0, 0.5]].into();
        wall.indices = vec![0, 1, 2, 0, 2, 3, 4, 5, 6].into();
        let gpu_scene = build_gpu_scene(&Scene3d { meshes: vec![wall], ..Default::default() }, false, None);
        let buffers = upload_scene(&gpu, &gpu_scene);
        let probes = vec![
            GpuProbe { point: [-2.0, 0.0, 0.0], normal: [1.0, 0.0, 0.0], _a: 1.0, ..Default::default() },
            GpuProbe { point: [-2.0, 0.0, 0.0], normal: [1.0, 0.0, 0.0], _a: 10.0, ..Default::default() },
        ];
        let frame = GpuFrame { probe_count: 2, ..Default::default() };
        let out = run_entry_rq(&gpu, &gpu_scene, &buffers, "visibility_test_main", &frame, &probes).unwrap();
        assert!(out[0][0..3].iter().all(|v| (v - 1.0).abs() < 1e-6), "the wall is past t_max 1 m: {:?}", out[0]);
        assert!(out[1][0..3].iter().all(|v| v.abs() < 1e-6), "the wall is within t_max 10 m: {:?}", out[1]);
    }

    /// Shadow rays through glass, housings and walls: the ray-query visibility equals the compute path's.
    #[test]
    fn rq_visibility_matches_the_compute_path() {
        let Some(gpu) = rq_gpu() else { return };
        let mut rng = Rng(7);
        let scene = random_prisms(&mut rng, 40);
        let gpu_scene = build_gpu_scene(&scene, false, None);
        let buffers = upload_scene(&gpu, &gpu_scene);
        let probes = random_rays(&mut rng, 256, |r| r.between(0.5, 30.0));
        let frame = GpuFrame { probe_count: probes.len() as u32, ..Default::default() };
        let rq = run_entry_rq(&gpu, &gpu_scene, &buffers, "visibility_test_main", &frame, &probes).unwrap();
        let compute = run_entry(&gpu, &buffers, "visibility_test_main", &frame, &probes).unwrap();
        let differ: Vec<_> = rq.iter().zip(compute.iter()).enumerate().filter(|(_, (a, b))| (0..3).any(|k| (a[k] - b[k]).abs() > 1e-4)).collect();
        assert!(differ.len() <= 2, "rq and compute visibility differ on {} of 256 rays, e.g. {:?}", differ.len(), differ.first());
    }

    #[test]
    fn a_closed_glass_pane_tints_a_shadow_ray_once() {
        let Some(gpu) = crate::gputest::shared_compute() else {
            eprintln!("SKIP: no compute device");
            return;
        };
        // The ray crosses both faces of the prism.
        let expected = passes(1.0, 2);
        let scene = Scene3d { meshes: vec![prism("glass", 2, [0.0, -1.0, -1.0], [0.02, 1.0, 1.0])], ..Default::default() };
        let gpu_scene = build_gpu_scene(&scene, false, None);
        let buffers = upload_scene(&gpu, &gpu_scene);
        let probes = vec![GpuProbe { point: [-2.0, 0.0, 0.0], normal: [1.0, 0.0, 0.0], _a: 10.0, ..Default::default() }];
        let frame = GpuFrame { probe_count: 1, ..Default::default() };
        let out = run_entry(&gpu, &buffers, "visibility_test_main", &frame, &probes).unwrap();
        assert!(out[0][0..3].iter().zip(expected).all(|(a, b)| (a - b).abs() < 1e-5), "expected {expected:?}, got {:?}", out[0]);
    }

    #[test]
    fn two_panes_tint_a_shadow_ray_twice() {
        let Some(gpu) = crate::gputest::shared_compute() else {
            eprintln!("SKIP: no compute device");
            return;
        };
        let expected = passes(1.0, 4);
        let scene = Scene3d {
            meshes: vec![prism("glass", 2, [0.0, -1.0, -1.0], [0.02, 1.0, 1.0]), prism("glass", 3, [0.5, -1.0, -1.0], [0.52, 1.0, 1.0])],
            ..Default::default()
        };
        let gpu_scene = build_gpu_scene(&scene, false, None);
        let buffers = upload_scene(&gpu, &gpu_scene);
        let probes = vec![GpuProbe { point: [-2.0, 0.0, 0.0], normal: [1.0, 0.0, 0.0], _a: 10.0, ..Default::default() }];
        let frame = GpuFrame { probe_count: 1, ..Default::default() };
        let out = run_entry(&gpu, &buffers, "visibility_test_main", &frame, &probes).unwrap();
        assert!(out[0][0..3].iter().zip(expected).all(|(a, b)| (a - b).abs() < 1e-5), "expected {expected:?}, got {:?}", out[0]);
    }

    #[test]
    fn fresnel_dims_a_shadow_ray_at_a_steep_angle() {
        let Some(gpu) = crate::gputest::shared_compute() else {
            eprintln!("SKIP: no compute device");
            return;
        };
        // The ray meets the pane at cosine 0.463.
        let expected = passes(0.463, 2);
        let scene = Scene3d { meshes: vec![prism("glass", 2, [0.0, -1.0, -1.0], [0.02, 1.0, 1.0])], ..Default::default() };
        let gpu_scene = build_gpu_scene(&scene, false, None);
        let buffers = upload_scene(&gpu, &gpu_scene);
        // Probe from (-1.0, 0.0, -1.914) along (0.463, 0.0, 0.886)
        // This ray crosses the pane near the origin.
        let probes = vec![GpuProbe { point: [-1.0, 0.0, -1.914], normal: [0.463, 0.0, 0.886], _a: 10.0, ..Default::default() }];
        let frame = GpuFrame { probe_count: 1, ..Default::default() };
        let out = run_entry(&gpu, &buffers, "visibility_test_main", &frame, &probes).unwrap();
        assert!(out[0][0..3].iter().zip(expected).all(|(a, b)| (a - b).abs() < 1e-4), "expected {expected:?}, got {:?}", out[0]);
    }

    #[test]
    fn an_empty_scene_misses() {
        let Some(gpu) = crate::gputest::shared_compute() else {
            eprintln!("SKIP: no compute device");
            return;
        };
        let scene = build_gpu_scene(&Scene3d::default(), false, None);
        let buffers = upload_scene(&gpu, &scene);
        let probes = vec![GpuProbe { point: [0.0, 0.0, 0.0], normal: [0.0, 0.0, 1.0], _a: 1e30, ..Default::default() }];
        let frame = GpuFrame { probe_count: 1, ..Default::default() };
        let out = run_entry(&gpu, &buffers, "traverse_test_main", &frame, &probes).unwrap();
        assert!(out[0][0] < 0.0, "empty scene should miss: {:?}", out[0]);
    }

    #[test]
    fn a_glass_pane_that_the_ray_misses_is_clear() {
        let Some(gpu) = crate::gputest::shared_compute() else {
            eprintln!("SKIP: no compute device");
            return;
        };
        // Glass pane at x=2, y=2..3; ray goes along x-axis at y=0, so it misses the pane.
        let scene = Scene3d { meshes: vec![prism("glass", 2, [2.0, 2.0, -1.0], [2.02, 3.0, 1.0])], ..Default::default() };
        let gpu_scene = build_gpu_scene(&scene, false, None);
        let buffers = upload_scene(&gpu, &gpu_scene);
        let probes = vec![GpuProbe { point: [-2.0, 0.0, 0.0], normal: [1.0, 0.0, 0.0], _a: 10.0, ..Default::default() }];
        let frame = GpuFrame { probe_count: 1, ..Default::default() };
        let out = run_entry(&gpu, &buffers, "visibility_test_main", &frame, &probes).unwrap();
        assert!(out[0][0..3].iter().all(|v| (v - 1.0).abs() < 1e-5), "missed pane should be clear: {:?}", out[0]);
    }

    #[test]
    fn three_glass_panes_tint_three_times() {
        let Some(gpu) = crate::gputest::shared_compute() else {
            eprintln!("SKIP: no compute device");
            return;
        };
        let expected = passes(1.0, 6);
        let scene = Scene3d {
            meshes: vec![
                prism("glass", 2, [0.0, -1.0, -1.0], [0.02, 1.0, 1.0]),
                prism("glass", 3, [0.5, -1.0, -1.0], [0.52, 1.0, 1.0]),
                prism("glass", 4, [1.0, -1.0, -1.0], [1.02, 1.0, 1.0]),
            ],
            ..Default::default()
        };
        let gpu_scene = build_gpu_scene(&scene, false, None);
        let buffers = upload_scene(&gpu, &gpu_scene);
        let probes = vec![GpuProbe { point: [-2.0, 0.0, 0.0], normal: [1.0, 0.0, 0.0], _a: 10.0, ..Default::default() }];
        let frame = GpuFrame { probe_count: 1, ..Default::default() };
        let out = run_entry(&gpu, &buffers, "visibility_test_main", &frame, &probes).unwrap();
        assert!(out[0][0..3].iter().zip(expected).all(|(a, b)| (a - b).abs() < 1e-5), "expected {expected:?}, got {:?}", out[0]);
    }

    #[test]
    fn an_opaque_wall_before_glass_blocks_light() {
        let Some(gpu) = crate::gputest::shared_compute() else {
            eprintln!("SKIP: no compute device");
            return;
        };
        // Wall at x=0, glass at x=0.5. Ray from x=-2 hits wall first.
        let scene = Scene3d {
            meshes: vec![prism("wall", 3, [0.0, -1.0, -1.0], [0.02, 1.0, 1.0]), prism("glass", 2, [0.5, -1.0, -1.0], [0.52, 1.0, 1.0])],
            ..Default::default()
        };
        let gpu_scene = build_gpu_scene(&scene, false, None);
        let buffers = upload_scene(&gpu, &gpu_scene);
        let probes = vec![GpuProbe { point: [-2.0, 0.0, 0.0], normal: [1.0, 0.0, 0.0], _a: 10.0, ..Default::default() }];
        let frame = GpuFrame { probe_count: 1, ..Default::default() };
        let out = run_entry(&gpu, &buffers, "visibility_test_main", &frame, &probes).unwrap();
        assert!(out[0][0..3].iter().all(|v| *v < 1e-5), "opaque wall should block: {:?}", out[0]);
    }

    #[test]
    fn a_grazing_ray_through_glass_is_mostly_reflected() {
        let Some(gpu) = crate::gputest::shared_compute() else {
            eprintln!("SKIP: no compute device");
            return;
        };
        // The ray meets the pane at cosine 0.2.
        let expected = passes(0.2, 2);
        let scene = Scene3d { meshes: vec![prism("glass", 2, [0.0, -1.0, -1.0], [0.02, 1.0, 1.0])], ..Default::default() };
        let gpu_scene = build_gpu_scene(&scene, false, None);
        let buffers = upload_scene(&gpu, &gpu_scene);
        // Probe from (-1.0, 0.0, -4.899) along (0.2, 0.0, 0.9798)
        // This ray crosses the pane near the origin.
        let probes = vec![GpuProbe { point: [-1.0, 0.0, -4.899], normal: [0.2, 0.0, 0.9798], _a: 10.0, ..Default::default() }];
        let frame = GpuFrame { probe_count: 1, ..Default::default() };
        let out = run_entry(&gpu, &buffers, "visibility_test_main", &frame, &probes).unwrap();
        assert!(out[0][0..3].iter().zip(expected).all(|(a, b)| (a - b).abs() < 1e-4), "expected {expected:?}, got {:?}", out[0]);
    }

    /// Folded glass doors stay clear one behind another, and no number of panes makes a wall let light by.
    #[test]
    fn many_panes_in_line_never_open_a_wall() {
        let panes = |n: usize, wall: bool| {
            let mut meshes: Vec<Mesh> =
                (0..n).map(|k| prism("glass", k as u32, [0.1 * k as f32, -1.0, -1.0], [0.1 * k as f32 + 0.02, 1.0, 1.0])).collect();
            meshes.extend(wall.then(|| prism("wall", 90, [8.0, -1.0, -1.0], [8.1, 1.0, 1.0])));
            build_gpu_scene(&Scene3d { meshes, ..Default::default() }, false, None)
        };
        let probes = vec![GpuProbe { point: [-2.0, 0.0, 0.0], normal: [1.0, 0.0, 0.0], _a: 20.0, ..Default::default() }];
        let frame = GpuFrame { probe_count: 1, ..Default::default() };
        for (gpu, rq) in [(crate::gputest::shared_compute(), false), (crate::gputest::shared_compute_rq().filter(|g| g.ray_query), true)] {
            let Some(gpu) = gpu else { continue };
            for (n, wall) in [(0, true), (7, true), (8, true), (12, true), (31, true), (32, true), (60, true), (12, false), (31, false), (60, false)]
            {
                let scene = panes(n, wall);
                let buffers = upload_scene(&gpu, &scene);
                let out = if rq {
                    run_entry_rq(&gpu, &scene, &buffers, "visibility_test_main", &frame, &probes)
                } else {
                    run_entry(&gpu, &buffers, "visibility_test_main", &frame, &probes)
                };
                let want = if wall || n > 32 { [0.0; 3] } else { passes(1.0, 2 * n as i32) };
                let got = out.unwrap()[0];
                assert!((0..3).all(|c| (got[c] - want[c]).abs() < 1e-3), "{n} panes, wall {wall}, ray queries {rq}: {got:?}, not {want:?}");
            }
        }
    }
}
