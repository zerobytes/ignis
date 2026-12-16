//! Pose-local, simultaneous relaxation of adjacent muscle sections. Contact
//! is estimated from opposing supports, not from triangle intersections.
mod bone;
use super::sections::{N, Ring, Shape, smooth};
use super::*;
use glam::{Mat3, Vec2};
use serde_json::{Value, json};

#[derive(Clone, Copy, Default)]
struct Pressure {
    push: Vec3,
    // Store the world-space pressure tensor by columns so that the
    // zero-pressure default is zero rather than the identity matrix.
    squeeze: [Vec3; 3],
    weight: f32,
}

#[derive(Clone, Copy, Default)]
struct Offset {
    shift: Vec3,
    strain: Vec2,
}

struct Guide {
    // Support against inward migration towards an arm's long bones.
    shaft: Option<(Vec3, Vec3)>,
    freedom: [f32; N],
}

impl Guide {
    fn new(body: &Body, sample: &Sample, bundle: &Bundle, settings: &Settings) -> Self {
        let arm = body.arms.iter().find(|arm| arm.side == bundle.side);
        let at = |i: Joint| sample.xf[i].transform_point3(body.at(i));
        let shaft = arm.and_then(|a| match bundle.zone {
            "arm" => Some((at(a.upper), at(a.lower))),
            "forearm" => Some((at(a.lower), at(a.wrist))),
            _ => None,
        });
        let mobility = settings
            .edits
            .get(&bundle.id)
            .and_then(|e| e.mobility)
            .unwrap_or(1.);
        let [mut start, end] = bundle.tendons;
        if bundle.flexor {
            start = start.max(0.25);
        }
        let freedom = std::array::from_fn(|i| {
            let s = bundle.station(i);
            mobility * smooth((s - start) / 0.22) * smooth((1. - end - s) / 0.22)
        });
        Self { shaft, freedom }
    }
}

#[derive(Clone, Copy)]
struct Disc {
    centre: Vec3,
    u: Vec3,
    v: Vec3,
    normal: Vec3,
    radius: f32,
}
impl Disc {
    fn new(r: Ring) -> Self {
        Self {
            centre: r.centre,
            u: r.u,
            v: r.v,
            normal: r.u.cross(r.v).normalize(),
            radius: (r.u.length_squared() + r.v.length_squared()).sqrt(),
        }
    }
    fn reach(self, n: Vec3) -> f32 {
        Vec2::new(self.u.dot(n), self.v.dot(n)).length()
    }
}

impl Pressure {
    fn add(&mut self, disc: Disc, n: Vec3, depth: f32, weight: f32) {
        let across = n.reject_from_normalized(disc.normal);
        self.push += across * (depth * weight);
        let load = across * (depth * weight);
        self.squeeze[0] += load * across.x;
        self.squeeze[1] += load * across.y;
        self.squeeze[2] += load * across.z;
        self.weight += weight;
    }
}

// All pairs see one immutable pose per pass, including pairs separated by
// an output rig boundary. Smooth transverse weights let neighbours enter
// and leave contact without choosing a single nearest station.
fn pressure(
    shapes: &[Shape],
    loads: &mut [[Pressure; N]],
    mut pair: impl FnMut(usize, usize, f32),
) {
    let discs: Vec<_> = shapes
        .iter()
        .map(|s| {
            let rings = s.rings.map(Disc::new);
            let mut lo = Vec3::splat(f32::INFINITY);
            let mut hi = -lo;
            for r in &rings {
                lo = lo.min(r.centre - Vec3::splat(r.radius));
                hi = hi.max(r.centre + Vec3::splat(r.radius));
            }
            (rings, lo, hi)
        })
        .collect();
    for (i, (a, lo, hi)) in discs.iter().enumerate() {
        for (j, (b, min, max)) in discs.iter().enumerate().skip(i + 1) {
            if lo.cmpgt(*max).any() || hi.cmplt(*min).any() {
                continue;
            }
            let mut sum = 0.;
            for (ia, &ra) in a.iter().enumerate() {
                for (ib, &rb) in b.iter().enumerate() {
                    let delta = ra.centre - rb.centre;
                    let d2 = delta.length_squared();
                    if d2 >= (ra.radius + rb.radius).powi(2) || d2 < 1e-14 {
                        continue;
                    }
                    let distance = d2.sqrt();
                    let n = delta / distance;
                    let depth = ra.reach(n) + rb.reach(n) - distance;
                    if depth <= 0. {
                        continue;
                    }
                    let transverse = |r: Disc| (1. - r.normal.dot(n).powi(2)).max(0.);
                    let weight =
                        (transverse(ra) * transverse(rb)).powi(2) * smooth(distance / 0.003);
                    sum += weight * depth * depth;
                    // Taper the neighbour count at the contact threshold.
                    let influence = weight * smooth(depth / 0.003);
                    loads[i][ia].add(ra, n, depth, influence);
                    loads[j][ib].add(rb, -n, depth, influence);
                }
            }
            if sum > 0. {
                pair(i, j, sum);
            }
        }
    }
}

fn relax(
    shape: &mut Shape,
    base: &Shape,
    guide: &Guide,
    offsets: &mut [Offset; N],
    loads: &[Pressure; N],
    strength: f32,
    bone_limits: Option<(&[f32; N], &[f32; N])>,
) -> Result<()> {
    // Spread the corrections along each bundle before tapering them to
    // zero at both tendon runs. Use original frames to avoid twist drift.
    let mut next = [Offset::default(); N];
    for i in 0..N {
        let r = base.rings[i];
        let axis = r.u.normalize();
        let normal = r.u.cross(r.v).normalize();
        let other = normal.cross(axis);
        let radius = r.u.cross(r.v).length().sqrt();
        let mut move_by = Vec3::ZERO;
        let mut squeeze = Mat3::ZERO;
        let mut denom = 0.;
        for k in i.saturating_sub(3)..=(i + 3).min(N - 1) {
            let w = [20., 15., 6., 1.][i.abs_diff(k)];
            let p = loads[k];
            squeeze += Mat3::from_cols(p.squeeze[0], p.squeeze[1], p.squeeze[2]) * w;
            move_by += p.push * w;
            denom += w * p.weight.max(0.65);
        }
        let force = guide.freedom[i] * strength;
        let shift = offsets[i].shift * 0.87 + move_by * (0.36 * force / denom);
        // Project the shared pressure into the original section frame
        // and remove its isotropic part. No dependence on deformed roll.
        let xx = squeeze * axis;
        let yy = squeeze * other;
        let strain = offsets[i].strain * 0.82
            + Vec2::new(axis.dot(xx) - other.dot(yy), 2. * other.dot(xx))
                * (0.15 * force / (denom * radius));
        next[i] = Offset {
            shift: shift.clamp_length_max(force * (0.60 * radius).min(0.011)),
            strain: strain.clamp_length_max(force * 0.20),
        };
    }
    if next
        .iter()
        .all(|p| p.shift == Vec3::ZERO && p.strain == Vec2::ZERO)
    {
        *offsets = next;
        shape.clone_from(base);
        return Ok(());
    }
    // A second binomial filter regularizes the accumulated displacement,
    // including its transition to the fixed tendon. Reapply the local
    // constraints after smoothing to keep pinned and deep sections stable.
    let raw = next;
    for i in 1..N - 1 {
        let force = guide.freedom[i] * strength;
        if force == 0. {
            continue;
        }
        let r = base.rings[i];
        let normal = r.u.cross(r.v).normalize();
        let radius = r.u.cross(r.v).length().sqrt();
        let mut shift = Vec3::ZERO;
        let mut strain = Vec2::ZERO;
        for k in i.saturating_sub(2)..=(i + 2).min(N - 1) {
            let weight = [6., 4., 1.][i.abs_diff(k)] / 16.;
            shift += raw[k].shift * weight;
            strain += raw[k].strain * weight;
        }
        shift = shift.reject_from_normalized(normal);
        if let Some((a, b)) = guide.shaft {
            let line = b - a;
            let t = ((r.centre - a).dot(line) / line.length_squared()).clamp(0., 1.);
            let outward = (r.centre - a.lerp(b, t))
                .reject_from_normalized(normal)
                .normalize_or_zero();
            shift -= outward * shift.dot(outward).min(0.);
        }
        next[i].shift = shift.clamp_length_max(force * (0.60 * radius).min(0.011));
        next[i].strain = strain.clamp_length_max(force * 0.20);
    }
    // Limit the spatial derivative so that a tight bend cannot reverse
    // a path segment. Include the pinned endpoints in this constraint.
    let mut limit = 1f32;
    for i in 1..N {
        let ds = base.rings[i].centre.distance(base.rings[i - 1].centre);
        limit = limit.min(0.48 * ds / next[i].shift.distance(next[i - 1].shift).max(1e-9));
    }
    for (i, r) in shape.rings.iter_mut().enumerate() {
        let origin = base.rings[i];
        next[i].shift *= limit;
        let Offset { shift, strain } = next[i];
        *r = origin;
        if guide.freedom[i] == 0. {
            continue;
        }
        r.centre += shift;
        // sqrt(1+|S|^2) I - S has determinant one for traceless symmetric S.
        let strain = match bone_limits {
            Some((limits, _)) => strain.clamp_length_max(0.20 * limits[i]),
            None => strain,
        };
        next[i].strain = strain;
        let k = (1. + strain.length_squared()).sqrt();
        let x = origin.u.normalize();
        let y = x.cross(origin.v).normalize().cross(x);
        let compress = |v: Vec3| {
            let u = v.dot(x);
            let w = v.dot(y);
            x * ((k - strain.x) * u - strain.y * w) + y * ((k + strain.x) * w - strain.y * u)
        };
        r.u = compress(origin.u);
        r.v = compress(origin.v);
    }
    *offsets = next;
    // Bending changes centreline length. Return the displaced volume to
    // compliant sections using the same integral as the original pose.
    shape.measure();
    let weights = bone_limits.map_or(&guide.freedom, |(_, volume)| volume);
    let mut weight = 0.;
    for i in 1..N {
        let area = |k: usize| {
            let s = shape.rings[k];
            weights[k] * std::f32::consts::PI * s.u.cross(s.v).length()
        };
        weight += 0.5
            * (area(i - 1) + area(i))
            * shape.rings[i].centre.distance(shape.rings[i - 1].centre);
    }
    if weight > 0. {
        let adjustment = (base.volume - shape.volume) / weight;
        for (r, &w) in shape.rings.iter_mut().zip(weights) {
            let factor = 1. + adjustment * w;
            if !(0.25..=4.).contains(&factor) {
                return Err(invalid("Excessive muscle contact strain"));
            }
            r.u *= factor.sqrt();
            r.v *= factor.sqrt();
        }
        shape.measure();
    }
    Ok(())
}

pub(super) fn solve(
    body: &Body,
    sample: &Sample,
    atlas: &[Bundle],
    settings: &Settings,
    scale: f32,
    shapes: &mut [Shape],
    report: bool,
) -> Result<Value> {
    let guides: Vec<_> = atlas
        .iter()
        .map(|b| Guide::new(body, sample, b, settings))
        .collect();
    let reference = shapes.to_vec();
    let mut offsets = vec![[Offset::default(); N]; shapes.len()];
    let mut loads = vec![[Pressure::default(); N]; shapes.len()];
    let mut scores = BTreeMap::<_, [f32; 2]>::new();
    const PASSES: usize = 6;
    for pass in 0..=PASSES {
        if settings.contact == 0. {
            break;
        }
        if pass == PASSES && !report {
            break;
        }
        loads.fill([Pressure::default(); N]);
        pressure(shapes, &mut loads, |i, j, value| {
            if report && (pass == 0 || pass == PASSES) {
                scores.entry((i, j)).or_default()[usize::from(pass == PASSES)] = value;
            }
        });
        if pass == PASSES {
            break;
        }
        for i in 0..shapes.len() {
            if !atlas[i].route.is_empty() {
                continue;
            }
            relax(
                &mut shapes[i],
                &reference[i],
                &guides[i],
                &mut offsets[i],
                &loads[i],
                settings.contact,
                None,
            )?;
        }
    }
    let bones = if settings.bone_contact > 0. || settings.tendon_glide > 0. {
        Some(bone::solve(
            body, sample, atlas, settings, scale, shapes, report,
        )?)
    } else {
        None
    };
    for (bundle, shape) in atlas.iter().zip(shapes.iter_mut()) {
        bundle.fit_after_contact(shape);
    }
    if !report {
        return Ok(Value::Null);
    }
    if settings.contact > 0. {
        for v in scores.values_mut() {
            v[1] = 0.;
        }
        pressure(shapes, &mut loads, |i, j, v| {
            scores.entry((i, j)).or_default()[1] = v
        });
    }
    let mut totals = [0.; 2];
    let mut pairs = Vec::new();
    for ((i, j), values) in scores {
        for k in 0..2 {
            totals[k] += values[k];
        }
        let mm = values.map(|v| (v / N as f32).sqrt() * 1000. * scale);
        pairs.push(json!({"a":atlas[i].id, "b":atlas[j].id,
            "before_mm":mm[0], "after_mm":mm[1]}));
    }
    let mm = totals.map(|v| (v / (N * shapes.len()) as f32).sqrt() * 1000. * scale);
    let mut summary = if settings.contact > 0. {
        json!({"before_mm":mm[0],"after_mm":mm[1],"pairs":pairs})
    } else {
        json!({})
    };
    if let Some(v) = bones {
        summary["bone"] = v;
    }
    Ok(summary)
}
