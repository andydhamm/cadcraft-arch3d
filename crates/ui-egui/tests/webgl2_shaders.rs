//! Every shader of the 3D view translates to GLSL ES 3.00, the language WebGL2 compiles.
//!
//! The registry (`cadcraft_render3d::shader_registry`) holds every shader the view builds a module
//! from, and its `module` is the only place that compiles WGSL, so a shader this test does not see
//! cannot reach the GPU. The options are the ones wgpu-hal uses for WebGL2.

use cadcraft_render3d::shader_registry::{self, PipelineShader};
use naga::back::glsl;

/// Entries that do not translate yet; each must fail here (else take it off the list). The segment
/// p29-webgl2-shadow-compare empties it.
const KNOWN_BROKEN: &[&str] = &["mesh-shadow", "lit-mesh"];

/// A failure: the entry point (or stage of parsing) and naga's message.
type Failure = (String, String);

/// Parse and validate `source`, then write GLSL ES 3.00 (WebGL2) for each `(stage, entry point)`.
fn translate(source: &str, entries: &[(naga::ShaderStage, &str)], capabilities: naga::valid::Capabilities) -> Vec<Failure> {
    let module = match naga::front::wgsl::parse_str(source) {
        Ok(m) => m,
        Err(e) => return vec![("parse".into(), e.emit_to_string(source))],
    };
    let info = match naga::valid::Validator::new(naga::valid::ValidationFlags::all(), capabilities).validate(&module) {
        Ok(i) => i,
        Err(e) => return vec![("validate".into(), e.emit_to_string(source))],
    };
    let options = glsl::Options {
        version: glsl::Version::Embedded { version: 300, is_webgl: true },
        writer_flags: glsl::WriterFlags::ADJUST_COORDINATE_SPACE | glsl::WriterFlags::FORCE_POINT_SIZE,
        ..Default::default()
    };
    let mut failures = Vec::new();
    for &(shader_stage, entry) in entries {
        let pipeline = glsl::PipelineOptions { shader_stage, entry_point: entry.into(), multiview: None };
        let mut out = String::new();
        let written = glsl::Writer::new(&mut out, &module, &info, &options, &pipeline, naga::proc::BoundsCheckPolicies::default())
            .and_then(|mut w| w.write().map(|_| ()));
        if let Err(e) = written {
            failures.push((entry.to_string(), e.to_string()));
        }
    }
    failures
}

/// The vertex and fragment entry points of `shader`.
fn render_entries(shader: &PipelineShader) -> Vec<(naga::ShaderStage, &'static str)> {
    let vertex = shader.vertex.iter().map(|e| (naga::ShaderStage::Vertex, *e));
    let fragment = shader.fragment.iter().map(|e| (naga::ShaderStage::Fragment, *e));
    vertex.chain(fragment).collect()
}

#[test]
fn every_webgl2_shader_translates_to_glsl_es_300() {
    let mut problems = Vec::new();
    for shader in shader_registry::all() {
        let entries = render_entries(shader);
        let compute_only = entries.is_empty();
        // A compute shader is never built for WebGL2 (it has no compute stage): it must still parse
        // and validate, with every capability its kernels ask for.
        let capabilities = if compute_only { naga::valid::Capabilities::all() } else { naga::valid::Capabilities::empty() };
        let failures = translate(&(shader.source)(), &entries, capabilities);
        let broken = KNOWN_BROKEN.contains(&shader.label);
        match (failures.is_empty(), broken) {
            (true, false) if compute_only => println!("webgl2 shader {}: compute only", shader.label),
            (true, false) => println!("webgl2 shader {}: ok", shader.label),
            (false, true) => println!("webgl2 shader {}: known broken", shader.label),
            (true, true) => problems.push(format!("{}: translates now; take it off KNOWN_BROKEN", shader.label)),
            (false, false) => {
                for (entry, message) in failures {
                    problems.push(format!("{} / {entry}: {message}", shader.label));
                }
            }
        }
    }
    for broken in KNOWN_BROKEN {
        if shader_registry::find(broken).is_none() {
            problems.push(format!("{broken}: on KNOWN_BROKEN but not in the registry"));
        }
    }
    assert!(problems.is_empty(), "WebGL2 translation failed:\n{}", problems.join("\n"));
}

#[test]
fn a_depth_texture_load_does_not_translate() {
    let source = "
@group(0) @binding(0) var depth: texture_depth_2d_array;
@fragment fn fs(@builtin(position) p: vec4<f32>) -> @location(0) vec4<f32> {
    let d = textureLoad(depth, vec2<i32>(p.xy), 0, 0);
    return vec4<f32>(d, d, d, 1.0);
}
";
    let failures = translate(source, &[(naga::ShaderStage::Fragment, "fs")], naga::valid::Capabilities::empty());
    assert!(!failures.is_empty(), "textureLoad on a depth texture must fail the WebGL2 translation");
}

#[test]
fn only_compute_shaders_are_skipped() {
    for shader in shader_registry::all() {
        if render_entries(shader).is_empty() {
            assert!(!shader.compute.is_empty(), "{} has no vertex, fragment or compute entry point", shader.label);
        }
    }
}
