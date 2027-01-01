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
// The sun's map in fr.sun.w x fr.sun.w layers, row by row.
@group(2) @binding(1) var sun_map: texture_depth_2d_array;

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
// reach into their walls; each one's lowest place, first edge, edges and which box is the whole room's; its
// box, and after those of all spaces the boxes of rooms with several; how its ceiling rises along x and y and
// its height at the box's first corner; the edges.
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

// The probe grids (probes.rs `pack_probe_texture`): Rgba32Float, read only with textureLoad.
// Row 0: [grid count, 1 when on, width, first data row], then three texels per grid
// ([min.xyz, cell.x], [cell.y, cell.z, counts.x, counts.y], [counts.z, first x, first y, 0]).
// Row 1, texel x: the grid of space x, or -1. From row 2, six texels per probe (one per face).
// An unusable probe is six [-1, -1, -1, -1] texels: real faces are never negative.
@group(2) @binding(7) var probe_tex: texture_2d<f32>;

// How far off a face the place lies that is looked up in the rooms: more than a room reaches above its
// ceiling, so that the upper side of a ceiling is outdoors.
const OFF_THE_FACE: f32 = 0.06;

// How far a space reaches above its ceiling (`SLACK` in spaces.rs).
const ABOVE_CEILING: f32 = 0.05;

// The probe grids are on: `fr.ext.z` is the look's `bounceLight`, and only the shaded styles
// read them (clay keeps its grey, the drawing styles draw over the model as before).
fn grid_on(room: i32) -> bool {
    return fr.ext.z > 0.5 && room >= 0 && (p.style == 0u || p.style == 1u) && !drawn();
}

var<private> grid_has: bool = false;

// The two probe centres an axis coordinate `u` (0 at the first centre) blends between, with
// their weights: the bracketing pair inside, the outer pair with a weight past 1 outside, so a
// linear field is given back everywhere. `(first, second, first weight, second weight)`, as
// `axis_pair` in probes.rs.
fn probe_axis(count: u32, u: f32) -> vec4<f32> {
    if (count <= 1u || u != u) {
        return vec4<f32>(0.0, 0.0, 1.0, 0.0);
    }
    let last = f32(count - 1u);
    if (u <= 0.0) {
        return vec4<f32>(0.0, 1.0, 1.0 - u, u);
    }
    if (u >= last) {
        return vec4<f32>(last - 1.0, last, last - u, u - (last - 1.0));
    }
    let i0 = floor(u);
    return vec4<f32>(i0, i0 + 1.0, 1.0 - (u - i0), u - i0);
}

fn probe_texel(lin: i32) -> vec4<f32> {
    let width = i32(textureDimensions(probe_tex).x);
    return textureLoad(probe_tex, vec2<i32>(lin % width, lin / width), 0);
}

// Whether `q` lies in the grid box of `room`'s probes (the header's min and counts x cell).
// A face in the wall's thickness that `room_at` claims through its 0.1 m reach (a floor slab's
// side, the wall's outer skin) is not in the box, so a sun map built for the grids does not
// shadow it: outdoors stays as it was without a map.
fn grid_covers(q: vec3<f32>, room: i32) -> bool {
    let head = probe_texel(0);
    if (head.x < 1.0 || head.y < 0.5) {
        return false;
    }
    let map = probe_texel(1024 + room);
    if (map.x < 0.0) {
        return false;
    }
    let g = u32(map.x);
    let d0 = probe_texel(1 + i32(g * 3u));
    let d1 = probe_texel(2 + i32(g * 3u));
    let d2 = probe_texel(3 + i32(g * 3u));
    let mn = d0.xyz;
    let cell = vec3<f32>(d0.w, d1.x, d1.y);
    let counts = vec3<f32>(d1.z, d1.w, d2.x);
    // The floors and walls span the wall's thickness, so x and y reach 0.15 past the space's
    // edges, and z reaches below the floor (a slab's side face) but not above the ceiling.
    return all(q >= mn - vec3<f32>(0.15, 0.15, 0.15)) && all(q <= mn + counts * cell + vec3<f32>(0.15, 0.15, 0.001));
}

// Texel `face` of probe `idx`, whose first texel is at linear `first`.
fn probe_face(first: i32, idx: u32, face: u32) -> vec4<f32> {
    return probe_texel(first + i32(idx * 6u + face));
}

// A probe is usable when its first face is not the -1 sentinel.
fn probe_usable(first: i32, idx: u32) -> bool {
    return probe_face(first, idx, 0u).r >= 0.0;
}

// The six faces of the room's grid at `q`, `RoomGrid::interpolate` to the letter: the same
// pairs, no extrapolation when one of the eight is missing, the same nearest-usable fallback.
// Sets `grid_has` false when the space has no grid or the point reads nothing. Only probes of
// this room are read; the caller steps 5 cm along the face's normal first.
fn grid_faces(q: vec3<f32>, room: i32) -> array<vec4<f32>, 6> {
    var out: array<vec4<f32>, 6>;
    for (var f = 0u; f < 6u; f = f + 1u) {
        out[f] = vec4<f32>(0.0);
    }
    grid_has = false;
    let head = probe_texel(0);
    if (head.x < 1.0 || head.y < 0.5) {
        return out;
    }
    let map = probe_texel(1024 * 1 + room);
    if (map.x < 0.0) {
        return out;
    }
    let g = u32(map.x);
    let d0 = probe_texel(1 + i32(g * 3u));
    let d1 = probe_texel(2 + i32(g * 3u));
    let d2 = probe_texel(3 + i32(g * 3u));
    let mn = d0.xyz;
    let cell = vec3<f32>(d0.w, d1.x, d1.y);
    let counts = vec3<u32>(u32(d1.z), u32(d1.w), u32(d2.x));
    let first = i32(d2.y) + i32(d2.z) * 1024;
    var pairs: array<vec4<f32>, 3>;
    pairs[0] = probe_axis(counts.x, (q.x - mn.x) / cell.x - 0.5);
    pairs[1] = probe_axis(counts.y, (q.y - mn.y) / cell.y - 0.5);
    pairs[2] = probe_axis(counts.z, (q.z - mn.z) / cell.z - 0.5);
    var whole = true;
    for (var n = 0u; n < 8u; n = n + 1u) {
        let idx = (u32(select(pairs[0].x, pairs[0].y, (n & 1u) != 0u)) * counts.y
            + u32(select(pairs[1].x, pairs[1].y, (n & 2u) != 0u))) * counts.z
            + u32(select(pairs[2].x, pairs[2].y, (n & 4u) != 0u));
        if (!probe_usable(first, idx)) {
            whole = false;
        }
    }
    if (!whole) {
        for (var k = 0u; k < 3u; k = k + 1u) {
            pairs[k] = vec4<f32>(pairs[k].xy, clamp(pairs[k].zw, vec2<f32>(0.0), vec2<f32>(1.0)));
        }
    }
    var weight_sum = 0.0;
    for (var a = 0u; a < 2u; a = a + 1u) {
        for (var b = 0u; b < 2u; b = b + 1u) {
            for (var c = 0u; c < 2u; c = c + 1u) {
                let idx = (u32(select(pairs[0].x, pairs[0].y, a == 1u)) * counts.y
                    + u32(select(pairs[1].x, pairs[1].y, b == 1u))) * counts.z
                    + u32(select(pairs[2].x, pairs[2].y, c == 1u));
                if (!probe_usable(first, idx)) {
                    continue;
                }
                let w = select(pairs[0].z, pairs[0].w, a == 1u) * select(pairs[1].z, pairs[1].w, b == 1u)
                    * select(pairs[2].z, pairs[2].w, c == 1u);
                weight_sum = weight_sum + w;
                for (var f = 0u; f < 6u; f = f + 1u) {
                    out[f] = out[f] + probe_face(first, idx, f) * w;
                }
            }
        }
    }
    if (weight_sum > 1.0e-9) {
        for (var f = 0u; f < 6u; f = f + 1u) {
            out[f] = max(out[f] / weight_sum, vec4<f32>(0.0));
        }
        grid_has = true;
        return out;
    }
    // No usable neighbour: the nearest usable probe of this room.
    var best_d = 3.4e38;
    var best_idx = 0u;
    var found = false;
    let total = counts.x * counts.y * counts.z;
    for (var idx = 0u; idx < total; idx = idx + 1u) {
        if (!probe_usable(first, idx)) {
            continue;
        }
        let i = idx / (counts.y * counts.z);
        let j = idx / counts.z % counts.y;
        let k = idx % counts.z;
        let centre = vec3<f32>(mn.x + (f32(i) + 0.5) * cell.x, mn.y + (f32(j) + 0.5) * cell.y, mn.z + (f32(k) + 0.5) * cell.z);
        let d = dot(centre - q, centre - q);
        if (!found || d < best_d) {
            best_d = d;
            best_idx = idx;
            found = true;
        }
    }
    if (!found) {
        return out;
    }
    for (var f = 0u; f < 6u; f = f + 1u) {
        out[f] = probe_face(first, best_idx, f);
    }
    grid_has = true;
    return out;
}

// The light of a face-weighted normal: the faces it looks at, weighted by squared components,
// as `weighted_faces` in probes.rs.
fn grid_weighted(faces: array<vec4<f32>, 6>, n: vec3<f32>) -> vec3<f32> {
    var out = vec3<f32>(0.0);
    let comp = array<f32, 3>(n.x, n.y, n.z);
    for (var axis = 0u; axis < 3u; axis = axis + 1u) {
        let c = comp[axis];
        if (c != 0.0) {
            let face = axis * 2u + select(0u, 1u, c < 0.0);
            out = out + c * c * faces[face].rgb;
        }
    }
    return out;
}

// How far below a ceiling the place `room_at` looked up lies, where the camera looks down on that ceiling.
var<private> sunk: f32 = 0.0;

// The space `q` is in as the camera sees it, or -1: under its ceiling and inside its outline or in the walls just
// around it. What lies a little above the ceiling, no more than ABOVE_CEILING and `over`, is in the space where the
// line of sight comes up through it, and outdoors where the camera looks down on it. From there what lies less
// than `under` below is outdoors too, as `sunk` tells.
fn room_at(q: vec3<f32>, over: f32, under: f32) -> i32 {
    let count = min(u32(rm.head.x), 128u);
    let eye = p.camera_pos;
    sunk = 0.0;
    for (var i = 0u; i < count; i = i + 1u) {
        let r = rm.rooms[i];
        let b = rm.boxes[i];
        let c = rm.ceilings[i];
        // How far the place and the camera are above the ceiling.
        let high = q.z - dot(c.xy, q.xy - b.xy) - c.z + ABOVE_CEILING;
        let eye_high = eye.z - dot(c.xy, eye.xy - b.xy) - c.z + ABOVE_CEILING;
        let from_above = eye_high > 0.0;
        if (q.z < r.x || high > select(ABOVE_CEILING + over, 0.0, from_above)) {
            continue;
        }
        // Above it, the place in the ceiling the camera looks through counts.
        let at = select(q.xy, mix(q.xy, eye.xy, high / max(high - eye_high, 1.0e-4)), high > 0.0);
        if (any(at < b.xy) || any(at > b.zw)) {
            continue;
        }
        var inside = false;
        let first = u32(r.y);
        let last = min(first + u32(r.z), 512u);
        for (var k = first; k < last; k = k + 1u) {
            let e = rm.edges[k];
            let d = e.zw - e.xy;
            let t = clamp(dot(at - e.xy, d) / max(dot(d, d), 1e-12), 0.0, 1.0);
            if (length(at - e.xy - d * t) < rm.head.z) {
                inside = true;
                break;
            }
            if ((e.y > at.y) != (e.w > at.y) && at.x < e.x + (at.y - e.y) / d.y * d.x) {
                inside = !inside;
            }
        }
        if (inside && from_above && high > -under) {
            sunk = max(sunk, -high);
        } else if (inside) {
            return i32(i);
        }
    }
    return -1;
}

fn indoors(q: vec3<f32>) -> bool {
    return room_at(q, 0.0, 0.0) >= 0;
}

// What the environment gives a room: its share of the light on a level face outside, almost without the
// sky's colour, a little more on what looks up than on what looks down.
fn room_light(n: vec3<f32>) -> vec3<f32> {
    let e = max(sh_irradiance(vec3<f32>(0.0, 0.0, 1.0)), vec3<f32>(0.0));
    let grey = dot(e, vec3<f32>(0.2126, 0.7152, 0.0722));
    return mix(vec3<f32>(grey), e, 0.2) * (rm.head.y * (1.0 + 0.15 * n.z));
}

const LIT_PI: f32 = 3.14159265358979323846;

// The texels along a side of the sun's map.
fn sun_size() -> f32 {
    return f32(textureDimensions(sun_map).x) * fr.sun.w;
}

// One where the sun's map has nothing nearer to the sun than `depth` in the texel the place `at` is in.
fn sun_tap(at: vec2<f32>, depth: f32) -> f32 {
    let edge = f32(textureDimensions(sun_map).x);
    let q = clamp(at, vec2<f32>(0.0), vec2<f32>(edge * fr.sun.w - 0.5)) / edge;
    let layer = floor(q);
    // The Nearest, ClampToEdge sampler picks the texel the uv is in.
    return textureSampleCompareLevel(sun_map, shadow_cmp, q - layer, i32(layer.y * fr.sun.w + layer.x), depth);
}

// One when the sun reaches the fragment, zero when the stored sun depth occludes it.
fn lit_sun_visibility(wpos: vec3<f32>, n: vec3<f32>) -> f32 {
    let at = off_the_face(fr.sun_vp, sun_size(), fr.sun.x, wpos, n);
    let clip = fr.sun_vp * vec4<f32>(at, 1.0);
    if (clip.w <= 0.0) {
        return 1.0;
    }
    let ndc = clip.xyz / clip.w;
    let uv = vec2<f32>(ndc.x * 0.5 + 0.5, 0.5 - ndc.y * 0.5);
    if (uv.x < 0.0 || uv.x > 1.0 || uv.y < 0.0 || uv.y > 1.0 || ndc.z < 0.0 || ndc.z > 1.0) {
        return 1.0;
    }
    return sun_tap(uv * sun_size(), ndc.z - fr.sun.x);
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

// How far the ray to the sun goes from `q` to the ceiling, whose height is `ceiling`.w above its slopes along x and
// y, when it gains `climb` on it with each metre.
fn to_ceiling(q: vec3<f32>, ceiling: vec4<f32>, climb: f32) -> f32 {
    return (dot(ceiling.xy, q.xy) + ceiling.w - q.z) / climb;
}

// The share of the sun that reaches `wpos` on a face with normal `n` in space `room` (-1 outdoors), from the 3 x 3
// texels of the map around. The map is exact in the middle of a texel, so the plane of the face is carried on to
// there, and what is stored is the face itself, something nearer to the sun or something farther away. Farther
// away the face has ended: that says nothing about the light on it. So do places of the plane above the room's
// ceiling, where the same wall may go on in the sun. What is hardly nearer, for how far off it lies, may be a
// lit face that meets this one and counts a quarter; what is no higher than `wpos` cannot shade it. In the rim of
// the map, which holds only shadows of things the map was not fitted to (shadow.rs `FIT_MARGIN`), they fade.
fn sun_share(wpos: vec3<f32>, n: vec3<f32>, room: i32, q: vec3<f32>) -> f32 {
    // A sun map built only for the probe grids shadows the room's own faces: outdoors, and
    // faces the 0.1 m reach claims but the grid box does not hold, the direct sun stays as it
    // was without a map (`fr.ext.w`).
    if (fr.ext.w > 0.5 && (room < 0 || !grid_covers(q, room))) {
        return 1.0;
    }
    let clip = fr.sun_vp * vec4<f32>(wpos, 1.0);
    if (clip.w <= 0.0) {
        return 1.0;
    }
    let ndc = clip.xyz / clip.w;
    let uv = vec2<f32>(ndc.x * 0.5 + 0.5, 0.5 - ndc.y * 0.5);
    if (any(uv < vec2<f32>(0.0)) || any(uv > vec2<f32>(1.0)) || ndc.z < 0.0 || ndc.z > 1.0) {
        return 1.0;
    }
    let rim = min(uv, vec2<f32>(1.0) - uv);
    let held = smoothstep(0.0, 0.07, min(rim.x, rim.y));
    let size = sun_size();
    let step = plane_step(fr.sun_vp, size, n);
    let middle = floor(uv * size) + vec2<f32>(0.5);
    let part = uv * size - middle;
    let across = vec3<f32>(fr.sun_vp[0].x, fr.sun_vp[1].x, fr.sun_vp[2].x);
    let up = vec3<f32>(fr.sun_vp[0].y, fr.sun_vp[1].y, fr.sun_vp[2].y);
    let away = vec3<f32>(fr.sun_vp[0].z, fr.sun_vp[1].z, fr.sun_vp[2].z);
    let metre = length(away);
    let sunward = -away / metre;
    // From one texel to the next along the plane, in metres.
    let right = across * (2.0 / (size * dot(across, across))) + away * (step.x / (metre * metre));
    let down = away * (step.y / (metre * metre)) - up * (2.0 / (size * dot(up, up)));
    // A texel's width, and how much farther than the plane is still the face: a hollow one leaves its plane a
    // little. What is nearer by less than the bias does not shade it, or the back of a thin board that shows
    // along its rim would be a dark line.
    let texel = 2.0 * metre / (size * min(length(across), length(up)));
    let close = min(fr.sun.x, 0.5 * texel);

    // Outdoors it is far away.
    var ceiling = vec4<f32>(0.0, 0.0, 0.0, 1.0e6);
    if (room >= 0) {
        let c = rm.ceilings[room];
        ceiling = vec4<f32>(c.xy, 0.0, c.z - dot(c.xy, rm.boxes[room].xy) - ABOVE_CEILING);
    }
    let climb = max(sunward.z - dot(ceiling.xy, sunward.xy), 1.0e-3);

    // The first look goes to the middle and the corners, then to the rest. Where the five agree, which is almost
    // everywhere, that is the answer.
    var opens = 0u;
    var counted = 0u;
    for (var i = 0u; i < 9u; i = i + 1u) {
        if (i == 5u && (opens == 0u || opens == counted)) {
            break;
        }
        let k = i * 2u % 9u;
        let o = vec2<f32>(f32(k % 3u), f32(k / 3u)) - vec2<f32>(1.0);
        let d = o - part;
        let q = wpos + right * d.x + down * d.y;
        let roof = to_ceiling(q, ceiling, climb) * metre;
        if (roof < 0.002 * metre) {
            continue;
        }
        counted = counted | (1u << k);
        let least = min(max(fr.sun.x, (wpos.z - q.z) / sunward.z * metre), 0.5 * roof);
        if (sun_tap(middle + o, ndc.z + dot(d, step) - least) > 0.5) {
            opens = opens | (1u << k);
        }
    }
    if (opens == 0u) {
        return 1.0 - held;
    }
    if (opens == counted) {
        return 1.0;
    }
    var lit = 0.0;
    var dark = 0.0;
    for (var k = 0u; k < 9u; k = k + 1u) {
        if ((counted & (1u << k)) == 0u) {
            continue;
        }
        let o = vec2<f32>(f32(k % 3u), f32(k / 3u)) - vec2<f32>(1.0);
        let d = o - part;
        let e = abs(d);
        let w = select(0.5 * (vec2<f32>(1.5) - e) * (vec2<f32>(1.5) - e), vec2<f32>(0.75) - e * e, e < vec2<f32>(0.5));
        let depth = ndc.z + dot(d, step);
        if ((opens & (1u << k)) != 0u) {
            lit = lit + w.x * w.y * mix(1.0, 0.02, sun_tap(middle + o, depth + close));
        } else {
            let q = wpos + right * d.x + down * d.y;
            let near = max(max(fr.sun.x, (wpos.z - q.z) / sunward.z * metre), 4.0 * texel * length(d));
            let least = min(near, 0.5 * to_ceiling(q, ceiling, climb) * metre);
            dark = dark + w.x * w.y * mix(1.0, 0.25, sun_tap(middle + o, depth - least));
        }
    }
    // A texel covers a long stretch of a face the sun grazes: narrow shadows blend there instead of making a pattern.
    let half = mix(0.5, 0.2, smoothstep(0.1, 0.5, abs(dot(n, sunward))));
    return mix(1.0, smoothstep(0.5 - half, 0.5 + half, lit / (lit + dark)), held);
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
    let b = rm.boxes[i32(rm.rooms[room].w)];
    let c = rm.ceilings[room];
    let low = rm.rooms[room].x;
    let top = dot(c.xy, wpos.xy - rm.boxes[room].xy) + c.z;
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
fn surroundings(r: vec3<f32>, rough: f32, wpos: vec3<f32>, room: i32, n: vec3<f32>) -> vec3<f32> {
    let sky = fr.ext.y > 0.5;
    if (room >= 0) {
        if (sky && grid_on(room) && grid_covers(wpos + n * 0.05, room)) {
            let faces = grid_faces(wpos + n * 0.05, room);
            if (grid_has) {
                return grid_weighted(faces, r) / LIT_PI * room_shade(r, rough, wpos, room);
            }
        }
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
// shows it as wide as a slightly rough one. One without a shadow map may be in another room: it has none.
fn metal_glint(i: u32, wpos: vec3<f32>, n: vec3<f32>, v: vec3<f32>, f0: vec3<f32>, rough: f32) -> vec3<f32> {
    if (lu.lights[i].shadow.x < 0.0) {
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

// Hook [p19-env-raster]: the ambient term of the lit pipelines. In a room with a probe grid the
// grid is the irradiance (sky through the windows plus what bounced, worked out by the solver);
// the sun and the lamps stay the direct terms of `fs`, so nothing is counted twice. The point is
// stepped 5 cm along the normal first, and only the room's own probes are read.
fn lit_ambient(albedo: vec3<f32>, metallic: f32, n: vec3<f32>, wpos: vec3<f32>, room: i32) -> vec3<f32> {
    if (physical()) {
        if (room >= 0 && grid_on(room) && grid_covers(wpos + n * 0.05, room)) {
            let faces = grid_faces(wpos + n * 0.05, room);
            if (grid_has) {
                return albedo / LIT_PI * grid_weighted(faces, n) * (1.0 - metallic * 0.5);
            }
        }
        if (fr.ext.y > 0.5) {
            let sky = select(max(sh_irradiance(n), vec3<f32>(0.0)), room_light(n), room >= 0);
            return albedo / LIT_PI * sky * (1.0 - metallic * 0.5);
        }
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
    let across = dpdx(v.wpos);
    let along = dpdy(v.wpos);
    if (s.keep != 0u) {
        return vec4<f32>(s.direct, s.alpha);
    }
    let albedo = s.albedo;
    var direct = s.direct;

    // Just off the face, on the side that is seen; a pane sits deep in its wall. A glass house shows all
    // rooms at once.
    var room = -1;
    var room_q = v.wpos;
    if (p.style != 3u) {
        // Fills are drawn a little farther off than they are, the ceiling at a slant most: of a wall that goes on
        // behind it a line of a pixel or two shows. It is on the camera's side of the ceiling.
        let line = select(0.0, 3.0 * (abs(across.z) + abs(along.z)), abs(face.z) < 0.5);
        room_q = v.wpos + face * select(OFF_THE_FACE, 0.3, glass_on());
        room = room_at(room_q, min(line, 0.05), min(line, 0.3));
    }
    let inside = room >= 0;
    // A sun map built only for the probe grids serves the shaded styles; the others (and the
    // shaded model under a drawing) keep the unshadowed direct sun they had without a map.
    if (fr.sun.y > 0.5 && fr.sun.z > 0.5 && any(direct > vec3<f32>(0.0)) && !(fr.ext.w > 0.5 && (drawn() || (p.style != 0u && p.style != 1u)))) {
        // Leaves and blades are smaller than a texel of the map, which says where one is and not where its
        // shadow ends.
        if (drawn() || (p.flags & (4u | 256u)) != 0u) {
            direct = direct * step(0.5, lit_sun_visibility(v.wpos, face));
        } else {
            // Of a wall that shows below the ceiling it stands on, what would be seen of it on the ceiling.
            let lift = select(0.0, sunk + 0.002, sunk > 0.0 && room < 0);
            direct = direct * sun_share(v.wpos + vec3<f32>(0.0, 0.0, lift), face, room, room_q);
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
    var ambient = lit_ambient(albedo, s.metallic, s.n, v.wpos, room);
    if (mirrors) {
        let around = surroundings(reflect(-to_eye, s.n), s.rough, v.wpos, room, s.n);
        let own = around * metal_mirror(albedo, s.rough, max(dot(s.n, to_eye), 0.0));
        ambient = mix(lit_ambient(albedo, 0.0, s.n, v.wpos, room), own, s.metallic);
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
