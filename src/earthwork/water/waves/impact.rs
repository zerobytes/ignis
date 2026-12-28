//! Port of dxu/wobble-fx realistic-water/docs/waves.js (MIT, see THIRD_PARTY_NOTICES.md).
//! Impulses change the previous sample, never the hydraulic inventory.
use super::Field;
use glam::Vec2;
use std::f32::consts::TAU;

pub(super) const DT: f32 = 1. / 120.;
pub(super) struct Impact {
    point: Vec2,
    power: f32,
    phase: f32,
    age: f32,
    period: f32,
    entry: bool,
}
impl Field {
    fn window(&self, point: Vec2, radius: f32) -> (usize, usize, usize, usize) {
        let center = (point - self.origin) / self.dx;
        let extent = Vec2::splat(radius / self.dx);
        let lo = (center - extent).ceil().max(Vec2::ONE).as_uvec2();
        let hi = (center + extent)
            .floor()
            .min(Vec2::splat((self.side - 2) as f32))
            .as_uvec2();
        (lo.x as usize, hi.x as usize, lo.y as usize, hi.y as usize)
    }

    pub(super) fn push(&mut self, p: Vec2, radius: f32, speed: f32, air: f32) {
        let radius = radius.max(1.75 * self.dx);
        let (x0, x1, z0, z1) = self.window(p, radius);
        for z in z0..=z1 {
            for x in x0..=x1 {
                let i = z * self.side + x;
                let delta = (self.origin - p) + Vec2::new(x as f32, z as f32) * self.dx;
                let u = 1. - delta.length_squared() / radius.powi(2);
                if u > 0. && self.depth[i] > 0. {
                    self.last[i] -= u * u * DT * speed;
                    self.air[i] = (self.air[i] + u * air).min(1.);
                }
            }
        }
    }

    pub(super) fn body_pressure(
        &mut self,
        p: Vec2,
        radius: f32,
        velocity: Vec2,
        vertical: f32,
        entering: bool,
        gain: f32,
    ) {
        if radius < 0.015 {
            return;
        }
        let w = velocity.length().min(2.52);
        let pressure = if entering {
            0.
        } else {
            (-vertical * 0.045).clamp(-0.075, 0.075)
        };
        if w < 0.005 && pressure.abs() < 0.001 {
            return;
        }
        let heading = velocity.to_angle();
        for i in 0..20 {
            let theta = i as f32 * TAU / 20.;
            let c = theta.cos();
            let force = pressure + (0.154 - 0.044 * (w / 1.5).min(1.)) * w * c;
            let air = 0.031 * (w - 0.56).max(0.) * c.abs();
            self.push(
                p + Vec2::from_angle(heading + theta) * radius,
                0.091,
                force * gain,
                air * gain,
            );
        }
    }

    pub(super) fn impact(&mut self, point: Vec2, power: f32, phase: f32, entry: bool) {
        let p = power.clamp(0.16, 1.25);
        if entry {
            self.entry_spray(point, phase, p);
        }
        if self.impacts.len() == 10 {
            self.impacts.remove(0);
        }
        self.impacts.push(Impact {
            point,
            power: p,
            phase,
            entry,
            age: 0.,
            period: if entry { 0.287 } else { 0.24 * p.sqrt() },
        });
        let (count, inner, speed, distance, radius, lift) = if entry {
            (23, 0.311, -1.6, 0.245, 0.109, 0.59)
        } else {
            (14, 0.196 * p, -1.95 * p, 0.127 * p, 0.083 * p, 0.775 * p)
        };
        self.push(point, inner, speed, 0.32);
        for i in 0..count {
            let angle = i as f32 * TAU / count as f32;
            let dir = angle + phase;
            let d = distance + 0.013 * (5. * dir).sin();
            self.push(
                point + Vec2::from_angle(angle) * d,
                radius,
                lift * (1. + 0.21 * (3. * dir).cos() + 0.19 * (7. * dir).sin()),
                0.13,
            );
        }
    }

    pub(super) fn crests(&mut self, dt: f32) {
        let mut impacts = std::mem::take(&mut self.impacts);
        impacts.retain_mut(|a| {
            let prev = a.age;
            a.age += dt;
            let p = a.power;
            let (radius, speed) = if a.entry {
                (0.21, 1.62)
            } else {
                (0.146 * p, 1.95 * p)
            };
            if prev < 0.49 * a.period && a.age >= 0.49 * a.period {
                self.push(a.point, radius, speed, 0.24);
            }
            if a.age >= a.period {
                self.push(a.point, radius, -speed, 0.075);
                return false;
            }
            let t = a.age;
            let life = t / a.period;
            let rise = (std::f32::consts::PI * life.powf(0.73))
                .sin()
                .max(0.)
                .powf(1.48);
            let (r, speed, size) = if a.entry {
                (0.164, 1.18, 0.079)
            } else {
                (0.059 * p, 1.07, 0.065)
            };
            let r0 = r + speed * t;
            let ext = r0 + 0.216;
            let (x0, x1, z0, z1) = self.window(a.point, ext);
            let bell = |x: f32| (-x * x).exp();
            for z in z0..=z1 {
                for x in x0..=x1 {
                    let i = z * self.side + x;
                    let v = (self.origin - a.point) + Vec2::new(x as f32, z as f32) * self.dx;
                    let distance = v.length();
                    if distance > ext || self.depth[i] == 0. {
                        continue;
                    }
                    let theta = v.to_angle();
                    let b = theta + a.phase + 0.067 * (6. * theta + a.phase + life * 3.4).sin();
                    let low = 0.39 * (3. * b).cos() + 0.24 * (5. * theta + a.phase).sin();
                    let high = 0.23 * (9. * b + 0.35 + life * 2.).cos()
                        + 0.16 * (14. * b + 1.21 - life * 2.3).sin()
                        + 0.13 * (23. * b - 0.68 + life * 3.).cos();
                    let d = distance - r0 - (low * 0.028 + high * 0.039) * (t * 19.).min(1.);
                    let width = if d > 0. { 0.074 } else { 0.045 } * (0.81 + life * 0.42);
                    let rim = bell(d / width);
                    let crest = (0.79 + low + 0.88 * high).max(0.06);
                    let trough = bell(distance / (r + 0.45 * t));
                    let jet = if a.entry {
                        0.
                    } else {
                        0.093 * bell((t - 0.167) / 0.046) * bell(distance / 0.058)
                    };
                    self.lip[i] += rise * (size * p * rim * crest - 0.039 * trough * p) + jet;
                    let turbulent =
                        rim * rise * (0.66 + high * 0.77 + 0.18 * (36. * theta + t * 8.).cos());
                    self.air[i] = self.air[i].max(turbulent.min(0.86));
                }
            }
            true
        });
        self.impacts = impacts;
    }
}
