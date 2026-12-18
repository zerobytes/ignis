//! Independent two-link stance and swing solver. Footprints are derived from
//! distal bone vertices. The caller supplies a height field in body units.
use super::*;
use glam::Quat;

pub(super) struct Frame {
    pub displacement: Vec3,
    pub rotations: Vec<(Joint, Quat)>,
}

/// The sagittal plane fixes the bend direction, including the reversed
/// elbow of the forelimb. Solve lengths analytically, without scaling bones.
fn solve(body: &Body, leg: &Support, target: Vec3, pitch: Quat, frame: &mut Frame) -> Result<()> {
    let a = body.at(leg.upper);
    let b = body.at(leg.lower);
    let c = body.at(leg.end);
    let ab = b - a;
    let bc = c - b;
    let d = target - a - frame.displacement;
    let dist = d.length();
    let mid = (ab.length_squared() - bc.length_squared() + dist * dist) / (2. * dist);
    let height2 = ab.length_squared() - mid * mid;
    if dist < 0.01 || height2 < -1e-6 {
        return Err(invalid("Step outside limb workspace"));
    }
    let dir = d / dist;
    let pole = vec3(0., dir.z, -dir.y).normalize() * leg.bend;
    let thigh = dir * mid + pole * height2.max(0.).sqrt();
    let upper = Quat::from_rotation_arc(ab.normalize(), thigh.normalize());
    let lower = Quat::from_rotation_arc(bc.normalize(), (d - thigh).normalize());
    frame.rotations.extend([
        (leg.upper, upper),
        (leg.lower, upper.inverse() * lower),
        (leg.end, lower.inverse() * pitch),
    ]);
    Ok(())
}

impl Body {
    pub(super) fn sole(&self, leg: &Support) -> (Vec3, Vec3) {
        let mut lo = Vec3::splat(f32::INFINITY);
        let mut hi = -lo;
        for (point, &owner) in self.shape.positions.iter().zip(&self.shape.owners) {
            let mut j = owner;
            while j > leg.end {
                let Some(parent) = self.pivots[j].parent else {
                    break;
                };
                j = parent;
            }
            if j == leg.end {
                let p = Vec3::from(*point);
                lo = lo.min(p);
                hi = hi.max(p);
            }
        }
        (lo, hi)
    }

    pub(super) fn walk(
        &self,
        stride: f32,
        ground: impl Fn(Vec3) -> Option<f32>,
    ) -> Result<Vec<Frame>> {
        let feet: Vec<_> = self.supports.iter().map(|leg| self.sole(leg)).collect();
        let mut frames = Vec::new();
        for tick in 0..=120 {
            let cycle = tick as f32 / 60.;
            let travel = cycle * stride;
            let mut targets = Vec::new();
            let mut lift = f32::INFINITY;
            let mut floor_sum = 0.;
            let mut load_sum = 0.;
            for (leg, &(lo, hi)) in self.supports.iter().zip(&feet) {
                let phase = (cycle + leg.phase).fract();
                let stance = 0.62;
                let swing = ((phase - stance) / (1. - stance)).max(0.);
                let ease = swing * swing * (3. - 2. * swing);
                let z = stride * (-(cycle + leg.phase).floor() + leg.phase - stance * 0.5 - ease);
                let centre = (lo + hi) * 0.5 + Vec3::Z * z;
                let dx = Vec3::X * (hi.x - lo.x) * 0.32;
                let dz = Vec3::Z * (hi.z - lo.z) * 0.38;
                let mut max = f32::NEG_INFINITY;
                let mut min = f32::INFINITY;
                let mut heights = [0.; 5];
                for (slot, p) in heights.iter_mut().zip([
                    centre,
                    centre + dx,
                    centre - dx,
                    centre + dz,
                    centre - dz,
                ]) {
                    let y = ground(p)
                        .ok_or_else(|| invalid("No fixed ground under planned footprint"))?;
                    *slot = y;
                    max = max.max(y);
                    min = min.min(y);
                }
                if swing == 0. && max - min > 0.035 {
                    return Err(invalid("Discontinuous stance footprint"));
                }
                let clearance = stride * 0.14 * (std::f32::consts::PI * swing).sin().powi(2);
                let end = self.at(leg.end);
                // Rotate about the centre of the sole, then compensate the
                // ankle offset so the stance anchor stays fixed on an incline.
                let slope = (heights[3] - heights[4]) / (2. * dz.z);
                let pitch = Quat::from_rotation_x(-slope.atan());
                let support = heights[0]
                    .max(heights[1])
                    .max(heights[2])
                    .max(heights[3] - slope * dz.z)
                    .max(heights[4] + slope * dz.z);
                let contact = vec3(centre.x, lo.y, centre.z - z);
                let target =
                    vec3(centre.x, support + clearance, centre.z) + pitch * (end - contact);
                // Limit the pelvis relative to the moving support plane.
                // Smooth load exchange over the double-support interval.
                let load = ((phase.min(stance - phase) / 0.12).clamp(0., 1.)
                    * std::f32::consts::FRAC_PI_2)
                    .sin()
                    .powi(2);
                floor_sum += load * (support - lo.y);
                load_sum += load;
                let hip = self.at(leg.upper);
                let knee = self.at(leg.lower);
                let reach = hip.distance(knee) + knee.distance(end);
                let vertical = reach * reach
                    - (target.z + travel - hip.z).powi(2)
                    - (target.x - hip.x).powi(2);
                if vertical <= 0. {
                    return Err(invalid("Stride exceeds available reach"));
                }
                lift = lift.min(target.y - hip.y + vertical.sqrt() - 0.002);
                targets.push((target, pitch));
            }
            let mut frame = Frame {
                displacement: vec3(0., lift.min(floor_sum / load_sum + 0.008), -travel),
                rotations: vec![],
            };
            for (leg, (target, pitch)) in self.supports.iter().zip(targets) {
                solve(self, leg, target, pitch, &mut frame)?;
            }
            // An arm moves opposite the leg on the same side.
            for &Arm {
                upper: arm,
                lower: forearm,
                phase,
                ..
            } in &self.arms
            {
                let swing = ((cycle + phase - 0.055) * std::f32::consts::TAU).cos();
                frame
                    .rotations
                    .push((arm, Quat::from_rotation_x(-0.31 * swing)));
                frame
                    .rotations
                    .push((forearm, Quat::from_rotation_x(0.09 - 0.07 * swing)));
            }
            frames.push(frame);
        }
        Ok(frames)
    }
}
