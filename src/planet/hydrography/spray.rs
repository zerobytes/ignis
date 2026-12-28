//! Short-lived water droplets. Reconstruct recent launches at the simulation
//! tick, so pausing, changing camera or skipping a draw never restarts a burst.
use super::{Obstacle, wakes::fade};
use crate::particles::{Frame, Sample};
use crate::planet::runtime::World;
use crate::procedural_fields::random;
use glam::{Vec3, Vec3Swizzles};

const MAX_SOURCES: usize = 32;
const MAX_DROPS: usize = 768;

impl World {
    pub(crate) fn draw_channel_spray(&self, bodies: &[Obstacle], tick: u64, frame: &mut Frame) {
        let gravity = self.config.document.surface_gravity_mps2 as f32;
        if self.channel_spray_strength <= 0. || gravity <= 0. || bodies.is_empty() {
            return;
        }
        let mut nearby: Vec<_> = bodies
            .iter()
            .filter_map(|b| {
                let distance = b.center.length();
                if distance >= 26. {
                    return None;
                }
                let strength = b.breaking()
                    * b.blockage
                    * fade((b.head - 0.04) / 0.16)
                    * fade((26. - distance) / 11.)
                    * self.channel_spray_strength;
                (strength > 0.015).then_some((distance, b, strength))
            })
            .collect();
        nearby.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
        for (_, b, strength) in nearby.into_iter().take(MAX_SOURCES) {
            let flow = b.current.xz().normalize_or_zero();
            let axis = Vec3::new(flow.x, 0., flow.y);
            let speed = b.current.xz().length().min(6.);
            let head = b.head.min(0.32);
            // On a steep reach each shoulder can sit at a different height.
            // Approximate the receiving surface by its slope along the jet.
            for side in [-1., 1.] {
                let across = Vec3::new(-flow.y, 0., flow.x) * side;
                let origin = b.center + (across * 1.06 - axis * 0.22) * b.radius;
                let Some((surface, depth, _)) = self.current_column(origin) else {
                    continue;
                };
                if depth < 0.04 {
                    continue;
                }
                let Some((downstream, wet, _)) = self.current_column(origin + axis) else {
                    continue;
                };
                if wet < 0.01 {
                    continue;
                }
                let grade = (downstream - surface).clamp(-1., 0.5);
                let seed = b.seed ^ if side < 0. { 0x478f6dca } else { 0xd193af41 };
                let period = 6 + (random(seed) * 6.) as u64;
                let now = tick.saturating_add(seed % period);
                // At most 30 ticks in flight. Offset births independently on
                // each side of each obstacle and vary each packet's impulse.
                for epoch in (now.saturating_sub(30) / period)..=(now / period) {
                    let burst = seed ^ epoch.wrapping_mul(0x9e3779b97f4a7c15);
                    let launch =
                        (2. * gravity * head).sqrt() * (0.55 + 0.58 * random(burst) as f32);
                    let coverage = strength * fade(depth / 0.18);
                    let count = (4. + 7. * b.radius.min(1.5)) as u64;
                    for i in 0..count {
                        if frame.channel_drops >= MAX_DROPS {
                            return;
                        }
                        let pick = |k: u64| random(burst ^ (16 * (i + 1) + k)) as f32;
                        let age = ((now - epoch * period) as f32 - 2.8 * pick(0)) / 60.;
                        if age <= 0. || age >= 0.5 || pick(1) > coverage.max(0.25) {
                            continue;
                        }
                        let up = launch * (0.53 + 0.54 * pick(2));
                        let lift = age * (up - 0.5 * gravity * age);
                        if lift <= 0. {
                            continue;
                        }
                        let along = speed * (0.3 + 0.48 * pick(3));
                        let jet = axis * along + across * ((pick(4) - 0.22) * launch * 0.64);
                        let drift = (jet - b.velocity.clamp_length_max(5.)) * age;
                        let mut point =
                            origin + drift + across * ((pick(5) - 0.5) * b.radius * 0.28);
                        point.y = surface
                            + grade * axis.dot(drift)
                            + lift
                            + 0.46 * head * b.blockage.min(1.) * (1. - fade(age / 0.24));
                        let velocity = jet + Vec3::Y * (up - gravity * age + grade * along);
                        let alpha = 0.74
                            * fade(lift / 0.047)
                            * fade((0.5 - age) / 0.14)
                            * fade(coverage / 0.36);
                        let slot = frame.start_weather();
                        frame.channel_drops += 1;
                        frame.samples.push(Sample {
                            position: point.to_array(),
                            velocity: velocity.to_array(),
                            color: [0.79, 0.9, 0.95, alpha],
                            size: 0.012 + 0.036 * pick(6).powi(2),
                            angle: 0.,
                            aspect: 0.44 + 0.35 * pick(7),
                            softness: 0.55,
                            align_velocity: true,
                            rain_streak: false,
                            snowflake: false,
                            age,
                            material: slot,
                        });
                    }
                }
            }
        }
    }
}
