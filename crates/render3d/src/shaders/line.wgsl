// Feature-edge lines: one uniform block (view_proj, colour), positions only.
struct Line {
    view_proj: mat4x4<f32>,
    color: vec4<f32>,
};

@group(0) @binding(0) var<uniform> line: Line;

// Where the draw stands (pipeline.rs `place_layout`): the rows of a map to the scene.
struct Place { @location(3) x: vec4<f32>, @location(4) y: vec4<f32>, @location(5) z: vec4<f32> };
fn standing(at: Place, v: vec3<f32>) -> vec3<f32> {
    let q = vec4<f32>(v, 1.0);
    return vec3<f32>(dot(at.x, q), dot(at.y, q), dot(at.z, q));
}

@vertex
fn vs(@location(0) position: vec3<f32>, at: Place) -> @builtin(position) vec4<f32> {
    return line.view_proj * vec4<f32>(standing(at, position), 1.0);
}

@fragment
fn fs() -> @location(0) vec4<f32> {
    return line.color;
}
