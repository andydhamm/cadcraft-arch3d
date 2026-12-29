//! Images as the square layers of a texture array: resampling to a power-of-two edge, mip chains
//! and the upload, shared by the raster view and the path tracer.
//!
//! Colour is averaged in linear light, so a texture seen from far away has its mean colour. The
//! layers are made on several threads and written to the GPU a few at a time, so a large set never
//! sits in memory whole.

use crate::shadow_atlas::ShadowAtlas;
use crate::types::Scene3d;
use cadcraft_doc::arch::ImageRgba;
use std::borrow::Cow;
use std::ops::Range;
use std::sync::OnceLock;

/// What the texels of a layer are.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Texel {
    /// sRGB colour whose alpha is holes: the mips keep their share.
    Colour,
    /// sRGB colour whose alpha is how much is seen: the mips average it.
    Sheer,
    /// Plain numbers: a normal map, roughness, metalness, occlusion.
    Data,
}

/// How the colour image `key` of `scene` is read: as [`Texel::Sheer`] when a partly transparent
/// material shows it and none cuts holes by it.
pub(crate) fn colour_texel(scene: &Scene3d, key: &str) -> Texel {
    let mut by = scene.materials.values().filter(|d| d.texture.as_deref() == Some(key)).peekable();
    let sheer = by.peek().is_some() && scene.image_file(key).is_some_and(|f| f.sheer) && by.all(|d| d.blend);
    if sheer { Texel::Sheer } else { Texel::Colour }
}

/// Linear light of every sRGB byte.
fn decode_table() -> &'static [f32; 256] {
    static TABLE: OnceLock<[f32; 256]> = OnceLock::new();
    TABLE.get_or_init(|| std::array::from_fn(|i| crate::textures::srgb_to_linear(u8::try_from(i).unwrap_or(255))))
}

/// The sRGB byte of `i / 65535` in linear light.
fn encode_table() -> &'static [u8] {
    static TABLE: OnceLock<Vec<u8>> = OnceLock::new();
    TABLE.get_or_init(|| {
        (0..=u16::MAX)
            .map(|i| {
                let v = f64::from(i) / 65535.0;
                let c = if v <= 0.003_130_8 { v * 12.92 } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 };
                (c * 255.0).round().clamp(0.0, 255.0) as u8
            })
            .collect()
    })
}

/// Linear light of an sRGB byte.
pub(crate) fn decode(v: u8) -> f32 {
    decode_table().get(usize::from(v)).copied().unwrap_or(0.0)
}

fn encode(v: f32) -> u8 {
    encode_table().get((v.clamp(0.0, 1.0) * 65535.0).round() as usize).copied().unwrap_or(255)
}

/// The edge that shows `size` pixels in full: the next power of two of its longer side.
pub(crate) fn natural_edge(size: [u32; 2]) -> u32 {
    size[0].max(size[1]).clamp(1, 1 << 14).next_power_of_two()
}

/// Mip levels of a layer of `edge` texels, down to one texel.
pub(crate) fn mip_levels(edge: u32) -> u32 {
    edge.max(1).ilog2() + 1
}

/// Bytes of an array of `layers` RGBA8 layers of `edge` texels with all their mips.
pub(crate) fn array_bytes(edge: u32, layers: u32) -> u64 {
    let layer: u64 = (0..mip_levels(edge)).map(|l| u64::from((edge >> l).max(1)).pow(2) * 4).sum();
    layer * u64::from(layers)
}

/// The largest edge, at most `natural` and `max_edge`, whose array of `layers` fits `max_bytes`; it
/// never goes below 16.
pub(crate) fn fit_edge(natural: u32, layers: u32, max_edge: u32, max_bytes: u64) -> u32 {
    let mut edge = natural.min(max_edge.max(1));
    // A limit need not be a power of two.
    edge = if edge.is_power_of_two() { edge } else { edge.next_power_of_two() / 2 };
    while edge > 16 && array_bytes(edge, layers) > max_bytes {
        edge /= 2;
    }
    edge.max(1)
}

/// The source texels output texel `o` of `side` reads along an axis of `n`, with their weights: an
/// area average when the axis shrinks, else a linear blend with the ends clamped.
fn axis_weights(o: usize, side: usize, n: usize) -> (usize, Vec<f32>) {
    let scale = n as f32 / side as f32;
    if n <= side {
        let s = ((o as f32 + 0.5) * scale - 0.5).clamp(0.0, (n - 1) as f32);
        let lo = s.floor() as usize;
        let f = s - lo as f32;
        return if lo + 1 < n { (lo, vec![1.0 - f, f]) } else { (lo, vec![1.0]) };
    }
    let (from, to) = (o as f32 * scale, (o + 1) as f32 * scale);
    let lo = (from.floor() as usize).min(n - 1);
    let hi = (to.ceil() as usize).clamp(lo + 1, n);
    let weights = (lo..hi).map(|i| ((to.min((i + 1) as f32) - from.max(i as f32)) / scale).max(0.0)).collect();
    (lo, weights)
}

/// `image` as one `edge` x `edge` layer; white when it is not valid. A side shorter than the edge is
/// blended up over the stored bytes, a longer one averaged down (colour in linear light). A colour
/// counts by its alpha, so what lies under transparent pixels never shows at their edge.
pub(crate) fn resample_to(image: &ImageRgba, edge: u32, texel: Texel) -> Vec<u8> {
    let side = edge.max(1) as usize;
    if !image.is_valid() {
        return vec![255u8; side * side * 4];
    }
    let (w, h) = (image.width as usize, image.height as usize);
    if w == side && h == side {
        return image.rgba.clone();
    }
    let light = texel != Texel::Data && (w > side || h > side);
    let read = |v: u8, c: usize| if light && c < 3 { decode(v) * 255.0 } else { f32::from(v) };
    let weighted = texel != Texel::Data && image.rgba.chunks_exact(4).any(|p| p.get(3).is_some_and(|a| *a < 255));
    let columns: Vec<(usize, Vec<f32>)> = (0..side).map(|x| axis_weights(x, side, w)).collect();
    // Every source row at the new width, then the rows of the result from them.
    let mut rows = vec![[0f32; 4]; side * h];
    for (source, out) in image.rgba.chunks_exact(w * 4).zip(rows.chunks_exact_mut(side)) {
        for ((lo, weights), px) in columns.iter().zip(out) {
            for (texel, k) in source.chunks_exact(4).skip(*lo).zip(weights) {
                let alpha = if weighted { texel.get(3).map_or(1.0, |a| f32::from(*a) / 255.0) } else { 1.0 };
                for (c, (sum, v)) in px.iter_mut().zip(texel).enumerate() {
                    *sum += read(*v, c) * k * if c < 3 { alpha } else { 1.0 };
                }
            }
        }
    }
    let mut out = Vec::with_capacity(side * side * 4);
    let mut line = vec![[0f32; 4]; side];
    for y in 0..side {
        let (lo, weights) = axis_weights(y, side, h);
        line.fill([0.0; 4]);
        for (row, k) in rows.chunks_exact(side).skip(lo).zip(&weights) {
            for (sum, px) in line.iter_mut().zip(row) {
                for (s, v) in sum.iter_mut().zip(px) {
                    *s += v * k;
                }
            }
        }
        for px in &line {
            let share = if weighted { (px.get(3).copied().unwrap_or(255.0) / 255.0).max(1e-6) } else { 1.0 };
            for (c, v) in px.iter().enumerate() {
                let v = if c < 3 { v / share } else { *v };
                out.push(if light && c < 3 { encode(v / 255.0) } else { v.round().clamp(0.0, 255.0) as u8 });
            }
        }
    }
    out
}

/// The next mip of a square RGBA8 level: the mean of each 2 x 2 block, colour in linear light and
/// weighted by alpha (a hole's own colour does not bleed into what is around it).
fn halve(src: &[u8], side: usize, texel: Texel) -> Vec<u8> {
    let half = (side / 2).max(1);
    let mut out = Vec::with_capacity(half * half * 4);
    for y in 0..half {
        for x in 0..half {
            let at = |dx: usize, dy: usize| ((2 * y + dy).min(side - 1) * side + (2 * x + dx).min(side - 1)) * 4;
            let block = [at(0, 0), at(1, 0), at(0, 1), at(1, 1)].map(|i| src.get(i..i + 4).unwrap_or(&[0; 4]));
            let sum = |c: usize| block.iter().map(|p| u32::from(p.get(c).copied().unwrap_or(0))).sum::<u32>();
            let alpha = sum(3);
            for c in 0..3 {
                out.push(match texel {
                    Texel::Data => ((sum(c) + 2) / 4) as u8,
                    Texel::Colour | Texel::Sheer => {
                        let light = |p: &&[u8]| {
                            let a = if alpha == 0 { 255 } else { p.get(3).copied().unwrap_or(0) };
                            decode(p.get(c).copied().unwrap_or(0)) * f32::from(a)
                        };
                        encode(block.iter().map(light).sum::<f32>() / if alpha == 0 { 1020.0 } else { alpha as f32 })
                    }
                });
            }
            out.push(((alpha + 2) / 4) as u8);
        }
    }
    out
}

/// The share of texels at or past half alpha.
fn coverage(level: &[u8]) -> f32 {
    let n = level.len() / 4;
    level.chunks_exact(4).filter(|p| p.get(3).is_some_and(|a| *a >= 128)).count() as f32 / n.max(1) as f32
}

/// Scale a level's alpha so that `share` of its texels stay at or past half: a lattice seen from
/// far away then neither closes nor vanishes.
fn keep_coverage(level: &mut [u8], share: f32) {
    let mut alphas: Vec<u8> = level.chunks_exact(4).filter_map(|p| p.get(3).copied()).collect();
    let solid = (share * alphas.len() as f32).round() as usize;
    if solid == 0 || solid >= alphas.len() {
        return;
    }
    alphas.sort_unstable_by(|a, b| b.cmp(a));
    let cut = alphas.get(solid - 1).copied().unwrap_or(128).max(1);
    for p in level.chunks_exact_mut(4) {
        if let Some(a) = p.get_mut(3) {
            *a = (u32::from(*a) * 128).div_ceil(u32::from(cut)).min(255) as u8;
        }
    }
}

/// A normal map as one `edge` x `edge` layer. Its texels are made one long first, as many files are not:
/// what a texel then lacks is what the averaging took, which the shaders read as roughness.
pub(crate) fn resample_normals(image: &ImageRgba, edge: u32) -> Vec<u8> {
    let mut unit = image.clone();
    for px in unit.rgba.chunks_exact_mut(4) {
        let n = [0, 1, 2].map(|c| px.get(c).map_or(0.0, |v| f32::from(*v) / 127.5 - 1.0));
        let len = n.iter().map(|v| v * v).sum::<f32>().sqrt();
        if len > 0.1 {
            for (v, n) in px.iter_mut().zip(n) {
                *v = ((n / len + 1.0) * 127.5).round() as u8;
            }
        }
    }
    resample_to(&unit, edge, Texel::Data)
}

/// Every mip level of a layer from its largest one, `edge` texels wide.
pub(crate) fn mip_chain(base: Vec<u8>, edge: u32, texel: Texel) -> Vec<Vec<u8>> {
    let clear = texel != Texel::Data && base.chunks_exact(4).any(|p| p.last() == Some(&0));
    let share = if texel == Texel::Colour { coverage(&base) } else { 1.0 };
    let mut levels = vec![base];
    let mut side = edge.max(1) as usize;
    while side > 1 {
        let mut next = halve(levels.last().map_or(&[][..], Vec::as_slice), side, texel);
        if share < 1.0 {
            keep_coverage(&mut next, share);
        }
        levels.push(next);
        side /= 2;
    }
    if clear {
        bleed(&mut levels, edge.max(1) as usize);
    }
    levels
}

/// Give the clear texels of every level the colour around them, from the level above: the sampler
/// blends a leaf's edge with its clear neighbours, whose own colour is often black.
fn bleed(levels: &mut [Vec<u8>], edge: usize) {
    for l in (1..levels.len()).rev() {
        let (fine, coarse) = levels.split_at_mut(l);
        let (Some(fine), Some(coarse)) = (fine.last_mut(), coarse.first()) else { return };
        let side = (edge >> (l - 1)).max(1);
        let above = (side / 2).max(1);
        for (i, px) in fine.chunks_exact_mut(4).enumerate().filter(|(_, px)| px.last() == Some(&0)) {
            let from = ((i / side / 2).min(above - 1) * above + (i % side / 2).min(above - 1)) * 4;
            if let (Some(dst), Some(src)) = (px.get_mut(..3), coarse.get(from..from + 3)) {
                dst.copy_from_slice(src);
            }
        }
    }
}

/// One layer that packs up to three grey maps: occlusion in red, roughness in green, metalness in
/// blue, each read from that channel of its own image and white (a factor of one) without one.
pub(crate) fn pack_surface(maps: [Option<Cow<'_, ImageRgba>>; 3], edge: u32) -> Vec<u8> {
    let side = edge.max(1) as usize;
    let mut out = vec![255u8; side * side * 4];
    for (c, image) in maps.iter().enumerate() {
        let Some(image) = image else { continue };
        let layer = resample_to(image, edge, Texel::Data);
        for (dst, src) in out.chunks_exact_mut(4).zip(layer.chunks_exact(4)) {
            if let (Some(d), Some(s)) = (dst.get_mut(c), src.get(c)) {
                *d = *s;
            }
        }
    }
    out
}

/// How many layers are made at a time.
pub(crate) fn at_a_time() -> u32 {
    #[cfg(not(target_arch = "wasm32"))]
    return std::thread::available_parallelism().map_or(1, |n| n.get().min(8)) as u32;
    #[cfg(target_arch = "wasm32")]
    1
}

/// Run `make` for every one of `layers`, on several threads where there are threads, and hand each layer's
/// levels to `take` in order. At most a few layers are held at a time.
pub(crate) fn for_each_layer(layers: Range<u32>, make: &(dyn Fn(u32) -> Vec<Vec<u8>> + Sync), take: &mut dyn FnMut(u32, Vec<Vec<u8>>)) {
    let threads = at_a_time();
    let mut first = layers.start;
    while first < layers.end {
        let batch = first..(first + threads).min(layers.end);
        first = batch.end;
        if threads == 1 {
            batch.for_each(|l| take(l, make(l)));
            continue;
        }
        let made: Vec<(u32, Vec<Vec<u8>>)> = std::thread::scope(|scope| {
            let running: Vec<_> = batch.map(|l| (l, scope.spawn(move || make(l)))).collect();
            // A layer whose thread failed is made again here, where a failure is this caller's.
            running.into_iter().map(|(l, t)| (l, t.join().unwrap_or_else(|_| make(l)))).collect()
        });
        for (l, levels) in made {
            take(l, levels);
        }
    }
}

/// What [`upload_array`] makes.
pub(crate) struct ArrayShape<'a> {
    pub label: &'a str,
    pub format: wgpu::TextureFormat,
    pub edge: u32,
    pub layers: u32,
}

impl<'a> ArrayShape<'a> {
    pub fn new(label: &'a str, format: wgpu::TextureFormat, edge: u32, layers: u32) -> Self {
        ArrayShape { label, format, edge: edge.max(1), layers: layers.max(1) }
    }
}

/// A `texture_2d_array` of `shape`, layer `i` holding the levels `make(i)` gives. It has a layer more
/// where WebGL2 would not read the count as an array ([`crate::shadow_atlas::ShadowAtlas::texture_layers`]).
pub(crate) fn upload_array(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    shape: &ArrayShape<'_>,
    make: &(dyn Fn(u32) -> Vec<Vec<u8>> + Sync),
) -> wgpu::Texture {
    let texture = empty_array(device, shape);
    fill_array(queue, &texture, shape.edge, 0..shape.layers, make);
    texture
}

/// The array of [`upload_array`] before anything is written to it.
pub(crate) fn empty_array(device: &wgpu::Device, shape: &ArrayShape<'_>) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some(shape.label),
        size: wgpu::Extent3d { width: shape.edge, height: shape.edge, depth_or_array_layers: ShadowAtlas::texture_layers(shape.layers) },
        mip_level_count: mip_levels(shape.edge),
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: shape.format,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    })
}

/// Write `layers` of `texture`, whose edge is `edge`: layer `i` gets the levels `make(i)` gives.
pub(crate) fn fill_array(queue: &wgpu::Queue, texture: &wgpu::Texture, edge: u32, layers: Range<u32>, make: &(dyn Fn(u32) -> Vec<Vec<u8>> + Sync)) {
    for_each_layer(layers, make, &mut |layer, levels| {
        for (level, bytes) in levels.iter().enumerate() {
            let side = (edge >> level).max(1);
            queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture,
                    mip_level: level as u32,
                    origin: wgpu::Origin3d { x: 0, y: 0, z: layer },
                    aspect: wgpu::TextureAspect::All,
                },
                bytes,
                wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(side * 4), rows_per_image: Some(side) },
                wgpu::Extent3d { width: side, height: side, depth_or_array_layers: 1 },
            );
        }
        // Send what is staged on its way, so the staging memory of a large set can be used again.
        if edge >= 1024 {
            queue.submit([]);
        }
    });
}

/// The `D2Array` view of `texture`.
pub(crate) fn array_view(texture: &wgpu::Texture) -> wgpu::TextureView {
    texture.create_view(&wgpu::TextureViewDescriptor { dimension: Some(wgpu::TextureViewDimension::D2Array), ..Default::default() })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A `w` x `h` image from a function of the texel.
    fn image(w: u32, h: u32, px: impl Fn(u32, u32) -> [u8; 4]) -> ImageRgba {
        let rgba = (0..h).flat_map(|y| (0..w).map(move |x| (x, y))).flat_map(|(x, y)| px(x, y)).collect();
        ImageRgba::new(w, h, rgba)
    }

    #[test]
    fn a_checker_ends_at_its_mean_in_linear_light() {
        let checker = image(64, 64, |x, y| if (x / 8 + y / 8) % 2 == 0 { [255, 255, 255, 255] } else { [0, 0, 0, 255] });
        let levels = mip_chain(checker.rgba.clone(), 64, Texel::Colour);
        assert_eq!(levels.len(), 7);
        let last = levels.last().and_then(|l| l.first()).copied().unwrap_or(0);
        assert!((decode(last) - 0.5).abs() < 0.01, "{last}");
        // Averaging down in one step keeps the same light.
        let small = resample_to(&checker, 4, Texel::Colour);
        assert!((decode(small[0]) - 0.5).abs() < 0.01, "{}", small[0]);
        // Data is averaged as it is.
        let levels = mip_chain(checker.rgba, 64, Texel::Data);
        assert_eq!(levels.last().and_then(|l| l.first()), Some(&128));
    }

    #[test]
    fn a_hole_does_not_tint_what_is_around_it() {
        let grid = image(4, 4, |x, _| if x % 2 == 0 { [0, 200, 0, 255] } else { [255, 0, 255, 0] });
        let next = halve(&grid.rgba, 4, Texel::Colour);
        assert_eq!(&next[..4], &[0, 200, 0, 128]);
    }

    #[test]
    fn a_lattice_keeps_its_open_share_at_every_level() {
        // Bars over a quarter of a 64 px tile, not aligned to the blocks of the mips.
        let grid = image(64, 64, |x, _| if (x + 3) % 16 < 4 { [90, 60, 30, 255] } else { [0, 0, 0, 0] });
        for level in mip_chain(grid.rgba, 64, Texel::Colour).iter().take(4) {
            let c = coverage(level);
            assert!((0.12..=0.5).contains(&c), "{} texels: {c}", level.len() / 4);
        }
    }

    #[test]
    fn the_edge_follows_the_images_and_the_budget() {
        assert_eq!((natural_edge([1, 1]), natural_edge([1000, 700]), natural_edge([2048, 2048])), (1, 1024, 2048));
        assert_eq!(fit_edge(2048, 4, 4096, u64::MAX), 2048);
        assert_eq!(fit_edge(2048, 4, 1500, u64::MAX), 1024, "a limit between powers rounds down");
        // 100 layers of 2048 are 2.1 GiB, of 1024 are 534 MiB, of 512 are 134 MiB.
        assert_eq!(fit_edge(2048, 100, 4096, 512 << 20), 512);
        assert_eq!(fit_edge(2048, 256, 4096, 1), 16, "it stops at a useful size");
    }

    #[test]
    fn surface_maps_share_one_layer() {
        let grey = |v: u8| Some(Cow::Owned(ImageRgba::new(1, 1, vec![v, v, v, 255])));
        assert_eq!(pack_surface([None, grey(40), None], 2)[..4], [255, 40, 255, 255]);
        assert_eq!(pack_surface([grey(10), grey(40), grey(200)], 1), [10, 40, 200, 255]);
    }

    #[test]
    fn layers_arrive_in_order() {
        let mut seen = Vec::new();
        for_each_layer(0..21, &|l| vec![vec![l as u8]], &mut |l, levels| seen.push((l, levels[0][0])));
        assert_eq!(seen, (0..21).map(|l| (l, l as u8)).collect::<Vec<_>>());
    }

    #[test]
    fn clear_texels_take_the_colour_around_them() {
        let rgba: Vec<u8> = (0..8 * 8u32).flat_map(|i| if i % 8 < 3 { [40, 160, 40, 255] } else { [0; 4] }).collect();
        let levels = mip_chain(rgba, 8, Texel::Colour);
        for (l, level) in levels.iter().enumerate() {
            assert!(level.chunks_exact(4).all(|p| p[1].abs_diff(160) <= 3), "level {l}: {level:?}");
        }
        assert_eq!(levels[0][4 * 5 + 3], 0, "and stay clear");
    }

    #[test]
    fn a_leaf_keeps_its_colour_beside_its_transparent_pixels() {
        // Green pixels among transparent black ones.
        let rgba: Vec<u8> = (0..16 * 16u32).flat_map(|i| if (i / 16 + i) % 2 == 0 { [40, 160, 40, 255] } else { [0; 4] }).collect();
        let leaf = ImageRgba::new(16, 16, rgba);
        for edge in [4u32, 8, 32] {
            for px in resample_to(&leaf, edge, Texel::Colour).chunks_exact(4).filter(|p| p[3] > 0) {
                assert!(px[1].abs_diff(160) <= 2 && px[0].abs_diff(40) <= 2, "{edge}: {px:?}");
            }
        }
    }
}
