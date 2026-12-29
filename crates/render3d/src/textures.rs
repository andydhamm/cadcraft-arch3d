//! The material textures of the mesh pipelines: three `texture_2d_array`s and their sampler, bound
//! as group 3.
//!
//! The colour array (sRGB): layer 0 is white (every untextured mesh samples it, so its image is
//! unchanged); layers 1..[`LAYERS`] are [`cadcraft_arch3d::texture::texture`] for [`Finish::ALL`] in
//! order; then one layer per image of the scene in key order ([`SceneLayers`]), at most
//! [`MAX_SCENE_LAYERS`] of them; a texture past those draws as its mean colour ([`mean_linear`]).
//! The normal array (linear, binding 2, [`NormalLayers`]) holds the tangent-space normal maps: layer
//! 0 flat (128, 128, 255), then one per finish, then the scene's `:normal` images. The surface array
//! (linear, binding 3, [`SurfaceLayers`]) packs occlusion, roughness and metalness into red, green
//! and blue: layer 0 white (a factor of one), then one layer per combination the materials use.
//!
//! Every layer of an array has the array's edge: 256 texels, or as many as the scene's largest
//! image of that kind has, up to [`MAX_EDGE`] and [`MAX_ARRAY_BYTES`]. The mips are made on the CPU
//! (colour in linear light); one sampler repeats, blends mips and filters anisotropically where the
//! device can. The arrays are rebuilt only when the scene's images or their edges change
//! ([`crate::pipeline::GpuPipeline::prepare_textures`]).

use crate::texels::{self, ArrayShape, Texel};
use crate::types::{MaterialDef, Scene3d};
use cadcraft_arch3d::texture::{TEXTURE_SIZE, texture};
use cadcraft_doc::arch::{Finish, ImageFile, ImageRgba};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

/// Layers of the phase-13 array: white plus one per finish. A scene's textures follow them.
pub const LAYERS: u32 = 1 + Finish::ALL.len() as u32;
/// Most layers a scene's textures add (256 layers in all, the WebGL2 limit).
pub const MAX_SCENE_LAYERS: u32 = 256 - LAYERS;
/// Most layers the array holds.
pub const MAX_LAYERS: u32 = LAYERS + MAX_SCENE_LAYERS;
/// Largest edge of a layer in the raster view.
pub const MAX_EDGE: u32 = 1024;
/// Most memory the three arrays take together; past it the largest halves its edge.
pub const MAX_ARRAYS_BYTES: u64 = if cfg!(target_arch = "wasm32") { 128 << 20 } else { 512 << 20 };
/// Most memory one array takes with its mips; past it the edge halves.
pub const MAX_ARRAY_BYTES: u64 = if cfg!(target_arch = "wasm32") { 96 << 20 } else { 384 << 20 };
/// Mip levels of a 256 texel layer.
pub const MIP_LEVELS: u32 = TEXTURE_SIZE.ilog2() + 1;
/// Texture format of the array.
pub const TEXTURE_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8UnormSrgb;

/// The finish a material shows: the deck boards' `deck` (Wood), else `wall-<f>`, `roof-<f>` or
/// `floor-<f>` (case-insensitive). A bay window's roof, `window-roof-<f>`, is finished like the
/// house roof.
pub fn finish_of(material: &str) -> Option<Finish> {
    if let Some(f) = cadcraft_arch3d::texture::board_finish(material) {
        return Some(f);
    }
    let m = material.to_ascii_lowercase();
    let name = ["wall-", "roof-", "floor-", "window-roof-"].iter().find_map(|p| m.strip_prefix(p))?;
    Finish::parse(name)
}

/// Array layer of a material: 1 + the finish index for `wall-<f>` / `roof-<f>` / `floor-<f>` /
/// `window-roof-<f>`, else 0
/// (white). A [`crate::types::MaterialDef`]'d mesh takes its texture's layer instead
/// ([`SceneLayers::layer_of`]).
pub fn layer_for(material: &str) -> u32 {
    finish_of(material).and_then(|f| Finish::ALL.iter().position(|a| *a == f)).map_or(0, |i| i as u32 + 1)
}

/// The edge of an array of `layers` whose largest scene image fills `natural` texels: at least the
/// finishes' 256.
fn array_edge(natural: u32, layers: u32) -> u32 {
    texels::fit_edge(natural.max(TEXTURE_SIZE), layers, MAX_EDGE, MAX_ARRAY_BYTES).max(TEXTURE_SIZE)
}

/// The largest natural edge of the images `keys` of `scene`.
fn natural_edge<'a>(scene: &Scene3d, keys: impl Iterator<Item = &'a str>) -> u32 {
    keys.filter_map(|k| scene.image_size(k)).map(texels::natural_edge).max().unwrap_or(1)
}

/// The images of `scene` that are read as numbers and not as colour.
fn data_keys(scene: &Scene3d) -> BTreeSet<&str> {
    let maps = scene.materials.values().flat_map(|d| [&d.roughness_texture, &d.metallic_texture, &d.occlusion_texture]);
    maps.filter_map(Option::as_deref).collect()
}

/// The scene images that have a layer of the colour array: the keys of [`Scene3d::image_keys`] that
/// are not normal, roughness, metalness or occlusion maps, in key order, at most
/// [`MAX_SCENE_LAYERS`]. Key `i` is layer [`LAYERS`] + `i`. Two scenes with equal `SceneLayers` share
/// one array.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SceneLayers {
    keys: Vec<String>,
    edge: u32,
}

impl Default for SceneLayers {
    /// No scene layers, 256 texels.
    fn default() -> Self {
        SceneLayers { keys: Vec::new(), edge: TEXTURE_SIZE }
    }
}

impl SceneLayers {
    /// The layered texture keys of `scene`.
    pub fn of(scene: &Scene3d) -> Self {
        let data = data_keys(scene);
        let colour: BTreeSet<&str> = scene.materials.values().filter_map(|d| d.texture.as_deref()).collect();
        let shown = |k: &&str| colour.contains(k) || !(is_normal_name(k) || data.contains(k));
        let keys: Vec<String> = scene.image_keys().into_iter().filter(shown).take(MAX_SCENE_LAYERS as usize).map(str::to_string).collect();
        // Only what a material shows sets the edge: a panorama backdrop is not a material.
        let natural = natural_edge(scene, keys.iter().map(String::as_str).filter(|k| colour.contains(k)));
        let edge = array_edge(natural, LAYERS + keys.len() as u32);
        SceneLayers { keys, edge }
    }

    /// Texels a side of every layer.
    pub fn edge(&self) -> u32 {
        self.edge
    }

    /// The keys, in layer order.
    pub fn keys(&self) -> &[String] {
        &self.keys
    }

    /// The array layer of texture `key`, when it has one.
    pub fn layer_of(&self, key: &str) -> Option<u32> {
        // The keys come from a BTreeMap, so they are sorted.
        let i = self.keys.binary_search_by(|k| k.as_str().cmp(key)).ok()?;
        u32::try_from(i).ok().map(|i| LAYERS + i)
    }

    /// Layers of the array: the phase-13 ones plus one per key.
    pub fn layer_count(&self) -> u32 {
        LAYERS + self.keys.len().min(MAX_SCENE_LAYERS as usize) as u32
    }
}

/// Texture format of the normal-map array: LINEAR, so a texel's rgb is the vector `n * 0.5 + 0.5`.
pub const NORMAL_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
/// The flat tangent-space normal `(0, 0, 1)` as a texel.
pub const FLAT_NORMAL: [u8; 4] = [128, 128, 255, 255];

/// Whether `finish` has relief: its [`cadcraft_arch3d::texture::normal_map`] is not flat.
pub fn has_relief(finish: Finish) -> bool {
    matches!(finish, Finish::Brick | Finish::Siding | Finish::Shingles | Finish::Wood)
}

/// Whether `key` names a scene normal map (`"<name>:normal"`). A key with no name before `:normal`
/// (":normal") names nothing: it takes no layer and moves no other key's.
fn is_normal_name(key: &str) -> bool {
    key.strip_suffix(":normal").is_some_and(|name| !name.is_empty())
}

/// The finish a built-in normal-map key (`"finish:<name>:normal"`) belongs to.
fn finish_of_normal_key(key: &str) -> Option<Finish> {
    key.strip_suffix(":normal").and_then(|s| s.strip_prefix("finish:")).and_then(Finish::parse)
}

/// The scene's `":normal"` textures that have a layer of the normal array: the valid ones, in key
/// order, at most [`MAX_SCENE_LAYERS`]. Key `i` is layer [`LAYERS`] + `i`; layer 0 is flat and layers
/// 1..[`LAYERS`] are the finishes' own maps. Two scenes with equal `NormalLayers` share one array.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NormalLayers {
    keys: Vec<String>,
    edge: u32,
}

impl Default for NormalLayers {
    /// No scene layers, 256 texels.
    fn default() -> Self {
        NormalLayers { keys: Vec::new(), edge: TEXTURE_SIZE }
    }
}

impl NormalLayers {
    /// The layered normal-map keys of `scene`.
    pub fn of(scene: &Scene3d) -> Self {
        let keys: Vec<String> =
            scene.image_keys().into_iter().filter(|k| is_normal_name(k)).take(MAX_SCENE_LAYERS as usize).map(str::to_string).collect();
        let edge = array_edge(natural_edge(scene, keys.iter().map(String::as_str)), LAYERS + keys.len() as u32);
        NormalLayers { keys, edge }
    }

    /// Texels a side of every layer.
    pub fn edge(&self) -> u32 {
        self.edge
    }

    /// The keys, in layer order.
    pub fn keys(&self) -> &[String] {
        &self.keys
    }

    /// Layers of the array.
    pub fn layer_count(&self) -> u32 {
        LAYERS + self.keys.len().min(MAX_SCENE_LAYERS as usize) as u32
    }

    /// The layer of this array that `material` of `scene` shows, and the map's strength ([`normal_layer_for`]).
    pub fn of_material(&self, scene: &Scene3d, material: &str) -> Option<(u32, f32)> {
        let own = scene.materials.get(material).and_then(|d| Some((d.normal_texture.as_deref()?, d.normal_scale)));
        match own.filter(|(key, _)| finish_of_normal_key(key).is_none()) {
            Some((key, scale)) => {
                let i = self.keys.binary_search_by(|k| k.as_str().cmp(key)).ok()?;
                Some((LAYERS + u32::try_from(i).ok()?, scale))
            }
            None => normal_layer_for(scene, material),
        }
    }
}

/// The layer of the normal array holding map `key` in `scene` (the answer [`NormalLayers::of`]
/// gives, without building the list): a built-in `finish:<f>:normal` is the finish's own layer, a
/// scene `":normal"` texture the layer after its predecessors; `None` when it has none.
pub fn normal_layer_of_key(scene: &Scene3d, key: &str) -> Option<u32> {
    if let Some(f) = finish_of_normal_key(key) {
        return Finish::ALL.iter().position(|a| *a == f).map(|i| i as u32 + 1);
    }
    if !is_normal_name(key) {
        return None;
    }
    scene.image_size(key)?;
    let before = scene.image_keys().into_iter().take_while(|k| *k < key).filter(|k| is_normal_name(k)).count();
    (before < MAX_SCENE_LAYERS as usize).then(|| LAYERS + before as u32)
}

/// The normal-array layer a mesh of `material` shows and the map's strength: a
/// [`crate::types::MaterialDef`]'s `normal_texture` (when the map has a layer), else the finish map
/// of `wall-<f>` / `roof-<f>` / `floor-<f>` / `deck` for the finishes with relief.
pub fn normal_layer_for(scene: &Scene3d, material: &str) -> Option<(u32, f32)> {
    if let Some(def) = scene.materials.get(material) {
        let key = def.normal_texture.as_deref()?;
        return normal_layer_of_key(scene, key).map(|l| (l, def.normal_scale));
    }
    let f = finish_of(material).filter(|f| has_relief(*f))?;
    Finish::ALL.iter().position(|a| *a == f).map(|i| (i as u32 + 1, 1.0))
}

/// The occlusion, roughness and metalness images of one surface layer.
type SurfaceKeys = [Option<String>; 3];

/// The surface maps of `def` that `scene` holds; `None` without any.
fn surface_keys(scene: &Scene3d, def: &MaterialDef) -> Option<SurfaceKeys> {
    let held = |k: &Option<String>| k.clone().filter(|k| scene.image_size(k).is_some());
    let keys = [held(&def.occlusion_texture), held(&def.roughness_texture), held(&def.metallic_texture)];
    keys.iter().any(Option::is_some).then_some(keys)
}

/// The packed occlusion, roughness and metalness layers of a scene, in order; combination `i` is
/// layer `i` + 1, layer 0 is white. At most [`MAX_SCENE_LAYERS`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SurfaceLayers {
    maps: Vec<SurfaceKeys>,
    edge: u32,
}

impl Default for SurfaceLayers {
    /// The white layer alone, one texel: without surface maps the array costs nothing.
    fn default() -> Self {
        SurfaceLayers { maps: Vec::new(), edge: 1 }
    }
}

impl SurfaceLayers {
    /// The combinations the materials of `scene` use.
    pub fn of(scene: &Scene3d) -> Self {
        let all: BTreeSet<SurfaceKeys> = scene.materials.values().filter_map(|d| surface_keys(scene, d)).collect();
        let maps: Vec<SurfaceKeys> = all.into_iter().take(MAX_SCENE_LAYERS as usize).collect();
        let natural = natural_edge(scene, maps.iter().flatten().flatten().map(String::as_str));
        let edge = texels::fit_edge(natural, 1 + maps.len() as u32, MAX_EDGE, MAX_ARRAY_BYTES);
        SurfaceLayers { maps, edge }
    }

    /// The layer of `def`'s maps; 0 (white) without any, or when the array is full.
    pub fn layer_of(&self, scene: &Scene3d, def: &MaterialDef) -> u32 {
        let found = surface_keys(scene, def).and_then(|k| self.maps.iter().position(|m| *m == k));
        found.and_then(|i| u32::try_from(i + 1).ok()).unwrap_or(0)
    }

    /// Layers of the array.
    pub fn layer_count(&self) -> u32 {
        1 + self.maps.len() as u32
    }

    /// The levels of layer `i`.
    fn levels(&self, scene: &Scene3d, i: u32) -> Vec<Vec<u8>> {
        let none = [None, None, None];
        let maps = (i as usize).checked_sub(1).and_then(|i| self.maps.get(i)).unwrap_or(&none);
        let [o, r, m] = maps;
        let base = texels::pack_surface([o, r, m].map(|k| k.as_deref().and_then(|k| scene.image(k))), self.edge);
        texels::mip_chain(base, self.edge, Texel::Data)
    }
}

/// sRGB byte to linear light.
pub(crate) fn srgb_to_linear(v: u8) -> f32 {
    let c = f32::from(v) / 255.0;
    if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
}

/// Mean linear-light colour of `image`'s pixels (as `arch3d::texture::mean_linear` for a finish);
/// `None` when the image is not valid.
pub fn mean_linear(image: &ImageRgba) -> Option<[f32; 3]> {
    if !image.is_valid() {
        return None;
    }
    let mut sum = [0f64; 3];
    let mut n = 0u64;
    for px in image.rgba.as_chunks::<4>().0 {
        for (s, v) in sum.iter_mut().zip(px) {
            *s += f64::from(crate::texels::decode(*v));
        }
        n += 1;
    }
    if n == 0 {
        return None;
    }
    let n = n as f64;
    Some([(sum[0] / n) as f32, (sum[1] / n) as f32, (sum[2] / n) as f32])
}

/// The mean linear colour of the image `key` of `scene`; `None` without a valid one.
pub fn mean_of(scene: &Scene3d, key: &str) -> Option<[f32; 3]> {
    match scene.image_file(key) {
        Some(file) => Some(file.mean.map(srgb_to_linear)),
        None => mean_linear(&*scene.image(key)?),
    }
}

/// The mean of channel `c` of the image `key` of `scene`, 0..=1; `None` without a valid one.
pub fn mean_value(scene: &Scene3d, key: &str, c: usize) -> Option<f32> {
    if let Some(file) = scene.image_file(key) {
        return file.mean.get(c).map(|v| f32::from(*v) / 255.0);
    }
    let image = scene.image(key)?;
    let sum: u64 = image.rgba.iter().skip(c).step_by(4).map(|v| u64::from(*v)).sum();
    Some((sum as f64 / (255.0 * f64::from(image.width) * f64::from(image.height))) as f32)
}

/// `image` as one 256 x 256 layer: bilinear over the stored bytes, texel centres aligned, edges
/// clamped, and averaged down when it is larger; an image already 256 x 256 is copied as it is, and
/// an invalid one is white.
pub fn resample(image: &ImageRgba) -> Vec<u8> {
    crate::texels::resample_to(image, TEXTURE_SIZE, crate::texels::Texel::Data)
}

/// A finish image at `edge` texels.
fn finish_layer(t: cadcraft_arch3d::texture::Texture, edge: u32, texel: Texel) -> Vec<u8> {
    if t.width == edge { t.rgba } else { texels::resample_to(&ImageRgba::new(t.width, t.height, t.rgba), edge, texel) }
}

/// Every mip level of layer `i` of the colour array: white, a finish or an image of `scene` (white
/// when the scene no longer has it).
fn colour_levels(scene: &Scene3d, layers: &SceneLayers, i: u32) -> Vec<Vec<u8>> {
    let edge = layers.edge;
    let i = i as usize;
    let finish = i.checked_sub(1).and_then(|f| Finish::ALL.get(f)).map(|f| finish_layer(texture(*f), edge, Texel::Colour));
    let image = || {
        let key = i.checked_sub(LAYERS as usize).and_then(|k| layers.keys.get(k))?;
        scene.image(key).map(|image| texels::resample_to(&image, edge, Texel::Colour))
    };
    let texel = i.checked_sub(LAYERS as usize).and_then(|k| layers.keys.get(k)).map_or(Texel::Colour, |k| texels::colour_texel(scene, k));
    let base = finish.or_else(image).unwrap_or_else(|| vec![255u8; (edge * edge * 4) as usize]);
    texels::mip_chain(base, edge, texel)
}

/// Every mip level of layer `i` of the normal array: flat, a finish's map (flat for one without
/// relief) or an image of `scene` (flat when the scene no longer has it).
fn normal_levels(scene: &Scene3d, layers: &NormalLayers, i: u32) -> Vec<Vec<u8>> {
    let edge = layers.edge;
    let i = i as usize;
    let finish = i.checked_sub(1).and_then(|f| Finish::ALL.get(f)).filter(|f| has_relief(**f));
    let image = || {
        let key = i.checked_sub(LAYERS as usize).and_then(|k| layers.keys.get(k))?;
        scene.image(key).map(|image| texels::resample_normals(&image, edge))
    };
    let base = finish.map(|f| finish_layer(cadcraft_arch3d::texture::normal_map(*f), edge, Texel::Data)).or_else(image);
    texels::mip_chain(base.unwrap_or_else(|| FLAT_NORMAL.repeat((edge * edge) as usize)), edge, Texel::Data)
}

/// The colour array's texels without scene images, layer by layer, each layer's mips from the
/// largest down.
pub fn array_data() -> Vec<u8> {
    scene_array_data(&Scene3d::default(), &SceneLayers::default())
}

/// [`array_data`] with the layers of `layers` after it.
pub fn scene_array_data(scene: &Scene3d, layers: &SceneLayers) -> Vec<u8> {
    (0..layers.layer_count()).flat_map(|i| colour_levels(scene, layers, i)).flatten().collect()
}

/// The normal array's texels, in the order of [`array_data`].
pub fn normal_array_data(scene: &Scene3d, layers: &NormalLayers) -> Vec<u8> {
    (0..layers.layer_count()).flat_map(|i| normal_levels(scene, layers, i)).flatten().collect()
}

/// Layout of group 3: the colour array (binding 0), the sampler (binding 1), the normal-map array
/// (binding 2) and the surface array (binding 3).
pub fn bind_group_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    let array = wgpu::BindingType::Texture {
        sample_type: wgpu::TextureSampleType::Float { filterable: true },
        view_dimension: wgpu::TextureViewDimension::D2Array,
        multisampled: false,
    };
    let sampler = wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering);
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("render3d material textures layout"),
        entries: &[(0, array), (1, sampler), (2, array), (3, array)].map(|(binding, ty)| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty,
            count: None,
        }),
    })
}

/// What the three arrays hold.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MaterialLayers {
    pub colour: SceneLayers,
    pub normal: NormalLayers,
    pub surface: SurfaceLayers,
    /// Tells the picture files apart that take the same places: two scenes with equal
    /// `MaterialLayers` share the arrays.
    files: Arc<BTreeMap<String, (u64, bool)>>,
}

impl MaterialLayers {
    /// The layers of `scene`, within [`MAX_ARRAYS_BYTES`].
    pub fn of(scene: &Scene3d) -> Self {
        let stamp = |(key, file): (&String, &ImageFile)| (key.clone(), (file.stamp(), texels::colour_texel(scene, key) == Texel::Sheer));
        let files = Arc::new(scene.image_files.iter().map(stamp).collect());
        let mut layers = MaterialLayers { colour: SceneLayers::of(scene), normal: NormalLayers::of(scene), surface: SurfaceLayers::of(scene), files };
        while layers.bytes() > MAX_ARRAYS_BYTES && layers.shrink() {}
        layers
    }

    /// Whether a picture has a place in both but is another one there.
    pub fn differ_in(&self, other: &Self) -> bool {
        self.files.iter().any(|(key, file)| other.files.get(key).is_some_and(|f| f != file))
    }

    /// Whether every picture of `material` of `scene` that has a place in `all` has one here.
    pub fn show(&self, all: &Self, scene: &Scene3d, material: &str) -> bool {
        let Some(def) = scene.materials.get(material) else { return true };
        let colour = |l: &Self| def.texture.as_deref().and_then(|k| l.colour.layer_of(k)).is_some();
        let normal = |l: &Self| l.normal.of_material(scene, material).is_some();
        let surface = |l: &Self| l.surface.layer_of(scene, def) > 0;
        (colour(self) || !colour(all)) && (normal(self) || !normal(all)) && (surface(self) || !surface(all))
    }

    /// Bytes the three arrays take with their mips.
    pub fn bytes(&self) -> u64 {
        self.arrays().iter().map(|(edge, layers, _)| texels::array_bytes(*edge, *layers)).sum()
    }

    /// The edge, the layers and the smallest useful edge of each array.
    fn arrays(&self) -> [(u32, u32, u32); 3] {
        let (c, n, s) = (&self.colour, &self.normal, &self.surface);
        [(c.edge, c.layer_count(), 32), (n.edge, n.layer_count(), 32), (s.edge, s.layer_count(), 32)]
    }

    /// Halve the edge of the array that takes the most memory; `false` when none can give way.
    fn shrink(&mut self) -> bool {
        let sizes = self.arrays().map(|(edge, layers, least)| if edge > least { texels::array_bytes(edge, layers) } else { 0 });
        let most = sizes.into_iter().max().filter(|m| *m > 0);
        let edges = [&mut self.colour.edge, &mut self.normal.edge, &mut self.surface.edge];
        let Some((edge, _)) = edges.into_iter().zip(sizes).find(|(_, s)| Some(*s) == most) else { return false };
        *edge /= 2;
        true
    }

    /// What a render says when its pictures were not drawn in full.
    fn note(&self, scene: &Scene3d) -> Option<String> {
        let shown = scene.materials.values().flat_map(|d| [&d.texture, &d.normal_texture, &d.roughness_texture, &d.metallic_texture]);
        let natural = natural_edge(scene, shown.flatten().map(String::as_str)).min(MAX_EDGE);
        let drawn = (self.colour.edge.min(self.normal.edge)).min(if self.surface.maps.is_empty() { u32::MAX } else { self.surface.edge });
        (drawn < natural).then(|| format!("material images are drawn at {drawn} pixels instead of {natural} to fit memory"))
    }
}

/// The uploaded arrays and the group-3 bind group over them and the sampler.
pub struct MaterialTextures {
    /// The colour array: [`LAYERS`] plus one layer per scene texture key.
    pub texture: wgpu::Texture,
    /// The normal-map array: layer 0 flat, the finishes' maps, then the scene's.
    pub normals: wgpu::Texture,
    /// The occlusion, roughness and metalness array: layer 0 white, then the scene's.
    pub surfaces: wgpu::Texture,
    /// Group 3 over the arrays and the sampler.
    pub bind_group: wgpu::BindGroup,
    /// Said when the images are drawn smaller than they are for want of memory.
    pub note: Option<String>,
}

impl MaterialTextures {
    /// Upload the arrays without scene images and build the bind group over `layout`.
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue, layout: &wgpu::BindGroupLayout) -> Self {
        Self::with_layers(device, queue, layout, &Scene3d::default(), &MaterialLayers::default())
    }

    /// [`MaterialTextures::new`] with `layers`' images of `scene`, smaller while the device has no
    /// room for them.
    pub fn with_layers(device: &wgpu::Device, queue: &wgpu::Queue, layout: &wgpu::BindGroupLayout, scene: &Scene3d, layers: &MaterialLayers) -> Self {
        let mut making = Making::new(device, layers.clone());
        while !making.step(device, queue, scene) {}
        making.finish(device, layout, scene)
    }
}

/// The arrays while they are filled, a few layers at a time.
pub(crate) struct Making {
    layers: MaterialLayers,
    arrays: [wgpu::Texture; 3],
    /// The array and the layer that come next.
    next: (usize, u32),
}

impl Making {
    /// Empty arrays for `layers`, smaller while the device has no room for them. A browser cannot wait for the
    /// device's answer; there the budget alone keeps them small.
    pub fn new(device: &wgpu::Device, mut layers: MaterialLayers) -> Self {
        loop {
            let watch = crate::faults::Watch::on(device);
            let MaterialLayers { colour, normal, surface, .. } = &layers;
            let array = |label, format, edge, count| texels::empty_array(device, &ArrayShape::new(label, format, edge, count));
            let arrays = [
                array("render3d material textures", TEXTURE_FORMAT, colour.edge, colour.layer_count()),
                array("render3d normal maps", NORMAL_FORMAT, normal.edge, normal.layer_count()),
                array("render3d surface maps", NORMAL_FORMAT, surface.edge, surface.layer_count()),
            ];
            if watch.end().is_some() && layers.shrink() {
                continue;
            }
            return Making { layers, arrays, next: (0, 0) };
        }
    }

    /// Fill the next few layers from the images of `scene`; whether all are filled.
    pub fn step(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, scene: &Scene3d) -> bool {
        let (array, first) = self.next;
        let Some(texture) = self.arrays.get(array) else { return true };
        let MaterialLayers { colour, normal, surface, .. } = &self.layers;
        let make = |i: u32| match array {
            0 => colour_levels(scene, colour, i),
            1 => normal_levels(scene, normal, i),
            _ => surface.levels(scene, i),
        };
        let (edge, count, _) = self.layers.arrays().get(array).copied().unwrap_or((1, 1, 1));
        let to = (first + texels::at_a_time()).min(count);
        let watch = crate::faults::Watch::on(device);
        texels::fill_array(queue, texture, edge, first..to, &make);
        let mut smaller = self.layers.clone();
        if watch.end().is_some() && smaller.shrink() {
            *self = Making::new(device, smaller);
            return false;
        }
        self.next = if to < count { (array, to) } else { (array + 1, 0) };
        self.next.0 >= self.arrays.len()
    }

    /// The layers asked for, those that are filled and those there will be.
    pub fn progress(&self) -> (u32, u32) {
        let counts = self.layers.arrays().map(|(_, count, _)| count);
        (counts.iter().take(self.next.0).sum::<u32>() + self.next.1, counts.iter().sum())
    }

    /// The filled arrays with their sampler, bound over `layout`.
    pub fn finish(self, device: &wgpu::Device, layout: &wgpu::BindGroupLayout, scene: &Scene3d) -> MaterialTextures {
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("render3d material sampler"),
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::Repeat,
            address_mode_w: wgpu::AddressMode::Repeat,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            // A device without anisotropic filtering takes this as 1.
            anisotropy_clamp: 16,
            ..Default::default()
        });
        let views = self.arrays.each_ref().map(texels::array_view);
        let view = |i: usize| wgpu::BindingResource::TextureView(&views[i]);
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("render3d material textures group 3"),
            layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: view(0) },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&sampler) },
                wgpu::BindGroupEntry { binding: 2, resource: view(1) },
                wgpu::BindGroupEntry { binding: 3, resource: view(2) },
            ],
        });
        let [texture, normals, surfaces] = self.arrays;
        MaterialTextures { texture, normals, surfaces, bind_group, note: self.layers.note(scene) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn window_roof_takes_the_roof_finish() {
        for f in Finish::ALL {
            let name = f.name();
            let (bay, house) = (format!("window-roof-{name}"), format!("roof-{name}"));
            assert_eq!(finish_of(&bay), finish_of(&house), "{name}");
            assert_eq!(layer_for(&bay), layer_for(&house), "{name}");
        }
        for m in ["window-roof", "window-roof-", "window-roof-nonsense"] {
            assert_eq!(finish_of(m), None, "{m}");
        }
    }

    /// The bay roof prefix is read once and case-insensitively; a chain of prefixes, a rest that is
    /// not a finish, an empty one or a huge string names nothing and takes no layer.
    #[test]
    fn window_roof_finish_reads_one_prefix_and_never_recurses() {
        // One prefix is stripped, never a chain of them, and a rest that is itself a host prefix
        // names no finish: the whole name answers as an unknown material.
        for m in [
            "window-window-roof-brick",
            "window-roof-window-roof-brick",
            "window-roof-roof-brick",
            "floor-window-roof-brick",
            "roof-window-roof-brick",
        ] {
            assert_eq!(finish_of(m), None, "{m}");
            assert_eq!(layer_for(m), 0, "{m}");
        }
        // The answer does not depend on the spelling, and a bay roof is the house roof's layer.
        for f in Finish::ALL.iter() {
            let name = f.name();
            let bay = format!("window-roof-{name}");
            assert_eq!(finish_of(&bay.to_ascii_uppercase()), Some(*f), "{name}");
            assert_eq!(layer_for(&bay), layer_for(&format!("roof-{name}")), "{name}");
            assert!((1..=9).contains(&layer_for(&bay)), "{name}: layer {}", layer_for(&bay));
        }
        // Hostile names: nothing panics and none of them takes a layer.
        let long = format!("window-roof-{}", "x".repeat(4096));
        for m in ["", "window-roof", "window-roof-", "window-roof--brick", "window-roof-ünïcode", "window-roof-\u{0}", long.as_str()] {
            assert_eq!(finish_of(m), None, "{m}");
            assert_eq!(layer_for(m), 0, "{m}");
        }
    }

    /// A bay roof takes its finish's normal map exactly as the house roof does: one layer with
    /// strength 1 for the finishes with relief, none for the rest, and nothing at all for a name
    /// that is not a finish.
    #[test]
    fn window_roof_normal_maps_match_the_house_roof() {
        let scene = Scene3d::default();
        for f in Finish::ALL.iter() {
            let name = f.name();
            let (bay, house) = (format!("window-roof-{name}"), format!("wall-{name}"));
            assert_eq!(normal_layer_for(&scene, &bay), normal_layer_for(&scene, &house), "{name}");
            let (layer, strength) = normal_layer_for(&scene, &bay).unwrap_or((0, 0.0));
            assert_eq!(has_relief(*f), layer > 0, "{name}");
            if has_relief(*f) {
                assert_eq!(strength, 1.0, "{name}");
                assert_eq!(layer, Finish::ALL.iter().position(|a| *a == *f).map_or(0, |i| i as u32 + 1), "{name}");
            }
        }
        // A bare bay roof, a degenerate rest and a nonsense finish take no map.
        for m in ["window-roof", "window-roof-", "window-roof-nonsense", "window-roof-ünïcode"] {
            assert_eq!(normal_layer_for(&scene, m), None, "{m}");
        }
        // The bay brick roof is the brick finish's own layer with strength one, the array and the
        // draw agreeing on both.
        assert_eq!(normal_layer_for(&scene, "window-roof-brick"), Some((3, 1.0)));
        assert_eq!(normal_layer_for(&scene, "window-roof-brick"), normal_layer_for(&scene, "roof-brick"));
    }

    #[test]
    fn normal_array_linear_flat_layer_zero() {
        assert_eq!(NORMAL_FORMAT, wgpu::TextureFormat::Rgba8Unorm, "linear, not sRGB");
        let per_layer: usize = (0..MIP_LEVELS).map(|l| (256usize >> l).pow(2) * 4).sum();
        let data = normal_array_data(&Scene3d::default(), &NormalLayers::default());
        assert_eq!(data.len(), per_layer * LAYERS as usize);
        assert!(data.get(..per_layer).is_some_and(|l| l.chunks(4).all(|c| c == FLAT_NORMAL)), "layer 0 is flat at every mip");
        let brick = Finish::ALL.iter().position(|f| *f == Finish::Brick).map_or(0, |i| i + 1);
        let want = cadcraft_arch3d::texture::normal_map(Finish::Brick).rgba;
        assert_eq!(data.get(brick * per_layer..brick * per_layer + want.len()), Some(&want[..]), "the brick layer is arch3d's map");
        if let Some((device, queue)) = crate::gputest::shared_device() {
            let layout = bind_group_layout(&device);
            let t = MaterialTextures::new(&device, &queue, &layout);
            assert_eq!((t.normals.depth_or_array_layers(), t.normals.format(), t.normals.mip_level_count()), (LAYERS, NORMAL_FORMAT, MIP_LEVELS));
        }
    }

    #[test]
    fn the_three_arrays_share_one_budget_and_shrink_to_fit() {
        let picture = cadcraft_doc::arch::ImageFile::of(&ImageRgba::new(1024, 1024, vec![90; 1024 * 1024 * 4])).unwrap();
        let mut scene = Scene3d::default();
        for i in 0..55 {
            let keys = [format!("m{i}"), format!("m{i}:normal"), format!("m{i}:roughness")];
            keys.iter().for_each(|k| drop(scene.image_files.insert(k.clone(), picture.clone())));
            let [texture, normal_texture, roughness_texture] = keys.map(Some);
            scene.materials.insert(format!("m{i}"), MaterialDef { texture, normal_texture, roughness_texture, ..Default::default() });
        }
        let mut layers = MaterialLayers::of(&scene);
        let edges = |l: &MaterialLayers| {
            [(l.colour.edge(), l.colour.layer_count()), (l.normal.edge(), l.normal.layer_count()), (l.surface.edge, l.surface.layer_count())]
        };
        let bytes = |l: &MaterialLayers| edges(l).iter().map(|(e, n)| texels::array_bytes(*e, *n)).sum::<u64>();
        assert!(bytes(&layers) <= 512 << 20, "{} MiB: {:?}", bytes(&layers) >> 20, edges(&layers));
        assert!(layers.note(&scene).is_some_and(|n| n.contains("1024")));
        // A device without room for them gets smaller ones, down to a few texels.
        let mut last = bytes(&layers);
        while layers.shrink() {
            assert!(bytes(&layers) < last);
            last = bytes(&layers);
        }
        assert!(last < 1 << 20);
        // Another picture under the same name is another array.
        let first = MaterialLayers::of(&scene);
        scene.image_files.insert("m0".into(), cadcraft_doc::arch::ImageFile::of(&ImageRgba::new(1024, 1024, vec![200; 1024 * 1024 * 4])).unwrap());
        assert_ne!(MaterialLayers::of(&scene), first);
    }

    #[test]
    fn normal_layers_follow_the_scene_keys() {
        let mut scene = Scene3d::default();
        let mut img = ImageRgba::default();
        img.width = 2;
        img.height = 2;
        img.rgba = FLAT_NORMAL.repeat(4);
        for key in ["z:normal", "a:normal", "plain"] {
            scene.textures.insert(key.to_string(), img.clone());
        }
        let layers = NormalLayers::of(&scene);
        assert_eq!(layers.keys(), ["a:normal", "z:normal"]);
        assert_eq!((normal_layer_of_key(&scene, "a:normal"), normal_layer_of_key(&scene, "z:normal")), (Some(LAYERS), Some(LAYERS + 1)));
        assert_eq!((normal_layer_of_key(&scene, "plain"), normal_layer_of_key(&scene, "finish:brick:normal")), (None, Some(3)));
        assert_eq!(normal_layer_for(&scene, "wall-brick"), Some((3, 1.0)));
        assert_eq!(normal_layer_for(&scene, "wall-paint"), None);
        assert_eq!(normal_layer_for(&scene, "wall"), None);
    }

    #[test]
    fn texture_array_has_five_layers_with_mips() {
        let per_layer: usize = (0..MIP_LEVELS).map(|l| (256usize >> l).pow(2) * 4).sum();
        assert_eq!(LAYERS, 10);
        assert_eq!(MAX_SCENE_LAYERS, 246);
        assert_eq!(MIP_LEVELS, 9);
        let data = array_data();
        assert_eq!(data.len(), per_layer * 10);
        assert!(data.iter().take(per_layer).all(|&b| b == 255), "layer 0 is white at every mip");
        assert_eq!(array_data(), data, "deterministic");
        if let Some((device, queue)) = crate::gputest::shared_device() {
            let layout = bind_group_layout(&device);
            let t = MaterialTextures::new(&device, &queue, &layout);
            assert_eq!(t.texture.depth_or_array_layers(), 10);
            assert_eq!(t.texture.mip_level_count(), 9);
            assert_eq!(t.texture.width(), 256);
            assert_eq!(t.texture.format(), TEXTURE_FORMAT);
        }
    }

    #[test]
    fn layers_fit_webgl2() {
        assert_eq!(LAYERS, 10);
        assert_eq!(MAX_SCENE_LAYERS, 256 - LAYERS);
        assert_eq!(MAX_LAYERS, 256);
        assert!(MAX_SCENE_LAYERS <= 256);
    }

    #[test]
    fn all_nine_finishes_have_distinct_layers() {
        let layers: Vec<u32> = Finish::ALL.iter().map(|f| layer_for(&format!("wall-{}", f.name()))).collect();
        assert_eq!(layers.len(), 9);
        let mut seen = std::collections::BTreeSet::new();
        for l in &layers {
            assert!(seen.insert(*l), "duplicate layer {}", l);
            assert!(*l >= 1 && *l <= 9, "layer {} out of range", l);
        }
        assert_eq!(layers, [1, 2, 3, 4, 5, 6, 7, 8, 9]);
    }

    use crate::camera::{Camera, Orbit};
    use crate::light::Light;
    use crate::offscreen::Offscreen;
    use crate::types::{ArchId, Mesh};

    /// A 2 m square wall face through the origin, facing +y (running along x) or +x (along y), with
    /// face-aligned UVs for `material`'s finish.
    fn wall(material: &str, along_y: bool) -> crate::types::Scene3d {
        let mut m = Mesh::new(material, ArchId(1));
        let q: [[f32; 3]; 4] = if along_y {
            [[0.0, -1.0, -1.0], [0.0, 1.0, -1.0], [0.0, 1.0, 1.0], [0.0, -1.0, 1.0]]
        } else {
            [[1.0, 0.0, -1.0], [-1.0, 0.0, -1.0], [-1.0, 0.0, 1.0], [1.0, 0.0, 1.0]]
        };
        for p in q {
            m.positions.push(p);
            m.normals.push(if along_y { [1.0, 0.0, 0.0] } else { [0.0, 1.0, 0.0] });
            m.uvs.push([0.0, 0.0]);
        }
        m.indices.extend_from_slice(&[0, 1, 2, 0, 2, 3]);
        let tile = finish_of(material).map_or([1.0, 1.0], |f| texture(f).tile);
        let m = cadcraft_arch3d::uv::face_uvs(&m, tile);
        let mut s = crate::types::Scene3d { meshes: vec![m], ..Default::default() };
        s.bounds = crate::types::Bounds3::new([-1.0; 3], [1.0; 3]);
        s
    }

    /// Luminance (0..255) of the central 80 x 80 pixels of a 256 x 256 face-on render, or `None`
    /// without a device.
    fn centre(material: &str, along_y: bool) -> Option<Vec<Vec<f64>>> {
        let (device, queue) = crate::gputest::shared_device()?;
        let mut r = Offscreen::with_device(device, queue, (256, 256));
        let az = if along_y { 90.0 } else { 0.0 };
        r.render(&wall(material, along_y), 1, &Camera::Orbit(Orbit::at_origin(az, 0.0, 6.0, 45.0)), &Light::new([0.0, 0.0, 1.0], 0.9));
        let rgba = r.read_rgba().ok()?;
        let rows = (88..168usize)
            .map(|y| {
                (88..168usize)
                    .map(|x| {
                        let i = (y * 256 + x) * 4;
                        let px = |k: usize| f64::from(rgba.get(i + k).copied().unwrap_or(0));
                        0.2126 * px(0) + 0.7152 * px(1) + 0.0722 * px(2)
                    })
                    .collect()
            })
            .collect();
        Some(rows)
    }

    fn variance(v: &[f64]) -> f64 {
        let n = v.len().max(1) as f64;
        let mean = v.iter().sum::<f64>() / n;
        v.iter().map(|x| (x - mean).powi(2)).sum::<f64>() / n
    }

    #[test]
    fn brick_wall_render_shows_mortar() {
        let (Some(brick), Some(plain)) = (centre("wall-brick", false), centre("wall", false)) else { return };
        let all = |g: &[Vec<f64>]| g.iter().flatten().copied().collect::<Vec<_>>();
        let (vb, vp) = (variance(&all(&brick)), variance(&all(&plain)));
        assert!(vp < 1.0, "an untextured wall is flat: {vp}");
        assert!(vb > 25.0 && vb > 20.0 * (vp + 1.0), "brick {vb} vs plain {vp}: no mortar lines");
    }

    #[test]
    fn siding_on_a_y_running_wall_is_horizontal() {
        let Some(g) = centre("wall-siding", true) else { return };
        let row_means: Vec<f64> = g.iter().map(|r| r.iter().sum::<f64>() / r.len().max(1) as f64).collect();
        let col_means: Vec<f64> = (0..g.first().map_or(0, Vec::len))
            .map(|x| g.iter().map(|r| r.get(x).copied().unwrap_or(0.0)).sum::<f64>() / g.len().max(1) as f64)
            .collect();
        let (vr, vc) = (variance(&row_means), variance(&col_means));
        assert!(vr > 2.0 * vc && vr > 1.0, "rows differ {vr}, columns differ {vc}: not horizontal stripes");
    }

    #[test]
    fn untextured_render_is_unchanged() {
        let (Some(a), Some(b)) = (centre("wall", false), centre("wall", false)) else { return };
        assert_eq!(a, b, "deterministic");
        // The white layer multiplies by exactly one: every pixel of the flat face is the same colour.
        let first = a.first().and_then(|r| r.first()).copied().unwrap_or(0.0);
        assert!(a.iter().flatten().all(|v| *v == first), "a flat face stays one colour");
        assert!(first > 0.0);
        assert_eq!(layer_for("wall"), 0);
    }

    #[test]
    fn layer_for_maps_finished_materials() {
        assert_eq!(layer_for("wall"), 0);
        assert_eq!(layer_for("roof"), 0);
        assert_eq!(layer_for("floor"), 0);
        assert_eq!(layer_for("wall-exterior"), 0);
        assert_eq!(layer_for(""), 0);
        for (i, f) in Finish::ALL.iter().enumerate() {
            for prefix in ["wall", "roof", "floor"] {
                assert_eq!(layer_for(&format!("{prefix}-{}", f.name())), i as u32 + 1);
            }
        }
        assert_eq!(layer_for("WALL-Brick"), 3);
        assert_eq!(layer_for("glass-brick"), 0);
    }

    #[test]
    fn deck_draws_the_wood_layer() {
        assert_eq!(layer_for("deck"), layer_for("floor-wood"));
        assert_ne!(layer_for("deck"), 0);
        assert_eq!(layer_for("Deck"), layer_for("floor-wood"));
        assert_eq!(finish_of("deck"), Some(Finish::Wood));
        for other in ["deck-joist", "deck-post", "deck-beam", "deck-rim", "deck-ledger", "deck-footing"] {
            assert_eq!(layer_for(other), 0, "{other}");
        }
    }

    // ---- Phase 14: the scene's textures (symbol parts, paints, library images). ----

    use crate::pipeline::material_draw;
    use crate::types::MaterialDef;

    /// An sRGB image of `width` x `height` from its RGBA bytes.
    fn image(width: u32, height: u32, rgba: Vec<u8>) -> ImageRgba {
        let mut i = ImageRgba { width, height, ..Default::default() };
        i.rgba = rgba;
        i
    }

    /// A 1 x 1 image of one opaque sRGB colour.
    fn solid(c: [u8; 3]) -> ImageRgba {
        image(1, 1, vec![c[0], c[1], c[2], 255])
    }

    /// Four texels in a row: two red, then two blue (pure red for u < 0.375, pure blue past 0.625
    /// once resampled).
    fn red_blue() -> ImageRgba {
        image(4, 1, [[255, 0, 0, 255], [255, 0, 0, 255], [0, 0, 255, 255], [0, 0, 255, 255]].concat())
    }

    /// The 2 m square of [`wall`] (along x, facing +y) as mesh `material` of object `object`: u runs
    /// 0 -> `span` along +x, v 0 -> `span` down the face.
    fn quad(material: &str, object: u32, span: f32) -> Mesh {
        let mut m = Mesh::new(material, ArchId(object));
        for p in [[1.0f32, 0.0, -1.0], [-1.0, 0.0, -1.0], [-1.0, 0.0, 1.0], [1.0, 0.0, 1.0]] {
            m.positions.push(p);
            m.normals.push([0.0, 1.0, 0.0]);
            m.uvs.push([(p[0] + 1.0) / 2.0 * span, (1.0 - p[2]) / 2.0 * span]);
        }
        m.indices.extend_from_slice(&[0, 1, 2, 0, 2, 3]);
        m
    }

    fn quad_scene(meshes: Vec<Mesh>) -> Scene3d {
        let mut s = Scene3d { meshes, ..Default::default() };
        s.bounds = crate::types::Bounds3::new([-1.0; 3], [1.0; 3]);
        s
    }

    fn renderer() -> Option<Offscreen> {
        let (device, queue) = crate::gputest::shared_device()?;
        Some(Offscreen::with_device(device, queue, (256, 256)))
    }

    /// A 256 x 256 face-on render of `scene` (the camera and light of [`centre`]: the sun straight
    /// up, so a vertical face is lit by the 0.9 ambient alone and a pixel is 0.9 x albedo x texel in
    /// linear light). The quad covers about x, y = 77..179.
    fn shot(r: &mut Offscreen, scene: &Scene3d, key: u64) -> Option<Vec<u8>> {
        r.render(scene, key, &Camera::Orbit(Orbit::at_origin(0.0, 0.0, 6.0, 45.0)), &Light::new([0.0, 0.0, 1.0], 0.9));
        r.read_rgba().ok()
    }

    /// Mean sRGB colour (0..255) of the 5 x 5 pixels around (x, y) of a 256-wide render.
    fn spot(rgba: &[u8], x: usize, y: usize) -> [f64; 3] {
        let mut sum = [0.0; 3];
        for yy in y - 2..=y + 2 {
            for xx in x - 2..=x + 2 {
                for (c, s) in sum.iter_mut().enumerate() {
                    *s += f64::from(rgba.get((yy * 256 + xx) * 4 + c).copied().unwrap_or(0));
                }
            }
        }
        sum.map(|v| v / 25.0)
    }

    /// Linear light to an sRGB byte value (unrounded).
    fn to_srgb(v: f32) -> f64 {
        let v = f64::from(v).clamp(0.0, 1.0);
        255.0 * if v <= 0.003_130_8 { v * 12.92 } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 }
    }

    fn is_red(c: [f64; 3]) -> bool {
        c[0] > 200.0 && c[1] < 20.0 && c[2] < 20.0
    }

    fn is_blue(c: [f64; 3]) -> bool {
        c[2] > 200.0 && c[0] < 20.0 && c[1] < 20.0
    }

    /// One end of the quad red and the other blue (the `red_blue` texture across it once).
    fn red_and_blue(px: &[u8]) -> bool {
        let (a, b) = (spot(px, 100, 128), spot(px, 156, 128));
        (is_red(a) && is_blue(b)) || (is_red(b) && is_blue(a))
    }

    #[test]
    fn symbol_textures_get_array_layers() {
        // One layer per valid texture key, in key order, after the five phase-13 layers.
        let mut scene = Scene3d::default();
        scene.textures.insert("sym:b:t0".into(), solid([0, 255, 0]));
        scene.textures.insert("item:material-oak".into(), solid([120, 80, 40]));
        scene.textures.insert("sym:a:t0".into(), red_blue());
        scene.textures.insert("sym:bad:t0".into(), image(2, 2, vec![0; 3]));
        let layers = SceneLayers::of(&scene);
        assert_eq!(layers.keys(), ["item:material-oak", "sym:a:t0", "sym:b:t0"]);
        assert_eq!(layers.layer_of("item:material-oak"), Some(10));
        assert_eq!(layers.layer_of("sym:a:t0"), Some(11));
        assert_eq!(layers.layer_of("sym:b:t0"), Some(12));
        assert_eq!(layers.layer_of("sym:bad:t0"), None, "an invalid image gets no layer");
        assert_eq!(layers.layer_of("sym:c:t0"), None);
        assert_eq!(layers.layer_count(), 13);
        // The data: the phase-13 layers as they were, then each image resampled to 256 x 256, with mips.
        let per_layer: usize = (0..MIP_LEVELS).map(|l| (256usize >> l).pow(2) * 4).sum();
        let data = scene_array_data(&scene, &layers);
        assert_eq!(data.len(), per_layer * 13);
        assert!(data[..per_layer * 10] == array_data()[..], "the phase-13 layers are unchanged");
        let oak = &data[per_layer * 10..per_layer * 10 + 256 * 256 * 4];
        assert!(oak.as_chunks::<4>().0.iter().all(|p| *p == [120, 80, 40, 255]), "a 1 x 1 image fills its layer");
        let rb = resample(&red_blue());
        assert!(data[per_layer * 11..per_layer * 11 + 256 * 256 * 4] == rb[..]);
        // Bilinear between texel centres: red up to u = 0.375, blue from 0.625, a blend between.
        let texel = |x: usize| [rb[x * 4], rb[x * 4 + 1], rb[x * 4 + 2], rb[x * 4 + 3]];
        assert_eq!((texel(0), texel(95), texel(160), texel(255)), ([255, 0, 0, 255], [255, 0, 0, 255], [0, 0, 255, 255], [0, 0, 255, 255]));
        assert_eq!((texel(127), texel(128)), ([129, 0, 126, 255], [126, 0, 129, 255]));
        assert_eq!(resample(&image(256, 256, vec![7; 256 * 256 * 4])), vec![7; 256 * 256 * 4], "256 x 256 is copied");
        assert_eq!(scene_array_data(&scene, &layers), data, "deterministic");

        // At most MAX_SCENE_LAYERS keys get a layer; a mesh whose texture has none draws its mean colour.
        let mut many = Scene3d::default();
        for i in 0..260 {
            many.textures.insert(format!("sym:{i:03}:t0"), solid([200, 100, 50]));
        }
        let layers = SceneLayers::of(&many);
        assert_eq!((layers.keys().len(), layers.layer_count()), (246, 256));
        assert_eq!((layers.layer_of("sym:245:t0"), layers.layer_of("sym:246:t0")), (Some(255), None));
        many.materials
            .insert("sym:k:0".into(), MaterialDef { base_color: [0.5, 1.0, 1.0, 1.0], texture: Some("sym:255:t0".into()), ..Default::default() });
        many.materials.insert("sym:k:1".into(), MaterialDef { texture: Some("sym:003:t0".into()), ..Default::default() });
        let mean = mean_linear(&solid([200, 100, 50])).unwrap_or([0.0; 3]);
        assert_eq!(mean, [srgb_to_linear(200), srgb_to_linear(100), srgb_to_linear(50)]);
        let past = material_draw(&many, &layers, "sym:k:0");
        assert_eq!((past.layer, past.albedo), (0, [0.5 * mean[0], mean[1], mean[2]]));
        let within = material_draw(&many, &layers, "sym:k:1");
        assert_eq!((within.layer, within.albedo, within.tile), (13, [1.0; 3], [1.0, 1.0]));

        // A textured quad furnishing draws its texture: one end red, the other blue.
        let Some(mut r) = renderer() else { return };
        let mut s = quad_scene(vec![quad("sym:a:0", 1, 1.0)]);
        s.textures.insert("sym:a:t0".into(), red_blue());
        s.materials.insert("sym:a:0".into(), MaterialDef { texture: Some("sym:a:t0".into()), ..Default::default() });
        let Some(px) = shot(&mut r, &s, 1) else { return };
        assert_eq!(r.gpu.texture_layers().keys(), ["sym:a:t0"]);
        assert!(red_and_blue(&px), "{:?} {:?}", spot(&px, 100, 128), spot(&px, 156, 128));
        // Pure red is 0.9 x 1 in linear light.
        let red = if is_red(spot(&px, 100, 128)) { spot(&px, 100, 128) } else { spot(&px, 156, 128) };
        assert!((red[0] - to_srgb(0.9)).abs() <= 2.0, "{red:?}");
    }

    #[test]
    fn tint_multiplies_the_texture() {
        // A painted quad with a texture and a tint: arch3d's paint materials carry the tint in the
        // base colour (white x tint here), and the renderer multiplies the texture by it, once.
        let tint = [200u8, 120, 60];
        let t = tint.map(srgb_to_linear);
        let grey = srgb_to_linear(180);
        let painted = |def: MaterialDef| {
            let mut s = quad_scene(vec![quad("paint:wall/w1/left", 1, 1.0)]);
            s.textures.insert("item:material-plaster".into(), solid([180; 3]));
            s.materials.insert("paint:wall/w1/left".into(), def);
            s
        };
        let texture = Some("item:material-plaster".to_string());
        let tinted = painted(MaterialDef { base_color: [t[0], t[1], t[2], 1.0], texture: texture.clone(), tint: Some(tint), ..Default::default() });
        let d = material_draw(&tinted, &SceneLayers::of(&tinted), "paint:wall/w1/left");
        assert_eq!((d.albedo, d.layer), (t, 10), "the base colour as given, the texture's layer");
        let untinted = painted(MaterialDef { texture, ..Default::default() });
        let flat = painted(MaterialDef { base_color: [t[0] * grey, t[1] * grey, t[2] * grey, 1.0], ..Default::default() });
        let Some(mut r) = renderer() else { return };
        let (Some(a), Some(u), Some(f)) = (shot(&mut r, &tinted, 1), shot(&mut r, &untinted, 2), shot(&mut r, &flat, 3)) else { return };
        let (a, u, f) = (spot(&a, 128, 128), spot(&u, 128, 128), spot(&f, 128, 128));
        for c in 0..3 {
            let want = to_srgb(0.9 * t[c] * grey);
            assert!((a[c] - want).abs() <= 2.0, "channel {c}: {a:?}, want {want}");
            assert!((a[c] - f[c]).abs() <= 2.0, "channel {c}: textured {a:?}, untextured {f:?}");
            assert!((u[c] - to_srgb(0.9 * grey)).abs() <= 2.0, "channel {c}: untinted {u:?}");
        }
        assert!(a[0] > a[1] + 30.0 && a[1] > a[2] + 20.0, "tinted {a:?}");
    }

    #[test]
    fn tile_divides_face_aligned_uvs() {
        // UVs in metres (0..2 across the 2 m quad) with tile [2, 2] draw as UVs 0..1 with tile [1, 1].
        let scene = |span: f32, tile: [f32; 2]| {
            let mut s = quad_scene(vec![quad("paint:wall/w1/left", 1, span)]);
            s.textures.insert("item:material-stripe".into(), red_blue());
            s.materials.insert("paint:wall/w1/left".into(), MaterialDef { texture: Some("item:material-stripe".into()), tile, ..Default::default() });
            s
        };
        let metres = scene(2.0, [2.0, 2.0]);
        assert_eq!(material_draw(&metres, &SceneLayers::of(&metres), "paint:wall/w1/left").tile, [2.0, 2.0]);
        let Some(mut r) = renderer() else { return };
        let (Some(a), Some(b), Some(c)) =
            (shot(&mut r, &metres, 1), shot(&mut r, &scene(1.0, [1.0, 1.0]), 2), shot(&mut r, &scene(2.0, [1.0, 1.0]), 3))
        else {
            return;
        };
        assert!(red_and_blue(&a) && red_and_blue(&b));
        for x in [100, 156] {
            let (pa, pb) = (spot(&a, x, 128), spot(&b, x, 128));
            assert!((0..3).all(|k| (pa[k] - pb[k]).abs() <= 2.0), "x {x}: {pa:?} vs {pb:?}");
        }
        // Without the tile the metre UVs repeat the texture twice across the face.
        let pc = spot(&c, 100, 128);
        assert!(pc[0] > 30.0 && pc[2] > 30.0, "two repeats put the blend where one repeat is red or blue: {pc:?}");
    }

    #[test]
    fn texture_array_rebuilds_only_on_new_keys() {
        let Some(mut r) = renderer() else { return };
        let mut s = quad_scene(vec![quad("sym:a:0", 1, 1.0)]);
        let _ = shot(&mut r, &s, 1);
        assert_eq!((r.gpu.texture_builds(), r.gpu.texture_layers().layer_count()), (0, LAYERS), "no textures: the phase-13 array stays");
        s.textures.insert("sym:a:t0".into(), red_blue());
        s.materials.insert("sym:a:0".into(), MaterialDef { texture: Some("sym:a:t0".into()), ..Default::default() });
        let _ = shot(&mut r, &s, 2);
        assert_eq!((r.gpu.texture_builds(), r.gpu.texture_layers().layer_count()), (1, LAYERS + 1));
        // Frames, and edits that keep the keys (a new scene key, a moved mesh), keep the array.
        for _ in 0..3 {
            let _ = shot(&mut r, &s, 2);
        }
        let _ = shot(&mut r, &s, 3);
        if let Some(p) = s.meshes.first_mut().and_then(|m| m.positions.first_mut()) {
            p[2] = -0.95;
        }
        let px = shot(&mut r, &s, 4);
        assert_eq!(r.gpu.texture_builds(), 1, "same keys, same array");
        assert!(px.is_some_and(|p| red_and_blue(&p)));
        // A key that sorts first moves the symbol's texture to the next layer; draws and array agree.
        s.textures.insert("item:material-oak".into(), solid([120, 80, 40]));
        let px = shot(&mut r, &s, 5);
        assert_eq!((r.gpu.texture_builds(), r.gpu.texture_layers().layer_of("sym:a:t0")), (2, Some(LAYERS + 1)));
        assert!(px.is_some_and(|p| red_and_blue(&p)), "the furnishing still samples its own texture");
        // Dropping the textures goes back to the phase-13 array.
        s.textures.clear();
        s.materials.clear();
        let _ = shot(&mut r, &s, 6);
        assert_eq!((r.gpu.texture_builds(), r.gpu.texture_layers().layer_count()), (3, LAYERS));
    }

    #[test]
    fn untouched_scenes_are_unchanged() {
        // A phase-13 scene: a brick wall, a plain wall behind glass, a wood floor.
        let mut scene = wall("wall-brick", false);
        let mut back = quad("wall", 2, 1.0);
        let mut glass = quad("glass", 3, 1.0);
        for (m, y) in [(&mut back, -0.5f32), (&mut glass, 0.5)] {
            for p in m.positions.iter_mut() {
                p[0] *= 0.5;
                p[1] = y;
            }
        }
        let floor = cadcraft_arch3d::uv::face_uvs(
            &Mesh {
                positions: vec![[-1.0, -1.0, -1.0], [1.0, -1.0, -1.0], [1.0, 1.0, -1.0], [-1.0, 1.0, -1.0]].into(),
                indices: vec![0, 1, 2, 0, 2, 3].into(),
                ..Mesh::new("floor-wood", ArchId(4))
            },
            texture(Finish::Wood).tile,
        );
        scene.meshes.extend([back, glass, floor]);
        // Every draw is its phase-13 material: material_pbr, the finish's layer, tile [1, 1].
        let layers = SceneLayers::of(&scene);
        assert_eq!(layers.layer_count(), LAYERS);
        assert!(scene_array_data(&scene, &layers) == array_data());
        for m in &scene.meshes {
            let (albedo, metallic, roughness, alpha) = crate::pipeline::material_pbr(&m.material);
            let glass = m.material == "glass";
            let sheet = glass;
            let want =
                crate::pipeline::Draw { albedo, metallic, roughness, alpha, layer: layer_for(&m.material), glass, sheet, ..Default::default() };
            assert_eq!(material_draw(&scene, &layers, &m.material), want, "{}", m.material);
        }
        let p = crate::pipeline::PbrUniform::new(&Light::DEFAULT, 1.0, &crate::pipeline::Draw::default(), 0, [0.0; 3]);
        assert_eq!(&p._p2[2..], &[1.0, 1.0], "tile [1, 1] multiplies the UVs by exactly one");
        // The same scene with materials and textures that no mesh uses (the array grows to seven
        // layers) renders byte-identically, and so does the path tracer's scene.
        let mut extra = scene.clone();
        extra.textures.insert("sym:x:t0".into(), red_blue());
        extra.textures.insert("item:material-oak".into(), solid([120, 80, 40]));
        extra
            .materials
            .insert("sym:x:0".into(), MaterialDef { base_color: [1.0, 0.0, 0.0, 1.0], texture: Some("sym:x:t0".into()), ..Default::default() });
        let gpu = |s: &Scene3d| crate::pathtrace::scene_gpu::build_gpu_scene(s, true, None);
        // (The aux buffer holds RGBA8 texels bitcast to f32, which are NaN: compare it by bits.)
        let (x, y) = (gpu(&scene), gpu(&extra));
        let bits = |s: &crate::pathtrace::scene_gpu::GpuScene| s.ies.iter().map(|f| f.to_bits()).collect::<Vec<u32>>();
        assert!(x.nodes == y.nodes && x.tris == y.tris && x.materials == y.materials && x.lights == y.lights && x.tex == y.tex);
        assert!(bits(&x) == bits(&y));
        let plain = gpu(&scene);
        for (m, g) in scene.meshes.iter().zip(&plain.materials) {
            // `_pad` is the normal-map layer + 1 (brick has one); the rest is the phase-13 material.
            let g = crate::pathtrace::scene_gpu::GpuMaterial { _pad: 0, ..*g };
            assert_eq!(g, crate::pathtrace::scene_gpu::material_for(&m.material), "{}", m.material);
        }
        let Some(mut r) = renderer() else { return };
        let (Some(a), Some(b), Some(c)) = (shot(&mut r, &scene, 1), shot(&mut r, &extra, 2), shot(&mut r, &scene, 3)) else { return };
        assert_eq!(r.gpu.texture_builds(), 2, "grown for the extra textures, then back");
        assert!(a == b, "unused materials and textures change no pixel");
        assert!(a == c);
        assert!(a.as_chunks::<4>().0.iter().any(|p| p[0] != a[0]), "the render shows the scene");
    }

    #[test]
    fn resample_1x1_image_fills_layer() {
        // A 1x1 image resampled to 256x256 fills the whole layer with that pixel.
        let img = solid([100, 150, 200]);
        let out = resample(&img);
        assert_eq!(out.len(), 256 * 256 * 4);
        for chunk in out.as_chunks::<4>().0 {
            assert_eq!(chunk, &[100, 150, 200, 255]);
        }
    }

    #[test]
    fn mean_linear_invalid_image_returns_none() {
        // mean_linear returns None for an invalid image (wrong size or zero dimensions).
        let invalid = ImageRgba { width: 0, height: 0, ..Default::default() };
        assert_eq!(mean_linear(&invalid), None);
        let wrong_size = ImageRgba { width: 2, height: 2, rgba: vec![0; 3], ..Default::default() };
        assert_eq!(mean_linear(&wrong_size), None);
    }

    #[test]
    fn scene_layers_caps_at_max() {
        // A scene with more than MAX_SCENE_LAYERS textures layers only the first MAX_SCENE_LAYERS.
        let mut scene = Scene3d::default();
        for i in 0..300 {
            scene.textures.insert(format!("sym:{i:03}:t0"), solid([200, 100, 50]));
        }
        let layers = SceneLayers::of(&scene);
        assert_eq!(layers.keys().len(), MAX_SCENE_LAYERS as usize);
        assert_eq!(layers.layer_count(), MAX_LAYERS);
        assert_eq!(layers.layer_of("sym:000:t0"), Some(LAYERS));
        assert_eq!(layers.layer_of("sym:245:t0"), Some(MAX_LAYERS - 1));
        assert_eq!(layers.layer_of("sym:246:t0"), None);
    }

    /// [`normal_layer_of_key`] answers only for a key that names a normal map the scene can show:
    /// the built-in finish maps need no image, a scene key needs a `":normal"` suffix and a valid
    /// image, and a degenerate key or a missing one has no layer.
    /// `":normal"` names no map: it gets no layer, [`NormalLayers::of`] leaves it out, and the keys
    /// after it keep the layers the finish block leaves them.
    #[test]
    fn an_empty_normal_name_takes_no_layer() {
        let mut image = ImageRgba::default();
        image.width = 1;
        image.height = 1;
        image.rgba = FLAT_NORMAL.to_vec();
        let mut scene = Scene3d::default();
        for key in [":normal", "normal", "a:normal", "z:normal"] {
            scene.textures.insert(key.to_string(), image.clone());
        }
        // A key without the suffix and a key whose name is empty are not normal maps.
        assert_eq!(normal_layer_of_key(&scene, "normal"), None);
        assert_eq!(normal_layer_of_key(&scene, ":normal"), None);
        // The two real maps take the layers after the finishes', with nothing between them.
        assert_eq!(normal_layer_of_key(&scene, "a:normal"), Some(LAYERS));
        assert_eq!(normal_layer_of_key(&scene, "z:normal"), Some(LAYERS + 1));
        assert_eq!(NormalLayers::of(&scene).keys(), ["a:normal", "z:normal"]);
        assert_eq!(NormalLayers::of(&scene).layer_count(), LAYERS + 2);
        // The array's own data agrees: only the two mapped keys are appended.
        let per_layer: usize = (0..MIP_LEVELS).map(|l| (256usize >> l).pow(2) * 4).sum();
        assert_eq!(normal_array_data(&scene, &NormalLayers::of(&scene)).len(), per_layer * (LAYERS as usize + 2));
    }

    /// An invalid image before a valid normal map does not take a layer, so the valid map keeps the
    /// layer after the finishes.
    #[test]
    fn invalid_images_do_not_move_later_normal_layers() {
        let mut valid = ImageRgba::default();
        valid.width = 1;
        valid.height = 1;
        valid.rgba = FLAT_NORMAL.to_vec();
        let mut invalid = ImageRgba::default();
        invalid.width = 2;
        invalid.height = 2;
        let mut scene = Scene3d::default();
        scene.textures.insert("a:normal".to_string(), invalid);
        scene.textures.insert("b:normal".to_string(), valid.clone());
        scene.textures.insert("c:normal".to_string(), valid);
        assert_eq!(NormalLayers::of(&scene).keys(), ["b:normal", "c:normal"]);
        assert_eq!(normal_layer_of_key(&scene, "b:normal"), Some(LAYERS));
        assert_eq!(normal_layer_of_key(&scene, "c:normal"), Some(LAYERS + 1));
    }

    #[test]
    fn normal_layer_of_key_answers_only_valid_normal_keys() {
        let mut image = ImageRgba::default();
        image.width = 1;
        image.height = 1;
        image.rgba = FLAT_NORMAL.to_vec();
        let mut invalid = ImageRgba { width: 2, height: 2, ..Default::default() };
        invalid.rgba.clear();
        let mut scene = Scene3d::default();
        scene.textures.insert("a:normal".to_string(), image.clone());
        scene.textures.insert("z:normal".to_string(), image.clone());
        scene.textures.insert("bad:normal".to_string(), invalid);
        scene.textures.insert("plain".to_string(), image.clone());
        scene.textures.insert(":normal".to_string(), image);

        // Valid scene keys take the layers after the phase-13 ones, in key order.
        assert_eq!(normal_layer_of_key(&scene, "a:normal"), Some(LAYERS));
        assert_eq!(normal_layer_of_key(&scene, "z:normal"), Some(LAYERS + 1));
        // The two layers are the ones `NormalLayers::of` gives, so the array and the draw agree.
        let layers = NormalLayers::of(&scene);
        assert_eq!(layers.keys(), ["a:normal", "z:normal"]);
        // A key that names nothing, a degenerate key, a missing key and an image that is not valid.
        assert_eq!(normal_layer_of_key(&scene, "plain"), None);
        assert_eq!(normal_layer_of_key(&scene, ":normal"), None);
        assert_eq!(normal_layer_of_key(&scene, "gone:normal"), None);
        assert_eq!(normal_layer_of_key(&scene, "bad:normal"), None);
        // A built-in finish map needs no image in the scene, and its own layer.
        assert_eq!(normal_layer_of_key(&scene, "finish:brick:normal"), Some(3));
        assert_eq!(normal_layer_of_key(&scene, "finish:brick:normal"), normal_layer_for(&scene, "wall-brick").map(|(l, _)| l));
    }

    /// [`resample`] clamps at the edges of an image narrower or shorter than the layer, so no
    /// out-of-range read can happen however small the image is, and a degenerate one is white.
    #[test]
    fn resample_clamps_the_edges_of_a_narrow_image() {
        let narrow = image(3, 1, vec![255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255]);
        let out = resample(&narrow);
        assert_eq!(out.len(), 256 * 256 * 4);
        let px = |i: usize| [out[i * 4], out[i * 4 + 1], out[i * 4 + 2], out[i * 4 + 3]];
        assert_eq!(px(0), [255, 0, 0, 255], "the left edge clamps to the first source texel");
        assert_eq!(px(255), [0, 0, 255, 255], "the right edge clamps to the last one");
        // One texel of height fills every row the same.
        for y in 0..256usize {
            assert_eq!(px(y * 256), px(0), "row {y}");
            assert_eq!(px(y * 256 + 255), px(255), "row {y}");
        }
        // A degenerate image (no pixels) is white, never a panic and never a short layer.
        assert_eq!(resample(&ImageRgba { width: 2, height: 2, ..Default::default() }), vec![255u8; 256 * 256 * 4]);
    }

    /// A scene without layered textures takes no layer of its own: the array is exactly the
    /// phase-13 block, and no key resolves to one.
    #[test]
    fn an_empty_scene_takes_no_texture_layer() {
        let scene = Scene3d::default();
        let layers = SceneLayers::of(&scene);
        assert!(layers.keys().is_empty());
        assert_eq!(layers.layer_count(), LAYERS);
        assert_eq!(layers.layer_of("sym:a:t0"), None);
        assert_eq!(NormalLayers::of(&scene).layer_count(), LAYERS);
        assert_eq!(normal_layer_of_key(&scene, "sym:a:t0"), None);
        assert_eq!(array_data().len(), scene_array_data(&scene, &layers).len(), "the array does not grow");
    }

    /// The mean linear colour of an all-white image is exactly 1, so a material tinted by it is
    /// unchanged ([`srgb_to_linear`] of 255 is 1).
    #[test]
    fn mean_linear_of_a_white_image_is_one() {
        assert_eq!(mean_linear(&solid([255, 255, 255])), Some([1.0, 1.0, 1.0]));
        // Black is 0, and a one-pixel image averages itself.
        assert_eq!(mean_linear(&solid([0, 0, 0])), Some([0.0, 0.0, 0.0]));
        let half = srgb_to_linear(128);
        assert_eq!(mean_linear(&solid([128, 128, 128])), Some([half, half, half]));
    }

    /// Every finish layer of the normal array is its own map when it has relief and flat
    /// (128, 128, 255) when it does not, at level 0 of each layer.
    #[test]
    fn every_finish_layer_is_its_own_map_or_flat() {
        let per_layer: usize = (0..MIP_LEVELS).map(|l| (256usize >> l).pow(2) * 4).sum();
        let data = normal_array_data(&Scene3d::default(), &NormalLayers::default());
        assert_eq!(data.len(), per_layer * LAYERS as usize);
        for (i, f) in Finish::ALL.iter().enumerate() {
            let at = (i + 1) * per_layer;
            let want = if has_relief(*f) { cadcraft_arch3d::texture::normal_map(*f).rgba } else { FLAT_NORMAL.repeat(256 * 256) };
            assert_eq!(data.get(at..at + want.len()), Some(&want[..]), "{}", f.name());
        }
    }
}
