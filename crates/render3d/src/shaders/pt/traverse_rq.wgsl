// p11-r3d-rt — ray-query traversal. A drop-in replacement for traverse.wgsl: the same Hit, trace()
// and visibility(), with the nearest hit found by wgpu's ray queries in the acceleration structure
// (group 1, binding 0; one BLAS of the scene's own triangles and one of each geometry with copies, an
// instance for the first and for every copy) instead of walking the BVH by hand. The kernel, BSDF and lights modules are unchanged.
// rq_kernel_source() moves the `enable` directive below to the top of the module: WGSL directives
// must come before every declaration (until 2026-11-03 it sat after common.wgsl and the module
// never compiled).
enable wgpu_ray_query;

@group(1) @binding(0) var acc: acceleration_structure;

// `copy` is the copy the triangle belongs to (copies.wgsl), 0 for the scene's own.
struct Hit { t: f32, tri: u32, u: f32, v: f32, copy: u32 };

// The compute traversal's own cross and dot: the BSDF, lights and kernel modules call them, so both
// kernels evaluate those modules with the same arithmetic.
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

// The place in `tris` of triangle `primitive` of the instance whose custom data is `copy`: the scene's own
// triangles come first, a copy's record says where its geometry's begin.
fn rq_tri(copy: u32, primitive: u32) -> u32 {
    if (copy == 0u) {
        return primitive;
    }
    return u32(nodes[copy_place(copy) + 3u].min.x) + primitive;
}

// The nearest triangle hit by o + t·d (unit d) with PT_EPS < t < t_max; t = -1 for a miss. Barycentrics
// u, v of the hit (the weights of v0 + e1 and v0 + e2, as tri_hit's). Opaque
// triangles commit by themselves, those of a material with holes only where cut_out says so; equal
// distances may resolve to either triangle.
fn trace(o: vec3<f32>, d: vec3<f32>, t_max: f32) -> Hit {
    var h: Hit;
    h.t = -1.0;
    h.tri = 0u;
    h.u = 0.0;
    h.v = 0.0;
    h.copy = 0u;
    if (scene_is_empty() || all(d == vec3<f32>(0.0)) || !(t_max > PT_EPS)) {
        return h;
    }
    var t_min = PT_EPS;
    var rq: ray_query;
    for (var k = 0u; k < 32u; k = k + 1u) {
        rayQueryInitialize(&rq, acc, RayDesc(RAY_FLAG_NONE, 0xFFu, t_min, t_max, o, d));
        while (rayQueryProceed(&rq)) {
            // Only the triangles with holes stop here (rt.rs makes the rest opaque).
            let c = rayQueryGetCandidateIntersection(&rq);
            if (c.kind == RAY_QUERY_INTERSECTION_TRIANGLE
                && !cut_out(rq_tri(c.instance_custom_data, c.primitive_index), c.instance_custom_data, c.barycentrics.x, c.barycentrics.y)) {
                rayQueryConfirmIntersection(&rq);
            }
        }
        let hit = rayQueryGetCommittedIntersection(&rq);
        if (hit.kind != RAY_QUERY_INTERSECTION_TRIANGLE) {
            return h;
        }
        if (!hit_clipped(o + d * hit.t)) {
            h.t = hit.t;
            h.tri = rq_tri(hit.instance_custom_data, hit.primitive_index);
            h.copy = hit.instance_custom_data;
            h.u = hit.barycentrics.x;
            h.v = hit.barycentrics.y;
            return h;
        }
        t_min = hit.t + PT_EPS;
    }
    return h;
}

// The faces a shadow ray passes: 32 panes, more than folded doors have.
const VISIBILITY_HITS: u32 = 64u;

// How near the light a shadow ray goes to its own model lets the ray through (glow.rs); 0 for any other ray.
var<private> pt_shell: f32;

// What reaches o + t_max·d from o: 0 behind an opaque triangle, `glass_face` of every glass face
// passed, 1 when clear, and 0 where nothing is found in VISIBILITY_HITS faces. MAT_NO_SHADOW triangles (fixture housings) are skipped.
fn visibility(o: vec3<f32>, d: vec3<f32>, t_max: f32) -> vec3<f32> {
    if (scene_is_empty()) {
        return vec3<f32>(1.0);
    }
    var transmittance = vec3<f32>(1.0);
    var total = 0.0;
    var origin = o;
    var hits = 0u;
    while (total < t_max) {
        if (hits == VISIBILITY_HITS) {
            return vec3<f32>(0.0);
        }
        let hit = trace(origin, d, t_max - total);
        if (hit.t < 0.0) {
            break;
        }
        let flags = tris[hit.tri].flags;
        let own = HAS_LAMPS && (flags & MAT_LAMP) != 0u && t_max - total - hit.t < pt_shell;
        if (own) {
            // What the shade lets through by itself is left to the paths that meet it.
            let m = materials[tri_material(hit.tri, hit.copy)];
            if ((m.flags & MAT_TRANS) != 0u) {
                transmittance = transmittance * (vec3<f32>(1.0) - m.albedo * m.transmission);
            }
        }
        if ((flags & MAT_NO_SHADOW) == 0u && !own) {
            if ((flags & MAT_GLASS) != 0u) {
                let tri = standing_tri(hit.tri, hit.copy);
                transmittance = transmittance * glass_face(materials[tri.material], abs(dot(d, tri.n)));
            } else {
                return vec3<f32>(0.0);
            }
        }
        total = total + hit.t + PT_EPS;
        origin = o + d * total;
        hits = hits + 1u;
    }
    return transmittance;
}

@compute @workgroup_size(64)
fn visibility_test_main(@builtin(global_invocation_id) id: vec3<u32>) {
    if (id.x >= frame.probe_count) {
        return;
    }
    let probe = probes[id.x];
    accum[id.x] = vec4<f32>(visibility(probe.point, probe.normal, probe._a), 0.0);
}

