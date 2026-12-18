//! Independent transverse supports for adjacent muscle groups.
//! Work in the same bind grid as the padded compartment field.
use super::*;
use glam::Vec2;

const PLANES: usize = 32;
type Row = [f32; PLANES];

pub(super) struct Mantle {
    normals: [Vec2; PLANES],
    rows: Vec<Row>,
}

impl Mantle {
    pub(super) fn new() -> Self {
        Self {
            normals: std::array::from_fn(|i| Vec2::from_angle(TAU * i as f32 / PLANES as f32)),
            rows: vec![[f32::NEG_INFINITY; PLANES]; NY],
        }
    }

    // In the unit ball the horizontal slice is a disk in a plane
    // perpendicular to the Y row of the ellipsoid transform. Project
    // that disk onto each support normal without tessellating it.
    pub(super) fn include(&mut self, centre: Vec3, axes: Mat3) {
        let t = axes.transpose();
        let height = t.y_axis.length();
        let up = t.y_axis / height;
        let first = ((centre.y - height - LO.y) / DX).ceil().max(0.) as usize;
        let last = ((centre.y + height - LO.y) / DX).floor() as usize;
        if first > last || first >= NY {
            return;
        }
        for (i, dir) in self.normals.iter().enumerate() {
            let axis = t.x_axis * dir.x + t.z_axis * dir.y;
            let base = centre.x * dir.x + centre.z * dir.y;
            let shift = axis.dot(up);
            let reach = (axis - up * shift).length();
            for k in first..=last.min(NY - 1) {
                let h = (LO.y + k as f32 * DX - centre.y) / height;
                let d = base + shift * h + reach * (1. - h * h).max(0.).sqrt();
                self.rows[k][i] = self.rows[k][i].max(d * 1000.);
            }
        }
    }

    // Smooth along the limb in proportion to the subcutaneous layer.
    // Preserve peaks when the moving average would cut into a belly.
    pub(super) fn finish(&mut self, env: &Envelope, zone: &str) {
        let raw = self.rows.clone();
        for (k, row) in self.rows.iter_mut().enumerate() {
            if !row[0].is_finite() {
                continue;
            }
            let y = LO.y + k as f32 * DX;
            let fat = env.adipose_mm(if zone == "arm" && y <= 0.638 {
                "forearm"
            } else {
                zone
            });
            let radius = 3. + fat / (DX * 1800.);
            let n = radius.ceil() as usize;
            let mut sum = [0.; PLANES];
            let mut weight = 0.;
            for (j, other) in raw
                .iter()
                .enumerate()
                .take(k + n + 1)
                .skip(k.saturating_sub(n))
            {
                if !other[0].is_finite() {
                    continue;
                }
                let w = (radius - k.abs_diff(j) as f32).max(0.);
                for (a, b) in sum.iter_mut().zip(other) {
                    *a += w * b;
                }
                weight += w;
            }
            for (d, s) in row.iter_mut().zip(sum) {
                *d = (s / weight).max(*d - 0.55);
            }
        }
    }

    pub(super) fn lateral(&self, iy: usize, side: f32) -> Option<f32> {
        let x = self.rows[iy][if side > 0. { 0 } else { PLANES / 2 }];
        x.is_finite().then_some(x)
    }

    pub(super) fn field(&self, iy: usize, x: f32, z: f32) -> Option<f32> {
        let row = &self.rows[iy];
        if !row[0].is_finite() {
            return None;
        }
        let p = Vec2::new(x, z);
        let mut d = f32::INFINITY;
        for (distance, dir) in row.iter().zip(&self.normals) {
            d = d.min(distance - p.dot(*dir));
        }
        Some(d)
    }
}

// Several forearm bellies begin above the hinge. Their nearest ring is a
// useful support in the rest pose, but a poor choice of rigid parent when
// bending the elbow. Share motion across the joint in the axial direction.
// Preserve the fold control and any non-arm contributions at their weights.
pub(super) fn bind_elbows(
    body: &Body,
    drivers: &[Driver],
    geometry: &Geometry,
    weights: &mut [Weight],
    scale: f32,
) -> Result<()> {
    for arm in &body.arms {
        let pivot = body.at(arm.lower);
        let proximal = (pivot - body.at(arm.upper)).normalize();
        let distal = (body.at(arm.wrist) - pivot).normalize();
        let axis = (proximal + distal).normalize();
        let mut local = [false; MAX_BONES];
        local[arm.upper] = true;
        local[arm.lower] = true;
        for (i, driver) in drivers.iter().enumerate() {
            local[body.pivots.len() + i] = driver.joint == arm.upper || driver.joint == arm.lower;
        }
        for (&v, weight) in geometry.positions.iter().zip(weights.iter_mut()) {
            let delta = Vec3::from(v) / scale - pivot;
            if delta.length_squared() > 0.1f32.powi(2) {
                continue;
            }
            let along = delta.dot(axis);
            let influence = sections::smooth((0.053 - along.abs()) / 0.030);
            if influence == 0. {
                continue;
            }
            let t = sections::smooth(0.5 + along / 0.066);
            let mut blend = [0.; MAX_BONES];
            let mut transferred = 0.;
            for (j, w) in weight.influences() {
                let share = if local[j as usize] {
                    influence as f64
                } else {
                    0.
                };
                blend[j as usize] += w as f64 * (1. - share);
                transferred += w as f64 * share;
            }
            if transferred > 0. {
                blend[arm.upper] += transferred * (1. - t as f64);
                blend[arm.lower] += transferred * t as f64;
                *weight = Weight::from_sums(&blend)?;
            }
        }
    }
    Ok(())
}
