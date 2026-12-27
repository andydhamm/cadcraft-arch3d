// Path tracer: the entry points and hook stubs.
//
// The hooks below are part of the shared WGSL kernel; later packages fill the stubs, while the
// traversal, BSDF, lights and kernel code here stays byte-identical across both kernels.
//
// trace_main: one invocation per pixel adds frame.spp_this_pass samples to accum (rgb sum, w
// count): a camera ray through a jittered point of the pixel (frame.inv_view_proj), then a path:
// emission seen (camera-only emitters at depth 0 only), next-event estimation at each diffuse or
// glossy vertex (every light with a visibility() shadow ray, the sun, area lights with MIS), the
// sky on a miss, frame.bounces full bounces then Russian roulette (survival = max throughput
// component, capped at 0.95) up to MAX_PATH_DEPTH; bounces 0 = direct light only. On a pixel's
// first sample it writes the AOVs. A sample is fully determined by (pixel, sample index, seed).
//
// irradiance_main: one invocation per probe adds frame.spp_this_pass samples of the irradiance at
// probes[i] (rgb lux in accum[i]): direct light from every light and the sun with shadow rays,
// plus, with bounces > 0, cosine-sampled paths times π.
//
// Accumulator layout (n = width * height): accum[i] = (radiance sum rgb, sample count) and
// accum[n + i] = (luminance-squared sum, hit count, clamp-loss luminance sum, adaptive state: 0
// active, 1 converged). aov[2i].w = 0 on a miss, 1 + the first hit's roughness on a hit.
// PHOTO_PICTURE and PHOTO_WINDOWS add a part each after these (common.wgsl).
// Under PHOTO_ADAPTIVE a converged pixel returns at once and a pixel's sample index is its own
// count u32(accum[i].w) + k; otherwise frame.sample_base + k.
//
// [p22] Hook files (documented stubs, inert with every option off): lens (camera_ray), edges
// (pt_round_edge), variation (pt_vary), bsdf_ext, bsdf_trans, sun_disc, clamp (pt_clamp).
//
// traverse_test_main: for the traversal test, probes[i] is a ray (point = origin, normal =
// direction) and accum[i] = (t, bitcast tri, u, v) of trace(origin, dir, PT_INF).

// Set for a still with PHOTO_PICTURE or PHOTO_WINDOWS (shaders.rs `Extras`): any other does without the steps.
override LOOKS_OUT: bool = false;

// Up to this many lights are all sampled at every vertex; more, and one chosen uniformly is.
const ALL_LIGHTS_MAX: u32 = 16u;
// Frame photo flag (tracer.rs `PHOTO_AOV_MEAN`): the guides are sums over all samples, not sample 0's.
const PHOTO_AOV_MEAN: u32 = 512u;

// How the previous ray treats the area lights it meets.
const AREA_SEEN: u32 = 0u; // visible as they are (camera ray, after a delta lobe)
const AREA_MIS: u32 = 1u; // weighted against the light sample
const AREA_SKIP: u32 = 2u; // already counted by a direct estimate

fn power_heuristic(a: f32, b: f32) -> f32 {
    let a2 = a * a;
    let b2 = b * b;
    if (!(a2 + b2 > 0.0)) {
        return 0.0;
    }
    return a2 / (a2 + b2);
}

fn finite_rgb(c: vec3<f32>) -> bool {
    return c.x == c.x && c.y == c.y && c.z == c.z && abs(c.x) < PT_INF && abs(c.y) < PT_INF && abs(c.z) < PT_INF;
}

// Where the ray o + t d crosses area light l's rectangle from the front: t, or -1. The cosine at
// the light comes back through cos_l.
fn area_hit(l: Light, o: vec3<f32>, d: vec3<f32>, cos_l: ptr<function, f32>) -> f32 {
    if (l.kind != LIGHT_AREA || l.ies_v > 0u) {
        return -1.0;
    }
    let denom = dot(d, l.direction);
    if (!(denom < -1.0e-6)) {
        return -1.0;
    }
    let t = dot(l.position - o, l.direction) / denom;
    if (!(t > PT_EPS)) {
        return -1.0;
    }
    var axis = l.axis;
    var side = cross(l.direction, axis);
    let side_len = length(side);
    if (side_len < 1.0e-6) {
        let b = onb(l.direction);
        axis = b[0];
        side = b[1];
    } else {
        side = side / side_len;
    }
    let q = o + d * t - l.position;
    if (abs(dot(q, axis)) > 0.5 * l.width || abs(dot(q, side)) > 0.5 * l.length) {
        return -1.0;
    }
    *cos_l = -denom;
    return t;
}

// The radiance of the area lights a ray meets before t_hit (< 0: nothing else), weighted by `mode`.
// `behind` is the way from the last surface that scattered to `o`: only clear glass is between.
// prev_pdf is the BSDF pdf of the ray's direction; sel the probability a light sample picks a light.
fn area_lights_seen(o: vec3<f32>, d: vec3<f32>, t_hit: f32, behind: f32, mode: u32, prev_pdf: f32, sel: f32) -> vec3<f32> {
    var sum = vec3<f32>(0.0);
    if (mode == AREA_SKIP) {
        return sum;
    }
    let limit = select(t_hit, PT_INF, t_hit < 0.0);
    let count = min(arrayLength(&lights), frame.light_count);
    for (var i = 0u; i < count; i = i + 1u) {
        var cos_l = 0.0;
        let l = lights[i];
        let t = area_hit(l, o, d, &cos_l);
        if (t < 0.0 || t >= limit) {
            continue;
        }
        var w = 1.0;
        if (mode == AREA_MIS) {
            let pdf_l = sel * (t + behind) * (t + behind) / (l.width * l.length * cos_l);
            w = power_heuristic(prev_pdf, pdf_l);
        }
        sum = sum + l.rgb * w;
    }
    return sum;
}

// The lights one vertex samples: all (weight 1) when there are few, else one chosen uniformly
// (weight light_count).
struct Pick { first: u32, count: u32, weight: f32 };

fn pick_lights(r: ptr<function, Rng>) -> Pick {
    var p: Pick;
    let n = min(arrayLength(&lights), frame.light_count);
    p.first = 0u;
    p.count = n;
    p.weight = 1.0;
    if (n > ALL_LIGHTS_MAX) {
        p.first = min(u32(rand(r) * f32(n)), n - 1u);
        p.count = 1u;
        p.weight = f32(n);
    }
    return p;
}

fn light_shadow_limit(light: Light, s: LightSample) -> f32 {
    var d = select(s.dist - PT_EPS, s.dist - 0.03, light.kind == LIGHT_STRIP);
    if (HAS_LAMPS && light.kind == LIGHT_GLOW) {
        // Short of the glowing surface itself.
        d = s.dist * 0.999 - PT_EPS;
    }
    return max(d, 0.0);
}

// What of the sample s of `light` reaches o: the shadow ray, which a lamp's own shut model lets through.
fn light_arrives(o: vec3<f32>, light: Light, s: LightSample) -> vec3<f32> {
    if (HAS_LAMPS && light.kind <= LIGHT_SPOT) {
        pt_shell = light.width;
    }
    let v = visibility(o, s.dir, light_shadow_limit(light, s));
    if (HAS_LAMPS) {
        pt_shell = 0.0;
    }
    return v;
}

// What the glow of a surface counts that a ray meets `dist` from the last surface that scattered, at cosine
// cos_l: the light samples of that surface (their density prev_pdf's rival) stand for the rest.
fn glow_weight(glow: vec3<f32>, dist: f32, cos_l: f32, mode: u32, prev_pdf: f32, sel: f32) -> f32 {
    if (mode == AREA_SEEN) {
        return 1.0;
    }
    if (mode == AREA_SKIP) {
        return 0.0;
    }
    let whole = lights[max(min(arrayLength(&lights), frame.light_count), 1u) - 1u].length;
    return power_heuristic(prev_pdf, sel * light_luminance(glow) * dist * dist / (whole * max(cos_l, 1.0e-5)));
}

// The radiance a vertex p (normal n, viewer direction wo) reflects toward wo of the light from the
// lights and the sun.
fn direct_light(m: Material, p: vec3<f32>, n: vec3<f32>, wo: vec3<f32>, r: ptr<function, Rng>) -> vec3<f32> {
    var sum = vec3<f32>(0.0);
    let o = pt_offset(p, select(n, trans_near(m, n, wo), trans_active(m)));
    let pick = pick_lights(r);
    for (var k = 0u; k < pick.count; k = k + 1u) {
        let u = vec2<f32>(rand(r), rand(r));
        let s = light_sample(pick.first + k, o, u);
        if (!(light_luminance(s.li) > 0.0) || !(s.pdf > 0.0)) {
            continue;
        }
        let f = bsdf_eval(m, n, wo, s.dir);
        if (!(light_luminance(f) > 0.0)) {
            continue;
        }
        let light = lights[pick.first + k];
        let start = pt_offset(p, trans_shadow_normal(m, n, wo, s.dir));
        var ray = s;
        if (HAS_LAMPS && light.kind == LIGHT_GLOW && trans_active(m)) {
            // The ray may start on the other side of the surface than the sample was taken from, nearer to the light:
            // it goes to the same point, or it would end in the glowing surface.
            let to = o + s.dir * s.dist - start;
            ray.dist = length(to);
            ray.dir = to / max(ray.dist, 1.0e-9);
        }
        let v = light_arrives(start, light, ray);
        if (!(light_luminance(v) > 0.0)) {
            continue;
        }
        var w = 1.0;
        if (s.delta == 0u) {
            w = power_heuristic(s.pdf / pick.weight, bsdf_pdf(m, n, wo, s.dir));
        }
        sum = sum + f * s.li * v * (pick.weight * w / s.pdf);
    }
    let sun = sun_sample_at(r);
    if (light_luminance(sun.li) > 0.0) {
        let f = bsdf_eval(m, n, wo, sun.dir);
        if (light_luminance(f) > 0.0) {
            // A disc sun (delta 0) is weighted against the BSDF ray that reaches it (sun_disc_seen).
            let w = select(1.0, power_heuristic(sun.pdf, bsdf_pdf(m, n, wo, sun.dir)), sun.delta == 0u);
            let o = pt_offset(p, trans_shadow_normal(m, n, wo, sun.dir));
            sum = sum + f * sun.li * sun_visibility(o, sun.dir) * w;
        }
    }
    sum = sum + env_direct(m, p, n, wo, r) + moon_direct(m, p, n, wo);
    return sum;
}

// One texel of normal map `layer` (`frame.tex`: texel offset, edge, count) as a tangent-space vector;
// the coordinates wrap. The texels are RGBA8 packed one per aux word, red in the low byte.
fn normal_texel(layer: u32, x: i32, y: i32) -> vec3<f32> {
    let edge = i32(frame.tex.y);
    let xi = u32(((x % edge) + edge) % edge);
    let yi = u32(((y % edge) + edge) % edge);
    let i = frame.tex.x + layer * frame.tex.y * frame.tex.y + yi * frame.tex.y + xi;
    if (i >= arrayLength(&ies)) {
        return vec3<f32>(0.0, 0.0, 1.0);
    }
    let c = unpack4x8unorm(bitcast<u32>(ies[i]));
    return c.xyz * 2.0 - vec3<f32>(1.0);
}

// The bilinear wrapped fetch of normal map `layer` of the aux buffer at `uv`.
fn aux_normal(layer: u32, uv: vec2<f32>) -> vec3<f32> {
    let st = uv * f32(frame.tex.y) - vec2<f32>(0.5);
    let f = floor(st);
    let w = st - f;
    let x0 = i32(f.x);
    let y0 = i32(f.y);
    let a = mix(normal_texel(layer, x0, y0), normal_texel(layer, x0 + 1, y0), w.x);
    let b = mix(normal_texel(layer, x0, y0 + 1), normal_texel(layer, x0 + 1, y0 + 1), w.x);
    return mix(a, b, w.y);
}

// [p19-normal-maps-render] The shading normal at barycentrics (u, v) of triangle `tri`, the one being shaded; `n` is the
// geometric normal facing the ray. A triangle with a normal map (`Tri._pad` = its UVs' offset in the
// aux buffer + 1; the map is a layer of `map_data`, or its material's `_pad` = a map of the aux
// buffer + 1) gets the UVs interpolated, a tangent frame from the edges and the UV deltas (the same
// frame as the raster's: dP/du and dP/dv, both scaled by one over the longer), the map's vector,
// the perturbed normal, flipped to `n`'s side. A degenerate UV mapping, or no map, returns `n`.
fn pt_shading_normal(tri: u32, n: vec3<f32>, u: f32, v: f32) -> vec3<f32> {
    if ((frame.flags & FRAME_NORMAL_MAPS) == 0u) {
        return n;
    }
    let t = shaded_tri(tri);
    if (t._pad == 0u || t._pad + 5u > arrayLength(&ies)) {
        return n;
    }
    let uv = map_uv(t, u, v);
    var nt = map_normal(t, uv);
    if (nt.z == 0.0) {
        let layer1 = materials[t.material]._pad;
        if (layer1 == 0u || layer1 > frame.tex.z) {
            return n;
        }
        nt = aux_normal(layer1 - 1u, uv);
    }
    let uv0 = map_corner(t, 0u);
    let d1 = map_corner(t, 1u) - uv0;
    let d2 = map_corner(t, 2u) - uv0;
    let det = d1.x * d2.y - d2.x * d1.y;
    if (!(abs(det) > 1.0e-12)) {
        return n;
    }
    let r = 1.0 / det;
    let tangent = (t.e1 * d2.y - t.e2 * d1.y) * r;
    let bitangent = (t.e2 * d1.x - t.e1 * d2.x) * r;
    let longest = max(length(tangent), length(bitangent));
    if (!(longest > 1.0e-12)) {
        return n;
    }
    // The relief stands toward the viewer whichever way the picture lies on the face.
    var mapped = tangent / longest * nt.x + bitangent / longest * nt.y + n * nt.z;
    if (!(dot(mapped, mapped) > 1.0e-12)) {
        return n;
    }
    mapped = normalize(mapped);
    if (dot(mapped, n) < 0.0) {
        mapped = -mapped;
    }
    return mapped;
}

// The shading normal `n` of a face with the normal `face`, bent back where it leans away from the viewer (toward
// `wo`) until that just sees it: a relief looked at from a shallow angle would have black patches of what is turned
// away and reflects nothing.
fn seen_normal(n: vec3<f32>, face: vec3<f32>, wo: vec3<f32>) -> vec3<f32> {
    let least = min(0.1, dot(face, wo));
    let seen = dot(n, wo);
    if (seen >= least) {
        return n;
    }
    // The part square to the viewer keeps its direction.
    let across = n - wo * seen;
    let long = length(across);
    if (!(long > 1.0e-6)) {
        return face;
    }
    return across * (sqrt(1.0 - least * least) / long) + wo * least;
}

// The angle (radians) one pixel spans, or for a path that starts on a surface a wide one.
fn first_spread(start_depth: u32) -> f32 {
    return select(0.25, 2.0 * frame.lens2.y / f32(max(frame.size.y, 1u)), start_depth == 0u);
}

// How wide the cone of rays is after a bounce: a direction drawn with density `pdf` stands for
// about 1 / pdf steradians, of which a quarter of the width is blurred.
fn bounce_spread(spread: f32, s: BsdfSample) -> f32 {
    if (s.specular != 0u) {
        return spread;
    }
    return max(spread, min(0.25 / sqrt(PT_PI * max(s.pdf, 1.0e-6)), 0.5));
}

// Clear glass: what a ray only passes or mirrors in.
fn clear_glass(m: Material) -> bool {
    let glass = (m.flags & MAT_GLASS) != 0u && !trans_active(m);
    return glass;
}

// How far from `o` the way along `d` leaves the building for the open air: past the nearest of the exits
// (scene_gpu.rs `push_exits`) that it crosses outwards, PT_INF where it crosses none.
fn leaves_at(o: vec3<f32>, d: vec3<f32>) -> f32 {
    var nearest = PT_INF;
    let count = u32(ies[frame.photo.w]);
    for (var i = 0u; i < count; i = i + 1u) {
        let e = frame.photo.w + 1u + 12u * i;
        let q = o - vec3<f32>(ies[e], ies[e + 1u], ies[e + 2u]);
        let out = vec3<f32>(ies[e + 3u], ies[e + 4u], ies[e + 5u]);
        let speed = dot(d, out);
        if (!(speed > 0.0)) {
            continue;
        }
        let t = -dot(q, out) / speed;
        let at = q + d * t;
        let along = dot(at, vec3<f32>(ies[e + 6u], ies[e + 7u], ies[e + 8u]));
        let up = dot(at, vec3<f32>(ies[e + 9u], ies[e + 10u], ies[e + 11u]));
        if (t > 0.0 && min(along, up) >= 0.0 && max(along, up) <= 1.0) {
            nearest = min(nearest, t);
        }
    }
    return nearest;
}

// The least share of the samples of a pixel that show what a window pane mirrors. Outdoors that is often far
// brighter than the room behind, and the few samples the pane's own share gives it leave it grainy.
const PANE_LEAST: f32 = 0.3;

// What decides on a pixel's first pane whether a sample is mirrored: spread evenly over a pixel's samples, so
// that as many are as should be.
var<private> pt_split: f32;

// Whether a path looks through the glass it starts at: not yet, it does, or it has or need not.
const LOOK_NOT: u32 = 0u;
const LOOK_ON: u32 = 1u;
const LOOK_DONE: u32 = 2u;

// What a path adds up to and what its first hit looked like, seen through clear glass.
// `loss` is the luminance the firefly clamp removed (clamp.wgsl); `roughness` the first hit's.
// `picture` and `taken` are what the parts of PHOTO_PICTURE and PHOTO_WINDOWS sum.
struct PathResult { radiance: vec3<f32>, albedo: vec3<f32>, normal: vec3<f32>, t: f32, hit: u32, loss: f32, roughness: f32, picture: vec4<f32>, taken: vec3<f32> };

// The radiance arriving along the ray (o, d) (unit d) of a path that has made start_depth
// vertices; `mode` and `prev_pdf` say how its first segment treats area lights, and `look` LOOK_NOT that
// the guides are wanted.
fn path_radiance(o_in: vec3<f32>, d_in: vec3<f32>, start_depth: u32, mode_in: u32, prev_pdf_in: f32, look_in: u32, r: ptr<function, Rng>) -> PathResult {
    var res: PathResult;
    res.radiance = vec3<f32>(0.0);
    res.albedo = vec3<f32>(0.0);
    res.normal = vec3<f32>(0.0);
    res.t = 0.0;
    res.hit = 0u;
    res.loss = 0.0;
    res.roughness = 0.0;
    res.picture = vec4<f32>(0.0);
    res.taken = vec3<f32>(0.0);
    let picture = LOOKS_OUT && (frame.photo.x & PHOTO_PICTURE) != 0u;
    // Whether the camera sees along the path: it has only gone on through glass and been mirrored so far. How far
    // off it leaves the building on its way, whether it is within a pane, whether it has left, and what it had
    // added up to by then.
    var sees = LOOKS_OUT && (frame.photo.x & PHOTO_WINDOWS) != 0u;
    var exit = PT_INF;
    if (LOOKS_OUT && sees) {
        exit = leaves_at(o_in, d_in);
    }
    var within = false;
    var outdoors = false;
    var indoor_light = vec3<f32>(0.0);
    // Whether glass has mirrored the path, and what the panes before here let through straight on: a
    // path that glass mirrors says nothing about what is behind it, so a picture there has no noise.
    var turned = false;
    var clear = vec3<f32>(1.0);
    // The clamp's running loss, a plain local: a pointer to a member of `res` does not translate.
    var clamp_loss = 0.0;
    var o = o_in;
    var d = d_in;
    var mode = mode_in;
    var prev_pdf = prev_pdf_in;
    var throughput = vec3<f32>(1.0);
    // [p22] Absorption per metre inside a tinted MAT_TRANS solid (0 outside), see trans_sigma.
    var inside_sigma = vec3<f32>(0.0);
    let n_lights = min(arrayLength(&lights), frame.light_count);
    let sel = select(1.0 / f32(max(n_lights, 1u)), 1.0, n_lights <= ALL_LIGHTS_MAX);
    // Clear glass bends nothing: a path that goes on beyond a pane as it came still stands for what the
    // light samples of the surface before the pane stand for, and the pane is no bounce. `aim`,
    // `aim_mode` and `behind` are that surface's direction, mode and distance; `passed` counts the
    // glass faces and `mirrored` says that glass, not the way straight on, has sent the path here.
    var aim = d;
    var aim_mode = mode;
    var behind = 0.0;
    var passed = 0u;
    var mirrored = false;
    // Whether the camera sees along the path but for frosted glass (LIGHT_GLOW).
    var veiled = start_depth == 0u;
    // For the guides: what the first pane mirrors of the next surface, 0 when that is not wanted.
    var reflected = 0.0;
    // How far a look through the glass the path starts at has come, for the guides: straight on to the
    // first other surface, and then the path begins again. One call of `trace` serves both: with another
    // for the look the kernel is several times slower on some cards.
    var look = look_in;
    var looked = 0.0;
    var faces = 0u;
    // The cone of rays this path stands for: its width at the ray's origin and how it widens.
    var width = 0.0;
    var spread = first_spread(start_depth);
    for (var depth = start_depth; depth < MAX_PATH_DEPTH; depth = depth + 1u) {
        let h = trace(o, d, PT_INF);
        if (look == LOOK_ON && h.t < 0.0) {
            // The pane itself stands against the sky.
            look = LOOK_DONE;
            o = o_in;
            width = 0.0;
            depth = start_depth - 1u;
            continue;
        }
        // The bounce this is, and as which the light met on the way counts.
        let bounce = depth - min(passed, depth);
        let seen_as = select(bounce, max(bounce, 1u), mirrored);
        if (h.t >= 0.0) {
            throughput = throughput * exp(-inside_sigma * h.t);
        }
        let straight = bounce == 0u && !mirrored;
        if (LOOKS_OUT && sees && !within && !outdoors && exit < PT_INF && look != LOOK_ON && (h.t < 0.0 || h.t > exit)) {
            outdoors = true;
            indoor_light = res.radiance;
        }
        res.radiance = res.radiance + pt_clamp(throughput * area_lights_seen(o, d, h.t, behind, mode, prev_pdf, sel), seen_as, &clamp_loss);
        if (h.t < 0.0) {
            if (straight && picture) {
                // The picture, beside the scene or behind glass, in place of the sky.
                res.picture = select(vec4<f32>(clear, 1.0), vec4<f32>(0.0), turned);
                break;
            }
            // The sky has no light sample, so every ray that escapes counts it.
            res.radiance = res.radiance + pt_clamp(throughput * env_escape(d, select(bounce, max(bounce, 1u), passed > 0u), mode, prev_pdf), seen_as, &clamp_loss);
            res.radiance = res.radiance + pt_clamp(throughput * sun_disc_seen(d, seen_as, mode, prev_pdf), seen_as, &clamp_loss);
            break;
        }
        width = width + spread * h.t;
        pt_cone = width;
        shade_tri(h.tri, h.copy);
        let tri = shaded_tri(h.tri);
        var n = tri.n;
        if (dot(n, d) > 0.0) {
            n = -n;
        }
        let face = n;
        n = pt_shading_normal(h.tri, n, h.u, h.v);
        let p = o + d * h.t;
        n = seen_normal(pt_round_edge(h.tri, n, p), face, -d);
        var m = pt_vary(pt_textured(materials[tri.material], h.tri, h.u, h.v), p);
        if ((m.flags & MAT_GLASS) != 0u && m.transmission < 1.0) {
            // Glass that lets through a share of the light is clear for as many of the paths.
            if (rand(r) < m.transmission) {
                m.transmission = 1.0;
            } else {
                m.flags = m.flags & ~MAT_GLASS;
            }
        }
        let glass = clear_glass(m);
        if (depth == 0u) {
            res.hit = 1u;
        }
        if (depth == 0u && look != LOOK_DONE) {
            if (look == LOOK_NOT || !glass) {
                res.albedo = select(m.albedo, vec3<f32>(1.0), glass);
                res.normal = n;
                res.t = looked + h.t;
                res.roughness = m.roughness;
            }
            if (glass || look == LOOK_ON) {
                faces = faces + 1u;
                look = select(LOOK_DONE, LOOK_ON, glass && faces <= 16u);
                let step = pt_eps(p);
                looked = select(0.0, looked + h.t + step, look == LOOK_ON);
                o = select(o_in, p + d * step, look == LOOK_ON);
                width = select(0.0, width, look == LOOK_ON);
                // What the look met is no light of the path.
                res.radiance = vec3<f32>(0.0);
                outdoors = false;
                clamp_loss = 0.0;
                depth = start_depth - 1u;
                continue;
            }
        }
        if (picture && !glass && bounce == 0u && !turned) {
            res.picture.w = 1.0;
        }
        if (bounce == 0u || (m.flags & MAT_EMIT_CAMERA_ONLY) == 0u || (HAS_LAMPS && veiled && (m.flags & MAT_GLOW) != 0u)) {
            var glow = m.emission;
            if (HAS_LAMPS && (m.flags & MAT_GLOW) != 0u) {
                glow = glow * glow_weight(glow, h.t + behind, abs(dot(d, tri.n)), mode, prev_pdf, sel);
            }
            res.radiance = res.radiance + pt_clamp(throughput * glow, seen_as, &clamp_loss);
        }
        // Glass and MAT_TRANS keep the true side of the surface (entering or leaving).
        let ns = select(n, tri.n, glass || trans_active(m));
        if (!glass) {
            veiled = veiled && (m.flags & MAT_FROSTED) != 0u;
            pt_veiled = veiled;
            res.radiance = res.radiance + pt_clamp(throughput * direct_light(m, p, select(n, tri.n, trans_active(m)), -d, r), seen_as, &clamp_loss);
        }
        if (frame.bounces == 0u && !glass) {
            break;
        }
        if (reflected > 0.0 && !glass) {
            res.albedo = res.albedo + m.albedo * reflected;
            reflected = 0.0;
        }
        let u = vec3<f32>(rand(r), rand(r), rand(r));
        var s: BsdfSample;
        if (glass && (m.flags & MAT_PANE) != 0u) {
            let first = depth == 0u;
            s = bsdf_sample_pane(m, ns, -d, select(u.x, pt_split, first), select(0.0, PANE_LEAST, first));
            if (first && (frame.photo.x & PHOTO_AOV_MEAN) != 0u) {
                // The guides show the pane as the eye does, the room behind it and what it mirrors.
                res.albedo = res.albedo * (1.0 - bsdf_luma(pane_mirrors(m, abs(dot(ns, d)))));
                reflected = select(0.0, bsdf_luma(s.weight), dot(s.dir, ns) * dot(d, ns) < 0.0);
            }
        } else {
            s = bsdf_sample(m, ns, -d, u);
        }
        if (!(s.pdf > 0.0) || !(light_luminance(s.weight) > 0.0)) {
            break;
        }
        // A leaning normal can send a path into the surface, where it is lost: such a one goes out again.
        let below = dot(s.dir, face);
        if (below < 0.0 && !glass && !trans_active(m)) {
            s.dir = s.dir - face * (2.0 * below);
        }
        throughput = throughput * s.weight;
        spread = bounce_spread(spread, s);
        inside_sigma = trans_inside_next(m, tri.n, -d, s.dir, inside_sigma);
        if (glass) {
            if (picture) {
                turned = turned || dot(s.dir, ns) * dot(d, ns) < 0.0;
                clear = clear * glass_face(m, abs(dot(aim, tri.n)));
            }
            passed = passed + 1u;
            behind = behind + h.t;
            // Inside the pane the way is bent; beyond it, it is the old one again or a mirrored one.
            mirrored = dot(s.dir, aim) < 0.99999;
            mode = select(aim_mode, AREA_SEEN, mirrored);
        } else {
            if (s.specular != 0u) {
                mode = AREA_SEEN;
            } else {
                mode = AREA_MIS;
                prev_pdf = s.pdf;
            }
            aim = s.dir;
            aim_mode = mode;
            behind = 0.0;
            mirrored = false;
        }
        // Step off the surface on the side the new direction leaves to, with an epsilon that scales
        // with the hit point's size so far-away horizon meshes do not self-shadow themselves.
        let off = select(tri.n, -tri.n, dot(s.dir, tri.n) < 0.0);
        o = pt_offset(p, off);
        d = s.dir;
        if (LOOKS_OUT && sees) {
            sees = s.specular != 0u;
            within = (glass || trans_active(m)) && dot(d, tri.n) < 0.0;
            exit = exit - h.t;
            // On its old way again beyond a pane, or on a new one.
            if (sees && !within && !outdoors && (mirrored || !glass)) {
                exit = leaves_at(o, d);
            }
        }
        if (!glass && bounce >= frame.bounces) {
            let q = min(max(throughput.x, max(throughput.y, throughput.z)), 0.95);
            if (!(rand(r) < q)) {
                break;
            }
            throughput = throughput / q;
        }
    }
    if (LOOKS_OUT && outdoors) {
        res.taken = (res.radiance - indoor_light) * frame.photo_f.w;
        res.radiance = res.radiance - res.taken;
    }
    res.loss = clamp_loss;
    return res;
}

@compute @workgroup_size(8, 8)
fn trace_main(@builtin(global_invocation_id) at: vec3<u32>) {
    let id = at.xy + vec2<u32>(frame.tile_x, frame.tile_y);
    if (id.x >= frame.size.x || id.y >= frame.size.y) {
        return;
    }
    let i = id.y * frame.size.x + id.x;
    let n_pixels = frame.size.x * frame.size.y;
    // [p22] Adaptive sampling: a converged pixel is done, and a pixel's sample index is its own count.
    var base = frame.sample_base;
    if ((frame.photo.x & PHOTO_ADAPTIVE) != 0u) {
        if (accum[n_pixels + i].w > 0.5) {
            return;
        }
        base = u32(accum[i].w);
    }
    var sum = vec3<f32>(0.0);
    var sq = 0.0;
    var hits = 0u;
    var loss = 0.0;
    var picture = vec4<f32>(0.0);
    var taken = vec3<f32>(0.0);
    // [p22g] Averaged guides (learned denoiser only): sums of albedo and normal over every sample; the
    // hit flag + roughness and the distance stay sample 0's. post.rs divides by the pixel's count.
    let aov_mean = (frame.photo.x & PHOTO_AOV_MEAN) != 0u;
    var albedo_sum = vec3<f32>(0.0);
    var normal_sum = vec3<f32>(0.0);
    var first_a = 0.0;
    var first_t = 0.0;
    for (var k = 0u; k < frame.spp_this_pass; k = k + 1u) {
        let s = base + k;
        var r = rng_new(i, s, frame.seed);
        // What the first pane does with the sample: spread evenly over a pixel's samples, as are the places in the
        // pixel below (together the R3 sequence), from a number of the pixel's own.
        pt_split = f32((pcg(i ^ frame.seed) + s * 2360945575u) >> 8u) * (1.0 / 16777216.0);
        var px = f32(id.x) + rand(&r);
        var py = f32(id.y) + rand(&r);
        if (aov_mean && s > 0u) {
            // For the denoiser every pixel is looked at in the same places. An edge then covers as much of a pixel
            // as of the next one along it: the denoiser takes chance differences for a wavy edge.
            px = f32(id.x) + f32((pcg(frame.seed ^ 0x5bd1e995u) + s * 3518319153u) >> 8u) * (1.0 / 16777216.0);
            py = f32(id.y) + f32((pcg(frame.seed ^ 0x27d4eb2fu) + s * 2882110345u) >> 8u) * (1.0 / 16777216.0);
        }
        let cam = camera_ray(px, py, &r);
        let res = path_radiance(cam.o, cam.d, 0u, AREA_SEEN, 0.0, select(LOOK_DONE, LOOK_NOT, aov_mean || s == 0u), &r);
        hits = hits + res.hit;
        if (LOOKS_OUT) {
            picture = picture + res.picture;
        }
        if (finite_rgb(res.radiance)) {
            if (LOOKS_OUT) {
                taken = taken + res.taken;
            }
            let l = dot(res.radiance, vec3<f32>(0.2126, 0.7152, 0.0722));
            sum = sum + res.radiance;
            sq = sq + l * l;
            if (res.loss == res.loss && res.loss < PT_INF) {
                loss = loss + res.loss;
            }
        }
        if (aov_mean) {
            if (finite_rgb(res.albedo) && finite_rgb(res.normal)) {
                albedo_sum = albedo_sum + res.albedo;
                normal_sum = normal_sum + res.normal;
            }
            if (s == 0u) {
                first_a = select(0.0, 1.0 + res.roughness, res.hit != 0u);
                first_t = res.t;
            }
        } else if (s == 0u) {
            aov[2u * i] = vec4<f32>(res.albedo, select(0.0, 1.0 + res.roughness, res.hit != 0u));
            aov[2u * i + 1u] = vec4<f32>(res.normal, res.t);
        }
    }
    if (aov_mean) {
        if (base == 0u) {
            aov[2u * i] = vec4<f32>(albedo_sum, first_a);
            aov[2u * i + 1u] = vec4<f32>(normal_sum, first_t);
        } else {
            let a = aov[2u * i];
            let nrm = aov[2u * i + 1u];
            aov[2u * i] = vec4<f32>(a.xyz + albedo_sum, a.w);
            aov[2u * i + 1u] = vec4<f32>(nrm.xyz + normal_sum, nrm.w);
        }
    }
    accum[i] = accum[i] + vec4<f32>(sum, f32(frame.spp_this_pass));
    accum[n_pixels + i].x = accum[n_pixels + i].x + sq;
    // The samples whose camera ray hit a surface, glass too.
    accum[n_pixels + i].y = accum[n_pixels + i].y + f32(hits);
    // The luminance the firefly clamp removed (clamp.wgsl).
    accum[n_pixels + i].z = accum[n_pixels + i].z + loss;
    if (!LOOKS_OUT) {
        return;
    }
    var part = 2u * n_pixels + i;
    if ((frame.photo.x & PHOTO_PICTURE) != 0u) {
        accum[part] = accum[part] + picture;
        part = part + n_pixels;
    }
    if ((frame.photo.x & PHOTO_WINDOWS) != 0u) {
        accum[part] = accum[part] + vec4<f32>(taken, 0.0);
    }
}

@compute @workgroup_size(64)
fn irradiance_main(@builtin(global_invocation_id) id: vec3<u32>) {
    if (id.x >= frame.probe_count) {
        return;
    }
    let probe = probes[id.x];
    let n = normalize(probe.normal);
    let o = pt_offset(probe.point, n);
    var sum = vec3<f32>(0.0);
    for (var k = 0u; k < frame.spp_this_pass; k = k + 1u) {
        var r = rng_new(id.x, frame.sample_base + k, frame.seed);
        var e = vec3<f32>(0.0);
        let pick = pick_lights(&r);
        for (var j = 0u; j < pick.count; j = j + 1u) {
            let s = light_sample(pick.first + j, o, vec2<f32>(rand(&r), rand(&r)));
            let cos_n = max(dot(n, s.dir), 0.0);
            if (!(light_luminance(s.li) > 0.0) || !(s.pdf > 0.0) || !(cos_n > 0.0)) {
                continue;
            }
            let light = lights[pick.first + j];
            let v = light_arrives(o, light, s);
            e = e + s.li * v * (cos_n * pick.weight / s.pdf);
        }
        let sun = sun_sample_at(&r);
        let cos_sun = max(dot(n, sun.dir), 0.0);
        if (light_luminance(sun.li) > 0.0 && cos_sun > 0.0) {
            e = e + sun.li * sun_visibility(o, sun.dir) * cos_sun;
        }
        e = e + env_irradiance(o, n, &r) + moon_irradiance(o, n);
        if (frame.bounces > 0u) {
            let u1 = rand(&r);
            let phi = 2.0 * PT_PI * rand(&r);
            let rad = sqrt(u1);
            let local = vec3<f32>(rad * cos(phi), rad * sin(phi), sqrt(max(0.0, 1.0 - u1)));
            let dir = normalize(onb(n) * local);
            let res = path_radiance(o, dir, 1u, AREA_SKIP, 0.0, LOOK_DONE, &r);
            e = e + PT_PI * res.radiance;
        }
        if (finite_rgb(e)) {
            sum = sum + e;
        }
    }
    accum[id.x] = accum[id.x] + vec4<f32>(sum, f32(frame.spp_this_pass));
}

@compute @workgroup_size(64)
fn traverse_test_main(@builtin(global_invocation_id) id: vec3<u32>) {
    if (id.x >= frame.probe_count) {
        return;
    }
    let ray = probes[id.x];
    let h = trace(ray.point, ray.normal, PT_INF);
    accum[id.x] = vec4<f32>(h.t, bitcast<f32>(h.tri), h.u, h.v);
}
