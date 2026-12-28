// Shared world wind grid (see src/render_wind.rs). Bound at group 2 by the
// systems that bend with the wind. Velocities are in the render frame, m/s.
struct WindGrid {
    // xyz: lower corner; w: horizontal spacing.
    corner: vec4<f32>,
    // x, y (layers), z cells; w: 1 when the grid holds a wind.
    cells: vec4<u32>,
    // x: vertical spacing.
    spacing: vec4<f32>,
    origin: vec4f,
    rotation: mat3x3f,
    bounds: vec4f,
};
@group(2) @binding(0) var<uniform> wind_grid: WindGrid;
@group(2) @binding(1) var<storage, read> wind_velocities: array<vec4<f32>>;

fn air_row(i:u32)->vec4f {return wind_velocities[16384u+i];}

fn wind_sample(c: vec3<u32>) -> vec3<f32> {
    let n = wind_grid.cells;
    return wind_velocities[(c.y * n.z + c.z) * n.x + c.x].xyz;
}


// Local wind emitters (src/wind/emitters.rs), evaluated per sample on top of
// the grid: the grid is too coarse for a blower or a landing craft. Rows are
// in the render frame; `center.w` is the envelope, `axis.w` the kind.
struct WindEmitter {
    center: vec4<f32>,
    axis: vec4<f32>,
    a: vec4<f32>,
    b: vec4<f32>,
    c: vec4<f32>,
    d: vec4<f32>,
};
struct WindEmitters {
    // x: emitters in use.
    count: vec4<u32>,
    items: array<WindEmitter, 16>,
};
@group(2) @binding(2) var<uniform> wind_emitters: WindEmitters;

fn wind_across(axis: vec3<f32>) -> vec3<f32> {
    var helper = vec3<f32>(0.0, 1.0, 0.0);
    if abs(axis.y) >= 0.9 {
        helper = vec3<f32>(1.0, 0.0, 0.0);
    }
    return normalize(cross(axis, helper));
}

fn wind_smooth(t: f32) -> f32 {
    if t <= 0.0 {
        return 0.0;
    }
    if t >= 1.0 {
        return 1.0;
    }
    let a = exp(-1.0 / t);
    let b = exp(-1.0 / (1.0 - t));
    return a / (a + b);
}

// Jet: a = (speed, nozzle, tan(spread), range); b = (radial falloff, axial
// falloff, ground thickness, ground reach; 0 thickness without ground);
// c.xyz = ground point; d.xyz = ground normal.
fn wind_jet_centerline(e: WindEmitter, a: f32) -> f32 {
    let r0 = e.a.y;
    let along = max(1.0 - (a / e.a.w) * (a / e.a.w), 0.0);
    return e.a.x * r0 / (r0 + a * e.a.z) * pow(along, e.b.y);
}

fn wind_jet(e: WindEmitter, x: vec3<f32>) -> vec3<f32> {
    let axis = e.axis.xyz;
    let r0 = e.a.y;
    let tan_spread = e.a.z;
    let reach_len = e.a.w;
    let ground = e.b.z > 0.0;
    let d = x - e.center.xyz;
    let a = dot(d, axis);
    var flow = vec3<f32>(0.0);
    var end = reach_len;
    if ground {
        end = max(min(dot(e.c.xyz - e.center.xyz, axis), reach_len), min(e.b.z, reach_len));
    }
    if a > 0.0 && a < end {
        let q = d - axis * a;
        let radius = r0 + a * tan_spread;
        let s = dot(q, q) / (radius * radius);
        if s < 1.0 {
            var ramp = 1.0;
            if ground {
                ramp = wind_smooth((end - a) / e.b.z);
            }
            let along = normalize(axis + q / radius * tan_spread);
            flow += along * (wind_jet_centerline(e, a) * pow(1.0 - s, e.b.x) * ramp);
        }
    }
    if ground {
        let normal = e.d.xyz;
        let impact = e.c.xyz;
        let ai = clamp(dot(impact - e.center.xyz, axis), 0.0, reach_len);
        let radius = r0 + ai * tan_spread;
        let strength = wind_jet_centerline(e, ai) * max(dot(axis, -normal), 0.0);
        let p = x - impact;
        let height = max(dot(p, normal), 0.0);
        let plane = p - normal * dot(p, normal);
        let r = length(plane);
        if r > 1e-6 && r < e.b.w {
            var profile = radius / r;
            if r < radius {
                profile = r / radius;
            }
            let layer = e.b.z * sqrt(max(r / radius, 1.0));
            let k = 1.0 - (r / e.b.w) * (r / e.b.w);
            let vertical = exp(-(height / layer) * (height / layer));
            flow += plane / r * (strength * profile * k * k * vertical);
        }
    }
    return flow;
}

// Pulse: a = (peak, front radius now, thickness, 0); kind 1 sphere, 2 ring.
fn wind_pulse(e: WindEmitter, x: vec3<f32>, ring: bool) -> vec3<f32> {
    let d = x - e.center.xyz;
    var dir = d;
    var gap = length(d) - e.a.y;
    if ring {
        let h = dot(d, e.axis.xyz);
        dir = d - e.axis.xyz * h;
        let r = length(dir);
        gap = sqrt((r - e.a.y) * (r - e.a.y) + h * h);
    }
    let l = length(dir);
    if l < 1e-6 {
        return vec3<f32>(0.0);
    }
    let s = (gap / e.a.z) * (gap / e.a.z);
    if s >= 1.0 {
        return vec3<f32>(0.0);
    }
    return dir / l * (e.a.x * (1.0 - s) * (1.0 - s));
}

// Vortex ring: a = (ring radius, core radius, C, 0).
fn wind_ring(e: WindEmitter, x: vec3<f32>) -> vec3<f32> {
    let axis = e.axis.xyz;
    let d = x - e.center.xyz;
    let z = dot(d, axis);
    let plane = d - axis * z;
    let rho = length(plane);
    let big = e.a.x;
    let core = e.a.y;
    let reach = 2.0 * big;
    let q2 = (rho - big) * (rho - big) + z * z;
    if q2 >= reach * reach {
        return vec3<f32>(0.0);
    }
    var phi = log(reach / core) + 0.5 * (1.0 - q2 / (core * core));
    var phi_q = -1.0 / (core * core);
    if q2 >= core * core {
        phi = log(reach / sqrt(q2));
        phi_q = -1.0 / q2;
    }
    let taper = 1.0 - q2 / (reach * reach);
    let t = taper * taper;
    let t_q = -4.0 / (reach * reach) * taper;
    let w = phi * t;
    let wq = phi_q * t + phi * t_q;
    let c = e.a.z;
    let radial = -c * (rho / big) * wq * z;
    let up = c / big * (2.0 * w + rho * (rho - big) * wq);
    var u = wind_across(axis);
    if rho > 1e-6 {
        u = plane / rho;
    }
    return u * radial + axis * up;
}

// Wake: a = (length, radius, drag, push); b.xyz = anchor velocity.
fn wind_wake(e: WindEmitter, x: vec3<f32>) -> vec3<f32> {
    let v = e.b.xyz;
    let speed = min(length(v), 100.0);
    if speed < 0.1 {
        return vec3<f32>(0.0);
    }
    let heading = normalize(v);
    let d = x - e.center.xyz;
    let a = -dot(d, heading);
    let span = e.a.x;
    let radius = e.a.y;
    if a < -radius || a > span {
        return vec3<f32>(0.0);
    }
    let q = d + heading * a;
    let spread = radius * (1.0 + 0.5 * max(a, 0.0) / span);
    let s = dot(q, q) / (spread * spread);
    if s >= 1.0 {
        return vec3<f32>(0.0);
    }
    let behind = (1.0 - max(a, 0.0) / span) * (1.0 - max(a, 0.0) / span);
    var bow = 1.0;
    if a < 0.0 {
        bow = 1.0 - (a / radius) * (a / radius);
    }
    var flow = heading * (speed * e.a.z * (1.0 - s) * (1.0 - s) * behind * bow);
    let r = length(q);
    if r > 1e-6 {
        flow += q / r * (speed * e.a.w * (1.0 - s) * behind * behind * bow);
    }
    return flow;
}

fn wind_local(p: vec3<f32>) -> vec3<f32> {
    var flow = vec3<f32>(0.0);
    let n = min(wind_emitters.count.x, 16u);
    for (var i = 0u; i < n; i++) {
        let e = wind_emitters.items[i];
        let kind = u32(e.axis.w);
        var v = vec3<f32>(0.0);
        if kind == 0u {
            v = wind_jet(e, p);
        } else if kind == 1u {
            v = wind_pulse(e, p, false);
        } else if kind == 2u {
            v = wind_pulse(e, p, true);
        } else if kind == 3u {
            v = wind_ring(e, p);
        } else {
            v = wind_wake(e, p);
        }
        flow += v * e.center.w;
    }
    return flow;
}

// Velocity at a render-frame position: the grid, trilinear and clamped to its
// edge, plus the emitters ramp the camera evaluated here; zero when the world
// has no wind.
fn wind_at(p: vec3<f32>) -> vec3<f32> {
    if wind_grid.cells.w == 0u {
        return vec3<f32>(0.0);
    }
    var velocity=wind_grid_at(p)+wind_local(p);
    let q=wind_grid.origin.xyz+wind_grid.rotation*p;
    if all(q.xz>=wind_grid.bounds.xy) && all(q.xz<wind_grid.bounds.zw) {
        velocity+=transpose(wind_grid.rotation)*air_column(q,0u).xyz;
    }
    return velocity;
}

fn wind_grid_at(p: vec3<f32>) -> vec3<f32> {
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
