// What the drawing styles (drawing.wgsl) are made from, beside the shaded picture: for each pixel the
// colour of the material and where the surface is. Appended to the lit shader, whose uniforms, shadow
// maps and rooms it reads.

struct Surface {
    // The colour of the material, without light. Alpha is not used: glass blends over what is behind it.
    @location(0) paint: vec4<f32>,
    // x: one over the distance along the view (bits of an f32), 0 where nothing is drawn.
    // y: bits 0..=9 and 10..=19 the normal, 20..=27 the look of the draw, 28 a leaf, 29 in the sun's
    // shadow, 30 in a room, 31 it shines itself.
    @location(1) place: vec2<u32>,
};

// A unit vector as two numbers 0..=1023 on the octahedron.
fn pack_normal(n: vec3<f32>) -> u32 {
    let flat_n = n.xy / max(abs(n.x) + abs(n.y) + abs(n.z), 1.0e-6);
    let folded = (vec2<f32>(1.0) - abs(flat_n.yx)) * select(vec2<f32>(-1.0), vec2<f32>(1.0), flat_n >= vec2<f32>(0.0));
    let o = clamp(select(flat_n, folded, n.z < 0.0) * 0.5 + vec2<f32>(0.5), vec2<f32>(0.0), vec2<f32>(1.0));
    let q = vec2<u32>(round(o * 1023.0));
    return q.x | (q.y << 10u);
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

// The share of the sun that reaches `wpos`, blended over the texels of the map around: cut at a half it
// is a clean line where a single texel's answer is a staircase.
fn smooth_sun(wpos: vec3<f32>, n: vec3<f32>) -> f32 {
    let size = f32(textureDimensions(sun_map).x);
    let clip = fr.sun_vp * vec4<f32>(off_the_face(fr.sun_vp, size, fr.sun.x, wpos, n), 1.0);
    if (clip.w <= 0.0) {
        return 1.0;
    }
    let ndc = clip.xyz / clip.w;
    let uv = vec2<f32>(ndc.x * 0.5 + 0.5, 0.5 - ndc.y * 0.5);
    if (any(uv < vec2<f32>(0.0)) || any(uv > vec2<f32>(1.0)) || ndc.z < 0.0 || ndc.z > 1.0) {
        return 1.0;
    }
    let step = plane_step(fr.sun_vp, size, n);
    let at = uv * size - vec2<f32>(0.5);
    let first = floor(at);
    let part = at - first;
    // Where the texels all around agree there is no edge to draw.
    var few = 0.0;
    for (var k = 0; k < 5; k = k + 1) {
        let o = select(vec2<f32>(0.0), vec2<f32>(f32((k - 1) & 1), f32((k - 1) >> 1u)) * 7.0 - vec2<f32>(3.0), k > 0);
        few = few + textureSampleCompareLevel(sun_map, shadow_cmp, (first + o + vec2<f32>(0.5)) / size, ndc.z - fr.sun.x + dot(o - part, step));
    }
    if (few < 0.5 || few > 4.5) {
        return few / 5.0;
    }
    var lit = 0.0;
    var sum = 0.0;
    for (var y = -3; y <= 4; y = y + 1) {
        for (var x = -3; x <= 4; x = x + 1) {
            let o = vec2<f32>(f32(x), f32(y));
            let d = o - part;
            let w = max(1.0 - dot(d, d) / 14.0, 0.0);
            lit = lit + w * textureSampleCompareLevel(sun_map, shadow_cmp, (first + o + vec2<f32>(0.5)) / size, ndc.z - fr.sun.x + dot(d, step));
            sum = sum + w;
        }
    }
    return lit / max(sum, 1.0e-4);
}

@fragment
fn fs_geometry(v: VOut) -> Surface {
    if (clip_discard(v.wpos)) {
        discard;
    }
    let n = face_normal(v.wpos);
    let seen = base_albedo(v.uv);
    let layer = i32(p._p6.y);
    // `_pad` is the look of the draw, 256 more for leaves and 512 more for a wash, which keeps the broad
    // marks of the material.
    let washed = u._pad >= 512.0;
    let mean = textureSampleLevel(mat_tex, mat_samp, vec2<f32>(0.5), layer, 16.0).rgb;
    let broad = textureSampleBias(mat_tex, mat_samp, tiled(v.uv), layer, 3.0).rgb;
    var o: Surface;
    let shines = p._p6.x > 0.0;
    o.paint = vec4<f32>(select(u.albedo * select(mean, broad, washed), vec3<f32>(1.0), shines), seen.a * p.alpha);
    let inside = indoors(v.wpos + n * 0.05);
    if (glass_on()) {
        // Seen from the street a pane is the sky it mirrors, from its room almost nothing.
        o.paint = vec4<f32>(0.42, 0.60, 0.70, select(0.62, 0.12, inside));
    }
    var marks = u32(u._pad) & 255u;
    marks = marks | select(0u, 256u, (p.flags & 4u) != 0u || (u32(u._pad) & 256u) != 0u);
    if (fr.sun.y > 0.5 && fr.sun.z > 0.5) {
        marks = marks | select(0u, 512u, smooth_sun(v.wpos, n) < 0.5);
    }
    marks = marks | select(0u, 1024u, inside) | select(0u, 2048u, shines);
    o.place = vec2<u32>(bitcast<u32>(v.clip.w), pack_normal(n) | (marks << 20u));
    return o;
}
