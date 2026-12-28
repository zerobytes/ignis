//! Offset the extracted superficial mesh in place. The stencil follows mesh
//! edges, never Euclidean neighbours across an axilla or between fingers.
use super::*;
use std::collections::HashMap;

#[derive(Clone, Copy, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub(super) struct Skin {
    /// Reference thickness at 1.8 m stature, before regional and contact adjustments.
    #[schemars(range(min = 0.2, max = 3.))]
    thickness_mm: f32,
    /// Fraction of local concavity to bridge, bounded by one local thickness.
    #[schemars(range(min = 0., max = 1.))]
    tension: f32,
    /// Zero selects uniform thickness.
    #[schemars(range(min = 0., max = 1.))]
    regional_contrast: f32,
}
impl Default for Skin {
    fn default() -> Self {
        Self {
            thickness_mm: 1.6,
            tension: 0.55,
            regional_contrast: 1.,
        }
    }
}

impl Skin {
    pub fn validate(self) -> Result<()> {
        if !(0.2..=3.).contains(&self.thickness_mm)
            || !(0.0..=1.).contains(&self.tension)
            || !(0.0..=1.).contains(&self.regional_contrast)
        {
            return Err(invalid(
                "Invalid skin thickness, tension or regional contrast",
            ));
        }
        Ok(())
    }

    pub fn cover(
        self,
        geometry: &mut Geometry,
        grid: &Grid,
        labels: &[Region],
        scale: f32,
    ) -> Result<Value> {
        let base = self.thickness_mm * scale / 1800.;
        let [nx, ny, _] = grid.dims;
        let points: Vec<_> = geometry.positions.iter().copied().map(Vec3::from).collect();
        let n = points.len();
        let mut normals = vec![Vec3::ZERO; n];
        for &tri in &geometry.triangles {
            let [a, b, c] = tri.map(|j| points[j as usize]);
            let normal = (b - a).cross(c - a);
            for j in tri {
                normals[j as usize] += normal;
            }
        }
        for normal in &mut normals {
            *normal = normal.normalize_or_zero();
        }
        // W stores regional thickness. Diffuse this and the target position
        // together to avoid a seam at transitions between source labels.
        let mut targets: Vec<_> = points
            .iter()
            .map(|&p| {
                let [x, y, z] = ((p / scale - grid.origin) / grid.pitch)
                    .round()
                    .as_uvec3()
                    .to_array()
                    .map(|v| v as usize);
                let factor = match labels[x + nx * (y + ny * z)] {
                    Region::Face => 0.65,
                    Region::Hand => 0.75,
                    Region::Neck | Region::Breast => 0.85,
                    Region::Forearm => 0.9,
                    Region::Foot | Region::Pelvis => 1.1,
                    _ => 1.,
                };
                p.extend(base * (1. + self.regional_contrast * (factor - 1.)))
            })
            .collect();
        let mut sums = vec![(glam::Vec4::ZERO, 0u32); n];
        for _ in 0..8 {
            sums.fill((glam::Vec4::ZERO, 0));
            for &[a, b, c] in &geometry.triangles {
                for (i, j) in [(a, b), (b, c), (c, a)] {
                    sums[i as usize].0 += targets[j as usize];
                    sums[i as usize].1 += 1;
                }
            }
            for (t, &(sum, count)) in targets.iter_mut().zip(&sums) {
                if count > 0 {
                    *t = t.lerp(sum / count as f32, 0.55);
                }
            }
        }
        drop(sums);
        let mut offsets: Vec<_> = targets
            .iter()
            .enumerate()
            .map(|(i, t)| {
                let recess = (t.truncate() - points[i]).dot(normals[i]);
                t.w + self.tension * recess.clamp(0., t.w)
            })
            .collect();
        drop(targets);
        // Nearby facing sheets share the available gap. Spatial neighbours
        // can only reduce displacement. They cannot pull sheets together.
        let cell = base * 5. + grid.pitch * scale;
        let key = |p: Vec3| (p / cell).floor().as_ivec3();
        let mut bins = HashMap::<_, Vec<usize>>::new();
        for (i, &p) in points.iter().enumerate() {
            bins.entry(key(p)).or_default().push(i);
        }
        let mut compressed = 0;
        for (i, &p) in points.iter().enumerate() {
            let original = offsets[i];
            let bin = key(p);
            for z in -1..=1 {
                for y in -1..=1 {
                    for x in -1..=1 {
                        let Some(indices) = bins.get(&(bin + glam::ivec3(x, y, z))) else {
                            continue;
                        };
                        for &j in indices {
                            if normals[i].dot(normals[j]) > -0.4 {
                                continue;
                            }
                            let delta = points[j] - p;
                            let gap = delta.dot(normals[i]);
                            if gap > 0.
                                && gap < offsets[i] * 2.5
                                && delta.dot(normals[j]) < 0.
                                && (delta - gap * normals[i]).length_squared()
                                    < (scale * grid.pitch * 1.4).powi(2)
                            {
                                offsets[i] = offsets[i].min(gap * 0.4);
                            }
                        }
                    }
                }
            }
            compressed += usize::from(offsets[i] < original);
        }
        drop(bins);
        // Back off locally on thin or strongly curved triangles. A failed
        // fit must never silently publish a flipped face.
        for pass in 0..=12 {
            let mut changed = false;
            for &tri in &geometry.triangles {
                let ids = tri.map(|i| i as usize);
                let [a, b, c] = ids.map(|i| points[i]);
                let normal = (b - a).cross(c - a);
                let [u, v, w] = ids.map(|i| points[i] + normals[i] * offsets[i]);
                if (v - u).cross(w - u).dot(normal) < 0.1 * normal.length_squared() {
                    if pass == 12 {
                        return Err(invalid("Skin offset would invert a face"));
                    }
                    for i in ids {
                        offsets[i] *= 0.5;
                    }
                    changed = true;
                }
            }
            if !changed {
                break;
            }
        }
        let mut sum = 0f64;
        for (i, v) in geometry.positions.iter_mut().enumerate() {
            let delta = normals[i] * offsets[i];
            *v = (points[i] + delta).into();
            sum += delta.length() as f64;
        }
        Ok(
            json!({"controls":self,"source":"superficial_adipose","mean_offset_mm":1000.*sum/n as f64,
        "contact_limited_vertices":compressed,"vertices":n,"triangles":geometry.triangles.len()}),
        )
    }
}
