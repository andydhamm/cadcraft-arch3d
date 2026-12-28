struct Uniforms {
    view_proj: mat4x4<f32>,   // offset 0,  64 bytes (column-major)
    light_dir: vec3<f32>,     // offset 64
    ambient:   f32,           // offset 76
    albedo:    vec3<f32>,     // offset 80
    _pad:      f32,           // offset 92  -> total 96 bytes
};
@group(0) @binding(0) var<uniform> u: Uniforms;

// Per-draw material and per-frame sun (group 1, dynamic offset), 128 bytes. All zero in the
// reserved fields (tone_map .. normal_strength, clip_min .. _p7) is the pre-phase-19 look.
struct PbrUniforms {
    light_dir:     vec3<f32>,   // offset 0, toward the sun
    sun_intensity: f32,         // offset 12
    ambient:       f32,         // offset 16
    metallic:      f32,         // offset 20
    roughness:     f32,         // offset 24
    alpha:         f32,         // offset 28
    style:         u32,         // offset 32: 0 shaded, 1 shaded-edges, 2 hidden-line, 3 glass-house, 4 clay, 5 technical
    tone_map:      u32,         // offset 36
    normal_layer:  u32,         // offset 40
    flags:         u32,         // offset 44: 1 lambert, 2 clip, 4 holes, 8 normal map with green up, 16 sheer, 32 clear glass, 64 one sheet of it, 128 under a drawing, 256 a plant's
    camera_pos:    vec3<f32>,   // offset 48
    shadow_min:    f32,         // offset 60
    shadow_max:    f32,         // offset 64
    exposure:      f32,         // offset 68
    ambient_lux:   f32,         // offset 72
    normal_strength: f32,       // offset 76
    _p6:           vec4<f32>,   // offset 80
    clip_min:      vec3<f32>,   // offset 96
    lambert_albedo: f32,        // offset 108
    clip_max:      vec3<f32>,   // offset 112
    _p7:           f32,         // offset 124, layer of the surface array -> total 128 bytes
};
@group(1) @binding(1) var<uniform> p: PbrUniforms;

// The material textures (group 3): layer 0 is white, so an untextured draw is unchanged; 1..=4 the
// finishes; then the scene's textures (phase 14).
@group(3) @binding(0) var mat_tex: texture_2d_array<f32>;
@group(3) @binding(1) var mat_samp: sampler;
// The tangent-space normal maps (LINEAR): layer 0 flat, then the finishes', then the scene's.
@group(3) @binding(2) var normal_tex: texture_2d_array<f32>;
// Occlusion (red), roughness (green) and metalness (blue): layer 0 white, then the scene's.
@group(3) @binding(3) var surface_tex: texture_2d_array<f32>;

// `uv` divided by the draw's tile (`_p6.zw` holds 1 / tile; [1, 1] multiplies it by exactly one, and
// a zeroed block counts as [1, 1]).
fn tiled(uv: vec2<f32>) -> vec2<f32> {
    return uv * select(vec2<f32>(1.0), p._p6.zw, p._p6.zw > vec2<f32>(0.0));
}

// Albedo of the draw at `uv`: the draw colour times its texture layer (`_p6.y`). A texel under half
// alpha of a draw with holes is discarded; `a` is the texel's alpha of a sheer draw, else 1. Samples, so call it from uniform control flow only.
fn base_albedo(uv: vec2<f32>) -> vec4<f32> {
    let texel = textureSample(mat_tex, mat_samp, tiled(uv), i32(p._p6.y));
    if ((p.flags & 4u) != 0u && texel.a < 0.5) {
        discard;
    }
    var paint = texel.rgb;
    // Technical draws one flat colour for a material: the texture's smallest level is its mean.
    if (p.style == 5u) {
        paint = textureSampleLevel(mat_tex, mat_samp, vec2<f32>(0.5), i32(p._p6.y), 16.0).rgb;
    }
    let textured = u.albedo * paint;
    // The calibration look (PBR_FLAG_LAMBERT) ignores the material and its texture; the texture is
    // still sampled above so the control flow stays uniform.
    let alpha = select(1.0, texel.a, (p.flags & 16u) != 0u);
    return vec4<f32>(select(textured, vec3<f32>(p.lambert_albedo), lambert_on()), alpha);
}

// A physically scaled frame (phase 19): `tone_map` is non-zero. Zero is the unlit legacy look.
fn physical() -> bool {
    return p.tone_map != 0u;
}

// The plain Lambert calibration look of a physically scaled frame.
fn lambert_on() -> bool {
    return p.tone_map != 0u && (p.flags & 1u) != 0u;
}

const PI: f32 = 3.14159265;

// Tone curves: a copy of tonemap.wgsl (a test keeps the two identical).
fn tone_aces(x: vec3<f32>) -> vec3<f32> {
    let numerator = x * (2.51 * x + vec3<f32>(0.03));
    let denominator = x * (2.43 * x + vec3<f32>(0.59)) + vec3<f32>(0.14);
    return clamp(numerator / denominator, vec3<f32>(0.0), vec3<f32>(1.0));
}

fn tone_hable_curve(x: vec3<f32>) -> vec3<f32> {
    return (x * (0.15 * x + vec3<f32>(0.05)) + vec3<f32>(0.004)) / (x * (0.15 * x + vec3<f32>(0.5)) + vec3<f32>(0.06)) - vec3<f32>(0.02 / 0.3);
}

fn tone_hable(x: vec3<f32>) -> vec3<f32> {
    let white = tone_hable_curve(vec3<f32>(11.2));
    return clamp(tone_hable_curve(2.0 * x) / white, vec3<f32>(0.0), vec3<f32>(1.0));
}

fn tone_map_rgb(rgb: vec3<f32>, code: u32) -> vec3<f32> {
    let x = clamp(select(vec3<f32>(0.0), rgb, rgb == rgb), vec3<f32>(0.0), vec3<f32>(1.0e6));
    if (code == 1u) {
        return tone_aces(x);
    }
    if (code == 2u) {
        return tone_hable(x);
    }
    return clamp(x, vec3<f32>(0.0), vec3<f32>(1.0));
}
// Matches `offscreen::CLEAR`: hidden-line draws faces in the background colour.
const CLEAR_COLOR: vec3<f32> = vec3<f32>(0.02, 0.025, 0.034);
const GLASS_ALPHA: f32 = 0.35;

struct VIn  { @location(0) pos: vec3<f32>, @location(1) nrm: vec3<f32>, @location(2) uv: vec2<f32> };
struct VOut { @builtin(position) clip: vec4<f32>, @location(0) nrm: vec3<f32>, @location(1) uv: vec2<f32>, @location(2) wpos: vec3<f32> };

// Where the draw stands (pipeline.rs `place_layout`): the rows of a map to the scene.
struct Place { @location(3) x: vec4<f32>, @location(4) y: vec4<f32>, @location(5) z: vec4<f32> };
fn standing(at: Place, v: vec3<f32>) -> vec3<f32> {
    let q = vec4<f32>(v, 1.0);
    return vec3<f32>(dot(at.x, q), dot(at.y, q), dot(at.z, q));
}

@vertex fn vs(v: VIn, at: Place) -> VOut {
    var o: VOut;
    let pos = standing(at, v.pos);
    o.clip = u.view_proj * vec4<f32>(pos, 1.0);
    // No shader reads it (arch3d's vertex normals are not trusted): it stays in the mesh's own space.
    o.nrm  = v.nrm;
    o.uv   = v.uv;
    o.wpos = pos;
    return o;
}

// GGX normal distribution.
fn distribution_ggx(ndh: f32, a: f32) -> f32 {
    let a2 = a * a;
    let d = ndh * ndh * (a2 - 1.0) + 1.0;
    return a2 / max(PI * d * d, 1e-6);
}

// Smith geometry term (Schlick-GGX form, direct lighting).
fn geometry_smith(ndv: f32, ndl: f32, rough: f32) -> f32 {
    let k = (rough + 1.0) * (rough + 1.0) / 8.0;
    let gv = ndv / (ndv * (1.0 - k) + k);
    let gl = ndl / (ndl * (1.0 - k) + k);
    return gv * gl;
}

// Schlick fresnel.
fn fresnel_schlick(vdh: f32, f0: vec3<f32>) -> vec3<f32> {
    return f0 + (vec3<f32>(1.0) - f0) * pow(clamp(1.0 - vdh, 0.0, 1.0), 5.0);
}

// What the fragment stage computed before ambient and the final colour step: the sun's share
// (`direct`), the material at the fragment and the shading normal. `keep` = 1 when `direct` is a
// display colour that no lighting changes (hidden-line). `occlusion` dims the ambient light only.
struct Shade {
    direct: vec3<f32>,
    albedo: vec3<f32>,
    metallic: f32,
    n: vec3<f32>,
    alpha: f32,
    keep: u32,
    occlusion: f32,
    rough: f32,
};

// True when the draw has a clip box (flag 2) and the fragment lies outside it (the box is inclusive).
fn clip_discard(wpos: vec3<f32>) -> bool {
    if ((p.flags & 2u) == 0u) {
        return false;
    }
    return any(wpos < p.clip_min) || any(wpos > p.clip_max);
}

// The roughness of a surface whose normal map averages to `nt` here, its texels' directions cancelling
// one another: what they spread is added to what the surface scatters itself (a von Mises-Fisher lobe
// as wide as the mean is short). A map seen texel by texel is as long as one and changes nothing.
fn spread_roughness(rough: f32, nt: vec3<f32>, strength: f32) -> f32 {
    // Stored bytes and blending between like texels shorten a normal by less than this.
    let r = min(length(nt) + 0.01, 1.0);
    let spread = 2.0 * (1.0 - r * r) / max(r * (3.0 - r * r), 1.0e-4) * strength * strength;
    return sqrt(sqrt(min(rough * rough * rough * rough + spread, 1.0)));
}

// The normal after the draw's normal map (`normal_layer` is the map's array layer + 1, 0 = none, and
// `normal_strength` scales its xy). The tangent frame is the cotangent frame of Schueler (2013) from
// the screen derivatives of the world position and of the UVs per repeat, so it needs no vertex
// tangents (arch3d's vertex normals are not trusted). The map is sampled whatever the draw, in
// uniform control flow, and only then selected. Without a map `n` is returned unchanged.
fn shading_normal(n: vec3<f32>, uv: vec2<f32>, wpos: vec3<f32>) -> vec3<f32> {
    let st = tiled(uv);
    let layer = i32(max(p.normal_layer, 1u)) - 1;
    let texel = textureSample(normal_tex, mat_samp, st, layer).rgb;
    let dp1 = dpdx(wpos);
    let dp2 = dpdy(wpos);
    let duv1 = dpdx(st);
    let duv2 = dpdy(st);
    // The screen's y runs down, so dp1, dp2 and n are a left-handed frame: the products are turned.
    let dp2perp = cross(n, dp2);
    let dp1perp = cross(dp1, n);
    let t = dp2perp * duv1.x + dp1perp * duv2.x;
    let b = dp2perp * duv1.y + dp1perp * duv2.y;
    let invmax = inverseSqrt(max(max(dot(t, t), dot(b, b)), 1e-30));
    var nt = texel * 2.0 - vec3<f32>(1.0);
    let up = select(1.0, -1.0, (p.flags & 8u) != 0u);
    nt = vec3<f32>(nt.x * p.normal_strength, nt.y * p.normal_strength * up, nt.z);
    let nt_len = length(nt);
    let mapped_world = normalize(t * invmax * nt.x + b * invmax * nt.y + n * nt.z);
    var mapped = mapped_world;
    // Keep the result on the camera side of the face.
    if (dot(mapped, n) < 0.0) {
        mapped = -mapped;
    }
    let ok = p.normal_layer > 0u && nt_len > 1e-4 && mapped_world.x == mapped_world.x && invmax < 1.0e18;
    return select(n, mapped, ok);
}

// Irradiance the sun adds on a face square to it; it carries (1 - ambient) of the light so a white
// diffuse face at ndl = 1 is fully lit.
fn sun_irradiance() -> f32 {
    if (physical()) {
        // Lux: the frame's sun illuminance (0 without a sun).
        return p.sun_intensity;
    }
    return p.sun_intensity * (1.0 - p.ambient) * PI;
}

// The ambient term of the phase-6 look.
fn base_ambient(albedo: vec3<f32>, metallic: f32, n: vec3<f32>) -> vec3<f32> {
    if (physical()) {
        // Ambient illuminance in lux on a Lambert surface.
        return albedo / PI * p.ambient_lux * (1.0 - metallic * 0.5);
    }
    return albedo * p.ambient * (1.0 - metallic * 0.5);
}

// The last step on a lit colour: a physically scaled frame multiplies by its exposure and tone maps.
fn finish_color(rgb: vec3<f32>) -> vec3<f32> {
    if (physical()) {
        return tone_map_rgb(rgb * p.exposure, p.tone_map);
    }
    return rgb;
}

// The normal of the face at `wpos`, turned toward the camera. Only where control flow is uniform.
fn face_normal(wpos: vec3<f32>) -> vec3<f32> {
    return normalize(cross(dpdy(wpos), dpdx(wpos)));
}

// Where to look `wpos`, on a face with normal `n`, up in a shadow map of `size` texels a side seen through `vp`.
// One texel covers a stretch of a slanting face, whose far end is deeper than the depth stored for all of it.
// Where that is more than the depth bias makes up for, the point is moved off the face by the difference.
fn off_the_face(vp: mat4x4<f32>, size: f32, bias: f32, wpos: vec3<f32>, n: vec3<f32>) -> vec3<f32> {
    let across = vec3<f32>(vp[0].x, vp[1].x, vp[2].x);
    let up = vec3<f32>(vp[0].y, vp[1].y, vp[2].y);
    let away = vec3<f32>(vp[0].z, vp[1].z, vp[2].z);
    // Half a texel's diagonal and the bias, in metres.
    let reach = length(vec2<f32>(1.0 / length(across), 1.0 / length(up))) / size;
    let toward = -dot(n, normalize(away));
    let out = 1.1 * reach * sqrt(max(1.0 - toward * toward, 0.0)) - bias / length(away) * abs(toward);
    return wpos + n * sign(toward) * max(out, 0.0);
}

fn glass_on() -> bool {
    return (p.flags & 32u) != 0u;
}

// One of the two faces of a pane of clear double glazing: `shine` (what the lamps and the sun mirror in
// it) and the sky it mirrors, over what is behind it. Straight on the pane passes 0.74 of that and mirrors
// 0.14, at a grazing angle it is a mirror. Real glazing passes 0.8: the rest tells a pane from a hole.
// One sheet alone passes 0.82 and mirrors 0.08. `sky` is the radiance from where the mirrored ray goes.
fn clear_glass(shine: vec3<f32>, sky: vec3<f32>, n: vec3<f32>, wpos: vec3<f32>) -> vec4<f32> {
    let c = clamp(dot(n, normalize(p.camera_pos - wpos)), 0.0, 1.0);
    let straight = select(vec2<f32>(0.14, 0.86), vec2<f32>(0.077, 0.89), (p.flags & 64u) != 0u);
    let mirrored = straight.x + (1.0 - straight.x) * pow(1.0 - c, 5.0);
    let through = sqrt(max(1.0 - mirrored, 0.0) * straight.y);
    let light = clamp(finish_color(shine + sky * (mirrored / (1.0 + through))), vec3<f32>(0.0), vec3<f32>(1.0));
    // The blending multiplies by alpha, which a glint brighter than that raises.
    let alpha = max(1.0 - through, max(light.r, max(light.g, light.b)));
    return vec4<f32>(light / max(alpha, 1.0e-4), alpha);
}

// The sky a pane mirrors where the frame has no environment of its own.
fn plain_sky() -> vec3<f32> {
    return vec3<f32>(0.80, 0.90, 1.0) * select(1.0, p.ambient_lux / PI, physical());
}

fn shade_parts(v: VOut) -> Shade {
    var s: Shade;
    if (clip_discard(v.wpos)) {
        discard;
    }
    // Flat shading from the triangle's own plane: cross(dpdy, dpdx) of the world position is the
    // face normal turned toward the camera. arch3d's boxes share 8 corners with averaged normals,
    // which interpolate to anything across a face (speckled walls, 2026-10-25), and its winding is
    // not consistent, so neither the vertex normal nor front_facing can be trusted here.
    let n = shading_normal(normalize(cross(dpdy(v.wpos), dpdx(v.wpos))), v.uv, v.wpos);

    // Sampled here, where the control flow is uniform.
    let base = base_albedo(v.uv);
    // Clear glass has no colour of its own (`clear_glass`).
    let albedo = select(base.rgb, vec3<f32>(0.0), glass_on());
    let surface = textureSample(surface_tex, mat_samp, tiled(v.uv), i32(p._p7)).rgb;
    let bumps = textureSample(normal_tex, mat_samp, tiled(v.uv), i32(max(p.normal_layer, 1u)) - 1).rgb * 2.0 - vec3<f32>(1.0);

    // Hidden-line: faces in the clear colour, depth written; the edges come from arch3d::edges.
    if (p.style == 2u) {
        s.direct = CLEAR_COLOR;
        s.albedo = vec3<f32>(0.0);
        s.metallic = 0.0;
        s.n = n;
        s.alpha = 1.0;
        s.keep = 1u;
        s.occlusion = 1.0;
        s.rough = 1.0;
        return s;
    }

    let l = normalize(p.light_dir);
    var vdir = n;
    let to_eye = p.camera_pos - v.wpos;
    // Matte dielectrics keep a per-face constant view direction so a planar face is one colour
    // (the perspective view vector would otherwise shift the faint specular by a level or two).
    if (dot(to_eye, to_eye) > 1e-12 && (p.metallic > 0.01 || p.alpha < 1.0 || p._p7 > 0.0)) {
        vdir = normalize(to_eye);
    }
    let h = normalize(l + vdir);
    let ndl = max(dot(n, l), 0.0);
    let ndv = max(dot(n, vdir), 1e-4);
    let ndh = max(dot(n, h), 0.0);
    let vdh = max(dot(vdir, h), 0.0);

    let lam = lambert_on();
    let metallic = select(clamp(p.metallic * surface.b, 0.0, 1.0), 0.0, lam);
    let own_rough = clamp(p.roughness * surface.g, 0.045, 1.0);
    let rough = select(own_rough, spread_roughness(own_rough, bumps, p.normal_strength), p.normal_layer > 0u);
    let f0 = mix(vec3<f32>(0.04), albedo, metallic);
    let f = fresnel_schlick(vdh, f0);
    let d = distribution_ggx(ndh, rough * rough);
    let g = geometry_smith(ndv, ndl, rough);
    let spec = select(d * g * f / max(4.0 * ndv * ndl, 1e-4), vec3<f32>(0.0), lam);
    // Lambert diffuse for dielectrics; metals have none. The calibration look is pure Lambert.
    let kd = select((vec3<f32>(1.0) - f) * (1.0 - metallic), vec3<f32>(1.0), lam);
    let diffuse = kd * albedo / PI;

    s.direct = (diffuse + spec) * sun_irradiance() * ndl;
    s.albedo = albedo;
    s.metallic = metallic;
    s.n = n;
    s.alpha = clamp(p.alpha * base.a, 0.0, 1.0);
    s.keep = 0u;
    s.occlusion = surface.r;
    s.rough = rough;
    return s;
}

@fragment fn fs(v: VOut) -> @location(0) vec4<f32> {
    let s = shade_parts(v);
    if (s.keep != 0u) {
        return vec4<f32>(s.direct, s.alpha);
    }
    if (glass_on()) {
        return clear_glass(s.direct, plain_sky(), s.n, v.wpos);
    }
    return vec4<f32>(finish_color(s.direct + base_ambient(s.albedo, s.metallic, s.n) * s.occlusion), s.alpha);
}
