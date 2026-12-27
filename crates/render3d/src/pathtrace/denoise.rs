//! The denoiser (phase 11): an edge-aware à-trous wavelet filter in WGSL (`pt/denoise.wgsl`),
//! [`ITERATIONS`] passes at strides 1, 2, 4, 8, 16, each tap weighted by colour variance (SVGF's
//! sigma_l), normal and albedo similarity to the centre, guided by the path tracer's first-hit
//! AOVs. No ML, no C++.
//!
//! One pass is a 5 x 5 B3-spline kernel (1/16, 1/4, 3/8, 1/4, 1/16 per axis) whose taps sit
//! `step` pixels apart; doubling the step per pass widens the footprint to 61 pixels with 25 taps
//! a pass. The edge-stopping weights keep the filter from averaging across a change of albedo or
//! of surface direction (the guides), or across a colour change much larger than the centre's
//! variance-guided noise. Pixels with no hit (the sky) are copied and never contribute.

use super::device::ComputeGpu;
use crate::faults::{Fault, Filled, as_large_as_fits, attempt};
use bytemuck::{Pod, Zeroable};

/// Passes of the filter.
pub const ITERATIONS: u32 = 5;
/// How far a pixel is read from: two taps of each stride.
const REACH: u32 = 2 * ((1 << ITERATIONS) - 1);
/// The fewest rows filtered at once.
const LEAST_ROWS: u32 = 128;
/// Edge-stopping width in standard deviations of the two pixels' combined variance (SVGF's
/// `sigma_l`), with normal (cosine power) and albedo (absolute) guides.
pub const SIGMA_COLOR: f32 = 4.0;
pub const SIGMA_NORMAL: f32 = 64.0;
pub const SIGMA_ALBEDO: f32 = 0.1;
/// Edge-stopping width of the roughness guide (absolute difference of the first-hit roughness),
/// used when the guide is on.
pub const SIGMA_ROUGHNESS: f32 = 0.1;

/// `DenoiseParams` of `denoise.wgsl` (std140, 48 bytes).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
struct DenoiseParams {
    size: [u32; 2],
    step: u32,
    _pad: u32,
    sigma_c: f32,
    sigma_n: f32,
    sigma_a: f32,
    _pad2: f32,
    /// 1 when the roughness guide is on.
    guide_roughness: u32,
    sigma_r: f32,
    _pad3: [u32; 2],
}

/// The compute pipeline of `atrous_main` and the layout of its bind group: params (uniform), src
/// and guide (read-only), dst (read-write) — the same as `PtPipelines::denoise` and
/// `denoise_layout`, built alone so a denoise does not compile the whole kernel module.
struct AtrousPipeline {
    layout: wgpu::BindGroupLayout,
    pipeline: wgpu::ComputePipeline,
}

fn layout_entry(binding: u32, ty: wgpu::BufferBindingType) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::COMPUTE,
        ty: wgpu::BindingType::Buffer { ty, has_dynamic_offset: false, min_binding_size: None },
        count: None,
    }
}

fn build_pipeline(gpu: &ComputeGpu) -> Result<AtrousPipeline, String> {
    let d = &gpu.device;
    let scope = d.push_error_scope(wgpu::ErrorFilter::Validation);
    let read = wgpu::BufferBindingType::Storage { read_only: true };
    let write = wgpu::BufferBindingType::Storage { read_only: false };
    let layout = d.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("pt denoise"),
        entries: &[layout_entry(0, wgpu::BufferBindingType::Uniform), layout_entry(1, read), layout_entry(2, read), layout_entry(3, write)],
    });
    let module = crate::shader_registry::module(d, "pt-denoise").ok_or("the pt-denoise shader cannot be made")?;
    let pipeline_layout = d.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("pt denoise"),
        bind_group_layouts: &[Some(&layout)],
        immediate_size: 0,
    });
    let pipeline = d.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
        label: Some("pt denoise"),
        layout: Some(&pipeline_layout),
        module: &module,
        entry_point: Some("atrous_main"),
        compilation_options: Default::default(),
        cache: None,
    });
    match futures::executor::block_on(scope.pop()) {
        Some(e) => Err(format!("the denoise pipeline does not build: {e}")),
        None => Ok(AtrousPipeline { layout, pipeline }),
    }
}

/// The pixel count of `size`, or why the inputs cannot be filtered on `gpu`.
fn check_inputs(gpu: &ComputeGpu, color: usize, aov: usize, size: (u32, u32)) -> Result<usize, String> {
    let (w, h) = size;
    if w == 0 || h == 0 {
        return Err(format!("denoise: the image is {w} x {h} pixels"));
    }
    let pixels = u64::from(w) * u64::from(h);
    if color as u64 != pixels {
        return Err(format!("denoise: {color} colours for a {w} x {h} image"));
    }
    if aov as u64 != 2 * pixels {
        return Err(format!("denoise: {aov} guide entries for a {w} x {h} image (two per pixel)"));
    }
    let limits = gpu.device.limits();
    let guide_bytes = 2 * pixels * 16;
    let largest = u64::from(limits.max_storage_buffer_binding_size).min(limits.max_buffer_size);
    if guide_bytes > largest {
        return Err(format!("denoise: a {w} x {h} image needs a {guide_bytes} byte guide buffer; the device allows {largest}"));
    }
    if w.div_ceil(8) > limits.max_compute_workgroups_per_dimension || h.div_ceil(8) > limits.max_compute_workgroups_per_dimension {
        return Err(format!("denoise: a {w} x {h} image is more workgroups than the device dispatches"));
    }
    Ok(pixels as usize)
}

/// Denoise `color` (`size.0 · size.1` linear RGB values, w is the pixel variance of the mean:
/// luminance-squared, with negative or non-finite values treated as 0) guided by `aov` (two entries
/// per pixel: albedo with w = 1 where something was hit, then normal and distance; the layout the
/// kernel writes). Returns the filtered colours with w = 1. Pixels with no hit are left as they are.
/// The roughness guide is off; see [`denoise_guided`].
pub fn denoise(gpu: &ComputeGpu, color: &[[f32; 4]], aov: &[[f32; 4]], size: (u32, u32)) -> Result<Vec<[f32; 4]>, String> {
    denoise_guided(gpu, color, aov, size, false)
}

/// [`denoise`] with the first-hit roughness (`aov[2i].w - 1` on a hit) as a further guide when
/// `roughness_guide` is on: taps whose roughness differs from the centre's are weighted by
/// exp(-Δr² / [`SIGMA_ROUGHNESS`]²), and the colour sigma shrinks to clamp(r / 0.3, 0.25, 1) of its
/// value at glossy centres, so reflections are filtered less than diffuse walls.
///
/// A picture the card has no memory for is filtered in bands of rows, with the same result.
pub fn denoise_guided(
    gpu: &ComputeGpu,
    color: &[[f32; 4]],
    aov: &[[f32; 4]],
    size: (u32, u32),
    roughness_guide: bool,
) -> Result<Vec<[f32; 4]>, String> {
    check_inputs(gpu, color.len(), aov.len(), size)?;
    let atrous = build_pipeline(gpu)?;
    let rows = std::iter::successors(Some(size.1), |r| (*r > LEAST_ROWS).then(|| r.div_ceil(2).max(LEAST_ROWS)));
    as_large_as_fits(rows, |rows| attempt(&gpu.device, || in_bands(gpu, &atrous, color, aov, size, rows, roughness_guide))).map_err(|e| e.brief())
}

/// The filter over `rows` rows of the picture at a time, each band with the rows its pixels are read from.
fn in_bands(
    gpu: &ComputeGpu,
    atrous: &AtrousPipeline,
    color: &[[f32; 4]],
    aov: &[[f32; 4]],
    (w, h): (u32, u32),
    rows: u32,
    roughness_guide: bool,
) -> Result<Vec<[f32; 4]>, String> {
    let mut out = Vec::with_capacity(color.len());
    let wide = w as usize;
    for top in (0..h).step_by(rows.max(1) as usize) {
        let end = top.saturating_add(rows).min(h);
        let (from, to) = (top.saturating_sub(REACH), end.saturating_add(REACH).min(h));
        let (first, last) = (from as usize * wide, to as usize * wide);
        let (Some(colors), Some(guides)) = (color.get(first..last), aov.get(2 * first..2 * last)) else {
            return Err("denoise: the picture is smaller than it says".to_string());
        };
        let band = filter(gpu, atrous, colors, guides, (w, to - from), roughness_guide)?;
        out.extend_from_slice(band.get((top - from) as usize * wide..(end - from) as usize * wide).unwrap_or_default());
    }
    Ok(out)
}

/// All passes over one picture or band of it.
fn filter(
    gpu: &ComputeGpu,
    atrous: &AtrousPipeline,
    color: &[[f32; 4]],
    aov: &[[f32; 4]],
    size: (u32, u32),
    roughness_guide: bool,
) -> Result<Vec<[f32; 4]>, String> {
    let pixels = color.len();
    let d = &gpu.device;
    let scope = d.push_error_scope(wgpu::ErrorFilter::Validation);
    let bytes = (pixels * 16) as u64;
    // The colour's w is the per-pixel variance of the mean; clamp it to finite non-negative values
    // before the pass and restore w = 1 on the readback for the caller's old opaque colour API.
    let opaque: Vec<[f32; 4]> = color.iter().map(|c| [c[0], c[1], c[2], if c[3].is_finite() && c[3] >= 0.0 { c[3] } else { 0.0 }]).collect();
    let usage = wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC;
    let ping = [
        d.filled(&wgpu::util::BufferInitDescriptor { label: Some("pt denoise a"), contents: bytemuck::cast_slice(&opaque), usage }),
        d.create_buffer(&wgpu::BufferDescriptor { label: Some("pt denoise b"), size: bytes, usage, mapped_at_creation: false }),
    ];
    let guide = d.filled(&wgpu::util::BufferInitDescriptor {
        label: Some("pt denoise guide"),
        contents: bytemuck::cast_slice(aov),
        usage: wgpu::BufferUsages::STORAGE,
    });
    let mut enc = d.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("pt denoise") });
    for k in 0..ITERATIONS {
        let params = DenoiseParams {
            size: [size.0, size.1],
            step: 1 << k,
            sigma_c: SIGMA_COLOR,
            sigma_n: SIGMA_NORMAL,
            sigma_a: SIGMA_ALBEDO,
            guide_roughness: u32::from(roughness_guide),
            sigma_r: SIGMA_ROUGHNESS,
            ..Default::default()
        };
        let uniform = d.filled(&wgpu::util::BufferInitDescriptor {
            label: Some("pt denoise params"),
            contents: bytemuck::bytes_of(&params),
            usage: wgpu::BufferUsages::UNIFORM,
        });
        let bind = d.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("pt denoise"),
            layout: &atrous.layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: uniform.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: ping[(k % 2) as usize].as_entire_binding() },
                wgpu::BindGroupEntry { binding: 2, resource: guide.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 3, resource: ping[((k + 1) % 2) as usize].as_entire_binding() },
            ],
        });
        // One pass per iteration: the next one reads what this one wrote.
        let mut pass = enc.begin_compute_pass(&wgpu::ComputePassDescriptor { label: Some("pt denoise"), timestamp_writes: None });
        pass.set_pipeline(&atrous.pipeline);
        pass.set_bind_group(0, &bind, &[]);
        pass.dispatch_workgroups(size.0.div_ceil(8), size.1.div_ceil(8), 1);
    }
    let read = d.create_buffer(&wgpu::BufferDescriptor {
        label: Some("pt denoise read"),
        size: bytes,
        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    enc.copy_buffer_to_buffer(&ping[(ITERATIONS % 2) as usize], 0, &read, 0, bytes);
    let index = gpu.queue.submit([enc.finish()]);
    if let Some(e) = futures::executor::block_on(scope.pop()) {
        return Err(format!("denoise: {e}"));
    }
    read_back(gpu, &read, index)
}

/// The contents of the `MAP_READ` buffer `read`, which submission `index` fills, as colours.
fn read_back(gpu: &ComputeGpu, read: &wgpu::Buffer, index: wgpu::SubmissionIndex) -> Result<Vec<[f32; 4]>, String> {
    let slice = read.slice(..);
    let (tx, rx) = std::sync::mpsc::channel();
    slice.map_async(wgpu::MapMode::Read, move |r| {
        let _ = tx.send(r);
    });
    super::passes::wait(&gpu.device, index, "the filter")?;
    rx.recv().map_err(|e| e.to_string())?.map_err(|e| e.to_string())?;
    let out: Vec<[f32; 4]> = {
        let view = slice.get_mapped_range().map_err(|e| e.to_string())?;
        let mut result: Vec<[f32; 4]> = bytemuck::cast_slice(&view).to_vec();
        for px in &mut result {
            px[3] = 1.0;
        }
        result
    };
    read.unmap();
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    const N: u32 = 64;
    const WALL: [f32; 3] = [0.5, 0.5, 0.5];
    const UP: [f32; 3] = [0.0, 0.0, 1.0];
    const SIDE: [f32; 3] = [1.0, 0.0, 0.0];

    /// Bands leave no seam: every pixel is what it is with the whole picture at once.
    #[test]
    fn a_picture_filtered_in_bands_is_the_same() {
        let Some(gpu) = compute() else { return };
        let (w, h) = (40u32, 300u32);
        let mut noise = Noise(0x2545_f491);
        let colors: Vec<[f32; 4]> =
            (0..w * h).map(|i| [0.5 + 0.1 * noise.next() + (i / w) as f32 * 1e-3, 0.5, 0.4 + 0.1 * noise.next(), 0.01]).collect();
        let aov: Vec<[f32; 4]> = (0..w * h).flat_map(|i| [[0.5, 0.5, if i / w > 140 { 0.45 } else { 0.5 }, 1.3], [0.0, 0.0, 1.0, 1.0]]).collect();
        let atrous = build_pipeline(&gpu).unwrap();
        let whole = in_bands(&gpu, &atrous, &colors, &aov, (w, h), h, false).unwrap();
        assert_eq!(whole, denoise(&gpu, &colors, &aov, (w, h)).unwrap());
        for rows in [128, 77] {
            assert_eq!(in_bands(&gpu, &atrous, &colors, &aov, (w, h), rows, false).unwrap(), whole, "{rows} rows at a time");
        }
    }

    /// One pixel of a synthetic frame: the colour the tracer accumulated and its first-hit guides.
    #[derive(Clone, Copy)]
    struct Pixel {
        color: [f32; 3],
        albedo: [f32; 3],
        normal: [f32; 3],
        hit: bool,
    }

    /// A flat wall's worth of guides around `color`.
    fn wall(color: [f32; 3]) -> Pixel {
        Pixel { color, albedo: WALL, normal: UP, hit: true }
    }

    /// xorshift32 in [-1, 1): the same noise on every run.
    struct Noise(u32);

    impl Noise {
        fn next(&mut self) -> f32 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 17;
            self.0 ^= self.0 << 5;
            (self.0 >> 8) as f32 / 8_388_608.0 - 1.0
        }
    }

    fn image(mut f: impl FnMut(u32, u32) -> Pixel) -> Vec<Pixel> {
        (0..N * N).map(|i| f(i % N, i / N)).collect()
    }

    /// Run [`denoise`] over `pixels` (row-major `w · h`), failing the test on an `Err`.
    fn run(gpu: &ComputeGpu, pixels: &[Pixel], size: (u32, u32)) -> Vec<[f32; 4]> {
        let color: Vec<[f32; 4]> = pixels.iter().map(|p| [p.color[0], p.color[1], p.color[2], 1.0]).collect();
        let aov: Vec<[f32; 4]> = pixels
            .iter()
            .flat_map(|p| [[p.albedo[0], p.albedo[1], p.albedo[2], if p.hit { 1.0 } else { 0.0 }], [p.normal[0], p.normal[1], p.normal[2], 1.0]])
            .collect();
        match denoise(gpu, &color, &aov, size) {
            Ok(out) => {
                assert_eq!(out.len(), pixels.len(), "one colour per pixel");
                out
            }
            Err(e) => {
                assert!(false, "denoise failed: {e}");
                Vec::new()
            }
        }
    }

    fn compute() -> Option<ComputeGpu> {
        let gpu = crate::gputest::shared_compute();
        if gpu.is_none() {
            eprintln!("SKIP: no compute device");
        }
        gpu
    }

    /// Mean of channel values of the pixels in columns `x0..x1`, all rows.
    fn band_mean(out: &[[f32; 4]], x0: u32, x1: u32) -> f32 {
        let mut sum = 0.0f64;
        let mut count = 0u32;
        for y in 0..N {
            for x in x0..x1 {
                let p = out[(y * N + x) as usize];
                sum += f64::from(p[0] + p[1] + p[2]);
                count += 3;
            }
        }
        (sum / f64::from(count)) as f32
    }

    fn rmse(out: &[[f32; 4]], expected: f32) -> f32 {
        let sum: f64 = out.iter().flat_map(|p| [p[0], p[1], p[2]]).map(|v| f64::from(v - expected).powi(2)).sum();
        (sum / (out.len() * 3) as f64).sqrt() as f32
    }

    /// Left half `left`, right half `right`: the colour steps from 0.40 to 0.50, the guide named by
    /// `guide` carries the other edge. `flat` leaves both guides identical across the step.
    fn halves(guide: &str, flat: bool) -> Vec<Pixel> {
        image(|x, _| {
            let right = x >= N / 2;
            let color = if right { [0.5; 3] } else { [0.4; 3] };
            let mut p = wall(color);
            if right && !flat {
                match guide {
                    "albedo" => p.albedo = [0.8; 3],
                    _ => p.normal = SIDE,
                }
            } else if !right && !flat && guide == "albedo" {
                p.albedo = [0.2; 3];
            }
            p
        })
    }

    /// The step survives: each half keeps its mean (within 2 %) and the two pixels either side of
    /// the edge hold their half's value to within 10 % of the step's height.
    fn assert_step_kept(out: &[[f32; 4]]) {
        let (left, right) = (band_mean(out, 0, N / 2), band_mean(out, N / 2, N));
        assert!((left - 0.4).abs() <= 0.4 * 0.02, "left half mean {left}");
        assert!((right - 0.5).abs() <= 0.5 * 0.02, "right half mean {right}");
        let (near_left, near_right) = (band_mean(out, N / 2 - 2, N / 2), band_mean(out, N / 2, N / 2 + 2));
        assert!((near_left - 0.4).abs() <= 0.1 * 0.1, "left edge band {near_left} mixed with the other side");
        assert!((near_right - 0.5).abs() <= 0.1 * 0.1, "right edge band {near_right} mixed with the other side");
    }

    #[test]
    fn denoise_flattens_noise_on_a_flat_wall() {
        let Some(gpu) = compute() else { return };
        let mut noise = Noise(0x9e37_79b9);
        let pixels = image(|_, _| wall([0.5 * (1.0 + 0.2 * noise.next()), 0.5 * (1.0 + 0.2 * noise.next()), 0.5 * (1.0 + 0.2 * noise.next())]));
        let before: Vec<[f32; 4]> = pixels.iter().map(|p| [p.color[0], p.color[1], p.color[2], 1.0]).collect();
        let (noisy, clean) = (rmse(&before, 0.5), rmse(&run(&gpu, &pixels, (N, N)), 0.5));
        assert!(noisy > 0.04, "the synthetic wall is noisy ({noisy})");
        assert!(clean <= 0.3 * noisy, "RMSE {noisy} -> {clean}: less than 70 % of the noise gone");
    }

    #[test]
    fn denoise_keeps_an_edge_between_albedos() {
        let Some(gpu) = compute() else { return };
        assert_step_kept(&run(&gpu, &halves("albedo", false), (N, N)));
        // Control: the colour step alone is too small for the colour weight to stop (a 0.1 step at
        // a 0.4 centre); with the same guides on both sides the edge does blur. So it is the
        // albedo guide that keeps the step above.
        let blurred = run(&gpu, &halves("albedo", true), (N, N));
        assert!(band_mean(&blurred, N / 2 - 2, N / 2) > 0.4 + 0.1 * 0.1, "without the guide the edge mixes");
    }

    #[test]
    fn denoise_keeps_an_edge_between_normals() {
        let Some(gpu) = compute() else { return };
        assert_step_kept(&run(&gpu, &halves("normal", false), (N, N)));
        let blurred = run(&gpu, &halves("normal", true), (N, N));
        assert!(band_mean(&blurred, N / 2 - 2, N / 2) > 0.4 + 0.1 * 0.1, "without the guide the edge mixes");
    }

    #[test]
    fn pixels_without_a_hit_are_left_alone() {
        let Some(gpu) = compute() else { return };
        let mut noise = Noise(0x2545_f491);
        // The right half is sky: bright, noisy and never part of a hit pixel's average.
        let pixels = image(|x, _| {
            if x < N / 2 {
                wall([0.5; 3])
            } else {
                Pixel { color: [50.0 * (noise.next() + 1.0), 20.0 * (noise.next() + 1.0), 5.0 * (noise.next() + 1.0)], hit: false, ..wall([0.0; 3]) }
            }
        });
        let out = run(&gpu, &pixels, (N, N));
        for (i, (p, o)) in pixels.iter().zip(&out).enumerate() {
            if p.hit {
                assert!(o[..3].iter().all(|v| (v - 0.5).abs() <= 1e-5), "pixel {i} took sky into its average: {o:?}");
            } else {
                assert_eq!(o[..3], p.color[..], "the sky pixel {i} is copied");
            }
        }
        // An image that hits nothing comes back as it went in.
        let all_sky: Vec<Pixel> = pixels.iter().map(|p| Pixel { hit: false, ..*p }).collect();
        let out = run(&gpu, &all_sky, (N, N));
        assert!(all_sky.iter().zip(&out).all(|(p, o)| o[..3] == p.color[..]));
    }

    #[test]
    fn a_constant_image_stays_constant() {
        let Some(gpu) = compute() else { return };
        let pixels = image(|_, _| wall([0.25, 0.5, 0.75]));
        let out = run(&gpu, &pixels, (N, N));
        for (i, o) in out.iter().enumerate() {
            let err = (o[0] - 0.25).abs().max((o[1] - 0.5).abs()).max((o[2] - 0.75).abs());
            assert!(err <= 1e-5, "pixel {i} drifted by {err}: {o:?}");
            assert_eq!(o[3], 1.0, "the result is opaque");
        }
    }

    #[test]
    fn an_image_that_is_not_a_multiple_of_the_workgroup_is_filtered_whole() {
        let Some(gpu) = compute() else { return };
        let (w, h) = (13u32, 7u32);
        let pixels: Vec<Pixel> = (0..w * h).map(|_| wall([0.3, 0.6, 0.9])).collect();
        let out = run(&gpu, &pixels, (w, h));
        assert!(out.iter().all(|o| (o[0] - 0.3).abs() <= 1e-5 && (o[1] - 0.6).abs() <= 1e-5 && (o[2] - 0.9).abs() <= 1e-5 && o[3] == 1.0));
    }

    #[test]
    fn dark_pixels_average_with_their_brighter_noisy_neighbours() {
        let Some(gpu) = compute() else { return };
        let mut noise = Noise(0x3c6e_f375);
        let pixels: Vec<Pixel> = image(|_, _| {
            let mean = (0..4).map(|_| if noise.next() < -0.5 { 1.0 } else { 0.0 }).sum::<f32>() / 4.0;
            wall([mean, mean, mean])
        });
        let color: Vec<[f32; 4]> = pixels.iter().map(|p| [p.color[0], p.color[1], p.color[2], 0.1875 / 4.0]).collect();
        let aov: Vec<[f32; 4]> = pixels
            .iter()
            .flat_map(|p| [[p.albedo[0], p.albedo[1], p.albedo[2], if p.hit { 1.0 } else { 0.0 }], [p.normal[0], p.normal[1], p.normal[2], 1.0]])
            .collect();
        let before = rmse(&color.iter().map(|p| [p[0], p[1], p[2], 1.0]).collect::<Vec<[f32; 4]>>(), 0.25);
        let out = denoise(&gpu, &color, &aov, (N, N)).unwrap();
        let after = rmse(&out, 0.25);
        assert!(after <= 0.3 * before, "RMSE {before} -> {after}: the dark pixels did not average with their brighter neighbours");
    }

    #[test]
    fn a_lighting_edge_with_low_variance_is_kept() {
        let Some(gpu) = compute() else { return };
        let pixels: Vec<Pixel> = image(|x, _| {
            let color = if x < N / 2 { [0.2; 3] } else { [0.8; 3] };
            wall(color)
        });
        let color: Vec<[f32; 4]> = pixels.iter().map(|p| [p.color[0], p.color[1], p.color[2], 1e-4]).collect();
        let aov: Vec<[f32; 4]> = pixels
            .iter()
            .flat_map(|p| [[p.albedo[0], p.albedo[1], p.albedo[2], if p.hit { 1.0 } else { 0.0 }], [p.normal[0], p.normal[1], p.normal[2], 1.0]])
            .collect();
        let out = denoise(&gpu, &color, &aov, (N, N)).unwrap();
        let left = band_mean(&out, N / 2 - 2, N / 2);
        let right = band_mean(&out, N / 2, N / 2 + 2);
        assert!((left - 0.2).abs() <= 0.01, "low-variance left edge band {left}");
        assert!((right - 0.8).abs() <= 0.01, "low-variance right edge band {right}");
    }

    #[test]
    fn a_lighting_edge_inside_the_noise_is_smoothed() {
        let Some(gpu) = compute() else { return };
        let pixels: Vec<Pixel> = image(|x, _| {
            let color = if x < N / 2 { [0.2; 3] } else { [0.8; 3] };
            wall(color)
        });
        let color: Vec<[f32; 4]> = pixels.iter().map(|p| [p.color[0], p.color[1], p.color[2], 0.05]).collect();
        let aov: Vec<[f32; 4]> = pixels
            .iter()
            .flat_map(|p| [[p.albedo[0], p.albedo[1], p.albedo[2], if p.hit { 1.0 } else { 0.0 }], [p.normal[0], p.normal[1], p.normal[2], 1.0]])
            .collect();
        let out = denoise(&gpu, &color, &aov, (N, N)).unwrap();
        let left = band_mean(&out, N / 2 - 2, N / 2);
        assert!(left > 0.21, "noise should smooth the edge, not keep it fixed: {left}");
    }

    #[test]
    fn a_black_hole_among_lit_neighbours_is_filled_and_real_black_stays() {
        let Some(gpu) = compute() else { return };
        // Noise-carrying lit wall on the left, noise-free black on the right, one hole in the lit part.
        let color: Vec<[f32; 4]> = (0..N * N)
            .map(|i| {
                let (x, y) = (i % N, i / N);
                if (x == 4 && y == 4) || x >= N / 2 { [0.0; 4] } else { [0.5, 0.5, 0.5, 0.01] }
            })
            .collect();
        let aov: Vec<[f32; 4]> = (0..N * N).flat_map(|_| [[0.5, 0.5, 0.5, 1.0], [0.0, 0.0, 1.0, 1.0]]).collect();
        let out = denoise(&gpu, &color, &aov, (N, N)).unwrap();
        let at = |x: u32, y: u32| out[(y * N + x) as usize][0];
        assert!((at(4, 4) - 0.5).abs() < 0.01, "the hole is filled: {}", at(4, 4));
        assert_eq!(at(N - 1, 4), 0.0, "black far from any light stays black");
    }

    #[test]
    fn denoise_zero_variance_constant_image_is_identity() {
        // With w = 0 the colour-weight denominator is (sigma_c^2 * (0 + 0) + 1e-8) = 16e-8.
        // For a constant image every tap has dl = 0, so every weight = b3(dx)*b3(dy) * 1 * 1 * 1
        // and the weighted average of a constant is that constant. The read-back resets w to 1.
        let Some(gpu) = compute() else { return };
        let count = (N as usize) * (N as usize);
        let color: Vec<[f32; 4]> = vec![[0.5, 0.5, 0.5, 0.0]; count];
        let aov: Vec<[f32; 4]> = (0..count).flat_map(|_| [[0.5, 0.5, 0.5, 1.0], [0.0, 0.0, 1.0, 1.0]]).collect();
        let out = denoise(&gpu, &color, &aov, (N, N)).unwrap();
        for (i, p) in out.iter().enumerate() {
            assert!(
                (p[0] - 0.5).abs() <= 1e-6 && (p[1] - 0.5).abs() <= 1e-6 && (p[2] - 0.5).abs() <= 1e-6,
                "constant zero-variance pixel {i}: {p:?}"
            );
            assert_eq!(p[3], 1.0, "read-back must set w = 1");
        }
    }

    #[test]
    fn denoise_zero_variance_preserves_noisy_colour() {
        // Zero variance on a genuinely noisy image: the colour-weight denominator is ~16e-8,
        // so any neighbour with |dl| > ~1e-4 gets weight exp(-(dl^2)/16e-8) ~= 0. Only the
        // centre tap (dl = 0) survives, and each pixel outputs its own colour — the filter is
        // identity in the per-pixel RGB sense.
        let Some(gpu) = compute() else { return };
        let mut noise = Noise(0xdeadbeef);
        let count = (N as usize) * (N as usize);
        let color: Vec<[f32; 4]> = (0..count)
            .map(|_| {
                let v = 0.5 * (1.0 + 0.2 * noise.next());
                [v, v, v, 0.0]
            })
            .collect();
        let aov: Vec<[f32; 4]> = (0..count).flat_map(|_| [[0.5, 0.5, 0.5, 1.0], [0.0, 0.0, 1.0, 1.0]]).collect();
        let out = denoise(&gpu, &color, &aov, (N, N)).unwrap();
        for (i, (in_px, out_px)) in color.iter().zip(out.iter()).enumerate() {
            let diff = (in_px[0] - out_px[0]).abs().max((in_px[1] - out_px[1]).abs()).max((in_px[2] - out_px[2]).abs());
            assert!(diff <= 1e-5, "zero-variance pixel {i} was denoised: in={in_px:?} out={out_px:?}");
            assert_eq!(out_px[3], 1.0);
        }
    }

    #[test]
    fn zero_variance_image_is_byte_identity() {
        // The zero-variance early return: the centre pixel copies through, so every pixel's RGB
        // comes back bit-exact and only w is reset to 1.
        let Some(gpu) = compute() else { return };
        let mut noise = Noise(0x9a2b_c1d4);
        let count = (N as usize) * (N as usize);
        let color: Vec<[f32; 4]> = (0..count)
            .map(|_| {
                let v = 0.5 * (1.0 + 0.2 * noise.next());
                [v, v, v, 0.0]
            })
            .collect();
        let aov: Vec<[f32; 4]> = (0..count).flat_map(|_| [[0.5, 0.5, 0.5, 1.0], [0.0, 0.0, 1.0, 1.0]]).collect();
        let out = denoise(&gpu, &color, &aov, (N, N)).unwrap();
        for (i, (in_px, out_px)) in color.iter().zip(out.iter()).enumerate() {
            assert_eq!(in_px[0], out_px[0], "pixel {i} r must be bit-exact: {in_px:?} -> {out_px:?}");
            assert_eq!(in_px[1], out_px[1], "pixel {i} g must be bit-exact: {out_px:?}");
            assert_eq!(in_px[2], out_px[2], "pixel {i} b must be bit-exact: {out_px:?}");
            assert_eq!(out_px[3], 1.0, "pixel {i} w must be reset to 1");
        }
    }

    #[test]
    fn zero_variance_pixels_do_not_freeze_their_noisy_neighbours() {
        // The early return must stop only the centre pixel. A noisy pixel (w = 0.1) next to a
        // zero-variance constant must still be denoised: its denominator uses the sum of both
        // pixels' variances, so the noisy pixel's own w keeps the filter wide.
        let Some(gpu) = compute() else { return };
        let mut noise = Noise(0x7f5a_023c);
        let count = (N as usize) * (N as usize);
        let color: Vec<[f32; 4]> = (0..count)
            .map(|i| {
                let x = i % (N as usize);
                if x < (N / 2) as usize {
                    [0.5, 0.5, 0.5, 0.0]
                } else {
                    let v = 0.5 * (1.0 + 0.2 * noise.next());
                    [v, v, v, 0.1]
                }
            })
            .collect();
        let aov: Vec<[f32; 4]> = (0..count).flat_map(|_| [[0.5, 0.5, 0.5, 1.0], [0.0, 0.0, 1.0, 1.0]]).collect();
        let raw = rmse(&color.iter().map(|p| [p[0], p[1], p[2], 1.0]).collect::<Vec<[f32; 4]>>(), 0.5);
        let out = denoise(&gpu, &color, &aov, (N, N)).unwrap();
        // Left half (zero variance) is untouched.
        for (i, p) in out.iter().enumerate() {
            if i % (N as usize) < (N / 2) as usize {
                assert!((p[0] - 0.5).abs() <= 1e-9, "zero-variance half drifted at pixel {i}: {p:?}");
            }
        }
        // Right half (noisy) is still denoised.
        assert!(raw > 0.04, "the noisy half is not noisy: {raw}");
        let clean = rmse(&out, 0.5);
        assert!(clean <= 0.3 * raw, "the noisy half was frozen instead of denoised: {raw} -> {clean}");
    }

    #[test]
    fn zero_variance_at_small_and_edge_sizes_is_byte_identity() {
        // Degenerate sizes that are not multiples of the workgroup, with zero variance: taps
        // outside the image are skipped and the centre copies through, so every pixel is
        // bit-exact.
        let Some(gpu) = compute() else { return };
        for (w, h) in [(1u32, 1u32), (5u32, 9u32), (9u32, 5u32)] {
            let count = (w * h) as usize;
            let color: Vec<[f32; 4]> = (0..count)
                .map(|i| {
                    let v = 0.5 + 0.01 * (i as f32);
                    [v, v - 0.02, v + 0.03, 0.0]
                })
                .collect();
            let aov: Vec<[f32; 4]> = (0..count).flat_map(|_| [[0.5, 0.5, 0.5, 1.0], [0.0, 0.0, 1.0, 1.0]]).collect();
            let out = denoise(&gpu, &color, &aov, (w, h)).unwrap();
            for (i, (in_px, out_px)) in color.iter().zip(out.iter()).enumerate() {
                assert_eq!(in_px[0], out_px[0], "({w}x{h}) pixel {i} r: {in_px:?} -> {out_px:?}");
                assert_eq!(in_px[1], out_px[1], "({w}x{h}) pixel {i} g: {out_px:?}");
                assert_eq!(in_px[2], out_px[2], "({w}x{h}) pixel {i} b: {out_px:?}");
                assert_eq!(out_px[3], 1.0, "({w}x{h}) pixel {i} w must be reset to 1");
            }
        }
    }

    #[test]
    fn buffers_that_do_not_fit_the_size_are_refused() {
        let Some(gpu) = compute() else { return };
        let color = vec![[0.5, 0.5, 0.5, 1.0]; 4];
        let aov = vec![[0.5, 0.5, 0.5, 1.0]; 8];
        assert!(denoise(&gpu, &color, &aov, (2, 2)).is_ok());
        assert!(denoise(&gpu, &color, &aov, (2, 3)).is_err(), "the colours do not match the size");
        assert!(denoise(&gpu, &color, &aov[..6], (2, 2)).is_err(), "the guide needs two entries a pixel");
        assert!(denoise(&gpu, &[], &[], (0, 0)).is_err(), "no pixels");
    }

    #[test]
    fn a_single_pixel_image_is_copied() {
        let Some(gpu) = compute() else { return };
        let pixels = vec![wall([0.3, 0.6, 0.9])];
        let out = run(&gpu, &pixels, (1, 1));
        let p = &out[0];
        assert!((p[0] - 0.3).abs() <= 1e-5 && (p[1] - 0.6).abs() <= 1e-5 && (p[2] - 0.9).abs() <= 1e-5, "the single pixel drifted: {p:?}");
    }

    #[test]
    fn hdr_values_are_preserved() {
        let Some(gpu) = compute() else { return };
        // A sunlit pixel at 100 000 nits and a dark pixel at 1 nit, side by side.
        let pixels = image(|x, _| if x < N / 2 { wall([100_000.0, 100_000.0, 100_000.0]) } else { wall([1.0, 1.0, 1.0]) });
        let out = run(&gpu, &pixels, (N, N));
        let bright = band_mean(&out, 0, N / 2);
        let dark = band_mean(&out, N / 2, N);
        assert!(bright > 99_000.0, "the bright side lost its HDR value: {bright}");
        assert!(dark < 2.0, "the dark side was lifted: {dark}");
    }

    #[test]
    fn an_edge_at_the_image_boundary_is_kept() {
        let Some(gpu) = compute() else { return };
        // The first column is a different albedo; the edge sits at the image boundary.
        let pixels = image(|x, _| {
            let color = if x == 0 { [0.3; 3] } else { [0.6; 3] };
            let mut p = wall(color);
            if x == 0 {
                p.albedo = [0.1; 3];
            } else {
                p.albedo = [0.9; 3];
            }
            p
        });
        let out = run(&gpu, &pixels, (N, N));
        let edge = band_mean(&out, 0, 1);
        let rest = band_mean(&out, 1, N);
        assert!((edge - 0.3).abs() <= 0.05, "the edge column was blurred: {edge}");
        assert!((rest - 0.6).abs() <= 0.05, "the rest was blurred: {rest}");
    }

    #[test]
    fn nan_in_the_guide_does_not_crash() {
        let Some(gpu) = compute() else { return };
        // A NaN normal on one pixel: the weight for that tap becomes NaN, but the centre tap
        // (which has a finite normal) keeps wsum > 0, so the pixel is still averaged.
        let mut pixels = image(|_, _| wall([0.5; 3]));
        pixels[(N / 2) as usize * N as usize + (N / 2) as usize].normal = [f32::NAN, 0.0, 1.0];
        let out = run(&gpu, &pixels, (N, N));
        assert!(out.iter().all(|p| p.iter().all(|v| v.is_finite())), "a NaN normal made the output non-finite");
    }

    /// Roughness of the left and right halves of the guide test frames.
    const ROUGH: f32 = 0.9;
    const GLOSSY: f32 = 0.05;

    /// A frame whose left half has roughness [`ROUGH`] and right half [`GLOSSY`], with the same
    /// albedo and normal everywhere; `color(x, y)` gives the colour. The hit flag is 1 + roughness.
    fn roughness_frame(mut color: impl FnMut(u32, u32) -> f32, variance: f32) -> (Vec<[f32; 4]>, Vec<[f32; 4]>) {
        let mut colors = Vec::new();
        let mut aov = Vec::new();
        for y in 0..N {
            for x in 0..N {
                let c = color(x, y);
                colors.push([c, c, c, variance]);
                let r = if x < N / 2 { ROUGH } else { GLOSSY };
                aov.push([WALL[0], WALL[1], WALL[2], 1.0 + r]);
                aov.push([UP[0], UP[1], UP[2], 1.0]);
            }
        }
        (colors, aov)
    }

    #[test]
    fn guide_off_is_todays_filter() {
        let Some(gpu) = compute() else { return };
        let mut noise = Noise(0x1234_5679);
        let (colors, aov) = roughness_frame(|_, _| 0.5 * (1.0 + 0.2 * noise.next()), 0.01);
        let plain = denoise(&gpu, &colors, &aov, (N, N)).unwrap();
        let off = denoise_guided(&gpu, &colors, &aov, (N, N), false).unwrap();
        assert!(plain.iter().zip(&off).all(|(a, b)| a.map(f32::to_bits) == b.map(f32::to_bits)), "guide off differs from denoise");
        // Roughness in the hit flag is ignored: a frame with plain w = 1 flags filters identically.
        let flat: Vec<[f32; 4]> = aov.iter().enumerate().map(|(k, a)| if k % 2 == 0 { [a[0], a[1], a[2], 1.0] } else { *a }).collect();
        let today = denoise(&gpu, &colors, &flat, (N, N)).unwrap();
        assert!(today.iter().zip(&off).all(|(a, b)| a.map(f32::to_bits) == b.map(f32::to_bits)), "the roughness leaked into the plain filter");
        let on = denoise_guided(&gpu, &colors, &aov, (N, N), true).unwrap();
        assert!(on.iter().zip(&off).any(|(a, b)| a != b), "the guide changes nothing");
    }

    #[test]
    fn roughness_boundary_stops_the_filter() {
        let Some(gpu) = compute() else { return };
        // Same albedo and normal; only the colour step (0.4 | 0.5) and the roughness differ.
        let (colors, aov) = roughness_frame(|x, _| if x < N / 2 { 0.4 } else { 0.5 }, 1.0);
        let off = denoise_guided(&gpu, &colors, &aov, (N, N), false).unwrap();
        assert!(band_mean(&off, N / 2 - 1, N / 2) > 0.4 + 0.01, "without the guide the edge mixes");
        let on = denoise_guided(&gpu, &colors, &aov, (N, N), true).unwrap();
        for y in 0..N {
            for x in 0..N {
                let want = if x < N / 2 { 0.4 } else { 0.5 };
                let p = on[(y * N + x) as usize];
                assert!((p[0] - want).abs() <= 1e-4, "pixel ({x}, {y}) took {} across the boundary", p[0]);
            }
        }
    }

    #[test]
    fn glossy_surfaces_are_filtered_less() {
        let Some(gpu) = compute() else { return };
        let mut noise = Noise(0x7f4a_7c15);
        let noisy: Vec<f32> = (0..N * N).map(|_| 0.5 * (1.0 + 0.2 * noise.next())).collect();
        let (colors, aov) = roughness_frame(|x, y| noisy[(y * N + x) as usize], 5e-4);
        // The noise of each half about its true mean 0.5, away from the boundary.
        let half_rmse = |out: &[[f32; 4]], x0: u32, x1: u32| {
            let mut sum = 0.0f64;
            let mut count = 0u32;
            for y in 0..N {
                for x in x0..x1 {
                    sum += f64::from(out[(y * N + x) as usize][0] - 0.5).powi(2);
                    count += 1;
                }
            }
            (sum / f64::from(count)).sqrt() as f32
        };
        let on = denoise_guided(&gpu, &colors, &aov, (N, N), true).unwrap();
        let (rough, glossy) = (half_rmse(&on, 4, N / 2 - 4), half_rmse(&on, N / 2 + 4, N - 4));
        assert!(glossy > 1.5 * rough, "glossy noise {glossy} should stay above the rough half's {rough}");
    }

    #[test]
    fn uniform_roughness_point_three_equals_guide_off() {
        let Some(gpu) = compute() else { return };
        let mut noise = Noise(0xabcdef12);
        // At roughness 0.3, clamp(0.3/0.3, 0.25, 1) = 1.0 so the colour sigma is unchanged,
        // and with uniform roughness dr = 0 so the roughness weight is 1.0 everywhere.
        // Guide on must equal guide off to within floating point noise.
        let (colors, aov) = roughness_frame(|_, _| 0.5 * (1.0 + 0.2 * noise.next()), 0.01);
        let aov03: Vec<[f32; 4]> = aov.iter().enumerate().map(|(k, a)| if k % 2 == 0 && a[3] > 0.5 { [a[0], a[1], a[2], 1.3] } else { *a }).collect();
        let off = denoise_guided(&gpu, &colors, &aov03, (N, N), false).unwrap();
        let on = denoise_guided(&gpu, &colors, &aov03, (N, N), true).unwrap();
        assert!(
            off.iter().zip(&on).all(|(a, b)| a.iter().zip(b.iter()).all(|(x, y)| (x - y).abs() <= 1e-6)),
            "uniform roughness 0.3 with guide on differs from guide off"
        );
    }

    #[test]
    fn nan_roughness_does_not_crash() {
        let Some(gpu) = compute() else { return };
        // One pixel gets a NaN roughness (hit flag w = NaN). The filter must not crash and
        // must produce finite output; the affected pixels simply are not filtered.
        let mut colors = Vec::new();
        let mut aov = Vec::new();
        for y in 0..N {
            for x in 0..N {
                colors.push([0.5, 0.5, 0.5, 1.0]);
                let w = if x == N / 2 && y == N / 2 { f32::NAN } else { 1.0 + ROUGH };
                aov.push([WALL[0], WALL[1], WALL[2], w]);
                aov.push([UP[0], UP[1], UP[2], 1.0]);
            }
        }
        let out = denoise_guided(&gpu, &colors, &aov, (N, N), true).unwrap();
        assert!(out.iter().all(|p| p.iter().all(|v| v.is_finite())), "NaN roughness made the output non-finite");
    }

    #[test]
    fn huge_roughness_is_clamped_like_point_three() {
        let Some(gpu) = compute() else { return };
        let mut noise = Noise(0x13579bdf);
        // Roughness 1000.0 clamps to 1.0 for the sigma_c scaling, exactly like 0.3.
        // With uniform roughness dr = 0, so the roughness weight is 1.0.
        // The two must filter identically to within floating point noise.
        let (colors, aov) = roughness_frame(|_, _| 0.5 * (1.0 + 0.2 * noise.next()), 0.01);
        let aov03: Vec<[f32; 4]> = aov.iter().enumerate().map(|(k, a)| if k % 2 == 0 && a[3] > 0.5 { [a[0], a[1], a[2], 1.3] } else { *a }).collect();
        let aov1000: Vec<[f32; 4]> =
            aov.iter().enumerate().map(|(k, a)| if k % 2 == 0 && a[3] > 0.5 { [a[0], a[1], a[2], 1001.0] } else { *a }).collect();
        let out03 = denoise_guided(&gpu, &colors, &aov03, (N, N), true).unwrap();
        let out1000 = denoise_guided(&gpu, &colors, &aov1000, (N, N), true).unwrap();
        assert!(
            out03.iter().zip(&out1000).all(|(a, b)| a.iter().zip(b.iter()).all(|(x, y)| (x - y).abs() <= 1e-6)),
            "roughness 1000.0 differs from roughness 0.3"
        );
    }

    #[test]
    fn a_nan_variance_is_treated_as_zero_and_is_identity() {
        let Some(gpu) = compute() else { return };
        let color = vec![[0.3, 0.6, 0.9, f32::NAN], [0.1, 0.2, 0.4, f32::INFINITY], [0.5, 0.5, 0.5, -0.01]];
        let aov: Vec<[f32; 4]> = (0..3).flat_map(|_| [[0.5, 0.5, 0.5, 1.0], [0.0, 0.0, 1.0, 1.0]]).collect();
        let out = denoise(&gpu, &color, &aov, (3, 1)).unwrap();
        // A non-finite or negative w is read as 0 variance, so each hit pixel copies
        // through unchanged and the read-back resets w to 1.
        for (i, (in_px, out_px)) in color.iter().zip(out.iter()).enumerate() {
            assert_eq!(in_px[0], out_px[0], "pixel {i} r not identity: {in_px:?} -> {out_px:?}");
            assert_eq!(in_px[1], out_px[1], "pixel {i} g not identity: {in_px:?} -> {out_px:?}");
            assert_eq!(in_px[2], out_px[2], "pixel {i} b not identity: {in_px:?} -> {out_px:?}");
            assert_eq!(out_px[3], 1.0, "pixel {i} w not reset to 1: {out_px:?}");
        }
    }

    #[test]
    fn zero_width_or_zero_height_is_refused() {
        let Some(gpu) = compute() else { return };
        let color = vec![[0.5, 0.5, 0.5, 1.0], [0.5, 0.5, 0.5, 1.0]];
        let aov = vec![[0.5, 0.5, 0.5, 1.0], [0.5, 0.5, 0.5, 1.0], [0.5, 0.5, 0.5, 1.0], [0.5, 0.5, 0.5, 1.0]];
        assert!(denoise(&gpu, &color, &aov, (0, 2)).is_err(), "(0, 2): empty width is refused");
        assert!(denoise(&gpu, &color, &aov, (2, 0)).is_err(), "(2, 0): empty height is refused");
    }

    #[test]
    fn a_uniform_image_with_variance_stays_uniform() {
        let Some(gpu) = compute() else { return };
        let (w, h) = (7u32, 5u32);
        let count = (w * h) as usize;
        let color = vec![[0.3, 0.5, 0.8, 4.0]; count];
        let aov: Vec<[f32; 4]> = (0..count).flat_map(|_| [[0.5, 0.5, 0.5, 1.0], [0.0, 0.0, 1.0, 1.0]]).collect();
        let out = denoise(&gpu, &color, &aov, (w, h)).unwrap();
        for (i, (in_px, out_px)) in color.iter().zip(out.iter()).enumerate() {
            for c in 0..3 {
                assert!((out_px[c] - in_px[c]).abs() <= 1.0e-4, "pixel {i} channel {c} broke uniformity: {in_px:?} -> {out_px:?}");
            }
            assert_eq!(out_px[3], 1.0, "pixel {i} w not reset to 1");
        }
    }
}
