//! Cut the actual posed bone triangles in each station's fixed plane.
//! A cut stays valid while the centre slides and the ellipse deforms in-plane.
use super::*;

struct Shell<'a> {
    triangles: &'a [[u32; 3]],
    lo: Vec3,
    hi: Vec3,
}

struct Cuts(Vec<Vec<[Vec3; 2]>>);

impl Cuts {
    fn new(r: Ring, shells: &[Shell], pts: &[Vec3]) -> Self {
        let mut cuts = vec![];
        let normal = r.u.cross(r.v).normalize();
        // Enclose translation, strain and volume compensation limits.
        let reach = Vec3::splat(0.012 + 2.6 * (r.u.length_squared() + r.v.length_squared()).sqrt());
        for shell in shells {
            if (r.centre + reach).cmplt(shell.lo).any() || (r.centre - reach).cmpgt(shell.hi).any()
            {
                continue;
            }
            let mut edges = vec![];
            for tri in shell.triangles {
                let p = tri.map(|i| pts[i as usize]);
                let h = p.map(|v| (v - r.centre).dot(normal));
                let above = h.map(|x| x > 0.);
                if above[0] == above[1] && above[1] == above[2] {
                    continue;
                }
                let k = if above[0] == above[1] {
                    2
                } else if above[0] == above[2] {
                    1
                } else {
                    0
                };
                let cut = |i: usize| p[k].lerp(p[i], h[k] / (h[k] - h[i]));
                edges.push([cut((k + 1) % 3), cut((k + 2) % 3)]);
            }
            if !edges.is_empty() {
                cuts.push(edges);
            }
        }
        Self(cuts)
    }

    // Transform each closed contour to unit-disc coordinates. The nearest
    // segment determines a separating direction. The dual basis maps its
    // normal and the radial deficit back into body units even under shear.
    fn pressure(&self, r: Ring, load: &mut Pressure) -> f32 {
        let disc = Disc::new(r);
        let n = disc.normal;
        let area = r.u.cross(r.v).length();
        let x = r.v.cross(n) / area;
        let y = n.cross(r.u) / area;
        let uv = |p: Vec3| Vec2::new((p - r.centre).dot(x), (p - r.centre).dot(y));
        let mut worst = 0f32;
        for contour in &self.0 {
            let mut inside = false;
            let mut nearest = Vec2::splat(f32::INFINITY);
            let mut dist2 = f32::INFINITY;
            for &[a, b] in contour {
                let a = uv(a);
                let b = uv(b);
                let d = b - a;
                if (a.y > 0.) != (b.y > 0.) && (a.x * d.y > a.y * d.x) == (d.y > 0.) {
                    inside = !inside;
                }
                let q = a - d * (a.dot(d) / d.length_squared().max(1e-18)).clamp(-1., 0.);
                let d2 = q.length_squared();
                if d2 < dist2 {
                    nearest = q;
                    dist2 = d2;
                }
            }
            let distance = dist2.sqrt();
            if (!inside && distance >= 1.) || distance < 1e-7 {
                continue;
            }
            let gradient = (x * nearest.x + y * nearest.y) / distance;
            let sign = if inside { 1. } else { -1. };
            let depth = (1. + sign * distance) / gradient.length();
            worst = worst.max(depth);
            load.add(
                disc,
                gradient.normalize() * sign,
                depth,
                smooth(depth / 0.001),
            );
        }
        worst
    }
}

// Bone contact follows neighbour relaxation so the baseline includes its
// displacement. Tendons slide without squeezing or changing their area.
pub(super) fn solve(
    body: &Body,
    sample: &Sample,
    atlas: &[Bundle],
    settings: &Settings,
    scale: f32,
    shapes: &mut [Shape],
    report: bool,
) -> Result<Value> {
    let pts: Vec<_> = body
        .shape
        .positions
        .iter()
        .zip(&body.shape.owners)
        .map(|(&p, &j)| sample.xf[j].transform_point3(p.into()))
        .collect();
    let shells: Vec<_> = body
        .shape
        .shells
        .iter()
        .map(|range| {
            let triangles = &body.shape.triangles[range.clone()];
            let mut lo = Vec3::splat(f32::INFINITY);
            let mut hi = -lo;
            for &i in triangles.iter().flatten() {
                let p = pts[i as usize];
                lo = lo.min(p);
                hi = hi.max(p);
            }
            Shell { triangles, lo, hi }
        })
        .collect();
    let mut scores = vec![];
    let mut total = [0.; 2];
    let mut count = 0;
    for (b, shape) in atlas.iter().zip(shapes.iter_mut()) {
        if !b.route.is_empty() {
            continue;
        }
        let base = shape.clone();
        let mut guide = Guide::new(body, sample, b, settings);
        guide.shaft = None;
        let mobility = settings
            .edits
            .get(&b.id)
            .and_then(|e| e.mobility)
            .unwrap_or(1.);
        let compliant = guide.freedom;
        let squeeze = compliant.map(|w| w * settings.bone_contact);
        for (i, w) in guide.freedom.iter_mut().enumerate() {
            let t = b.station(i);
            let glide = mobility * settings.tendon_glide * smooth(t.min(1. - t) / 0.13);
            *w = squeeze[i] + glide * (1. - *w / mobility.max(1e-8));
        }

        let mut offsets = [Offset::default(); N];
        let mut values = [0.; 2];
        let active = guide.freedom.iter().filter(|&&w| w > 0.).count();
        if active == 0 {
            continue;
        }
        let cuts = base.rings.map(|r| Cuts::new(r, &shells, &pts));
        count += active;
        for pass in 0..=6 {
            if pass == 6 && !report {
                break;
            }
            let mut loads = [Pressure::default(); N];
            let mut sum = 0.;
            for (i, cut) in cuts.iter().enumerate() {
                if guide.freedom[i] > 0. {
                    let d = cut.pressure(shape.rings[i], &mut loads[i]);
                    sum += d * d;
                }
            }
            if pass == 0 || pass == 6 {
                values[usize::from(pass == 6)] = sum;
            }
            if pass == 6 {
                break;
            }
            relax(
                shape,
                &base,
                &guide,
                &mut offsets,
                &loads,
                1.,
                Some((&squeeze, &compliant)),
            )?;
        }
        if report {
            total[0] += values[0];
            total[1] += values[1];
            let mm = values.map(|s| (s / active as f32).sqrt() * scale * 1000.);
            scores.push(json!({"id":b.id,"before_mm":mm[0],"after_mm":mm[1],"stations":active}));
        }
    }
    let mm = total.map(|s| (s / count.max(1) as f32).sqrt() * scale * 1000.);
    Ok(json!({"before_mm":mm[0],"after_mm":mm[1],"stations":count,"bundles":scores}))
}
