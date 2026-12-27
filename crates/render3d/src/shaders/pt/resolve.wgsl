// Path tracer: accumulation -> RGBA8 (complete). Average, exposure, the raster view's tone map
// (ACES or Hable, lit.wgsl), sRGB encode, alpha 255; packed little-endian RGBA in one u32 per
// pixel. While a still refines it is laid over the backdrop's picture (tracer.rs `backdrop_shares` says how).

// `backdrop`.x: 0 none, 1 where no sample hit the scene, 2 also by the share the third part of `radiance` holds.
struct ResolveParams { size: vec2<u32>, exposure: f32, tonemap: u32, backdrop: vec4<u32> };

@group(0) @binding(0) var<uniform> rp: ResolveParams;
@group(0) @binding(1) var<storage, read> radiance: array<vec4<f32>>;
@group(0) @binding(2) var<storage, read_write> pixels: array<u32>;
@group(0) @binding(3) var<storage, read> backdrop: array<u32>;

fn srgb_linear(c: vec3<f32>) -> vec3<f32> {
    return select(pow((c + vec3<f32>(0.055)) / 1.055, vec3<f32>(2.4)), c / 12.92, c <= vec3<f32>(0.04045));
}

fn srgb(v: f32) -> f32 {
    let c = clamp(v, 0.0, 1.0);
    return select(1.055 * pow(c, 1.0 / 2.4) - 0.055, c * 12.92, c <= 0.0031308);
}

// Hable curve, per channel: f(x) = (x*(0.15*x+0.05)+0.004)/(x*(0.15*x+0.5)+0.06) - 0.02/0.3.
fn resolve_hable_curve(x: f32) -> f32 {
    return (x * (0.15 * x + 0.05) + 0.004) / (x * (0.15 * x + 0.5) + 0.06) - 0.02 / 0.3;
}

// Hable tone map: clamp(f(2*x)/f(11.2), 0, 1) per channel, with x clamped to >= 0 first.
fn resolve_hable(rgb: vec3<f32>) -> vec3<f32> {
    let x = max(rgb, vec3<f32>(0.0));
    let f = vec3<f32>(
        resolve_hable_curve(2.0 * x.x),
        resolve_hable_curve(2.0 * x.y),
        resolve_hable_curve(2.0 * x.z),
    );
    let g = resolve_hable_curve(11.2);
    return clamp(f / g, vec3<f32>(0.0), vec3<f32>(1.0));
}

@compute @workgroup_size(8, 8)
fn resolve_main(@builtin(global_invocation_id) id: vec3<u32>) {
    if (id.x >= rp.size.x || id.y >= rp.size.y) {
        return;
    }
    let i = id.y * rp.size.x + id.x;
    let a = radiance[i];
    var hits = a.w;
    if (rp.backdrop.x != 0u && a.w > 0.5) {
        hits = radiance[rp.size.x * rp.size.y + i].y;
        if (hits < 0.5) {
            pixels[i] = backdrop[i] | 0xff000000u;
            return;
        }
    }
    let samples = select(a.w, hits, rp.backdrop.x == 2u);
    var rgb = a.rgb / max(samples, 1.0) * rp.exposure;
    rgb = select(vec3<f32>(0.0), rgb, rgb == rgb);
    // `tonemap` is the frame's tone code: 1 = ACES, 2 = Hable, 3 = none (p19-exposure).
    if (rp.tonemap == 1u) {
        rgb = clamp(rgb * (2.51 * rgb + vec3<f32>(0.03)) / (rgb * (2.43 * rgb + vec3<f32>(0.59)) + vec3<f32>(0.14)), vec3<f32>(0.0), vec3<f32>(1.0));
    } else if (rp.tonemap == 2u) {
        rgb = resolve_hable(rgb);
    }
    if (rp.backdrop.x == 2u) {
        let p = radiance[2u * rp.size.x * rp.size.y + i];
        rgb = rgb * (hits / max(a.w, 1.0)) + p.rgb / max(p.w, 1.0) * srgb_linear(unpack4x8unorm(backdrop[i]).rgb);
    }
    let r = u32(srgb(rgb.x) * 255.0 + 0.5);
    let g = u32(srgb(rgb.y) * 255.0 + 0.5);
    let b = u32(srgb(rgb.z) * 255.0 + 0.5);
    pixels[i] = r | (g << 8u) | (b << 16u) | (255u << 24u);
}
