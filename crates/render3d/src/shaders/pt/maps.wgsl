// Path tracer: the material images (pathtrace/maps.rs). A material's record in the aux buffer, at
// frame.tex.w - 1 + index * MAP_FLOATS (frame.tex.w = 0: the scene has no images), says which
// layers it has: [0] base colour, [1] normal map, [2] surface maps (green roughness, blue
// metalness), each the layer + 1 or 0; [3] 1 when texels under half alpha are holes, 2 when the alpha is
// how much of the surface is seen; [4..6] the
// colour the texture multiplies; [7] and [8] what the roughness and metalness images multiply;
// [9] and [10] the normal map's strength along u and v; [11] what multiplies the alpha;
// [12] the layer + 1 (or 0) of the picture of what the surface gives off and [13..15] the nits it multiplies. A triangle's `_pad` is the place of its
// corners' UVs in the aux buffer + 1.
//
// A compute stage has no derivatives, so the mip level comes from the ray: `pt_cone` is the width
// of the cone of rays the path stands for where it hits (a pixel for a camera ray, wider after
// each rough bounce), and the triangle's UVs say how many texels that covers. The width is not
// stretched by the angle of incidence: the samples of a pixel cover that direction.

@group(0) @binding(9) var map_colour: texture_2d_array<f32>;
@group(0) @binding(10) var map_data: texture_2d_array<f32>;
@group(0) @binding(11) var map_samp: sampler;

const MAP_FLOATS: u32 = 16u;
const MAP_NONE: u32 = 0xffffffffu;

// The width of the ray's cone at the hit being shaded (m).
var<private> pt_cone: f32;

// Where material `m`'s record starts in the aux buffer, or MAP_NONE.
fn map_record(m: u32) -> u32 {
    if (frame.tex.w == 0u) {
        return MAP_NONE;
    }
    let at = frame.tex.w - 1u + m * MAP_FLOATS;
    return select(MAP_NONE, at, at + MAP_FLOATS <= arrayLength(&ies));
}

// UV `k` of triangle `t` (its `_pad` is not 0).
fn map_corner(t: Tri, k: u32) -> vec2<f32> {
    let i = t._pad - 1u + 2u * k;
    return vec2<f32>(ies[i], ies[i + 1u]);
}

fn map_uv(t: Tri, u: f32, v: f32) -> vec2<f32> {
    let a = map_corner(t, 0u);
    return a + (map_corner(t, 1u) - a) * u + (map_corner(t, 2u) - a) * v;
}

// The mip level at which the ray's cone covers about two texels of a layer `edge` texels wide: the
// samples of a pixel average the rest.
fn map_level(t: Tri, edge: u32) -> f32 {
    let a = map_corner(t, 0u);
    let d1 = map_corner(t, 1u) - a;
    let d2 = map_corner(t, 2u) - a;
    let world = cross(t.e1, t.e2);
    let per_metre = sqrt(abs(d1.x * d2.y - d2.x * d1.y) / max(length(world), 1.0e-20));
    let texels = pt_cone * per_metre * f32(edge);
    return max(log2(max(texels, 1.0e-6)) - 1.0, 0.0);
}

fn map_layer(place: u32) -> i32 {
    return i32(ies[place]) - 1;
}

// A number in 0..1 for the point (u, v) of triangle `tri`: the same for one ray, another for the next.
fn cut_noise(tri: u32, u: f32, v: f32) -> f32 {
    return f32(pcg(bitcast<u32>(u) ^ pcg(bitcast<u32>(v) ^ pcg(tri ^ frame.seed))) >> 8u) / 16777216.0;
}

// True when the ray goes through triangle `tri` of copy `copy` at barycentrics (u, v): through a hole, or through a
// partly transparent surface, which stops as large a share of the rays as its alpha.
fn cut_out(tri: u32, copy: u32, u: f32, v: f32) -> bool {
    if ((tris[tri].flags & MAT_CUTOUT) == 0u) {
        return false;
    }
    let t = tris[tri];
    let at = map_record(tri_material(tri, copy));
    if (at == MAP_NONE) {
        return false;
    }
    var alpha = 1.0;
    if (t._pad != 0u && map_layer(at) >= 0) {
        alpha = textureSampleLevel(map_colour, map_samp, map_uv(t, u, v), map_layer(at), 0.0).a;
    }
    if (ies[at + 3u] > 1.5) {
        return cut_noise(tri, u, v) >= alpha * ies[at + 11u];
    }
    return alpha < 0.5;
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

// Material `m` of triangle `tri`, the one being shaded, at barycentrics (u, v), with its images in place of their means.
fn pt_textured(m: Material, tri: u32, u: f32, v: f32) -> Material {
    let t = shaded_tri(tri);
    if (t._pad == 0u || (frame.flags & FRAME_LAMBERT) != 0u) {
        return m;
    }
    let at = map_record(t.material);
    if (at == MAP_NONE) {
        return m;
    }
    let uv = map_uv(t, u, v);
    var r = m;
    if (map_layer(at) >= 0) {
        let texel = textureSampleLevel(map_colour, map_samp, uv, map_layer(at), map_level(t, textureDimensions(map_colour).x));
        r.albedo = clamp(vec3<f32>(ies[at + 4u], ies[at + 5u], ies[at + 6u]) * texel.rgb, vec3<f32>(0.0), vec3<f32>(1.0));
    }
    if (HAS_LAMPS && map_layer(at + 12u) >= 0 && any(m.emission > vec3<f32>(0.0))) {
        let texel = textureSampleLevel(map_colour, map_samp, uv, map_layer(at + 12u), map_level(t, textureDimensions(map_colour).x));
        r.emission = vec3<f32>(ies[at + 13u], ies[at + 14u], ies[at + 15u]) * texel.rgb;
    }
    if (map_layer(at + 2u) >= 0) {
        let texel = textureSampleLevel(map_data, map_samp, uv, map_layer(at + 2u), map_level(t, textureDimensions(map_data).x));
        r.roughness = clamp(ies[at + 7u] * texel.g, 0.0, 1.0);
        r.metallic = clamp(ies[at + 8u] * texel.b, 0.0, 1.0);
        if ((m.flags & (MAT_GLASS | MAT_FROSTED)) != 0u) {
            // Metal lets no light through; `m` has what its mean metalness leaves.
            r.transmission = clamp(m.transmission * (1.0 - r.metallic) / max(1.0 - m.metallic, 1.0e-3), 0.0, 1.0);
        }
    }
    if (map_layer(at + 1u) >= 0) {
        let texel = textureSampleLevel(map_data, map_samp, uv, map_layer(at + 1u), map_level(t, textureDimensions(map_data).x));
        r.roughness = spread_roughness(r.roughness, texel.xyz * 2.0 - vec3<f32>(1.0), abs(ies[at + 9u]));
    }
    return r;
}

// The tangent-space normal of triangle `t`'s normal map in the data array at `uv`; z = 0 without one.
fn map_normal(t: Tri, uv: vec2<f32>) -> vec3<f32> {
    let at = map_record(t.material);
    if (at == MAP_NONE || map_layer(at + 1u) < 0) {
        return vec3<f32>(0.0);
    }
    let texel = textureSampleLevel(map_data, map_samp, uv, map_layer(at + 1u), map_level(t, textureDimensions(map_data).x));
    let n = texel.xyz * 2.0 - vec3<f32>(1.0);
    return vec3<f32>(n.x * ies[at + 9u], n.y * ies[at + 10u], max(n.z, 1.0e-3));
}
