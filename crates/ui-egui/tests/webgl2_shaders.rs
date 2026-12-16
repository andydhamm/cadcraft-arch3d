//! Every shader of the 3D view translates to GLSL ES 3.00, the language WebGL2 compiles.
//!
//! The registry (`cadcraft_render3d::shader_registry`) holds every shader the view builds a module
//! from, and its `module` is the only place that compiles WGSL, so a shader this test does not see
//! cannot reach the GPU. The options are the ones wgpu-hal uses for WebGL2.

use cadcraft_render3d::shader_registry::{self, PipelineShader};
use naga::back::glsl;

/// Entries that do not translate yet; each must fail here (else take it off the list).
const KNOWN_BROKEN: &[&str] = &[];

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

/// Whether `source` calls `textureLoad` on the depth texture named `name`: a name the source does
/// not declare as a depth texture loads nothing, and a name that is a prefix of another (`depth`
/// and `depth_array`) matches only its own calls.
fn loads_depth_texture(source: &str, name: &str) -> bool {
    if !depth_texture_names(source).iter().any(|n| n == name) {
        return false;
    }
    let call = format!("textureLoad({name}");
    let mut rest = source;
    while let Some(i) = rest.find(&call) {
        let after = &rest[i + call.len()..];
        if !after.chars().next().is_some_and(|c| c.is_alphanumeric() || c == '_') {
            return true;
        }
        rest = &rest[i + 1..];
    }
    false
}

/// Every variable of `source` declared as a depth texture, by name (no repeats).
fn depth_texture_names(source: &str) -> Vec<String> {
    let mut names = Vec::new();
    for line in source.lines() {
        // `… var <name>: texture_depth_2d[_array]…;`
        let Some(rest) = line.split_once("var ").map(|(_, r)| r) else { continue };
        let Some((name, ty)) = rest.split_once(':') else { continue };
        let ty = ty.split(';').next().unwrap_or_default().trim();
        if ty.starts_with("texture_depth_2d") {
            let name = name.trim().to_string();
            if !name.is_empty() && !names.contains(&name) {
                names.push(name);
            }
        }
    }
    names.sort();
    names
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

/// GLSL ES 3.00 has no `textureLoad` on a depth texture, so no shader the WebGL2 view builds
/// (vertex or fragment) may load one. Compute kernels stay native-only behind
/// `DownlevelFlags::COMPUTE_SHADERS` and are not judged here.
#[test]
fn raster_shaders_never_load_a_depth_texture() {
    let mut problems = Vec::new();
    for shader in shader_registry::all() {
        if render_entries(shader).is_empty() {
            continue;
        }
        let source = (shader.source)();
        for name in depth_texture_names(&source) {
            if loads_depth_texture(&source, &name) {
                problems.push(format!("{}: {name} is a depth texture and is loaded", shader.label));
            }
        }
    }
    assert!(problems.is_empty(), "WebGL2 shaders must read depth textures by comparison:\n{}", problems.join("\n"));
}

/// A depth texture whose name is a prefix of another is judged by its own calls only: loading the
/// longer one is not a fault of the shorter, and loading the shorter one is a fault.
#[test]
fn a_prefix_named_depth_texture_is_judged_by_its_own_calls() {
    let source = "
@group(0) @binding(0) var depth: texture_depth_2d;
@group(0) @binding(1) var depth_array: texture_depth_2d_array;
@fragment fn fs(p: vec4<f32>) -> @location(0) vec4<f32> {
    let a = textureLoad(depth_array, vec2<i32>(p.xy), 0, 0);
    return vec4<f32>(a, a, a, 1.0);
}
";
    assert!(loads_depth_texture(source, "depth_array"), "the longer name is loaded");
    assert!(!loads_depth_texture(source, "depth"), "the shorter name is never loaded");
    let loaded = source.replace("textureLoad(depth_array", "textureLoad(depth");
    assert!(loads_depth_texture(&loaded, "depth"), "the shorter name is loaded");
    assert!(!loads_depth_texture(&loaded, "depth_array"), "the longer name is not loaded any more");
    assert!(!loads_depth_texture("", "depth"), "an empty source loads nothing");
}

/// Degenerate input: an empty source holds no module and no entry point, so it cannot translate.
/// Naga parses and validates the empty module, and it is the writer that reports the stage's entry
/// point as missing — so the failure names the entry point, not the parse.
#[test]
fn an_empty_source_does_not_translate() {
    let failures = translate("", &[(naga::ShaderStage::Vertex, "vs")], naga::valid::Capabilities::empty());
    assert!(!failures.is_empty(), "an empty source must fail");
    assert_eq!(failures[0].0, "vs", "{failures:?}");
    // A source that is not WGSL at all does fail the parse, and is named as such.
    let junk = translate("this is not wgsl at all {", &[(naga::ShaderStage::Vertex, "vs")], naga::valid::Capabilities::empty());
    assert!(!junk.is_empty(), "a syntax error must fail");
    assert_eq!(junk[0].0, "parse", "{junk:?}");
}

/// The blit shader is composed in `render3d` from the pane's inline source: both of its entry
/// points must be registered and both must translate (an sRGB window and any other).
#[test]
fn the_blit_entries_are_registered_and_translate() {
    let shader = shader_registry::find("blit").expect("the blit shader");
    assert_eq!(shader.vertex, ["vs"], "{:?}", shader.vertex);
    assert_eq!(shader.fragment, ["fs_linear", "fs_encode"], "{:?}", shader.fragment);
    let failures = translate(&(shader.source)(), &render_entries(shader), naga::valid::Capabilities::empty());
    assert!(failures.is_empty(), "both blit entries must translate: {failures:?}");
}

/// The two entries that read a shadow map (the shadowed mesh and the lit mesh) must read every
/// depth texture they declare through `textureSampleCompareLevel`.
#[test]
fn the_shadow_readers_read_by_comparison() {
    let mut problems = Vec::new();
    for label in ["mesh-shadow", "lit-mesh"] {
        match shader_registry::find(label) {
            None => problems.push(format!("{label}: not in the registry")),
            Some(shader) => {
                let source = (shader.source)();
                let names = depth_texture_names(&source);
                if names.is_empty() {
                    problems.push(format!("{}: declares no depth texture", shader.label));
                    continue;
                }
                if !source.contains("textureSampleCompareLevel") {
                    problems.push(format!("{}: no textureSampleCompareLevel", shader.label));
                }
                if !source.contains("sampler_comparison") {
                    problems.push(format!("{}: no sampler_comparison", shader.label));
                }
                for name in names {
                    if !source.contains(&format!("textureSampleCompareLevel({name}")) {
                        problems.push(format!("{}: {name} is never sampled by comparison", shader.label));
                    }
                }
            }
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

/// The pattern the lit pipelines use, on a layered depth texture: it must translate to GLSL ES
/// 3.00, and a depth texture with a plain (non-comparison) sampler must not.
#[test]
fn a_layered_depth_texture_is_sampled_by_comparison_in_glsl_es_300() {
    // A layered depth texture takes five arguments: uv, array layer and the reference depth
    // (what `lit.wgsl` does).
    let ok = "
@group(0) @binding(0) var atlas: texture_depth_2d_array;
@group(0) @binding(1) var atlas_cmp: sampler_comparison;
@fragment fn fs() -> @location(0) vec4<f32> {
    let d = textureSampleCompareLevel(atlas, atlas_cmp, vec2<f32>(0.5), 0, 0.5);
    return vec4<f32>(d, d, d, 1.0);
}
";
    let failures = translate(ok, &[(naga::ShaderStage::Fragment, "fs")], naga::valid::Capabilities::empty());
    assert!(failures.is_empty(), "the comparison pattern the lit pipelines use must translate: {failures:?}");

    let plain_sampler = "
@group(0) @binding(0) var atlas: texture_depth_2d_array;
@group(0) @binding(1) var atlas_s: sampler;
@fragment fn fs() -> @location(0) vec4<f32> {
    let d = textureSample(atlas, atlas_s, vec2<f32>(0.5));
    return vec4<f32>(d, d, d, 1.0);
}
";
    let failures = translate(plain_sampler, &[(naga::ShaderStage::Fragment, "fs")], naga::valid::Capabilities::empty());
    assert!(!failures.is_empty(), "a depth texture with a plain sampler must not translate to GLSL ES 3.00");
}

/// The GLSL ES 3.00 pieces of `source`, one per entry, or the first failure. Same options as
/// [`translate`], so a test can judge the written text as well as its absence.
fn glsl_pieces(source: &str, entries: &[(naga::ShaderStage, &str)]) -> Result<Vec<String>, Failure> {
    let module = naga::front::wgsl::parse_str(source).map_err(|e| ("parse".into(), e.emit_to_string(source)))?;
    let info = naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::empty())
        .validate(&module)
        .map_err(|e| ("validate".into(), e.emit_to_string(source)))?;
    let options = glsl::Options {
        version: glsl::Version::Embedded { version: 300, is_webgl: true },
        writer_flags: glsl::WriterFlags::ADJUST_COORDINATE_SPACE | glsl::WriterFlags::FORCE_POINT_SIZE,
        ..Default::default()
    };
    let mut out = Vec::new();
    for &(shader_stage, entry) in entries {
        let mut written = String::new();
        glsl::Writer::new(
            &mut written,
            &module,
            &info,
            &options,
            &glsl::PipelineOptions { shader_stage, entry_point: entry.into(), multiview: None },
            naga::proc::BoundsCheckPolicies::default(),
        )
        .map_err(|e| (entry.to_string(), e.to_string()))?
        .write()
        .map_err(|e| (entry.to_string(), e.to_string()))?;
        out.push(written);
    }
    Ok(out)
}

/// The control the depth tests depend on: a `textureLoad` on a *regular* texture is legal GLSL ES
/// 3.00. Without it a harness that rejected every load would pass the depth cases for the wrong
/// reason.
#[test]
fn a_texture_load_on_a_regular_texture_translates() {
    let source = "
@group(0) @binding(0) var image: texture_2d<f32>;
@fragment fn fs(@builtin(position) p: vec4<f32>) -> @location(0) vec4<f32> {
    let c = textureLoad(image, vec2<i32>(p.xy), 0);
    return vec4<f32>(c.rgb, 1.0);
}
";
    assert!(!loads_depth_texture(source, "image"), "the helper reads a regular texture as not depth");
    let failures = translate(source, &[(naga::ShaderStage::Fragment, "fs")], naga::valid::Capabilities::empty());
    assert!(failures.is_empty(), "a regular texture load must translate: {failures:?}");
}

/// Degenerate variant of the pinned fault: the fault is the *depth* texture, not the array layer, so
/// a single-layer depth texture read by `textureLoad` fails the same translation.
#[test]
fn a_single_layer_depth_texture_load_does_not_translate() {
    let source = "
@group(0) @binding(0) var depth: texture_depth_2d;
@fragment fn fs(@builtin(position) p: vec4<f32>) -> @location(0) vec4<f32> {
    let d = textureLoad(depth, vec2<i32>(p.xy), 0);
    return vec4<f32>(d, d, d, 1.0);
}
";
    assert!(loads_depth_texture(source, "depth"), "the depth texture is read");
    let failures = translate(source, &[(naga::ShaderStage::Fragment, "fs")], naga::valid::Capabilities::empty());
    assert!(!failures.is_empty(), "a single-layer depth texture load must fail the WebGL2 translation");
}

/// Round trip: every registered raster shader's GLSL is written identically twice (a shader is a
/// pure composition of its parts), and each piece is a `#version`-led GLSL ES 3.00 unit.
#[test]
fn every_raster_shader_writes_version_300_es_glsl_twice() {
    for shader in shader_registry::all() {
        let entries = render_entries(shader);
        if entries.is_empty() {
            continue;
        }
        let source = (shader.source)();
        let first = glsl_pieces(&source, &entries);
        assert!(first.is_ok(), "{} does not translate: {:?}", shader.label, first.err());
        let again = glsl_pieces(&source, &entries).expect("the same source translates twice");
        assert_eq!(first.expect("written"), again, "{} writes different GLSL twice", shader.label);
        assert_eq!(again.len(), entries.len(), "{}: one piece per entry point", shader.label);
        for piece in &again {
            assert!(piece.contains("#version"), "{}: not a versioned GLSL unit", shader.label);
        }
    }
}

/// A stage whose entry point is not defined is reported by name, so a renamed entry point in the
/// registry is a failure that says which one.
#[test]
fn a_missing_entry_point_is_named_in_the_failure() {
    let source = "@fragment fn fs_other() -> @location(0) vec4<f32> { return vec4<f32>(0.0, 0.0, 0.0, 1.0); }";
    let failures = translate(source, &[(naga::ShaderStage::Fragment, "fs")], naga::valid::Capabilities::empty());
    assert_eq!(failures.len(), 1, "{failures:?}");
    assert_eq!(failures[0].0, "fs", "{failures:?}");
    let ok = translate(source, &[(naga::ShaderStage::Fragment, "fs_other")], naga::valid::Capabilities::empty());
    assert!(ok.is_empty(), "the entry point that exists must translate: {ok:?}");
}

/// The helper is about *depth* textures only: a `textureLoad` on a regular texture, on a name the
/// source never declares, or on an empty name is not a depth load, and the same source read on a
/// declared depth texture is one.
#[test]
fn the_depth_load_helper_judges_only_declared_depth_textures() {
    let regular = "
@group(0) @binding(0) var image: texture_2d<f32>;
@fragment fn fs(@builtin(position) p: vec4<f32>) -> @location(0) vec4<f32> {
    let c = textureLoad(image, vec2<i32>(p.xy), 0);
    return vec4<f32>(c.rgb, 1.0);
}
";
    assert!(!loads_depth_texture(regular, "image"), "a regular texture is not a depth texture");
    assert!(!loads_depth_texture(regular, "depth"), "an undeclared name loads nothing");
    assert!(!loads_depth_texture(regular, ""), "an empty name loads nothing");
    assert!(!loads_depth_texture("", "depth"), "an empty source loads nothing");

    let depth = "
@group(0) @binding(0) var depth: texture_depth_2d_array;
@fragment fn fs(p: vec4<f32>) -> @location(0) vec4<f32> {
    let d = textureLoad(depth, vec2<i32>(p.xy), 0, 0);
    return vec4<f32>(d, d, d, 1.0);
}
";
    assert!(loads_depth_texture(depth, "depth"), "a declared depth texture read by textureLoad is judged");
    assert!(!loads_depth_texture(depth, "dept"), "a name that only prefixes it is not it");
}

/// [`depth_texture_names`] lists every depth texture a source declares, by name, sorted and with no
/// repeats, and nothing else: a regular texture, a comparison sampler, a line with no type and an
/// empty source are none.
#[test]
fn depth_texture_names_lists_each_declared_depth_texture_once() {
    let source = "
@group(0) @binding(0) var depth: texture_depth_2d_array;
@group(0) @binding(1) var atlas: texture_depth_2d;
@group(0) @binding(2) var image: texture_2d<f32>;
@group(0) @binding(3) var cmp: sampler_comparison;
";
    assert_eq!(depth_texture_names(source), vec!["atlas".to_string(), "depth".to_string()]);
    // The same shader composed twice (the registry composes from parts) lists each name once.
    assert_eq!(depth_texture_names(&format!("{source}\n{source}")).len(), 2, "no repeats");
    // Spacing around the type does not matter, and a declaration with no type is skipped.
    assert_eq!(depth_texture_names("var spaced : texture_depth_2d ;"), vec!["spaced".to_string()]);
    assert!(depth_texture_names("var nothing_here;").is_empty(), "a line with no type declares nothing");
    assert!(depth_texture_names("var image: texture_2d<f32>;").is_empty(), "a regular texture is none");
    assert!(depth_texture_names("").is_empty(), "an empty source declares none");
}

/// A depth texture a shader *samples* is not a fault: the pattern the lit pipelines use writes to
/// GLSL ES 3.00, the texture is still named by the scanner, and the helper judges no load.
#[test]
fn a_depth_texture_that_is_only_sampled_is_not_a_load() {
    let source = "
@group(0) @binding(0) var atlas: texture_depth_2d_array;
@group(0) @binding(1) var atlas_cmp: sampler_comparison;
@fragment fn fs() -> @location(0) vec4<f32> {
    let d = textureSampleCompareLevel(atlas, atlas_cmp, vec2<f32>(0.5), 0, 0.5);
    return vec4<f32>(d, d, d, 1.0);
}
";
    assert!(!loads_depth_texture(source, "atlas"), "sampling a depth texture is not loading it");
    assert_eq!(depth_texture_names(source), vec!["atlas".to_string()], "it is still a depth texture");
    let failures = translate(source, &[(naga::ShaderStage::Fragment, "fs")], naga::valid::Capabilities::empty());
    assert!(failures.is_empty(), "the comparison pattern the lit pipelines use writes: {failures:?}");
}

/// Hostile and degenerate labels: [`shader_registry::find`] is exact, so nothing that is not a
/// registered label finds a shader — an empty one, a real one with whitespace around it, a
/// different case, a prefix, a suffix and a very long name all find nothing, while the registered
/// labels themselves are always found.
#[test]
fn hostile_labels_find_no_shader() {
    for label in
        ["", " ", "\tmesh", "mesh\n", "mesh\r\n", "Mesh", "MESH", "blit ", "blit\t", "mesh-shadow-", "-blit", "pt", "pt-kernel ", &"x".repeat(4096)]
    {
        assert!(shader_registry::find(label).is_none(), "{label:?} finds nothing");
    }
    for label in ["mesh", "mesh-shadow", "lit-mesh", "shadow-depth", "shadow-depth-clip", "backdrop", "line", "warp", "blit"] {
        assert!(shader_registry::find(label).is_some(), "{label} is registered");
    }
}

/// The pinned raster set is judged entry point by entry point: writing GLSL for one entry of a
/// shader must report the same answer for that entry alone as it does for the whole shader, so one
/// entry neither hides another nor is reported twice.
#[test]
fn each_registered_entry_point_is_translated_on_its_own() {
    for shader in shader_registry::all() {
        let entries = render_entries(shader);
        if entries.is_empty() {
            continue;
        }
        let source = (shader.source)();
        let together = translate(&source, &entries, naga::valid::Capabilities::empty());
        for &(stage, entry) in &entries {
            let alone = translate(&source, &[(stage, entry)], naga::valid::Capabilities::empty());
            let one = alone.iter().any(|(name, _)| name == entry);
            let many = together.iter().any(|(name, _)| name == entry);
            assert_eq!(one, many, "{} / {entry} is judged differently alone and together", shader.label);
            assert_eq!(alone.len(), usize::from(one), "{} / {entry}: one report per failing entry: {alone:?}", shader.label);
        }
    }
}

/// Translation is a pure function of the source and the options: the same shader written twice
/// fails (or passes) with the same messages, so a reported failure is reproducible.
#[test]
fn translating_a_shader_twice_reports_the_same_answers() {
    for shader in shader_registry::all() {
        let source = (shader.source)();
        let first = translate(&source, &render_entries(shader), naga::valid::Capabilities::empty());
        let again = translate(&source, &render_entries(shader), naga::valid::Capabilities::empty());
        assert_eq!(first, again, "{} translates differently twice", shader.label);
    }
}

/// Hostile and degenerate WGSL: a source that calls a function it does not define and one that
/// loads a texture it does not declare both answer through the returned failures — never a panic —
/// with one report per entry point, and the same answer twice.
#[test]
fn hostile_sources_answer_through_failures_and_never_panic() {
    let calling_a_missing_function = "
@fragment fn fs(@builtin(position) p: vec4<f32>) -> @location(0) vec4<f32> {
    return vec4<f32>(not_a_function(p.xy), 0.0, 0.0, 1.0);
}
";
    let loading_an_undeclared_texture = "
@fragment fn fs() -> @location(0) vec4<f32> {
    let c = textureLoad(never_declared, vec2<i32>(0), 0);
    return vec4<f32>(c.rgb, 1.0);
}
";
    for source in [calling_a_missing_function, loading_an_undeclared_texture] {
        let entries = [(naga::ShaderStage::Fragment, "fs")];
        let failures = translate(source, &entries, naga::valid::Capabilities::empty());
        assert!(!failures.is_empty(), "the fault must be reported: {source:?}");
        assert_eq!(failures.len(), 1, "one entry, one report: {failures:?}");
        assert_eq!(failures, translate(source, &entries, naga::valid::Capabilities::empty()), "the answer is stable");
    }
}

/// A whitespace-only source is an empty module: it parses and validates, so the failure names the
/// missing entry point rather than the syntax, one report per entry point in registry order.
#[test]
fn a_whitespace_only_source_reports_the_missing_entry_point() {
    let failures =
        translate("   \n\t\n  ", &[(naga::ShaderStage::Vertex, "vs"), (naga::ShaderStage::Fragment, "fs")], naga::valid::Capabilities::empty());
    let names: Vec<&str> = failures.iter().map(|(name, _)| name.as_str()).collect();
    assert_eq!(names, vec!["vs", "fs"], "{failures:?}");
}

/// A large but valid module translates like a small one: the translation is not length-limited, and
/// a shader composed from many parts is judged the same way.
#[test]
fn a_large_valid_module_translates_like_a_small_one() {
    // The generated names avoid WGSL's builtin identifiers (`f32` and its kin), which a module may
    // not redeclare.
    let mut source = String::from("@group(0) @binding(0) var image: texture_2d<f32>;\n@group(0) @binding(1) var s: sampler;\n");
    for i in 0..200 {
        source.push_str(&format!("fn helper{i}(x: f32) -> f32 {{ return x + {i}.0; }}\n"));
    }
    source.push_str("@fragment fn fs(@builtin(position) p: vec4<f32>) -> @location(0) vec4<f32> {\n");
    source.push_str("    let c = textureSample(image, s, p.xy / 100.0);\n    return c + vec4<f32>(helper199(p.x), 0.0, 0.0, 0.0);\n}\n");
    let failures = translate(&source, &[(naga::ShaderStage::Fragment, "fs")], naga::valid::Capabilities::empty());
    assert!(failures.is_empty(), "a large valid module must translate: {failures:?}");
}

/// Every registered shader's composed source defines the entry points the registry names, so a
/// rename in one of a shader's parts is caught here as well as by a GPU build.
#[test]
fn every_registered_source_defines_the_entry_points_its_registry_names() {
    for shader in shader_registry::all() {
        let source = (shader.source)();
        for entry in shader.vertex.iter().chain(shader.fragment).chain(shader.compute) {
            assert!(source.contains(&format!("fn {entry}")), "{}: {} is named but not defined in the composed source", shader.label, entry);
        }
    }
}
