//! Fixture shadow maps (phase 10): one `Depth32Float` 2D-array texture, one layer per spot light
//! and six per point light (a cube, faces in `lights::cube_face` order), each layer
//! `size`² texels. Read with a comparison sampler like the sun map (WebGL2-safe).
//!
//! A light's maps are cached under its fixture id with [`light_key`] and the scene's
//! [`occluder_key`]: [`ShadowAtlas::update`] renders a light's maps again only when one of the
//! two changed (or the light was not shadowed before). Fixture housings and ceilings never cast
//! fixture shadows ([`casts_fixture_shadow`], `Draw::casts_shadow`), so moving one fixture
//! re-renders that fixture's maps only, and a camera move renders none.
//!
//! Filled here: [`ShadowAtlas::new`] (a 1×1×2 placeholder), the accessors. Stubs filled by
//! `p10-r3d-shadow-atlas`: [`ShadowAtlas::update`], [`light_key`], [`occluder_key`].

use crate::lights::{MAX_SHADOW_LAYERS, SHADOW_NEAR, ShadowSlot, cube_face_view_proj, spot_view_proj};
use crate::pipeline::{DEPTH_FORMAT, GpuMeshes};
use crate::types::{ArchId, Scene3d};
use cadcraft_arch3d::light::{LightKind, SceneLight};
use std::collections::BTreeMap;
use std::hash::{Hash, Hasher};

/// The wgpu texture type (aliased so the name does not collide with arch3d's `Texture` struct).
type GpuTexture = wgpu::Texture;

/// Depth bias of every fixture map (m).
const SLOT_BIAS: f32 = 0.02;

/// The fixture shadow maps of one renderer (the interactive view and Finalize each own one).
pub struct ShadowAtlas {
    size: u32,
    layers: u32,
    texture: wgpu::Texture,
    view: wgpu::TextureView,
    built: u64,
    /// Layers the texture really has (`layers` counts those in use).
    capacity: u32,
    /// Per fixture: its [`light_key`], first layer, whether it is a cube, and the far plane used, and the [`occluder_key`]
    /// its maps were rendered against.
    cache: BTreeMap<ArchId, ((u64, u32, bool, f32), u64)>,
    /// Layers an update renders again at most, of lights whose maps only lack something ([`ShadowAtlas::set_pace`]).
    pace: Option<usize>,
    /// Lights whose maps the last update left as they were.
    behind: usize,
    /// The view's clip box `[min, max]` (set by [`ShadowAtlas::set_clip`]), and the one the cached
    /// maps were rendered with: a change renders every light's maps again.
    clip: Option<[[f32; 3]; 2]>,
    rendered_clip: Option<[[f32; 3]; 2]>,
}

impl ShadowAtlas {
    /// An empty atlas whose layers will be `size`² texels (clamped to 1..=the device's 2D limit).
    /// It holds a 1×1×2 placeholder until [`ShadowAtlas::update`] needs layers.
    pub fn new(device: &wgpu::Device, size: u32) -> Self {
        let size = size.clamp(1, device.limits().max_texture_dimension_2d.max(1));
        let (texture, view) = Self::create(device, 1, 1);
        ShadowAtlas {
            size,
            layers: 0,
            texture,
            view,
            built: 0,
            capacity: 0,
            cache: BTreeMap::new(),
            pace: None,
            behind: 0,
            clip: None,
            rendered_clip: None,
        }
    }

    /// The clip box of the view the next [`ShadowAtlas::update`] renders for: geometry outside it
    /// casts no fixture shadow (the clipped depth pipeline). A box different from the one the cached
    /// maps used renders them all again.
    pub fn set_clip(&mut self, clip: Option<[[f32; 3]; 2]>) {
        self.clip = clip;
    }

    /// With a `pace` an update renders about that many layers for other occluders and leaves the rest to the next ones: for a
    /// scene to which things are only added, whose old maps are right but for the shadows of what is new.
    pub fn set_pace(&mut self, pace: Option<usize>) {
        self.pace = pace;
    }

    /// Nothing is drawn: no light waits for its turn.
    pub fn not_behind(&mut self) {
        self.behind = 0;
    }

    /// Lights whose maps lack the newest occluders.
    pub fn behind(&self) -> usize {
        self.behind
    }

    /// The layer count of a texture that holds `layers` layers: at least 2 and never a multiple of 6,
    /// because wgpu-hal's GLES backend takes a 2D array whose count is 1 or a multiple of 6 for a
    /// cube or a plain 2D texture, which a comparison sampler cannot read as an array on WebGL2.
    pub(crate) fn texture_layers(layers: u32) -> u32 {
        let n = layers.max(2);
        if n % 6 == 0 { n + 1 } else { n }
    }

    /// A `side`² depth array of [`ShadowAtlas::texture_layers`]`(layers)` layers and its `D2Array` view.
    pub(crate) fn create(device: &wgpu::Device, side: u32, layers: u32) -> (wgpu::Texture, wgpu::TextureView) {
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("render3d fixture shadow atlas"),
            size: wgpu::Extent3d { width: side.max(1), height: side.max(1), depth_or_array_layers: Self::texture_layers(layers) },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: DEPTH_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let view = texture.create_view(&wgpu::TextureViewDescriptor {
            label: Some("render3d fixture shadow atlas view"),
            dimension: Some(wgpu::TextureViewDimension::D2Array),
            ..Default::default()
        });
        (texture, view)
    }

    /// The `D2Array` view group 2 binds at binding 3.
    pub fn view(&self) -> &wgpu::TextureView {
        &self.view
    }

    /// Layer edge in texels.
    pub fn size(&self) -> u32 {
        self.size
    }

    /// Layers in use (0 while nothing is shadowed).
    pub fn layers(&self) -> u32 {
        self.layers
    }

    /// Lights whose maps this atlas has rendered so far (a cube counts once).
    pub fn maps_built(&self) -> u64 {
        self.built
    }

    #[cfg(test)]
    pub(crate) fn texture(&self) -> &GpuTexture {
        &self.texture
    }

    /// Bring the maps of the `shadowed` lights (indices into `lights`) up to date and return their
    /// slots. `occluders` is [`occluder_key`] of the scene `meshes` were uploaded from; `far` is
    /// the far plane for every map (the caller passes the distance across the scene bounds).
    /// Lights no longer shadowed lose their slot; layers are reused.
    #[allow(clippy::too_many_arguments)]
    pub fn update(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        meshes: &GpuMeshes,
        occluders: u64,
        lights: &[SceneLight],
        shadowed: &[usize],
        far: f32,
    ) -> Vec<(usize, ShadowSlot)> {
        let cap = MAX_SHADOW_LAYERS.min(device.limits().max_texture_array_layers).max(1);
        // Assign layers in `shadowed` order; stop at the first light that does not fit.
        let mut plan: Vec<(usize, u32, bool, Option<[[f32; 4]; 4]>)> = Vec::new();
        let mut total = 0u32;
        for &i in shadowed {
            let Some(light) = lights.get(i) else { continue };
            // Strips never get a shadow map (until p19-strip-render).
            if light.kind == LightKind::Strip {
                continue;
            }
            let spot = match light.kind {
                LightKind::Spot => spot_view_proj(light, SHADOW_NEAR, far),
                _ => None,
            };
            let need = if spot.is_some() { 1 } else { 6 };
            if total + need > cap {
                break;
            }
            plan.push((i, total, spot.is_none(), spot));
            total += need;
        }

        let mut full = self.rendered_clip != self.clip;
        self.rendered_clip = self.clip;
        if total > self.capacity {
            let (texture, view) = Self::create(device, self.size, total);
            self.texture = texture;
            self.view = view;
            self.capacity = Self::texture_layers(total);
            full = true;
        }
        self.layers = total;
        self.behind = 0;

        let mut next = BTreeMap::new();
        let mut jobs: Vec<(u32, [[f32; 4]; 4])> = Vec::new();
        let mut slots = Vec::with_capacity(plan.len());
        for &(i, first, cube, spot) in &plan {
            let Some(light) = lights.get(i) else { continue };
            let place = (light_key(light), first, cube);
            let last = self.cache.get(&light.id).filter(|((k, f, c, _), _)| !full && (*k, *f, *c) == place).map(|((.., far), seen)| (*far, *seen));
            let now = (far, occluders);
            let late = last.filter(|last| *last != now && self.pace.is_some_and(|pace| jobs.len() >= pace));
            self.behind += usize::from(late.is_some());
            let fresh = late.is_none() && last != Some(now);
            // Maps that are left as they are keep the far plane they were drawn with.
            let (far, seen) = late.unwrap_or(now);
            next.insert(light.id, ((place.0, first, cube, far), seen));
            let spot = if late.is_some() { spot.and_then(|_| spot_view_proj(light, SHADOW_NEAR, far)) } else { spot };
            let mut view_proj = [[0.0f32; 4]; 4];
            match spot {
                Some(m) => {
                    view_proj = m;
                    if fresh {
                        jobs.push((first, m));
                    }
                }
                None => {
                    for face in 0..6usize {
                        // A face that cannot be projected stays cleared (nothing shadowed).
                        let m = cube_face_view_proj([light.position.x, light.position.y, light.position.z], face, SHADOW_NEAR, far)
                            .unwrap_or([[0.0; 4]; 4]);
                        if fresh {
                            jobs.push((first + face as u32, m));
                        }
                    }
                }
            }
            if fresh {
                self.built += 1;
            }
            slots.push((i, ShadowSlot { first_layer: first, cube, view_proj, near: SHADOW_NEAR, far, bias: SLOT_BIAS, ..Default::default() }));
        }
        self.cache = next;
        if !jobs.is_empty() {
            self.render(device, queue, meshes, &jobs);
        }
        slots
    }

    /// Render one depth map per `(layer, matrix)` job.
    fn render(&self, device: &wgpu::Device, queue: &wgpu::Queue, meshes: &GpuMeshes, jobs: &[(u32, [[f32; 4]; 4])]) {
        // The default pipeline is fragment-free (64-byte uniform); a clipped view uses the second
        // one that discards outside the box (96 bytes).
        let clip = crate::shadow::pass_clip(meshes, self.clip);
        // Without the depth shader the maps stay cleared: nothing is shadowed.
        let Some(depth) = crate::shadow::depth_pass(device, "render3d fixture shadow depth", clip.is_some(), meshes.holes.as_ref()) else {
            return;
        };
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("render3d fixture shadows") });
        for &(layer, matrix) in jobs {
            let buffer = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("render3d fixture shadow uniform"),
                size: depth.uniform_size,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            queue.write_buffer(&buffer, 0, &crate::shadow::pass_bytes(&matrix, clip));
            let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("render3d fixture shadow bind group"),
                layout: &depth.bgl,
                entries: &[wgpu::BindGroupEntry { binding: 0, resource: buffer.as_entire_binding() }],
            });
            let target = self.texture.create_view(&wgpu::TextureViewDescriptor {
                label: Some("render3d fixture shadow layer"),
                dimension: Some(wgpu::TextureViewDimension::D2),
                base_array_layer: layer,
                array_layer_count: Some(1),
                ..Default::default()
            });
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("render3d fixture shadow depth"),
                color_attachments: &[],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &target,
                    depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(1.0), store: wgpu::StoreOp::Store }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            crate::shadow::draw_casters(&mut pass, &depth, &group, meshes, |d| d.casts_shadow);
        }
        queue.submit([encoder.finish()]);
    }
}

/// A hash of everything about a light its shadow map depends on: kind, position, direction and
/// both cone cosines (bit patterns of the f64s), not its colour or intensity.
pub fn light_key(light: &SceneLight) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    std::mem::discriminant(&light.kind).hash(&mut h);
    for v in [
        light.position.x,
        light.position.y,
        light.position.z,
        light.direction.x,
        light.direction.y,
        light.direction.z,
        light.cos_inner,
        light.cos_outer,
    ] {
        v.to_bits().hash(&mut h);
    }
    h.finish()
}

/// Whether a mesh of `material` casts fixture shadows: not a fixture's housing, and not a ceiling.
/// Every fixture hangs at or under a ceiling, so a ceiling could only shadow the space above it
/// (lights on the next level stand on its floor slab). A recessed can's opening in the ceiling
/// follows the can, so leaving ceilings out keeps a fixture move to that fixture's own maps. The
/// sun's map (`shadow.rs`) still has the ceilings.
pub fn casts_fixture_shadow(material: &str) -> bool {
    !cadcraft_arch3d::light::is_light_material(material) && !material.to_ascii_lowercase().starts_with("ceiling")
}

/// A hash of the shadow casters of `scene`: every mesh that [`casts_fixture_shadow`], its
/// positions and indices, and for one whose texture has holes its texture, UVs and tile. Equal
/// scenes give equal keys; moving a fixture leaves it unchanged.
pub fn occluder_key(scene: &Scene3d) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    for m in casters(scene) {
        (m.positions.len(), m.print()).hash(&mut h);
        if let Some(def) = scene.materials.get(&m.material).filter(|d| d.cutout || d.blend) {
            def.texture.hash(&mut h);
            def.blend.hash(&mut h);
            m.uvs.print().hash(&mut h);
            def.tile.iter().for_each(|v| v.to_bits().hash(&mut h));
        }
    }
    h.finish()
}

/// The meshes that cast a fixture shadow.
fn casters(scene: &Scene3d) -> impl Iterator<Item = &crate::types::Mesh> {
    scene.meshes.iter().filter(|m| casts_fixture_shadow(&m.material))
}

/// A key of the shape of every mesh that casts a fixture shadow.
pub(crate) fn caster_shapes(scene: &Scene3d) -> impl Iterator<Item = u64> + '_ {
    casters(scene).map(crate::types::Mesh::print)
}

#[cfg(test)]
mod tests {
    use super::*;
    use cadcraft_geom::{Vec2, Vec3};

    fn square(half: f64) -> Vec<Vec2> {
        vec![Vec2::new(-half, -half), Vec2::new(half, -half), Vec2::new(half, half), Vec2::new(-half, half)]
    }

    fn prism(material: &str, id: u32, half: f64, z0: f64, z1: f64) -> crate::types::Mesh {
        let mut m = crate::types::Mesh::new(material, ArchId(id));
        m.push_prism(&square(half), z0, z1);
        m
    }

    fn floor_scene() -> Scene3d {
        let m = prism("floor", 1, 5.0, -0.1, 0.0);
        Scene3d { bounds: m.bounds(), meshes: vec![m], ..Default::default() }
    }

    fn spot(id: u32, x: f64) -> SceneLight {
        SceneLight {
            id: ArchId(id),
            kind: LightKind::Spot,
            position: Vec3::new(x, 0.0, 3.0),
            direction: Vec3::new(0.0, 0.0, -1.0),
            intensity: 900.0,
            color: [1.0; 3],
            cos_inner: 30f64.to_radians().cos(),
            cos_outer: 35f64.to_radians().cos(),
            ..Default::default()
        }
    }

    fn point(id: u32) -> SceneLight {
        SceneLight {
            id: ArchId(id),
            kind: LightKind::Point,
            position: Vec3::new(0.0, 0.0, 2.0),
            direction: Vec3::new(0.0, 0.0, -1.0),
            intensity: 100.0,
            color: [1.0; 3],
            cos_inner: -1.0,
            cos_outer: -1.0,
            ..Default::default()
        }
    }

    #[test]
    fn light_key_ignores_colour_and_intensity() {
        let a = spot(1, 0.0);
        let b = SceneLight { color: [0.5, 0.6, 0.7], intensity: 5.0, ..spot(1, 0.0) };
        assert_eq!(light_key(&a), light_key(&b));
        assert_ne!(light_key(&a), light_key(&spot(1, 0.5)));
        assert_ne!(light_key(&a), light_key(&SceneLight { cos_outer: 0.5, ..spot(1, 0.0) }));
        assert_ne!(light_key(&a), light_key(&SceneLight { kind: LightKind::Point, ..spot(1, 0.0) }));
    }

    #[test]
    fn occluder_key_ignores_fixture_meshes() {
        let base = floor_scene();
        let mut with = floor_scene();
        with.meshes.push(prism("light-trim", 2, 0.1, 2.9, 3.0));
        assert_eq!(occluder_key(&base), occluder_key(&with));
        let mut moved = floor_scene();
        moved.meshes.push(prism("light-trim", 2, 0.1, 1.9, 2.0));
        assert_eq!(occluder_key(&with), occluder_key(&moved));
        let mut wall = floor_scene();
        wall.meshes.push(prism("wall", 3, 0.5, 0.0, 2.0));
        assert_ne!(occluder_key(&base), occluder_key(&wall));
    }

    #[test]
    fn ceilings_shadow_no_fixture() {
        // A recessed can's opening follows the can (arch3d::fixture::ceiling_cutouts): moving the
        // can reshapes the ceiling, and must still rebuild only that can's maps.
        let mut uncut = floor_scene();
        uncut.meshes.push(prism("ceiling", 4, 2.0, 2.38, 2.4));
        let mut cut = floor_scene();
        let mut ceiling = crate::types::Mesh::new("ceiling", ArchId(4));
        ceiling.push_prism_with_holes(&square(2.0), &[square(0.07)], 2.38, 2.4);
        cut.meshes.push(ceiling);
        assert_eq!(occluder_key(&uncut), occluder_key(&cut));
        assert_eq!(occluder_key(&floor_scene()), occluder_key(&cut));
        assert!(!casts_fixture_shadow("ceiling"));
        assert!(!casts_fixture_shadow("light-trim"));
        assert!(casts_fixture_shadow("wall"));
        assert!(casts_fixture_shadow("floor"));
        if let Some((device, _queue)) = crate::gputest::shared_device() {
            let gpu = crate::pipeline::uploaded(&device, &cut);
            assert_eq!(gpu.draws.iter().filter(|d| d.casts_shadow).count(), cut.meshes.len() - 1, "every draw but the ceiling casts");
        }
    }

    #[test]
    fn update_builds_each_light_once_then_reuses() {
        let Some((device, queue)) = crate::gputest::shared_device() else {
            eprintln!("SKIP: no GPU adapter available");
            return;
        };
        let scene = floor_scene();
        let meshes = crate::pipeline::uploaded(&device, &scene);
        let key = occluder_key(&scene);
        let lights = [spot(1, 0.0), spot(2, 1.0)];
        let mut atlas = ShadowAtlas::new(&device, 64);
        let slots = atlas.update(&device, &queue, &meshes, key, &lights, &[0, 1], 20.0);
        assert_eq!(slots.len(), 2);
        assert_eq!(atlas.maps_built(), 2);
        let again = atlas.update(&device, &queue, &meshes, key, &lights, &[0, 1], 20.0);
        assert_eq!(again, slots);
        assert_eq!(atlas.maps_built(), 2);
        // Changed occluders rebuild everything.
        atlas.update(&device, &queue, &meshes, key ^ 1, &lights, &[0, 1], 20.0);
        assert_eq!(atlas.maps_built(), 4);
    }

    /// With a pace the maps follow the occluders over some updates, and end as those of an atlas that does it at once.
    #[test]
    fn maps_follow_at_a_pace() {
        let Some((device, queue)) = crate::gputest::shared_device() else {
            eprintln!("SKIP: no GPU adapter available");
            return;
        };
        let scene = floor_scene();
        let meshes = crate::pipeline::uploaded(&device, &scene);
        let mut lights = [spot(1, 0.0), spot(2, 1.0), spot(3, 2.0)];
        let mut atlas = ShadowAtlas::new(&device, 64);
        atlas.set_pace(Some(1));
        let mut update = |key, lights: &[SceneLight], far| {
            let slots = atlas.update(&device, &queue, &meshes, key, lights, &[0, 1, 2], far);
            (atlas.maps_built(), atlas.behind(), slots.iter().map(|(_, s)| s.far).collect::<Vec<_>>())
        };
        assert_eq!(update(1, &lights, 20.0), (3, 0, vec![20.0; 3]), "a light without a map gets one at once");
        assert_eq!(update(2, &lights, 20.0), (4, 2, vec![20.0; 3]));
        assert_eq!(update(2, &lights, 20.0), (5, 1, vec![20.0; 3]));
        // A light that moved cannot wait.
        lights[0] = spot(1, 3.0);
        assert_eq!(update(2, &lights, 20.0), (6, 1, vec![20.0; 3]));
        assert_eq!(update(2, &lights, 20.0), (7, 0, vec![20.0; 3]));
        assert_eq!(update(2, &lights, 20.0), (7, 0, vec![20.0; 3]));
        // Another far plane can: a light keeps the one its map was drawn with until its turn comes.
        assert_eq!(update(2, &lights, 30.0), (8, 2, vec![30.0, 20.0, 20.0]));
        assert_eq!(update(2, &lights, 30.0), (9, 1, vec![30.0, 30.0, 20.0]));
        assert_eq!(update(2, &lights, 30.0), (10, 0, vec![30.0; 3]));
    }

    #[test]
    fn moving_one_light_rebuilds_only_its_map() {
        let Some((device, queue)) = crate::gputest::shared_device() else {
            eprintln!("SKIP: no GPU adapter available");
            return;
        };
        let scene = floor_scene();
        let meshes = crate::pipeline::uploaded(&device, &scene);
        let key = occluder_key(&scene);
        let mut lights = [spot(1, 0.0), spot(2, 1.0)];
        let mut atlas = ShadowAtlas::new(&device, 64);
        atlas.update(&device, &queue, &meshes, key, &lights, &[0, 1], 20.0);
        lights[1] = spot(2, 2.0);
        atlas.update(&device, &queue, &meshes, key, &lights, &[0, 1], 20.0);
        assert_eq!(atlas.maps_built(), 3);
    }

    #[test]
    fn a_point_light_takes_six_layers() {
        let Some((device, queue)) = crate::gputest::shared_device() else {
            eprintln!("SKIP: no GPU adapter available");
            return;
        };
        let scene = floor_scene();
        let meshes = crate::pipeline::uploaded(&device, &scene);
        let lights = [point(1), spot(2, 1.0)];
        let mut atlas = ShadowAtlas::new(&device, 32);
        let slots = atlas.update(&device, &queue, &meshes, occluder_key(&scene), &lights, &[0, 1], 20.0);
        assert_eq!(slots.len(), 2);
        assert_eq!(slots.first().map(|s| (s.1.first_layer, s.1.cube)), Some((0, true)));
        assert_eq!(slots.get(1).map(|s| (s.1.first_layer, s.1.cube)), Some((6, false)));
        assert_eq!(atlas.layers(), 7);
        assert_eq!(atlas.maps_built(), 2);
    }

    #[test]
    fn changing_far_rebuilds_maps() {
        let Some((device, queue)) = crate::gputest::shared_device() else {
            eprintln!("SKIP: no GPU adapter available");
            return;
        };
        let scene = floor_scene();
        let meshes = crate::pipeline::uploaded(&device, &scene);
        let key = occluder_key(&scene);
        let lights = [spot(1, 0.0)];
        let mut atlas = ShadowAtlas::new(&device, 64);
        atlas.update(&device, &queue, &meshes, key, &lights, &[0], 20.0);
        assert_eq!(atlas.maps_built(), 1);
        atlas.update(&device, &queue, &meshes, key, &lights, &[0], 40.0);
        assert_eq!(atlas.maps_built(), 2);
    }

    #[test]
    fn empty_shadowed_list() {
        let Some((device, queue)) = crate::gputest::shared_device() else {
            eprintln!("SKIP: no GPU adapter available");
            return;
        };
        let scene = floor_scene();
        let meshes = crate::pipeline::uploaded(&device, &scene);
        let lights = [spot(1, 0.0)];
        let mut atlas = ShadowAtlas::new(&device, 64);
        let slots = atlas.update(&device, &queue, &meshes, occluder_key(&scene), &lights, &[], 20.0);
        assert!(slots.is_empty());
        assert_eq!(atlas.layers(), 0);
        assert_eq!(atlas.maps_built(), 0);
    }

    #[test]
    fn more_lights_than_capacity() {
        let Some((device, queue)) = crate::gputest::shared_device() else {
            eprintln!("SKIP: no GPU adapter available");
            return;
        };
        let scene = floor_scene();
        let meshes = crate::pipeline::uploaded(&device, &scene);
        let mut lights = Vec::new();
        for i in 0..100u32 {
            lights.push(spot(i, i as f64));
        }
        let shadowed: Vec<usize> = (0..100).collect();
        let mut atlas = ShadowAtlas::new(&device, 32);
        let slots = atlas.update(&device, &queue, &meshes, occluder_key(&scene), &lights, &shadowed, 20.0);
        let max_layers = crate::lights::MAX_SHADOW_LAYERS.min(device.limits().max_texture_array_layers);
        assert!(slots.len() as u32 <= max_layers);
        assert_eq!(atlas.layers(), slots.len() as u32);
    }

    #[test]
    fn non_finite_light_position() {
        let mut l = spot(1, 0.0);
        l.position = cadcraft_geom::Vec3::new(f64::NAN, 0.0, 3.0);
        let k1 = light_key(&l);
        let k2 = light_key(&l);
        assert_eq!(k1, k2);
        let l2 = spot(1, 0.0);
        assert_ne!(k1, light_key(&l2));
    }

    /// `light_key` with a light whose direction is all-zero (a degenerate direction) still
    /// produces a stable key; two lights with the same zero direction and same position share it.
    #[test]
    fn light_key_with_zero_direction_is_stable() {
        let mut a = spot(1, 0.0);
        a.direction = cadcraft_geom::Vec3::new(0.0, 0.0, 0.0);
        let mut b = spot(1, 0.0);
        b.direction = cadcraft_geom::Vec3::new(0.0, 0.0, 0.0);
        assert_eq!(light_key(&a), light_key(&b), "same zero direction, same key");
        let mut c = spot(1, 0.0);
        c.direction = cadcraft_geom::Vec3::new(0.0, 0.0, -1.0);
        assert_ne!(light_key(&a), light_key(&c), "a zero direction differs from a real one");
    }

    /// `occluder_key` with a scene that has no meshes at all is stable and equal across calls.
    #[test]
    fn occluder_key_with_no_meshes() {
        let s = Scene3d::default();
        let k1 = occluder_key(&s);
        let k2 = occluder_key(&s);
        assert_eq!(k1, k2);
    }

    /// `occluder_key` with a mesh that has positions but no indices (an empty draw) is hashed
    /// deterministically; two such scenes with the same positions share a key.
    #[test]
    fn occluder_key_with_empty_indices() {
        let mut m = crate::types::Mesh::new("wall", ArchId(1));
        m.positions.push([0.0, 0.0, 0.0]);
        m.positions.push([1.0, 0.0, 0.0]);
        // No indices.
        let s1 = Scene3d { meshes: vec![m.clone()], ..Default::default() };
        let s2 = Scene3d { meshes: vec![m], ..Default::default() };
        assert_eq!(occluder_key(&s1), occluder_key(&s2));
    }

    /// `casts_fixture_shadow` with a material name that is an empty string: not a light material,
    /// not a ceiling, so it casts.
    #[test]
    fn casts_fixture_shadow_with_empty_material() {
        assert!(casts_fixture_shadow(""), "an empty material name is not a fixture housing or ceiling");
    }

    /// `casts_fixture_shadow` with a material name that starts with "CEILING" in upper case: the
    /// check is case-insensitive, so it does not cast.
    #[test]
    fn casts_fixture_shadow_uppercase_ceiling() {
        assert!(!casts_fixture_shadow("CEILING"), "the ceiling check is case-insensitive");
        assert!(!casts_fixture_shadow("Ceiling_Plaster"), "a prefixed ceiling name is also a ceiling");
    }

    #[test]
    fn re_adding_light_rebuilds() {
        let Some((device, queue)) = crate::gputest::shared_device() else {
            eprintln!("SKIP: no GPU adapter available");
            return;
        };
        let scene = floor_scene();
        let meshes = crate::pipeline::uploaded(&device, &scene);
        let key = occluder_key(&scene);
        let lights = [spot(1, 0.0), spot(2, 1.0)];
        let mut atlas = ShadowAtlas::new(&device, 64);
        atlas.update(&device, &queue, &meshes, key, &lights, &[0, 1], 20.0);
        assert_eq!(atlas.maps_built(), 2);
        atlas.update(&device, &queue, &meshes, key, &lights, &[0], 20.0);
        assert_eq!(atlas.maps_built(), 2);
        atlas.update(&device, &queue, &meshes, key, &lights, &[0, 1], 20.0);
        assert_eq!(atlas.maps_built(), 3);
    }

    #[test]
    fn spot_too_wide_becomes_cube() {
        let Some((device, queue)) = crate::gputest::shared_device() else {
            eprintln!("SKIP: no GPU adapter available");
            return;
        };
        let scene = floor_scene();
        let meshes = crate::pipeline::uploaded(&device, &scene);
        let wide = SceneLight { cos_outer: -1.0, ..spot(1, 0.0) };
        let lights = [wide];
        let mut atlas = ShadowAtlas::new(&device, 32);
        let slots = atlas.update(&device, &queue, &meshes, occluder_key(&scene), &lights, &[0], 20.0);
        assert_eq!(slots.len(), 1);
        assert!(slots[0].1.cube);
        assert_eq!(slots[0].1.first_layer, 0);
        assert_eq!(atlas.layers(), 6);
    }

    #[test]
    fn a_floor_under_a_spot_is_at_its_distance_in_the_map() {
        let Some((device, queue)) = crate::gputest::shared_device() else {
            eprintln!("SKIP: no GPU adapter available");
            return;
        };
        let size = 64u32;
        let scene = floor_scene();
        let meshes = crate::pipeline::uploaded(&device, &scene);
        let lights = [spot(1, 0.0)];
        let mut atlas = ShadowAtlas::new(&device, size);
        let slots = atlas.update(&device, &queue, &meshes, occluder_key(&scene), &lights, &[0], 20.0);
        let first_layer = slots.first().map(|s| s.1.first_layer).unwrap_or(0);
        assert_eq!(slots.len(), 1);
        let row = size * 4;
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("atlas readback"),
            size: u64::from(row) * u64::from(size),
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let mut enc = device.create_command_encoder(&Default::default());
        enc.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: atlas.texture(),
                mip_level: 0,
                origin: wgpu::Origin3d { x: 0, y: 0, z: first_layer },
                aspect: wgpu::TextureAspect::DepthOnly,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(row), rows_per_image: Some(size) },
            },
            wgpu::Extent3d { width: size, height: size, depth_or_array_layers: 1 },
        );
        let idx = queue.submit([enc.finish()]);
        let slice = buffer.slice(..);
        slice.map_async(wgpu::MapMode::Read, |_| {});
        let _ = device.poll(wgpu::PollType::Wait { submission_index: Some(idx), timeout: Some(std::time::Duration::from_secs(20)) });
        let depths = slice.get_mapped_range().map(|r| bytemuck::cast_slice::<u8, f32>(&r).to_vec()).unwrap_or_default();
        buffer.unmap();
        let centre = depths.get((size as usize / 2) * size as usize + size as usize / 2).copied().unwrap_or(1.0);
        let d = crate::lights::linear_depth(centre, SHADOW_NEAR, 20.0);
        assert!((d - 3.0).abs() < 0.05, "floor at {d} m, expected 3");
    }
}
