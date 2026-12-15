// Strand rasterizer after Indiana Jones and the Great Circle (Kulikov 2025):
// one lane per guide quad draws its render strands as antialiased lines,
// tests them against the scene depth, adds their coverage to the pixel and
// keeps the three nearest. WGSL has no 64-bit atomics, so this runs twice:
// the first pass keeps the three nearest depths with a chain of 32-bit
// atomics, the second stores the strand id of each kept depth.
@group(0) @binding(0) var<uniform> hair_params: HairParams;
@group(0) @binding(1) var<storage, read> hair_vertices: array<f32>;
@group(0) @binding(2) var<storage, read> hair_quads: array<u32>;
@group(0) @binding(3) var scene_depth: texture_depth_2d;
@group(0) @binding(4) var<storage, read_write> hair_layers: array<atomic<u32>>;
@group(0) @binding(5) var<storage, read_write> hair_coverage: array<atomic<u32>>;
@group(0) @binding(6) var<storage, read_write> hair_ids: array<atomic<u32>>;
struct HairDispatch {
    x: u32,
    y: u32,
    z: u32,
    count: atomic<u32>,
}
@group(0) @binding(7) var<storage, read_write> hair_dispatch: HairDispatch;
@group(0) @binding(8) var<storage, read_write> hair_visible: array<u32>;

override resolve: bool = false;
const MAX_STEPS: u32 = 4096u;

fn strand_pixel(x: i32, y: i32, coverage: f32, depth: f32, id: u32) {
    let w = i32(hair_params.viewport.x);
    let h = i32(hair_params.viewport.y);
    if x < 0 || y < 0 || x >= w || y >= h || coverage < 0.002 {
        return;
    }
    if depth > textureLoad(scene_depth, vec2<i32>(x, y), 0) {
        return;
    }
    let index = u32(y * w + x);
    let plane = u32(w * h);
    // Nearer is larger: positive floats order as their bits.
    let key = ~bitcast<u32>(max(depth, 0.0));
    if resolve {
        for (var layer = 0u; layer < 3u; layer++) {
            if atomicLoad(&hair_layers[layer * plane + index]) == key {
                atomicStore(&hair_ids[layer * plane + index], id + 1u);
                return;
            }
        }
        return;
    }
    atomicAdd(&hair_coverage[index], u32(coverage * 1024.0 + 0.5));
    var carried = key;
    for (var layer = 0u; layer < 3u; layer++) {
        let previous = atomicMax(&hair_layers[layer * plane + index], carried);
        carried = min(carried, previous);
        if carried == 0u {
            break;
        }
    }
}

fn strand_line(s: StrandSegment, id: u32) {
    let c0 = hair_params.view_projection * vec4<f32>(s.p0, 1.0);
    let c1 = hair_params.view_projection * vec4<f32>(s.p1, 1.0);
    if c0.w < 0.02 || c1.w < 0.02 {
        return;
    }
    let a = strand_screen(c0);
    let b = strand_screen(c1);
    let size = hair_params.viewport.xy;
    if max(a.x, b.x) < -2.0 || max(a.y, b.y) < -2.0 || min(a.x, b.x) > size.x + 2.0 || min(a.y, b.y) > size.y + 2.0 {
        return;
    }
    let d = b - a;
    let major_x = abs(d.x) >= abs(d.y);
    let span = max(abs(d.x), abs(d.y));
    let steps = clamp(u32(ceil(span)), 1u, MAX_STEPS);
    // A line w pixels wide crosses one column (or row) over w·√(1+s²).
    let slant = length(d) / max(span, 1e-4);
    let step_length = min(span / f32(steps), 1.0);
    for (var i = 0u; i < steps; i++) {
        let f = (f32(i) + 0.5) / f32(steps);
        let p = mix(a, b, f);
        let view_depth = mix(c0.w, c1.w, f);
        let depth = mix(c0.z / c0.w, c1.z / c1.w, f);
        let width = mix(s.d0, s.d1, f) / (hair_params.camera.w * view_depth);
        let coverage = min(width * slant, 1.0) * step_length;
        if major_x {
            let m = p.y - 0.5;
            let m0 = floor(m);
            let k = m - m0;
            let x = i32(floor(p.x));
            strand_pixel(x, i32(m0), coverage * (1.0 - k), depth, id);
            strand_pixel(x, i32(m0) + 1, coverage * k, depth, id);
        } else {
            let m = p.x - 0.5;
            let m0 = floor(m);
            let k = m - m0;
            let y = i32(floor(p.y));
            strand_pixel(i32(m0), y, coverage * (1.0 - k), depth, id);
            strand_pixel(i32(m0) + 1, y, coverage * k, depth, id);
        }
    }
}

// Keeps the guide quads that can reach the screen (and survive the
// distance thinning), so both raster passes read only those.
@compute @workgroup_size(64)
fn cull(@builtin(global_invocation_id) gid: vec3<u32>, @builtin(num_workgroups) groups: vec3<u32>) {
    let quad = gid.x + gid.y * groups.x * 64u;
    if quad >= hair_params.counts.x {
        return;
    }
    let b = hair_quads[quad];
    let rest = strand_rest(b);
    let c0 = hair_params.view_projection * vec4<f32>(strand_position(b), 1.0);
    let c1 = hair_params.view_projection * vec4<f32>(strand_position(b + 4u), 1.0);
    if c0.w < 0.02 && c1.w < 0.02 {
        return;
    }
    // Outside the same side of the view volume at both ends: off screen.
    let margin = 1.02;
    if (c0.x > c0.w * margin && c1.x > c1.w * margin) || (c0.x < -c0.w * margin && c1.x < -c1.w * margin)
        || (c0.y > c0.w * margin && c1.y > c1.w * margin) || (c0.y < -c0.w * margin && c1.y < -c1.w * margin) {
        return;
    }
    if strand_hash(bitcast<u32>(rest.y) ^ 0x27d4eb2fu) > strand_keep(quad) {
        return;
    }
    hair_visible[atomicAdd(&hair_dispatch.count, 1u)] = quad;
}

@compute @workgroup_size(1)
fn dispatch() {
    let groups = (atomicLoad(&hair_dispatch.count) + 63u) / 64u;
    hair_dispatch.x = max(min(groups, 65535u), 1u);
    hair_dispatch.y = (groups + 65534u) / 65535u;
    hair_dispatch.z = 1u;
}

@compute @workgroup_size(64)
fn raster(@builtin(global_invocation_id) gid: vec3<u32>, @builtin(num_workgroups) groups: vec3<u32>) {
    let index = gid.x + gid.y * groups.x * 64u;
    if index >= atomicLoad(&hair_dispatch.count) {
        return;
    }
    let quad = hair_visible[index];
    let keep = strand_keep(quad);
    let per = strand_count(quad);
    for (var k = 0u; k < per; k++) {
        var s = strand_segment(quad, k, per);
        s.d0 /= keep;
        s.d1 /= keep;
        if s.valid {
            strand_line(s, quad * MAX_STRANDS + k);
        }
    }
}
