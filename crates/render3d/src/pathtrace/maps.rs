//! The path tracer's material images: which images a scene's materials need, how large the two
//! texture arrays that hold them may be, and the arrays themselves.
//!
//! `map_colour` (sRGB) holds base colours with their alpha, `map_data` (linear) holds normal maps
//! and packed occlusion / roughness / metalness layers ([`crate::texels::pack_surface`]). Every
//! layer of an array has the array's edge. [`MapPlan::of`] lists the layers and picks the edges: the
//! largest the images need that fits [`MapBudget`]. [`MapTextures::upload`] halves them again while
//! the device has no room, and at last leaves the arrays out: a render never fails because of its
//! textures, its surfaces then show their mean colour, roughness and metalness.
//!
//! The built-in finish normal maps stay in the aux buffer (`scene_gpu`); every other normal map is
//! a layer here.

use super::device::ComputeGpu;
use super::scene_gpu::GpuFrame;
use crate::environment::Environment;
use crate::sky_map::SkyTexture;
use crate::texels::{self, ArrayShape, Texel};
use crate::types::{MaterialDef, Scene3d};
use cadcraft_doc::arch::{Finish, ImageRgba};
use std::borrow::Cow;
use std::collections::BTreeMap;

/// Largest edge of a layer.
const MAX_EDGE: u32 = 4096;
/// Most memory both arrays may take.
const MAX_BYTES: u64 = 512 << 20;
/// Below this edge a device without room gets no arrays at all.
const MIN_EDGE: u32 = 32;
/// Most arrays layers whatever the device allows.
const MAX_LAYERS: u32 = 256;

/// What the arrays may take.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MapBudget {
    /// Largest edge of a layer (texels).
    pub max_edge: u32,
    /// Most layers of one array.
    pub max_layers: u32,
    /// Most bytes both arrays take with their mips.
    pub max_bytes: u64,
}

impl MapBudget {
    /// The budget on `gpu`.
    pub fn of(gpu: &ComputeGpu) -> Self {
        let limits = gpu.device.limits();
        MapBudget {
            max_edge: MAX_EDGE.min(limits.max_texture_dimension_2d),
            max_layers: MAX_LAYERS.min(limits.max_texture_array_layers),
            max_bytes: MAX_BYTES,
        }
    }

    /// The shares of the material images and of the picture of the sky `env`: what that takes, at most
    /// an eighth.
    pub fn shared(self, env: Option<&Environment>) -> [Self; 2] {
        let part = env.map_or(0, |e| crate::sky_map::bytes(e).min(self.max_bytes / 8));
        [MapBudget { max_bytes: self.max_bytes - part, ..self }, MapBudget { max_bytes: part, ..self }]
    }

    /// The same budget with layers of at most `edge` texels.
    pub fn at_most(self, edge: u32) -> Self {
        MapBudget { max_edge: self.max_edge.min(edge), ..self }
    }
}

/// A layer of the colour array.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Colour {
    Finish(&'static str),
    Image(String),
}

/// A layer of the data array.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Data {
    Normal(String),
    /// Occlusion, roughness and metalness image.
    Surface([Option<String>; 3]),
}

/// Where a material's images are and what they multiply.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MaterialMaps {
    /// Layer + 1 of the base colour, the normal map and the surface maps; 0 without one.
    pub colour: u32,
    pub normal: u32,
    pub surface: u32,
    /// The base colour the texture multiplies.
    pub tint: [f32; 3],
    /// What the roughness and metalness images multiply.
    pub roughness: f32,
    pub metallic: f32,
    /// Strength of the normal map along u and v (the second is negative for a map whose green
    /// points up the image).
    pub normal_scale: [f32; 2],
    /// Metres per repeat of the mesh's UVs.
    pub tile: [f32; 2],
    /// Texels under half alpha are holes.
    pub cutout: bool,
    /// Layer + 1 of the picture of what the surface gives off, and the nits it multiplies.
    pub glow: u32,
    pub glow_nits: [f32; 3],
    /// How much of the surface is seen, times the texel's alpha; `None` when it is not see-through.
    pub opacity: Option<f32>,
}

/// Floats of one material's record in the aux buffer.
pub const RECORD_FLOATS: usize = 16;

impl MaterialMaps {
    /// The record `pt/maps.wgsl` reads.
    pub fn record(&self) -> [f32; RECORD_FLOATS] {
        let [r, g, b] = self.tint;
        let [nu, nv] = self.normal_scale;
        let alpha = if self.opacity.is_some() { 2.0 } else { f32::from(self.cutout) };
        let opacity = self.opacity.unwrap_or(1.0);
        let [glow_r, glow_g, glow_b] = self.glow_nits;
        let (colour, normal, surface, glow) = (self.colour as f32, self.normal as f32, self.surface as f32, self.glow as f32);
        [colour, normal, surface, alpha, r, g, b, self.roughness, self.metallic, nu, nv, opacity, glow, glow_r, glow_g, glow_b]
    }
}

/// The layers a scene's materials need and the edges they get.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MapPlan {
    colour: Vec<Colour>,
    data: Vec<Data>,
    pub colour_edge: u32,
    pub data_edge: u32,
    materials: BTreeMap<String, MaterialMaps>,
    /// The edges the colour and the data images would have filled.
    natural: [u32; 2],
    /// Images left out because the arrays are full.
    pub dropped: usize,
}

/// Layer + 1 of `item` in `list`, added when it is new; 0 (and counted) when the list is full.
fn layer_of<T: PartialEq>(list: &mut Vec<T>, item: T, max: u32, dropped: &mut usize) -> u32 {
    let at = list.iter().position(|i| *i == item).or_else(|| {
        if list.len() >= max as usize {
            *dropped += 1;
            return None;
        }
        list.push(item);
        Some(list.len() - 1)
    });
    at.and_then(|i| u32::try_from(i + 1).ok()).unwrap_or(0)
}

fn finite(v: f32, d: f32) -> f32 {
    if v.is_finite() { v } else { d }
}

impl MapPlan {
    /// The images of the materials `names` of `scene` within `budget`.
    pub fn of<'a>(scene: &Scene3d, names: impl Iterator<Item = &'a str>, budget: MapBudget) -> MapPlan {
        let mut plan = MapPlan::default();
        let (mut colour_natural, mut data_natural) = (1, 1);
        for name in names {
            if plan.materials.contains_key(name) {
                continue;
            }
            let maps = match scene.materials.get(name) {
                Some(def) => plan.definition(scene, def, budget, &mut colour_natural, &mut data_natural),
                None => plan.finish(name, budget, &mut colour_natural),
            };
            if let Some(maps) = maps {
                plan.materials.insert(name.to_string(), maps);
            }
        }
        plan.natural = [colour_natural, data_natural];
        plan.colour_edge = colour_natural.min(budget.max_edge);
        plan.data_edge = data_natural.min(budget.max_edge);
        plan.fit(budget);
        plan
    }

    /// The images of a definition; `None` when it has none.
    fn definition(
        &mut self,
        scene: &Scene3d,
        def: &MaterialDef,
        budget: MapBudget,
        colour_natural: &mut u32,
        data_natural: &mut u32,
    ) -> Option<MaterialMaps> {
        let size = |key: &Option<String>| key.as_deref().and_then(|k| scene.image_size(k)).map(texels::natural_edge);
        let mut maps = MaterialMaps { cutout: def.cutout, ..Default::default() };
        if let (Some(edge), Some(key)) = (size(&def.texture), &def.texture) {
            maps.colour = layer_of(&mut self.colour, Colour::Image(key.clone()), budget.max_layers, &mut self.dropped);
            *colour_natural = edge.max(*colour_natural);
        }
        if let (Some(edge), Some(key)) = (size(&def.normal_texture), &def.normal_texture)
            && !key.starts_with("finish:")
        {
            maps.normal = layer_of(&mut self.data, Data::Normal(key.clone()), budget.max_layers, &mut self.dropped);
            *data_natural = edge.max(*data_natural);
        }
        if let (Some(edge), Some(key), true) = (size(&def.emission_texture), &def.emission_texture, def.emission > 0.0) {
            maps.glow = layer_of(&mut self.colour, Colour::Image(key.clone()), budget.max_layers, &mut self.dropped);
            maps.glow_nits = super::glow::emission_of(def);
            *colour_natural = edge.max(*colour_natural);
        }
        let surface = [&def.occlusion_texture, &def.roughness_texture, &def.metallic_texture].map(|k| (size(k), k.clone()));
        // The path tracer finds occlusion itself, so an occlusion image alone needs no layer.
        if surface.iter().skip(1).any(|(edge, _)| edge.is_some()) {
            for (edge, _) in surface.iter().skip(1) {
                *data_natural = edge.unwrap_or(1).max(*data_natural);
            }
            let [_, rough, metal] = surface.map(|(edge, key)| edge.and(key));
            maps.surface = layer_of(&mut self.data, Data::Surface([None, rough, metal]), budget.max_layers, &mut self.dropped);
        }
        maps.opacity = def.blend.then(|| finite(def.base_color[3], 1.0).clamp(0.0, 1.0));
        if maps.colour == 0 && maps.normal == 0 && maps.surface == 0 && maps.glow == 0 && maps.opacity.is_none() {
            return None;
        }
        let (albedo, metallic, roughness, _) = crate::pipeline::material_def_pbr(def);
        maps.tint = albedo;
        maps.roughness = roughness;
        maps.metallic = metallic;
        let strength = finite(def.normal_scale, 1.0);
        maps.normal_scale = [strength, if def.normal_up { -strength } else { strength }];
        maps.tile = def.tile.map(|t| if t.is_finite() && t > 0.0 { t } else { 1.0 });
        maps.cutout &= maps.colour != 0;
        Some(maps)
    }

    /// The image of a built-in finish's material; `None` when `name` has no finish.
    fn finish(&mut self, name: &str, budget: MapBudget, colour_natural: &mut u32) -> Option<MaterialMaps> {
        let lower = name.to_ascii_lowercase();
        let part = lower.strip_prefix("window-").or_else(|| lower.strip_prefix("door-")).filter(|p| !p.is_empty()).unwrap_or(&lower);
        let finish = crate::textures::finish_of(part)?;
        let (tint, metallic, roughness, _) = crate::pipeline::material_pbr(part);
        let colour = layer_of(&mut self.colour, Colour::Finish(finish.name()), budget.max_layers, &mut self.dropped);
        *colour_natural = cadcraft_arch3d::texture::TEXTURE_SIZE.max(*colour_natural);
        (colour != 0).then_some(MaterialMaps { colour, tint, metallic, roughness, normal_scale: [1.0; 2], tile: [1.0; 2], ..Default::default() })
    }

    /// Halve the larger array until both fit `budget`.
    fn fit(&mut self, budget: MapBudget) {
        self.colour_edge = texels::fit_edge(self.colour_edge, self.colour.len() as u32, budget.max_edge, u64::MAX);
        self.data_edge = texels::fit_edge(self.data_edge, self.data.len() as u32, budget.max_edge, u64::MAX);
        while self.bytes() > budget.max_bytes && self.shrink() {}
    }

    /// Bytes both arrays take.
    pub fn bytes(&self) -> u64 {
        texels::array_bytes(self.colour_edge, self.colour.len() as u32) + texels::array_bytes(self.data_edge, self.data.len() as u32)
    }

    /// Halve the array that takes more memory; `false` when it is as small as it is useful.
    fn shrink(&mut self) -> bool {
        let colour = texels::array_bytes(self.colour_edge, self.colour.len() as u32);
        let data = texels::array_bytes(self.data_edge, self.data.len() as u32);
        let edge = if colour >= data { &mut self.colour_edge } else { &mut self.data_edge };
        if *edge <= MIN_EDGE {
            return false;
        }
        *edge /= 2;
        true
    }

    /// The images of material `name`.
    pub fn material(&self, name: &str) -> Option<&MaterialMaps> {
        self.materials.get(name)
    }

    /// Whether no material has an image.
    pub fn is_empty(&self) -> bool {
        self.materials.is_empty()
    }

    /// Layers of both arrays.
    pub fn layers(&self) -> usize {
        self.colour.len() + self.data.len()
    }

    /// What the render reply says when the images were not drawn in full.
    pub fn note(&self) -> Option<String> {
        if self.dropped > 0 {
            return Some(format!("{} material images past the {} the renderer holds are drawn as their mean", self.dropped, self.layers()));
        }
        // An array without layers has no images to shrink.
        let arrays = [(self.colour.len(), self.colour_edge), (self.data.len(), self.data_edge)];
        let (_, (_, edge), natural) = (arrays.into_iter().zip(self.natural))
            .filter(|((layers, edge), natural)| *layers > 0 && edge < natural)
            .map(|(a, n)| (n / a.1.max(1), a, n))
            .max()?;
        Some(format!("material images are drawn at {edge} pixels instead of {natural} to fit memory"))
    }

    /// The levels of colour layer `i`.
    fn colour_levels(&self, scene: &Scene3d, i: u32) -> Vec<Vec<u8>> {
        let edge = self.colour_edge;
        let base = match self.colour.get(i as usize) {
            Some(Colour::Finish(name)) => Finish::parse(name).map(|f| {
                let t = cadcraft_arch3d::texture::texture(f);
                texels::resample_to(&ImageRgba::new(t.width, t.height, t.rgba), edge, Texel::Colour)
            }),
            Some(Colour::Image(key)) => scene.image(key).map(|i| texels::resample_to(&i, edge, Texel::Colour)),
            None => None,
        };
        let texel = match self.colour.get(i as usize) {
            Some(Colour::Image(key)) => texels::colour_texel(scene, key),
            _ => Texel::Colour,
        };
        texels::mip_chain(base.unwrap_or_else(|| white(edge)), edge, texel)
    }

    /// The levels of data layer `i`.
    fn data_levels(&self, scene: &Scene3d, i: u32) -> Vec<Vec<u8>> {
        let edge = self.data_edge;
        let image = |key: &Option<String>| -> Option<Cow<'_, ImageRgba>> { key.as_deref().and_then(|k| scene.image(k)) };
        let base = match self.data.get(i as usize) {
            Some(Data::Normal(key)) => scene.image(key).map(|i| texels::resample_normals(&i, edge)),
            Some(Data::Surface([occlusion, rough, metal])) => Some(texels::pack_surface([image(occlusion), image(rough), image(metal)], edge)),
            None => None,
        };
        texels::mip_chain(base.unwrap_or_else(|| white(edge)), edge, Texel::Data)
    }
}

fn white(edge: u32) -> Vec<u8> {
    vec![255; edge as usize * edge as usize * 4]
}

/// The two arrays and their sampler, as the kernel binds them.
pub struct MapTextures {
    pub colour: wgpu::TextureView,
    pub data: wgpu::TextureView,
    pub sampler: wgpu::Sampler,
    /// The sky as it is seen (`sky_map`); one texel without one.
    pub sky: wgpu::TextureView,
}

impl MapTextures {
    /// Arrays of one white texel, for a scene without images.
    pub fn none(gpu: &ComputeGpu) -> Self {
        let white = |label, format| texels::upload_array(&gpu.device, &gpu.queue, &ArrayShape::new(label, format, 1, 1), &|_| vec![vec![255u8; 4]]);
        Self::over(gpu, &white("pt map colour", COLOUR), &white("pt map data", DATA))
    }

    fn over(gpu: &ComputeGpu, colour: &wgpu::Texture, data: &wgpu::Texture) -> Self {
        let sampler = gpu.device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("pt map sampler"),
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::Repeat,
            address_mode_w: wgpu::AddressMode::Repeat,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            ..Default::default()
        });
        let sky = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("pt no sky"),
            size: wgpu::Extent3d::default(),
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        MapTextures { colour: texels::array_view(colour), data: texels::array_view(data), sampler, sky: sky.create_view(&Default::default()) }
    }

    /// Bind the picture of the sky `env` for the frame lit by it: within `budget`, halved while the
    /// device has no room. Says when it is smaller than its source; without room for any the kernel
    /// shows the table its light is sampled from.
    pub fn bind_sky(&mut self, gpu: &ComputeGpu, frame: &mut GpuFrame, env: Option<&Environment>, budget: MapBudget) -> Option<String> {
        let env = env.filter(|_| frame.flags & super::scene_gpu::FRAME_ENV != 0)?;
        for less in 0..12 {
            let memory = gpu.device.push_error_scope(wgpu::ErrorFilter::OutOfMemory);
            let valid = gpu.device.push_error_scope(wgpu::ErrorFilter::Validation);
            let made = SkyTexture::upload(&gpu.device, &gpu.queue, env, budget.max_bytes, less);
            let failed = [futures::executor::block_on(valid.pop()), futures::executor::block_on(memory.pop())].into_iter().flatten().next();
            let Some(sky) = made else { break };
            if failed.is_none() {
                frame.env_aux[2] = 1;
                frame.env_params[1..].copy_from_slice(&[env.rotation_deg.to_radians(), env.horizon_deg.to_radians(), sky.scale * env.intensity]);
                let note = sky.note(env);
                self.sky = sky.view;
                return note;
            }
        }
        Some("the device has no memory for the sky's picture: it is drawn as the map that lights the scene".into())
    }

    /// The arrays of `plan`, whose edges shrink while the device has no room for them. `None` when
    /// it has none even for small ones: the scene is then built without a plan.
    pub fn upload(gpu: &ComputeGpu, scene: &Scene3d, plan: &mut MapPlan) -> Option<Self> {
        if plan.is_empty() {
            return Some(Self::none(gpu));
        }
        loop {
            let memory = gpu.device.push_error_scope(wgpu::ErrorFilter::OutOfMemory);
            let valid = gpu.device.push_error_scope(wgpu::ErrorFilter::Validation);
            let (p, d, q) = (&*plan, &gpu.device, &gpu.queue);
            let shape = |label, format, edge, layers: usize| ArrayShape::new(label, format, edge, layers as u32);
            let colour = texels::upload_array(d, q, &shape("pt map colour", COLOUR, p.colour_edge, p.colour.len()), &|i| p.colour_levels(scene, i));
            let data = texels::upload_array(d, q, &shape("pt map data", DATA, p.data_edge, p.data.len()), &|i| p.data_levels(scene, i));
            let made = Self::over(gpu, &colour, &data);
            let failed = [futures::executor::block_on(valid.pop()), futures::executor::block_on(memory.pop())].into_iter().flatten().next();
            match failed {
                None => return Some(made),
                Some(_) if plan.shrink() => {}
                Some(_) => return None,
            }
        }
    }
}

const COLOUR: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8UnormSrgb;
const DATA: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
