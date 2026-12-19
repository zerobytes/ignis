//! One body feed for the CPU flow solver, the local wake and other consumers.
use super::*;
use crate::{
    fluids::BodySample,
    mist::{self, interaction::Layer, transport::N},
};
use glam::{Vec3, Vec3Swizzles};
use serde_json::json;
impl Simulation {
    /// Latest local-space body samples, including the invisible first-person body.
    pub fn fluid_bodies(&self) -> &[BodySample] {
        &self.fluids.bodies
    }
    /// Can also be called by clients with no fluid regions.
    pub fn collect_body_samples(&self, out: &mut Vec<BodySample>) {
        out.clear();
        for (i, e) in self.scene.entities.iter().enumerate() {
            let Some(kind) = e.body.filter(|b| *b != BodyKind::Fixed) else {
                continue;
            };
            let Some(p) = self.position(&e.id) else {
                continue;
            };
            out.push(BodySample {
                id: e.id.clone(),
                instance: self.actors.entity_reference(i),
                center: p.into(),
                half: Vec3::from(e.transform.size) * 0.5,
                velocity: self.velocity_for_presentation(&e.id).into(),
                player: kind == BodyKind::Player,
                walker: matches!(kind, BodyKind::Npc | BodyKind::Player),
            });
        }
        self.sample_mechanics(out);
    }
    pub(super) fn step_fluids(&mut self) {
        let doc = &self.scene.mist;
        let gas = doc.enabled
            && doc.zones.iter().any(|z| {
                z.enabled && (doc.interactions || z.dense.is_some() || !z.tags.is_empty())
            });
        let water = self
            .earthwork
            .document
            .simulated_water()
            .filter(|w| !w.liquids.is_empty());
        if !gas && water.is_none() {
            return;
        }
        let environment = self.planet.as_ref().and_then(|w| w.environment.as_ref());
        let tangent = self
            .planet
            .as_ref()
            .and_then(|w| environment?.wind_frame(w.anchor));
        if self.planet.is_some() && tangent.is_none() {
            return;
        }
        let started = std::time::Instant::now();
        let mut bodies = std::mem::take(&mut self.fluids.bodies);
        self.collect_body_samples(&mut bodies);
        let state = &mut self.fluids;
        let time = self.tick as f64 / 60.;
        let mut placed = std::borrow::Cow::Borrowed(bodies.as_slice());
        if let Some(t) = tangent {
            for b in placed.to_mut() {
                b.center = (t.origin + t.rotation * b.center.as_dvec3()).as_vec3();
                b.velocity = (t.rotation * b.velocity.as_dvec3()).as_vec3();
            }
        }
        let wind = crate::wind::grid::Source::local(self.wind.field.clone(), time);
        let first = !state.initialized;
        if first {
            state.initialized = true;
            if state.saved.is_none() {
                state.prepare_contacts(&self.scene);
            }
            let mut slot = 0;
            for (i, z) in doc.zones.iter().enumerate() {
                if gas
                    && z.enabled
                    && z.bank.is_some()
                    && mist::sources::activity(z, &doc.automatic) > 0.
                {
                    if z.dense.is_some() {
                        state.gas.push(Layer::new(i, slot, z, state.saved.as_ref()));
                    }
                    slot += 1;
                }
            }
            state.saved = None;
        }
        // An environment can be replaced while paused without replacing the
        // scene. Keep inventory, but resample the floor and tree resistance.
        let environment = environment
            .map(std::sync::Arc::downgrade)
            .unwrap_or_default();
        if gas && (first || !state.environment.ptr_eq(&environment)) {
            state.environment = environment;
            state.terrain = mist::transport::surfaces(
                doc,
                &self.earthwork.grids,
                self.planet.as_deref(),
                &self.scene.meshes,
                &self.scene.botany,
            );
            state.picture.tick = 0;
        }
        let terrain = &state.terrain;
        if !state.gas.is_empty() && state.picture.layers.len() != terrain.len() {
            state.picture.layers = std::sync::Arc::new(vec![[0.; 4]; terrain.len()]);
        }
        let climate = doc.automatic.adjusted(mist::conditions(
            self.scene.earthwork.weather.as_ref(),
            self.tick,
        ));
        let advance_gas = self.tick.is_multiple_of(3);
        if gas && (advance_gas || state.picture.tick == 0) {
            state.picture.tick = self.tick;
            if advance_gas {
                Layer::share_pressure(&mut state.gas, doc);
            }
            for layer in &mut state.gas {
                let range = layer.slot * N * N..(layer.slot + 1) * N * N;
                let out = &mut std::sync::Arc::make_mut(&mut state.picture.layers)[range.clone()];
                if advance_gas {
                    layer.advance(
                        doc,
                        &climate,
                        time,
                        &wind,
                        &terrain[range.clone()],
                        if doc.interactions { &placed } else { &[] },
                    );
                }
                layer.publish(&doc.zones[layer.zone], &terrain[range], out);
            }
            if doc.interactions {
                state.wake.update(&placed, &wind, &mut state.picture);
            }
        }
        // Game events use transported height for dense banks and the authoring
        // envelope for ordinary mist. No optical noise or GPU readback.
        let mut now = BTreeMap::new();
        let mut instances = BTreeMap::new();
        let mut paths = BTreeMap::new();
        if gas && !placed.is_empty() {
            for (i, z) in doc
                .zones
                .iter()
                .enumerate()
                .filter(|(_, z)| z.release && z.enabled)
            {
                if let Some(m) = mist::sources::Medium::prepare(
                    z,
                    &climate,
                    time,
                    Some(&wind),
                    z.center.into(),
                    1e9,
                ) {
                    paths.insert(i, m.path);
                }
            }
        }
        for (b, local) in placed.iter().zip(&bodies) {
            let mut ids = Vec::new();
            let mut slot = 0;
            for (i, z) in doc.zones.iter().enumerate() {
                if !gas || !z.enabled || mist::sources::activity(z, &doc.automatic) <= 0. {
                    continue;
                }
                let bank_slot = slot;
                if z.bank.is_some() {
                    slot += 1;
                }
                let mut delta = b.center - Vec3::from(z.center);
                let half = Vec3::from(z.size) * 0.5;
                let present = if let Some(layer) = state.gas.iter().find(|l| l.zone == i) {
                    layer.cell(b.center).is_some_and(|c| {
                        let ground = terrain[bank_slot * N * N + c][0];
                        layer.depth[c] > 0.005
                            && b.foot() < ground + layer.depth[c].min(z.size[1])
                            && b.center.y + b.half.y > ground
                    })
                } else if z.release {
                    paths.get(&i).is_some_and(|path| {
                        path.windows(2).enumerate().any(|(j, pair)| {
                            let a = Vec3::from_slice(&pair[0]);
                            let line = Vec3::from_slice(&pair[1]) - a;
                            let t = ((b.center - a).dot(line) / line.length_squared().max(1e-6))
                                .clamp(0., 1.);
                            let r = half + b.half + z.spread * z.lifetime_s * (j as f32 + t) / 12.;
                            pair[0][3].max(pair[1][3]) > 0.01
                                && ((b.center - a - line * t) / r).length_squared() <= 1.
                        })
                    })
                } else {
                    let (s, c) = z.yaw_degrees.to_radians().sin_cos();
                    if let Some(bank) = &z.bank {
                        let span = glam::Vec2::new(
                            c.abs() * half.x + s.abs() * half.z,
                            s.abs() * half.x + c.abs() * half.z,
                        ) + bank.margin_m;
                        let uv = (delta.xz() / span + 1.) * 0.5;
                        if uv.min_element() >= 0. && uv.max_element() < 1. {
                            delta.y -= terrain[bank_slot * N * N
                                + (uv.y * N as f32) as usize * N
                                + (uv.x * N as f32) as usize][0];
                        }
                    }
                    let rel = Vec3::new(
                        c * delta.x + s * delta.z,
                        delta.y,
                        c * delta.z - s * delta.x,
                    );
                    let v = (rel.abs() - b.half).max(Vec3::ZERO) / half;
                    z.weight(time) > 0.
                        && match z.shape {
                            mist::Shape::Box => v.max_element() <= 1.,
                            mist::Shape::Ellipsoid => v.length_squared() <= 1.,
                        }
                };
                if present {
                    match z.mode {
                        mist::Mode::Exclude => ids.clear(),
                        mist::Mode::Add | mist::Mode::Replace => {
                            if z.mode == mist::Mode::Replace {
                                ids.clear();
                            }
                            if z.density > 0. {
                                ids.push(i);
                            }
                        }
                        _ => {}
                    }
                }
            }
            if let Some(w) = water.filter(|_| self.earthwork.halted.is_none()) {
                for grid in &self.earthwork.grids {
                    let Some(c) = grid.column_at(local.center.x, local.center.z) else {
                        continue;
                    };
                    let depth = grid.water.depth[c];
                    let bottom = grid.column_top(c);
                    let top = bottom + depth + grid.water.exclusion(c);
                    if depth <= crate::earthwork::water::WET
                        || local.foot() > top
                        || local.center.y + local.half.y < bottom
                    {
                        continue;
                    }
                    let film: f32 = grid
                        .water
                        .parts
                        .iter()
                        .zip(&w.liquids)
                        .filter(|(_, l)| l.film)
                        .map(|(v, _)| v[c])
                        .sum();
                    for (j, (part, l)) in grid.water.parts.iter().zip(&w.liquids).enumerate() {
                        if part[c] / depth >= l.threshold
                            && (if l.film {
                                local.center.y + local.half.y > top - film
                            } else {
                                local.foot() < top - film
                            })
                        {
                            ids.push(doc.zones.len() + j);
                        }
                    }
                    let carrier = depth - grid.water.parts.iter().map(|p| p[c]).sum::<f32>();
                    if carrier > 1e-6 && local.foot() < top - film {
                        ids.push(doc.zones.len() + w.liquids.len());
                    }
                    break;
                }
            }
            if !ids.is_empty() {
                now.insert(b.id.clone(), ids);
                if let Some(id) = b.instance {
                    instances.insert(b.id.clone(), id);
                }
            }
        }
        for (list, other, refs, event) in [
            (&state.inside, &now, &state.instances, "left_medium"),
            (&now, &state.inside, &instances, "entered_medium"),
        ] {
            for (actor, ids) in list {
                for &i in ids.iter().filter(|i| {
                    instances.get(actor) != state.instances.get(actor)
                        || !other.get(actor).is_some_and(|o| o.contains(i))
                }) {
                    let Some(name) = state.names.get(i) else {
                        continue;
                    };
                    state.sequence = state.sequence.saturating_add(1);
                    if state.events.len() >= 512 {
                        state.events.pop_front();
                    }
                    state.events.push_back(json!({"sequence":state.sequence,"tick":self.tick,"event":event,"body":actor,"instance":refs.get(actor),"medium":name,"tags":state.tags[i]}));
                }
            }
        }
        state.tick = self.tick;
        state.instances = instances;
        state.bodies = bodies;
        state.inside = now;
        state.last_ms = started.elapsed().as_secs_f64() * 1000.;
    }
}
