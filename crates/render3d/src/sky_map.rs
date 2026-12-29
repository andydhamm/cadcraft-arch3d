//! The sky as it is looked at: the environment's map with the detail of a finer source, filtered.
//!
//! Light is sampled from the small table of `pathtrace/env.rs`, whose texels are flat so that
//! sampling, density and radiance agree. What the camera, a mirror or clear glass shows of the sky
//! comes from here instead, in the raster view and in the path tracer: a texture of
//! `Rgb9e5Ufloat` with mips, in the map's own frame, which the shaders turn by its rotation and
//! horizon.

use crate::environment::Environment;
use cadcraft_doc::arch::{ImageFile, between_texels, detail_ratio};
use std::sync::{Arc, Mutex, PoisonError};

/// The brightest texel a texture holds; the rest is in [`SkyLevels::scale`].
const TOP: f32 = 60_000.0;

/// The texels of a sky's picture.
pub(crate) struct SkyLevels {
    /// Tells the picture apart from another: the map's radiance and its detail, not how it is turned.
    key: u64,
    /// Texels of the first level.
    size: [u32; 2],
    /// Nits a texel of 1 stands for, before the map's intensity.
    scale: f32,
    /// Each half the size of the one before, `Rgb9e5Ufloat`.
    levels: Vec<Vec<u32>>,
}

/// The picture made last: turning a sky or changing its intensity does not make it again.
static LAST: Mutex<Option<Arc<SkyLevels>>> = Mutex::new(None);

fn picture_key(env: &Environment) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    let mut push = |x: u64| h = (h ^ x).wrapping_mul(0x100_0000_01b3);
    push(u64::from(env.width) << 32 | u64::from(env.height));
    push(env.detail.as_ref().map_or(0, ImageFile::stamp));
    env.rgb.iter().flatten().for_each(|v| push(u64::from(v.to_bits())));
    h
}

/// The picture of a valid `env`.
pub(crate) fn levels(env: &Environment) -> Arc<SkyLevels> {
    let key = picture_key(env);
    let last = || LAST.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(l) = last().as_ref().filter(|l| l.key == key) {
        return Arc::clone(l);
    }
    // Not under the lock: a frame does not wait for the picture of another sky, which takes half a second.
    let made = Arc::new(make(env, key));
    // A tiny one is made again sooner than a large one.
    if env.rgb.len() > 4096 {
        *last() = Some(Arc::clone(&made));
    }
    made
}

/// Texels of the picture of `env`: its detail's when that is finer.
fn natural(env: &Environment) -> [u32; 2] {
    env.detail.as_ref().map(|f| f.size).filter(|s| s[0] > env.width && s[1] > env.height).unwrap_or([env.width, env.height])
}

/// Bytes the picture of `env` takes with its mips.
pub(crate) fn bytes(env: &Environment) -> u64 {
    bytes_of(std::iter::successors(Some(natural(env)), |s| (*s != [1, 1]).then(|| half(*s))))
}

fn bytes_of(sizes: impl Iterator<Item = [u32; 2]>) -> u64 {
    sizes.map(|s| u64::from(s[0]) * u64::from(s[1]) * 4).sum()
}

/// `env`'s texels at the size of its detail picture, which multiplies them.
fn detailed(env: &Environment) -> Option<([u32; 2], Vec<[f32; 3]>)> {
    let picture = env.detail.as_ref().filter(|f| f.size == natural(env) && f.size != [env.width, env.height])?.decode()?;
    let ratios: [f32; 256] = std::array::from_fn(|i| detail_ratio(u8::try_from(i).unwrap_or(128)));
    let ratio = |b: u8| ratios.get(usize::from(b)).copied().unwrap_or(1.0);
    let at = |x: usize, y: usize| env.rgb.get(y * env.width as usize + x).copied().unwrap_or_default();
    let columns: Vec<_> = (0..picture.width).map(|x| between_texels((x as f32 + 0.5) / picture.width as f32, env.width, true)).collect();
    let mut out = Vec::with_capacity(picture.rgba.len() / 4);
    for (y, row) in (0u32..).zip(picture.rgba.chunks_exact(picture.width as usize * 4)) {
        let (y0, y1, ty) = between_texels((y as f32 + 0.5) / picture.height as f32, env.height, false);
        for (px, &(x0, x1, tx)) in row.chunks_exact(4).zip(&columns) {
            let smooth = mix(mix(at(x0, y0), at(x1, y0), tx), mix(at(x0, y1), at(x1, y1), tx), ty);
            let by = [px.first(), px.get(1), px.get(2)].map(|b| ratio(b.copied().unwrap_or(128)));
            out.push([smooth[0] * by[0], smooth[1] * by[1], smooth[2] * by[2]]);
        }
    }
    Some(([picture.width, picture.height], out))
}

fn mix(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t]
}

/// The nits a texel of 1 stands for: the brightest value fits, but not at the cost of the middle of
/// the sky, which one absurd pixel would push below what a texel can tell from black.
fn scale_of(texels: &[[f32; 3]]) -> f32 {
    let mut light: Vec<f32> = texels.iter().map(|c| c.iter().copied().fold(0.0, f32::max)).filter(|v| *v > 0.0).collect();
    let top = light.iter().copied().fold(0.0f32, f32::max);
    let at = light.len() / 2;
    if light.is_empty() {
        return 1.0;
    }
    let (_, middle, _) = light.select_nth_unstable_by(at, f32::total_cmp);
    (top / TOP).min(*middle * 4096.0).max(f32::MIN_POSITIVE)
}

fn make(env: &Environment, key: u64) -> SkyLevels {
    let (size, mut texels) = detailed(env).unwrap_or_else(|| ([env.width, env.height], env.rgb.clone()));
    let scale = scale_of(&texels);
    // What is past the brightest a texel holds is that bright, in the mips too.
    texels.iter_mut().flatten().for_each(|v| *v = v.min(TOP * scale));
    let mut levels = Vec::new();
    let mut now = size;
    loop {
        levels.push(texels.iter().map(|c| rgb9e5(c.map(|v| v / scale))).collect());
        if now == [1, 1] {
            return SkyLevels { key, size, scale, levels };
        }
        texels = halved(&texels, now);
        now = half(now);
    }
}

fn half(size: [u32; 2]) -> [u32; 2] {
    size.map(|s| (s / 2).max(1))
}

/// `texels` at half their `size`, each the mean of the four it stands for.
fn halved(texels: &[[f32; 3]], size: [u32; 2]) -> Vec<[f32; 3]> {
    let [w, h] = half(size).map(|s| s as usize);
    let at =
        |x: usize, y: usize| texels.get(y.min(size[1] as usize - 1) * size[0] as usize + x.min(size[0] as usize - 1)).copied().unwrap_or_default();
    let mean = |i: usize| {
        let (x, y) = (i % w * 2, i / w * 2);
        mix(mix(at(x, y), at(x + 1, y), 0.5), mix(at(x, y + 1), at(x + 1, y + 1), 0.5), 0.5)
    };
    (0..w * h).map(mean).collect()
}

/// A colour with a shared exponent, as `Rgb9e5Ufloat` holds it: nine bits of each channel.
fn rgb9e5(c: [f32; 3]) -> u32 {
    let c = c.map(|v| if v > 0.0 { v.min(65_408.0) } else { 0.0 });
    let most = c.iter().copied().fold(0.0f32, f32::max);
    let mut e = (most.max(f32::MIN_POSITIVE).log2().floor() as i32).max(-16) + 16;
    let step = |e: i32| ((e - 24) as f32).exp2();
    if (most / step(e)).round() >= 512.0 {
        e += 1;
    }
    let [r, g, b] = c.map(|v| ((v / step(e)).round() as u32).min(511));
    r | g << 9 | b << 18 | (e as u32) << 27
}

/// A sky's picture on the GPU.
pub(crate) struct SkyTexture {
    pub view: wgpu::TextureView,
    /// Texels of the first level there.
    pub size: [u32; 2],
    pub mips: u32,
    /// Nits a texel of 1 stands for, before the map's intensity.
    pub scale: f32,
    key: u64,
}

impl SkyTexture {
    /// The picture of `env` within `max_bytes`, `less` times halved besides. `None` past its last level.
    pub fn upload(device: &wgpu::Device, queue: &wgpu::Queue, env: &Environment, max_bytes: u64, less: usize) -> Option<Self> {
        Self::of(device, queue, &levels(env), max_bytes, less)
    }

    /// A picture of a valid `env` of at most 512 x 256 texels, from its map alone.
    pub fn small(device: &wgpu::Device, queue: &wgpu::Queue, env: &Environment) -> Option<Self> {
        if !env.is_valid() {
            return None;
        }
        let plain = Environment { detail: None, ..env.clone() };
        Self::of(device, queue, &make(&plain, 0), 700_000, 0)
    }

    /// This texture when it is still the picture of `env`, else a new one.
    pub fn renewed(last: Option<Self>, device: &wgpu::Device, queue: &wgpu::Queue, env: &Environment) -> (Option<Self>, bool) {
        let picture = levels(env);
        match last.filter(|t| t.key == picture.key) {
            Some(t) => (Some(t), false),
            None => (Self::of(device, queue, &picture, u64::MAX, 0), true),
        }
    }

    fn of(device: &wgpu::Device, queue: &wgpu::Queue, picture: &SkyLevels, max_bytes: u64, less: usize) -> Option<Self> {
        let side = device.limits().max_texture_dimension_2d;
        let sizes: Vec<[u32; 2]> = std::iter::successors(Some(picture.size), |s| Some(half(*s))).take(picture.levels.len()).collect();
        let bytes = |from: usize| bytes_of(sizes.iter().skip(from).copied());
        let first = (0..sizes.len()).find(|i| sizes.get(*i).is_some_and(|s| s.iter().all(|s| *s <= side)) && bytes(*i) <= max_bytes)? + less;
        let size = *sizes.get(first)?;
        let mips = (sizes.len() - first) as u32;
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("render3d sky picture"),
            size: extent(size),
            mip_level_count: mips,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgb9e5Ufloat,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        for (level, (texels, size)) in (0u32..).zip(picture.levels.iter().zip(&sizes).skip(first)) {
            queue.write_texture(
                wgpu::TexelCopyTextureInfo { texture: &texture, mip_level: level, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
                bytemuck::cast_slice(texels),
                wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(size[0] * 4), rows_per_image: Some(size[1]) },
                extent(*size),
            );
        }
        Some(SkyTexture { view: texture.create_view(&Default::default()), size, mips, scale: picture.scale, key: picture.key })
    }

    /// What to say when `env` is finer than this texture.
    pub fn note(&self, env: &Environment) -> Option<String> {
        let full = natural(env)[0];
        (self.size[0] < full).then(|| format!("the sky is drawn at {} pixels instead of {full} to fit memory", self.size[0]))
    }
}

fn extent(size: [u32; 2]) -> wgpu::Extent3d {
    wgpu::Extent3d { width: size[0], height: size[1], depth_or_array_layers: 1 }
}

#[cfg(test)]
#[path = "sky_map_tests.rs"]
mod tests;
