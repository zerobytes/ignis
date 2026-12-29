//! Metre-scale contact for a travelling hull, using the same two-time-level
//! wave field, impulse brush and GPU samples as footsteps and impacts.
use super::{Field, Waves};
use glam::Vec2;

impl Field {
    pub(crate) fn displacement(&self, point: Vec2) -> f32 {
        if !self.active {
            return 0.;
        }
        let q = (point - self.origin) / self.dx;
        if q.min_element() < 0. || q.max_element() >= (self.side - 1) as f32 {
            return 0.;
        }
        let i = q.y as usize * self.side + q.x as usize;
        let f = q.fract();
        let row = |j: usize| self.lip[j] * (1. - f.x) + self.lip[j + 1] * f.x;
        row(i) * (1. - f.y) + row(i + self.side) * f.y
    }

    pub(crate) fn step_hull(
        &mut self,
        center: Vec2,
        forward: Vec2,
        relative: Vec2,
        gravity: f32,
        gain: f32,
        impacts: [f32; 4],
        depth_at: impl Fn(Vec2) -> f32,
    ) {
        // Independent of the centimetre-scale footprint settings. Broad
        // enough to see both sides of a wake from a trailing camera.
        let settings = Waves {
            resolution: 241,
            cell_m: 0.4,
            damping_per_s: 0.46,
            ..Default::default()
        };
        self.configure(settings);
        let speed = relative.length();
        let emitting = gain > 0. && speed > 0.18;
        let landing = gain > 0. && impacts.iter().any(|&v| v > 0.);
        if !emitting && !self.active && !landing {
            return;
        }
        let start = std::time::Instant::now();
        self.follow(center);
        let n = self.side;
        let decay = 0.9925_f32.powf(settings.damping_per_s / 1.8);
        let radius = self.dx * (n - 3) as f32 * 0.5;
        let first = self.origin - center;
        for z in 0..n {
            for x in 0..n {
                let i = z * n + x;
                let p = first + Vec2::new(x as f32, z as f32) * self.dx;
                let r2 = p.length_squared() / (radius * radius);
                if r2 >= 1. {
                    self.depth[i] = 0.;
                } else if self.depth[i] == 0. {
                    // follow() translates these samples with the two heights.
                    // Zero means newly exposed, negative means cached land.
                    let d = depth_at(p);
                    self.depth[i] = if d > 0.02 { d.min(1.) } else { -1. };
                }
                if self.depth[i] <= 0. {
                    self.height[i] = 0.;
                    self.last[i] = 0.;
                    self.air[i] = 0.;
                    continue;
                }
                let shore = (self.depth[i] / 0.55).min(1.);
                let t = ((r2 - 0.50) * 2.).clamp(0., 1.);
                self.fringe[i] = decay * (1. - t * t * (3. - 2. * t)) * (0.72 + 0.28 * shore);
            }
        }
        if landing {
            for (i, impulse) in impacts.into_iter().enumerate() {
                if impulse == 0. {
                    continue;
                }
                let side = forward.perp() * if i % 2 == 0 { -1. } else { 1. };
                let p = center + forward * if i < 2 { 1.55 } else { -1.55 };
                self.push(p + side * 0.7, 0.95, -impulse * gain, 0.5 * gain);
                self.push(p + side * 1.6, 0.95, impulse * gain, 0.22 * gain);
            }
        }
        if emitting {
            // Push water outwards at the shoulders and draw it back under
            // the keel. Matched impulses avoid pumping up the whole lake.
            let axis = relative / speed;
            let beam = forward.perp();
            let load = gain * ((speed - 0.18) / 9.).clamp(0., 1.);
            for side in [-1., 1.] {
                let outward = beam * side;
                let lateral = outward.dot(axis);
                for (along, scale) in [(1.4, 1.), (-1.45, 0.64)] {
                    let p = center + forward * along;
                    let pulse = load * scale * (0.31 + 0.22 * lateral);
                    self.push(p + outward * 1.02, 1.03, pulse, 0.);
                    self.push(p + outward * 0.16, 1.03, -pulse, 0.);
                }
            }
            // The leading pressure and trailing deficit rotate with slip,
            // including when the boat reverses.
            self.push(center + axis * 2.12, 1.18, 0.38 * load, 0.);
            self.push(center - axis * 1.96, 1.18, -0.38 * load, 0.);
        }
        // Boat-scale gravity waves. Limit c for the fixed 120 Hz stencil.
        self.propagate((gravity * 1.48).sqrt().min(12.));
        self.peak = 0.;
        let mut activity = 0.0_f32;
        for i in 0..n * n {
            if self.depth[i] <= 0. {
                self.lip[i] = 0.;
                continue;
            }
            self.air[i] *= 0.934;
            let y = self.height[i];
            let edge = self.fringe[i] / decay;
            let bound = 0.48 * self.depth[i];
            self.lip[i] = (edge * y / (1. + 3.4 * y.abs())).clamp(-bound, bound);
            self.peak = self.peak.max(self.lip[i].abs());
            activity = activity.max((y - self.last[i]).abs() * 6.);
        }
        self.active = emitting || self.peak.max(activity) > 0.00025;
        if !self.active {
            self.height.fill(0.);
            self.last.fill(0.);
            self.lip.fill(0.);
            self.peak = 0.;
        }
        self.step_us = start.elapsed().as_secs_f64() * 1e6;
    }
}
