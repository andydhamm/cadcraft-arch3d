// Path tracer: BVH traversal. Must find what GpuScene::trace_cpu finds.

// `copy` is the copy the triangle belongs to (copies.wgsl), 0 for the scene's own.
struct Hit { t: f32, tri: u32, u: f32, v: f32, copy: u32 };

fn cross(a: vec3<f32>, b: vec3<f32>) -> vec3<f32> {
    return vec3<f32>(
        a.y * b.z - a.z * b.y,
        a.z * b.x - a.x * b.z,
        a.x * b.y - a.y * b.x,
    );
}

fn dot(a: vec3<f32>, b: vec3<f32>) -> f32 {
    return a.x * b.x + a.y * b.y + a.z * b.z;
}

// One over each part of a direction. A part of nearly nothing gets a number so large that a slab is
// passed all along when the ray starts between its planes and never when it starts beside them.
fn inverse(d: vec3<f32>) -> vec3<f32> {
    return select(1.0 / d, vec3<f32>(1.0e30), abs(d) < vec3<f32>(1.0e-30));
}

// Where the ray enters the node's box, 0 when it starts inside; -1 when it misses it before t_far. `inv` is
// `inverse` of its direction. Every ray does this some hundred times: no branches, all three slabs at once. A
// ray that starts in a slab's far plane may run along it: that slab is left to the others.
fn box_entry(node: Node, origin: vec3<f32>, inv: vec3<f32>, t_far: f32) -> f32 {
    let a = (node.min - origin) * inv;
    let b = (node.max - origin) * inv;
    let lo = min(a, b);
    let out = max(a, b) * 1.0000004;
    let hi = select(out, vec3<f32>(PT_INF), out == vec3<f32>(0.0));
    let near = max(max(lo.x, lo.y), max(lo.z, 0.0));
    let far = min(min(hi.x, hi.y), min(hi.z, t_far));
    return select(-1.0, near, near <= far);
}

fn tri_hit(tri: Tri, origin: vec3<f32>, dir: vec3<f32>) -> vec4<f32> {
    let p = cross(dir, tri.e2);
    let det = dot(tri.e1, p);
    if (abs(det) <= 1.0e-12) {
        return vec4<f32>(-1.0, 0.0, 0.0, 0.0);
    }
    let inv = 1.0 / det;
    let s = origin - tri.v0;
    let u = dot(s, p) * inv;
    if (!(u >= -1.0e-6 && u <= 1.0 + 1.0e-6)) {
        return vec4<f32>(-1.0, 0.0, 0.0, 0.0);
    }
    let q = cross(s, tri.e1);
    let v = dot(dir, q) * inv;
    if (!(v >= -1.0e-6) || (u + v > 1.0 + 1.0e-6)) {
        return vec4<f32>(-1.0, 0.0, 0.0, 0.0);
    }
    let t = dot(tri.e2, q) * inv;
    return vec4<f32>(t, u, v, det);
}

fn scene_is_empty() -> bool {
    if (arrayLength(&nodes) == 0u) {
        return true;
    }
    if (arrayLength(&nodes) == 1u) {
        let n = nodes[0];
        return n.count == 0u && n.left_or_first == 0u && all(n.min == vec3<f32>(0.0)) && all(n.max == vec3<f32>(0.0));
    }
    return false;
}

// The nodes still to be walked, each with the place where the ray enters it (as bits). One for all calls of
// `trace`, none of which is within another: an array of the function's own is cleared for every ray, and in the
// whole kernel cost a large scene a fifth of its time.
var<private> pt_stack: array<vec2<u32>, STACK_SIZE>;

// A shadow ray asks what reaches it past everything in its way, in whatever order that is found: it is walked
// once, `pt_through` takes what each face passes and an opaque one ends it.
var<private> pt_shadow: bool;
var<private> pt_through: vec3<f32>;

// Where the last face of the shadow ray was: two triangles at one place, on both sides of their common edge or
// a sheet modelled twice, are one face.
var<private> pt_last: f32;

// The faces the shadow ray has passed, and how many it may: 32 panes, more than folded doors have.
var<private> pt_faces: u32;
const VISIBILITY_HITS: u32 = 64u;

// How near the light a shadow ray goes to its own model lets the ray through (glow.rs); 0 for any other ray.
var<private> pt_shell: f32;

// What triangle i of `copy` passes of a shadow ray along d that has `left` to go from there: 0 when it is
// opaque, all of it for a fixture's housing (MAT_NO_SHADOW).
fn face_passes(i: u32, copy: u32, d: vec3<f32>, left: f32) -> vec3<f32> {
    let flags = tris[i].flags;
    if (HAS_LAMPS && (flags & MAT_LAMP) != 0u && left < pt_shell) {
        // What the shade lets through by itself is left to the paths that meet it.
        let m = materials[tri_material(i, copy)];
        return select(vec3<f32>(1.0), vec3<f32>(1.0) - m.albedo * m.transmission, (m.flags & MAT_TRANS) != 0u);
    }
    if ((flags & MAT_NO_SHADOW) != 0u) {
        return vec3<f32>(1.0);
    }
    if ((flags & MAT_GLASS) == 0u) {
        return vec3<f32>(0.0);
    }
    let tri = standing_tri(i, copy);
    return glass_face(materials[tri.material], abs(dot(d, tri.n)));
}

// The nearest triangle hit by o + t·d (unit d) with PT_EPS < t < t_max; t = -1 for a miss.
// Ties by the lower triangle index. Barycentrics u, v of the hit. In a copy the ray is taken to the
// geometry's space, its direction as long as the map makes it, so a distance is the same in both.
// With `pt_shadow` the answer is `pt_through` instead.
fn trace(o: vec3<f32>, d: vec3<f32>, t_max: f32) -> Hit {
    var h: Hit;
    h.t = -1.0;
    h.tri = 0u;
    h.u = 0.0;
    h.v = 0.0;
    h.copy = 0u;
    if (scene_is_empty()) {
        return h;
    }
    if (all(d == vec3<f32>(0.0))) {
        return h;
    }
    let inv_scene = inverse(d);
    // The ray in the space of the subtree being walked, that subtree's copy and the height of the
    // stack below which the scene's own tree goes on.
    var ro = o;
    var rd = d;
    var inv = inv_scene;
    var copy = 0u;
    var floor_of_copy = 0u;
    var best_t = t_max;
    var best_tri = 0u;
    var best_u = 0.0;
    var best_v = 0.0;
    var best_copy = 0u;
    var have_best = false;
    let root = box_entry(nodes[0], ro, inv, t_max);
    if (root < 0.0) {
        return h;
    }
    pt_stack[0] = vec2<u32>(0u, bitcast<u32>(root));
    var top = 1u;
    while (top > 0u) {
        if (HAS_COPIES && copy != 0u && top == floor_of_copy) {
            copy = 0u;
            ro = o;
            rd = d;
            inv = inv_scene;
        }
        top = top - 1u;
        let index = pt_stack[top].x;
        if (bitcast<f32>(pt_stack[top].y) > best_t) {
            continue;
        }
        let node = nodes[index];
        if (HAS_COPIES && node.count == COPY) {
            copy = node.left_or_first;
            floor_of_copy = top;
            let c = copy_of(copy);
            ro = mapped(c.back_x, c.back_y, c.back_z, vec4<f32>(o, 1.0));
            rd = mapped(c.back_x, c.back_y, c.back_z, vec4<f32>(d, 0.0));
            inv = inverse(rd);
            let inside = box_entry(nodes[c.root], ro, inv, best_t);
            if (inside >= 0.0) {
                pt_stack[top] = vec2<u32>(c.root, bitcast<u32>(inside));
                top = top + 1u;
            }
            continue;
        }
        if (node.count > 0u) {
            let first = node.left_or_first;
            let end = min(node.left_or_first + node.count, arrayLength(&tris));
            for (var i = first; i < end; i = i + 1u) {
                let hit = tri_hit(tris[i], ro, rd);
                let t = hit.x;
                // best_t starts at t_max, so a hit at or past t_max is never taken (as trace_cpu).
                if (t > PT_EPS && (t < best_t || (have_best && abs(t - best_t) <= 1.0e-5 && i < best_tri)) && !hit_clipped(o + d * t) && !cut_out(i, copy, hit.y, hit.z)) {
                    if (pt_shadow) {
                        let passed = face_passes(i, copy, d, t_max - t);
                        if (abs(t - pt_last) > 1.0e-5) {
                            pt_through = pt_through * passed;
                            pt_faces = pt_faces + 1u;
                        }
                        if (all(passed == vec3<f32>(0.0)) || pt_faces == VISIBILITY_HITS) {
                            pt_through = vec3<f32>(0.0);
                            top = 0u;
                            break;
                        }
                        pt_last = t;
                        continue;
                    }
                    best_t = t;
                    best_tri = i;
                    best_u = hit.y;
                    best_v = hit.z;
                    best_copy = copy;
                    have_best = true;
                }
            }
            continue;
        }
        let left_index = index + 1u;
        let left_entry = box_entry(nodes[left_index], ro, inv, best_t);
        let right_index = node.left_or_first;
        let right_entry = box_entry(nodes[right_index], ro, inv, best_t);
        if (left_entry >= 0.0 && right_entry >= 0.0) {
            if (left_entry <= right_entry) {
                pt_stack[top] = vec2<u32>(right_index, bitcast<u32>(right_entry));
                top = top + 1u;
                pt_stack[top] = vec2<u32>(left_index, bitcast<u32>(left_entry));
                top = top + 1u;
            } else {
                pt_stack[top] = vec2<u32>(left_index, bitcast<u32>(left_entry));
                top = top + 1u;
                pt_stack[top] = vec2<u32>(right_index, bitcast<u32>(right_entry));
                top = top + 1u;
            }
        } else if (left_entry >= 0.0) {
            pt_stack[top] = vec2<u32>(left_index, bitcast<u32>(left_entry));
            top = top + 1u;
        } else if (right_entry >= 0.0) {
            pt_stack[top] = vec2<u32>(right_index, bitcast<u32>(right_entry));
            top = top + 1u;
        }
    }
    if (!have_best) {
        return h;
    }
    h.t = best_t;
    h.tri = best_tri;
    h.u = best_u;
    h.v = best_v;
    h.copy = best_copy;
    return h;
}

// What reaches o + t_max·d from o: 0 behind an opaque triangle, else what every face passed lets through
// (`face_passes`), 1 when clear, and 0 after VISIBILITY_HITS faces.
fn visibility(o: vec3<f32>, d: vec3<f32>, t_max: f32) -> vec3<f32> {
    pt_through = vec3<f32>(1.0);
    pt_last = -1.0;
    pt_faces = 0u;
    pt_shadow = true;
    _ = trace(o, d, t_max);
    pt_shadow = false;
    return pt_through;
}

@compute @workgroup_size(64)
fn visibility_test_main(@builtin(global_invocation_id) id: vec3<u32>) {
    if (id.x >= frame.probe_count) {
        return;
    }
    let probe = probes[id.x];
    accum[id.x] = vec4<f32>(visibility(probe.point, probe.normal, probe._a), 0.0);
}

