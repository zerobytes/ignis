//! A moving, finite retaining wall. The wedge is ordinary stratified terrain,
//! so tracks, water, following tools and saves see the same stock.
use super::*;

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Blade {
    /// Optional world height stop for grade control.
    pub grade_y: Option<f32>,
    /// Available drawbar effort. Limits the depth worked under overload.
    pub max_force_n: f32,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct Fence {
    edge: Vec2,
    forward: Vec2,
    side: Vec2,
    half: f32,
    floor: f32,
    rise: f32,
    grade: f32,
    height: f32,
}

impl Fence {
    fn bottom(&self, offset: f32) -> f32 {
        (self.floor + offset * self.rise).max(self.grade)
    }

    pub(super) fn blocks(&self, grid: &Grid, from: usize, to: usize) -> bool {
        let delta = |i| {
            let (x, z) = grid.centre(i % grid.nx, i / grid.nx);
            Vec2::new(x, z) - self.edge
        };
        let a = delta(from);
        let b = delta(to);
        let da = a.dot(self.forward);
        let db = b.dot(self.forward);
        if (da > 0.) == (db > 0.) {
            return false;
        }
        let s = a.lerp(b, da / (da - db)).dot(self.side);
        // Leave a gap under a lifted blade. An overfull wedge can also
        // overtop the lip instead of being retained by an infinite wall.
        let base = self.bottom(s);
        let high = grid.column_top(from);
        s.abs() <= self.half
            && high > base
            && high <= self.floor + s * self.rise + self.height
            && grid.column_top(to) + 0.1 * grid.cell >= base
    }
}

#[derive(Default)]
pub(crate) struct Work {
    pub volume: f32,
    pub mass: f32,
    pub force: Vec3,
    pub pressure: f32,
}

impl Grid {
    pub(crate) fn grade(
        &mut self,
        tool: &Tool,
        blade: Blade,
        materials: &[Material],
        position: Vec3,
        rotation: glam::Quat,
        moved: Vec3,
        dt: f32,
    ) -> Work {
        let mut work = Work::default();
        let Shape::Box {
            centre,
            half_extents: [half, h, depth],
            yaw_degrees,
        } = tool.shape
        else {
            return work;
        };
        let frame = rotation * glam::Quat::from_rotation_y(yaw_degrees.to_radians());
        let lip = position + rotation * Vec3::from(centre) + frame * Vec3::new(0., -h, depth);
        let span = frame * Vec3::X;
        let flat = Vec2::new(span.x, span.z);
        if flat.length() < 0.1 || (frame * Vec3::Y).y <= 0. {
            return work;
        }
        let side = flat.normalize();
        let forward = side.perp();
        let edge = Vec2::new(lip.x, lip.z);
        let half = half * flat.length();
        let cell = self.cell;
        let area = cell * cell;
        let advance = Vec2::new(moved.x, moved.z).dot(forward);
        let fence = Fence {
            edge,
            forward,
            side,
            half,
            floor: lip.y,
            rise: span.y / flat.length(),
            grade: blade.grade_y.unwrap_or(f32::NEG_INFINITY),
            height: 2. * h * (frame * Vec3::Y).y,
        };
        self.blades.push(fence);
        if advance <= tool.min_speed * dt || advance > 8. * cell {
            return work;
        }
        let sweep = advance.clamp(0., 8. * cell).max(cell);
        let reach = side.abs() * half + forward.abs() * sweep;
        let mut cuts = Vec::new();
        let mut resistance = 0.;
        let mut face_area = 0.;
        for (i, x, z) in self.columns_in(edge - reach, edge + reach) {
            let p = Vec2::new(x, z);
            let s = (p - edge).dot(side);
            let d = (p - edge).dot(forward);
            if s < -half || s >= half || d > cell || d <= -sweep {
                continue;
            }
            let floor = fence.bottom(s);
            let bite = self.column_top(i) - floor;
            if bite <= 1e-5 {
                continue;
            }

            let Some(top) = self.columns[i].layers().last() else {
                continue;
            };
            let m = &materials[top.material as usize];
            if d > 0. {
                // Estimate virgin depth one blade height ahead. The existing
                // wedge costs sliding friction rather than repeated cutting.
                let ahead = p + forward * (2. * h).max(cell);
                let cut = self
                    .column_at(ahead.x, ahead.y)
                    .map_or(bite, |n| (self.column_top(n) - floor).clamp(0., bite));
                let pile = bite - cut;
                face_area += cell * bite;
                resistance += cell
                    * (resistance_pa(m) * cut
                        + 0.5 * m.density * 9.81 * pile * pile * m.friction.unwrap_or(0.8));
                continue;
            }
            if m.hardness > tool.strength {
                continue;
            }
            // Follow the normal to the face and let the wedge escape toward
            // the nearest end as its head exceeds the bank's stable slope.
            let front = edge + side * s + forward * (1.35 * cell);
            let Some(to) = self.column_at(front.x, front.y) else {
                continue;
            };
            let sign = if s < 0. { -1. } else { 1. };
            let end = edge + side * (sign * (half + 1.5 * cell)) + forward * (0.5 * cell);
            let bank = self.column_at(end.x, end.y).unwrap_or(to);
            let slope = m.repose_degrees.min(89.9).to_radians().tan();
            let head =
                (self.column_top(i) - self.column_top(bank) - slope * (half - s.abs())).max(0.);
            // The passive pressure rises sharply as the wedge approaches
            // the rim. Excess above the safe fill also escapes sideways,
            // provided the adjacent bank is low enough to receive it.
            let freeboard = (lip.y + s * fence.rise + fence.height - floor).max(cell);
            let surcharge = (bite - 0.70 * freeboard).max(0.);
            let side_drop = (self.column_top(i) - self.column_top(bank)).max(0.);
            let overflow = surcharge.min(side_drop) / bite;
            let flow = (head / (head + cell + 0.5 * h)).max(overflow);
            // Spread the wedge along its direction of travel and the spill
            // along a short fan outside the end. Fold missing samples back
            // onto the valid receiver at the boundary of the site.
            let sample = |p: Vec2, fallback| self.column_at(p.x, p.y).unwrap_or(fallback);
            let toe = sample(front + forward * cell, to);
            let outer = end + side * (sign * cell);
            let fan = [
                bank,
                sample(end - forward * cell, bank),
                sample(end + forward * cell, bank),
                sample(outer, bank),
            ];
            cuts.push((i, to, toe, fan, floor, flow));
        }
        let effort = resistance.min(blade.max_force_n);
        work.pressure = effort / face_area.max(0.001) * 0.001;
        work.force = -Vec3::new(forward.x, 0., forward.y) * effort;
        let fraction = blade.max_force_n / resistance.max(blade.max_force_n);
        for (i, to, toe, fan, floor, flow) in cuts {
            let mut cut = [0.; MAX_MATERIALS];
            let room = (self.column_top(i) - floor) * area * fraction;
            let volume = self.cut_column_up_to(i, floor, tool.strength, materials, &mut cut, room);
            if volume <= 0. {
                continue;
            }
            work.volume += volume;
            for (k, &v) in cut[..materials.len()].iter().enumerate() {
                if v <= 0. {
                    continue;
                }
                work.mass += v * materials[k].density;
                let spill = v * flow;
                let wedge = v - spill;
                for (n, amount) in [
                    (to, wedge * 0.75),
                    (toe, wedge * 0.25),
                    (fan[0], spill * 0.375),
                    (fan[1], spill * 0.25),
                    (fan[2], spill * 0.25),
                    (fan[3], spill * 0.125),
                ] {
                    if amount <= 0. {
                        continue;
                    }
                    self.columns[n].add(k as u8, amount / area);
                    self.moisture[n] = self.moisture[n].max(self.moisture[i]);
                    self.touch(n);
                    self.wake_around(n);
                }
            }
        }
        work
    }
}
