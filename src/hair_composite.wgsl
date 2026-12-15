// Composite of the strand rasterizer: shades the three nearest strand
// segments of each pixel and blends them over the scene by the summed
// coverage. Appended to the scene shader with hair_strand.wgsl.
@group(1) @binding(0) var<uniform> hair_params: HairParams;
@group(1) @binding(1) var<storage, read> hair_vertices: array<f32>;
@group(1) @binding(2) var<storage, read> hair_quads: array<u32>;
@group(1) @binding(3) var<storage, read> hair_layers: array<u32>;
@group(1) @binding(4) var<storage, read> hair_coverage_sum: array<u32>;

@vertex fn vs_hair_composite(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    let uv = vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u));
    return vec4<f32>(uv * 2.0 - 1.0, 0.0, 1.0);
}

// One strand point lit by the scene light: pigment colour, Kajiya-Kay
// diffuse, Karis' three lobes and transmittance through the hair mass.
fn strand_colour(index: u32, strand: f32, seed: u32, t: f32, world: vec3<f32>, tangent: vec3<f32>) -> vec3<f32> {
    let material = materials.items[index];
    let k0 = material.segments[0].start;
    let k1 = material.segments[0].end;
    let k2 = material.segments[1].start;
    let mel = clamp(k0.x * (1.0 + k0.w * 1.2 * (fract(strand * 13.7) - 0.5)), 0.0, 1.0);
    let pheo = clamp(k0.y * (1.0 + k0.w * (fract(strand * 29.3) - 0.5)), 0.0, 1.0);
    var hair = vec3<f32>(0.86, 0.8, 0.66) * exp(-(mel * mel * vec3<f32>(5.0, 5.6, 6.4) + mel * vec3<f32>(0.6, 0.9, 1.3) + pheo * vec3<f32>(0.1, 0.55, 1.4)));
    if strand_hash(seed ^ 0x3c6ef372u) < k0.z { hair = vec3<f32>(0.75, 0.74, 0.71); }
    hair = hair * (1.0 - 0.12 * k2.x) * mix(vec3<f32>(1.0), vec3<f32>(1.25, 1.2, 1.1), k2.y * t * t);
    hair = mix(hair, vec3<f32>(0.2, 0.18, 0.15) * (0.6 + 0.6 * fract(strand * 3.3)), k2.z * 0.6);
    hair = hair * mix(1.0, 0.45, k2.w) * mix(vec3<f32>(1.0), hair / max(max(hair.r, hair.g), 0.001), 0.3 * k2.w);
    let lock = mix(0.78, 1.2, fract(strand * 7.73 + 0.31)) * mix(0.85, 1.15, strand_hash(seed ^ 0x7f4a7c15u));
    let base = hair * k1.xyz * mix(0.55, 1.0, smoothstep(0.0, 0.35, t)) * (1.0 + 0.15 * t) * lock;
    let light = -normalize(globals.light.xyz);
    let view = normalize(globals.view_position.xyz - world);
    // The normal a strand shows the viewer: across it, toward the eye.
    let facing = normalize(view - tangent * dot(view, tangent) + vec3<f32>(0.0, 1e-5, 0.0));
    let tl = clamp(dot(light, tangent), -1.0, 1.0);
    let tv = clamp(dot(view, tangent), -1.0, 1.0);
    let visible = hair_transmittance(world);
    let diffuse = mix(0.3, 1.0, sqrt(max(1.0 - tl * tl, 0.0))) * clamp(dot(facing, light) * 0.5 + 0.6, 0.0, 1.0);
    var colour = base * (globals.light.w * world_ambient_visibility(world, facing) + (1.0 - globals.light.w) * diffuse * visible);
    let rough = clamp(k1.w * (1.0 - 0.4 * k2.x - 0.5 * k2.w) + 0.35 * k2.y + 0.2 * k2.z, 0.08, 1.0);
    let shine = (1.0 + 1.2 * k2.x + 2.0 * k2.w) * (1.0 - 0.6 * k2.y) * (1.0 - 0.7 * k2.z);
    let lp = light - tangent * tl;
    let vp = view - tangent * tv;
    let cos_phi = clamp(dot(lp, vp) * inverseSqrt(max(dot(lp, lp) * dot(vp, vp), 1e-6)), -1.0, 1.0);
    let cos_d = sqrt(max(1.0 - 0.25 * (asin(tl) - asin(tv)) * (asin(tl) - asin(tv)), 0.05));
    let shift = 0.035;
    let r2 = rough * rough;
    let sum_l = tl + tv;
    let b_r = max(r2, 0.02);
    let b_tt = max(0.5 * r2, 0.01);
    let b_trt = max(2.0 * r2, 0.04);
    let m_r = exp(-0.5 * (sum_l + 2.0 * shift) * (sum_l + 2.0 * shift) / (b_r * b_r)) / (2.5066 * b_r);
    let m_tt = exp(-0.5 * (sum_l - shift) * (sum_l - shift) / (b_tt * b_tt)) / (2.5066 * b_tt);
    let m_trt = exp(-0.5 * (sum_l - 4.0 * shift) * (sum_l - 4.0 * shift) / (b_trt * b_trt)) / (2.5066 * b_trt);
    let fres = 0.0465 + (1.0 - 0.0465) * pow(1.0 - sqrt(clamp(0.5 + 0.5 * dot(light, view), 0.0, 1.0)), 5.0);
    let through = pow(max(base, vec3<f32>(0.001)), vec3<f32>(0.5 / cos_d));
    let n_r = 0.25 * sqrt(clamp(0.5 + 0.5 * cos_phi, 0.0, 1.0)) * fres;
    let n_tt = exp(-3.65 * cos_phi - 3.98) * (1.0 - fres) * (1.0 - fres);
    let n_trt = exp(17.0 * cos_phi - 16.78) * fres * (1.0 - fres) * (1.0 - fres);
    colour += (1.0 - globals.light.w) * visible * (vec3<f32>(m_r * n_r) * 3.0 + m_tt * n_tt * through * 4.0 + m_trt * n_trt * through * through * 5.0) * shine;
    if any(globals.direct_light.xyz != vec3<f32>(1.0)) {
        let ambient = base * globals.light.w;
        colour = ambient + (colour - ambient) * globals.direct_light.xyz;
    }
    if globals.environment.x > 0.0 {
        let response = environment_response(base, facing, world, material);
        colour += globals.environment.x * response.diffuse * mix(0.5, 1.0, visible);
    }
    return colour;
}

@fragment fn fs_hair_composite(@builtin(position) frag: vec4<f32>) -> @location(0) vec4<f32> {
    let width = u32(hair_params.viewport.x);
    let plane = width * u32(hair_params.viewport.y);
    let pixel = vec2<u32>(frag.xy);
    let index = pixel.y * width + pixel.x;
    let sum = f32(hair_coverage_sum[index]) / 1024.0;
    if sum <= 0.0 {
        discard;
    }
    // Strands overlap at random: n strands of coverage c leave (1-c)^n.
    let total = clamp(1.0 - exp(-1.6 * sum), 0.0, 1.0);
    var colour = vec3<f32>(0.0);
    var weights = 0.0;
    for (var layer = 0u; layer < 3u; layer++) {
        let id = hair_layers[layer * plane + index];
        if id == 0u {
            continue;
        }
        let quad = (id - 1u) / MAX_STRANDS;
        let s = strand_segment(quad, (id - 1u) % MAX_STRANDS, strand_count(quad));
        let c0 = hair_params.view_projection * vec4<f32>(s.p0, 1.0);
        let c1 = hair_params.view_projection * vec4<f32>(s.p1, 1.0);
        let a = strand_screen(c0);
        let b = strand_screen(c1);
        let d = b - a;
        let f = clamp(dot(frag.xy - a, d) / max(dot(d, d), 1e-6), 0.0, 1.0);
        // Perspective-correct point along the segment.
        let g = f * c0.w / mix(c1.w, c0.w, f);
        let world = mix(s.p0, s.p1, g);
        // Cuticle tilt and twist differ from strand to strand: jitter the
        // axis so neighbouring strands do not flash together.
        let jitter = vec3<f32>(strand_hash(s.seed ^ 0x9e3779b9u), strand_hash(s.seed ^ 0x7feb352du), strand_hash(s.seed ^ 0x846ca68bu)) - 0.5;
        let axis = normalize(s.p1 - s.p0 + vec3<f32>(0.0, 1e-7, 0.0));
        let tangent = normalize(axis + jitter * 0.35);
        let weight = select(select(1.0, 2.0, layer == 1u), 4.0, layer == 0u);
        colour += strand_colour(s.material, s.strand, s.seed, mix(s.t0, s.t1, g), world, tangent) * weight;
        weights += weight;
    }
    if weights <= 0.0 {
        discard;
    }
    return vec4<f32>(colour / weights * total, total);
}
