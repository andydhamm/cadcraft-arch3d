//! 3D viewport rendering with wgpu — the only crate allowed to use GPU dependencies.
//!
//! Provides:
//! - [`camera`]: orbit camera with view/projection matrices.
//! - [`pipeline`]: GPU mesh upload and render pipeline setup.
//! - [`offscreen`]: offscreen wgpu renderer for headless PNG export.
//! - [`pathtrace`]: the path-traced Finalize Render (phase 11).

#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::unimplemented, clippy::todo, clippy::unreachable)]
#![forbid(unsafe_code)]

pub mod adapter;
pub mod backdrop;
pub mod camera;
pub mod drawing;
pub mod edges;
pub mod environment;
pub mod exposure;
pub mod faults;
pub mod film;
pub mod final_render;
pub mod frame_look;
pub mod indoors;
mod lawn;
#[cfg(test)]
mod lawn_tests;
pub mod lens;
pub mod light;
pub mod lights;
pub mod lit;
pub mod lit_frame;
pub mod look;
#[cfg(test)]
mod material_maps_tests;
pub mod offscreen;
pub mod pathtrace;
pub mod picture_sun;
pub mod probes;
pub mod pipeline;
pub mod settle;
pub mod sh;
pub mod shader_registry;
pub mod shadow;
pub mod shadow_atlas;
mod sky_map;
mod slabs;
pub(crate) mod texels;
pub mod textures;
#[cfg(test)]
mod too_big_tests;
pub mod types;
pub mod tza;
pub mod unet;
pub mod warp;

#[cfg(test)]
mod copies_tests;
#[cfg(test)]
mod drawing_tests;
#[cfg(test)]
pub(crate) mod gputest;
#[cfg(test)]
mod raster_look_tests;
#[cfg(test)]
mod settle_tests;

#[cfg(test)]
mod tests {
    #[test]
    fn crate_root_denies_unwrap_and_panic() {
        let src = include_str!("lib.rs");
        assert!(src.contains("deny(clippy::unwrap_used"), "missing deny(clippy::unwrap_used)");
        assert!(src.contains("forbid(unsafe_code)"), "missing forbid(unsafe_code)");
    }
}

pub use camera::{Camera, Orbit, projected_bounds, projected_scene_bounds};
pub use drawing::Inks;
pub use environment::{Environment, environment_for};
pub use final_render::{FinalRender, FinalStatus, finish_raster, render_final};
pub use light::Light;
pub use lit_frame::Lighting;
pub use offscreen::{Offscreen, RenderOptions, Style, headless_png, render_png, render_png_with};
pub use pipeline::{Draw, GpuMeshes, material_albedo, upload};
pub use types::{ArchId, Bounds3, Mesh, Scene3d};
pub use tza::{Model, ModelChoice, Tensor, half_to_f32, info, model, parse};

/// Errors returned by the render3d crate.
#[derive(Debug, thiserror::Error)]
pub enum Render3dError {
    /// No GPU adapter is available (headless / CI).
    #[error("no GPU adapter available")]
    NoAdapter,

    /// A low-level wgpu operation failed.
    #[error("wgpu error: {0}")]
    Wgpu(String),

    /// A buffer or other resource allocation failed.
    #[error("buffer allocation failed: {0}")]
    Buffer(String),

    /// The picture could not be made: a sentence for the user (a scene that does not fit, a device
    /// that ran out of memory or was lost).
    #[error("{0}")]
    Failed(String),
}
