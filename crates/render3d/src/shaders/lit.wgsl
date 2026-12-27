// Phase-10 fixture lighting. Appended after mesh.wgsl (cut before its fragment function, so
// shade_parts and the hook functions are in scope) and lights::LIGHT_MATH_WGSL.

struct FrameU {
    sun_vp: mat4x4<f32>,
    sun: vec4<f32>,
    params: vec4<f32>,
    ext: vec4<f32>,             // x ambient lux, y = 1 when `sh` is valid
    // Second-order spherical harmonics, rgb in xyz. The w of the first four are the sky's picture: nits of
    // a texel of 1, how far it is turned and raised (radians), and its mips (0 = there is no picture).
    sh: array<vec4<f32>, 9>,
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

// The sky's picture, small, in the map's own frame (sky_map.rs).
@group(2) @binding(6) var sky_tex: texture_2d<f32>;

// The space p is in, or -1: under its ceiling and inside its outline or in the walls just around it.
fn room_at(p: vec3<f32>) -> i32 {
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
                return i32(i);
            }
            if ((e.y > p.y) != (e.w > p.y) && p.x < e.x + (p.y - e.y) / d.y * d.x) {
                inside = !inside;
            }
        }
        if (inside) {
            return i32(i);
        }
    }
    return -1;
}

fn indoors(p: vec3<f32>) -> bool {
    return room_at(p) >= 0;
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

// The depth the plane through a point with normal `n` gains in the sun's map from one texel to the next.
fn plane_step(vp: mat4x4<f32>, size: f32, n: vec3<f32>) -> vec2<f32> {
    let across = vec3<f32>(vp[0].x, vp[1].x, vp[2].x);
    let up = vec3<f32>(vp[0].y, vp[1].y, vp[2].y);
    let away = vec3<f32>(vp[0].z, vp[1].z, vp[2].z);
    let fall = dot(n, away) / dot(away, away);
    let steep = select(-1.0, 1.0, fall >= 0.0) * max(abs(fall), 0.05 / length(away));
    return vec2<f32>(-dot(n, across) / dot(across, across), dot(n, up) / dot(up, up)) * 2.0 / (size * steep);
}

// The share of the sun that reaches `wpos` on a face with normal `n`, from the texels of the map around.
// The plane of the face is carried on to the middle of every texel and compared with what is stored there:
// the face itself, something nearer to the sun, or something farther away, where the face has ended. Only
// the first two say anything about the light on the face. So a wall is dark right up to a thin ceiling
// that keeps the sun out, although the texels there show what is past it as often as the ceiling.
// `inside` is a face in a room. There a doubt is dark: the sun comes in only where it is let in. Outdoors a
// doubt is light: battens and the edges of boards are narrower than a texel, and look the same in the map.
fn sun_share(wpos: vec3<f32>, n: vec3<f32>, inside: bool) -> f32 {
    let clip = fr.sun_vp * vec4<f32>(wpos, 1.0);
    if (clip.w <= 0.0) {
        return 1.0;
    }
    let ndc = clip.xyz / clip.w;
    let uv = vec2<f32>(ndc.x * 0.5 + 0.5, 0.5 - ndc.y * 0.5);
    if (any(uv < vec2<f32>(0.0)) || any(uv > vec2<f32>(1.0)) || ndc.z < 0.0 || ndc.z > 1.0) {
        return 1.0;
    }
    let size = f32(textureDimensions(sun_map).x);
    let step = plane_step(fr.sun_vp, size, n);
    let at = uv * size - vec2<f32>(0.5);
    let first = floor(at);
    let part = at - first;
    // What lies as deep as the plane, to a part of a texel's width and never to more than the bias, is the
    // face: a hollow one leaves its plane a little.
    let across = length(vec3<f32>(fr.sun_vp[0].x, fr.sun_vp[1].x, fr.sun_vp[2].x));
    let up = length(vec3<f32>(fr.sun_vp[0].y, fr.sun_vp[1].y, fr.sun_vp[2].y));
    let metre = length(vec3<f32>(fr.sun_vp[0].z, fr.sun_vp[1].z, fr.sun_vp[2].z));
    let texel = 2.0 * metre / (size * min(across, up));
    let close = min(fr.sun.x, select(1.0, 0.25, inside) * texel);
    // The four texels around and the corners beyond them: where they agree there is no edge.
    var some = 0.0;
    for (var k = 0; k < 8; k = k + 1) {
        let o = vec2<f32>(f32(k & 1), f32((k >> 1u) & 1)) * select(1.0, 3.0, k > 3) - select(0.0, 1.0, k > 3);
        some = some + textureSampleCompareLevel(sun_map, shadow_cmp, (first + o + vec2<f32>(0.5)) / size, ndc.z - close + dot(o - part, step));
    }
    if (some < 0.5) {
        return 0.0;
    }
    if (some > 7.5) {
        return 1.0;
    }
    var face = 0.0;
    var ended = 0.0;
    var squares = 0.0;
    var dark = 0.0;
    var far = 0.0;
    var last = vec4<f32>(0.0);
    for (var y = 0; y < 4; y = y + 1) {
        var open = vec4<f32>(0.0);
        var past = vec4<f32>(0.0);
        var clear = vec4<f32>(0.0);
        for (var x = 0; x < 4; x = x + 1) {
            let o = vec2<f32>(f32(x), f32(y)) - vec2<f32>(1.0);
            let tap = (first + o + vec2<f32>(0.5)) / size;
            let depth = ndc.z + dot(o - part, step);
            open[x] = textureSampleCompareLevel(sun_map, shadow_cmp, tap, depth - close);
            past[x] = textureSampleCompareLevel(sun_map, shadow_cmp, tap, depth + close);
            if (!inside) {
                clear[x] = textureSampleCompareLevel(sun_map, shadow_cmp, tap, depth - close - 4.0 * texel * length(o - part));
            }
        }
        let here = open - past;
        let dx = vec4<f32>(-1.0, 0.0, 1.0, 2.0) - vec4<f32>(part.x);
        let dy = f32(y) - 1.0 - part.y;
        let w = max(vec4<f32>(1.0 - 0.25 * dy * dy) - 0.25 * dx * dx, vec4<f32>(0.0));
        face = face + dot(w, here);
        dark = dark + dot(w, vec4<f32>(1.0) - open);
        far = far + dot(w, vec4<f32>(1.0) - clear);
        ended = ended + dot(vec4<f32>(1.0), past);
        let mx = dx.xyz + vec3<f32>(0.5);
        let my = dy - 0.5;
        let square = max(vec3<f32>(1.0 - my * my / 2.25) - mx * mx / 2.25, vec3<f32>(0.0));
        squares = squares + dot(square, min(min(last.xyz, last.yzw), min(here.xyz, here.yzw)));
        last = here;
    }
    if (inside) {
        // Along the line where the face meets a ceiling a single row of texels can be as deep as its plane.
        // So where the face ends, texels are the face only if there are squares of four of them.
        face = mix(face, min(face, 8.0 * squares), min(ended, 1.0));
        return smoothstep(0.3, 0.42, (face + 0.1) / (face + dark + 0.1));
    }
    // What is hardly nearer than the plane, for how far off it lies, may be a lit face that meets this one: it
    // counts half. A face smaller than a texel is nowhere in the map; the share it starts with keeps a
    // dark texel at the rim off it.
    return smoothstep(0.35, 0.65, (face + 0.1) / (face + 0.5 * (dark + far) + 0.1));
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

// How light a room looks along `r` from `wpos`, beside its mean: the box around it, a light ceiling, a dark
// floor and walls between them. A rough surface blends what a smooth one tells apart.
fn room_shade(r: vec3<f32>, rough: f32, wpos: vec3<f32>, room: i32) -> f32 {
    let b = rm.boxes[room];
    let c = rm.ceilings[room];
    let low = rm.rooms[room].x;
    let top = dot(c.xy, wpos.xy - b.xy) + c.z;
    let ahead = select(wpos - vec3<f32>(b.xy, low), vec3<f32>(b.zw, top) - wpos, r > vec3<f32>(0.0));
    let reach = max(ahead, vec3<f32>(0.01)) / max(abs(r), vec3<f32>(1.0e-4));
    let near = min(reach.x, min(reach.y, reach.z));
    let w = pow(vec3<f32>(near) / reach, vec3<f32>(mix(24.0, 3.0, rough)));
    let height = clamp((wpos.z + r.z * near - low) / max(top - low, 0.1), 0.0, 1.0);
    let wall = 0.75 + 0.5 * height;
    return dot(w, vec3<f32>(0.9 * wall, 1.1 * wall, select(0.5, 1.25, r.z > 0.0))) / (w.x + w.y + w.z);
}

// `seen` from direction `r`, or the light of a plain ground under `sky` lux and the sun where that is more: the
// picture of a sky is often dark below its horizon.
fn or_ground(seen: vec3<f32>, r: vec3<f32>, rough: f32, sky: vec3<f32>) -> vec3<f32> {
    let ground = 0.2 / LIT_PI * (sky + vec3<f32>(p.sun_intensity * max(normalize(p.light_dir).z, 0.0)));
    let grey = vec3<f32>(0.2126, 0.7152, 0.0722);
    let more = select(seen, ground, dot(ground, grey) > dot(seen, grey));
    let wide = 0.02 + 0.5 * rough;
    return mix(more, seen, smoothstep(-wide, wide, r.z));
}

// The radiance a surface of roughness `rough` at `wpos` mirrors from direction `r`: its room's, or the sky's
// and the ground's.
fn surroundings(r: vec3<f32>, rough: f32, wpos: vec3<f32>, room: i32) -> vec3<f32> {
    let sky = fr.ext.y > 0.5;
    if (room >= 0) {
        return select(vec3<f32>(p.ambient_lux), room_light(r), sky) / LIT_PI * room_shade(r, rough, wpos, room);
    }
    if (!sky) {
        let seen = plain_sky() * mix(0.6, 1.4, smoothstep(-0.05 - rough, 0.05 + rough, r.z));
        return or_ground(seen, r, rough, vec3<f32>(p.ambient_lux));
    }
    let broad = max(sh_irradiance(r), vec3<f32>(0.0)) / LIT_PI;
    let level_ground = max(sh_irradiance(vec3<f32>(0.0, 0.0, 1.0)), vec3<f32>(0.0));
    let mips = fr.sh[3].w;
    if (mips < 0.5) {
        return or_ground(broad, r, rough, level_ground);
    }
    // The sky's picture, at the mip whose texels are as wide as the surface scatters.
    let size = vec2<f32>(textureDimensions(sky_tex));
    let el = clamp(asin(clamp(r.z, -1.0, 1.0)) - fr.sh[2].w, -0.5 * LIT_PI, 0.5 * LIT_PI);
    let level = clamp(log2(max(0.25 * rough * rough * size.x, 1.0)), 0.0, mips - 1.0);
    let rim = 0.5 * exp2(level) / size.y;
    let uv = vec2<f32>(0.5 + (atan2(r.y, r.x) - fr.sh[1].w) / (2.0 * LIT_PI), clamp(0.5 - el / LIT_PI, rim, 1.0 - rim));
    let seen = textureSampleLevel(sky_tex, mat_samp, uv, level).rgb * fr.sh[0].w;
    // The sun's own light is not in it: its disc in the picture is no brighter than the sky around it.
    let most = 6.0 * max(fr.sh[0].xyz, vec3<f32>(0.0)) * 0.282095 / LIT_PI;
    return or_ground(mix(min(seen, most), broad, smoothstep(0.5, 1.0, rough)), r, rough, level_ground);
}

// The part of `light` from all around that a metal of colour `f0` mirrors, seen at the cosine `ndv`
// (Karis' fit of the environment BRDF, with the light that leaves a rough one after more than one bounce).
fn metal_mirror(f0: vec3<f32>, rough: f32, ndv: f32) -> vec3<f32> {
    let r = rough * vec4<f32>(-1.0, -0.0275, -0.572, 0.022) + vec4<f32>(1.0, 0.0425, 1.04, -0.04);
    let a = min(r.x * r.x, exp2(-9.28 * ndv)) * r.x + r.y;
    let once = vec2<f32>(-1.04 * a + r.z, 1.04 * a + r.w);
    return (f0 * once.x + vec3<f32>(once.y)) * (vec3<f32>(1.0) + f0 * (1.0 / (once.x + once.y) - 1.0));
}

// The glint of fixture `i` on a metal, for each lux it casts there. A lamp is no point: a smooth metal
// shows it as wide as a slightly rough one.
fn metal_glint(i: u32, wpos: vec3<f32>, n: vec3<f32>, v: vec3<f32>, f0: vec3<f32>, rough: f32) -> vec3<f32> {
    if (lu.lights[i].dir_cos_outer.w < -2.5) {
        return vec3<f32>(0.0);
    }
    let l = normalize(lu.lights[i].pos_range.xyz - wpos);
    let h = normalize(l + v);
    let r = max(rough, 0.2);
    let ndl = max(dot(n, l), 1.0e-4);
    let ndv = max(dot(n, v), 1.0e-4);
    let f = fresnel_schlick(max(dot(v, h), 0.0), f0);
    return distribution_ggx(max(dot(n, h), 0.0), r * r) * geometry_smith(ndv, ndl, r) * f / (4.0 * ndv * ndl);
}

// The picture is what a drawing is made from (drawing.rs): the marks of its light stay plain.
fn drawn() -> bool {
    return (p.flags & 128u) != 0u;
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

    // Just off the face, on the side that is seen; a pane sits deep in its wall. A glass house shows all
    // rooms at once.
    var room = -1;
    if (p.style != 3u) {
        room = room_at(v.wpos + face * select(0.05, 0.3, glass_on()));
    }
    let inside = room >= 0;
    if (fr.sun.y > 0.5 && fr.sun.z > 0.5 && any(direct > vec3<f32>(0.0))) {
        // Leaves and blades are smaller than a texel of the map, which says where one is and not where its
        // shadow ends.
        if (drawn() || (p.flags & (4u | 256u)) != 0u) {
            direct = direct * step(0.5, lit_sun_visibility(v.wpos, face));
        } else {
            direct = direct * sun_share(v.wpos, face, room >= 0);
        }
    }
    if (glass_on()) {
        let r = reflect(normalize(v.wpos - p.camera_pos), s.n);
        let around = select(max(sh_irradiance(r), vec3<f32>(0.0)), room_light(r), inside);
        let sky = select(plain_sky(), around / LIT_PI, physical() && fr.ext.y > 0.5);
        return clear_glass(direct, sky, s.n, v.wpos);
    }
    let mirrors = s.metallic > 0.0 && physical() && !drawn();
    let to_eye = normalize(p.camera_pos - v.wpos);
    var ambient = lit_ambient(albedo, s.metallic, s.n, inside);
    if (mirrors) {
        let around = surroundings(reflect(-to_eye, s.n), s.rough, v.wpos, room);
        let own = around * metal_mirror(albedo, s.rough, max(dot(s.n, to_eye), 0.0));
        ambient = mix(lit_ambient(albedo, 0.0, s.n, inside), own, s.metallic);
    }
    var rgb = direct + ambient * s.occlusion;

    let n = s.n;
    let n_l = select(n, -n, dot(n, p.camera_pos - v.wpos) < 0.0);
    let diffuse_albedo = albedo * (1.0 - s.metallic * 0.5);
    let light_count = min(lu.count.x, 64u);
    for (var i = 0u; i < light_count; i = i + 1u) {
        let lux = fixture_light(i, v.wpos, n_l) * fixture_scale();
        rgb = rgb + (diffuse_albedo / LIT_PI) * lux;
        if (mirrors) {
            rgb = rgb + s.metallic * metal_glint(i, v.wpos, n_l, to_eye, albedo, s.rough) * lux;
        }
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
