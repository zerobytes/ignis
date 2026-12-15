// Render strands grown from hair guide ribbons. Shared by the strand
// rasterizer and the composite; each module declares `hair_params`,
// `hair_vertices` (the scene vertex buffer, 16 floats a vertex) and
// `hair_quads` (the first vertex of each ribbon quad) before this file.
struct HairParams {
    view_projection: mat4x4<f32>,
    // xyz camera, w world size of one pixel at unit view depth
    camera: vec4<f32>,
    // width, height, nearest and farthest hair view depth
    viewport: vec4<f32>,
    // quads, unused
    counts: vec4<u32>,
}
struct StrandSegment {
    p0: vec3<f32>,
    p1: vec3<f32>,
    t0: f32,
    t1: f32,
    strand: f32,
    // Fibre diameter at each end, metres.
    d0: f32,
    d1: f32,
    material: u32,
    seed: u32,
    valid: bool,
}
fn strand_position(i: u32) -> vec3<f32> {
    let b = i * 16u;
    return vec3<f32>(hair_vertices[b], hair_vertices[b + 1u], hair_vertices[b + 2u]);
}
fn strand_rest(i: u32) -> vec3<f32> {
    let b = i * 16u + 9u;
    return vec3<f32>(hair_vertices[b], hair_vertices[b + 1u], hair_vertices[b + 2u]);
}
fn strand_hash(x: u32) -> f32 {
    var h = x * 747796405u + 2891336453u;
    h = ((h >> ((h >> 28u) + 4u)) ^ h) * 277803737u;
    h = (h >> 22u) ^ h;
    return f32(h & 16777215u) / 16777215.0;
}
// Offset of one strand inside its guide ribbon at a ribbon cross-section:
// across the ribbon, through its thickness, and a small frizz that grows
// toward the tip. Adjacent quads share the cross-section, so strands stay
// continuous.
fn strand_offset(left: vec3<f32>, right: vec3<f32>, along: vec3<f32>, t: f32, seed: u32) -> vec3<f32> {
    let side = right - left;
    let width = length(side);
    let normal = normalize(cross(side, along) + vec3<f32>(1e-9, 0.0, 0.0));
    let u = strand_hash(seed) - 0.5;
    let w = strand_hash(seed ^ 0x68e31da4u) - 0.5;
    let phase = strand_hash(seed ^ 0x1b56c4e9u) * 6.2831853;
    let frizz = sin(t * 47.0 + phase) * strand_hash(seed ^ 0x2a7f9d1bu) * t * width * 0.35;
    return (left + right) * 0.5 + side * u + normal * (w * width * 0.7 + frizz);
}
// Render strands a guide quad grows: enough that each stays near a pixel
// wide, from one far away to MAX_STRANDS close up.
const MAX_STRANDS: u32 = 16u;
// Width of a guide quad on screen, in pixels.
fn strand_pixels(quad: u32) -> f32 {
    let b = hair_quads[quad];
    let p = (strand_position(b) + strand_position(b + 1u)) * 0.5;
    let w = max(dot(vec4<f32>(hair_params.view_projection[0].w, hair_params.view_projection[1].w, hair_params.view_projection[2].w, hair_params.view_projection[3].w), vec4<f32>(p, 1.0)), 0.02);
    return length(strand_position(b + 1u) - strand_position(b)) / (hair_params.camera.w * w);
}
fn strand_count(quad: u32) -> u32 {
    return clamp(u32(ceil(strand_pixels(quad) * 0.75)), 1u, MAX_STRANDS);
}
// Far away a guide narrower than half a pixel is kept with a probability
// that falls with its width (the same for its whole length, by its strand),
// and the kept ones thicken to keep the coverage.
fn strand_keep(quad: u32) -> f32 {
    return clamp(strand_pixels(quad) * 2.0, 0.15, 1.0);
}
fn strand_segment(quad: u32, k: u32, per: u32) -> StrandSegment {
    var s: StrandSegment;
    let b = hair_quads[quad];
    let l0 = strand_position(b);
    let r0 = strand_position(b + 1u);
    let l1 = strand_position(b + 2u);
    let r1 = strand_position(b + 4u);
    let rest0 = strand_rest(b);
    let rest1 = strand_rest(b + 2u);
    s.strand = rest0.y;
    s.material = bitcast<u32>(hair_vertices[b * 16u + 12u]);
    let seed = (u32(rest0.y * 16777215.0) * 2654435769u) ^ (k * 2246822519u + 374761393u);
    s.seed = seed;
    let along = (l1 + r1 - l0 - r0) * 0.5;
    s.p0 = strand_offset(l0, r0, along, rest0.x, seed);
    s.p1 = strand_offset(l1, r1, along, rest1.x, seed);
    s.t0 = rest0.x;
    s.t1 = rest1.x;
    // Strand lengths vary: some end before the guide does.
    let r = strand_hash(seed ^ 0x5bd1e995u);
    let keep = 1.0 - 0.22 * r * r;
    s.valid = s.t0 < keep;
    if s.t1 > keep && s.t1 > s.t0 {
        let f = (keep - s.t0) / (s.t1 - s.t0);
        s.p1 = mix(s.p0, s.p1, f);
        s.t1 = keep;
    }
    // The strands of a ribbon together cover what its hairs would:
    // n = width / 80 µm hairs of 70 µm each, shared by `per` strands.
    let w0 = length(r0 - l0);
    let w1 = length(r1 - l1);
    s.d0 = max(0.875 * w0 / f32(per), 0.00005);
    s.d1 = max(0.875 * w1 / f32(per), 0.00004);
    return s;
}
fn strand_screen(clip: vec4<f32>) -> vec2<f32> {
    return vec2<f32>((clip.x / clip.w * 0.5 + 0.5) * hair_params.viewport.x, (0.5 - clip.y / clip.w * 0.5) * hair_params.viewport.y);
}
