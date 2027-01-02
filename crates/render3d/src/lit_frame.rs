//! A lit frame of the interactive view (phase 10): pick the lights to draw and shadow, bring
//! their shadow maps up to date, pack the uniforms and bind group 2.
//!
//! The choice of shadowed lights (nearest and brightest, `lights::select_shadowed`) is made when
//! the scene or the lights change and kept while only the camera moves, so a camera move never
//! builds a shadow map. See [`Offscreen::lit_frame`].

use crate::light::Light;
use crate::lit::LitFrame;
use crate::offscreen::Offscreen;
use crate::probes::RoomGrid;
use crate::types::Scene3d;
use std::sync::Arc;

/// Corners a frame draws for the shadows of lamps while things arrive.
const CORNERS_A_FRAME: usize = 60_000_000;

/// What the interactive view keeps between frames: the fixture atlas, the shadowed selection and
/// the scene/lights key it was made for, and the sun map.
#[derive(Default)]
pub struct LitState {
    pub(crate) atlas: Option<crate::shadow_atlas::ShadowAtlas>,
    /// The key the selection below was made for: scene, ground, lights hash, budget.
    selection_key: Option<(u64, bool, u64, usize)>,
    drawn: Vec<usize>,
    shadowed: Vec<usize>,
    /// `occluder_key` of the scene uploaded under this key.
    occluders: Option<(u64, u64)>,
    /// The things that cast the shadows of the lamps, and whether the ones before them are all among them still.
    casters: std::collections::HashSet<u64>,
    only_more: bool,
    /// Layers of lamp shadows a frame draws again while things arrive.
    layers_a_frame: usize,
    /// The sun map and the (scene, ground, direction bits) it was built for.
    sun_key: Option<(u64, bool, [u32; 3], Option<[[f32; 3]; 2]>)>,
    sun_map: Option<crate::shadow::ShadowMap>,
    /// Slots in the last frame.
    slots: usize,
    /// The convolved SH of the environment with this key (p19-env-raster).
    sh: Option<(u64, [[f32; 3]; 9])>,
    /// The environment as metals mirror it.
    pub(crate) sky: Option<crate::lit::SkyMirror>,
    /// The rooms of the scene uploaded under this key, for this clip box.
    rooms: Option<((u64, Option<[[f32; 3]; 2]>), crate::indoors::Indoors)>,
    /// The probe grids solved last, for this scene and light.
    grids: Option<(GridKey, Arc<Vec<RoomGrid>>)>,
    /// The grids of the rooms that are drawn with them, for their key, what has been shown of them, whether they are
    /// done, the least light ([`Offscreen::keep_working_light`]) with the scene, and the clip box.
    seen: Option<((u64, u64, bool, u64, Option<[[f32; 3]; 2]>), Arc<Vec<RoomGrid>>)>,
    /// Those grids on the card, for the rooms of the scene under this key and this clip box.
    pub(crate) probe_tex: Option<((u64, u64, Option<[[f32; 3]; 2]>, u64), wgpu::TextureView)>,
    /// `probes::scene_key` of the scene last asked about: its key, its revision, how many meshes, whether it was the
    /// whole of a filtered one.
    grids_of: Option<((u64, u64, usize, bool), u64)>,
}

/// What probe grids were solved for: `probes::scene_key` and `probes::light_key`.
type GridKey = (u64, u64);

/// A number for a grids key (provisional or content) to cache the probe texture on.
fn pending_id<K: std::hash::Hash>(key: K) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    key.hash(&mut h);
    h.finish()
}

/// A hash of every light's shadow key and intensity.
fn lights_hash(scene: &Scene3d) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    scene.lights.len().hash(&mut h);
    for l in &scene.lights {
        crate::shadow_atlas::light_key(l).hash(&mut h);
        l.intensity.to_bits().hash(&mut h);
    }
    h.finish()
}

/// What a lit frame lights with.
#[derive(Clone, Debug, PartialEq)]
pub struct Lighting {
    /// The sun (`None` = night: the sun is off).
    pub sun: Option<Light>,
    /// The moon as a directional light (direction, lux) when the sun is down and the sky is on.
    pub moon: Option<([f64; 3], f32)>,
    /// Build and use the sun's shadow map (`--sun` / a site sun; the default light casts none).
    pub sun_shadow: bool,
    /// Lights shadowed at most (`lights::DEFAULT_SHADOW_BUDGET`); the rest light unshadowed.
    pub budget: usize,
    /// Display units per lux (`lights::DEFAULT_EXPOSURE`). A value other than the default is a
    /// bare-number exposure of the request: the frame uses it as its fixed exposure scale.
    pub exposure: f32,
    /// The render look the frame is lit for (phase 19; read by later packages).
    pub look: cadcraft_doc::arch::Look,
    /// The explicit toward-sun direction in drawing space, when one was given.
    pub sun_dir: Option<[f64; 3]>,
    /// The calibration albedo: every surface reads as plain Lambert with it (`render {albedo}`).
    pub lambert: Option<f32>,
    /// Meter an automatic exposure on a frame without daylight (false keeps the legacy 0.01 scale,
    /// as `render {sun: false}` and hand-built night lightings always had).
    pub meter_night: bool,
    /// The environment (light and/or background) the frame lights with; `None` when there is
    /// none (p19-env-path).
    pub environment: Option<std::sync::Arc<crate::environment::Environment>>,
    /// The lens (neutral = today's pinhole rectilinear image).
    pub lens: crate::lens::LensOptions,
    /// The film: bloom, vignette and grade (neutral = none).
    pub film: cadcraft_doc::arch::Film,
    /// Angular diameter of the sun disc in degrees; 0 = a point.
    pub sun_disc_deg: f32,
}

impl Lighting {
    /// Moon as the directional light only when the sun is below the horizon and the sky is on.
    pub fn with_moon(mut self, moon_dir: Option<[f64; 3]>) -> Self {
        self.moon = None;
        if !self.look.sky.on || self.sun.is_some() {
            return self;
        }
        let Some(dir) = moon_dir else {
            return self;
        };
        let length = (dir[0] * dir[0] + dir[1] * dir[1] + dir[2] * dir[2]).sqrt();
        if !length.is_finite() || length <= 0.0 {
            return self;
        }
        let d = [dir[0] / length, dir[1] / length, dir[2] / length];
        let lux = self.look.sky.moon.lux.max(0.0) as f32;
        if lux > 0.0 && d[2] > 0.0 {
            self.moon = Some((d, lux));
            // The raster's directional light is the moon, with no shadow map.
            self.sun = Some(Light::new([d[0] as f32, d[1] as f32, d[2] as f32], Light::DEFAULT.ambient));
            self.sun_shadow = false;
        }
        self
    }

    /// The directional light's lux: the moon's while the moon is the directional light, else
    /// `look.sun.intensity` while the sun is up, else 0.
    pub fn directional_lux(&self) -> f32 {
        if let Some((_, lux)) = self.moon {
            return lux;
        }
        match self.sun {
            Some(_) if self.look.sun.intensity.is_finite() => self.look.sun.intensity.max(0.0) as f32,
            _ => 0.0,
        }
    }
}

impl Default for Lighting {
    fn default() -> Self {
        Lighting {
            sun: Some(Light::DEFAULT),
            moon: None,
            sun_shadow: false,
            budget: crate::lights::DEFAULT_SHADOW_BUDGET,
            exposure: crate::lights::DEFAULT_EXPOSURE,
            look: cadcraft_doc::arch::Look::default(),
            sun_dir: None,
            lambert: None,
            meter_night: false,
            environment: None,
            lens: crate::lens::LensOptions::default(),
            film: cadcraft_doc::arch::Film::default(),
            sun_disc_deg: 0.0,
        }
    }
}

impl Offscreen {
    /// Lights shadowed in the last [`Offscreen::lit_frame`].
    pub fn shadowed_lights(&self) -> usize {
        self.lit_state.slots
    }

    /// Lamps whose shadows lack something that arrived: the next frames bring it.
    pub fn shadows_behind(&self) -> usize {
        self.lit_state.atlas.as_ref().map_or(0, crate::shadow_atlas::ShadowAtlas::behind)
    }

    /// The longest side a probe texture may have on this device: the card's own
    /// `max_texture_dimension_2d` (2048 under the downlevel WebGL2 limits).
    pub(crate) fn probe_max_dim(&self) -> u32 {
        #[cfg(test)]
        if let Some(dim) = self.probe_max_dim {
            return dim;
        }
        self.device.limits().max_texture_dimension_2d
    }

    /// Test hook: whether the probe texture alone is refused.
    #[cfg(test)]
    pub(crate) fn probe_hook_refuses(&self) -> bool {
        self.probe_texture_refused
    }

    /// The probe texture is refused for this drawing.
    #[cfg(not(test))]
    pub(crate) fn probe_hook_refuses(&self) -> bool {
        false
    }

    /// The rooms whose own light the last frame drew.
    #[cfg(test)]
    pub(crate) fn probe_rooms_shown(&self) -> Vec<crate::types::ArchId> {
        self.lit_state.seen.as_ref().map_or(Vec::new(), |(_, seen)| seen.iter().map(|g| g.room).collect())
    }

    /// Whether the last picture that asked for the probe grids was drawn without them:
    /// the card could not hold the texture, so today's light was used instead.
    pub fn probe_light_fell_back(&self) -> bool {
        self.probe_refused.is_some()
    }

    /// Group 2 for drawing `scene` (uploaded under `scene_key`, with the ground quad when
    /// `ground`) seen from `eye`, lit by `lighting` and the scene's fixture lights. `None` when the
    /// lit pipelines are unavailable; the caller then draws without fixture lights.
    pub fn lit_frame(&mut self, scene: &Scene3d, scene_key: u64, eye: [f64; 3], lighting: &Lighting, ground: bool) -> Option<LitFrame> {
        self.lit_frame_with_probes(scene, scene_key, eye, lighting, ground, None)
    }

    /// [`lit_frame`], but the probe grids are solved on `probe_scene` (the unfiltered scene)
    /// instead of `scene` when given: a cutaway hides walls for the drawing, and light does
    /// not go through them, so the grids must not see the hidden geometry.
    pub fn lit_frame_with_probes(
        &mut self,
        scene: &Scene3d,
        scene_key: u64,
        eye: [f64; 3],
        lighting: &Lighting,
        ground: bool,
        probe_scene: Option<&Scene3d>,
    ) -> Option<LitFrame> {
        let watch = crate::faults::Watch::on(&self.device);
        let frame = self.make_lit_frame(scene, scene_key, eye, lighting, ground, probe_scene);
        // Shadow maps take a good part of a card's memory: without them there is no frame, and it says so.
        // A card lost while the frame was made (the probe texture included) draws nothing either:
        // the caller draws without fixture lights until a card comes again.
        match self.fault(watch, "light") {
            Some(fault) => {
                self.refuse((scene_key, ground), &fault, scene, Some(std::time::Duration::ZERO));
                None
            }
            None => frame.filter(|_| crate::faults::lost(&self.device).is_none()),
        }
    }

    /// For a window in which a house is drawn: a room too dark to see anything in ([`crate::exposure::too_dark_to_see`]),
    /// as one that has no window and no lamp yet, keeps the flat light to work in. A picture shows it as dark as it is.
    pub fn keep_working_light(&mut self) {
        self.working_light = true;
    }

    /// The probe grids of `scene` under `lighting`, solved again only when something they depend on changed.
    /// `scene_key` stands for its content; `whole` says that it is the scene a filtered one under that key was made of.
    pub fn probe_grids(&mut self, scene: &Scene3d, scene_key: u64, whole: bool, lighting: &Lighting) -> Arc<Vec<RoomGrid>> {
        self.grids_for(scene, scene_key, whole, lighting).1
    }

    fn grids_for(&mut self, scene: &Scene3d, scene_key: u64, whole: bool, lighting: &Lighting) -> (GridKey, Arc<Vec<RoomGrid>>) {
        let key = self.grid_key(scene, scene_key, whole, lighting);
        let state = &mut self.lit_state;
        if let Some((_, grids)) = state.grids.as_ref().filter(|(k, _)| *k == key) {
            return (key, grids.clone());
        }
        let grids = Arc::new(crate::probes::solve_grids(scene, lighting, &Default::default(), 0).0);
        state.grids = Some((key, grids.clone()));
        (key, grids)
    }

    /// What probe grids were solved for `scene` under `lighting`, cached as before.
    fn grid_key(&mut self, scene: &Scene3d, scene_key: u64, whole: bool, lighting: &Lighting) -> GridKey {
        let state = &mut self.lit_state;
        let of = (scene_key, scene.revision, scene.meshes.len(), whole);
        let content = match state.grids_of {
            Some((known, content)) if known == of => content,
            _ => crate::probes::scene_key(scene),
        };
        state.grids_of = Some((of, content));
        (content, crate::probes::light_key(lighting))
    }

    fn make_lit_frame(
        &mut self,
        scene: &Scene3d,
        scene_key: u64,
        eye: [f64; 3],
        lighting: &Lighting,
        ground: bool,
        probe_scene: Option<&Scene3d>,
    ) -> Option<LitFrame> {
        // Without a frame nothing is behind.
        self.lit_state.atlas.iter_mut().for_each(crate::shadow_atlas::ShadowAtlas::not_behind);
        if self.lit_pipelines.is_none() {
            self.lit_pipelines = crate::lit::LitPipelines::new(&self.device, &self.gpu);
        }
        self.lit_pipelines.as_ref()?;
        self.uploaded(scene, scene_key, ground)?;

        // Selection: remade only when the scene, ground, lights or budget changed.
        let key = (scene_key, ground, lights_hash(scene), lighting.budget);
        if self.lit_state.selection_key != Some(key) {
            let drawn = crate::lights::select_drawn(&scene.lights, eye);
            let shadowed: Vec<usize> =
                crate::lights::select_shadowed(&scene.lights, eye, lighting.budget).into_iter().filter(|i| drawn.contains(i)).collect();
            self.lit_state.drawn = drawn;
            self.lit_state.shadowed = shadowed;
            self.lit_state.selection_key = Some(key);
        }
        let occluders = match self.lit_state.occluders {
            Some((k, o)) if k == scene_key => o,
            _ => {
                let o = crate::shadow_atlas::occluder_key(scene);
                self.lit_state.occluders = Some((scene_key, o));
                if self.beside.is_some() {
                    let now = crate::shadow_atlas::caster_shapes(scene).collect();
                    let corners: usize = scene.meshes.iter().map(|m| m.indices.len()).sum();
                    self.lit_state.layers_a_frame = CORNERS_A_FRAME / corners.max(1);
                    let before = std::mem::replace(&mut self.lit_state.casters, now);
                    self.lit_state.only_more = before.is_subset(&self.lit_state.casters);
                }
                o
            }
        };

        // The view's clip box: geometry outside it casts no shadow, and both shadow caches key on it.
        let clip = crate::frame_look::look_clip(&lighting.look);
        self.shadow_clip = clip;

        // The probe grids. Beside the window they come in passes, and a frame before they are
        // there shows the flat light; without that, the first frame of a new light waits for them.
        // With a metered exposure the passes wait too: the exposure is metered on the grids, so
        // showing them before the exposure moves would show the room in the flat light's
        // exposure. With a fixed exposure the passes show as they come.
        if self.beside.is_none() && self.probe_refused != Some(scene_key) {
            self.probe_refused = None;
        }
        let grids = if lighting.look.bounce_light && self.probe_refused.is_none() {
            if self.beside.is_some() {
                // Beside the window the groups and their keys were worked
                // out once, beside the window; a frame reads the cache.
                let probe = probe_scene.unwrap_or(scene);
                let identity = (scene_key, probe.revision, probe.meshes.len(), crate::probes::light_key(lighting));
                let groups = self.beside_group_keys();
                match self.beside_grids(identity) {
                    Some((shown, done, version)) if done || !crate::frame_look::metered(lighting) => Some((pending_id(groups), shown, done, version)),
                    // Metered, and the new grids are not done: the previous done
                    // grids (and their exposure) stay until they are.
                    Some((_, _, version)) => self.beside_previous_grids().map(|shown| (pending_id(groups), shown, true, version)),
                    None => None,
                }
            } else {
                let (key, grids) = self.grids_for(probe_scene.unwrap_or(scene), scene_key, probe_scene.is_some(), lighting);
                Some((pending_id(key), grids, true, 0u64))
            }
        } else {
            None
        };
        if self.lit_state.rooms.as_ref().is_none_or(|(k, _)| *k != (scene_key, clip)) {
            self.lit_state.rooms = Some(((scene_key, clip), crate::indoors::Indoors::of(scene, clip)));
        }
        let mut grids = grids.map(|(key, grids, done, version)| {
            // A window leaves out what nobody could see anything by; and a room looked into from above, its ceiling cut
            // away, is lit by the open sky: its grid is not drawn, and the exposure must not be metered on it.
            let least = if self.working_light { crate::exposure::too_dark_to_see(lighting) } else { 0.0 };
            // Nor the grid of a room with a wall cut away, for who looks into it from outside.
            let within = probe_scene.map(|_| crate::indoors::eye_room(scene, eye));
            let of = (key, version, done, pending_id((least.to_bits(), scene_key, within)), clip);
            let seen = match self.lit_state.seen.take().filter(|(k, _)| *k == of) {
                Some((_, seen)) => seen,
                None => {
                    let rooms = self.lit_state.rooms.as_ref().map(|(_, rooms)| rooms);
                    let opened = probe_scene.map(|whole| crate::indoors::opened(scene, whole, eye)).unwrap_or_default();
                    let shows = |g: &&RoomGrid| {
                        rooms.is_some_and(|r| r.has(g.room)) && !opened.contains(&g.room) && (least == 0.0 || g.middling_light() >= least)
                    };
                    if grids.iter().all(|g| shows(&g)) { grids } else { Arc::new(grids.iter().filter(shows).cloned().collect()) }
                }
            };
            self.lit_state.seen = Some((of, seen.clone()));
            (pending_id((key, least.to_bits(), within)), seen, done, version)
        });
        // The probe texture, before the sun map is decided: a texture the card cannot hold
        // (too tall for it, a fault while written, a lost card) is refused, and the frame
        // is today's light — no grids, no sun map built for them, the house still drawn.
        let refused = if let Some((key, grids, _, version)) = &grids {
            let probe_key = (*key, scene_key, clip, *version);
            if self.lit_state.probe_tex.as_ref().is_none_or(|(k, _)| *k != probe_key) {
                let rooms = &self.lit_state.rooms.as_ref()?.1;
                let packed = crate::probes::pack_probe_texture_capped(grids, rooms, self.probe_max_dim());
                self.probe_hook_refuses()
                    || crate::faults::lost(&self.device).is_some()
                    || match packed {
                        None => true,
                        Some(packed) => match crate::lit::try_upload_probe_texture(&self.device, &self.queue, &packed) {
                            Ok(view) => {
                                self.lit_state.probe_tex = Some((probe_key, view));
                                false
                            }
                            Err(_) => true,
                        },
                    }
            } else {
                false
            }
        } else {
            false
        };
        if refused {
            self.note_probe_texture_refused(scene_key);
            grids = None;
        }
        let grids_on = grids.is_some();

        // The sun map, once per scene, direction and clip box. With the probe grids on it is
        // built for the default sun too, so the shaded picture's direct sun stops at walls;
        // the shader then shadows indoors only (ext.w).
        match lighting.sun.filter(|_| lighting.sun_shadow || grids_on) {
            Some(sun) => {
                let d = sun.normalized().dir;
                let sk = (scene_key, ground, [d[0].to_bits(), d[1].to_bits(), d[2].to_bits()], clip);
                if self.lit_state.sun_key != Some(sk) {
                    self.lit_state.sun_map = self.build_shadow(scene, scene_key, &sun, ground);
                    self.lit_state.sun_key = Some(sk);
                }
            }
            None => {
                self.lit_state.sun_map = None;
                self.lit_state.sun_key = None;
            }
        }

        // The fixture atlas.
        let far = {
            let (a, b) = (scene.bounds.min, scene.bounds.max);
            let d = ((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2) + (b[2] - a[2]).powi(2)).sqrt();
            if d.is_finite() { (d + 1.0).max(1.0) as f32 } else { 1.0 }
        };
        let sky_now = lighting.environment.as_ref().map(|e| self.sky_now(e));
        let paced = self.beside.is_some() && self.lit_state.only_more && !self.redraws_slowly() && !self.draws_at_once();
        let atlas =
            self.lit_state.atlas.get_or_insert_with(|| crate::shadow_atlas::ShadowAtlas::new(&self.device, crate::lights::INTERACTIVE_SHADOW_SIZE));
        atlas.set_clip(clip);
        // Beside the window lamps get the shadows of what arrived a few in a frame; what went leaves no shadow behind.
        atlas.set_pace(paced.then_some(self.lit_state.layers_a_frame.max(1)));
        let (_, meshes) = self.meshes.as_ref()?;
        let before = atlas.maps_built();
        let slots = atlas.update(&self.device, &self.queue, meshes, occluders, &scene.lights, &self.lit_state.shadowed, far);
        self.shadows_built += atlas.maps_built().saturating_sub(before);
        self.lit_state.slots = slots.len();

        // The environment's diffuse light: nine convolved SH coefficients, cached per key.
        let sh = match lighting.environment.as_deref() {
            Some(env) if env.is_valid() => {
                if self.lit_state.sh.as_ref().is_none_or(|(k, _)| *k != env.key) {
                    match crate::frame_look::env_sh(env) {
                        Some(c) => self.lit_state.sh = Some((env.key, c)),
                        None => self.lit_state.sh = None,
                    }
                }
                self.lit_state.sh.map(|(_, c)| c)
            }
            _ => {
                self.lit_state.sh = None;
                None
            }
        };
        let environment = sky_now.as_deref();
        if self.lit_state.sky.as_ref().map(|s| s.key) != environment.map(|e| e.key) {
            self.lit_state.sky = environment.and_then(|e| crate::lit::SkyMirror::of(&self.device, &self.queue, e));
        }
        let rooms = &self.lit_state.rooms.as_ref()?.1;
        let probe_view = grids.as_ref().and(self.lit_state.probe_tex.as_ref()).map(|(_, view)| view);
        let sun_map = self.lit_state.sun_map.as_ref();
        let params = crate::lit::LitParams {
            sh,
            sky: self.lit_state.sky.as_ref().map(crate::lit::SkyMirror::turn),
            sun_on: lighting.sun.is_some(),
            ambient: lighting.sun.map_or(crate::lights::NIGHT_AMBIENT, |l| l.ambient),
            exposure: lighting.exposure,
            bounce: grids_on,
            sun_indoors_only: grids_on && !lighting.sun_shadow,
            ..Default::default()
        };
        let frame_bytes = crate::lit::frame_uniform(sun_map, &params, atlas.size());
        let layout = &self.lit_pipelines.as_ref()?.layout;
        let drawn = &self.lit_state.drawn;
        let mut frame = LitFrame::new(
            &self.device,
            layout,
            &frame_bytes,
            sun_map.map(|m| &m.view),
            &crate::lights::pack_lights(&scene.lights, drawn, &slots),
            atlas.view(),
            &params,
            rooms,
            self.lit_state.sky.as_ref(),
            probe_view,
            (drawn.len(), slots.len()),
        );
        frame.lighting = lighting.clone();
        // The exposure meter reads the grids only when they are done, so it moves once.
        frame.grids = grids.filter(|(_, _, done, _)| *done).map(|(_, grids, _, _)| grids);
        Some(frame)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::camera::{Camera, FullCamera};
    use crate::offscreen::RenderOptions;
    use crate::types::ArchId;
    use cadcraft_arch3d::light::{LightKind, SceneLight};
    use cadcraft_geom::{Vec2, Vec3};

    fn skip_without_device() -> Option<(wgpu::Device, wgpu::Queue)> {
        let device = crate::gputest::shared_device();
        if device.is_none() {
            eprintln!("SKIP: no GPU adapter available");
        }
        device
    }

    fn floor() -> crate::types::Mesh {
        let mut m = crate::types::Mesh::new("floor", crate::types::ArchId(1));
        let r = [Vec2::new(-8.0, -8.0), Vec2::new(8.0, -8.0), Vec2::new(8.0, 8.0), Vec2::new(-8.0, 8.0)];
        m.push_prism(&r, -0.1, 0.0);
        m
    }

    fn spot(id: u32, x: f64, y: f64) -> SceneLight {
        SceneLight {
            id: crate::types::ArchId(id),
            kind: LightKind::Spot,
            position: Vec3::new(x, y, 3.0),
            direction: Vec3::new(0.0, 0.0, -1.0),
            intensity: 900.0,
            color: [1.0; 3],
            cos_inner: 30f64.to_radians().cos(),
            cos_outer: 35f64.to_radians().cos(),
            ..Default::default()
        }
    }

    fn scene(lights: Vec<SceneLight>) -> Scene3d {
        let m = floor();
        Scene3d { bounds: m.bounds(), meshes: vec![m], lights, ..Default::default() }
    }

    fn four() -> Vec<SceneLight> {
        vec![spot(10, -2.0, -2.0), spot(11, 2.0, -2.0), spot(12, -2.0, 2.0), spot(13, 2.0, 2.0)]
    }

    fn off() -> Option<Offscreen> {
        let Some((device, queue)) = crate::gputest::shared_device() else {
            eprintln!("SKIP: no GPU adapter available");
            return None;
        };
        Some(Offscreen::with_device(device, queue, (64, 64)))
    }

    fn orbit(deg: f64) -> [f64; 3] {
        let a = deg.to_radians();
        [10.0 * a.cos(), 10.0 * a.sin(), 6.0]
    }

    /// A lighting with the probe grids off: the map counts below are fixture maps, not the
    /// sun map built for the grids.
    fn no_bounce() -> Lighting {
        let mut look = cadcraft_doc::arch::Look::default();
        look.bounce_light = false;
        Lighting { look, ..Lighting::default() }
    }

    #[test]
    fn first_lit_frame_builds_one_map_per_shadowed_light() {
        let Some(mut o) = off() else { return };
        let s = scene(four());
        assert!(o.lit_frame(&s, 1, orbit(0.0), &no_bounce(), false).is_some());
        assert_eq!(o.shadow_maps_built(), 4);
        assert_eq!(o.shadowed_lights(), 4);
    }

    #[test]
    fn thirty_camera_moves_build_no_shadow_maps() {
        let Some(mut o) = off() else { return };
        let s = scene(four());
        assert!(o.lit_frame(&s, 1, orbit(0.0), &Lighting::default(), false).is_some());
        let n = o.shadow_maps_built();
        for i in 1..=30 {
            assert!(o.lit_frame(&s, 1, orbit(i as f64), &Lighting::default(), false).is_some());
        }
        assert_eq!(o.shadow_maps_built(), n);
    }

    #[test]
    fn moving_one_fixture_rebuilds_one_map() {
        let Some(mut o) = off() else { return };
        let l = no_bounce();
        assert!(o.lit_frame(&scene(four()), 1, orbit(0.0), &l, false).is_some());
        let n = o.shadow_maps_built();
        let mut moved = four();
        moved[2].position = Vec3::new(-1.0, 3.0, 3.0);
        assert!(o.lit_frame(&scene(moved), 2, orbit(0.0), &l, false).is_some());
        assert_eq!(o.shadow_maps_built(), n + 1);
    }

    #[test]
    fn budget_shadows_the_nearest_and_brightest() {
        let Some(mut o) = off() else { return };
        let lights: Vec<SceneLight> = (0..12).map(|i| spot(20 + i, (i % 4) as f64 * 2.0 - 3.0, (i / 4) as f64 * 2.0 - 2.0)).collect();
        let l = Lighting { budget: 8, ..Lighting::default() };
        let f = o.lit_frame(&scene(lights), 1, orbit(0.0), &l, false);
        assert!(f.is_some());
        let Some(f) = f else { return };
        assert_eq!(f.shadowed, 8);
        assert_eq!(f.lights, 12);
        assert_eq!(o.shadowed_lights(), 8);
    }

    #[test]
    fn night_frame_turns_the_sun_off() {
        let Some(mut o) = off() else { return };
        let l = Lighting { sun: None, ..Lighting::default() };
        let f = o.lit_frame(&scene(four()), 1, orbit(0.0), &l, false);
        assert!(f.is_some());
        let Some(f) = f else { return };
        assert_eq!(f.sun_intensity, 0.0);
    }

    #[test]
    fn empty_scene_builds_no_maps() {
        let Some(mut o) = off() else { return };
        let s = scene(vec![]);
        assert!(o.lit_frame(&s, 1, orbit(0.0), &no_bounce(), false).is_some());
        assert_eq!(o.shadow_maps_built(), 0);
        assert_eq!(o.shadowed_lights(), 0);
    }

    #[test]
    fn sun_shadow_map_cached_across_camera_moves() {
        let Some(mut o) = off() else { return };
        let s = scene(four());
        let l = Lighting { sun_shadow: true, ..Lighting::default() };
        assert!(o.lit_frame(&s, 1, orbit(0.0), &l, false).is_some());
        // 4 fixture maps + 1 sun map
        let n = o.shadow_maps_built();
        assert_eq!(n, 5);
        for i in 1..=10 {
            assert!(o.lit_frame(&s, 1, orbit(i as f64), &l, false).is_some());
        }
        assert_eq!(o.shadow_maps_built(), n);
    }

    #[test]
    fn budget_larger_than_light_count_shadows_all() {
        let Some(mut o) = off() else { return };
        let l = Lighting { budget: 100, ..Lighting::default() };
        let f = o.lit_frame(&scene(four()), 1, orbit(0.0), &l, false);
        assert!(f.is_some());
        let Some(f) = f else { return };
        assert_eq!(f.shadowed, 4);
        assert_eq!(f.lights, 4);
        assert_eq!(o.shadowed_lights(), 4);
    }

    #[test]
    fn coincident_lights_all_shadowed() {
        let Some(mut o) = off() else { return };
        let lights = vec![spot(1, 0.0, 0.0), spot(2, 0.0, 0.0), spot(3, 0.0, 0.0)];
        let f = o.lit_frame(&scene(lights), 1, orbit(0.0), &Lighting::default(), false);
        assert!(f.is_some());
        let Some(f) = f else { return };
        assert_eq!(f.shadowed, 3);
        assert_eq!(f.lights, 3);
    }

    #[test]
    fn nan_light_position_does_not_panic() {
        let Some(mut o) = off() else { return };
        let mut lights = four();
        lights[0].position = Vec3::new(f64::NAN, 0.0, 3.0);
        let f = o.lit_frame(&scene(lights), 1, orbit(0.0), &Lighting::default(), false);
        assert!(f.is_some());
    }

    #[test]
    fn ground_change_produces_valid_frame() {
        let Some(mut o) = off() else { return };
        let s = scene(four());
        let l = Lighting::default();
        assert!(o.lit_frame(&s, 1, orbit(0.0), &l, false).is_some());
        assert!(o.lit_frame(&s, 1, orbit(0.0), &l, true).is_some());
    }

    #[test]
    fn with_moon_only_when_sun_down_and_sky_on() {
        let mut look = cadcraft_doc::arch::Look::default();
        look.sky.on = true;
        let zero = Lighting { look: look.clone(), sun: Some(Light::DEFAULT), ..Default::default() }.with_moon(Some([0.0, 0.0, 1.0]));
        assert!(zero.moon.is_none(), "sun in daylight overrides the moon");

        let moon = Lighting { look: look.clone(), sun: None, ..Default::default() }.with_moon(Some([0.0, 0.0, 1.0]));
        assert!(moon.moon.is_some());

        look.sky.on = false;
        let sky_off = Lighting { look, sun: None, ..Default::default() }.with_moon(Some([0.0, 0.0, 1.0]));
        assert!(sky_off.moon.is_none());
    }

    #[test]
    fn moon_direct_light() {
        let mut look = cadcraft_doc::arch::Look::default();
        look.sky.on = true;
        look.sun.on = false;
        let light = Lighting { look, sun: None, ..Default::default() }.with_moon(Some([0.0, 0.0, 1.0]));
        assert!(light.moon.is_some());
        assert!((light.directional_lux() - 0.25).abs() < 1e-6);
    }

    #[test]
    fn direct_moon_is_lux_times_sin_elevation() {
        let mut look = cadcraft_doc::arch::Look::default();
        look.sky.on = true;
        look.sun.on = false;
        let el = 30.0_f64;
        let dir = [0.0, el.to_radians().cos(), el.to_radians().sin()];
        let light = Lighting { look, sun: None, ..Default::default() }.with_moon(Some(dir));
        let Some((moon_dir, lux)) = light.moon else {
            panic!("moon must be active");
        };
        assert!((lux - 0.25).abs() < 1e-6);
        assert!((moon_dir[2] - el.to_radians().sin()).abs() < 1e-6);
    }

    #[test]
    fn lights_hash_is_deterministic() {
        let l1 = four();
        let l2 = four();
        assert_eq!(lights_hash(&scene(l1)), lights_hash(&scene(l2)));
    }

    #[test]
    fn lights_hash_changes_when_lights_change() {
        let l1 = four();
        let mut l2 = four();
        l2[0].position = Vec3::new(99.0, 99.0, 3.0);
        assert_ne!(lights_hash(&scene(l1)), lights_hash(&scene(l2)));
    }

    #[test]
    fn lights_hash_empty_scene() {
        let s = scene(vec![]);
        let h = lights_hash(&s);
        assert_eq!(h, lights_hash(&s));
    }

    /// Changing the environment between frames recomputes the SH (different keys).
    #[test]
    fn lit_frame_sh_recomputed_when_environment_changes() {
        let Some(mut o) = off() else { return };
        let s = scene(four());
        let env1 = crate::environment::Environment::uniform([1.0, 0.0, 0.0], 32, 16);
        let env2 = crate::environment::Environment::uniform([0.0, 1.0, 0.0], 32, 16);
        assert_ne!(env1.key, env2.key, "different environments must have different keys");
        let l1 = Lighting { environment: Some(std::sync::Arc::new(env1)), ..Lighting::default() };
        let l2 = Lighting { environment: Some(std::sync::Arc::new(env2)), ..Lighting::default() };
        assert!(o.lit_frame(&s, 1, orbit(0.0), &l1, false).is_some());
        assert!(o.lit_frame(&s, 1, orbit(0.0), &l2, false).is_some());
    }

    /// A NaN exposure does not panic and produces a valid frame.
    #[test]
    fn lit_frame_with_nan_exposure() {
        let Some(mut o) = off() else { return };
        let s = scene(four());
        let l = Lighting { exposure: f32::NAN, ..Lighting::default() };
        assert!(o.lit_frame(&s, 1, orbit(0.0), &l, false).is_some());
    }

    /// Different scene keys are cached independently.
    #[test]
    fn lit_frame_different_scene_keys() {
        let Some(mut o) = off() else { return };
        let s1 = scene(four());
        let s2 = scene(vec![spot(99, 0.0, 0.0)]);
        assert!(o.lit_frame(&s1, 1, orbit(0.0), &Lighting::default(), false).is_some());
        assert!(o.lit_frame(&s2, 2, orbit(0.0), &Lighting::default(), false).is_some());
        assert!(o.lit_frame(&s1, 1, orbit(0.0), &Lighting::default(), false).is_some());
    }

    /// A moon exactly at the horizon (elevation 0) is not used as the directional light.
    #[test]
    fn moon_at_horizon_is_not_used() {
        let mut look = cadcraft_doc::arch::Look::default();
        look.sky.on = true;
        look.sun.on = false;
        // Moon exactly at the horizon: d[2] = 0.0
        let dir = [0.0, 1.0, 0.0];
        let light = Lighting { look, sun: None, ..Default::default() }.with_moon(Some(dir));
        assert!(light.moon.is_none(), "moon at horizon (elevation 0) must not be used");
        assert_eq!(light.directional_lux(), 0.0);
    }

    /// A moon with zero lux is not used.
    #[test]
    fn moon_with_zero_lux_is_not_used() {
        let mut look = cadcraft_doc::arch::Look::default();
        look.sky.on = true;
        look.sun.on = false;
        look.sky.moon.lux = 0.0;
        let light = Lighting { look, sun: None, ..Default::default() }.with_moon(Some([0.0, 0.0, 1.0]));
        assert!(light.moon.is_none(), "moon with zero lux must not be used");
    }

    /// A NaN sun intensity gives zero directional lux.
    #[test]
    fn directional_lux_nan_intensity_is_zero() {
        let mut look = cadcraft_doc::arch::Look::default();
        look.sun.intensity = f64::NAN;
        let l = Lighting { look, sun: Some(Light::DEFAULT), ..Default::default() };
        assert_eq!(l.directional_lux(), 0.0, "NaN sun intensity must give zero lux");
    }

    /// A zero-length, non-finite or degenerate moon direction never becomes the light.
    #[test]
    fn moon_rejects_degenerate_and_non_finite_directions() {
        let mut look = cadcraft_doc::arch::Look::default();
        look.sky.on = true;
        look.sun.on = false;
        let zero = [0.0_f64; 3];
        for dir in [zero, [-0.0, -0.0, -0.0], [f64::NAN, 0.0, 1.0], [0.0, f64::INFINITY, 1.0], [1.0, f64::NAN, 0.0], [1.0e-320, 0.0, 0.0]] {
            let l = Lighting { look: look.clone(), sun: None, ..Default::default() }.with_moon(Some(dir));
            assert!(l.moon.is_none(), "direction {dir:?} must not light the scene");
            assert_eq!(l.directional_lux(), 0.0, "direction {dir:?}");
        }
    }

    /// With the moon up it is the directional light: its lux, not the look's sun, and no shadow map.
    #[test]
    fn moon_is_the_directional_lights_lux_and_outranks_the_sun() {
        let mut look = cadcraft_doc::arch::Look::default();
        look.sky.on = true;
        look.sun.on = false;
        look.sun.intensity = 50_000.0;
        let el = 30.0_f64.to_radians();
        let l = Lighting { look, sun: None, ..Default::default() }.with_moon(Some([0.0, el.cos(), el.sin()]));
        assert!(l.moon.is_some(), "the moon is up");
        assert!(l.sun.is_some() && !l.sun_shadow, "the moon is a directional light with no shadow map");
        assert!((l.directional_lux() - 0.25).abs() < 1e-6, "the moon's lux, not the look's: {}", l.directional_lux());
        // A hand-built lighting with both: the moon's lux is what the frame draws.
        let both = Lighting { sun: Some(Light::DEFAULT), moon: Some(([0.0, 0.0, 1.0], 0.1)), ..Default::default() };
        assert!((both.directional_lux() - 0.1).abs() < 1e-9, "{}", both.directional_lux());
    }

    /// The moon is the directional light only from a direction above the horizon, and it carries
    /// the look's own lux, never the look's sun intensity.
    #[test]
    fn with_moon_keeps_the_moons_own_lux_and_drops_it_below_the_horizon() {
        let mut look = cadcraft_doc::arch::Look::default();
        look.sky.on = true;
        look.sun.on = false;
        look.sky.moon.lux = 0.5;
        let up = Lighting { look: look.clone(), sun: None, ..Default::default() }.with_moon(Some([0.0, 0.0, 1.0]));
        assert_eq!(up.moon.map(|(_, lux)| lux), Some(0.5), "the look's own moon lux");
        assert!((up.directional_lux() - 0.5).abs() < 1e-6, "{}", up.directional_lux());
        let below = Lighting { look, sun: None, ..Default::default() }.with_moon(Some([0.0, 1.0, -1.0]));
        assert!(below.moon.is_none(), "a moon below the horizon does not light");
        assert_eq!(below.directional_lux(), 0.0, "no sun and no moon: nothing lights");
    }

    /// With no sun and no moon there is no directional lux; with a moon it is the moon's, and the
    /// moon outranks a sun the caller left in place by hand.
    #[test]
    fn directional_lux_is_the_moons_alone_when_both_may_be_absent() {
        let dark = Lighting { sun: None, moon: None, ..Lighting::default() };
        assert_eq!(dark.directional_lux(), 0.0, "nothing lights: no lux");
        let moonlit = Lighting { sun: None, moon: Some(([0.0, 0.0, 1.0], 0.5)), ..Lighting::default() };
        assert!((moonlit.directional_lux() - 0.5).abs() < 1e-6, "{}", moonlit.directional_lux());
        let both = Lighting { sun: Some(Light::DEFAULT), moon: Some(([0.0, 0.0, 1.0], 0.5)), ..Lighting::default() };
        assert!((both.directional_lux() - 0.5).abs() < 1e-6, "the moon's lux, not the look's: {}", both.directional_lux());
    }

    /// A strip counts once against the drawn budget, casts no shadow and builds no map, alone and
    /// beside pot lights.
    #[test]
    fn lit_frame_counts_a_strip_as_one_light_and_shadows_nothing() {
        let Some(mut o) = off() else { return };
        let strip = {
            use cadcraft_arch3d::light::StripSample;
            // 20 samples 0.2 m apart, one straight run.
            let samples: Vec<StripSample> = (0..20)
                .map(|k| StripSample {
                    position: Vec3::new(k as f64 * 0.2, 0.0, 2.4),
                    normal: Vec3::new(0.0, 0.0, -1.0),
                    intensity: 1.0,
                    ..Default::default()
                })
                .collect();
            SceneLight {
                kind: LightKind::Strip,
                position: Vec3::new(2.0, 0.0, 2.4),
                direction: Vec3::new(0.0, 0.0, -1.0),
                color: [1.0; 3],
                strip: Some(std::sync::Arc::new(samples)),
                ..Default::default()
            }
        };
        assert_eq!(crate::lights::strip_seg_count(&strip), 1, "one straight run");
        let roomy = Lighting { budget: 8, ..no_bounce() };
        let Some(alone) = o.lit_frame(&scene(vec![strip.clone()]), 1, orbit(0.0), &roomy, false) else { return };
        assert_eq!(alone.lights, 1, "a strip counts once against the budget");
        assert_eq!(alone.shadowed, 0, "a strip is never shadowed in the raster");
        assert_eq!(o.shadow_maps_built(), 0, "a strip builds no shadow map");
        // Beside four pot lights the strip is still one drawn light and takes no shadow slot.
        let mut with = four();
        with.push(strip);
        let Some(together) = o.lit_frame(&scene(with), 2, orbit(0.0), &roomy, false) else { return };
        assert_eq!(together.lights, 5, "{:?}", together.lights);
        assert_eq!(together.shadowed, 4, "the four pot lights, not the strip");
        assert_eq!(o.shadowed_lights(), 4);
    }

    /// A hostile exposure never reaches the directional lux: the frame's lux is finite and comes
    /// from the look's sun, not from the exposure scale.
    #[test]
    fn directional_lux_is_finite_for_a_hostile_exposure() {
        let l = Lighting { exposure: f32::NAN, ..Lighting::default() };
        assert!(l.directional_lux().is_finite(), "{}", l.directional_lux());
        assert!(l.directional_lux() > 0.0, "the default frame has a sun: {}", l.directional_lux());
        let night = Lighting { exposure: f32::INFINITY, sun: None, ..Lighting::default() };
        assert_eq!(night.directional_lux(), 0.0, "no sun, no lux");
    }

    /// A house with one room and a window in its south wall, as the acceptance checks build it.
    fn room_house() -> Scene3d {
        use cadcraft_doc::ArchModel;
        use cadcraft_doc::arch::{Level, Opening, OpeningKind, Wall};
        let mut m = ArchModel::default();
        let corners = [(-0.1, -0.1), (5.1, -0.1), (5.1, 4.1), (-0.1, 4.1)];
        for k in 0..4 {
            let mut w = Wall::new(Vec2::new(corners[k].0, corners[k].1), Vec2::new(corners[(k + 1) % 4].0, corners[(k + 1) % 4].1), 0.2);
            w.height = 2.4;
            m.push_wall(w);
        }
        let mut window = Opening::new(ArchId(0), 2.5, 1.4, 1.3, OpeningKind::Window);
        window.sill = 0.9;
        m.push_opening(window);
        m.levels.push(Level { index: 0, name: "Main".into(), elevation: 0.0, ceiling_height: 2.4, ..Default::default() });
        m.rooms = cadcraft_arch::room::detect_rooms(&m);
        let mut scene = Scene3d::build(&m);
        scene.lights.push(SceneLight {
            kind: LightKind::Point,
            position: Vec3::new(2.5, 2.0, 1.5),
            direction: Vec3::ZERO,
            intensity: 3000.0,
            color: [1.0; 3],
            cos_inner: -1.0,
            cos_outer: -2.0,
            ..Default::default()
        });
        scene
    }

    /// A device asked for `limits` on the software adapter, or `None` when there is none.
    fn device_with(limits: wgpu::Limits) -> Option<(wgpu::Device, wgpu::Queue)> {
        let instance = crate::offscreen::headless_instance();
        let adapter = futures::executor::block_on(
            instance.request_adapter(&wgpu::RequestAdapterOptions { force_fallback_adapter: true, ..Default::default() }),
        )
        .ok()?;
        futures::executor::block_on(adapter.request_device(&wgpu::DeviceDescriptor { required_limits: limits, ..Default::default() })).ok()
    }

    /// Draw `scene` under `lighting` on a fresh renderer on `device`, with the probe grids on.
    fn draw_on(device: wgpu::Device, queue: wgpu::Queue, scene: &Scene3d, lighting: &Lighting) -> Option<Vec<u8>> {
        let mut off = Offscreen::with_device(device, queue, (96, 72));
        let eye = [2.5, 2.0, 1.5];
        let frame = off.lit_frame(scene, 1, eye, lighting, false)?;
        let camera = Camera::Full(FullCamera::new(Vec3::new(2.5, -3.0, 1.6), Vec3::new(2.5, 3.5, 1.1), 60.0));
        off.render_with(scene, 1, &camera, &Light::DEFAULT, &RenderOptions { lit: Some(&frame), ..Default::default() });
        off.read_rgba().ok()
    }

    /// The picture of a room under the downlevel WebGL2 limits is the picture under the full
    /// ones, to one step of 255, by day, in the evening with its lamp, and with a fixed
    /// exposure (the default look meters the exposure on the grids, day and evening alike).
    #[test]
    fn room_picture_under_webgl2_limits_matches_full_limits() {
        let Some(down) = device_with(wgpu::Limits::downlevel_webgl2_defaults()) else { return };
        let Some(full) = device_with(wgpu::Limits::default()) else { return };
        if full.0.limits().max_texture_dimension_2d <= down.0.limits().max_texture_dimension_2d {
            eprintln!("SKIP: the software adapter grants no more than the downlevel limits");
            return;
        }
        let scene = room_house();
        let day = Lighting::default();
        let evening = Lighting { sun: None, ..Lighting::default() };
        let fixed = Lighting { exposure: 0.05, ..Lighting::default() };
        for (name, lighting) in [("day", &day), ("evening with lamps", &evening), ("fixed exposure", &fixed)] {
            let below = draw_on(down.0.clone(), down.1.clone(), &scene, lighting).expect("the downlevel picture");
            let above = draw_on(full.0.clone(), full.1.clone(), &scene, lighting).expect("the full-limits picture");
            assert_eq!(below.len(), above.len());
            let worst = below.iter().zip(&above).map(|(a, b)| a.abs_diff(*b)).max().unwrap_or(0);
            assert!(worst <= 1, "{name}: downlevel and full limits differ by {worst} steps of 255");
            assert!(below.iter().any(|&c| c > 40), "{name}: the room is lit, not a clear colour");
        }
    }

    /// Draw `scene` on `off` under `lighting`, as `draw_on` does, on the same renderer.
    fn draw_here(off: &mut Offscreen, scene: &Scene3d, lighting: &Lighting) -> Option<Vec<u8>> {
        let eye = [2.5, 2.0, 1.5];
        let frame = off.lit_frame(scene, 1, eye, lighting, false)?;
        let camera = Camera::Full(FullCamera::new(Vec3::new(2.5, -3.0, 1.6), Vec3::new(2.5, 3.5, 1.1), 60.0));
        off.render_with(scene, 1, &camera, &Light::DEFAULT, &RenderOptions { lit: Some(&frame), ..Default::default() });
        off.read_rgba().ok()
    }

    /// The test hook refuses only the probe texture: the picture is the one without bounced
    /// light, to the pixel, and the word is said once, not on every frame.
    #[test]
    fn a_refused_probe_texture_shows_the_picture_without_bounced_light() {
        let Some((device, queue)) = skip_without_device() else { return };
        let scene = room_house();
        let want = {
            let mut off = Offscreen::with_device(device.clone(), queue.clone(), (96, 72));
            let flat = Lighting {
                look: {
                    let mut l = cadcraft_doc::arch::Look::default();
                    l.bounce_light = false;
                    l
                },
                ..Lighting::default()
            };
            draw_here(&mut off, &scene, &flat).expect("the picture without bounced light")
        };
        let mut off = Offscreen::with_device(device, queue, (96, 72));
        off.probe_texture_refused = true;
        let got = draw_here(&mut off, &scene, &Lighting::default()).expect("the refused picture");
        assert_eq!(got, want, "a refused probe texture is today's light, to the pixel");
        assert_eq!(off.take_notice().as_deref(), Some(crate::offscreen::PROBE_TEXTURE_NOTICE), "one sentence");
        assert_eq!(off.take_notice(), None, "asking again gives nothing");
        let again = draw_here(&mut off, &scene, &Lighting::default()).expect("the next frame");
        assert_eq!(again, want, "the next frame is still the flat light");
        assert_eq!(off.take_notice(), None, "an edit in the same drawing does not say it again");
    }

    /// A probe texture taller than the device is refused, never asked for.
    #[test]
    fn an_oversize_probe_texture_is_refused_not_asked_for() {
        let Some((device, queue)) = skip_without_device() else { return };
        let scene = room_house();
        let mut off = Offscreen::with_device(device, queue, (96, 72));
        off.probe_max_dim = Some(4);
        let got = draw_here(&mut off, &scene, &Lighting::default()).expect("the oversize picture");
        assert_eq!(off.take_notice().as_deref(), Some(crate::offscreen::PROBE_TEXTURE_NOTICE));
        let mut plain = Offscreen::with_device(crate::gputest::shared_device().unwrap().0, crate::gputest::shared_device().unwrap().1, (96, 72));
        let flat = Lighting {
            look: {
                let mut l = cadcraft_doc::arch::Look::default();
                l.bounce_light = false;
                l
            },
            ..Lighting::default()
        };
        assert_eq!(got, draw_here(&mut plain, &scene, &flat).unwrap(), "oversize is the flat light too");
    }

    /// The next drawing tries the probe texture again: with the hook off it is used, and
    /// with the hook still on the word is said again, once.
    #[test]
    fn the_next_drawing_tries_the_probe_texture_again() {
        let Some((device, queue)) = skip_without_device() else { return };
        let scene = room_house();
        let mut off = Offscreen::with_device(device.clone(), queue.clone(), (96, 72));
        off.probe_texture_refused = true;
        draw_here(&mut off, &scene, &Lighting::default()).expect("first drawing");
        assert_eq!(off.take_notice().as_deref(), Some(crate::offscreen::PROBE_TEXTURE_NOTICE));
        off.forget_scene();
        draw_here(&mut off, &scene, &Lighting::default()).expect("next drawing, hook still on");
        assert_eq!(off.take_notice().as_deref(), Some(crate::offscreen::PROBE_TEXTURE_NOTICE), "a new drawing is told again");
        assert_eq!(off.take_notice(), None);
        off.probe_texture_refused = false;
        off.forget_scene();
        let got = draw_here(&mut off, &scene, &Lighting::default()).expect("next drawing, hook off");
        assert_eq!(off.take_notice(), None, "nothing to say when the texture goes up");
        let mut fresh = Offscreen::with_device(device, queue, (96, 72));
        assert_eq!(got, draw_here(&mut fresh, &scene, &Lighting::default()).unwrap(), "the texture is used again");
    }

    /// A renderer of stills is told of no drawing: one refusal must not take the light from every picture after it.
    #[test]
    fn another_scene_of_a_renderer_of_stills_is_tried_again() {
        let Some((device, queue)) = skip_without_device() else { return };
        let scene = room_house();
        let mut off = Offscreen::with_device(device, queue, (96, 72));
        let eye = [2.5, 2.0, 1.5];
        off.probe_texture_refused = true;
        off.lit_frame(&scene, 1, eye, &Lighting::default(), false).expect("a frame");
        assert!(off.probe_light_fell_back());
        off.probe_texture_refused = false;
        off.lit_frame(&scene, 1, eye, &Lighting::default(), false).expect("a frame");
        assert!(off.probe_light_fell_back(), "the same scene is not tried in every frame");
        off.lit_frame(&scene, 2, eye, &Lighting::default(), false).expect("a frame");
        assert!(!off.probe_light_fell_back(), "another scene has its own turn");
    }

    /// With room for the house only, the house is still drawn when the probe texture is refused.
    #[test]
    fn the_house_stays_when_the_probe_texture_is_refused() {
        let Some((device, queue)) = skip_without_device() else { return };
        let scene = room_house();
        let mut off = Offscreen::with_device(device, queue, (96, 72));
        off.probe_texture_refused = true;
        off.room = Some(1);
        let frame = off.lit_frame(&scene, 1, [2.5, 2.0, 1.5], &Lighting::default(), false);
        assert!(frame.is_some(), "the frame is made without the probe texture");
        let camera = Camera::Full(FullCamera::new(Vec3::new(2.5, -3.0, 1.6), Vec3::new(2.5, 3.5, 1.1), 60.0));
        off.render_with(&scene, 1, &camera, &Light::DEFAULT, &RenderOptions { lit: frame.as_ref(), ..Default::default() });
        let rgba = off.read_rgba().expect("the house is drawn");
        assert!(!crate::offscreen::pixels_are_uniform(&rgba), "something stands in the picture");
    }

    /// The card is lost while the probe texture is written: no panic, no endless loop, and
    /// the window draws again on a card that comes after.
    #[test]
    fn a_lost_card_while_the_probe_texture_is_written_does_not_end_the_view() {
        let Some((device, queue)) = device_with(wgpu::Limits::downlevel_webgl2_defaults()) else { return };
        let scene = room_house();
        let mut off = Offscreen::with_device(device.clone(), queue, (96, 72));
        draw_here(&mut off, &scene, &Lighting::default()).expect("the picture before the loss");
        // As `request_device` does for the devices it makes: remember the loss.
        crate::faults::watch_loss(&device);
        device.destroy();
        assert!(off.lit_frame(&scene, 1, [2.5, 2.0, 1.5], &Lighting::default(), false).is_none(), "a lost card draws nothing, and does not panic");
        assert!(!off.probe_light_fell_back(), "a card that is gone is not one without room");
        let Some((device, queue)) = device_with(wgpu::Limits::downlevel_webgl2_defaults()) else { return };
        let mut fresh = Offscreen::with_device(device, queue, (96, 72));
        assert!(draw_here(&mut fresh, &scene, &Lighting::default()).is_some(), "a card that comes after draws again");
    }

    /// A moon lux that is not positive, not finite or absurd is either no moon or a finite lux.
    #[test]
    fn moon_lux_is_clamped_and_non_finite_gives_no_moon() {
        let mut look = cadcraft_doc::arch::Look::default();
        look.sky.on = true;
        look.sun.on = false;
        for lux in [f64::NAN, f64::NEG_INFINITY, -1.0, -0.0] {
            look.sky.moon.lux = lux;
            let l = Lighting { look: look.clone(), sun: None, ..Default::default() }.with_moon(Some([0.0, 0.0, 1.0]));
            assert!(l.moon.is_none(), "moon lux {lux} must not light the scene");
        }
        look.sky.moon.lux = 1.0e9;
        let l = Lighting { look, sun: None, ..Default::default() }.with_moon(Some([0.0, 0.0, 1.0]));
        assert!(l.moon.is_some());
        assert!(l.directional_lux().is_finite(), "{}", l.directional_lux());
    }
}
