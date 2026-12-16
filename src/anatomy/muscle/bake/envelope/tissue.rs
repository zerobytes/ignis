//! Secondary volumes attached in bind space, before smoothing and rigging.
use super::*;

#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct Bust {
    /// Forward projection from the chest wall, at a reference stature of 1.8 m.
    #[schemars(range(min = 10., max = 105.))]
    projection_mm: f32,
    /// Width of each footprint, relative to half of the thorax.
    #[schemars(range(min = 0.65, max = 1.15))]
    breadth: f32,
    /// Inferior shift of the fullest section, at a reference stature of 1.8 m.
    #[schemars(range(min = 0., max = 45.))]
    drop_mm: f32,
}

impl Bust {
    pub(super) fn validate(&self) -> Result<()> {
        if !(10.0..=105.).contains(&self.projection_mm)
            || !(0.65..=1.15).contains(&self.breadth)
            || !(0.0..=45.).contains(&self.drop_mm)
        {
            return Err(invalid(
                "Bust requires projection 10..105 mm, breadth 0.65..1.15 and drop 0..45 mm",
            ));
        }
        Ok(())
    }

    pub(super) fn apply(&self, grid: &mut Grid, body: &Body, r: &Recipe) -> Result<()> {
        // Use the actual anterior support on each side, including fat and fascia.
        // The base overlaps the chest. The upper pole tapers into the rib cage.
        let half = r.shoulder_ratio * r.rib_width * 0.43;
        let rx = 0.5 * half * self.breadth;
        let depth = self.projection_mm / 1800.;
        let cy = 0.75 - self.drop_mm / 1800.;
        let joint = body.landmark("spine_10");
        for side in [-1., 1.] {
            let cx = side * half * 0.525;
            let j = ((vec3(cx, cy, 0.) - LO) / DX).round().as_uvec3();
            let at = |z| index(j.x as usize, j.y as usize, z);
            let k = (1..j.z as usize)
                .find(|&z| grid.field[at(z)] > 0.)
                .ok_or_else(|| invalid("Missing anterior thoracic support"))?;
            let a = grid.field[at(k - 1)];
            let b = grid.field[at(k)];
            let front = LO.z + (k as f32 - b / (b - a)) * DX;
            let rz = 0.5 * (depth + 0.029);
            let cz = front - depth + rz;
            let ry = 0.026 + 0.36 * rx;
            let blend = 0.012;
            for y in 0..NY {
                let dy = LO.y + y as f32 * DX - cy;
                let v = dy / if dy > 0. { 1.55 * ry } else { ry };
                if v.abs() > 1.45 {
                    continue;
                }
                for x in 0..NX {
                    let dx = (LO.x + x as f32 * DX - cx) / rx;
                    let radial = dx * dx + v * v;
                    if radial > 2.2 {
                        continue;
                    }
                    let centre = cz + dy.max(0.) * 0.46 + dx * side * 0.006;
                    for z in 0..j.z as usize {
                        let dz = (LO.z + z as f32 * DX - centre) / rz;
                        let distance = (1. - (radial + dz * dz).sqrt()) * rx.min(ry).min(rz);
                        if distance < -blend {
                            continue;
                        }
                        let i = index(x, y, z);
                        if distance > grid.field[i] {
                            grid.joint[i] = joint as u8;
                        }
                        grid.field[i] = contour::union(grid.field[i], distance, blend);
                    }
                }
            }
        }
        Ok(())
    }
}

impl Grid {
    pub(super) fn ear_tips(&mut self, body: &Body, r: &Recipe, reach_mm: f32) {
        let skull = body.landmark("skull");
        let tip = reach_mm / 1800.;
        let scale = r.skull_scale;
        // Sweep overlapping sections from the existing pinna, narrowing to
        // a rounded tip thick enough to survive diffusion on the tissue grid.
        for side in [-1., 1.] {
            let base = body.at(skull) + scale * vec3(side * 0.046, 0.005, 0.);
            for step in 0..=24 {
                let t = step as f32 / 24.;
                let p = base + scale * tip * vec3(side * t, 0.77 * t, 0.36 * t);
                let radii = vec3(0.008, 0.018, 0.010).lerp(Vec3::splat(0.0038), t);
                self.oval(p, radii * scale, skull);
            }
        }
    }
}
