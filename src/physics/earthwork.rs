//! Earthwork sites inside the simulation: the column grids, one height-field
//! collider per chunk, and chunk meshes rebuilt only where the ground changed.
use super::Simulation;
use crate::earthwork::{
    self as e, Document, Grid,
    drawn::{ChunkMesh, WaterMesh},
};
use rapier3d::na::DMatrix;
use rapier3d::prelude::*;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::sync::Arc;

#[path = "earthwork_loose.rs"]
mod loose;

#[derive(Default)]
pub(crate) struct Runtime {
    pub document: Arc<Document>,
    pub grids: Vec<Grid>,
    pub blades: Vec<(RigidBodyHandle, f32)>,
    /// Short-lived visual spray from water entering the height field.
    spray: Vec<loose::Drop>,
    slopes: Vec<f32>,
    meshes: Vec<Vec<ChunkMesh>>,
    colliders: Vec<Vec<Option<ColliderHandle>>>,
    body: Option<RigidBodyHandle>,
    pub halted: Option<String>,
    /// Last tick: columns settled and chunks rebuilt.
    pub settled: usize,
    pub rebuilt: usize,
    pub rebuilt_total: u64,
    /// Tick each sleeping stone was first seen asleep, by stone ID.
    resting_since: std::collections::HashMap<u64, u64>,
    pub absorbed: usize,
    pub absorbed_total: u64,
    /// Water surface per site and chunk, rebuilt when the water moved.
    water_meshes: Vec<Vec<WaterMesh>>,
    /// Per document tool: carried load per material (m³ over the cell area
    /// already applied) and the body position last tick.
    tools: Vec<ToolState>,
    pub tools_worked: usize,
    pub water_rebuilt: usize,
    pub water_mesh_ms: f32,
    /// Actions applied to the running ground (after tick 0), which replays
    /// do not record.
    pub actions_total: u64,
    /// Loose grains lifted from the ground (scene 158).
    pub grains: e::loose::Grains,
    /// Last tick: bodies the grains pushed.
    pub loose_reactions: usize,
    /// Water grains that went back into the sites' water, m³.
    pub loose_water_returned: f64,
}

/// Earthwork runtime in a native checkpoint: grids beyond the document,
/// the ground body and chunk colliders by handle, tools and resting stones.
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Saved {
    grids: Vec<e::GridState>,
    body: Option<RigidBodyHandle>,
    colliders: Vec<Vec<Option<ColliderHandle>>>,
    tools: Vec<SavedTool>,
    resting: Vec<(u64, u64)>,
    #[serde(default)]
    grains: e::loose::Grains,
    #[serde(default)]
    loose_water_returned: f64,
}

/// Earthwork in a portable save: no backend handles; colliders are rebuilt.
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Portable {
    grids: Vec<e::GridState>,
    tools: Vec<SavedTool>,
    resting: Vec<(u64, u64)>,
    #[serde(default)]
    grains: e::loose::Grains,
    #[serde(default)]
    loose_water_returned: f64,
}

impl Saved {
    /// The fixed body carrying the ground's chunk colliders.
    pub(crate) fn body(&self) -> Option<RigidBodyHandle> {
        self.body
    }
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct SavedTool {
    load: Vec<f32>,
    #[serde(default)]
    wet: Vec<WetLoad>,
    last: Option<[f32; 3]>,
    attached: bool,
    /// Push contact tools: volume and mass piled ahead last tick.
    #[serde(default)]
    carried: (f32, f32),
    #[serde(default)]
    resisting_n: f32,
}

/// Carried fractions awaiting a complete soil grain, per material.
/// Moisture is weighted by soil volume. Pore is actual liquid in m³.
#[derive(Default, Clone, Copy, Serialize, Deserialize)]
struct WetLoad {
    moisture_volume: f32,
    pore: f32,
    #[serde(default, skip_serializing_if = "e::water::mix::empty_parcel")]
    liquids: [f32; e::water::mix::MAX_LIQUIDS],
}

impl SavedTool {
    fn valid_load(&self, document: &e::Document) -> bool {
        let materials = document.materials.len();
        self.load.len() == materials
            && self.load.iter().all(|v| v.is_finite() && *v >= 0.)
            && (self.wet.is_empty() || self.wet.len() == materials)
            && self.wet.iter().zip(&self.load).all(|(w, &v)| {
                e::water::mix::valid_parcel(&w.liquids, w.pore, document)
                    && [w.pore, w.moisture_volume]
                        .iter()
                        .all(|&x| x.is_finite() && x >= 0. && x <= v + 1e-5)
            })
    }
}

#[derive(Default, Clone)]
struct ToolState {
    load: Vec<f32>,
    wet: Vec<WetLoad>,
    last: Option<glam::Vec3>,
    attached: bool,
    /// Contact tools: the pressure the body pressed the ground with last
    /// tick, kPa, and the cutting force that held it back (averaged over
    /// about 10 ticks), N.
    pressure_kpa: f32,
    resisting_n: f32,
    /// Push tools: the volume (m³) and mass (kg) piled ahead last tick,
    /// which the blade cuts again as it advances.
    carried: (f32, f32),
}

impl Runtime {
    /// What the contact hook needs for friction by material: the ground
    /// body, the grids and the materials, when any material sets friction.
    pub(crate) fn ground_friction(&self) -> Option<(RigidBodyHandle, &[Grid], &[e::Material])> {
        if self.blades.is_empty() && !self.document.materials.iter().any(|m| m.friction.is_some()) {
            return None;
        }
        Some((
            self.body?,
            self.grids.as_slice(),
            self.document.materials.as_slice(),
        ))
    }

    pub fn is_active(&self) -> bool {
        !self.grids.is_empty()
    }

    /// Water over any site at (x, z): surface and ground (world Y), flow, and
    /// the water's medium settings.
    pub(crate) fn water_at(
        &self,
        p: glam::Vec3,
    ) -> Option<(f32, f32, glam::Vec3, &e::water::Medium)> {
        let water = self.document.simulated_water()?;
        if self.halted.is_some() {
            return None;
        }
        self.grids
            .iter()
            .find_map(|g| e::water::at(g, p))
            .map(|(top, ground, flow)| (top, ground, flow, &water.medium))
    }

    /// The water as a mechanics medium (one column's box) when `p` is in the
    /// water column or within `margin` above its surface.
    pub(crate) fn water_medium(
        &self,
        p: glam::Vec3,
        margin: f32,
    ) -> Option<crate::mechanics::Medium> {
        let (top, ground, flow, m) = self.water_at(p)?;
        if p.y > top + margin || p.y < ground - margin {
            return None;
        }
        let grid = self.grids.iter().find(|g| g.contains(p))?;
        let i = ((p.x - grid.origin.x) / grid.cell).floor();
        let k = ((p.z - grid.origin.z) / grid.cell).floor();
        let x0 = grid.origin.x + i * grid.cell;
        let z0 = grid.origin.z + k * grid.cell;
        let (density, viscosity) = grid.water.properties(
            k as usize * grid.nx + i as usize,
            self.document.simulated_water()?,
        );
        Some(crate::mechanics::Medium {
            id: m.id.clone(),
            tags: m.tags.clone(),
            min: [x0, ground, z0],
            max: [x0 + grid.cell, top, z0 + grid.cell],
            density,
            drag_coefficient: m.drag_coefficient * viscosity,
            angular_damping: m.angular_damping,
            flow: flow.to_array(),
            visible: false,
            color: [0.; 3],
        })
    }
}

impl Simulation {
    pub(crate) fn insert_earthwork(&mut self) {
        let document = self.scene.earthwork.clone();
        self.earthwork = Runtime {
            document: document.clone(),
            slopes: e::slopes(&document.materials),
            tools: vec![
                ToolState {
                    load: vec![0.; document.materials.len()],
                    wet: vec![WetLoad::default(); document.materials.len()],
                    ..Default::default()
                };
                document.tools.len()
            ],
            ..Default::default()
        };
        if document.sites.is_empty() {
            return;
        }
        let grids: crate::model::Result<Vec<Grid>> = document
            .sites
            .iter()
            .map(|s| Grid::new(s, &document))
            .collect();
        match grids {
            Ok(mut grids) => {
                self.earthwork.meshes = grids
                    .iter()
                    .map(|g| vec![ChunkMesh::default(); g.chunks_x * g.chunks_z])
                    .collect();
                self.earthwork.colliders = grids
                    .iter()
                    .map(|g| vec![None; g.chunks_x * g.chunks_z])
                    .collect();
                self.earthwork.water_meshes = grids
                    .iter_mut()
                    .map(|g| WaterMesh::initial(g, &document, false))
                    .collect();
                self.earthwork.grids = grids;
                self.earthwork.body = Some(self.bodies.insert(RigidBodyBuilder::fixed()));
                // Everything starts stale: build it all now so the first frame
                // and the first contact see the ground.
                self.rebuild_earthwork(usize::MAX);
                self.rebuild_water(usize::MAX);
            }
            Err(error) => self.earthwork.halted = Some(error.to_string()),
        }
    }

    /// Applies tools now; settling and rebuilding follow on later ticks.
    pub(crate) fn act_earthwork(
        &mut self,
        actions: &[e::Action],
    ) -> crate::model::Result<Vec<Value>> {
        let document = self.earthwork.document.clone();
        // Reserve spill slots and each tool load once. All fallible work
        // precedes the first mutation, without cloning an entire site.
        enum Prepared {
            Spill(Vec<glam::Vec3>, Option<String>, f32),
            Ground {
                site: usize,
                bounds: (usize, usize, usize, usize),
                action: e::Action,
                tool: Option<usize>,
            },
        }
        let mut reserved = vec![false; document.tools.len()];
        let mut grains = self.earthwork.grains.len();
        let mut resolved = Vec::with_capacity(actions.len());
        for a in actions {
            a.validate(&document)?;
            if let e::Action::Spill {
                shape,
                material,
                moisture,
            } = a
            {
                if self.tick == 0 {
                    return Err(crate::model::invalid(
                        "Spill makes runtime grains: step the scene once first",
                    ));
                }
                let settings = document.loose.expect("validated spill");
                let room = (settings.capacity as usize).saturating_sub(grains);
                let points = shape.lattice_with_limit(2. * settings.radius, room)?;
                grains += points.len();
                resolved.push(Prepared::Spill(points, material.clone(), *moisture));
                continue;
            }
            let (action, tool) = match a {
                e::Action::Unload {
                    tool,
                    centre,
                    radius,
                } => {
                    let t = document.tools.iter().position(|t| &t.id == tool).unwrap();
                    let centre = match centre {
                        Some(c) => glam::Vec3::from(*c),
                        None => self
                            .tool_pose(&document.tools[t].body)
                            .map(|(p, _)| p)
                            .ok_or_else(|| {
                                crate::model::invalid(format!(
                                    "Tool `{tool}` has no body in the scene; give a centre"
                                ))
                            })?,
                    };
                    let already_empty = std::mem::replace(&mut reserved[t], true);
                    let mut load: Vec<e::Load> = self.earthwork.tools[t]
                        .load
                        .iter()
                        .enumerate()
                        .filter(|(_, v)| !already_empty && **v > 0.)
                        .map(|(m, v)| e::Load {
                            material: document.materials[m].id.clone(),
                            volume: *v,
                        })
                        .collect();
                    load.sort_by(|a, b| b.volume.total_cmp(&a.volume));
                    let dump = e::Action::Dump {
                        site: None,
                        centre: centre.to_array(),
                        radius: *radius,
                        load,
                    };
                    (dump, Some(t))
                }
                other => (other.clone(), None),
            };
            let site = e::site_for(&document, &self.earthwork.grids, &action)?;
            let bounds = e::action_window(&self.earthwork.grids[site], &action, false)?;
            resolved.push(Prepared::Ground {
                site,
                bounds,
                action,
                tool,
            });
        }
        if self.tick > 0 {
            self.earthwork.actions_total += resolved.len() as u64;
        }
        let mut out = Vec::with_capacity(actions.len());
        for item in resolved {
            match item {
                Prepared::Spill(points, material, moisture) => {
                    self.spill_grains(&points, material.as_deref(), moisture);
                    out.push(json!({"grains": points.len()}));
                }
                Prepared::Ground {
                    site,
                    bounds,
                    action,
                    tool,
                } => {
                    let outcome = e::apply_window(
                        &mut self.earthwork.grids[site],
                        &document.materials,
                        &action,
                        bounds,
                        None,
                    );
                    if let Some(t) = tool {
                        let state = &mut self.earthwork.tools[t];
                        let water: f32 = state.wet.iter().map(|w| w.pore).sum();
                        if water > 0.
                            && let e::Action::Dump { centre, radius, .. } = action
                        {
                            let parcel: [f32; e::water::mix::MAX_LIQUIDS] =
                                std::array::from_fn(|i| {
                                    state.wet.iter().map(|w| w.liquids[i]).sum()
                                });
                            e::water::pour_mix(
                                &mut self.earthwork.grids[site],
                                centre[0],
                                centre[2],
                                radius,
                                water,
                                &parcel,
                            );
                            self.earthwork.loose_water_returned += f64::from(water);
                        }
                        state.wet.fill(WetLoad::default());
                        state.load.fill(0.);
                    }
                    out.push(json!({"site": document.sites[site].id, "outcome": outcome}));
                }
            }
        }
        Ok(out)
    }

    /// Settles until nothing moves or the visit limit is reached, then
    /// rebuilds every stale chunk. For edits made while paused.
    pub(crate) fn settle_earthwork_fully(&mut self, limit: usize) -> usize {
        let mut visited = 0;
        for grid in &mut self.earthwork.grids {
            e::water::drop_sediment(grid);
            visited += e::settle(grid, &self.earthwork.slopes, limit.saturating_sub(visited));
        }
        self.rebuild_earthwork(usize::MAX);
        self.rebuild_water(usize::MAX);
        visited
    }

    pub(crate) fn step_earthwork(&mut self) {
        if !self.earthwork.is_active() || self.earthwork.halted.is_some() {
            return;
        }
        self.absorb_stones();
        self.work_tools();
        self.step_loose();
        let mut budget = self.earthwork.document.settle_budget as usize;
        let mut settled = 0;
        for grid in &mut self.earthwork.grids {
            let n = e::settle(grid, &self.earthwork.slopes, budget);
            budget -= n;
            settled += n;
        }
        self.earthwork.settled = settled;
        self.rebuild_earthwork(self.earthwork.document.chunk_budget as usize);
        let document = &self.earthwork.document;
        if let Some(w) = document.weather.as_ref().filter(|w| w.visual_only) {
            for grid in &mut self.earthwork.grids {
                e::weather::step(grid, w, self.tick, &self.wind.field, false);
            }
        }
        if let Some(water) = document.simulated_water() {
            if water.metering {
                for grid in &mut self.earthwork.grids { grid.begin_balance(); }
            }
            let dt = super::FIXED_DT;
            for s in &water.sources {
                let p = glam::Vec3::new(s.centre[0], 0., s.centre[1]);
                let site = match &s.site {
                    Some(id) => self.earthwork.document.site(id),
                    None => self.earthwork.grids.iter().position(|g| g.contains(p)),
                };
                if let Some(site) = site {
                    let grid = &mut self.earthwork.grids[site];
                    let moved = e::water::pour_named(
                        grid,
                        s.centre[0],
                        s.centre[1],
                        s.radius,
                        s.rate * dt,
                        s.liquid.as_deref(),
                    );
                    grid.record_source(moved);
                }
            }
            for (i,site) in document.sites.iter().enumerate() {
                if let Some(w) = document.weather.as_ref().filter(|w| !w.visual_only) {
                    let grid = &mut self.earthwork.grids[i];
                    e::weather::step(grid, w, self.tick, &self.wind.field, water.evaporation_mm_h > 0.);
                    if let Some(state) = &mut grid.weather {
                        for chunk in state.take_dirty() {
                            let mesh = &mut self.earthwork.meshes[i][chunk];
                            mesh.revision = e::drawn::next_revision();
                            mesh.levels = Default::default();
                        }
                    }
                }
                if !water.displacers.is_empty() {
                    let shapes: Vec<_> = water.displacers.iter().filter(|d| d.site == site.id)
                        .filter_map(|d| {
                            let (p,rotation) = self.tool_pose(&d.body)?;
                            Some((p+rotation * glam::Vec3::from(d.offset), d.radius))
                        }).collect();
                    e::water::displace(&mut self.earthwork.grids[i], &shapes);
                }
                let grid = &mut self.earthwork.grids[i];
                e::water::step(grid, water, &document.materials, dt);
                if water.metering { grid.finish_balance(); }
            }
            self.rebuild_water(water.mesh_budget as usize);
        }
    }

    /// Starts a new drawn mesh for chunk `c` of site `s` (built lazily).
    fn new_chunk_mesh(&mut self, s: usize, c: usize) {
        self.earthwork.meshes[s][c] = ChunkMesh::new(&self.earthwork.grids[s], c);
    }

    pub(crate) fn save_earthwork(&self) -> Option<Saved> {
        let r = &self.earthwork;
        (!r.grids.is_empty()).then(|| Saved {
            grids: r.grids.iter().map(Grid::state).collect(),
            body: r.body,
            colliders: r.colliders.clone(),
            tools: r
                .tools
                .iter()
                .map(|t| SavedTool {
                    load: t.load.clone(),
                    wet: t.wet.clone(),
                    last: t.last.map(|v| v.to_array()),
                    attached: t.attached,
                    carried: t.carried,
                    resisting_n: t.resisting_n,
                })
                .collect(),
            resting: {
                let mut v: Vec<(u64, u64)> =
                    r.resting_since.iter().map(|(a, b)| (*a, *b)).collect();
                v.sort_unstable();
                v
            },
            grains: r.grains.clone(),
            loose_water_returned: r.loose_water_returned,
        })
    }

    pub(crate) fn portable_earthwork(&self) -> Option<Portable> {
        self.save_earthwork().map(|s| Portable {
            grids: s.grids,
            tools: s.tools,
            resting: s.resting,
            grains: s.grains,
            loose_water_returned: s.loose_water_returned,
        })
    }

    /// Rebuilds earthwork from a portable save over a simulation whose bodies
    /// and colliders were reset: a new ground body and every chunk collider.
    pub(crate) fn restore_portable_earthwork(
        &mut self,
        saved: Option<Portable>,
    ) -> crate::model::Result<()> {
        let invalid = crate::model::invalid;
        let active = !self.earthwork.grids.is_empty();
        let Some(saved) = saved else {
            return if active {
                Err(invalid("Save has no earthwork state"))
            } else {
                Ok(())
            };
        };
        let mut saved = saved;
        if !saved.grains.fits_document(&self.earthwork.document) {
            return Err(invalid("Earthwork save: loose grains are inconsistent"));
        }
        let r = &self.earthwork;
        if !active
            || saved.grids.len() != r.grids.len()
            || saved.tools.len() != r.tools.len()
            || saved.tools.iter().any(|t| !t.valid_load(&r.document))
        {
            return Err(invalid("Earthwork in the save does not match the scene"));
        }
        let document = self.earthwork.document.clone();
        for ((grid, site), state) in self
            .earthwork
            .grids
            .iter_mut()
            .zip(&document.sites)
            .zip(saved.grids)
        {
            grid.restore(site, document.materials.len(), state)?;
            grid.stale.fill(true);
        }
        for row in &mut self.earthwork.colliders {
            row.fill(None);
        }
        self.earthwork.body = Some(self.bodies.insert(RigidBodyBuilder::fixed()));
        for (t, s) in self.earthwork.tools.iter_mut().zip(saved.tools) {
            t.load = s.load;
            if !s.wet.is_empty() {
                t.wet = s.wet;
            }
            t.last = s.last.map(glam::Vec3::from);
            t.attached = s.attached;
            t.carried = s.carried;
            t.resisting_n = s.resisting_n;
        }
        self.earthwork.resting_since = saved.resting.into_iter().collect();
        self.earthwork.spray.clear();
        self.earthwork.grains = saved.grains;
        self.earthwork.loose_water_returned = saved.loose_water_returned;
        self.rebuild_earthwork(usize::MAX);
        self.rebuild_water(usize::MAX);
        Ok(())
    }

    /// Takes saved earthwork over a simulation freshly built from the same
    /// scene, after its bodies and colliders were restored.
    pub(crate) fn restore_earthwork(&mut self, saved: Option<Saved>) -> crate::model::Result<()> {
        let invalid = crate::model::invalid;
        let active = !self.earthwork.grids.is_empty();
        let Some(saved) = saved else {
            return if active {
                Err(invalid("Save has no earthwork state"))
            } else {
                Ok(())
            };
        };
        let mut saved = saved;
        if !saved.grains.fits_document(&self.earthwork.document) {
            return Err(invalid("Earthwork save: loose grains are inconsistent"));
        }
        let r = &self.earthwork;
        if !active
            || saved.grids.len() != r.grids.len()
            || saved.tools.len() != r.tools.len()
            || saved.colliders.len() != r.colliders.len()
            || saved
                .colliders
                .iter()
                .zip(&r.colliders)
                .any(|(a, b)| a.len() != b.len())
            || saved.tools.iter().any(|t| !t.valid_load(&r.document))
        {
            return Err(invalid("Earthwork checkpoint does not match the scene"));
        }
        if saved.body.is_none_or(|b| self.bodies.get(b).is_none())
            || saved
                .colliders
                .iter()
                .flatten()
                .flatten()
                .any(|c| self.colliders.get(*c).is_none())
        {
            return Err(invalid(
                "Earthwork checkpoint names missing bodies or colliders",
            ));
        }
        let document = self.earthwork.document.clone();
        for ((grid, site), state) in self
            .earthwork
            .grids
            .iter_mut()
            .zip(&document.sites)
            .zip(saved.grids)
        {
            grid.restore(site, document.materials.len(), state)?;
        }
        self.earthwork.body = saved.body;
        self.earthwork.colliders = saved.colliders;
        for (t, s) in self.earthwork.tools.iter_mut().zip(saved.tools) {
            t.load = s.load;
            if !s.wet.is_empty() {
                t.wet = s.wet;
            }
            t.last = s.last.map(glam::Vec3::from);
            t.attached = s.attached;
            t.carried = s.carried;
            t.resisting_n = s.resisting_n;
        }
        self.earthwork.resting_since = saved.resting.into_iter().collect();
        self.earthwork.spray.clear();
        self.earthwork.grains = saved.grains;
        self.earthwork.loose_water_returned = saved.loose_water_returned;
        // Drawn meshes are not saved: start every chunk's again. Stale chunks
        // rebuild their colliders on the next tick, as they would have.
        for s in 0..self.earthwork.grids.len() {
            let g = &self.earthwork.grids[s];
            for c in 0..g.chunks_x * g.chunks_z {
                self.new_chunk_mesh(s, c);
            }
        }
        self.rebuild_water(usize::MAX);
        Ok(())
    }

    /// Scene dynamic bodies float, sink and drift in earthwork water, as
    /// mechanics bodies do: buoyancy for the submerged fraction of their
    /// height, quadratic drag against the current and angular damping.
    pub(crate) fn float_in_earthwork_water(&mut self) {
        if self.earthwork.document.simulated_water().is_none() {
            return;
        }
        let dt = super::FIXED_DT;
        let handles: Vec<RigidBodyHandle> = self.handles.values().copied().collect();
        for handle in handles {
            let Some(body) = self.bodies.get(handle) else {
                continue;
            };
            if !body.is_dynamic() {
                continue;
            }
            let Some(&collider) = body.colliders().first() else {
                continue;
            };
            let Some(c) = self.colliders.get(collider) else {
                continue;
            };
            let half = c.compute_aabb().half_extents().y.max(0.01);
            let volume = c.shape().mass_properties(1.).mass();
            let t = body.translation();
            let p = glam::Vec3::new(t.x, t.y, t.z);
            let Some(m) = self.earthwork.water_medium(p, half) else {
                continue;
            };
            let fraction = ((m.max[1] - (p.y - half)) / (2. * half)).clamp(0., 1.);
            if fraction <= 0. {
                continue;
            }
            let v = body.linvel();
            let v = glam::Vec3::new(v.x, v.y, v.z);
            let flow = glam::Vec3::from(m.flow);
            let relative = v - flow;
            let area = volume.powf(2. / 3.);
            let force = glam::Vec3::Y * 9.81 * m.density * volume * fraction
                - 0.5
                    * m.drag_coefficient
                    * m.density
                    * area
                    * fraction
                    * relative.length()
                    * relative;
            // Bounded like mechanics: one tick never changes the velocity by
            // more than the relative speed plus a few g.
            let limit = body.mass() * (relative.length() + 9.81 * dt * 3.);
            let mut impulse = force * dt;
            if impulse.length() > limit {
                impulse = impulse.normalize() * limit;
            }
            let damping = (1. - m.angular_damping * dt * fraction).max(0.);
            let body = &mut self.bodies[handle];
            let w = *body.angvel() * damping;
            body.set_angvel(w, true);
            body.apply_impulse(vector![impulse.x, impulse.y, impulse.z], true);
        }
    }

    /// Pose of a scene entity or mechanics body by ID.
    pub(crate) fn tool_pose(&self, body: &str) -> Option<(glam::Vec3, glam::Quat)> {
        let handle = self
            .handles
            .get(body)
            .copied()
            .or_else(|| self.mechanics_body_handle(body))?;
        let b = self.bodies.get(handle)?;
        let (t, q) = (b.translation(), b.rotation());
        Some((
            glam::Vec3::new(t.x, t.y, t.z),
            glam::Quat::from_xyzw(q.i, q.j, q.k, q.w),
        ))
    }

    /// Contact force (N) the ground pushed a body with in the last step.
    fn ground_force(&self, handle: RigidBodyHandle) -> f32 {
        let (Some(ground), Some(body)) = (self.earthwork.body, self.bodies.get(handle)) else {
            return 0.;
        };
        let mut impulse = 0.;
        for &c in body.colliders() {
            for pair in self.narrow.contact_pairs_with(c) {
                let other = if pair.collider1 == c {
                    pair.collider2
                } else {
                    pair.collider1
                };
                if self.colliders.get(other).and_then(|o| o.parent()) != Some(ground) {
                    continue;
                }
                for m in &pair.manifolds {
                    impulse += m.points.iter().map(|p| p.data.impulse).sum::<f32>();
                }
            }
        }
        impulse / super::FIXED_DT
    }

    /// Tools on moving bodies dig, push or level where their shapes reach.
    fn work_tools(&mut self) {
        self.earthwork.tools_worked = 0;
        self.earthwork.blades.clear();
        let document = self.earthwork.document.clone();
        for (t, def) in document.tools.iter().enumerate() {
            let pose = self.tool_pose(&def.body);
            let handle = self
                .handles
                .get(&def.body)
                .copied()
                .or_else(|| self.mechanics_body_handle(&def.body));
            let force = match ((def.contact && def.blade.is_none()) || def.grains, handle) {
                (true, Some(h)) => self.ground_force(h),
                _ => 0.,
            };
            let state = &mut self.earthwork.tools[t];
            state.attached = pose.is_some();
            state.pressure_kpa = 0.;
            // Cutting comes in bursts as the ground gives: a short average.
            state.resisting_n *= 0.9;
            let Some((position, rotation)) = pose else {
                state.last = None;
                continue;
            };
            // Rotation about a lift joint can lower the cutting edge
            // while the body's origin barely moves.
            let point = if def.blade.is_some() {
                e::Blade::lip(def, position, rotation)
            } else {
                position
            };
            let moved = state.last.map_or(glam::Vec3::ZERO, |l| point - l);
            state.last = Some(point);
            if let Some(blade) = def.blade {
                let Some(h) = handle else { continue };
                let centre = def.shape.placed(position, rotation).0.centre();
                let Some(grid) = self.earthwork.grids.iter_mut().find(|g| g.contains(centre))
                else {
                    continue;
                };
                self.earthwork.blades.push((h, def.strength));
                let dt = super::FIXED_DT;
                let work = grid.grade(
                    def,
                    blade,
                    &document.materials,
                    position,
                    rotation,
                    moved,
                    dt,
                );
                state.carried = (work.volume, work.mass);
                state.pressure_kpa = work.pressure;
                if work.volume > 0. {
                    self.earthwork.tools_worked += 1;
                }
                if let Some(body) = self.bodies.get_mut(h) {
                    let force = work
                        .force
                        .clamp_length_max(body.mass() * moved.length() / (dt * dt));
                    if force.length_squared() > 0. {
                        body.apply_impulse(vector![force.x, 0., force.z] * dt, true);
                        state.resisting_n += 0.1 * force.length();
                    }
                }
                continue;
            }
            if def.grains {
                if let Some(h) = handle {
                    self.work_grain_tool(t, h, force, position, rotation);
                }
                continue;
            }
            if moved.length() / super::FIXED_DT < def.min_speed {
                continue;
            }
            // Characters do not turn their bodies: such a tool faces the way
            // its body moves across the ground.
            let rotation = match def.heading {
                e::ToolHeading::Body => rotation,
                e::ToolHeading::Motion if moved.x.hypot(moved.z) > 1e-5 => {
                    glam::Quat::from_rotation_y(moved.x.atan2(moved.z))
                }
                e::ToolHeading::Motion => continue,
            };
            let (shape, yaw) = def.shape.placed(position, rotation);
            let Some(site) = self
                .earthwork
                .grids
                .iter()
                .position(|g| g.contains(shape.centre()))
            else {
                continue;
            };
            let heading = match &shape {
                e::Shape::Box { yaw_degrees, .. } => *yaw_degrees,
                _ => yaw,
            };
            let action = match def.mode {
                e::ToolMode::Dig => {
                    if state.load.iter().sum::<f32>() >= def.capacity_m3 {
                        continue;
                    }
                    e::Action::Dig {
                        site: None,
                        shape: shape.clone(),
                        strength: def.strength,
                    }
                }
                e::ToolMode::Push => e::Action::Push {
                    site: None,
                    centre: shape.centre().to_array(),
                    half_extents: shape.footprint(),
                    yaw_degrees: heading,
                    height: shape.bottom(),
                    strength: def.strength,
                },
                e::ToolMode::Level => e::Action::Level {
                    site: None,
                    centre: shape.centre().to_array(),
                    half_extents: shape.footprint(),
                    yaw_degrees: heading,
                    height: shape.bottom(),
                    strength: def.strength,
                },
            };
            // A contact tool cuts only what it presses hard enough.
            let resistance = if def.contact {
                let [hx, hz] = shape.footprint();
                let area = match shape {
                    e::Shape::Box { .. } => 4. * hx * hz,
                    _ => std::f32::consts::PI * hx * hz,
                }
                .max(1e-4);
                let pressure = force / area;
                self.earthwork.tools[t].pressure_kpa = pressure / 1000.;
                let c = shape.centre();
                let top = self.earthwork.grids[site]
                    .top_material(c.x, c.z)
                    .map_or(100e3, |m| e::resistance_pa(&document.materials[m as usize]));
                if pressure < top {
                    continue;
                }
                Some(top)
            } else {
                None
            };
            let grid = &mut self.earthwork.grids[site];
            let Ok(bounds) = e::action_window(grid, &action, true) else {
                continue;
            };
            let room = (def.capacity_m3 - self.earthwork.tools[t].load.iter().sum::<f32>()).max(0.);
            let outcome = e::apply_window(grid, &document.materials, &action, bounds, Some(room));
            // The work of cutting (resistance × volume) comes out of the
            // body's motion: a force against it, never more than stops it.
            if resistance.is_some()
                && let Some(body) = handle.and_then(|h| self.bodies.get_mut(h))
            {
                let cut: f32 = outcome.removed.values().sum();
                let mut work: f32 = outcome
                    .removed
                    .iter()
                    .filter_map(|(id, v)| {
                        let m = document.material(id)?;
                        Some(e::resistance_pa(&document.materials[m]) * v)
                    })
                    .sum();
                let velocity = body.linvel();
                let speed = velocity.norm();
                if def.mode == e::ToolMode::Push {
                    // The pile a blade pushes was paid for when first cut:
                    // moving it again costs only its sliding friction.
                    let state = &mut self.earthwork.tools[t];
                    let (volume, mass) = state.carried;
                    let again = volume.min(cut);
                    if cut > 0. {
                        work *= (cut - again) / cut;
                    }
                    work +=
                        mass * (again / volume.max(1e-6)) * 9.81 * 0.6 * speed * super::FIXED_DT;
                    state.carried = (outcome.added.values().sum(), outcome.mass_kg);
                }
                if work > 0. && speed > 1e-4 {
                    let impulse = (work / speed).min(body.mass() * speed);
                    body.apply_impulse(-velocity * (impulse / speed), true);
                    self.earthwork.tools[t].resisting_n += 0.1 * impulse / super::FIXED_DT;
                }
            }
            if def.mode == e::ToolMode::Dig {
                for (id, v) in &outcome.removed {
                    if let Some(m) = document.material(id) {
                        self.earthwork.tools[t].load[m] += v;
                    }
                }
            }
            if outcome.columns > 0 {
                self.earthwork.tools_worked += 1;
            }
        }
    }

    /// Rebuilds up to `limit` stale water meshes.
    fn rebuild_water(&mut self, limit: usize) {
        let Some(params) = self.earthwork.document.simulated_water() else {
            return;
        };
        let started = std::time::Instant::now();
        let mut rebuilt = 0;
        for s in 0..self.earthwork.grids.len() {
            let grid = &mut self.earthwork.grids[s];
            for c in 0..grid.chunks_x * grid.chunks_z {
                if rebuilt >= limit {
                    break;
                }
                if !grid.water.stale[c] {
                    continue;
                }
                self.earthwork.water_meshes[s][c] = WaterMesh::new(grid, c, params);
                e::water::mark_meshed(grid, c % grid.chunks_x, c / grid.chunks_x);
                rebuilt += 1;
            }
        }
        self.earthwork.water_rebuilt = rebuilt;
        self.earthwork.water_mesh_ms = started.elapsed().as_secs_f32() * 1000.;
    }

    /// Granular stones over a site become its ground: resting ones after
    /// their rule's rest time, and the slowest moving ones while too many move.
    fn absorb_stones(&mut self) {
        self.earthwork.absorbed = 0;
        let rules = &self.earthwork.document.absorb;
        if rules.is_empty() || !self.granular.is_active() || self.granular.halted.is_some() {
            return;
        }
        let Some(world) = self.granular.world.as_mut() else {
            return;
        };
        let granular = &self.granular.document;
        let document = &self.earthwork.document;
        let unit = world.unit_m;
        let tick = self.tick;
        let rule_for = |material: u16| {
            rules
                .iter()
                .position(|r| granular.material_matches(material as usize, &r.stones))
        };
        let site_at = |p: glam::Vec3| self.earthwork.grids.iter().position(|g| g.contains(p));
        // (stone index, rule, site)
        let mut chosen: Vec<(usize, usize, usize)> = Vec::new();
        let mut moving: Vec<(f32, usize, usize, usize)> = Vec::new();
        let mut seen = std::collections::HashSet::new();
        for (i, s) in world.stones.iter().enumerate() {
            if !s.alive || s.anchored() {
                continue;
            }
            let Some(rule) = rule_for(s.material) else {
                continue;
            };
            let p = s.position * unit;
            let Some(site) = site_at(p) else {
                continue;
            };
            if s.sleeping() {
                seen.insert(s.id);
                let since = *self.earthwork.resting_since.entry(s.id).or_insert(tick);
                let rest = (tick - since) as f32 / 60.;
                if rest >= rules[rule].rest_seconds {
                    chosen.push((i, rule, site));
                }
            } else if self.earthwork.grids[site]
                .height_at(p.x, p.z)
                .is_some_and(|ground| p.y - ground < 1.5)
            {
                // Only stones near the ground: one in the air would vanish.
                moving.push((s.velocity().length() * unit, i, rule, site));
            }
        }
        self.earthwork
            .resting_since
            .retain(|id, _| seen.contains(id));
        if let Some(limit) = document.max_moving_stones
            && moving.len() > limit as usize
        {
            moving.sort_by(|a, b| a.0.total_cmp(&b.0));
            let excess = moving.len() - limit as usize;
            chosen.extend(moving[..excess].iter().map(|&(_, i, r, s)| (i, r, s)));
        }
        chosen.truncate(document.absorb_budget as usize);
        for &(i, rule, site) in &chosen {
            let s = &world.stones[i];
            let template = &world.templates[s.template as usize];
            let into = &document.materials[document.material(&rules[rule].material).unwrap()];
            let volume =
                template.volume_m3 * world.materials[s.material as usize].density / into.density;
            let p = s.position * unit;
            let grid = &mut self.earthwork.grids[site];
            let radius = (volume.cbrt() * 0.9).max(grid.cell * 0.75);
            let dump = e::Action::Dump {
                site: None,
                centre: p.to_array(),
                radius,
                load: vec![e::Load {
                    material: into.id.clone(),
                    volume,
                }],
            };
            if e::apply(grid, &document.materials, &dump)
                .is_ok_and(|o| o.spilled == 0. && o.columns > 0)
            {
                self.earthwork.absorbed += 1;
                world.remove_quietly(i, "absorbed");
                self.earthwork.resting_since.remove(&world.stones[i].id);
            }
        }
        self.earthwork.absorbed_total += self.earthwork.absorbed as u64;
    }

    /// Rebuilds up to `limit` stale chunks: mesh and height-field collider.
    fn rebuild_earthwork(&mut self, limit: usize) {
        let mut rebuilt = 0;
        let body = self.earthwork.body.unwrap();
        for s in 0..self.earthwork.grids.len() {
            let walls = self.earthwork.document.sites[s].walls;
            let (cx_n, cz_n) = (
                self.earthwork.grids[s].chunks_x,
                self.earthwork.grids[s].chunks_z,
            );
            for c in 0..cx_n * cz_n {
                if rebuilt >= limit {
                    break;
                }
                if !self.earthwork.grids[s].stale[c] {
                    continue;
                }
                let (cx, cz) = (c % cx_n, c / cx_n);
                let _ = walls;
                self.new_chunk_mesh(s, c);
                let grid = &self.earthwork.grids[s];
                let (x0, x1, z0, z1, heights) = e::chunk_heights(grid, cx, cz);
                let (cols, rows) = (x1 - x0, z1 - z0);
                let collider = (cols >= 2 && rows >= 2).then(|| {
                    let matrix = DMatrix::from_vec(rows, cols, heights);
                    let width = (cols - 1) as f32 * grid.cell;
                    let depth = (rows - 1) as f32 * grid.cell;
                    // Height fields are centred: place the middle of the
                    // column centres it spans.
                    let centre = vector![
                        grid.origin.x + (x0 as f32 + 0.5) * grid.cell + width * 0.5,
                        grid.origin.y,
                        grid.origin.z + (z0 as f32 + 0.5) * grid.cell + depth * 0.5
                    ];
                    let mut b = ColliderBuilder::heightfield(matrix, vector![width, 1., depth])
                        .translation(centre)
                        .friction(0.8);
                    if self
                        .earthwork
                        .document
                        .materials
                        .iter()
                        .any(|m| m.friction.is_some())
                        || self
                            .earthwork
                            .document
                            .tools
                            .iter()
                            .any(|t| t.blade.is_some())
                    {
                        // Friction from the material under each contact.
                        b = b.active_hooks(ActiveHooks::MODIFY_SOLVER_CONTACTS);
                    }
                    b.build()
                });
                if let Some(old) = self.earthwork.colliders[s][c].take() {
                    self.colliders
                        .remove(old, &mut self.islands, &mut self.bodies, false);
                }
                if let Some(collider) = collider {
                    let h = self
                        .colliders
                        .insert_with_parent(collider, body, &mut self.bodies);
                    self.broad.set_aabb(
                        &IntegrationParameters::default(),
                        h,
                        self.colliders[h].compute_aabb(),
                    );
                    self.earthwork.colliders[s][c] = Some(h);
                }
                self.earthwork.grids[s].stale[c] = false;
                rebuilt += 1;
            }
        }
        self.earthwork.rebuilt = rebuilt;
        self.earthwork.rebuilt_total += rebuilt as u64;
    }

    /// The chunks to draw, reusing `out` (the frame keeps it between frames).
    /// The chunks to draw from `eye`, each at the level its distance calls
    /// for, reusing `out` (the frame keeps it between frames).
    pub(crate) fn earthwork_chunks(
        &self,
        eye: glam::Vec3,
        out: &mut Vec<crate::render_earthwork::Chunk>,
    ) {
        let r = &self.earthwork;
        e::drawn::draw(&r.document, &r.grids, &r.meshes, &r.water_meshes, eye, out);
        self.draw_loose(out);
    }

    /// Chunks that differ from the document, as remote views receive them.
    pub(crate) fn earthwork_feed(&self, previous: Option<&e::mirror::Shared>) -> e::mirror::Shared {
        let r = &self.earthwork;
        let empty = e::mirror::Shared::new();
        e::mirror::capture(
            &r.grids,
            &r.meshes,
            &r.water_meshes,
            previous.unwrap_or(&empty),
        )
    }

    /// Sum the authoritative stores once, before rounding for display.
    /// HELD is a flag on a live grain, never another copy of its mass.
    fn earthwork_inventory(&self, ground: &[Vec<f64>], surface: f64) -> Value {
        let r = &self.earthwork;
        let materials = &r.document.materials;
        let mut suspended = vec![0.; materials.len()];
        if r.document
            .water
            .as_ref()
            .is_some_and(|w| w.erosion.is_some())
        {
            for grid in &r.grids {
                e::suspended_volumes(grid, &mut suspended);
            }
        }
        let mut loose = vec![0.; materials.len()];
        let mut water = 0.;
        if let Some(settings) = r.document.loose {
            let volume = f64::from(settings.grain_volume());
            for &kind in &r.grains.kind {
                if kind == e::loose::WATER {
                    water += volume;
                } else {
                    loose[kind as usize] += volume;
                }
            }
        }
        let mut dry_mass = 0.;
        let mut solids = serde_json::Map::new();
        for (m, material) in materials.iter().enumerate() {
            let soil: f64 = ground.iter().map(|site| site[m]).sum();
            let tools: f64 = r.tools.iter().map(|t| f64::from(t.load[m])).sum();
            let total = soil + tools + loose[m] + suspended[m];
            let mass = total * f64::from(material.density);
            dry_mass += mass;
            solids.insert(
                material.id.clone(),
                json!({
                    "ground_m3": soil, "tools_m3": tools, "grains_m3": loose[m],
                    "suspended_m3": suspended[m], "total_m3": total, "dry_mass_kg": mass,
                }),
            );
        }
        let pore: f64 = r.grains.pore.iter().copied().map(f64::from).sum();
        let carried: f64 = r
            .tools
            .iter()
            .flat_map(|t| &t.wet)
            .map(|w| f64::from(w.pore))
            .sum();
        let weather: f64 = r.grids.iter().filter_map(|g|
            g.weather.as_ref().map(|w| w.storage(g.cell).iter().sum::<f64>())).sum();
        let total = surface + water + pore + carried + weather;
        let density = r
            .document
            .water
            .as_ref()
            .map_or(1000., |w| w.medium.density);
        let mut mass = total * f64::from(density);
        let mut components = serde_json::Map::new();
        if let Some(w) = r.document.simulated_water() {
            for (i, l) in w.liquids.iter().enumerate() {
                let surface = r
                    .grids
                    .iter()
                    .map(|g| {
                        g.water.parts[i].iter().copied().map(f64::from).sum::<f64>()
                            * f64::from(g.cell * g.cell)
                    })
                    .sum::<f64>();
                let grains = r
                    .grains
                    .liquids
                    .iter()
                    .map(|v| f64::from(v[i]))
                    .sum::<f64>();
                let tools = r
                    .tools
                    .iter()
                    .flat_map(|t| &t.wet)
                    .map(|v| f64::from(v.liquids[i]))
                    .sum::<f64>();
                let amount = surface + grains + tools;
                mass += amount * (f64::from(l.density) - f64::from(density));
                components.insert(
                    l.id.clone(),
                    json!({"surface_m3":surface, "grains_m3":grains,
                    "tools_pore_m3":tools, "total_m3":amount}),
                );
            }
        }
        json!({
            "materials": solids, "dry_mass_kg": dry_mass,
            "water": {"surface_m3": surface, "grains_m3": water, "pore_m3": pore,
                "tools_pore_m3": carried, "weather_m3": weather, "total_m3": total, "mass_kg": mass, "components": components}
        })
    }

    pub fn inspect_earthwork(&self) -> Value {
        let r = &self.earthwork;
        let materials = &r.document.materials;
        let ground: Vec<_> = r
            .grids
            .iter()
            .map(|g| e::ground_volumes(g, materials.len()))
            .collect();
        let surface: Vec<_> = r
            .grids
            .iter()
            .map(|g| {
                if r.document.water.is_some() {
                    e::water::volume(g)
                } else {
                    0.
                }
            })
            .collect();
        json!({
            "inventory": self.earthwork_inventory(&ground, surface.iter().sum()),
            "sites": r.document.sites.iter().zip(&r.grids).enumerate().map(|(i, (s, g))| json!({
                "id": s.id,
                "cells": s.cells,
                "cell_size": s.cell_size,
                "chunks": g.chunks_x * g.chunks_z,
                "stored_chunks": s.chunks.len(),
                "changed_chunks": g.changed.iter().filter(|c| **c).count(),
                "stale_chunks": g.stale.iter().filter(|c| **c).count(),
                "settling_columns": g.active(),
                "volumes_m3": materials.iter().zip(&ground[i]).map(|(m, v)|
                     (m.id.clone(), json!((v * 1000.).round() / 1000.))).collect::<serde_json::Map<_, _>>(),
                "water_mode": match &r.document.water {
                    None => "off", Some(w) if w.visual_only => "visual", _ => "simulated",
                },
                "weather": g.weather.as_ref().map(|w| w.inspect(g.cell)),
                "water_field_bytes": g.water.storage_bytes(),
                "mixture_field_bytes": g.water.mixture_bytes(),
                "liquid_volumes_m3": g.water.volumes(g.cell * g.cell),
                "erosion_field_bytes": g.water.erosion_bytes(),
                "water": r.document.simulated_water().is_some().then(|| json!({
                    "last_balance": g.water.balance,
                    "displaced_m3": g.water.displaced_volume(g.cell),
                    "volume_m3": (surface[i] * 1000.).round() / 1000.,
                    "wet_chunks": g.water.wet.iter().filter(|w| **w).count(),
                    "stored_chunks": s.water.len(),
                    "last_substeps": g.water.substeps,
                    "last_cells": g.water.cells,
                    "last_solve_ms": g.water.solve_ms,
                    "last_step_ms": g.water.step_ms,
                    "erosion": r.document.water.as_ref().is_some_and(|w| w.erosion.is_some()).then(|| json!({
                        "eroded_m3": g.water.eroded_m3,
                        "deposited_m3": g.water.deposited_m3,
                        "suspended_m3": e::water::suspended(g),
                        "last_ms": g.water.erosion_ms,
                    })),
                })),
            })).collect::<Vec<_>>(),
            "water_meshes_rebuilt": r.water_rebuilt,
            "tools": r.document.tools.iter().zip(&r.tools).map(|(t, s)| json!({
                "id": t.id,
                "body": t.body,
                "attached": s.attached,
                "pressure_kpa": (t.contact || t.grains).then_some(s.pressure_kpa),
                "resisting_n": (t.contact || t.grains).then_some(s.resisting_n),
                "load_pore_water_m3": s.wet.iter().map(|w| f64::from(w.pore)).sum::<f64>(),
                "load_m3": r.document.materials.iter().zip(&s.load)
                    .filter(|(_, v)| **v > 0.)
                    .map(|(m, v)| (m.id.clone(), json!(v)))
                    .collect::<serde_json::Map<_, _>>(),
            })).collect::<Vec<_>>(),
            "tools_working": r.tools_worked,
            "water_mesh_ms": r.water_mesh_ms,
            "last_tick": {"settled_columns": r.settled, "rebuilt_chunks": r.rebuilt, "absorbed_stones": r.absorbed},
            "absorbed_stones_total": r.absorbed_total,
            "loose": self.inspect_loose(),
            "rebuilt_chunks_total": r.rebuilt_total,
            "halted": r.halted,
        })
    }

    pub fn sample_earthwork(
        &self,
        points: &[[f32; 2]],
        site: Option<&str>,
    ) -> crate::model::Result<Value> {
        let r = &self.earthwork;
        let pick = |x: f32, z: f32| -> Option<usize> {
            match site {
                Some(id) => r.document.site(id),
                None => r
                    .grids
                    .iter()
                    .position(|g| g.contains(glam::Vec3::new(x, 0., z))),
            }
        };
        if let Some(id) = site
            && r.document.site(id).is_none()
        {
            return Err(crate::model::invalid(format!(
                "Unknown earthwork site `{id}`"
            )));
        }
        Ok(json!(points.iter().map(|&[x, z]| match pick(x, z) {
            Some(s) => {
                let g = &r.grids[s];
                let mut out = json!({"site": r.document.sites[s].id, "ground": e::sample(g, &r.document.materials, x, z)});
                if r.document.simulated_water().is_some() && g.contains(glam::Vec3::new(x, 0., z)) {
                    let i = (((x - g.origin.x) / g.cell) as usize).min(g.nx - 1);
                    let k = (((z - g.origin.z) / g.cell) as usize).min(g.nz - 1);
                    let c = k * g.nx + i;
                    out["water_depth"] = json!(g.water.depth[c]);
                    if let Some(w) = r.document.simulated_water().filter(|_| !g.water.parts.is_empty()) {
                        out["mixture"] = g.water.sample(c, w);
                    }
                    out["excluded_height_m"] = json!(g.water.exclusion(c));
                    let at = e::water::at(g, glam::Vec3::new(x,0.,z));
                    out["surface_y_m"] = json!(at.map(|(y,_,_)| y));
                    out["flow_m_s"] = json!(at.map_or([0.;3], |(_,_,v)| v.to_array()));
                }
                if let (Some(w), Some(config), Some(c)) =
                    (&g.weather, &r.document.weather, g.column_at(x, z)) {
                    out["weather"] = w.sample(config, self.tick, g, c);
                }
                if let Some(c) = g.column_at(x, z).filter(|_| r.document.loose.is_some()) {
                    out["moisture"] = json!(g.moisture[c]);
                }
                out
            }
            None => Value::Null,
        }).collect::<Vec<_>>()))
    }
}
