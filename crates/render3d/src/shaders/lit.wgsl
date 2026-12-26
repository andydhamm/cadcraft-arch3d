// Phase-10 fixture lighting. Appended after mesh.wgsl (cut before its fragment function, so
// shade_parts and the hook functions are in scope) and lights::LIGHT_MATH_WGSL.

struct FrameU {
    sun_vp: mat4x4<f32>,
    sun: vec4<f32>,
    params: vec4<f32>,
    ext: vec4<f32>,             // x ambient lux, y = 1 when `sh` is valid
    sh: array<vec4<f32>, 9>,    // second-order spherical harmonics, rgb in xyz
};
@group(2) @binding(0) var<uniform> fr: FrameU;
@group(2) @binding(1) var sun_map: texture_depth_2d;

struct GpuLight {
    pos_range: vec4<f32>,
    dir_cos_outer: vec4<f32>,
    color_cos_inner: vec4<f32>,
    shadow: vec4<f32>,
};
// One straight run of a strip light: a = start (w = candela per metre along n), b = end
// (w = number of equal pieces, each at most 0.15 m), n = the emitting normal.
struct StripSeg {
    a: vec4<f32>,
    b: vec4<f32>,
    n: vec4<f32>,
};
struct LightsU {
    count: vec4<u32>,
    lights: array<GpuLight, 64>,
    spot_vp: array<mat4x4<f32>, 64>,
    strip_segs: array<StripSeg, 128>,
};
@group(2) @binding(2) var<uniform> lu: LightsU;
@group(2) @binding(3) var atlas: texture_depth_2d_array;
// Compares LessEqual, Nearest, ClampToEdge: the maps are read by comparison, never loaded (GLSL ES
// 3.00 has no load on a depth texture).
@group(2) @binding(4) var shadow_cmp: sampler_comparison;

// The spaces of the scene (indoors.rs): head = how many, the share of the sky's light in them, how far they
// reach into their walls; each one's lowest place, first edge and edges; its box; how its ceiling rises along
// x and y and its height at the box's first corner; the edges.
struct RoomsU {
    head: vec4<f32>,
    rooms: array<vec4<f32>, 128>,
    boxes: array<vec4<f32>, 128>,
    ceilings: array<vec4<f32>, 128>,
    edges: array<vec4<f32>, 512>,
};
@group(2) @binding(5) var<uniform> rm: RoomsU;

// True when p is in a space: under its ceiling and inside its outline or in the walls just around it.
fn indoors(p: vec3<f32>) -> bool {
    let count = min(u32(rm.head.x), 128u);
    for (var i = 0u; i < count; i = i + 1u) {
        let r = rm.rooms[i];
        let b = rm.boxes[i];
        let c = rm.ceilings[i];
        if (p.z < r.x || any(p.xy < b.xy) || any(p.xy > b.zw) || p.z > dot(c.xy, p.xy - b.xy) + c.z) {
            continue;
        }
        var inside = false;
        let first = u32(r.y);
        let last = min(first + u32(r.z), 512u);
        for (var k = first; k < last; k = k + 1u) {
            let e = rm.edges[k];
            let d = e.zw - e.xy;
            let t = clamp(dot(p.xy - e.xy, d) / max(dot(d, d), 1e-12), 0.0, 1.0);
            if (length(p.xy - e.xy - d * t) < rm.head.z) {
                return true;
            }
            if ((e.y > p.y) != (e.w > p.y) && p.x < e.x + (p.y - e.y) / d.y * d.x) {
                inside = !inside;
            }
        }
        if (inside) {
            return true;
        }
    }
    return false;
}

// What the environment gives a room: its share of the light on a level face outside, almost without the
// sky's colour, a little more on what looks up than on what looks down.
fn room_light(n: vec3<f32>) -> vec3<f32> {
    let e = max(sh_irradiance(vec3<f32>(0.0, 0.0, 1.0)), vec3<f32>(0.0));
    let grey = dot(e, vec3<f32>(0.2126, 0.7152, 0.0722));
    return mix(vec3<f32>(grey), e, 0.2) * (rm.head.y * (1.0 + 0.15 * n.z));
}

const LIT_PI: f32 = 3.14159265358979323846;

// One when the sun reaches the fragment, zero when the stored sun depth occludes it.
fn lit_sun_visibility(wpos: vec3<f32>, n: vec3<f32>) -> f32 {
    let at = off_the_face(fr.sun_vp, f32(textureDimensions(sun_map).x), fr.sun.x, wpos, n);
    let clip = fr.sun_vp * vec4<f32>(at, 1.0);
    if (clip.w <= 0.0) {
        return 1.0;
    }
    let ndc = clip.xyz / clip.w;
    let uv = vec2<f32>(ndc.x * 0.5 + 0.5, 0.5 - ndc.y * 0.5);
    if (uv.x < 0.0 || uv.x > 1.0 || uv.y < 0.0 || uv.y > 1.0 || ndc.z < 0.0 || ndc.z > 1.0) {
        return 1.0;
    }
    // Lit when ndc.z - bias <= stored; the Nearest, ClampToEdge sampler picks the texel the uv is in.
    return textureSampleCompareLevel(sun_map, shadow_cmp, uv, ndc.z - fr.sun.x);
}

// Spot maps store non-linear depth, but their comparison is made in forward metres.
fn lit_spot_shadow(i: u32, wpos: vec3<f32>) -> f32 {
    let light = lu.lights[i];
    let clip = lu.spot_vp[i] * vec4<f32>(wpos, 1.0);
    if (clip.w <= 0.0) {
        return 0.0;
    }
    let ndc = clip.xyz / clip.w;
    let uv = vec2<f32>(ndc.x * 0.5 + 0.5, 0.5 - ndc.y * 0.5);
    if (uv.x < 0.0 || uv.x > 1.0 || uv.y < 0.0 || uv.y > 1.0) {
        return 0.0;
    }

    let size = max(i32(fr.params.w), 1);
    let centre = vec2<i32>(floor(uv * f32(size)));
    let layer = i32(light.shadow.x);
    let forward = dot(wpos - light.pos_range.xyz, light.dir_cos_outer.xyz);
    let radius = i32(clamp(fr.params.z, 0.0, 8.0));
    var visibility = 0.0;
    var samples = 0.0;
    for (var dy = -radius; dy <= radius; dy = dy + 1) {
        for (var dx = -radius; dx <= radius; dx = dx + 1) {
            let texel = clamp(
                centre + vec2<i32>(dx, dy),
                vec2<i32>(0),
                vec2<i32>(size - 1),
            );
            let tap = (vec2<f32>(texel) + vec2<f32>(0.5)) / f32(size);
            let reference = depth_from_linear(forward - light.shadow.w, light.shadow.z, light.pos_range.w);
            visibility = visibility + textureSampleCompareLevel(atlas, shadow_cmp, tap, layer, reference);
            samples = samples + 1.0;
        }
    }
    return visibility / max(samples, 1.0);
}

// A point light uses six consecutive atlas layers, selected by cube_uv_depth.
fn lit_cube_shadow(i: u32, delta: vec3<f32>) -> f32 {
    let light = lu.lights[i];
    let hit = cube_uv_depth(delta);
    let size = max(i32(fr.params.w), 1);
    let centre = vec2<i32>(floor(hit.uv * f32(size)));
    let layer = i32(light.shadow.x) + i32(hit.face);
    let radius = i32(clamp(fr.params.z, 0.0, 8.0));
    var visibility = 0.0;
    var samples = 0.0;
    for (var dy = -radius; dy <= radius; dy = dy + 1) {
        for (var dx = -radius; dx <= radius; dx = dx + 1) {
            let texel = clamp(
                centre + vec2<i32>(dx, dy),
                vec2<i32>(0),
                vec2<i32>(size - 1),
            );
            let tap = (vec2<f32>(texel) + vec2<f32>(0.5)) / f32(size);
            let reference = depth_from_linear(hit.z - light.shadow.w, light.shadow.z, light.pos_range.w);
            visibility = visibility + textureSampleCompareLevel(atlas, shadow_cmp, tap, layer, reference);
            samples = samples + 1.0;
        }
    }
    return visibility / max(samples, 1.0);
}

// Hook [p19-env-raster]: the ambient term of the lit pipelines.
fn lit_ambient(albedo: vec3<f32>, metallic: f32, n: vec3<f32>, inside: bool) -> vec3<f32> {
    if (physical() && fr.ext.y > 0.5) {
        let sky = select(max(sh_irradiance(n), vec3<f32>(0.0)), room_light(n), inside);
        return albedo / LIT_PI * sky * (1.0 - metallic * 0.5);
    }
    return base_ambient(albedo, metallic, n);
}

// Illuminance (lux) of the environment on a face with normal `n`: the stored coefficients are
// already convolved with the clamped cosine (sh.rs `convolve`), so this is their sum with the basis.
fn sh_irradiance(n: vec3<f32>) -> vec3<f32> {
    var e = fr.sh[0].xyz * 0.282095;
    e = e + fr.sh[1].xyz * (0.488603 * n.y);
    e = e + fr.sh[2].xyz * (0.488603 * n.z);
    e = e + fr.sh[3].xyz * (0.488603 * n.x);
    e = e + fr.sh[4].xyz * (1.092548 * n.x * n.y);
    e = e + fr.sh[5].xyz * (1.092548 * n.y * n.z);
    e = e + fr.sh[6].xyz * (0.315392 * (3.0 * n.z * n.z - 1.0));
    e = e + fr.sh[7].xyz * (1.092548 * n.x * n.z);
    e = e + fr.sh[8].xyz * (0.546274 * (n.x * n.x - n.y * n.y));
    return e;
}

// Hook [p19-exposure]: display units per lux of fixture light.
fn fixture_scale() -> f32 {
    if (physical()) {
        // Radiance in nits; the frame's exposure scales it in finish_color.
        return 1.0;
    }
    return fr.params.x;
}

// Hook [p19-strip-render]: the illuminance (lux) fixture `i` casts on a face with normal `n` at
// `wpos`: its cone, the cosine, the inverse square and its shadow.
fn fixture_light(i: u32, wpos: vec3<f32>, n: vec3<f32>) -> vec3<f32> {
    let light = lu.lights[i];
    if (light.dir_cos_outer.w < -2.5) {
        // A strip light (marker -3): the sum of its pieces' midpoints, I x piece length x
        // max(0, n_e.-l) x max(0, n.l) / d^2, unshadowed (shadows are the path tracer's).
        var lux = 0.0;
        let first = u32(max(light.shadow.z, 0.0));
        let last = min(first + u32(max(light.shadow.w, 0.0)), 128u);
        for (var s = first; s < last; s = s + 1u) {
            let seg = lu.strip_segs[s];
            let pieces = clamp(u32(seg.b.w + 0.5), 1u, 1024u);
            let step = (seg.b.xyz - seg.a.xyz) / f32(pieces);
            let piece_len = length(step);
            for (var k = 0u; k < pieces; k = k + 1u) {
                let to_p = seg.a.xyz + step * (f32(k) + 0.5) - wpos;
                let d2 = max(dot(to_p, to_p), 1e-8);
                let l = to_p * inverseSqrt(d2);
                lux = lux + seg.a.w * piece_len * max(0.0, -dot(seg.n.xyz, l)) * max(0.0, dot(n, l)) / d2;
            }
        }
        return light.color_cos_inner.xyz * lux;
    }
    let to_l = light.pos_range.xyz - wpos;
    let d2 = max(dot(to_l, to_l), 1e-8);
    let l = to_l / sqrt(d2);
    let ndl = max(dot(n, l), 0.0);

    var cone = 1.0;
    if (light.dir_cos_outer.w >= -1.5) {
        let toward = dot(-l, light.dir_cos_outer.xyz);
        if (light.color_cos_inner.w <= light.dir_cos_outer.w + 1e-7) {
            cone = step(light.dir_cos_outer.w, toward);
        } else {
            cone = smoothstep(light.dir_cos_outer.w, light.color_cos_inner.w, toward);
        }
    }
    let illuminance = light.color_cos_inner.xyz * cone * ndl / d2;

    var shadow = 1.0;
    if (light.shadow.x >= 0.0) {
        if (light.shadow.y < 0.5) {
            shadow = lit_spot_shadow(i, wpos);
        } else {
            shadow = lit_cube_shadow(i, wpos - light.pos_range.xyz);
        }
    }
    return illuminance * shadow;
}

@fragment
fn fs(v: VOut) -> @location(0) vec4<f32> {
    let s = shade_parts(v);
    let face = face_normal(v.wpos);
    if (s.keep != 0u) {
        return vec4<f32>(s.direct, s.alpha);
    }
    let albedo = s.albedo;
    var direct = s.direct;

    if (fr.sun.y > 0.5 && fr.sun.z > 0.5 && lit_sun_visibility(v.wpos, face) < 0.5) {
        direct = vec3<f32>(0.0);
    }
    // Just off the face, on the side that is seen; a pane sits deep in its wall. A glass house shows all
    // rooms at once.
    let inside = p.style != 3u && indoors(v.wpos + face * select(0.05, 0.3, glass_on()));
    if (glass_on()) {
        let r = reflect(normalize(v.wpos - p.camera_pos), s.n);
        let around = select(max(sh_irradiance(r), vec3<f32>(0.0)), room_light(r), inside);
        let sky = select(plain_sky(), around / LIT_PI, physical() && fr.ext.y > 0.5);
        return clear_glass(direct, sky, s.n, v.wpos);
    }
    var rgb = direct + lit_ambient(albedo, s.metallic, s.n, inside) * s.occlusion;

    let n = s.n;
    let n_l = select(n, -n, dot(n, p.camera_pos - v.wpos) < 0.0);
    let diffuse_albedo = albedo * (1.0 - s.metallic * 0.5);
    let light_count = min(lu.count.x, 64u);
    for (var i = 0u; i < light_count; i = i + 1u) {
        rgb = rgb + (diffuse_albedo / LIT_PI) * fixture_light(i, v.wpos, n_l) * fixture_scale();
    }

    // Emissive is a display value; in a physically scaled frame it is 100 nits per unit (what the
    // legacy exposure of 0.01 turns back into the same display value).
    rgb = rgb + albedo * p._p6.x * select(1.0, 100.0, physical());
    if (fr.params.y > 0.5 && !physical()) {
        let x = rgb;
        let numerator = x * (2.51 * x + vec3<f32>(0.03));
        let denominator = x * (2.43 * x + vec3<f32>(0.59)) + vec3<f32>(0.14);
        rgb = clamp(numerator / denominator, vec3<f32>(0.0), vec3<f32>(1.0));
    }
    return vec4<f32>(finish_color(rgb), s.alpha);
}
