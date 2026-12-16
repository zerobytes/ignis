//! Distal landmarks follow the actual phalanx axes, in the wrist's frame.
use super::*;
use sections::smooth;

fn bell(t: f32) -> f32 {
    (-t * t).exp()
}

pub(super) fn radius(finger: usize, station: f32) -> f32 {
    let base = [0.00595, 0.00505, 0.00525, 0.00490, 0.00429][finger];
    let last = if finger == 0 { 2. } else { 3. };
    let t = station.clamp(0., last);
    let joint = bell((t - 1.) / 0.21)
        + if finger != 0 {
            0.75 * bell((t - 2.) / 0.22)
        } else {
            0.
        };
    base * (1. - 0.39 * t / last + 0.142 * joint + 0.113 * bell((last - t - 0.29) / 0.28))
}

// A slightly arched palm across the metacarpals and a separate pad at
// the base of the thumb. The dorsal surface stays close to the bones.
pub(super) fn palm(x: f32, y: f32, z: f32) -> f32 {
    let t = smooth((y - 4.) / 35.);
    let offset = 1. + 2. * t;
    let u = (x - offset) / (17. + 6. * t);
    let mid = -2. - 5. * t - 0.005 * (x - offset).powi(2) * t;
    let v = (z - mid) / (13. - 4.4 * t);
    let a = u * u;
    let b = v * v;
    let slab = (1. - (a + b - 0.97 * a * b / (a + b + 0.0001)).sqrt()) * 11.;
    let thumb = (1.
        - (((x - 16.) / 10.).powi(2) + ((y - 25.) / 21.).powi(2) + ((z + 14.) / 11.).powi(2))
            .sqrt())
        * 10.;
    super::contour::union(slab, thumb, 5.)
}

// Refine near the wrists before diffusing positions and rig weights.
// Splitting only edges with both endpoints inside gives 0, 1 or 3
// cuts per triangle. Adjacent faces always share the same midpoint.
pub(super) fn refine(
    vertices: &mut Vec<Vec3>,
    faces: &mut Vec<[u32; 3]>,
    owners: &mut Vec<u8>,
    body: &Body,
    size: f32,
) -> Vec<bool> {
    let mut region: Vec<bool> = vertices
        .iter()
        .map(|&p| {
            body.arms.iter().any(|arm| {
                let d = (p - body.at(arm.wrist)) / size;
                d.x.abs() < 0.055 && d.z.abs() < 0.08 && (-0.128..0.009).contains(&d.y)
            })
        })
        .collect();
    let mut edges = BTreeMap::new();
    let mut midpoint = |a: u32, b: u32| {
        let key = (a.min(b), a.max(b));
        *edges.entry(key).or_insert_with(|| {
            let index = vertices.len() as u32;
            vertices.push((vertices[a as usize] + vertices[b as usize]) * 0.5);
            owners.push(owners[key.0 as usize]);
            index
        })
    };
    for i in 0..faces.len() {
        let mut tri = faces[i];
        let inside = tri.map(|k| region[k as usize]);
        let count = inside.iter().filter(|&&b| b).count();
        if count < 2 {
            continue;
        }
        if count == 2 {
            let outer = inside.iter().position(|&b| !b).unwrap();
            tri.rotate_left((outer + 1) % 3);
        }
        let [a, b, c] = tri;
        let m = midpoint(a, b);
        if count == 2 {
            faces[i] = [a, m, c];
            faces.push([m, b, c]);
        } else {
            let n = midpoint(b, c);
            let o = midpoint(c, a);
            faces[i] = [a, m, o];
            faces.extend([[m, b, n], [o, n, c], [m, n, o]]);
        }
    }
    region.resize(vertices.len(), true);
    region
}

pub(super) fn finish(
    mesh: &mut Geometry,
    weights: &mut [Weight],
    body: &Body,
    input: &Input,
    env: &Envelope,
) -> Result<()> {
    let size = input.recipe.hand_scale;
    let scale = input.recipe.scale_m;
    let cushion = (env.thickness("hand") * 0.18).min(0.0012);
    for arm in &body.arms {
        let wrist = body.at(arm.wrist);
        let segments: Vec<_> = body.digits.iter().filter(|p| p.base == arm.wrist).collect();
        let rays: Vec<_> = segments
            .iter()
            .filter(|p| p.segment == 1)
            .map(|seg| {
                let met = body.pivots[seg.joint].parent.unwrap();
                (met, body.at(met), body.at(seg.joint), seg.end)
            })
            .collect();
        let carpus = body.pivots[rays[0].0].parent.unwrap();
        for (v, weight) in mesh.positions.iter_mut().zip(weights.iter_mut()) {
            let p = Vec3::from(*v) / scale;
            let d = (p - wrist) / size;
            if d.x.abs() > 0.053 || d.z.abs() > 0.075 || !(-0.118..0.0).contains(&d.y) {
                continue;
            }
            // Diffusion alone can carry a small patch of the thumb web
            // with a neighbouring digit. Bind the palm to the five actual
            // rays, then fade to the original weights beyond the knuckles.
            let down = -d.y;
            let mix = smooth((down - 0.003) / 0.014) * smooth((0.065 - down) / 0.009);
            if mix > 0. {
                let mut blend = [0.; MAX_BONES];
                for (j, w) in weight.influences() {
                    blend[j as usize] += ((1. - mix) * w) as f64;
                }
                let mut contributions = Vec::with_capacity(5);
                let mut total = 0.;
                for &(met, a, b, c) in &rays {
                    let project = |a: Vec3, b: Vec3| {
                        ((p - a).dot(b - a) / (b - a).length_squared()).clamp(0., 1.)
                    };
                    let t = project(a, b);
                    let u = project(b, c);
                    let distance = p.distance(a.lerp(b, t)).min(p.distance(b.lerp(c, u))) / size;
                    let is_thumb = met == rays[0].0;
                    // Keep the first web attached to both rays. Below the
                    // web the thumb has its own chain, including its IP.
                    let width = if is_thumb { 0.008 } else { 0.005 };
                    let amount = 1. / (1. + (distance / width).powi(2)).powi(3);
                    let proximal =
                        smooth(((p - b).dot((c - a).normalize()) / size + 0.008) / 0.015);
                    let tip = if is_thumb {
                        smooth(((p - c).dot((c - b).normalize()) / size + 0.006) / 0.012)
                    } else {
                        0.
                    };
                    let base = smooth((t + 0.17) / 0.67);
                    contributions.push((met, amount, base, proximal, tip));
                    total += amount;
                }
                for (met, amount, base, proximal, tip) in contributions {
                    let w = (amount * mix / total) as f64;
                    blend[carpus] += w * (1. - base) as f64;
                    blend[met] += w * (base * (1. - proximal)) as f64;
                    blend[met + 1] += w * (base * proximal * (1. - tip)) as f64;
                    if tip > 0. {
                        blend[met + 2] += w * (base * proximal * tip) as f64;
                    }
                }
                *weight = Weight::from_sums(&blend)?;
            }
            // Four metacarpal heads and the longitudinal dorsal tendons.
            let lateral = d.x * arm.side - 0.003;
            let palm = smooth((-d.z - 0.009) / 0.007);
            let hollow = bell(lateral / 0.012) * bell((d.y + 0.025) / 0.014);
            let fold = bell((d.y + 0.034 - lateral * 0.19) / 0.0017) * bell(lateral / 0.016);
            let mut relief = palm * (0.0026 * hollow + 0.00064 * fold);
            let mut best = f32::INFINITY;
            let mut correction = Vec3::ZERO;
            for &seg in &segments {
                let a = body.at(seg.joint);
                if seg.segment == 1 && seg.finger > 0 {
                    let q = (p - a) / size;
                    let facing = smooth((q.z - 0.001) / 0.005);
                    let head = bell(q.x / 0.005) * bell(q.y / 0.006);
                    let ridge =
                        bell((q.x - q.y * (seg.finger as f32 - 2.5) * 0.12 * arm.side) / 0.0029)
                            * bell((q.y - 0.015) / 0.014);
                    relief += facing * (0.00165 * head + 0.00085 * ridge);
                }
                let axis = seg.end - a;
                let t = ((p - a).dot(axis) / axis.length_squared()).clamp(0., 1.);
                let delta = (p - a - axis * t) / size;
                let distance = delta.length();
                if distance >= best || distance < 1e-6 {
                    continue;
                }
                best = distance;
                let station = (seg.segment - 1) as f32 + t;
                let n = delta / distance;
                let dorsal = axis.normalize().cross(Vec3::X).normalize_or_zero();
                let facing = (n.dot(dorsal) * 0.5 + 0.5).clamp(0., 1.);
                let crease = bell((station - 1.) / 0.11)
                    + if seg.finger > 0 {
                        bell((station - 2.) / 0.12)
                    } else {
                        0.
                    };
                let tip = if seg.finger == 0 { 2. } else { 3. };
                let pad = bell((station - tip + 0.36) / 0.32);
                let r = radius(seg.finger, station)
                    + cushion
                    + (1. - facing) * (0.00083 * pad - 0.00134 * crease)
                    + facing * (0.00039 * crease - 0.00074 * pad);
                // Keep the web and its clearance from the field. Restore
                // volume lost to diffusion only towards the free ends.
                let w = smooth((station - 0.08) / 0.54) * smooth((0.009 - distance) / 0.003);
                correction = n * (r - distance).clamp(-0.00165, 0.00115) * w * 0.91;
            }
            *v = ((p + size * (correction + Vec3::Z * relief)) * scale).into();
        }
    }
    Ok(())
}
