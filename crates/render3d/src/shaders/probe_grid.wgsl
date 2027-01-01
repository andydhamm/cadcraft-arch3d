// The light of a room's probe grid (probes.rs), read from `probe_tex`, an Rgba32Float picture that is read only
// with textureLoad. Row 0: [how many grids, 1 when there are any, width, first row of light], then three texels a
// grid: [low.xyz, cell.x], [cell.y, cell.z, counts.x, counts.y], [counts.z, column and row of its first probe, 0].
// Row 1, texel x: the grid of space x, or -1. From row 2, six texels a probe, one per face.
struct ProbeGrid {
    // The first texel of its first probe, counted along the rows; -1 when the space has no grid.
    first: i32,
    low: vec3<f32>,
    cell: vec3<f32>,
    counts: vec3<u32>,
}

const PROBE_TEX_W: i32 = 1024;

fn probe_texel(at: i32) -> vec4<f32> {
    return textureLoad(probe_tex, vec2<i32>(at % PROBE_TEX_W, at / PROBE_TEX_W), 0);
}

fn probe_grid(room: i32) -> ProbeGrid {
    var grid = ProbeGrid(-1, vec3<f32>(0.0), vec3<f32>(1.0), vec3<u32>(1u));
    if (room < 0 || probe_texel(0).y < 0.5) {
        return grid;
    }
    let index = probe_texel(PROBE_TEX_W + room).x;
    if (index < 0.0) {
        return grid;
    }
    let at = 1 + 3 * i32(index);
    let a = probe_texel(at);
    let b = probe_texel(at + 1);
    let c = probe_texel(at + 2);
    grid.low = a.xyz;
    grid.cell = vec3<f32>(a.w, b.xy);
    grid.counts = vec3<u32>(vec3<f32>(b.zw, c.x));
    grid.first = i32(c.y) + i32(c.z) * PROBE_TEX_W;
    return grid;
}

// The two centres the coordinate `u` (0 at the first centre) lies between and their weights, as `axis_pair` in
// probes.rs: past the outer centres the trend of the last two goes on.
fn probe_axis(count: u32, u: f32) -> vec4<f32> {
    if (count <= 1u) {
        return vec4<f32>(0.0, 0.0, 1.0, 0.0);
    }
    let i = clamp(floor(u), 0.0, f32(count - 2u));
    return vec4<f32>(i, i + 1.0, 1.0 - (u - i), u - i);
}

// What the trend makes of the light `near` at the outermost probes, `eased` of probes.rs.
fn eased(trend: vec3<f32>, near: vec3<f32>) -> vec3<f32> {
    let by = trend - near;
    return near + near * by / max(near + abs(by), vec3<f32>(1.0e-20));
}

// The light in lux on a surface at `q` that faces `n`: `RoomGrid::interpolate` and `weighted_faces` of probes.rs.
fn grid_light(grid: ProbeGrid, q: vec3<f32>, n: vec3<f32>) -> vec3<f32> {
    let u = (q - grid.low) / grid.cell - 0.5;
    let x = probe_axis(grid.counts.x, u.x);
    let y = probe_axis(grid.counts.y, u.y);
    let z = probe_axis(grid.counts.z, u.z);
    // Of the two faces of each axis the one `n` looks at.
    let face = vec3<i32>(0, 2, 4) + select(vec3<i32>(0), vec3<i32>(1), n < vec3<f32>(0.0));
    var on_x = vec3<f32>(0.0);
    var on_y = vec3<f32>(0.0);
    var on_z = vec3<f32>(0.0);
    var in_x = vec3<f32>(0.0);
    var in_y = vec3<f32>(0.0);
    var in_z = vec3<f32>(0.0);
    for (var k = 0u; k < 8u; k = k + 1u) {
        let far = vec3<bool>((k & 1u) != 0u, (k & 2u) != 0u, (k & 4u) != 0u);
        let w = select(x.z, x.w, far.x) * select(y.z, y.w, far.y) * select(z.z, z.w, far.z);
        let i = vec3<u32>(vec3<f32>(select(x.x, x.y, far.x), select(y.x, y.y, far.y), select(z.x, z.y, far.z)));
        let probe = grid.first + 6 * i32((i.x * grid.counts.y + i.y) * grid.counts.z + i.z);
        let within = clamp(vec3<f32>(select(x.z, x.w, far.x), select(y.z, y.w, far.y), select(z.z, z.w, far.z)), vec3<f32>(0.0), vec3<f32>(1.0));
        let v = within.x * within.y * within.z;
        let to_x = probe_texel(probe + face.x).rgb;
        let to_y = probe_texel(probe + face.y).rgb;
        let to_z = probe_texel(probe + face.z).rgb;
        on_x = on_x + w * to_x;
        on_y = on_y + w * to_y;
        on_z = on_z + w * to_z;
        in_x = in_x + v * to_x;
        in_y = in_y + v * to_y;
        in_z = in_z + v * to_z;
    }
    return n.x * n.x * eased(on_x, in_x) + n.y * n.y * eased(on_y, in_y) + n.z * n.z * eased(on_z, in_z);
}
