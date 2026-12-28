//! dxu/wobble-fx spray.mjs, MIT. Simulate on physics ticks, independently
//! of visibility. Positions include the sloping river's absolute datum.
use super::{Contact, Field, Grid, WET};
use glam::{Vec2, Vec3, Vec3Swizzles};

#[derive(Default)]
pub(super) struct Spray {
    seed: u32,
    trail: f32,
    pub drops: Vec<Drop>,
}
pub(crate) struct Drop {
    pub position: Vec3,
    pub velocity: Vec3,
    pub age: f32,
    pub radius: f32,
}
impl Spray {
    fn random(&mut self) -> f32 {
        self.seed = self.seed.wrapping_mul(1664525).wrapping_add(1013904223);
        self.seed as f32 / 4294967296.
    }
    fn signed(&mut self) -> f32 {
        2. * self.random() - 1.
    }
}

impl Field {
    fn surface(&self, grid: &Grid, p: Vec2) -> Option<f32> {
        let q = ((p - self.origin) / self.dx).round().as_ivec2();
        if q.min_element() < 0 || q.max_element() >= self.side as i32 {
            return None;
        }
        let i = q.y as usize * self.side + q.x as usize;
        let j = grid.column_at(p.x, p.y)?;
        (self.depth[i] > 0.).then(|| grid.column_top(j) + grid.water.depth[j] + self.lip[i])
    }
    pub(super) fn trail(&mut self, grid: &Grid, c: Contact, v: Vec2, vertical: f32) {
        if c.immersion <= WET {
            return;
        }
        let drive = ((v.length() - 0.38).max(0.) + vertical.abs() * 0.39).min(2.65);
        if drive < 0.025 {
            return;
        }
        self.spray.trail += (8. + drive * 95.) / 60.;
        while self.spray.trail >= 1. {
            self.spray.trail -= 1.;
            if self.spray.drops.len() >= 1900 {
                continue;
            }
            let angle =
                v.to_angle() + self.spray.signed().signum() * (0.66 + 0.72 * self.spray.random());
            let axis = Vec2::from_angle(angle);
            let point = c.point + axis * (c.radius + 0.012);
            let Some(h) = self.surface(grid, point) else {
                continue;
            };
            let kick = 0.17 + drive * (0.16 + self.spray.random() * 0.32);
            let u = v * 0.62 + axis * kick;
            let up = 0.12 + self.spray.random() * (0.24 + 0.52 * drive);
            let radius = 0.0018 + 0.0048 * self.spray.random();
            self.spray.drops.push(Drop {
                position: Vec3::new(point.x, h + radius * 0.48, point.y),
                velocity: Vec3::new(u.x, up, u.y),
                radius,
                age: 0.,
            });
        }
    }
    pub(super) fn advance_spray(&mut self, grid: &Grid, dt: f32) {
        let mut drops = std::mem::take(&mut self.spray.drops);
        drops.retain_mut(|d| {
            d.age += dt;
            let drag = (-0.00185 * dt / d.radius).exp();
            let old = d.position.y;
            d.position += dt * (d.velocity - Vec3::Y * (0.5 * 9.81 * dt));
            d.velocity = (d.velocity - Vec3::Y * (9.81 * dt)) * drag;
            let p = d.position.xz();
            let Some(h) = self.surface(grid, p) else {
                return false;
            };
            if d.position.y < h && d.age > 0.024 {
                if d.radius > 0.0039 && d.velocity.y < -0.2 && old >= h - 0.016 {
                    let force =
                        ((d.radius / 0.009).powi(2) * (-d.velocity.y) * 0.28).clamp(0.047, 0.52);
                    self.push(p, 0.028 + d.radius * 3.9, -force, force * 0.82);
                }
                return false;
            }
            d.age <= 1.4
        });
        self.spray.drops = drops;
    }
}
