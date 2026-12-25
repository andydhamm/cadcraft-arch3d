// Path tracer: one à-trous pass of the variance-guided denoiser.
// Pass k reads `src`, writes `dst` with a 5×5 B3-spline kernel at stride `step` (1, 2, 4, 8, 16),
// each tap weighted by its luminance distance in the two pixels' combined variance, its normal and
// albedo distance to the centre (sigma_c, sigma_n, sigma_a); the guides come from the path
// tracer's AOVs (guide[2i] albedo, guide[2i + 1] normal). A pixel whose albedo guide has w = 1 is
// a hit; taps without a hit are skipped and a pixel without a hit is copied. A hit pixel with no
// measured variance (w = 0) copies through unchanged: its samples were all identical, so it has no
// noise to average out and a neighbour's noise must not leak in. The exception is a hit pixel whose
// samples all came back black: in a dim room that is a run of paths that found no light, so when most
// of its matching neighbours are lit it is filled from them (by the guides alone, not by colour).

// `guide_roughness` = 1 adds the first-hit roughness (guide[2i].w - 1) as an edge-stopping guide
// (sigma_r) and narrows the colour sigma on glossy centre pixels; 0 is the plain filter.
struct DenoiseParams {
    size: vec2<u32>, step: u32, _pad: u32,
    sigma_c: f32, sigma_n: f32, sigma_a: f32, _pad2: f32,
    guide_roughness: u32, sigma_r: f32, _pad3: u32, _pad4: u32,
};

@group(0) @binding(0) var<uniform> dp: DenoiseParams;
@group(0) @binding(1) var<storage, read> src: array<vec4<f32>>;
@group(0) @binding(2) var<storage, read> guide: array<vec4<f32>>;
@group(0) @binding(3) var<storage, read_write> dst: array<vec4<f32>>;

// The B3 spline's 1-D kernel (1/16, 1/4, 3/8, 1/4, 1/16) at tap offset `k` in -2..=2.
fn b3(k: i32) -> f32 {
    let a = abs(k);
    if (a == 0) {
        return 0.375;
    }
    if (a == 1) {
        return 0.25;
    }
    return 0.0625;
}

// Rec. 709 luminance.
fn lum(c: vec3<f32>) -> f32 {
    return dot(c, vec3<f32>(0.2126, 0.7152, 0.0722));
}

fn is_hit(i: u32) -> bool {
    return guide[2u * i].w > 0.5;
}

@compute @workgroup_size(8, 8)
fn atrous_main(@builtin(global_invocation_id) id: vec3<u32>) {
    if (id.x >= dp.size.x || id.y >= dp.size.y) {
        return;
    }
    let i = id.y * dp.size.x + id.x;
    let c0 = src[i];
    if (!is_hit(i)) {
        dst[i] = c0;
        return;
    }
    let rgb0 = c0.rgb;
    let v0 = c0.w;
    // A pixel with no measured noise (variance 0 or non-finite) copies through unchanged:
    // its samples were all identical, so it has no noise to average out and a neighbour's
    // noise must not leak in. This must run before any tap weighting.
    let hole = v0 <= 1.0e-8 && all(rgb0 == vec3<f32>(0.0));
    if (!hole && (v0 <= 1.0e-8 || !(v0 == v0))) {
        dst[i] = vec4<f32>(rgb0, c0.w);
        return;
    }
    let a0 = guide[2u * i].rgb;
    let n0 = guide[2u * i + 1u].xyz;
    let denom_a = dp.sigma_a * dp.sigma_a + 1.0e-8;
    let guided = dp.guide_roughness != 0u;
    let r0 = guide[2u * i].w - 1.0;
    // Glossy centres trust their colour more: sigma_c scales by clamp(r / 0.3, 0.25, 1).
    let sigma_c = select(dp.sigma_c, dp.sigma_c * clamp(r0 / 0.3, 0.25, 1.0), guided);
    let denom_r = dp.sigma_r * dp.sigma_r + 1.0e-8;
    let w = i32(dp.size.x);
    let h = i32(dp.size.y);
    let stride = i32(dp.step);
    let cx = i32(id.x);
    let cy = i32(id.y);

    var sum = vec3<f32>(0.0);
    var wsum = 0.0;
    var vsum = 0.0;
    var dark = 0.0; // a hole's matching taps that are black too (itself included)
    for (var dy = -2; dy <= 2; dy = dy + 1) {
        let y = cy + dy * stride;
        if (y < 0 || y >= h) {
            continue;
        }
        for (var dx = -2; dx <= 2; dx = dx + 1) {
            let x = cx + dx * stride;
            if (x < 0 || x >= w) {
                continue;
            }
            let j = u32(y) * dp.size.x + u32(x);
            if (!is_hit(j)) {
                continue;
            }
            let c = src[j].rgb;
            let vj = src[j].w;
            let dl = lum(c) - lum(rgb0);
            let da = guide[2u * j].rgb - a0;
            let cosn = dot(guide[2u * j + 1u].xyz, n0);
            let wn = select(0.0, pow(cosn, dp.sigma_n), cosn > 0.0);
            let wc = select(exp(-(dl * dl) / (sigma_c * sigma_c * (v0 + vj) + 1.0e-8)), 1.0, hole);
            var weight = b3(dx) * b3(dy) * wc * wn * exp(-dot(da, da) / denom_a);
            if (guided) {
                let dr = (guide[2u * j].w - 1.0) - r0;
                weight = weight * exp(-(dr * dr) / denom_r);
            }
            if (hole && all(c == vec3<f32>(0.0))) {
                dark = dark + weight;
                continue;
            }
            sum = sum + weight * c;
            wsum = wsum + weight;
            vsum = vsum + weight * weight * vj;
        }
    }
    // The centre tap alone weighs b3(0)² > 0, but a degenerate (zero or non-finite) normal can
    // zero it; then the pixel has nothing to average with and stays as it is.
    // A black pixel in a black surround is black, not a hole.
    if (wsum > 0.0 && (!hole || wsum > dark)) {
        dst[i] = vec4<f32>(sum / wsum, vsum / (wsum * wsum));
    } else {
        dst[i] = vec4<f32>(rgb0, v0);
    }
}
