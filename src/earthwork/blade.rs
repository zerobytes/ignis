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

impl Blade {
    pub(crate) fn lip(tool: &Tool, position: Vec3, rotation: glam::Quat) -> Vec3 {
        let Shape::Box {
            centre,
            half_extents: [_, h, depth],
            yaw_degrees,
        } = tool.shape
        else {
            return position;
        };
        let local =
            glam::Quat::from_rotation_y(yaw_degrees.to_radians()) * Vec3::new(0., -h, depth);
        position + rotation * (Vec3::from(centre) + local)
    }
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

    /// Only the material above the crest or the space below the lip
    /// permits flow through the face. The two ends remain open.
    pub(super) fn free_head(&self, grid: &Grid, from: usize, to: usize, head: f32) -> f32 {
        let delta = |i| {
            let (x, z) = grid.centre(i % grid.nx, i / grid.nx);
            Vec2::new(x, z) - self.edge
        };
        let a = delta(from);
        let b = delta(to);
        let da = a.dot(self.forward);
        let db = b.dot(self.forward);
        if (da > 0.) == (db > 0.) {
            return head;
        }
        let s = a.lerp(b, da / (da - db)).dot(self.side);
        if s.abs() > self.half {
            return head;
        }
        let bottom = self.bottom(s);
        let crest = self.floor + s * self.rise + self.height;
        let over = (grid.column_top(from) - crest).max(0.);
        let under = (bottom - grid.column_top(to)).max(0.);
        head.min(over + under)
    }
}

#[derive(Default)]
pub(crate) struct Work {
    pub volume: f32,
    pub mass: f32,
    pub force: Vec3,
    pub pressure: f32,
}

pub(crate) struct BladeMotion {
    pub position: Vec3,
    pub rotation: glam::Quat,
    pub moved: Vec3,
    pub dt: f32,
}

impl Grid {
    pub(crate) fn grade(
        &mut self,
        tool: &Tool,
        blade: Blade,
        materials: &[Material],
        BladeMotion {
            position,
            rotation,
            moved,
            dt,
        }: BladeMotion,
    ) -> Work {
        let mut work = Work::default();
        let Shape::Box {
            half_extents: [half, h, _],
            yaw_degrees,
            ..
        } = tool.shape
        else {
            return work;
        };
        let frame = rotation * glam::Quat::from_rotation_y(yaw_degrees.to_radians());
        let lip = Blade::lip(tool, position, rotation);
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
        // A lowering edge also displaces soil, even with stationary tracks.
        if advance.max(-moved.y) <= tool.min_speed * dt || advance.abs() > 8. * cell {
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
            // First column entirely on the forward side of the cutting
            // plane (allow for rounding onto either axis of the grid).
            let reach = cell * (0.5 * forward.abs().element_sum() + 0.001);
            let front = edge + side * s + forward * reach;
            let Some(to) = self.column_at(front.x, front.y) else {
                continue;
            };
            cuts.push((i, to, front, floor));
        }
        let effort = if tool.power_assist {
            resistance
        } else {
            resistance.min(blade.max_force_n)
        };
        work.pressure = effort / face_area.max(0.001) * 0.001;
        let fraction = if tool.power_assist {
            1.
        } else {
            if advance > 0. {
                work.force = -Vec3::new(forward.x, 0., forward.y) * effort;
            }
            blade.max_force_n / resistance.max(blade.max_force_n)
        };
        for (i, to, front, floor) in cuts {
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
                let material = &materials[k];
                work.mass += v * material.density;
                // Move the entire slice along the face normal. Share the
                // excess with the next row when this one would be too steep.
                // Never send earth directly to an end. Only neighbour-to-
                // neighbour settling can build the banks beside the blade.
                let slope = material.repose_degrees.min(89.9).to_radians().tan();
                let mut height = v / area;
                let mut receiver = to;
                let mut p = front;
                // Bound the pressure zone to one blade height. Further
                // travel down a slope belongs to the budgeted settling pass.
                let stride = cell / forward.abs().max_element();
                let reach = (2. * h).max(stride);
                let mut run = 0.;
                loop {
                    let here = self.column_top(receiver);
                    // Step along the dominant axis so adjacent deposits are
                    // distinct even for a blade at 45 degrees to the grid.
                    p += forward * stride;
                    run += stride;
                    let next = if run <= reach {
                        self.column_at(p.x, p.y)
                    } else {
                        None
                    };
                    let carry = next.filter(|&n| n != receiver).map_or(0., |n| {
                        let excess = here + height - self.column_top(n) - slope * stride;
                        (0.5 * excess).clamp(0., height)
                    });
                    if height > carry {
                        self.columns[receiver].add(k as u8, height - carry);
                        self.moisture[receiver] = self.moisture[receiver].max(self.moisture[i]);
                        self.touch(receiver);
                        self.wake_around(receiver);
                    }
                    if carry <= 0. {
                        break;
                    }
                    receiver = next.expect("carried soil has a receiving column");
                    height = carry;
                }
            }
        }
        work
    }
}
