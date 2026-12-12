//! Earthwork sites inside the simulation: the column grids, one height-field
//! collider per chunk, and chunk meshes rebuilt only where the ground changed.
use super::Simulation;
use crate::earthwork::{self as e, Document, Grid};
use rapier3d::na::DMatrix;
use rapier3d::prelude::*;
use serde_json::{Value, json};
use std::sync::Arc;

/// One chunk's triangles, shared with the renderer until the chunk changes;
/// the revision tells the renderer when to upload again.
#[derive(Default, Clone)]
pub(crate) struct ChunkMesh {
    pub revision: u64,
    /// Full detail, then every 2nd, 4th and 8th column, each built the first
    /// time a view needs it.
    pub levels: [std::sync::OnceLock<Arc<Vec<crate::render::Vertex>>>; LEVELS],
    pub centre: glam::Vec3,
    pub radius: f32,
}

static NEXT_REVISION: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
const LEVELS: usize = 4;
/// Columns across the full-detail distance; each level doubles it.
const DETAIL_COLUMNS: f32 = 40.;

#[derive(Default)]
pub(crate) struct Runtime {
    pub document: Arc<Document>,
    pub grids: Vec<Grid>,
    slopes: Vec<f32>,
    meshes: Vec<Vec<ChunkMesh>>,
    colliders: Vec<Vec<Option<ColliderHandle>>>,
    body: Option<RigidBodyHandle>,
    pub halted: Option<String>,
    /// Last tick: columns settled and chunks rebuilt.
    pub settled: usize,
    pub rebuilt: usize,
    pub rebuilt_total: u64,
    revision: u64,
    /// Tick each sleeping stone was first seen asleep, by stone ID.
    resting_since: std::collections::HashMap<u64, u64>,
    pub absorbed: usize,
    pub absorbed_total: u64,
    /// Water surface per site and chunk, rebuilt when the water moved.
    water_meshes: Vec<Vec<WaterMesh>>,
    pub water_rebuilt: usize,
    pub water_mesh_ms: f32,
}

#[derive(Default, Clone)]
struct WaterMesh {
    revision: u64,
    centre: glam::Vec3,
    vertices: Arc<Vec<crate::render::Vertex>>,
}

impl Runtime {
    pub fn is_active(&self) -> bool {
        !self.grids.is_empty()
    }
}

impl Simulation {
    pub(crate) fn insert_earthwork(&mut self) {
        let document = self.scene.earthwork.clone();
        self.earthwork = Runtime {
            document: document.clone(),
            slopes: e::slopes(&document.materials),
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
            Ok(grids) => {
                self.earthwork.meshes = grids
                    .iter()
                    .map(|g| vec![ChunkMesh::default(); g.chunks_x * g.chunks_z])
                    .collect();
                self.earthwork.colliders = grids
                    .iter()
                    .map(|g| vec![None; g.chunks_x * g.chunks_z])
                    .collect();
                self.earthwork.water_meshes = grids
                    .iter()
                    .map(|g| vec![WaterMesh::default(); g.chunks_x * g.chunks_z])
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
        // Validate everything before changing anything.
        let mut targets = Vec::with_capacity(actions.len());
        for a in actions {
            a.validate(&document)?;
            targets.push(e::site_for(&document, &self.earthwork.grids, a)?);
        }
        let mut out = Vec::with_capacity(actions.len());
        for (a, &site) in actions.iter().zip(&targets) {
            let outcome = e::apply(&mut self.earthwork.grids[site], &document.materials, a)?;
            out.push(json!({"site": document.sites[site].id, "outcome": outcome}));
        }
        Ok(out)
    }

    /// Settles until nothing moves or the visit limit is reached, then
    /// rebuilds every stale chunk. For edits made while paused.
    pub(crate) fn settle_earthwork_fully(&mut self, limit: usize) -> usize {
        let mut visited = 0;
        for grid in &mut self.earthwork.grids {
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
        let mut budget = self.earthwork.document.settle_budget as usize;
        let mut settled = 0;
        for grid in &mut self.earthwork.grids {
            let n = e::settle(grid, &self.earthwork.slopes, budget);
            budget -= n;
            settled += n;
        }
        self.earthwork.settled = settled;
        self.rebuild_earthwork(self.earthwork.document.chunk_budget as usize);
        if let Some(water) = self.earthwork.document.water.clone() {
            let dt = super::FIXED_DT;
            for s in &water.sources {
                let p = glam::Vec3::new(s.centre[0], 0., s.centre[1]);
                let site = match &s.site {
                    Some(id) => self.earthwork.document.site(id),
                    None => self.earthwork.grids.iter().position(|g| g.contains(p)),
                };
                if let Some(site) = site {
                    let grid = &mut self.earthwork.grids[site];
                    e::water::pour(grid, s.centre[0], s.centre[1], s.radius, s.rate * dt);
                }
            }
            for grid in &mut self.earthwork.grids {
                e::water::step(grid, &water, dt);
            }
            self.rebuild_water(water.mesh_budget as usize);
        }
    }

    /// Rebuilds up to `limit` stale water meshes.
    fn rebuild_water(&mut self, limit: usize) {
        let Some(params) = self.earthwork.document.water.clone() else {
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
                let (cx, cz) = (c % grid.chunks_x, c / grid.chunks_x);
                let vertices = e::water::chunk_vertices(grid, cx, cz, &params);
                e::water::mark_meshed(grid, cx, cz);
                let centre = vertices
                    .iter()
                    .fold(glam::Vec3::ZERO, |a, v| a + glam::Vec3::from(v.position))
                    / vertices.len().max(1) as f32;
                self.earthwork.water_meshes[s][c] = WaterMesh {
                    revision: NEXT_REVISION.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
                    centre,
                    vertices: Arc::new(vertices),
                };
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
            let volume = template.volume_m3 * into.swell;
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
            if e::apply(grid, &document.materials, &dump).is_ok() {
                world.remove_quietly(i, "absorbed");
                self.earthwork.resting_since.remove(&world.stones[i].id);
            }
        }
        self.earthwork.absorbed = chosen.len();
        self.earthwork.absorbed_total += chosen.len() as u64;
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
                let grid = &self.earthwork.grids[s];
                let (cx, cz) = (c % cx_n, c / cx_n);
                let _ = walls;
                let (x0, x1, z0, z1, heights) = e::chunk_heights(grid, cx, cz);
                let (low, high) = heights
                    .iter()
                    .fold((f32::MAX, f32::MIN), |(a, b), &h| (a.min(h), b.max(h)));
                let lo = grid.origin
                    + glam::Vec3::new(
                        (x0 as f32 + 0.5) * grid.cell,
                        low,
                        (z0 as f32 + 0.5) * grid.cell,
                    );
                let hi = grid.origin
                    + glam::Vec3::new(
                        (x1 as f32 - 0.5) * grid.cell,
                        high,
                        (z1 as f32 - 0.5) * grid.cell,
                    );
                // Unique across simulations: a reset must not reuse the
                // revision a renderer already holds for this chunk.
                self.earthwork.revision =
                    NEXT_REVISION.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                self.earthwork.meshes[s][c] = ChunkMesh {
                    revision: self.earthwork.revision,
                    levels: Default::default(),
                    centre: (lo + hi) * 0.5,
                    radius: (hi - lo).length() * 0.5,
                };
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
                    ColliderBuilder::heightfield(matrix, vector![width, 1., depth])
                        .translation(centre)
                        .friction(0.8)
                        .build()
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
        out.clear();
        let materials = &self.earthwork.document.materials;
        for (s, chunks) in self.earthwork.meshes.iter().enumerate() {
            let grid = &self.earthwork.grids[s];
            let walls = self.earthwork.document.sites[s].walls;
            let near = grid.cell * DETAIL_COLUMNS;
            for (c, chunk) in chunks.iter().enumerate() {
                let distance = (chunk.centre.distance(eye) - chunk.radius).max(0.);
                let level = if distance < near {
                    0
                } else {
                    ((distance / near).log2().floor() as usize + 1).min(LEVELS - 1)
                };
                let vertices = chunk.levels[level].get_or_init(|| {
                    let (cx, cz) = (c % grid.chunks_x, c / grid.chunks_x);
                    Arc::new(e::chunk_vertices(
                        grid,
                        cx,
                        cz,
                        walls,
                        materials,
                        1 << level,
                    ))
                });
                if let Some(w) = self.earthwork.water_meshes.get(s).and_then(|m| m.get(c))
                    && !w.vertices.is_empty()
                {
                    out.push(crate::render_earthwork::Chunk {
                        key: (1 << 63) | ((s as u64) << 32) | c as u64,
                        revision: w.revision,
                        level: 0,
                        centre: w.centre,
                        vertices: w.vertices.clone(),
                    });
                }
                out.push(crate::render_earthwork::Chunk {
                    key: ((s as u64) << 32) | c as u64,
                    // A new level is new data for the renderer too.
                    revision: chunk.revision * LEVELS as u64 + level as u64,
                    level,
                    centre: chunk.centre,
                    vertices: vertices.clone(),
                });
            }
        }
    }

    pub fn inspect_earthwork(&self) -> Value {
        let r = &self.earthwork;
        json!({
            "sites": r.document.sites.iter().zip(&r.grids).map(|(s, g)| json!({
                "id": s.id,
                "cells": s.cells,
                "cell_size": s.cell_size,
                "chunks": g.chunks_x * g.chunks_z,
                "stored_chunks": s.chunks.len(),
                "changed_chunks": g.changed.iter().filter(|c| **c).count(),
                "stale_chunks": g.stale.iter().filter(|c| **c).count(),
                "settling_columns": g.active(),
                "volumes_m3": e::volumes(g, &r.document.materials),
                "water": r.document.water.is_some().then(|| json!({
                    "volume_m3": (e::water::volume(g) * 1000.).round() / 1000.,
                    "wet_chunks": g.water.wet.iter().filter(|w| **w).count(),
                    "stored_chunks": s.water.len(),
                    "last_substeps": g.water.substeps,
                    "last_cells": g.water.cells,
                    "last_solve_ms": g.water.solve_ms,
                    "last_step_ms": g.water.step_ms,
                })),
            })).collect::<Vec<_>>(),
            "water_meshes_rebuilt": r.water_rebuilt,
            "water_mesh_ms": r.water_mesh_ms,
            "last_tick": {"settled_columns": r.settled, "rebuilt_chunks": r.rebuilt, "absorbed_stones": r.absorbed},
            "absorbed_stones_total": r.absorbed_total,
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
                if r.document.water.is_some() && g.contains(glam::Vec3::new(x, 0., z)) {
                    let i = (((x - g.origin.x) / g.cell) as usize).min(g.nx - 1);
                    let k = (((z - g.origin.z) / g.cell) as usize).min(g.nz - 1);
                    out["water_depth"] = json!(g.water.depth[k * g.nx + i]);
                }
                out
            }
            None => Value::Null,
        }).collect::<Vec<_>>()))
    }
}
