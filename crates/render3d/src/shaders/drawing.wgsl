// The drawing styles: line drawing, vector, watercolor and duotone, made in the picture's own space from
// the shaded picture, the colour of the materials and where the surfaces are (drawing_geometry.wgsl).
// The scene's images are arrays whose layers are the same view moved by a part of a pixel, so together
// they are one image of `grid` times the size ("fine" pixels). Every pattern is a hash of the pixel: the
// same view is the same picture. `frame_to_dir` (warp.wgsl) follows this file.

struct Drawing {
    // The lens as warp.wgsl has it: tan_h, tan_v, tan_v of the source, shift; Panini, compression, w, h.
    a: vec4<f32>,
    b: vec4<f32>,
    // x: fine pixels across a pixel in the geometry and the paint, y: in the shaded picture, z: pixels to
    // the unit every width and pattern is measured in, w: the layer `fs_gather` writes.
    grid: vec4<f32>,
    // x: how much a fine pixel spans at distance one, y, z: distances where lines are dark and faint,
    // w: 1 when something is drawn behind the model.
    view: vec4<f32>,
    // Toward the sun; w: 0 at night.
    sun: vec4<f32>,
    // The flat sky and ground of the vector style (sRGB); sky.w: how steeply up a view goes that meets the
    // horizon, its rise over its way ahead; ground.w: how much the view rises (the sine).
    sky: vec4<f32>,
    ground: vec4<f32>,
    // The two inks (sRGB).
    dark: vec4<f32>,
    paper: vec4<f32>,
    // The colours of the lawns, w 0 where there is none.
    lawns: array<vec4<f32>, 16>,
};
@group(0) @binding(0) var<uniform> u: Drawing;
@group(0) @binding(1) var shaded: texture_2d_array<f32>;
@group(0) @binding(2) var paint: texture_2d_array<f32>;
@group(0) @binding(3) var geometry: texture_2d_array<u32>;
@group(0) @binding(4) var ink: texture_2d<f32>;
@group(0) @binding(5) var trace: texture_2d<f32>;
@group(0) @binding(6) var busy: texture_2d<f32>;
@group(0) @binding(7) var wash: texture_2d<f32>;
@group(0) @binding(8) var soft: sampler;
@group(0) @binding(9) var meter: texture_2d<f32>;
@group(0) @binding(10) var mown: texture_2d<f32>;
@group(0) @binding(11) var which: texture_2d<f32>;
@group(0) @binding(12) var turf: texture_2d<f32>;
// How many colours of lawns there are at most (lawn.rs).
const GROUPS: i32 = 16;
// Across and down the places `fs_turf` looks at.
const SAMPLES: vec2<i32> = vec2<i32>(96, 54);
// What lets through more than this is no pane.
const CLEAR: f32 = 0.99;
// What a pane of clear glass mirrors (`fs_glass` in drawing_geometry.wgsl).
const SKY_IN_GLASS: vec3<f32> = vec3<f32>(0.42, 0.60, 0.70);

@vertex
fn vs(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    let x = f32((i << 1u) & 2u);
    let y = f32(i & 2u);
    return vec4<f32>(x * 2.0 - 1.0, y * 2.0 - 1.0, 0.0, 1.0);
}

// ---- Colour and patterns ----

fn encode(c: vec3<f32>) -> vec3<f32> {
    let v = clamp(c, vec3<f32>(0.0), vec3<f32>(1.0));
    return select(1.055 * pow(v, vec3<f32>(1.0 / 2.4)) - vec3<f32>(0.055), v * 12.92, v <= vec3<f32>(0.0031308));
}

fn decode(c: vec3<f32>) -> vec3<f32> {
    let v = clamp(c, vec3<f32>(0.0), vec3<f32>(1.0));
    return select(pow((v + vec3<f32>(0.055)) / 1.055, vec3<f32>(2.4)), v / 12.92, v <= vec3<f32>(0.04045));
}

fn luma(c: vec3<f32>) -> f32 {
    return dot(c, vec3<f32>(0.2126, 0.7152, 0.0722));
}

fn hash(p: vec2<i32>, seed: u32) -> f32 {
    var h = bitcast<u32>(p.x) * 374761393u + bitcast<u32>(p.y) * 668265263u + seed * 2246822519u;
    h = (h ^ (h >> 13u)) * 1274126177u;
    h = h ^ (h >> 16u);
    return f32(h & 0xffffffu) / 16777215.0;
}

// Smooth noise 0..1 with one bump to a unit of `p`.
fn noise(p: vec2<f32>, seed: u32) -> f32 {
    let c = floor(p);
    let i = vec2<i32>(c);
    let f = p - c;
    let t = f * f * f * (f * (f * 6.0 - 15.0) + 10.0);
    let a = mix(hash(i, seed), hash(i + vec2<i32>(1, 0), seed), t.x);
    let b = mix(hash(i + vec2<i32>(0, 1), seed), hash(i + vec2<i32>(1, 1), seed), t.x);
    return mix(a, b, t.y);
}

fn cloud(p: vec2<f32>, seed: u32) -> f32 {
    return (noise(p, seed) * 4.0 + noise(p * 2.03 + vec2<f32>(17.3, 5.1), seed + 1u) * 2.0 + noise(p * 4.1 + vec2<f32>(3.7, 29.9), seed + 2u)) / 7.0;
}

// ---- The scene's images ----

struct Spot {
    // One over the distance, 0 for the sky.
    iz: f32,
    // How high above the eye it is (m), where `spot_up` says so.
    up: f32,
    n: vec3<f32>,
    look: u32,
    // A lawn, its grass or its sod.
    lawn: bool,
    sod: bool,
    // The number of its colour, and how much of the sun is kept from it.
    group: i32,
    dark: f32,
    leaf: bool,
    shadow: bool,
    inside: bool,
    shines: bool,
};

fn unpack_normal(q: u32) -> vec3<f32> {
    let o = vec2<f32>(f32(q & 1023u), f32((q >> 10u) & 1023u)) / 1023.0 * 2.0 - vec2<f32>(1.0);
    let z = 1.0 - abs(o.x) - abs(o.y);
    let folded = (vec2<f32>(1.0) - abs(o.yx)) * select(vec2<f32>(-1.0), vec2<f32>(1.0), o >= vec2<f32>(0.0));
    return normalize(vec3<f32>(select(o, folded, z < 0.0), z));
}

// Which way the surface of a place faces, from the second number of the place.
fn faces(q: u32) -> vec3<f32> {
    return select(unpack_normal(q), vec3<f32>(0.0, 0.0, 1.0), (q & 0x0ff00000u) == 0u);
}

// The layer and the pixel in it of fine pixel `f`.
fn cell(f: vec2<i32>, size: vec2<i32>, grid: i32) -> vec3<i32> {
    let g = clamp(f, vec2<i32>(0), size * grid - vec2<i32>(1));
    if (grid < 2) {
        return vec3<i32>(g, 0);
    }
    return vec3<i32>(g >> vec2<u32>(1u), (g.x & 1) + 2 * (g.y & 1));
}

fn place(f: vec2<i32>) -> vec2<u32> {
    let c = cell(f, vec2<i32>(textureDimensions(geometry)), i32(u.grid.x));
    return textureLoad(geometry, c.xy, c.z, 0).xy;
}

fn spot(f: vec2<i32>) -> Spot {
    let q = place(f);
    var s: Spot;
    s.iz = bitcast<f32>(q.x);
    s.n = faces(q.y);
    s.look = (q.y >> 20u) & 255u;
    s.lawn = s.look == 0u && s.iz > 0.0;
    s.sod = s.lawn && (q.y & 256u) != 0u;
    s.group = select(0, i32((q.y >> 9u) & 15u), s.lawn);
    s.dark = select(0.0, 1.0 - f32(q.y & 255u) / 255.0, s.lawn);
    s.leaf = (q.y & (1u << 28u)) != 0u;
    s.shadow = (q.y & (1u << 29u)) != 0u;
    s.inside = (q.y & (1u << 30u)) != 0u;
    s.shines = (q.y & (1u << 31u)) != 0u;
    return s;
}

// The colour of the material in a fine pixel, and how much of it the panes before it let through.
fn paint_and_pane(f: vec2<i32>) -> vec4<f32> {
    let c = cell(f, vec2<i32>(textureDimensions(paint)), i32(u.grid.x));
    return textureLoad(paint, c.xy, c.z, 0);
}

fn paint_at(f: vec2<i32>) -> vec3<f32> {
    return paint_and_pane(f).rgb;
}

fn shaded_at(f: vec2<i32>) -> vec3<f32> {
    let c = cell(f, vec2<i32>(textureDimensions(shaded)), i32(u.grid.y));
    return textureLoad(shaded, c.xy, c.z, 0).rgb;
}

struct Gathered {
    @location(0) shaded: vec4<f32>,
    @location(1) paint: vec4<f32>,
    @location(2) place: vec2<u32>,
};

// The images of a frame seen through a lens that bends or shifts the picture, brought into the picture.
@fragment
fn fs_gather(@builtin(position) pos: vec4<f32>) -> Gathered {
    var o: Gathered;
    o.shaded = vec4<f32>(0.0, 0.0, 0.0, 1.0);
    o.paint = vec4<f32>(0.0, 0.0, 0.0, 1.0);
    o.place = vec2<u32>(0u);
    let layer = i32(u.grid.w);
    let grid = i32(u.grid.x);
    let part = (vec2<f32>(f32(layer & 1), f32(layer >> 1u)) + vec2<f32>(0.5)) / f32(grid);
    let at = (floor(pos.xy) + part) / u.b.zw;
    let v = frame_to_dir(vec2<f32>(at.x * 2.0 - 1.0, 1.0 - at.y * 2.0));
    if (v.z <= 1.0e-4) {
        return o;
    }
    let s = vec2<f32>(v.x / v.z / u.a.x, v.y / v.z / u.a.z);
    if (abs(s.x) > 1.0 || abs(s.y) > 1.0) {
        return o;
    }
    let uv = vec2<f32>(s.x * 0.5 + 0.5, 0.5 - s.y * 0.5);
    let size = vec2<f32>(textureDimensions(geometry));
    let fine = uv * size * f32(grid);
    let f = vec2<i32>(floor(fine));
    o.paint = paint_and_pane(f);
    o.shaded = vec4<f32>(shaded_at(vec2<i32>(floor(uv * size * u.grid.y))), 1.0);
    o.place = place(f);
    // The pixel lies beside the middle of the fine pixel it is taken from: the distance goes on to it along
    // the face, or the steps from one fine pixel to the next would read as edges.
    let most = vec2<i32>(size) * grid - vec2<i32>(1);
    let own = clamp(f, vec2<i32>(0), most);
    let rise = vec2<f32>(face_rise(own, vec2<i32>(1, 0), most, o.place), face_rise(own, vec2<i32>(0, 1), most, o.place));
    let iz = bitcast<f32>(o.place.x);
    o.place.x = bitcast<u32>(max(iz + dot(rise, fine - vec2<f32>(own) - vec2<f32>(0.5)), iz * 0.01));
    return o;
}

// Whether two places are on faces that look alike and face one way, but for the last digits of their
// normals. A shadow that falls on a face does not divide it, and neither does the end of a room.
fn one_face(a: vec2<u32>, b: vec2<u32>) -> bool {
    return a.x != 0u && b.x != 0u && ((a.y ^ b.y) & 0x9ff00000u) == 0u && dot(faces(a.y), faces(b.y)) > 0.9999;
}

// How much the inverse of the distance grows to the next fine pixel along `way` on the face of fine pixel
// `f`, whose place is `here`: the smaller step of the two sides, 0 beside other faces.
fn face_rise(f: vec2<i32>, way: vec2<i32>, most: vec2<i32>, here: vec2<u32>) -> f32 {
    let next = min(f + way, most);
    let last = max(f - way, vec2<i32>(0));
    let after = place(next);
    let before = place(last);
    let up = bitcast<f32>(after.x) - bitcast<f32>(here.x);
    let down = bitcast<f32>(here.x) - bitcast<f32>(before.x);
    let on_after = any(next != f) && one_face(here, after);
    let on_before = any(last != f) && one_face(here, before);
    if (on_after && on_before) {
        return select(down, up, abs(up) < abs(down));
    }
    return select(select(0.0, down, on_before), up, on_after);
}

// ---- Lawns ----
// The blades of a lawn are far too many to draw. `fs_mow` tells for every pixel how much of the ground around
// it is lawn; where that is half, the lawn ends. Its sod says that the earth between the blades is lawn too; a
// blade that leans over a path is path.

// Level ground, with or without grass.
fn is_ground(s: Spot) -> bool {
    return s.iz > 0.0 && !s.leaf && (s.lawn || s.n.z > 0.95);
}

// How much the view through `p` (pixels) rises for each metre ahead.
fn climb(p: vec2<f32>) -> f32 {
    let v = frame_to_dir(vec2<f32>(p.x / u.b.z * 2.0 - 1.0, 1.0 - p.y / u.b.w * 2.0));
    return (v.y * sqrt(max(1.0 - u.ground.w * u.ground.w, 0.0)) + v.z * u.ground.w) / max(v.z, 1.0e-4);
}

// The place in a fine pixel, and how high it is.
fn spot_up(f: vec2<i32>) -> Spot {
    var s = spot(f);
    s.up = climb((vec2<f32>(f) + vec2<f32>(0.5)) / u.grid.x) / max(s.iz, 1.0e-6);
    return s;
}

// Pixels to the metre at the inverse distance `iz`.
fn to_scale(iz: f32) -> f32 {
    return iz / (u.view.x * u.grid.x);
}

// Whether `s` belongs to the ground at `here`: ground no higher or lower than blades and the slope of a lawn
// make it, or what rises no higher from it than grass, such as the side of a flagstone. A stake, a terrace over
// the lawn and what lies far behind do not.
fn one_ground(s: Spot, here: Spot) -> bool {
    if (s.iz <= 0.0 || here.iz <= 0.0 || s.leaf || s.inside != here.inside || abs(s.iz - here.iz) > 0.1 * max(s.iz, here.iz)) {
        return false;
    }
    let level = is_ground(s) && is_ground(here);
    let pixel = 1.0 / to_scale(min(s.iz, here.iz));
    let most = select(0.04, 0.15, level) + select(0.5, 3.0, level) * pixel;
    // What is no ground is measured from the ground.
    let over = select(s.up - here.up, here.up - s.up, is_ground(s) && !is_ground(here));
    return over < most && over > -0.15 - 3.0 * pixel;
}

// How steeply the view through `p` goes down: 1 straight from above.
fn downward(p: vec2<f32>) -> f32 {
    let v = normalize(frame_to_dir(vec2<f32>(p.x / u.b.z * 2.0 - 1.0, 1.0 - p.y / u.b.w * 2.0)));
    return -(v.y * sqrt(max(1.0 - u.ground.w * u.ground.w, 0.0)) + v.z * u.ground.w);
}

// How far around a pixel is looked for grass, in pixels: as far as blades stand high.
fn mow_reach(iz: f32) -> f32 {
    return clamp(0.06 * to_scale(iz), 1.5, 12.0);
}

// Tap `k` of `n`, spread evenly over a disc of radius 1.
fn on_disc(k: i32, n: i32) -> vec2<f32> {
    let turn = f32(k) * 2.3999632;
    return sqrt((f32(k) + 0.5) / f32(n)) * vec2<f32>(cos(turn), sin(turn));
}

// The ground a pixel shows, or what else it does; `iz` 0 for leaves.
fn ground_at(p: vec2<i32>) -> Spot {
    let g = i32(u.grid.x);
    var f = p * g;
    var s = spot(f);
    for (var k = 1; k < g * g && !is_ground(s); k = k + 1) {
        f = p * g + vec2<i32>(k % g, k / g);
        s = spot(f);
    }
    s = spot_up(f);
    s.iz = select(s.iz, 0.0, s.leaf);
    return s;
}

// How much the panes before a pixel let through.
fn pane_at(p: vec2<i32>) -> f32 {
    let g = i32(u.grid.x);
    var sum = 0.0;
    for (var k = 0; k < g * g; k = k + 1) {
        sum = sum + paint_and_pane(p * g + vec2<i32>(k % g, k / g)).a;
    }
    return sum / f32(g * g);
}

struct Mown {
    // x: how much of the ground around is lawn, y: how much of the sun is kept from that, w: how light it is
    // in the shaded picture. z: 0 off the ground, else a quarter and as much more as the colour beside the
    // lawn is another.
    @location(0) around: vec4<f32>,
    // x: the number of its colour, y: how much the panes before it let through.
    @location(1) which: vec4<f32>,
};

@fragment
fn fs_mow(@builtin(position) pos: vec4<f32>) -> Mown {
    var o: Mown;
    o.around = vec4<f32>(0.0);
    o.which = vec4<f32>(0.0);
    let here = ground_at(vec2<i32>(floor(pos.xy)));
    if (here.iz <= 0.0) {
        return o;
    }
    // A circle on the ground is seen as flat as the view is.
    let down = downward(pos.xy);
    let r = mow_reach(here.iz) * mix(1.0, 1.5, smoothstep(0.5, 1.0, down)) * vec2<f32>(1.0, clamp(1.6 * down, 0.35, 1.0));
    var counts: array<f32, 16>;
    var lawn = 0.0;
    var sod = 0.0;
    var other = vec4<f32>(0.0);
    var other_up = 0.0;
    var tilt = 0.0;
    // Where on the disc the one and the other lie.
    var lawn_on = vec2<f32>(0.0);
    var other_on = vec2<f32>(0.0);
    var dark = 0.0;
    var tone = 0.0;
    // How high the blades are.
    var tips: array<f32, 24>;
    for (var k = 0; k < 24; k = k + 1) {
        let on = on_disc(k, 24);
        let at = pos.xy + r * on;
        let f = vec2<i32>(floor(at * u.grid.x));
        let s = spot_up(f);
        tips[k] = 1.0e6;
        // What stands on the lawn is none of it, but for its foot.
        if (!one_ground(s, here)) {
            continue;
        }
        if (s.lawn) {
            lawn = lawn + 1.0;
            lawn_on = lawn_on + on;
            sod = sod + select(0.0, 1.0, s.sod);
            tips[k] = select(s.up, 1.0e6, s.sod);
            counts[s.group] = counts[s.group] + 1.0;
            dark = dark + s.dark;
            tone = tone + tone_at(vec2<i32>(floor(at * u.grid.y)));
        } else {
            other = other + vec4<f32>(paint_at(f), 1.0);
            other_up = other_up + s.up;
            tilt = max(tilt, select(0.0, 1.0 - s.n.z, is_ground(s)));
            other_on = other_on + on;
        }
    }
    if (lawn <= 0.0) {
        o.around.z = select(0.0, 0.25, is_ground(here));
        return o;
    }
    var most = 0;
    for (var k = 1; k < GROUPS; k = k + 1) {
        most = select(most, k, counts[k] > counts[most]);
    }
    // On a slope the sod can lie under the earth: seen from above a lawn then shows much of that, from the
    // side none of it.
    var weight = select(1.0, mix(1.0, 9.0, smoothstep(0.1, 0.9, down)), sod < 0.5);
    // Where all that is seen of the blades are tips that stick out of other ground, here and there and not on
    // one side of it, that is a thin path laid over grass, unless it is a slope the grass stands in. A level
    // face is drawn a little behind its place, so what lies less than a pixel or two under it shows too.
    other_up = other_up / max(other.a, 1.0);
    var out_of = 0.0;
    for (var k = 0; k < 24; k = k + 1) {
        out_of = out_of + select(0.0, 1.0, tips[k] > other_up - 1.5 / to_scale(here.iz) && tips[k] < other_up + 0.03);
    }
    let apart_on = length(lawn_on / lawn - other_on / max(other.a, 1.0));
    let strewn = smoothstep(0.6, 0.95, out_of / lawn) * (1.0 - smoothstep(0.45, 0.75, apart_on));
    weight = mix(weight, 0.12, select(0.0, strewn * (1.0 - smoothstep(0.002, 0.006, tilt)), other.a > 0.0));
    let grown = sod + (lawn - sod) * weight;
    let pane = pane_at(vec2<i32>(floor(pos.xy)));
    let apart = unlike(encode(through_pane(lawn_colour(most), most, pane)), encode(other.rgb / max(other.a, 1.0)));
    let rim = select(0.0, clamp(apart, 0.0, 1.0), other.a > 0.0);
    o.around = vec4<f32>(grown / max(grown + other.a, 0.01), dark / lawn, 0.25 + 0.75 * rim, tone / lawn);
    o.which = vec4<f32>((f32(most) + 0.5) / f32(GROUPS), pane, 0.0, 0.0);
    return o;
}

// The lawns of one colour in a column. The first row is what they are painted: the colour of the blades, and the
// more earth is seen between them the more as light as the two together, or as the earth is where that is painted
// as grass; alpha says how much it is that. The second is how light they are in the shaded picture, in the sun
// and out of it, and whether there is any of each. The third is the colour of the panes they are seen through.
@fragment
fn fs_turf(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let group = i32(floor(pos.x));
    let own = u.lawns[group];
    if (own.w < 0.5) {
        return vec4<f32>(0.0);
    }
    var all = vec4<f32>(0.0);
    // A little of the blades' own colour, for a lawn of which hardly a blade is met.
    var blades = 0.01 * vec4<f32>(own.rgb, 1.0);
    var earth = vec4<f32>(0.0);
    var tones = vec4<f32>(0.0);
    // The same of the blades behind a pane, and how much of them that lets through.
    var behind = vec4<f32>(0.0);
    var clear = 0.0;
    for (var k = 0; k < SAMPLES.x * SAMPLES.y; k = k + 1) {
        let f = sample_at(k);
        let s = spot(f);
        if (!s.lawn || s.group != group) {
            continue;
        }
        let c = paint_and_pane(f);
        if (c.a < CLEAR) {
            behind = behind + select(1.0, 0.0, s.sod) * vec4<f32>(c.rgb, 1.0);
            clear = clear + select(c.a, 0.0, s.sod);
            continue;
        }
        let part = vec4<f32>(c.rgb, 1.0);
        all = all + part;
        blades = blades + select(1.0, 0.0, s.sod) * part;
        earth = earth + select(0.0, 1.0, s.sod) * part;
        tones = tones + by_light(tone_at(f * i32(u.grid.y) / i32(u.grid.x)), s.dark);
    }
    let blade = blades.rgb / blades.a;
    if (pos.y > 2.0) {
        let part = clear / max(behind.a, 1.0);
        let pane = (behind.rgb / max(behind.a, 1.0) - blade * part) / max(1.0 - part, 0.01);
        return select(vec4<f32>(SKY_IN_GLASS, 1.0), vec4<f32>(clamp(pane, vec3<f32>(0.0), vec3<f32>(1.0)), 1.0), behind.a > 0.0);
    }
    let as_seen = clamp(luma(all.rgb) / max(all.a, 1.0) / max(luma(blade), 0.001), 0.3, 2.0);
    let from_above = blade * select(1.0, as_seen, all.a > 0.0);
    let ground = earth.rgb / max(earth.a, 1.0);
    let bare = 1.0 - smoothstep(0.55, 0.9, blades.a / max(all.a, 0.01));
    let alike = bare * (1.0 - smoothstep(0.15, 0.35, unlike(encode(ground), encode(from_above)))) * smoothstep(0.0, 20.0, earth.a);
    if (pos.y < 1.0) {
        return vec4<f32>(mix(mix(blade, from_above, bare), ground, alike), alike);
    }
    var light = vec4<f32>(tones.xy / max(tones.zw, vec2<f32>(1.0)), min(tones.zw, vec2<f32>(1.0)));
    if (alike > 0.0) {
        // As light as the painted grass beside it.
        var beside = vec4<f32>(0.0);
        for (var k = 0; k < SAMPLES.x * SAMPLES.y; k = k + 1) {
            let f = sample_at(k);
            let s = spot(f);
            if (is_ground(s) && !s.lawn && !s.inside) {
                let c = paint_and_pane(f);
                let same = c.a >= CLEAR && unlike(encode(c.rgb), encode(ground)) < 0.08;
                beside = beside + select(0.0, 1.0, same) * by_light(tone_at(f * i32(u.grid.y) / i32(u.grid.x)), select(0.0, 1.0, s.shadow));
            }
        }
        let known = smoothstep(vec2<f32>(0.0), vec2<f32>(20.0), beside.zw) * alike;
        light = vec4<f32>(mix(light.xy, beside.xy / max(beside.zw, vec2<f32>(1.0)), known), max(light.zw, step(vec2<f32>(0.01), known)));
    }
    return light;
}

// Fine pixel `k` of those that are looked at to know the picture as a whole.
fn sample_at(k: i32) -> vec2<i32> {
    let at = vec2<f32>(vec2<i32>(k % SAMPLES.x, k / SAMPLES.x)) + vec2<f32>(0.5);
    return vec2<i32>(at / vec2<f32>(SAMPLES) * vec2<f32>(textureDimensions(geometry)) * u.grid.x);
}

// `colour` of a lawn as the panes before it show it, which let through as much as `pane`.
fn through_pane(colour: vec3<f32>, group: i32, pane: f32) -> vec3<f32> {
    return mix(textureLoad(turf, vec2<i32>(group, 2), 0).rgb, colour, select(pane, 1.0, pane >= CLEAR));
}

// How unlike two colours (sRGB) are: another hue counts for more than a lighter shade, so a grey bed ends at a
// line where painted grass around the lawn does not.
fn unlike(a: vec3<f32>, b: vec3<f32>) -> f32 {
    let d = a - b;
    return max(length(d), 2.0 * length(d - vec3<f32>(luma(a) - luma(b))));
}

fn lawn_colour(group: i32) -> vec3<f32> {
    return textureLoad(turf, vec2<i32>(group, 0), 0).rgb;
}

// A tone in the sun as x or out of it as y; z and w count them. What is at the border of a shadow is neither.
fn by_light(tone: f32, dark: f32) -> vec4<f32> {
    let part = vec2<f32>(select(0.0, 1.0, dark < 0.1), select(0.0, 1.0, dark > 0.8));
    return vec4<f32>(tone * part, part);
}

fn mown_at(p: vec2<f32>) -> vec4<f32> {
    return textureLoad(mown, clamp(vec2<i32>(floor(p)), vec2<i32>(0), vec2<i32>(textureDimensions(mown)) - vec2<i32>(1)), 0);
}

fn which_at(p: vec2<f32>) -> vec2<f32> {
    return textureLoad(which, clamp(vec2<i32>(floor(p)), vec2<i32>(0), vec2<i32>(textureDimensions(which)) - vec2<i32>(1)), 0).xy;
}

// The number of the colour of the lawn at `p`.
fn group_at(p: vec2<f32>) -> i32 {
    return i32(floor(which_at(p).x * f32(GROUPS)));
}

// How much the panes before the lawn at `p` let through.
fn pane_before(p: vec2<f32>) -> f32 {
    return which_at(p).y;
}

// How much of the ground around is lawn, without the unevenness of single taps: the rim runs where it is half.
fn share_at(p: vec2<f32>) -> f32 {
    var sum = 0.0;
    var count = 0.0;
    for (var k = 0; k < 9; k = k + 1) {
        let m = mown_at(p + vec2<f32>(vec2<i32>(k % 3 - 1, k / 3 - 1)));
        sum = sum + m.x * select(0.0, 1.0, m.z > 0.0);
        count = count + select(0.0, 1.0, m.z > 0.0);
    }
    return sum / max(count, 1.0);
}

// The lawn at a pixel.
struct Lawn {
    // How much of the ground in the pixel it covers.
    over: f32,
    // Whether it is in the sun's shadow: 0 or 1 but at the border of the shadow.
    shadow: f32,
    inside: bool,
    colour: vec3<f32>,
    // How light it is in the shaded picture, evened out over what lies as much in the sun.
    light: f32,
    // The ground the pixel shows.
    here: Spot,
    // How much its colour is that of earth painted as grass.
    earth: f32,
    // The ground beside it, where the pixel is at its rim: colour and lightness, below 0 for none.
    beside: vec4<f32>,
};

fn lawn_at(p: vec2<f32>) -> Lawn {
    var o: Lawn;
    o.beside = vec4<f32>(-1.0);
    let own = mown_at(p);
    // Ground without a blade near: most of a paved yard.
    let share = select(0.0, share_at(p), own.z > 0.0);
    if (share <= 0.0) {
        return o;
    }
    let here = ground_at(vec2<i32>(floor(p)));
    o.here = here;
    let r = mow_reach(here.iz);
    o.inside = here.inside;
    o.over = clamp((share - 0.5) * r + 0.5, 0.0, 1.0);
    // The shadow of a thin thing is never full: it counts from a quarter on.
    o.shadow = smoothstep(0.18, 0.32, own.y);
    var sum = vec4<f32>(0.0);
    if (o.over < 1.0) {
        for (var k = 0; k < 20; k = k + 1) {
            let at = p + 1.7 * r * on_disc(k, 20);
            let f = vec2<i32>(floor(at * u.grid.x));
            let s = spot_up(f);
            if (one_ground(s, here) && !s.lawn) {
                sum = sum + vec4<f32>(paint_at(f), tone_at(vec2<i32>(floor(at * u.grid.y))));
                o.beside.a = o.beside.a + 1.0;
            }
        }
        let n = o.beside.a + 1.0;
        o.beside = select(vec4<f32>(-1.0), sum / max(n, 1.0), n > 0.0);
    }
    var colour = vec4<f32>(0.0);
    for (var k = 0; k < 9; k = k + 1) {
        let q = p + vec2<f32>(vec2<i32>(k % 3 - 1, k / 3 - 1));
        colour = colour + select(0.0, 1.0, mown_at(q).x > 0.0) * vec4<f32>(lawn_colour(group_at(q)), 1.0);
    }
    let group = group_at(p);
    let pane = pane_before(p);
    o.colour = through_pane(colour.rgb / max(colour.a, 1.0), group, pane);
    o.earth = select(textureLoad(turf, vec2<i32>(group, 0), 0).a, 0.0, here.inside);
    var tones = vec4<f32>(0.0);
    for (var k = 0; k < 16; k = k + 1) {
        let q = p + 16.0 * u.grid.z * on_disc(k, 16);
        let m = mown_at(q);
        tones = tones + by_light(m.w, m.y) * select(0.0, 1.0, m.x > 0.5 && group_at(q) == group && abs(pane_before(q) - pane) < 0.02);
    }
    var light = select(vec2<f32>(own.w), tones.xy / max(tones.zw, vec2<f32>(1.0)), tones.zw > vec2<f32>(0.0));
    // By day the sun is as bright on all of it, though a room has darker corners; by night each lamp has its
    // pool of light.
    let whole = textureLoad(turf, vec2<i32>(group, 1), 0);
    light = mix(light, whole.xy, whole.zw * select(0.0, select(mix(0.9, 1.0, o.earth), 0.75, here.inside), u.sun.w > 0.5 && pane >= CLEAR));
    o.light = mix(light.x, light.y, smoothstep(0.05, 0.6, own.y));
    if (o.beside.a >= 0.0) {
        // Where painted grass goes on beside it there is no rim, nor marks of the blades that lean over that.
        o.over = mix(o.over, 1.0, o.earth * (1.0 - smoothstep(0.04, 0.12, unlike(encode(o.beside.rgb), encode(o.colour)))));
    }
    return o;
}

// A few short strokes, as a pen sets them on a lawn it leaves white: at its rim, around what stands on it
// and in the foreground.
fn grass_strokes(p: vec2<f32>) -> f32 {
    let unit = u.grid.z;
    let side = 30.0 * unit;
    let home = vec2<i32>(floor(p / side));
    let front = spot(vec2<i32>(floor(p * u.grid.x))).iz;
    var best = 0.0;
    for (var k = 0; k < 6; k = k + 1) {
        let i = home + vec2<i32>(k % 3 - 1, k / 3);
        let root = (vec2<f32>(i) + vec2<f32>(hash(i, 201u), hash(i, 202u))) * side;
        let own = mown_at(root);
        if (own.x < 0.5) {
            continue;
        }
        let iz = ground_at(vec2<i32>(floor(root))).iz;
        // What stands before the tuft hides it.
        if (front > iz * 1.06) {
            continue;
        }
        let d = 11.0 * unit;
        let least = min(min(mown_at(root + vec2<f32>(d, 0.0)).x, mown_at(root - vec2<f32>(d, 0.0)).x), min(mown_at(root + vec2<f32>(0.0, d)).x, mown_at(root - vec2<f32>(0.0, d)).x));
        let close = smoothstep(0.7, 1.7, iz * u.view.y) * smoothstep(0.50, 0.72, noise(vec2<f32>(i) / 2.7, 203u));
        // From above blades are points.
        let seen = 1.0 - 0.8 * smoothstep(0.55, 0.95, downward(root));
        if (hash(i, 204u) > seen * max(select(0.0, 0.34, least < 0.5), 0.45 * close)) {
            continue;
        }
        let tall = clamp(0.09 * to_scale(iz), 5.0 * unit, 15.0 * unit) * mix(0.65, 1.15, hash(i, 208u));
        let blades = 2 + i32(3.99 * hash(i, 209u));
        for (var j = 0; j < blades; j = j + 1) {
            let n = i * 4 + vec2<i32>(j, 0);
            let beside = f32(j) - 0.5 * f32(blades - 1) + 0.7 * (hash(n, 210u) - 0.5);
            let foot = root + vec2<f32>(beside * 0.24 * tall, 0.15 * tall * hash(n, 205u));
            let up = (foot.y - p.y) / (tall * mix(0.45, 1.0, hash(n, 206u)));
            if (up < 0.0 || up > 1.0) {
                continue;
            }
            let lean = beside * 0.2 + 0.5 * (hash(n, 207u) - 0.5);
            let off = abs(p.x - foot.x - lean * tall * up * up);
            let pen = unit * mix(0.75, 0.2, up);
            best = max(best, 1.0 - smoothstep(pen, pen + 0.8 * unit, off));
        }
    }
    return best;
}

// ---- Lines ----

// Whether the border between `c` and `s` lies in the grass: blade before blade, blade before earth or before
// the foot of what stands there. `ground`: that of the pixel, `iz` 0 when no grass is around.
fn in_the_grass(c: Spot, s: Spot, ground: Spot) -> bool {
    // The edges of a stone or of a bed at the rim of a lawn: the rim is the line.
    let stone = !(c.look == s.look && is_ground(c) && is_ground(s)) && one_ground(c, ground) && one_ground(s, ground);
    if (stone || (!c.lawn && !s.lawn)) {
        return stone;
    }
    if (is_ground(c) && is_ground(s)) {
        // Not where a lawn ends in the air and another lies below.
        return one_ground(c, s);
    }
    let blade = select(s.iz, c.iz, c.lawn);
    let other = select(c.iz, s.iz, c.lawn);
    return blade >= other && (c.leaf || s.leaf || abs(blade - other) < 0.1 * blade);
}

// The rim of a lawn through a pixel, as strong as the ground beside it is of another colour.
fn lawn_rim(p: vec2<f32>) -> f32 {
    let own = mown_at(p);
    if (own.x <= 0.0 || own.z < 0.3) {
        return 0.0;
    }
    let share = share_at(p);
    if (abs(share - 0.5) > 0.45) {
        return 0.0;
    }
    var slope = vec2<f32>(0.0);
    for (var k = 0; k < 4; k = k + 1) {
        let way = vec2<f32>(vec2<i32>(select(0, 1, k < 2), select(1, 0, k < 2)) * select(-1, 1, (k & 1) == 0));
        let there = p + way * 2.0;
        slope = slope + way * select(share, share_at(there), mown_at(there).z > 0.0) / 4.0;
    }
    let off = abs(share - 0.5) / max(length(slope), 0.02);
    return (1.0 - smoothstep(0.4, 1.3, off)) * smoothstep(0.10, 0.26, (own.z - 0.25) / 0.75);
}

// The lines through a fine pixel: outlines, all lines, the lines of leaves, leaves.
fn edge_at(at: vec2<i32>) -> vec4<f32> {
    // At the picture's own edge there is no neighbour to tell an edge by: the next pixel answers.
    let size = vec2<i32>(textureDimensions(geometry)) * i32(u.grid.x);
    let f = clamp(at, vec2<i32>(1), max(size - vec2<i32>(2), vec2<i32>(1)));
    var c = spot(f);
    var near = array<Spot, 4>(spot(f - vec2<i32>(1, 0)), spot(f + vec2<i32>(1, 0)), spot(f - vec2<i32>(0, 1)), spot(f + vec2<i32>(0, 1)));
    // Where a strip of earth lies between the grass and a stone, the stone keeps its own line.
    let grown = mown_at(vec2<f32>(f) / u.grid.x).x > 0.35;
    if (grown || c.lawn || near[0].lawn || near[1].lawn || near[2].lawn || near[3].lawn) {
        // Nothing ends there: what lies on the other side goes on.
        var goes_on = vec4<bool>(false);
        var ground: Spot;
        if (grown) {
            ground = ground_at(f / i32(u.grid.x));
        }
        c.up = climb((vec2<f32>(f) + vec2<f32>(0.5)) / u.grid.x) / max(c.iz, 1.0e-6);
        for (var i = 0; i < 4; i = i + 1) {
            let way = vec2<f32>(vec2<i32>(select(0, 1, i < 2), select(1, 0, i < 2)) * select(1, -1, (i & 1) == 0));
            near[i].up = climb((vec2<f32>(f) + way + vec2<f32>(0.5)) / u.grid.x) / max(near[i].iz, 1.0e-6);
            goes_on[i] = in_the_grass(c, near[i], ground);
        }
        for (var i = 0; i < 4; i = i + 1) {
            if (goes_on[i]) {
                // As the face goes on to the other side.
                let far = near[i ^ 1];
                let on = !c.lawn && !goes_on[i ^ 1] && far.iz > 0.0 && far.look == c.look && dot(far.n, c.n) > 0.95;
                near[i] = c;
                near[i].iz = select(c.iz, 2.0 * c.iz - far.iz, on);
            }
        }
    }
    let steps = abs(vec4<f32>(near[0].iz, near[1].iz, near[2].iz, near[3].iz) - vec4<f32>(c.iz));
    let bends = abs(vec2<f32>(near[0].iz + near[1].iz, near[2].iz + near[3].iz) - vec2<f32>(2.0 * c.iz));
    var top = c.iz;
    var low = c.iz;
    var fold = 0.0;
    var leaf = c.leaf;
    for (var i = 0; i < 4; i = i + 1) {
        let s = near[i];
        top = max(top, s.iz);
        low = min(low, s.iz);
        // A leaf in front of a wall is a leaf's line, a post in front of leaves is the post's.
        leaf = leaf || (s.leaf && s.iz > c.iz);
        if (s.iz > 0.0 && c.iz > 0.0) {
            fold = max(fold, 1.0 - smoothstep(0.88, 0.955, dot(s.n, c.n)));
            fold = max(fold, select(0.0, 0.7, s.look != c.look));
        }
    }
    if (top <= 0.0) {
        return vec4<f32>(0.0);
    }
    // One over the distance is linear across a flat face: what bends it is an edge. The bend is measured
    // in the width of a pixel there and by how steeply the face falls away, the step in shares of the
    // distance.
    let width = top * u.view.x;
    let slope = max(min(steps.x, steps.y), min(steps.z, steps.w)) / width;
    let gap = smoothstep(0.8 + 0.6 * slope, 2.4 + 1.2 * slope, max(bends.x, bends.y) / width);
    let line = max(gap, fold);
    if (leaf) {
        return vec4<f32>(0.0, 0.0, line, select(0.0, 1.0, c.leaf));
    }
    return vec4<f32>(gap * smoothstep(0.03, 0.18, (top - low) / top), line, 0.0, 0.0);
}

@fragment
fn fs_ink(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let g = i32(u.grid.x);
    let p = vec2<i32>(floor(pos.xy)) * g;
    var sum = vec4<f32>(0.0);
    for (var y = 0; y < g; y = y + 1) {
        for (var x = 0; x < g; x = x + 1) {
            sum = sum + edge_at(p + vec2<i32>(x, y));
        }
    }
    sum = sum / f32(g * g);
    sum.g = max(sum.g, lawn_rim(pos.xy));
    return sum;
}

fn ink_load(p: vec2<i32>) -> f32 {
    return textureLoad(ink, clamp(p, vec2<i32>(0), vec2<i32>(textureDimensions(ink)) - vec2<i32>(1)), 0).g;
}

// Which way the line through a pixel runs (twice its angle), how far off the pixel's middle it lies
// (to its left, pixels) and how straight it is, from where the ink around lies.
@fragment
fn fs_trace(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let p = vec2<i32>(floor(pos.xy));
    // In the gaps of a broken line too: what is drawn is evened out along it.
    let near = max(max(ink_load(p), ink_load(p + vec2<i32>(2, 0))), max(ink_load(p - vec2<i32>(2, 0)), max(ink_load(p + vec2<i32>(0, 2)), ink_load(p - vec2<i32>(0, 2)))));
    if (near < 0.3) {
        return vec4<f32>(0.5, 0.5, 0.5, 0.0);
    }
    var mass = 0.0;
    var m = vec2<f32>(0.0);
    var xx = 0.0;
    var xy = 0.0;
    var yy = 0.0;
    for (var y = -3; y <= 3; y = y + 1) {
        for (var x = -3; x <= 3; x = x + 1) {
            let d = vec2<f32>(f32(x), f32(y));
            let w = ink_load(p + vec2<i32>(x, y)) * max(1.0 - dot(d, d) / 14.0, 0.0);
            mass = mass + w;
            m = m + d * w;
            xx = xx + w * d.x * d.x;
            xy = xy + w * d.x * d.y;
            yy = yy + w * d.y * d.y;
        }
    }
    m = m / mass;
    xx = xx / mass - m.x * m.x;
    xy = xy / mass - m.x * m.y;
    yy = yy / mass - m.y * m.y;
    let twice = vec2<f32>(xx - yy, 2.0 * xy);
    let spread = length(twice);
    let c = twice / max(spread, 1.0e-6);
    let angle = 0.5 * atan2(c.y, c.x);
    let off = dot(m, vec2<f32>(-sin(angle), cos(angle)));
    return vec4<f32>(c * 0.5 + vec2<f32>(0.5), clamp(off / 4.0 + 0.5, 0.0, 1.0), clamp(spread / max(xx + yy, 1.0e-6), 0.0, 1.0));
}

// How much is drawn around, an eighth of the size.
@fragment
fn fs_busy(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let corner = floor(pos.xy) * 8.0;
    var sum = vec4<f32>(0.0);
    for (var y = 0; y < 4; y = y + 1) {
        for (var x = 0; x < 4; x = x + 1) {
            let at = (corner + vec2<f32>(f32(x), f32(y)) * 2.0 + vec2<f32>(1.0)) / u.b.zw;
            sum = sum + textureSampleLevel(ink, soft, at, 0.0);
        }
    }
    return sum / 16.0;
}

// How light the shaded picture is, as the eye sees it: the mean and twice the spread.
@fragment
fn fs_meter() -> @location(0) vec4<f32> {
    let size = vec2<f32>(textureDimensions(geometry));
    var sum = 0.0;
    var squares = 0.0;
    var count = 0.0;
    for (var y = 0; y < 27; y = y + 1) {
        for (var x = 0; x < 48; x = x + 1) {
            let p = vec2<i32>((vec2<f32>(f32(x), f32(y)) + vec2<f32>(0.5)) / vec2<f32>(48.0, 27.0) * size);
            if (u.view.w < 0.5 && place(p * i32(u.grid.x)).x == 0u) {
                continue;
            }
            let l = tone_at(p * i32(u.grid.y));
            sum = sum + l;
            squares = squares + l * l;
            count = count + 1.0;
        }
    }
    let mean = sum / max(count, 1.0);
    let spread = sqrt(max(squares / max(count, 1.0) - mean * mean, 0.0));
    return vec4<f32>(mean, clamp(2.0 * spread, 0.0, 1.0), 0.0, 1.0);
}

fn busy_at(p: vec2<f32>) -> vec4<f32> {
    let size = vec2<f32>(textureDimensions(busy)) * 8.0;
    let d = 6.0;
    return 0.25
        * (textureSampleLevel(busy, soft, (p + vec2<f32>(d, d)) / size, 0.0) + textureSampleLevel(busy, soft, (p + vec2<f32>(-d, d)) / size, 0.0)
            + textureSampleLevel(busy, soft, (p + vec2<f32>(d, -d)) / size, 0.0)
            + textureSampleLevel(busy, soft, (p + vec2<f32>(-d, -d)) / size, 0.0));
}

fn ink_at(p: vec2<f32>) -> vec4<f32> {
    return textureSampleLevel(ink, soft, p / u.b.zw, 0.0);
}

fn trace_at(p: vec2<f32>) -> vec4<f32> {
    return textureLoad(trace, clamp(vec2<i32>(floor(p)), vec2<i32>(0), vec2<i32>(textureDimensions(trace)) - vec2<i32>(1)), 0);
}

fn way_of(t: vec4<f32>) -> vec2<f32> {
    let angle = 0.5 * atan2(t.g - 0.5, t.r - 0.5);
    return vec2<f32>(cos(angle), sin(angle));
}

// The ink at `p`, evened out along the line that runs there: a hairline that the pixels break into
// dots is a line again.
fn ink_along(p: vec2<f32>) -> vec4<f32> {
    let t = textureSampleLevel(trace, soft, p / u.b.zw, 0.0);
    let own = ink_at(p);
    if (t.a < 0.4) {
        return own;
    }
    let way = way_of(t);
    var sum = own;
    for (var k = 1; k <= 4; k = k + 1) {
        let d = way * f32(k) * 1.5;
        sum = sum + ink_at(p + d) + ink_at(p - d);
    }
    let off = abs(t.b - 0.5) * 4.0;
    return mix(own, sum / 9.0, smoothstep(0.4, 0.8, t.a) * (1.0 - smoothstep(0.7, 1.3, off)));
}

// The ink within `r` pixels of `p`: a broader stroke.
fn ink_near(p: vec2<f32>, r: f32) -> vec4<f32> {
    let e = r * 0.7071;
    var m = max(ink_at(p), max(ink_at(p + vec2<f32>(r, 0.0)), ink_at(p - vec2<f32>(r, 0.0))));
    m = max(m, max(ink_at(p + vec2<f32>(0.0, r)), ink_at(p - vec2<f32>(0.0, r))));
    m = max(m, max(ink_at(p + vec2<f32>(e, e)), ink_at(p - vec2<f32>(e, e))));
    return max(m, max(ink_at(p + vec2<f32>(e, -e)), ink_at(p + vec2<f32>(-e, e))));
}

// How far a hand strays from a ruler at `p`, in units.
fn stray(q: vec2<f32>, seed: u32) -> vec2<f32> {
    let wide = vec2<f32>(noise(q / 83.0, seed), noise(q / 83.0, seed + 1u)) - vec2<f32>(0.5);
    let fine = vec2<f32>(noise(q / 21.0, seed + 2u), noise(q / 21.0, seed + 3u)) - vec2<f32>(0.5);
    return wide * 3.2 + fine * 0.9;
}

// The ends of straight lines drawn a little past the corner they stop at.
fn past_the_corner(p: vec2<f32>) -> f32 {
    let unit = u.grid.z;
    var best = 0.0;
    for (var ring = 1; ring <= 3; ring = ring + 1) {
        let d = 4.0 * f32(ring) * unit;
        let ways = 24 * ring;
        for (var k = 0; k < ways; k = k + 1) {
            let turn = f32(k) * 6.2831853 / f32(ways);
            let q = floor(p + d * vec2<f32>(cos(turn), sin(turn))) + vec2<f32>(0.5);
            let t = trace_at(q);
            if (t.a < 0.8) {
                continue;
            }
            let dir = way_of(t);
            let on = q + vec2<f32>(-dir.y, dir.x) * (t.b - 0.5) * 4.0;
            let r = p - on;
            let beside = abs(dir.x * r.y - dir.y * r.x);
            if (beside > 0.9 * unit) {
                continue;
            }
            let back = dir * select(1.0, -1.0, dot(dir, r) > 0.0);
            let goes_on = min(ink_at(on + back * 4.0 * unit).g, ink_at(on + back * 9.0 * unit).g);
            // How far this line is overdrawn: some not at all, some as far as the last ring.
            let reach = clamp(3.6 * hash(vec2<i32>(on / (17.0 * unit)), 71u) - f32(ring) + 0.6, 0.0, 1.0);
            best = max(best, (1.0 - smoothstep(0.3 * unit, 0.9 * unit, beside)) * smoothstep(0.35, 0.6, goes_on) * reach);
        }
    }
    return best;
}

// How dark a line at `p` is for its distance.
fn far_off(p: vec2<f32>) -> f32 {
    let g = i32(u.grid.x);
    let f = vec2<i32>(floor(p)) * g;
    var iz = max(max(spot(f).iz, spot(f + vec2<i32>(2 * g, 0)).iz), max(spot(f - vec2<i32>(2 * g, 0)).iz, spot(f + vec2<i32>(0, 2 * g)).iz));
    iz = max(iz, spot(f - vec2<i32>(0, 2 * g)).iz);
    if (iz <= 0.0) {
        return 0.4;
    }
    return mix(1.0, 0.34, smoothstep(0.0, 1.0, log(1.0 / (iz * u.view.y)) / log(u.view.z / u.view.y)));
}

// How well a pen covers a pixel a line runs through.
fn firm(v: f32) -> f32 {
    return smoothstep(0.04, 0.6, v);
}

// Plants: a crown of small leaves is the outline of the puffs it is made of and the upper side of some of
// them, larger leaves are drawn one by one.
fn leaf_lines(p: vec2<f32>, own: f32) -> f32 {
    let unit = u.grid.z;
    let far = 10.0 * unit;
    let wide = 0.2 * (busy_at(p) + busy_at(p + vec2<f32>(far, 0.0)) + busy_at(p - vec2<f32>(far, 0.0)) + busy_at(p + vec2<f32>(0.0, far))
        + busy_at(p - vec2<f32>(0.0, far)));
    if (wide.a <= 0.002) {
        return 0.0;
    }
    let small = smoothstep(0.30, 0.50, wide.b / wide.a);
    // Nothing is drawn over what stands before the leaves.
    let g = i32(u.grid.x);
    let here = spot(vec2<i32>(floor(p)) * g);
    var leaf_iz = 0.0;
    for (var k = 0; k < 12; k = k + 1) {
        let turn = f32(k) * 0.5235988;
        let s = spot(vec2<i32>(floor(p + (4.0 + 4.0 * f32(k % 3)) * unit * vec2<f32>(cos(turn), sin(turn)))) * g);
        leaf_iz = max(leaf_iz, select(0.0, s.iz, s.leaf));
    }
    if (!here.leaf && here.iz > leaf_iz * 1.01) {
        return 0.0;
    }
    let pen = unit * mix(0.45, 0.85, noise(p / (23.0 * unit), 60u));
    // No two puffs are round alike.
    let q = p / far + 0.75 * (vec2<f32>(noise(p / (8.0 * unit), 63u), noise(p / (8.0 * unit), 64u)) - vec2<f32>(0.5));
    let home = vec2<i32>(floor(q));
    var union_off = 1.0e3;
    var arcs = 0.0;
    for (var y = -2; y <= 2; y = y + 1) {
        for (var x = -2; x <= 2; x = x + 1) {
            let i = home + vec2<i32>(x, y);
            let c = vec2<f32>(i) + vec2<f32>(0.15) + 0.7 * vec2<f32>(hash(i, 53u), hash(i, 54u));
            let there = textureSampleLevel(busy, soft, c * far / (vec2<f32>(textureDimensions(busy)) * 8.0), 0.0).a;
            if (there < 0.45) {
                continue;
            }
            let r = mix(0.45, 1.05, hash(i, 55u));
            let to = q - c;
            let off = length(to) - r;
            union_off = min(union_off, off);
            // The side toward the light, up and a little to one hand.
            let lean = 0.9 * (hash(i, 56u) - 0.5);
            let up = dot(to / max(length(to), 1.0e-4), vec2<f32>(sin(lean), -cos(lean)));
            let picked = select(0.0, 1.0, hash(i, 57u) > 0.8);
            arcs = max(arcs, picked * smoothstep(0.25, 0.75, up) * (1.0 - smoothstep(0.6 * pen, 0.6 * pen + 0.9 * unit, abs(off) * far)));
        }
    }
    let lifted = smoothstep(0.2, 0.36, noise(p / (13.0 * unit), 65u));
    let rim = (1.0 - smoothstep(pen, pen + 0.9 * unit, abs(union_off) * far)) * lifted;
    let inside = smoothstep(0.0, 0.25, -union_off);
    // Deep in a crown, and all over a lawn, only a group of marks here and there.
    let deep = smoothstep(0.72, 0.95, wide.a);
    let group = smoothstep(0.54, 0.64, cloud(p / (48.0 * unit), 66u));
    let marks = max(rim, arcs * inside * 0.65) * mix(1.0, 0.8 * group, deep);
    return max(marks * small, firm(own) * 0.8 * (1.0 - small));
}

// The ink of a hand-drawn picture at `p`, 0..1.
fn hand_lines(p: vec2<f32>, weight: f32) -> f32 {
    let unit = u.grid.z;
    let q = p / unit;
    let around = busy_at(p);
    let first = p + stray(q, 11u) * unit;
    let a = ink_along(first);
    let leaves = leaf_lines(first, a.b);
    let grass = grass_strokes(first);
    if (around.g + leaves + grass <= 0.0) {
        return 0.0;
    }
    let calm = 1.0 - smoothstep(0.32, 0.65, around.g);
    let second = p + stray(q + vec2<f32>(311.0, 97.0), 23u) * unit;
    let heavy = firm(ink_near(first, 0.8 * unit * weight).r);
    let b = ink_along(second);
    let press = mix(0.74, 1.0, noise(q / 37.0, 31u));
    let twice = smoothstep(0.35, 0.7, noise(q / 120.0, 41u));
    var line = max(heavy * mix(0.55, 1.0, calm), firm(a.g) * 0.66 * mix(0.2, 1.0, calm));
    line = max(line, max(firm(b.r) * 0.6, firm(b.g) * 0.3 * calm) * twice);
    if (calm > 0.3 && around.g > 0.004) {
        line = max(line, past_the_corner(first) * 0.68 * calm);
    }
    return clamp(max(line, max(leaves, grass) * 0.85) * press * far_off(first), 0.0, 1.0);
}

@fragment
fn fs_line(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    return vec4<f32>(decode(mix(u.paper.rgb, u.dark.rgb, hand_lines(pos.xy, 1.0))), 1.0);
}

// ---- Vector ----

// Which way the surface at pixel `p` faces, its facets rounded off when it is a round thing made of flat
// pieces.
fn rounded(p: vec2<i32>, s: Spot) -> vec3<f32> {
    let g = i32(u.grid.x);
    var n = s.n;
    for (var k = 0; k < 16; k = k + 1) {
        let turn = f32(k) * 0.7853982 + select(0.0, 0.39, k > 7);
        let d = select(4.0, 8.0, k > 7) * u.grid.z;
        let t = spot((p + vec2<i32>(round(d * vec2<f32>(cos(turn), sin(turn))))) * g);
        if (t.look == s.look && t.iz > 0.0 && dot(t.n, s.n) > 0.94) {
            n = n + t.n;
        }
    }
    return normalize(n);
}

// The flat sky or ground behind the model at `p`.
fn flat_behind(p: vec2<f32>) -> vec3<f32> {
    let v = frame_to_dir(vec2<f32>(p.x / u.b.z * 2.0 - 1.0, 1.0 - p.y / u.b.w * 2.0));
    return select(u.sky.rgb, u.ground.rgb, v.y <= u.sky.w * v.z);
}

fn vivid(paint: vec3<f32>) -> vec3<f32> {
    let c = pow(encode(paint), vec3<f32>(0.84));
    return clamp(mix(vec3<f32>(luma(c)), c, 1.12), vec3<f32>(0.0), vec3<f32>(1.0));
}

// The light of the night on what is out of doors.
const NIGHT: vec3<f32> = vec3<f32>(0.42, 0.46, 0.62);
// That of the lamps in the rooms.
const LAMPS: vec3<f32> = vec3<f32>(0.94, 0.91, 0.86);

fn flat_tone(f: vec2<i32>, n: vec3<f32>, behind: vec3<f32>, lawn: Lawn) -> vec3<f32> {
    let s = spot_up(f);
    if (s.iz <= 0.0) {
        return behind;
    }
    var own = paint_at(f);
    let on_lawn = select(0.0, lawn.over, one_ground(s, lawn.here));
    if (s.lawn && lawn.beside.a >= 0.0) {
        // A blade over the ground beside the lawn.
        own = lawn.beside.rgb;
    }
    let tone = surface_tone(s, vivid(own), n);
    if (on_lawn <= 0.0) {
        return tone;
    }
    // Two tones, as leaves have, or those of the painted grass around.
    let sunlit = mix(vec3<f32>(1.0), tone_toward(u.sun.z), lawn.earth);
    let light = mix(sunlit, mix(vec3<f32>(0.76, 0.82, 0.86), SHADE, lawn.earth), lawn.shadow);
    let grass = vivid(lawn.colour) * light * select(select(NIGHT, LAMPS, lawn.inside), vec3<f32>(1.0), u.sun.w > 0.5);
    return mix(tone, clamp(grass, vec3<f32>(0.0), vec3<f32>(1.0)), on_lawn);
}

const SHADE: vec3<f32> = vec3<f32>(0.68, 0.70, 0.78);

// The tone of a surface that faces the light by `facing`.
fn tone_toward(facing: f32) -> vec3<f32> {
    if (facing < 0.12) {
        return SHADE;
    }
    return select(vec3<f32>(1.0), vec3<f32>(0.86, 0.87, 0.90), facing < 0.55);
}

// The tone of a surface whose colour is `own`.
fn surface_tone(s: Spot, own: vec3<f32>, n: vec3<f32>) -> vec3<f32> {
    if (s.shines) {
        return own;
    }
    let night = select(select(NIGHT, LAMPS, s.inside), vec3<f32>(1.0), u.sun.w > 0.5);
    let facing = dot(select(s.n, n, dot(s.n, n) > 0.94), u.sun.xyz);
    var tone = tone_toward(facing);
    if (s.leaf) {
        // A crown of leaves in two tones that are near each other.
        tone = select(vec3<f32>(1.0), vec3<f32>(0.84, 0.88, 0.90), facing < 0.2 || s.shadow);
    }
    if (s.inside) {
        // In a room everything is out of the sun but the patches it falls on.
        tone = mix(tone, vec3<f32>(1.0), 0.35);
        if (u.sun.w > 0.5 && !s.shadow && facing > 0.05) {
            tone = vec3<f32>(1.08, 1.06, 1.0);
        }
    } else if (s.shadow && !s.leaf) {
        tone = SHADE;
    }
    return clamp(own * tone * night, vec3<f32>(0.0), vec3<f32>(1.0));
}

@fragment
fn fs_vector(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let g = i32(u.grid.x);
    let p = vec2<i32>(floor(pos.xy)) * g;
    let n = rounded(p / g, spot(p));
    let behind = flat_behind(pos.xy);
    let lawn = lawn_at(pos.xy);
    var c = vec3<f32>(0.0);
    for (var y = 0; y < g; y = y + 1) {
        for (var x = 0; x < g; x = x + 1) {
            c = c + flat_tone(p + vec2<i32>(x, y), n, behind, lawn);
        }
    }
    c = c / f32(g * g);
    let around = busy_at(pos.xy);
    let calm = 1.0 - smoothstep(0.30, 0.62, around.g);
    let i = max(ink_near(pos.xy, max(0.4 * u.grid.z - 0.3, 0.01)), ink_along(pos.xy));
    let leaves = i.b * 0.45 * (1.0 - smoothstep(0.12, 0.3, around.b));
    let line = max(max(i.r * mix(0.35, 0.9, calm), i.g * 0.6 * mix(0.1, 1.0, calm)), leaves) * far_off(pos.xy);
    return vec4<f32>(decode(mix(c, u.dark.rgb, line)), 1.0);
}

// ---- Duotone ----

// The tone of the shaded picture in a fine pixel of it.
fn tone_at(f: vec2<i32>) -> f32 {
    return encode(vec3<f32>(luma(shaded_at(f)))).x;
}

// A lawn or a paved yard is printed even: `t` blended with what lies around it on the ground.
fn even_ground(p: vec2<f32>, t: f32) -> f32 {
    let to_place = i32(u.grid.x);
    let here = spot(vec2<i32>(floor(p)) * to_place);
    if (here.iz <= 0.0 || here.inside || here.leaf || here.lawn || here.n.z < 0.95) {
        return t;
    }
    var sum = t;
    var count = 1.0;
    for (var k = 0; k < 16; k = k + 1) {
        let turn = f32(k) * 2.3999632;
        let q = vec2<i32>(floor(p + sqrt(f32(k) + 1.0) * 2.4 * u.grid.z * vec2<f32>(cos(turn), sin(turn))));
        let s = spot(q * to_place);
        if (s.look == here.look && s.n.z > 0.95 && s.shadow == here.shadow) {
            sum = sum + tone_at(q * i32(u.grid.y));
            count = count + 1.0;
        }
    }
    return mix(t, sum / count, 0.8);
}

@fragment
fn fs_duotone(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let g = i32(u.grid.y);
    let p = vec2<i32>(floor(pos.xy)) * g;
    let lawn = lawn_at(pos.xy);
    var t = 0.0;
    for (var y = 0; y < g; y = y + 1) {
        for (var x = 0; x < g; x = x + 1) {
            let f = p + vec2<i32>(x, y);
            var l = tone_at(f);
            if (u.view.w < 0.5 && place(f * i32(u.grid.x) / g).x == 0u) {
                l = 1.0;
            }
            if (lawn.over > 0.0 || lawn.beside.a >= 0.0) {
                let s = spot_up(f * i32(u.grid.x) / g);
                if (one_ground(s, lawn.here)) {
                    // Blades lean over the ground beside it and shade it: that is even too.
                    l = mix(select(l, lawn.beside.a, lawn.beside.a >= 0.0), lawn.light, lawn.over);
                }
            }
            t = t + l;
        }
    }
    t = t / f32(g * g);
    if (lawn.over < 0.5) {
        t = even_ground(pos.xy, t);
    }
    // The tones the picture has are spread from one ink to the other, more steeply in the middle.
    let light = textureLoad(meter, vec2<i32>(0), 0).xy;
    let spread = max(light.y * 0.5, 0.12);
    let low = clamp(light.x - 1.5 * spread, 0.0, 0.3);
    let high = clamp(light.x + 1.35 * spread, 0.55, 1.0);
    t = clamp((t - low) / (high - low), 0.0, 1.0);
    t = mix(t, t * t * (3.0 - 2.0 * t), 0.6);
    let i = ink_along(pos.xy);
    let calm = 1.0 - smoothstep(0.25, 0.5, busy_at(pos.xy).g);
    let line = max(i.r * 0.55, i.g * 0.32) * calm;
    // Dark lines on light parts and light ones on dark.
    t = select(t + line * 0.22, t * (1.0 - line), t > 0.18);
    return vec4<f32>(decode(mix(u.dark.rgb, u.paper.rgb, clamp(t, 0.0, 1.0))), 1.0);
}

// ---- Watercolor ----

// The colour a wash is mixed to: the material's, whose fine marks a brush leaves out, with more pigment
// and a cooler one where it is out of the light. Alpha: 0 sky, 0.35 a surface, 0.7 level ground
// outside, 1 leaves.
@fragment
fn fs_wash(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let g = i32(u.grid.x);
    let p = vec2<i32>(floor(pos.xy));
    var c = shaded_at(p * i32(u.grid.y));
    let lawn = lawn_at(pos.xy);
    var on_lawn = 0.0;
    var own = vec3<f32>(0.0);
    var kind = 0.0;
    var solid = 0.0;
    for (var y = 0; y < g; y = y + 1) {
        for (var x = 0; x < g; x = x + 1) {
            let f = p * g + vec2<i32>(x, y);
            let s = spot_up(f);
            if (s.iz > 0.0) {
                let over = select(0.0, lawn.over, one_ground(s, lawn.here));
                let beside = s.lawn && lawn.beside.a >= 0.0;
                own = own + mix(select(paint_at(f), lawn.beside.rgb, beside), lawn.colour, over);
                on_lawn = on_lawn + max(over, select(0.0, 1.0, beside));
                solid = solid + 1.0;
                kind = kind + select(select(0.35, 0.7, s.n.z > 0.95 && !s.inside), 1.0, s.leaf);
            }
        }
    }
    if (solid <= 0.0) {
        return vec4<f32>(select(vec3<f32>(1.0), pow(c, vec3<f32>(0.62)), u.view.w > 0.5), 0.0);
    }
    own = own / solid;
    if (on_lawn > 0.0) {
        // The light on the lawn as a whole, or on the ground beside it, not on one blade.
        let even = decode(vec3<f32>(select(lawn.light, mix(lawn.beside.a, lawn.light, lawn.over), lawn.beside.a >= 0.0)));
        c = mix(c, even, on_lawn / solid);
    }
    let light = sqrt(clamp(luma(c) / max(luma(own), 0.02), 0.0, 1.0));
    let tint = mix(vec3<f32>(0.36, 0.40, 0.52), vec3<f32>(1.0), smoothstep(0.05, 0.95, light));
    return vec4<f32>(pow(own, vec3<f32>(0.76)) * tint, kind / f32(g * g));
}

fn wash_at(p: vec2<f32>) -> vec4<f32> {
    return textureSampleLevel(wash, soft, p / u.b.zw, 0.0);
}

// Brush strokes: every pixel takes the calmest of eight wedges around it, which clears the small marks
// away and keeps the borders of the areas.
@fragment
fn fs_spread(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let own = wash_at(pos.xy);
    let r = u.grid.z * mix(4.5, 7.5, smoothstep(0.75, 1.0, own.a));
    var sum = vec4<f32>(0.0);
    var weight = 0.0;
    for (var k = 0; k < 8; k = k + 1) {
        var m = own.rgb;
        var s = own.rgb * own.rgb;
        for (var i = 0; i < 9; i = i + 1) {
            let turn = (f32(k) + (f32(i % 3) - 1.0) * 0.33) * 0.7853982;
            let d = r * (f32(i / 3) + 1.0) / 3.0;
            let c = wash_at(pos.xy + d * vec2<f32>(cos(turn), sin(turn))).rgb;
            m = m + c;
            s = s + c * c;
        }
        m = m / 10.0;
        let v = abs(s / 10.0 - m * m);
        let w = 1.0 / pow(1.0 + 900.0 * (v.r + v.g + v.b), 4.0);
        sum = sum + vec4<f32>(m, 1.0) * w;
    }
    weight = max(sum.a, 1.0e-6);
    return vec4<f32>(sum.rgb / weight, own.a);
}

// How much pigment gives a colour on white paper.
fn pigment(c: vec3<f32>) -> vec3<f32> {
    return -log(clamp(c, vec3<f32>(0.045), vec3<f32>(1.0)));
}

// How far inside the painted part of the paper `p` is, in units: the washes stop where the brush was
// lifted, in long flat strokes, and leave the corners.
fn painted(p: vec2<f32>) -> f32 {
    let q = p / u.grid.z;
    let d = min(p, u.b.zw - p) / u.grid.z;
    let k = 46.0;
    let edge = -k * log(exp(-d.x / k) + exp(-d.y / k));
    // Long strokes above and below, shorter ones where they end at the sides.
    let side = smoothstep(-60.0, 60.0, d.y - d.x);
    let broad = (cloud(q / 120.0, 62u) - 0.5) * 60.0;
    let long_ends = (noise(vec2<f32>(q.x / 170.0, q.y / 15.0), 61u) - 0.5) * mix(66.0, 26.0, side);
    let short_ends = (mix(noise(vec2<f32>(q.x / 45.0, q.y / 7.0), 63u), noise(q / 21.0, 64u), side) - 0.5) * 24.0;
    return edge - 32.0 + broad + long_ends + short_ends + (noise(q / 5.0, 67u) - 0.5) * 5.0;
}

@fragment
fn fs_watercolor(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let unit = u.grid.z;
    let q = pos.xy / unit;
    // The brush does not follow the lines closely.
    let loose = (vec2<f32>(cloud(q / 26.0, 101u), cloud(q / 26.0, 111u)) - vec2<f32>(0.5)) * 6.0 * unit;
    let at = pos.xy + loose;
    let c = wash_at(at);
    var d = pigment(c.rgb);
    // The colour around: where an area ends its pigment gathers, and beside a darker one it runs thin.
    var close = vec3<f32>(0.0);
    var around = vec3<f32>(0.0);
    for (var k = 0; k < 8; k = k + 1) {
        let turn = f32(k) * 0.7853982;
        let way = vec2<f32>(cos(turn), sin(turn)) * unit;
        close = close + pigment(wash_at(at + 2.5 * way).rgb);
        around = around + pigment(wash_at(at + 8.0 * way).rgb);
    }
    close = close / 8.0;
    around = around / 8.0;
    let rim = clamp(d - close, vec3<f32>(-0.6), vec3<f32>(0.6));
    d = d + 1.5 * max(rim, vec3<f32>(0.0)) + 0.5 * min(rim, vec3<f32>(0.0));
    // Here and there a wet wash runs into the next.
    d = mix(d, around, 0.75 * smoothstep(0.60, 0.72, cloud(q / 64.0, 121u)));
    // And here and there the brush leaves a sliver of paper along an outline.
    let sliver = firm(ink_near(at + vec2<f32>(1.5, 1.5) * unit, 0.8 * unit).r) * smoothstep(0.50, 0.62, noise(q / 33.0, 127u));
    d = d * (1.0 - 0.8 * sliver);

    let leaf = smoothstep(0.75, 1.0, c.a);
    let level = 1.0 - smoothstep(0.0, 0.14, abs(c.a - 0.7));
    let sky = 1.0 - smoothstep(0.0, 0.12, c.a);
    // Leaves in greens that change from dab to dab, a lawn in long flat strokes.
    let dab = cloud(q / 15.0, 131u) - 0.5;
    d = d * mix(vec3<f32>(1.0), mix(vec3<f32>(0.70, 0.66, 1.0), vec3<f32>(1.12, 0.98, 1.02), smoothstep(-0.14, 0.14, dab)), 0.8 * leaf);
    let bow = q + vec2<f32>(0.0, 14.0 * noise(q / 210.0, 135u));
    let stroke = noise(vec2<f32>(bow.x / 150.0, bow.y / 17.0), 137u) * 0.65 + noise(vec2<f32>(bow.x / 40.0, bow.y / 7.0), 139u) * 0.35 - 0.5;
    d = d * (1.0 + 0.62 * stroke * level);
    // Pools and blooms of pigment, then the grain of the paper.
    let pool = cloud(q / 150.0, 141u) - 0.5;
    let bloom = cloud(q / 30.0, 147u) - 0.5;
    d = d * (0.84 + mix(0.55, 0.95, sky) * pool + 0.26 * bloom);
    // Water keeps the darkest colours from closing up.
    d = max(d, vec3<f32>(0.0));
    let deep = max(d.r, max(d.g, d.b));
    d = d * (3.0 * (1.0 - exp(-deep / 3.0)) / max(deep, 1.0e-4));
    let grain = noise(q / 1.7, 151u) * 0.6 + noise(q / 3.4, 157u) * 0.4;
    d = d * (1.0 + 0.30 * (grain - 0.5));
    let inside = painted(pos.xy);
    // The last of a wash dries into a darker line.
    d = d * smoothstep(-1.5, 1.5, inside) * mix(0.70, 1.0, smoothstep(0.0, 130.0, inside)) * (1.0 + 0.35 * exp(-max(inside, 0.0) / 2.5));
    let paper = decode(u.paper.rgb) * (1.0 - 0.03 * (grain - 0.35));
    let line = hand_lines(pos.xy, 0.5) * 0.78;
    return vec4<f32>(mix(paper * exp(-d), decode(u.dark.rgb), line), 1.0);
}
