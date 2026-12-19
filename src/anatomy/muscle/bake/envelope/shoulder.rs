//! One boundary for the rest surface and the moving posterior axillary fold.
//! Coordinates are in thousandths of stature, as in the contour profiles.
use super::*;
use glam::Vec2;
use sections::smooth;

pub(super) struct Axillae {
    // x at the anterior and posterior portions of the fold, per side.
    rows: Vec<[Vec2; 2]>,
}

impl Default for Axillae {
    fn default() -> Self {
        Self {
            rows: vec![[Vec2::ZERO; 2]; NY],
        }
    }
}

fn posterior(z: f32) -> f32 {
    smooth((z + 7.) / 55.)
}

impl Axillae {
    pub(super) fn section(
        &mut self,
        iy: usize,
        chest: f32,
        inner: f32,
        back: &[arm::Mantle; 2],
        body: &Body,
    ) {
        let mid = (chest + inner) * 0.5;
        for (i, arm) in body.arms.iter().enumerate() {
            let edge = back[i].lateral(iy, arm.side).unwrap_or(chest);
            // Let the posterior wall pass behind the arm, without taking
            // the entire triceps with it when the two touch in the bind pose.
            self.rows[iy][i] = Vec2::new(mid, mid + (edge + 3. - mid).clamp(0., 18.));
        }
    }

    pub(super) fn separate(
        &self,
        iy: usize,
        side: usize,
        x: f32,
        y: f32,
        z: f32,
        target: f32,
    ) -> f32 {
        let row = self.rows[iy][side];
        let rear = posterior(z);
        let seam = row.x + rear * (row.y - row.x);
        let open = smooth((735. - y - 8. * rear) / 21.) * smooth((y - 571.) / 31.);
        let channel = (x - seam).abs() - 2.65 + (1. - open) * 19.;
        -contour::union(-target, -channel, 7.)
    }

    // Return the fraction of shoulder rotation at a surface point.
    // Start with two independent walls below the axilla. Above their
    // junction spread the transition across the deltoid and scapula.
    fn rotation(&self, side: usize, p: Vec3, shoulder: f32) -> f32 {
        let k = (p.y * 0.001 - LO.y) / DX;
        let i = k as usize;
        let row = self.rows[i][side].lerp(self.rows[i + 1][side], k.fract());
        let rear = posterior(p.z);
        let seam = row.x + rear * (row.y - row.x);
        let height = p.y + 8. * rear;
        let spread = 7. + 32. * smooth((height - 706.) / 56.);
        let wall = smooth(0.5 + (p.x - seam) / (2. * spread));
        let cap = smooth(0.5 + (p.x - shoulder + 1.) / 113.) * smooth((887. - p.y) / 119.);
        let t = smooth((p.y - 728.) / 62.);
        wall + t * (cap - wall)
    }
}

pub(super) struct SkinBinding<'a> {
    pub geometry: &'a Geometry,
    pub scale: f32,
    pub weights: &'a mut [Weight],
    pub bones: &'a mut Vec<Bone>,
    pub tracks: &'a mut Vec<Track>,
}

pub(super) fn bind(
    body: &Body,
    samples: &[Sample],
    axillae: &Axillae,
    drivers: &[Driver],
    deltoids: [Vec<&(Edit, Shape, Vec<Shape>)>; 2],
    coupling: f32,
    SkinBinding {
        geometry,
        scale,
        weights,
        bones,
        tracks,
    }: SkinBinding<'_>,
) -> Result<()> {
    for (side, arm) in body.arms.iter().enumerate() {
        let pivot = body.at(arm.upper);
        let shoulder = pivot.x.abs() * 1000.;
        let chest = body.pivots[arm.blade].parent.unwrap();
        // Interpolate around the moving glenohumeral centre. A direct
        // linear blend cuts across the joint at large elevation angles.
        let id = bones.len();
        if id >= MAX_BONES {
            return Err(invalid("Envelope shoulder capacity exceeded"));
        }
        bones.push(Bone {
            name: format!("cap_{}", body.pivots[arm.upper].name),
            parent: None,
            translation: (pivot * scale).into(),
            rotation: Quat::IDENTITY.into(),
        });
        // Track the uppermost section across all three deltoid heads.
        // Measure in scapular coordinates so moving the whole torso
        // cannot lift the surface relative to the shoulder.
        let top = |shape: &Shape, centre: Vec3, up: Vec3| {
            shape
                .rings
                .iter()
                .map(|r| (r.centre - centre).dot(up) + r.u.dot(up).hypot(r.v.dot(up)))
                .fold(0., f32::max)
        };
        let rest = deltoids[side]
            .iter()
            .map(|(_, shape, _)| top(shape, pivot, Vec3::Y))
            .fold(0., f32::max);
        let keys = samples
            .iter()
            .enumerate()
            .map(|(tick, sample)| {
                let a = Quat::from_mat4(&sample.xf[arm.blade]).normalize();
                let b = Quat::from_mat4(&sample.xf[arm.upper]).normalize();
                let up = a * Vec3::Y;
                let centre = sample.xf[arm.upper].transform_point3(pivot);
                let posed = deltoids[side]
                    .iter()
                    .map(|(_, _, shapes)| top(&shapes[tick], centre, up))
                    .fold(0., f32::max);
                let lift = (posed - rest).clamp(0., 0.032) * coupling;
                Keyframe {
                    tick: tick as u32,
                    translation: ((centre + lift * up) * scale).into(),
                    rotation: a.slerp(b, 0.5).into(),
                }
            })
            .collect();
        tracks.push(Track {
            bone: id as u8,
            keys,
        });
        for (&v, weight) in geometry.positions.iter().zip(weights.iter_mut()) {
            let mut p = Vec3::from(v) * (1000. / scale);
            p.x *= arm.side;
            let mask = smooth((p.y - 654.) / 36.)
                * smooth((869. - p.y) / 24.)
                * smooth((p.x - shoulder * 0.38) / 38.)
                * smooth((126. - p.z.abs()) / 46.);
            if mask <= 0. {
                continue;
            }
            let t = axillae.rotation(side, p, shoulder);
            let blade =
                smooth((p.x - shoulder * 0.45) / (shoulder * 0.55)) * smooth((p.y - 681.) / 104.);
            let mut blend = [0.; MAX_BONES];
            let base = mask * (1. - t).powi(2);
            let mut trunk = base * (1. - blade);
            let mut upper = mask * t * t;
            // Preserve the local displacement of the muscle drivers
            // within the portion that follows their parent bone.
            let shares = (trunk, upper);
            for (j, w) in weight.influences() {
                let mut keep = w * (1. - mask);
                if let Some(driver) = (j as usize)
                    .checked_sub(body.pivots.len())
                    .and_then(|k| drivers.get(k))
                {
                    if driver.joint == arm.upper {
                        keep += w * shares.1;
                        upper -= w * shares.1;
                    } else if driver.joint == chest {
                        keep += w * shares.0;
                        trunk -= w * shares.0;
                    }
                }
                blend[j as usize] += keep as f64;
            }
            blend[chest] += trunk.max(0.) as f64;
            blend[arm.blade] += (base * blade) as f64;
            blend[id] += (mask * 2. * t * (1. - t)) as f64;
            blend[arm.upper] += upper.max(0.) as f64;
            *weight = Weight::from_sums(&blend)?;
        }
    }
    Ok(())
}
