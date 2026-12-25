// Path tracer: copies of one geometry. A leaf of the tree whose `count` is COPY stands for a whole
// geometry in another place: `left_or_first` is the copy's number, from 1. The geometry's triangles and
// the subtree over them are in its own space, once for all its copies. The records of the copies are
// the last nodes of the buffer, four a copy, the first copy's last (scene_gpu.rs `copy_record`):
//   [0] min + left_or_first, max + count: rows x and y of the map from the scene to the geometry's space
//   [1] row z of it, row x of the map back to the scene
//   [2] rows y and z of the map back
//   [3] min.x the first triangle, left_or_first the root of the subtree, count what is added to the
//       materials of the triangles
const COPY: u32 = 0x80000000u;
// Set for a scene with copies (shaders.rs `with_copies`): the kernel of any other does without the steps.
override HAS_COPIES: bool = false;

struct Copy { back_x: vec4<f32>, back_y: vec4<f32>, back_z: vec4<f32>, to_x: vec4<f32>, to_y: vec4<f32>, to_z: vec4<f32>, first: u32, root: u32, material: u32 };

fn copy_place(k: u32) -> u32 {
    return arrayLength(&nodes) - 4u * k;
}

fn copy_of(k: u32) -> Copy {
    let at = copy_place(k);
    let a = nodes[at];
    let b = nodes[at + 1u];
    let c = nodes[at + 2u];
    let d = nodes[at + 3u];
    return Copy(
        vec4<f32>(a.min, bitcast<f32>(a.left_or_first)),
        vec4<f32>(a.max, bitcast<f32>(a.count)),
        vec4<f32>(b.min, bitcast<f32>(b.left_or_first)),
        vec4<f32>(b.max, bitcast<f32>(b.count)),
        vec4<f32>(c.min, bitcast<f32>(c.left_or_first)),
        vec4<f32>(c.max, bitcast<f32>(c.count)),
        u32(d.min.x),
        d.left_or_first,
        d.count,
    );
}

fn mapped(x: vec4<f32>, y: vec4<f32>, z: vec4<f32>, v: vec4<f32>) -> vec3<f32> {
    return vec3<f32>(
        x.x * v.x + x.y * v.y + x.z * v.z + x.w * v.w,
        y.x * v.x + y.y * v.y + y.z * v.z + y.w * v.w,
        z.x * v.x + z.y * v.y + z.z * v.z + z.w * v.w,
    );
}

// Material of triangle `tri` of copy `k` (0: the scene's own).
fn tri_material(tri: u32, k: u32) -> u32 {
    let own = tris[tri].material;
    if (!HAS_COPIES || k == 0u) {
        return own;
    }
    return own + nodes[copy_place(k) + 3u].count;
}

// The direction `n`, square to a surface of copy `k` in its geometry's space, in the scene.
fn copy_normal(k: u32, n: vec3<f32>) -> vec3<f32> {
    if (!HAS_COPIES || k == 0u) {
        return n;
    }
    let c = copy_of(k);
    return normalize(c.back_x.xyz * n.x + c.back_y.xyz * n.y + c.back_z.xyz * n.z);
}

// Triangle `tri` of copy `k` (0: the scene's own) as it stands in the scene.
fn standing_tri(tri: u32, k: u32) -> Tri {
    var t = tris[tri];
    if (!HAS_COPIES || k == 0u) {
        return t;
    }
    let c = copy_of(k);
    t.v0 = mapped(c.to_x, c.to_y, c.to_z, vec4<f32>(t.v0, 1.0));
    t.e1 = mapped(c.to_x, c.to_y, c.to_z, vec4<f32>(t.e1, 0.0));
    t.e2 = mapped(c.to_x, c.to_y, c.to_z, vec4<f32>(t.e2, 0.0));
    t.n = normalize(c.back_x.xyz * t.n.x + c.back_y.xyz * t.n.y + c.back_z.xyz * t.n.z);
    t.material = t.material + c.material;
    return t;
}

// In a scene with copies, the triangle being shaded as it stands in the scene, and its copy.
var<private> pt_face: Tri;
var<private> pt_copy: u32;

// Begin to shade triangle `tri` of copy `k`.
fn shade_tri(tri: u32, k: u32) {
    if (HAS_COPIES) {
        pt_face = standing_tri(tri, k);
        pt_copy = k;
    }
}

// The triangle being shaded, `tri`, as it stands in the scene.
fn shaded_tri(tri: u32) -> Tri {
    if (HAS_COPIES) {
        return pt_face;
    }
    return tris[tri];
}
