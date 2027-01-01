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

fn shadow_depth_holes_source() -> String {
    crate::shadow::DEPTH_HOLES_SHADER.to_string()
}

fn backdrop_source() -> String {
    format!("{}\n{}", crate::exposure::TONEMAP_WGSL, crate::backdrop::SHADER)
}

fn line_source() -> String {
    crate::edges::SHADER.to_string()
}

fn drawing_source() -> String {
    crate::drawing::source().unwrap_or_default()
}

fn drawing_geometry_source() -> String {
    crate::drawing::geometry_source().unwrap_or_default()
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
    PipelineShader { label: "shadow-depth-holes", source: shadow_depth_holes_source, vertex: &["vs"], fragment: &["fs"], compute: &[] },
    PipelineShader { label: "backdrop", source: backdrop_source, vertex: &["vs"], fragment: &["fs"], compute: &[] },
    PipelineShader { label: "line", source: line_source, vertex: &["vs"], fragment: &["fs"], compute: &[] },
    PipelineShader { label: "warp", source: warp_source, vertex: &["vs_main"], fragment: &["fs_main"], compute: &[] },
    PipelineShader {
        label: "drawing-geometry",
        source: drawing_geometry_source,
        vertex: &["vs", "vs_sod"],
        fragment: &["fs_geometry", "fs_glass", "fs_sod"],
        compute: &[],
    },
    PipelineShader {
        label: "drawing",
        source: drawing_source,
        vertex: &["vs"],
        fragment: &[
            "fs_gather",
            "fs_ink",
            "fs_trace",
            "fs_busy",
            "fs_meter",
            "fs_mow",
            "fs_turf",
            "fs_wash",
            "fs_spread",
            "fs_line",
            "fs_vector",
            "fs_watercolor",
            "fs_duotone",
        ],
        compute: &[],
    },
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
/// be put together. The only call of `create_shader_module` in the 3D view, but for the tests' own below.
pub fn module(device: &wgpu::Device, label: &str) -> Option<wgpu::ShaderModule> {
    let shader = find(label)?;
    let source = (shader.source)();
    if source.is_empty() {
        return None;
    }
    Some(device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some(shader.label), source: wgpu::ShaderSource::Wgsl(source.into()) }))
}

/// The module of a test that runs a part of a registered shader by itself.
#[cfg(test)]
pub(crate) fn of_a_test(device: &wgpu::Device, source: String) -> wgpu::ShaderModule {
    device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("test"), source: wgpu::ShaderSource::Wgsl(source.into()) })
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

    /// The labels the spec pins. Every entry the WebGL2 test judges (one with a vertex or fragment
    /// entry point) must be one of them, so a new raster shader is a deliberate act.
    #[test]
    fn the_pinned_raster_labels_are_the_registered_ones() {
        const RASTER: [&str; 12] = [
            "mesh",
            "mesh-shadow",
            "lit-mesh",
            "shadow-depth",
            "shadow-depth-clip",
            "shadow-depth-holes",
            "backdrop",
            "line",
            "warp",
            "drawing-geometry",
            "drawing",
            "blit",
        ];
        for label in RASTER {
            let s = find(label).unwrap_or_else(|| panic!("{label} is not registered"));
            assert!(!(s.vertex.is_empty() && s.fragment.is_empty()), "{label} has no raster entry point");
        }
        for s in all() {
            if !s.vertex.is_empty() || !s.fragment.is_empty() {
                assert!(RASTER.contains(&s.label), "{} is a new raster shader: pin it in the test", s.label);
            }
        }
    }

    /// The `blit` source moved out of the pane: both of its entry points stay registered.
    #[test]
    fn blit_keeps_both_of_its_entry_points() {
        let s = find("blit").expect("blit");
        assert_eq!(s.vertex, ["vs"], "{:?}", s.vertex);
        assert_eq!(s.fragment, ["fs_linear", "fs_encode"], "{:?}", s.fragment);
    }

    /// Every entry point a pipeline names must be defined in the composed source, in exactly one
    /// stage: a renamed or mistyped entry point is a pipeline that cannot be built.
    #[test]
    fn every_declared_entry_point_exists_in_the_source() {
        for s in all() {
            let source = (s.source)();
            let mut all_names: Vec<&'static str> = Vec::new();
            all_names.extend_from_slice(s.vertex);
            all_names.extend_from_slice(s.fragment);
            all_names.extend_from_slice(s.compute);
            assert_eq!(all_names.len(), all_names.iter().collect::<std::collections::BTreeSet<_>>().len(), "{} repeats an entry point", s.label);
            for name in all_names {
                assert!(source.contains(&format!("fn {name}")), "{}: {} is declared but not defined", s.label, name);
            }
        }
    }

    /// A source function is a pure composition of the parts it reads: the same shader twice is the
    /// same shader, so a cache key taken from it is stable.
    #[test]
    fn sources_are_reproducible() {
        for s in all() {
            assert_eq!((s.source)(), (s.source)(), "{} composes differently twice", s.label);
        }
    }

    /// `find` is exact: an empty, partial or differently cased label finds nothing.
    #[test]
    fn find_is_exact() {
        assert!(find("").is_none());
        assert!(find("MESH").is_none());
        assert!(find("mesh ").is_none());
        assert!(find("shad").is_none());
        assert!(find("mesh").is_some());
    }

    /// A pipeline is built for one set of stages: the WebGL2 test reads an entry with no vertex and
    /// no fragment entry point as compute only and never judges its compute kernels, so an entry
    /// that also claims raster entry points would hide them from it. Every entry declares at least
    /// one entry point, and no entry mixes the two.
    #[test]
    fn no_shader_mixes_raster_and_compute_entry_points() {
        for s in all() {
            let raster = !s.vertex.is_empty() || !s.fragment.is_empty();
            if raster {
                assert!(s.compute.is_empty(), "{} mixes raster and compute entry points", s.label);
            }
            assert!(!(s.vertex.is_empty() && s.fragment.is_empty() && s.compute.is_empty()), "{} declares no entry point", s.label);
        }
    }

    /// Every declared entry point is a non-empty identifier with no separator: a pipeline names it
    /// verbatim, so a name with a space, a comma or an empty string could not be built.
    #[test]
    fn every_entry_point_name_is_a_plain_identifier() {
        for s in all() {
            for name in s.vertex.iter().chain(s.fragment).chain(s.compute) {
                assert!(!name.is_empty(), "{} declares an empty entry point", s.label);
                assert!(
                    name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_'),
                    "{} declares the entry point {name:?}, which is not an identifier",
                    s.label
                );
            }
        }
    }

    /// One name per stage: an entry point is picked by name and by stage, so the same name in two
    /// stages of one shader would build whichever the pipeline asked for last and hide the other.
    #[test]
    fn no_entry_point_is_used_twice_in_one_shader() {
        for s in all() {
            let names: Vec<&str> = s.vertex.iter().chain(s.fragment).chain(s.compute).copied().collect();
            let mut sorted = names.clone();
            sorted.sort_unstable();
            let unique = sorted.iter().copied().collect::<std::collections::BTreeSet<_>>().len();
            assert_eq!(unique, names.len(), "{} repeats an entry point across its stages: {names:?}", s.label);
        }
    }

    /// Every registered entry point lives in its own composed source, and the composed source is
    /// the same every time: a cache key taken from it, and a pipeline's entry point, are stable.
    #[test]
    fn every_composed_source_defines_its_entries_and_is_stable() {
        for s in all() {
            let first = (s.source)();
            assert!(!first.trim().is_empty(), "{} composes an empty source", s.label);
            assert_eq!(first, (s.source)(), "{} composes differently twice", s.label);
            let names: Vec<&str> = s.vertex.iter().chain(s.fragment).chain(s.compute).copied().collect();
            for name in names {
                // A definition is `fn <name>(`: the stage attribute may share the line, and a longer
                // name (`vs_main`) is not the shorter one (`vs`).
                let defined = first.matches(&format!("fn {name}(")).count();
                assert_eq!(defined, 1, "{}: {} is defined {defined} times", s.label, name);
            }
        }
    }

    /// Every composed source is plain text and never the empty string a part that could not be
    /// read would give (`unwrap_or_default`): a shader whose parts are gone is a visible failure.
    #[test]
    fn every_composed_source_is_plain_text_and_not_empty() {
        for s in all() {
            let source = (s.source)();
            assert!(!source.is_empty(), "{} composes an empty source", s.label);
            assert!(!source.contains('\0'), "{} composes a source with a NUL byte", s.label);
        }
    }

    /// [`find`] returns exactly the entry it names, for every registered label: a pipeline asks for
    /// a label and always gets the shader the registry lists under it, source and entry points alike.
    #[test]
    fn find_returns_the_entry_it_names_for_every_registered_label() {
        for s in all() {
            let found = find(s.label).expect("a registered label is found");
            assert_eq!(found.label, s.label);
            assert_eq!((found.source)(), (s.source)(), "{} composes differently through find", s.label);
            assert_eq!(found.vertex, s.vertex, "{} differs by vertex entries through find", s.label);
            assert_eq!(found.fragment, s.fragment, "{} differs by fragment entries through find", s.label);
            assert_eq!(found.compute, s.compute, "{} differs by compute entries through find", s.label);
        }
    }
}
