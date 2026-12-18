//! Loose grains in the simulation: the solid shapes and ground they meet,
//! their push on the bodies that hold them, and their return to the columns
//! (soil) or the water (water) once they come to rest.
use super::*;
use crate::earthwork::loose::{self as l, Contact, Kind, Surroundings};
use glam::Vec3;
use rapier3d::parry::bounding_volume::Aabb;

/// A collider near the grains, as it stands this tick.
struct Solid {
    iso: Isometry<f32>,
    shape: SharedShape,
    aabb: Aabb,
    /// Index into the moving bodies that take reactions.
    body: Option<u32>,
    linvel: Vec3,
    angvel: Vec3,
    com: Vec3,
    friction: f32,
}

struct World<'a> {
    solids: Vec<Solid>,
    grids: &'a [Grid],
}

impl Surroundings for World<'_> {
    fn contact(&self, p: Vec3, radius: f32) -> Option<Contact> {
        let mut best: Option<Contact> = None;
        let point = point![p.x, p.y, p.z];
        for s in &self.solids {
            if p.x < s.aabb.mins.x - radius
                || p.y < s.aabb.mins.y - radius
                || p.z < s.aabb.mins.z - radius
                || p.x > s.aabb.maxs.x + radius
                || p.y > s.aabb.maxs.y + radius
                || p.z > s.aabb.maxs.z + radius
            {
                continue;
            }
            let proj = s.shape.project_point(&s.iso, &point, true);
            let q = Vec3::new(proj.point.x, proj.point.y, proj.point.z);
            let e = p - q;
            let dist = e.length();
            let (normal, depth) = if proj.is_inside {
                // The centre is inside: out through the nearest face.
                if dist < 1e-6 {
                    continue;
                }
                (-e / dist, dist + radius)
            } else if dist < radius && dist > 1e-6 {
                (e / dist, radius - dist)
            } else {
                continue;
            };
            if best.is_none_or(|b| depth > b.depth) {
                best = Some(Contact {
                    normal,
                    depth,
                    velocity: s.linvel + s.angvel.cross(p - s.com),
                    friction: s.friction,
                    body: s.body,
                });
            }
        }
        best
    }

    fn ground(&self, x: f32, z: f32) -> Option<(f32, f32)> {
        let p = Vec3::new(x, 0., z);
        let g = self.grids.iter().find(|g| g.contains(p))?;
        let ground = g.height_at(x, z)?;
        let top = e::water::at(g, p).map_or(ground, |(top, _, _)| top);
        Some((ground, top))
    }
}

fn v3(v: &Vector<f32>) -> Vec3 {
    Vec3::new(v.x, v.y, v.z)
}

pub(super) struct Drop {
    p: Vec3,
    v: Vec3,
    age: f32,
}

impl Simulation {
    /// Moves the grains one tick, pushes the bodies that hold them and
    /// settles the ones at rest back into the ground or the water.
    pub(super) fn step_loose(&mut self) {
        let Some(settings) = self.earthwork.document.loose else {
            return;
        };
        let dt = crate::physics::FIXED_DT;
        let grids = &self.earthwork.grids;
        self.earthwork.spray.retain_mut(|drop| {
            drop.age += dt;
            drop.v.y -= 9.81 * dt;
            drop.p += drop.v * dt;
            drop.age < 0.55
                && grids.iter().any(|grid| {
                    grid.column_at(drop.p.x, drop.p.z)
                        .is_some_and(|i| grid.column_top(i) + grid.water_depth(i) < drop.p.y)
                })
        });
        // Ground moisture, twice a second.
        const SOAK_TICKS: u64 = 30;
        if self.tick.is_multiple_of(SOAK_TICKS) {
            for grid in &mut self.earthwork.grids {
                l::soak(
                    grid,
                    &settings,
                    SOAK_TICKS as f32 * crate::physics::FIXED_DT,
                );
            }
        }
        if self.earthwork.grains.is_empty() {
            self.earthwork.loose_reactions = 0;
            return;
        }
        for offset in &mut self.earthwork.grains.entry {
            *offset *= 0.79;
        }
        let r = settings.radius;
        let grains = &self.earthwork.grains;
        let (lo, hi) = grains.x.iter().fold(
            (Vec3::splat(f32::MAX), Vec3::splat(f32::MIN)),
            |(lo, hi), &p| (lo.min(p), hi.max(p)),
        );
        // Room for a tick of travel.
        let (lo, hi) = (lo - Vec3::splat(r + 1.), hi + Vec3::splat(r + 1.));
        let ground_body = self.earthwork.body;
        let query = self.broad.as_query_pipeline(
            self.narrow.query_dispatcher(),
            &self.bodies,
            &self.colliders,
            QueryFilter::default().exclude_sensors(),
        );
        let mut moving: Vec<RigidBodyHandle> = Vec::new();
        let mut solids = Vec::new();
        for (_, c) in query.intersect_aabb_conservative(Aabb::new(
            point![lo.x, lo.y, lo.z],
            point![hi.x, hi.y, hi.z],
        )) {
            if !c.is_enabled() || c.parent().is_some_and(|b| Some(b) == ground_body) {
                continue;
            }
            let parent = c.parent().and_then(|h| self.bodies.get(h).map(|b| (h, b)));
            let (body, linvel, angvel, com) = match parent {
                Some((h, b)) if b.is_dynamic() || b.is_kinematic() => {
                    let index = moving.iter().position(|&m| m == h).unwrap_or_else(|| {
                        moving.push(h);
                        moving.len() - 1
                    });
                    (
                        b.is_dynamic().then_some(index as u32),
                        v3(b.linvel()),
                        v3(b.angvel()),
                        v3(&b.center_of_mass().coords),
                    )
                }
                _ => (None, Vec3::ZERO, Vec3::ZERO, Vec3::ZERO),
            };
            solids.push(Solid {
                iso: *c.position(),
                shape: c.shared_shape().clone(),
                aabb: c.compute_aabb(),
                body,
                linvel,
                angvel,
                com,
                friction: c.friction(),
            });
        }
        let document = self.earthwork.document.clone();
        let kinds: Vec<Kind> = document
            .materials
            .iter()
            .map(|m| Kind {
                density: m.density,
                cohesion: m.cohesion.unwrap_or(0.),
                friction: m.repose_degrees.min(89.).to_radians().tan(),
            })
            .collect();
        let medium = document.simulated_water().map(|w| w.medium.density);
        let water = Kind {
            density: medium.unwrap_or(1000.),
            cohesion: 0.,
            friction: 0.,
        };
        let world = World {
            solids,
            grids: &self.earthwork.grids,
        };
        let gravity = Vec3::new(0., -9.81, 0.);
        // Use the incoming speed, before contact removes the normal component.
        let incoming = self
            .earthwork
            .grains
            .kind
            .contains(&l::WATER)
            .then(|| self.earthwork.grains.v.clone());
        let reactions = l::step(
            &mut self.earthwork.grains,
            &settings,
            &kinds,
            water,
            gravity,
            &world,
            crate::physics::FIXED_DT,
        );
        drop(world);
        self.earthwork.loose_reactions = reactions.len();
        for re in reactions {
            if let Some(b) = self.bodies.get_mut(moving[re.body as usize]) {
                b.apply_impulse_at_point(
                    vector![re.impulse.x, re.impulse.y, re.impulse.z],
                    point![re.point.x, re.point.y, re.point.z],
                    true,
                );
            }
        }
        // Grains in a grain tool's hollow are its load.
        let hollows: Vec<(Vec3, glam::Quat, Vec3)> = document
            .tools
            .iter()
            .filter(|t| t.grains)
            .filter_map(|t| {
                let (position, rotation) = self.tool_pose(&t.body)?;
                let (centre, half, yaw) = hollow(&t.shape)?;
                let turn = rotation * glam::Quat::from_rotation_y(yaw.to_radians());
                let lift = 0.5 * heap(half);
                Some((
                    position + rotation * centre + turn * Vec3::new(0., lift, 0.),
                    turn.inverse(),
                    half + Vec3::new(r, r + lift, r),
                ))
            })
            .collect();
        if !hollows.is_empty() {
            let g = &mut self.earthwork.grains;
            for i in 0..g.len() {
                if hollows
                    .iter()
                    .any(|(c, back, half)| (*back * (g.x[i] - *c)).abs().cmple(*half).all())
                {
                    g.flags[i] |= l::HELD;
                }
            }
        }
        self.settle_grains(&settings, incoming.as_deref());
    }

    /// Grains back into the sites: water as soon as it reaches the ground or
    /// the water, soil after resting on the ground (not in a body) long
    /// enough. Grains that leave every site are lost.
    fn settle_grains(&mut self, settings: &l::Loose, incoming: Option<&[Vec3]>) {
        let settle_ticks = (settings.settle_seconds * 60.).round() as u16;
        let volume = settings.grain_volume();
        let has_water = self.earthwork.document.simulated_water().is_some();
        let g = &mut self.earthwork.grains;
        let grids = &mut self.earthwork.grids;
        let mut gone = vec![false; g.len()];
        let mut settled = 0;
        let mut water_back = 0.;
        for (i, gone) in gone.iter_mut().enumerate() {
            let p = g.x[i];
            let Some(site) = grids.iter().position(|s| s.contains(p)) else {
                // Off every site, below it: lost.
                *gone = p.y < -1000.;
                continue;
            };
            let f = g.flags[i];
            let held = f & l::HELD != 0;
            if g.kind[i] == l::WATER {
                if !held && f & (l::TOUCHED_GROUND | l::IN_WATER) != 0 {
                    let velocity = incoming.map_or(g.v[i], |v| v[i]);
                    let grid = &mut grids[site];
                    let amount = e::water::pour_mix(grid, p.x, p.z, 0., volume, g.parcel(i));
                    water_back += amount;
                    if let Some(c) = grid.column_at(p.x, p.z) {
                        e::water::impact(grid, c, velocity, amount);
                        let speed = (-velocity.y).clamp(0., 9.);
                        if speed > 1.6 && self.earthwork.spray.len() < 192 {
                            for j in 0..3 {
                                let (x, z) = ((i * 3 + j) as f32 * 2.39996).sin_cos();
                                let v = Vec3::new(x, 1. + 0.3 * z, z) * speed * 0.24
                                    + Vec3::new(velocity.x, 0., velocity.z) * 0.25;
                                let p = Vec3::new(
                                    p.x,
                                    grid.column_top(c) + grid.water_depth(c) + 0.04,
                                    p.z,
                                );
                                self.earthwork.spray.push(Drop { p, v, age: 0. });
                            }
                        }
                    }
                    *gone = true;
                }
                continue;
            }
            // At rest on the ground or on other grains (a pile), not in a load.
            let resting = !held && g.v[i].length() < settings.rest_speed;
            g.rest[i] = if resting {
                g.rest[i].saturating_add(1)
            } else {
                0
            };
            if g.rest[i] >= settle_ticks.max(1) {
                *gone = grids[site].deposit(p.x, p.z, g.kind[i] as u8, volume, g.moisture[i]);
                // The water in its pores runs out where it lands.
                if *gone && g.pore[i] > 0. && has_water {
                    water_back +=
                        e::water::pour_mix(&mut grids[site], p.x, p.z, 0., g.pore[i], g.parcel(i));
                }
            }
        }
        for &x in &gone {
            settled += x as u64;
        }
        g.settled_total += settled;
        g.remove(&gone);
        self.earthwork.loose_water_returned += water_back as f64;
    }

    /// A grain tool: cuts the ground its body presses into, down to the
    /// body's underside, and fills its hollow with what it cut, as grains
    /// from the bottom of the hollow up; under water the hollow's free room
    /// fills with water grains.
    pub(super) fn work_grain_tool(
        &mut self,
        t: usize,
        handle: RigidBodyHandle,
        force: f32,
        position: Vec3,
        rotation: glam::Quat,
    ) {
        let Some(settings) = self.earthwork.document.loose else {
            return;
        };
        let document = self.earthwork.document.clone();
        let def = &document.tools[t];
        let Some((centre, half, yaw)) = hollow(&def.shape) else {
            return;
        };
        let turn = rotation * glam::Quat::from_rotation_y(yaw.to_radians());
        let hollow_centre = position + rotation * centre;
        let Some(site) = self
            .earthwork
            .grids
            .iter()
            .position(|g| g.contains(hollow_centre))
        else {
            return;
        };
        let Some(body) = self.bodies.get(handle) else {
            return;
        };
        let r = settings.radius;
        let volume = settings.grain_volume();
        // Places in the hollow free of soil, lowest (in the hollow's frame)
        // first, with the water grains in each: soil cut under water
        // pushes the water out of the hollow.
        let near: Vec<(usize, Vec3, bool)> = {
            let g = &self.earthwork.grains;
            let reach = half.length() + heap(half) + 2. * r;
            (0..g.len())
                .filter(|&i| g.x[i].distance(hollow_centre) < reach)
                .map(|i| (i, g.x[i], g.kind[i] == l::WATER))
                .collect()
        };
        // Count the physical contents as well as the carried fractions.
        let back = turn.inverse();
        let inside_load = |p: Vec3| {
            let local = back * (p - hollow_centre);
            local.y >= -half.y - r
                && local.y <= half.y + heap(half) + r
                && local.x.abs() <= half.x + r
                && local.z.abs() <= half.z + r
        };
        let soil_count = near
            .iter()
            .filter(|(_, p, water)| !*water && inside_load(*p))
            .count();
        let water_load: Vec<_> = near
            .iter()
            .filter(|(_, p, water)| *water && inside_load(*p))
            .map(|&(i, p, _)| (i, self.earthwork.grids[site].contains(p)))
            .collect();
        let water_count = water_load.len();
        let mut free: Vec<(f32, Vec3, Vec<usize>)> = Vec::new();
        let n = (half / r).floor().max(Vec3::ONE);
        // Above the rim, a heap narrowing as it rises (held there by its
        // own friction only).
        let rows = n.y as i32 + (heap(half) / (2. * r)).floor() as i32;
        for k in 0..n.z as i32 {
            for j in 0..rows {
                for i in 0..n.x as i32 {
                    let local = Vec3::new(
                        -half.x + r * (1 + 2 * i) as f32,
                        -half.y + r * (1 + 2 * j) as f32,
                        -half.z + r * (1 + 2 * k) as f32,
                    );
                    let above = (local.y - half.y).max(0.);
                    let reach = Vec3::new(
                        half.x - 1.2 * above,
                        half.y + heap(half),
                        half.z - 1.2 * above,
                    );
                    if local.abs().cmpgt(reach).any() {
                        continue;
                    }
                    let p = hollow_centre + turn * local;
                    let mut water = Vec::new();
                    let mut soil = false;
                    for (i, q, wet) in &near {
                        if q.distance_squared(p) <= (1.7 * r).powi(2) {
                            if *wet && self.earthwork.grids[site].contains(*q) {
                                water.push(*i);
                            } else {
                                soil = true;
                            }
                        }
                    }
                    if !soil {
                        free.push((local.y, p, water));
                    }
                }
            }
        }
        free.sort_by(|a, b| a.0.total_cmp(&b.0));
        // With an edge, what is cut enters at the edge, moving with it.
        let (linvel, angvel, com) = (
            glam::Vec3::from(body.linvel().data.0[0]),
            glam::Vec3::from(body.angvel().data.0[0]),
            glam::Vec3::from(body.center_of_mass().coords.data.0[0]),
        );
        let velocity_at = |p: Vec3| linvel + angvel.cross(p - com);
        let upright = (turn * Vec3::Y).y > 0.;
        let edge = def.edge.map(|ed| {
            let s = position + rotation * Vec3::from(ed.start);
            let e = position + rotation * Vec3::from(ed.end);
            let inward = (rotation * Vec3::from(ed.inward)).normalize();
            // How fast the edge advances into the ground (against inward).
            let advance = -velocity_at(0.5 * (s + e)).dot(inward);
            (s, e, inward, advance)
        });
        // Through an edge, soil fills the hollow's free places nearest the
        // edge first, and flows in from there.
        let mut lip = Vec::new();
        if let Some((s, e, _, _)) = edge {
            let span = e - s;
            let distance = |p: Vec3| {
                let t = ((p - s).dot(span) / span.length_squared()).clamp(0., 1.);
                p.distance(s + span * t)
            };
            lip = free.clone();
            for place in &mut lip {
                place.0 = distance(place.1);
            }
            // Don't fill a distant, isolated pocket through packed soil.
            lip.retain(|p| p.0 <= 7. * r);
            lip.sort_by(|a, b| a.0.total_cmp(&b.0));
            // Admit at most one row per step, even in an empty hollow.
            lip.truncate((span.length() / (2. * r)).ceil() as usize);
        }
        // The ground the body presses into: per column, its underside.
        let colliders: Vec<(Isometry<f32>, SharedShape)> = body
            .colliders()
            .iter()
            .filter_map(|&c| self.colliders.get(c))
            .map(|c| (*c.position(), c.shared_shape().clone()))
            .collect();
        let mut lo = Vec3::splat(f32::MAX);
        let mut hi = Vec3::splat(f32::MIN);
        for (iso, shape) in &colliders {
            let a = shape.compute_aabb(iso);
            lo = lo.min(Vec3::new(a.mins.x, a.mins.y, a.mins.z));
            hi = hi.max(Vec3::new(a.maxs.x, a.maxs.y, a.maxs.z));
        }
        let grid = &self.earthwork.grids[site];
        let mut pressed = Vec::new();
        let margin = glam::Vec2::splat(grid.cell);
        for (index, x, z) in grid.columns_in(
            glam::Vec2::new(lo.x, lo.z) - margin,
            glam::Vec2::new(hi.x, hi.z) + margin,
        ) {
            // The body's lowest point within a column of the column's
            // centre: the ground is a surface through column centres, so a
            // lip between them bears on both, and the columns around the
            // footprint must come down with it for the body to sink.
            let reach = grid.cell;
            let under = [
                (0., 0.),
                (-1., -1.),
                (1., -1.),
                (-1., 1.),
                (1., 1.),
                (-1., 0.),
                (1., 0.),
                (0., -1.),
                (0., 1.),
            ]
            .iter()
            .map(|(dx, dz)| {
                let ray = Ray::new(
                    point![x + dx * reach, lo.y - 1., z + dz * reach],
                    vector![0., 1., 0.],
                );
                colliders
                    .iter()
                    .filter_map(|(iso, shape)| shape.cast_ray(iso, &ray, hi.y - lo.y + 2., true))
                    .fold(f32::MAX, f32::min)
            })
            .fold(f32::MAX, f32::min);
            if under < f32::MAX {
                // Where the underside rests on the ground (or in it), the
                // tool bites a little below it each tick: the body sinks as
                // fast as it is pushed.
                let floor = lo.y - 1. + under;
                if grid.column_top(index) > floor - BITE {
                    pressed.push((index, floor - BITE));
                }
            }
        }
        // Power assist supplies the cutting pressure at the contacted columns.
        let area = (4. * half.x * half.z).max(1e-4);
        let pressure = force / area;
        self.earthwork.tools[t].pressure_kpa = pressure / 1000.;
        let top = grid
            .top_material(hollow_centre.x, hollow_centre.z)
            .map_or(100e3, |m| e::resistance_pa(&document.materials[m as usize]));
        if !def.power_assist && pressure < top {
            pressed.clear();
        }
        // The slice the edge swept this tick, down to the edge.
        if let Some((s, e, _, advance)) = edge
            && advance > 0.02
        {
            let step = velocity_at(0.5 * (s + e)) * crate::physics::FIXED_DT;
            let quad = [s - step, e - step, e, s].map(|p| glam::Vec2::new(p.x, p.z));
            let lo2 = quad.iter().fold(glam::Vec2::MAX, |a, b| a.min(*b));
            let hi2 = quad.iter().fold(glam::Vec2::MIN, |a, b| a.max(*b));
            let span = glam::Vec2::new(e.x - s.x, e.z - s.z);
            for (index, x, z) in grid.columns_in(lo2 - margin * 0.5, hi2 + margin * 0.5) {
                let q = glam::Vec2::new(x, z);
                if !inside(&quad, q) {
                    continue;
                }
                let t = ((q - glam::Vec2::new(s.x, s.z)).dot(span)
                    / span.length_squared().max(1e-6))
                .clamp(0., 1.);
                let floor = s.y + (e.y - s.y) * t;
                if grid.column_top(index) > floor {
                    pressed.push((index, floor));
                }
            }
        }
        // A tool with an edge fills through it, and only right way up.
        if edge.is_some() && !upright {
            pressed.clear();
        }
        let mut spawned = 0;
        let mut displaced_count = 0;
        let places = if edge.is_some() { lip } else { free.clone() };
        if !pressed.is_empty() && !places.is_empty() {
            let state = &mut self.earthwork.tools[t];
            let slots = places
                .len()
                .min((settings.capacity as usize).saturating_sub(self.earthwork.grains.len()));
            // Water across a site boundary has no local return column.
            let fixed = soil_count + water_load.iter().filter(|(_, local)| !local).count();
            let room = (slots as f32 * volume).min(def.capacity_m3 - fixed as f32 * volume)
                - state.load.iter().sum::<f32>();
            let grid = &mut self.earthwork.grids[site];
            let mut total = 0.;
            let mut work = 0.;
            // Charge each source column for its own pore water. A fraction
            // retains its water and moisture even across ticks and sites.
            for (index, floor) in pressed {
                if total >= room {
                    break;
                }
                let mut cut = [0.; e::MAX_MATERIALS];
                let v = grid.cut_column_up_to(
                    index,
                    floor,
                    def.strength,
                    &document.materials,
                    &mut cut,
                    room - total,
                );
                if v <= 0. {
                    continue;
                }
                total += v;
                let wet = grid.moisture[index];
                let fractions = grid.water.fractions(index);
                let water = grid.take_water(index, v * wet * settings.pore_water);
                for (m, &amount) in cut[..state.load.len()].iter().enumerate() {
                    if amount <= 0. {
                        continue;
                    }
                    state.load[m] += amount;
                    state.wet[m].moisture_volume += wet * amount;
                    let pore = water * (amount / v);
                    state.wet[m].pore += pore;
                    if pore > 0. {
                        for (part, f) in state.wet[m].liquids.iter_mut().zip(fractions) {
                            *part += pore * f;
                        }
                    }
                    work += e::resistance_pa(&document.materials[m]) * amount;
                }
            }
            let edge_mode = edge.is_some();
            let mut places = places.into_iter();
            let mut displaced = vec![false; self.earthwork.grains.len()];
            for m in 0..state.load.len() {
                while state.load[m] >= volume && spawned < slots {
                    let Some((_, p, water)) = places.next() else {
                        break;
                    };
                    let fraction = volume / state.load[m];
                    let wet = &mut state.wet[m];
                    let moisture = (wet.moisture_volume / state.load[m]).clamp(0., 1.);
                    let pore = wet.pore * fraction;
                    wet.moisture_volume *= 1. - fraction;
                    wet.pore -= pore;
                    let parcel = wet.liquids.map(|v| v * fraction);
                    for (held, taken) in wet.liquids.iter_mut().zip(parcel) {
                        *held -= taken;
                    }
                    state.load[m] -= volume;
                    for w in water {
                        if !displaced[w] {
                            displaced_count += usize::from(inside_load(self.earthwork.grains.x[w]));
                            displaced[w] = true;
                        }
                    }
                    // Through an edge, soil enters at the edge's speed.
                    let v = match edge {
                        Some((_, _, inward, advance)) => {
                            velocity_at(p) + inward * advance.max(ENTRY_SPEED)
                        }
                        None => Vec3::ZERO,
                    };
                    self.earthwork.grains.push(p, v, m as u16, moisture, pore);
                    self.earthwork.grains.carry_liquids(parcel);
                    if let Some((a, b, _, _)) = edge {
                        let t = ((p - a).dot(b - a) / (b - a).length_squared()).clamp(0., 1.);
                        *self.earthwork.grains.entry.last_mut().unwrap() = a.lerp(b, t) - p;
                    }
                    spawned += 1;
                }
            }
            if edge_mode {
                // The hollow's lattice no longer knows where soil went.
                if spawned > 0 {
                    free.clear();
                }
            } else {
                free = places.collect();
            }
            // A rated capacity can be smaller than the hollow. Even a
            // fraction of soil entering an empty slot may displace water.
            if total > 0. {
                let remaining = def.capacity_m3 - state.load.iter().sum::<f32>();
                for (i, local) in water_load {
                    let occupied = soil_count + spawned + water_count - displaced_count;
                    if occupied as f32 * volume <= remaining {
                        break;
                    }
                    if local && !displaced[i] {
                        displaced[i] = true;
                        displaced_count += 1;
                    }
                }
            }
            // Displaced water goes back to the sites' water where it was.
            if displaced.contains(&true) {
                displaced.resize(self.earthwork.grains.len(), false);
                let grid = &mut self.earthwork.grids[site];
                for (i, _) in displaced.iter().enumerate().filter(|d| *d.1) {
                    let p = self.earthwork.grains.x[i];
                    e::water::pour_mix(grid, p.x, p.z, 0., volume, self.earthwork.grains.parcel(i));
                }
                self.earthwork.grains.remove(&displaced);
                self.earthwork.loose_water_returned +=
                    volume as f64 * displaced.iter().filter(|d| **d).count() as f64;
            }
            if total > 0. {
                self.earthwork.tools_worked += 1;
            }
            // The work of cutting slows the body, as for a contact tool.
            if let Some(body) = self.bodies.get_mut(handle) {
                let velocity = body.linvel();
                let speed = velocity.norm();
                if !def.power_assist && work > 0. && speed > 1e-4 {
                    let impulse = (work / speed).min(body.mass() * speed);
                    body.apply_impulse(-velocity * (impulse / speed), true);
                    self.earthwork.tools[t].resisting_n += 0.1 * impulse / crate::physics::FIXED_DT;
                }
            }
        }
        // Under water, the hollow's free room fills with water.
        let grid = &mut self.earthwork.grids[site];
        let remaining = def.capacity_m3 - self.earthwork.tools[t].load.iter().sum::<f32>();
        let occupied = soil_count + water_count - displaced_count;
        for (_, p, water) in free {
            if (occupied + spawned + 1) as f32 * volume > remaining {
                break;
            }
            if !water.is_empty() {
                continue;
            }
            if self.earthwork.grains.len() >= settings.capacity as usize || spawned >= 256 {
                break;
            }
            let Some((top, _, _)) = e::water::at(grid, p) else {
                continue;
            };
            if p.y + r > top {
                continue;
            }
            let Some(index) = grid.column_at(p.x, p.z) else {
                continue;
            };
            let fractions = grid.water.fractions(index);
            if grid.take_water_grain(index, volume) {
                self.earthwork.grains.push(p, Vec3::ZERO, l::WATER, 1., 0.);
                self.earthwork
                    .grains
                    .carry_liquids(fractions.map(|f| f * volume));
                spawned += 1;
            }
        }
    }

    /// Commit a spill whose positions and capacity were reserved by act_earthwork.
    pub(super) fn spill_grains(&mut self, points: &[Vec3], material: Option<&str>, moisture: f32) {
        let settings = self.earthwork.document.loose.expect("validated spill");
        let kind = match material {
            Some(m) => self.earthwork.document.material(m).unwrap() as u16,
            None => l::WATER,
        };
        // Spilled mud brings the water in its pores (sites with water only).
        let pore = if kind != l::WATER && self.earthwork.document.simulated_water().is_some() {
            moisture.clamp(0., 1.) * settings.pore_water * settings.grain_volume()
        } else {
            0.
        };
        for p in points {
            self.earthwork
                .grains
                .push(*p, Vec3::ZERO, kind, moisture.clamp(0., 1.), pore);
        }
    }

    /// The local load is a continuous surface over the solver samples.
    pub(super) fn draw_loose(&self, out: &mut Vec<crate::render_earthwork::Chunk>) {
        let runtime = &self.earthwork;
        if let Some(settings) = runtime.document.loose
            && (!runtime.grains.is_empty() || !runtime.spray.is_empty())
        {
            surface::append(
                out,
                &runtime.document,
                &runtime.grains,
                settings.radius,
                &runtime.spray,
            );
        }
    }

    /// Loose grains as remote views draw them: the first `max`, and how
    /// many more there are.
    pub(crate) fn grain_views(&self, max: usize) -> (Vec<crate::network::replica::Grain>, u32) {
        use crate::network::replica::{GRAIN_WATER, Grain};
        let g = &self.earthwork.grains;
        let n = g.len().min(max);
        let views = (0..n)
            .map(|i| Grain {
                centimeters: g.x[i]
                    .to_array()
                    .map(|v| (v * 100.).round().clamp(-2e9, 2e9) as i32),
                kind: if g.kind[i] == l::WATER {
                    GRAIN_WATER
                } else {
                    g.kind[i].min(254) as u8
                },
                moisture: (g.moisture[i].clamp(0., 1.) * 255.).round() as u8,
            })
            .collect();
        (views, (g.len() - n) as u32)
    }

    pub(super) fn inspect_loose(&self) -> Option<Value> {
        let settings = self.earthwork.document.loose?;
        let g = &self.earthwork.grains;
        let volume = settings.grain_volume();
        let mut soil = std::collections::BTreeMap::<String, f32>::new();
        let mut water = 0.;
        let (mut held, mut moving) = (0, 0);
        // Soil grains by moisture: dry (< 0.2), damp, mud (> MUD).
        let mut wetness = [0usize; 3];
        for i in 0..g.len() {
            if g.kind[i] == l::WATER {
                water += volume;
            } else {
                let m = g.moisture[i];
                wetness[if m > l::MUD {
                    2
                } else if m >= 0.2 {
                    1
                } else {
                    0
                }] += 1;
                *soil
                    .entry(
                        self.earthwork.document.materials[g.kind[i] as usize]
                            .id
                            .clone(),
                    )
                    .or_default() += volume;
            }
            held += (g.flags[i] & l::HELD != 0) as usize;
            moving += (g.v[i].length() >= settings.rest_speed) as usize;
        }
        Some(json!({
            "grains": g.len(),
            "held": held,
            "moving": moving,
            "soil_m3": soil,
            "soil_grains": {"dry": wetness[0], "damp": wetness[1], "mud": wetness[2]},
            "pore_water_m3": g.pore.iter().sum::<f32>(),
            "water_m3": water,
            "ground_wet_columns": self
                .earthwork
                .grids
                .iter()
                .map(|g| g.moisture.iter().filter(|m| **m >= 0.2).count())
                .sum::<usize>(),
            "spawned_total": g.spawned_total,
            "settled_total": g.settled_total,
            "water_returned_m3": self.earthwork.loose_water_returned,
            "reactions": self.earthwork.loose_reactions,
        }))
    }
}

/// The least speed soil enters a tool through its edge, m/s.
const ENTRY_SPEED: f32 = 0.5;

/// Whether a point lies in a convex quadrilateral (either winding).
fn inside(quad: &[glam::Vec2; 4], q: glam::Vec2) -> bool {
    let mut sign = 0.;
    for i in 0..4 {
        let (a, b) = (quad[i], quad[(i + 1) % 4]);
        let c = (b - a).perp_dot(q - a);
        if c.abs() < 1e-9 {
            continue;
        }
        if sign == 0. {
            sign = c.signum();
        } else if c.signum() != sign {
            return false;
        }
    }
    true
}

/// How high a heap a grain tool's hollow takes above its rim, m.
fn heap(half: Vec3) -> f32 {
    0.5 * half.x.min(half.z)
}

/// How far below its underside a grain tool cuts per tick, m.
const BITE: f32 = 0.025;

/// The hollow of a grain tool in its body's frame: centre, half extents
/// and yaw of its box (a sphere or cylinder counts by its bounding box).
fn hollow(shape: &e::Shape) -> Option<(Vec3, Vec3, f32)> {
    Some(match *shape {
        e::Shape::Box {
            centre,
            half_extents,
            yaw_degrees,
        } => (Vec3::from(centre), Vec3::from(half_extents), yaw_degrees),
        e::Shape::Sphere { centre, radius } => (Vec3::from(centre), Vec3::splat(radius), 0.),
        e::Shape::Cylinder {
            centre,
            radius,
            half_height,
        } => (
            Vec3::from(centre),
            Vec3::new(radius, half_height, radius),
            0.,
        ),
    })
}

#[path = "earthwork_surface.rs"]
mod surface;
