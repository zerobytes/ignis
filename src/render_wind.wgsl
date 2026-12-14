// Shared world wind grid (see src/render_wind.rs). Bound at group 2 by the
// systems that bend with the wind. Velocities are in the render frame, m/s.
struct WindGrid {
    // xyz: lower corner; w: horizontal spacing.
    corner: vec4<f32>,
    // x, y (layers), z cells; w: 1 when the grid holds a wind.
    cells: vec4<u32>,
    // x: vertical spacing.
    spacing: vec4<f32>,
};
@group(2) @binding(0) var<uniform> wind_grid: WindGrid;
@group(2) @binding(1) var<storage, read> wind_velocities: array<vec4<f32>>;

fn wind_sample(c: vec3<u32>) -> vec3<f32> {
    let n = wind_grid.cells;
    return wind_velocities[(c.y * n.z + c.z) * n.x + c.x].xyz;
}

// Trilinear velocity at a render-frame position; clamped to the grid edge,
// zero when the world has no wind.
fn wind_at(p: vec3<f32>) -> vec3<f32> {
    if wind_grid.cells.w == 0u {
        return vec3<f32>(0.0);
    }
    let n = wind_grid.cells.xyz;
    let step = vec3<f32>(wind_grid.corner.w, wind_grid.spacing.x, wind_grid.corner.w);
    let q = clamp((p - wind_grid.corner.xyz) / step, vec3<f32>(0.0), vec3<f32>(n - vec3<u32>(1u)));
    let a = min(vec3<u32>(floor(q)), n - vec3<u32>(2u));
    let t = q - vec3<f32>(a);
    let x00 = mix(wind_sample(a), wind_sample(a + vec3<u32>(1u, 0u, 0u)), t.x);
    let x10 = mix(wind_sample(a + vec3<u32>(0u, 1u, 0u)), wind_sample(a + vec3<u32>(1u, 1u, 0u)), t.x);
    let x01 = mix(wind_sample(a + vec3<u32>(0u, 0u, 1u)), wind_sample(a + vec3<u32>(1u, 0u, 1u)), t.x);
    let x11 = mix(wind_sample(a + vec3<u32>(0u, 1u, 1u)), wind_sample(a + vec3<u32>(1u, 1u, 1u)), t.x);
    return mix(mix(x00, x10, t.y), mix(x01, x11, t.y), t.z);
}
