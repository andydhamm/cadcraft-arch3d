//! One registry of every shader the 3D view uses.
//!
//! Each shader is composed here from its parts, exactly as the pipeline that uses it needs it, and
//! [`module`] is the only place in `render3d` and the 3D pane that compiles WGSL. A test in
//! `ui-egui` (`webgl2_shaders`) walks [`all`] and translates every vertex and fragment entry point
//! to GLSL ES 3.00, so a shader added anywhere else cannot reach the GPU unseen by it.

/// A shader of the 3D view: its label, the WGSL it is built from and its entry points by stage.
pub struct PipelineShader {
    /// The registry name: the argument of [`find`] and [`module`].
    pub label: &'static str,
    /// The composed WGSL source (empty when its parts cannot be put together).
    pub source: fn() -> String,
    /// Names of the vertex entry points.
    pub vertex: &'static [&'static str],
    /// Names of the fragment entry points.
    pub fragment: &'static [&'static str],
    /// Names of the compute entry points.
    pub compute: &'static [&'static str],
}

fn mesh_source() -> String {
    crate::pipeline::SHADER.to_string()
}

fn mesh_shadow_source() -> String {
    crate::shadow::mesh_shadow_source().unwrap_or_default()
}

fn lit_mesh_source() -> String {
    crate::lit::lit_shader_source().unwrap_or_default()
}

fn shadow_depth_source() -> String {
    crate::shadow::DEPTH_SHADER.to_string()
}

fn shadow_depth_clip_source() -> String {
    crate::shadow::DEPTH_CLIP_SHADER.to_string()
}

fn backdrop_source() -> String {
    format!("{}\n{}", crate::exposure::TONEMAP_WGSL, crate::backdrop::SHADER)
}

fn line_source() -> String {
    crate::edges::SHADER.to_string()
}

fn warp_source() -> String {
    crate::warp::SHADER.to_string()
}

/// Samples the offscreen colour target into the pane's rectangle: `fs_linear` for an sRGB window,
/// `fs_encode` (which sRGB-encodes) for any other.
const BLIT_WGSL: &str = r#"
@group(0) @binding(0) var image: texture_2d<f32>;
@group(0) @binding(1) var image_sampler: sampler;
struct V { @builtin(position) pos: vec4<f32>, @location(0) uv: vec2<f32> };
@vertex fn vs(@builtin(vertex_index) i: u32) -> V {
    let x = f32((i << 1u) & 2u);
    let y = f32(i & 2u);
    var o: V;
    o.pos = vec4<f32>(x * 2.0 - 1.0, 1.0 - y * 2.0, 0.0, 1.0);
    o.uv = vec2<f32>(x, y);
    return o;
}
@fragment fn fs_linear(v: V) -> @location(0) vec4<f32> {
    return vec4<f32>(textureSample(image, image_sampler, v.uv).rgb, 1.0);
}
fn encode(c: f32) -> f32 {
    if (c <= 0.0031308) { return 12.92 * c; }
    return 1.055 * pow(c, 1.0 / 2.4) - 0.055;
}
@fragment fn fs_encode(v: V) -> @location(0) vec4<f32> {
    let c = textureSample(image, image_sampler, v.uv).rgb;
    return vec4<f32>(encode(c.r), encode(c.g), encode(c.b), 1.0);
}
"#;

fn blit_source() -> String {
    BLIT_WGSL.to_string()
}

fn pt_kernel_source() -> String {
    crate::pathtrace::shaders::kernel_source()
}

fn pt_rq_kernel_source() -> String {
    crate::pathtrace::shaders::rq_kernel_source()
}

fn pt_resolve_source() -> String {
    crate::pathtrace::shaders::RESOLVE_WGSL.to_string()
}

fn pt_denoise_source() -> String {
    crate::pathtrace::shaders::DENOISE_WGSL.to_string()
}

fn unet_source() -> String {
    include_str!("shaders/pt/unet.wgsl").to_string()
}

static SHADERS: &[PipelineShader] = &[
    PipelineShader { label: "mesh", source: mesh_source, vertex: &["vs"], fragment: &["fs"], compute: &[] },
    PipelineShader { label: "mesh-shadow", source: mesh_shadow_source, vertex: &["vs"], fragment: &["fs"], compute: &[] },
    PipelineShader { label: "lit-mesh", source: lit_mesh_source, vertex: &["vs"], fragment: &["fs"], compute: &[] },
    PipelineShader { label: "shadow-depth", source: shadow_depth_source, vertex: &["vs"], fragment: &[], compute: &[] },
    PipelineShader { label: "shadow-depth-clip", source: shadow_depth_clip_source, vertex: &["vs"], fragment: &["fs"], compute: &[] },
    PipelineShader { label: "backdrop", source: backdrop_source, vertex: &["vs"], fragment: &["fs"], compute: &[] },
    PipelineShader { label: "line", source: line_source, vertex: &["vs"], fragment: &["fs"], compute: &[] },
    PipelineShader { label: "warp", source: warp_source, vertex: &["vs_main"], fragment: &["fs_main"], compute: &[] },
    PipelineShader { label: "blit", source: blit_source, vertex: &["vs"], fragment: &["fs_linear", "fs_encode"], compute: &[] },
    PipelineShader {
        label: "pt-kernel",
        source: pt_kernel_source,
        vertex: &[],
        fragment: &[],
        compute: &["trace_main", "irradiance_main", "traverse_test_main"],
    },
    PipelineShader {
        label: "pt-rq-kernel",
        source: pt_rq_kernel_source,
        vertex: &[],
        fragment: &[],
        compute: &["trace_main", "irradiance_main", "traverse_test_main"],
    },
    PipelineShader { label: "pt-resolve", source: pt_resolve_source, vertex: &[], fragment: &[], compute: &["resolve_main"] },
    PipelineShader { label: "pt-denoise", source: pt_denoise_source, vertex: &[], fragment: &[], compute: &["atrous_main"] },
    PipelineShader { label: "unet", source: unet_source, vertex: &[], fragment: &[], compute: &["conv_main", "pool_main", "upsample_main"] },
];

/// Every shader of the 3D view.
pub fn all() -> &'static [PipelineShader] {
    SHADERS
}

/// The shader called `label`, if there is one.
pub fn find(label: &str) -> Option<&'static PipelineShader> {
    SHADERS.iter().find(|s| s.label == label)
}

/// Compile the shader `label` on `device`; `None` when there is no such shader or its parts cannot
/// be put together. The only call of `create_shader_module` in the 3D view.
pub fn module(device: &wgpu::Device, label: &str) -> Option<wgpu::ShaderModule> {
    let shader = find(label)?;
    let source = (shader.source)();
    if source.is_empty() {
        return None;
    }
    Some(device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some(shader.label), source: wgpu::ShaderSource::Wgsl(source.into()) }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels_are_unique_and_found() {
        for s in all() {
            assert_eq!(all().iter().filter(|o| o.label == s.label).count(), 1, "{}", s.label);
            assert!(find(s.label).is_some());
            assert!(!(s.source)().is_empty(), "{}", s.label);
        }
        assert!(find("no such shader").is_none());
    }
}
