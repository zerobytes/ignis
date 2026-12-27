//! Native single-player surface residency. Immutable tile geometry, mutable local frames.
use super::{
    Document, Pose, Sampler, mesh,
    residency::{self, Anchor, Request, Tile},
};
use crate::{
    meshes::{Asset, Instance},
    model::{Light, Result, invalid},
    surfaces::Surface,
};
use glam::DVec3;
use rapier3d::{
    na::{Quaternion, UnitQuaternion},
    prelude::*,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Config {
    pub document: Document,
    pub actor: String,
    /// Absolute radial height of the actor center above the reference sphere.
    pub spawn: Pose,
    pub level: u8,
    pub subdivisions: u16,
    pub physical_radius_meters: f64,
    pub color: [f32; 3],
    #[serde(default)]
    pub material: crate::materials::Material,
    #[serde(default = "compile_default")]
    pub compile_distant_meshes: bool,
}
fn compile_default() -> bool {
    true
}
/// Place a tangent-local offset on the native resident triangle surface.
/// This intentionally includes the discretization used by render and physics.
pub fn ground_pose(config: &Config, pose: Pose, offset: [f64; 2]) -> Result<Pose> {
    config.document.validate()?;
    if config.level > 24
        || !config.subdivisions.is_power_of_two()
        || !(32..=128).contains(&config.subdivisions)
        || offset.iter().any(|v| !v.is_finite() || v.abs() > 100000.)
    {
        return Err(invalid("Invalid planet placement resolution or offset"));
    }
    let original = Anchor::new(&config.document, pose)?;
    let (unit, _) = original.unproject(DVec3::new(offset[0], 0., offset[1]));
    let target = original.transported(&config.document, unit, 0.)?;
    let a = unit.abs();
    use mesh::Face::*;
    let (face, u, v) = if a.x >= a.y && a.x >= a.z {
        if unit.x >= 0. {
            (PositiveX, -unit.z / a.x, unit.y / a.x)
        } else {
            (NegativeX, unit.z / a.x, unit.y / a.x)
        }
    } else if a.y >= a.z {
        if unit.y >= 0. {
            (PositiveY, unit.x / a.y, -unit.z / a.y)
        } else {
            (NegativeY, unit.x / a.y, unit.z / a.y)
        }
    } else if unit.z >= 0. {
        (PositiveZ, unit.x / a.z, unit.y / a.z)
    } else {
        (NegativeZ, -unit.x / a.z, unit.y / a.z)
    };
    let n = 1u32 << config.level;
    let tile = Tile {
        face,
        level: config.level,
        xy: [u, v].map(|v| (((v + 1.) * 0.5 * f64::from(n)).floor() as u32).min(n - 1)),
    };
    let center = tile.direction([0.5, 0.5]);
    let sampler = Sampler::new(&config.document)?;
    let tile_pose = Pose {
        direction: center.to_array(),
        forward: if center.z.abs() < 0.9 {
            DVec3::Z
        } else {
            DVec3::X
        }
        .to_array(),
        altitude_meters: sampler.height(center),
    };
    let anchor = Anchor::new(&config.document, tile_pose)?;
    let compiled = mesh::compile_prepared(
        &config.document,
        &tile.area(config.subdivisions),
        &mesh::Projection::Surface { pose: tile_pose },
        &sampler,
    )?;
    let mut seam = None;
    let mut best_gap = 0.001;
    for t in &compiled.geometry.triangles {
        let [a, b, c] = t.map(|i| {
            anchor.point_in(
                target,
                DVec3::from(compiled.geometry.positions[i as usize].map(f64::from)),
            )
        });
        let d = (b.z - c.z) * (a.x - c.x) + (c.x - b.x) * (a.z - c.z);
        if d.abs() < 1e-16 {
            continue;
        }
        let x = ((b.z - c.z) * (-c.x) + (c.x - b.x) * (-c.z)) / d;
        let y = ((c.z - a.z) * (-c.x) + (a.x - c.x) * (-c.z)) / d;
        let z = 1. - x - y;
        if x >= -1e-7 && y >= -1e-7 && z >= -1e-7 {
            return Ok(Pose {
                altitude_meters: x * a.y + y * b.y + z * c.y,
                ..target.pose
            });
        }
        // The local mesh is projected to f32 with a 1 mm error budget.
        // At an exact tile edge the last vertex can round just inside its
        // own tile. Use a metric tolerance independent of refinement depth,
        // and always prefer an actual containing face.
        let weights = DVec3::new(x, y, z).max(DVec3::ZERO);
        let nearest = (a * weights.x + b * weights.y + c * weights.z)
            / weights.element_sum();
        let gap = nearest.x.hypot(nearest.z);
        if gap < best_gap {
            best_gap = gap;
            seam = Some(Pose { altitude_meters: nearest.y, ..target.pose });
        }
    }
    seam.ok_or_else(|| invalid("Planet placement is outside native terrain triangles"))
}

struct Resource {
    bed: Arc<Vec<[f32; 3]>>,
    channel_stones: usize,
    obstacles: Vec<super::hydrography::Obstacle>,
    ground_triangles: usize,
    water: Vec<super::hydrography::Batch>,
    anchor: Anchor,
    asset: Asset,
    shape: Option<SharedShape>,
    pack: Option<crate::distant::Pack>,
    normals: Arc<Vec<[f32; 3]>>,
}
pub(crate) struct World {
    pub channel_wake_strength: f32,
    pub channel_materials: Option<Arc<crate::render::channel::Images>>,
    last_prepare_ms: f64,
    pub config: Config,
    pub contact: Option<super::contact::State>,
    pub(crate) sampler: Sampler,
    pub anchor: Anchor,
    pub actor_pose: Pose,
    pub meshes: crate::meshes::Document,
    pub packs: Arc<Vec<crate::distant::Pack>>,
    pub normals: Vec<Arc<Vec<[f32; 3]>>>,
    pub bed_layers: Vec<Arc<Vec<[f32; 3]>>>,
    pub surfaces: Vec<Surface>,
    cache: BTreeMap<Tile, Resource>,
    visual: Vec<Tile>,
    physical: Vec<Tile>,
    planned_at: Pose,
    pub visual_radius: f64,
    atmosphere_radius: f64,
    pub horizon: Option<super::horizon::Horizon>,
    pub grass: Option<super::grass::State>,
    pub environment: Option<Arc<super::environment::State>>,
    pub(super) precipitation: Option<super::precipitation::State>,
    initial_up: DVec3,
    initial_forward: DVec3,
    principal_angle: f64,
    pub meridian_progress: f64,
    pub(super) global_light: DVec3,
    pub rebases: u64,
    pub births: u64,
    pub retirements: u64,
    pub distance: f64,
    pub angular_path: f64,
    pub faces: BTreeSet<mesh::Face>,
}
fn transform(anchor: Anchor, next: Anchor) -> ([f32; 3], [f32; 4]) {
    (
        anchor.origin_in(next).as_vec3().to_array(),
        anchor.rotation_to(next).as_quat().to_array(),
    )
}
fn surface(id: String, resource: &Resource, anchor: Anchor) -> Surface {
    let (p, q) = transform(resource.anchor, anchor);
    Surface {
        id: id.clone(),
        asset: id,
        shape: resource
            .shape
            .as_ref()
            .expect("prepared physical tile")
            .clone(),
        pose: Isometry::from_parts(
            Translation::from(p),
            UnitQuaternion::new_normalize(Quaternion::new(q[3], q[0], q[1], q[2])),
        ),
    }
}
impl World {
    fn atmospheric_radius(
        config: &Config,
        light: &Light,
        air: crate::atmosphere::Atmosphere,
    ) -> f64 {
        // Same diffuse kernel as the shader (no dielectric/metal/transmission/IBL).
        // A=B for this background. Both this terrain and any terrain behind it
        // obey the same upper bound: missing-surface error <= 2*C*T(d).
        let upper =
            crate::distant::selection::bound(&config.material, glam::Vec3::from(config.color));
        let illumination = light.ambient + (1. - light.ambient) * light.direct_intensity;
        let contrast = f64::from((upper.max_element() * illumination).max(1.)) * 1.001;
        let epsilon = f64::from(air.color_error) * 0.1;
        (2. * contrast / epsilon).ln() / f64::from(air.density)
    }

    /// Use the same camera allowance as the resident terrain plan. The camera
    /// may leave the player, but filming never moves the anchor or loads tiles.
    pub(crate) fn validate_shot(&self, camera: &crate::model::Camera, light: &Light) -> Result<()> {
        if glam::Vec3::from(camera.position).length() > 125. {
            return Err(invalid("Keep the surface camera within 125 m of the local anchor"));
        }
        if self.horizon.is_none()
            && let Some(air) = light.atmosphere
            && Self::atmospheric_radius(&self.config, light, air) > self.atmosphere_radius
        {
            return Err(invalid("Shot illumination exceeds the resident terrain coverage"));
        }
        Ok(())
    }

    pub fn new(config: Config, light: &Light, half_height: f32) -> Result<Self> {
        config.document.validate()?;
        config.material.validate()?;
        light.validate()?;
        if config.level > 24
            || !config.subdivisions.is_power_of_two()
            || !(32..=128).contains(&config.subdivisions)
            || !config.physical_radius_meters.is_finite()
            || !(64. ..=2000.).contains(&config.physical_radius_meters)
            || config
                .color
                .iter()
                .any(|v| !v.is_finite() || !(0. ..=1.).contains(v))
        {
            return Err(invalid(
                "Planet runtime requires level0..24, subdivisions32/64/128, physical radius64..2000m and RGB0..1",
            ));
        }
        // This first adapter only omits opaque terrain once it is indistinguishable
        // from the ACTUAL background, not merely once its material can be simplified.
        // Directional shadows only darken terrain, which stays inside the
        // certificate's [0, upper] radiance range, so they are admitted.
        let air=light.atmosphere.ok_or_else(||invalid("Planet residency needs an atmosphere/background coverage certificate; clear-air fallback is not integrated"))?;
        if air.density <= 0.
            || air.color_error <= 0.
            || air.edge_softness.is_some_and(|e| e.active())
            || air.layers.is_some()
            || light.environment.is_some_and(|e| e.intensity > 0.)
            || config.material.transmission > 0.
            || config
                .material
                .reflectance
                .is_some_and(|r| r.f0 > 0. || r.metallic > 0.)
        {
            return Err(invalid(
                "First planet residency adapter requires matching atmosphere/background (no layers), opaque diffuse terrain, no IBL; unsupported visibility is never silently clipped",
            ));
        }
        let visual_radius = Self::atmospheric_radius(&config, light, air);
        if visual_radius > 27000. || visual_radius < config.physical_radius_meters + 128. {
            return Err(invalid(
                "Atmospheric coverage must fit the current30km projection and include physical prefetch; no finite clear-air cutoff is inferred",
            ));
        }
        let spawn_frame = config.spawn.frame()?;
        let actor_pose = Pose {
            direction: spawn_frame.up,
            forward: spawn_frame.forward,
            ..config.spawn
        };
        let spawn_unit = DVec3::from(spawn_frame.up);
        let sampler = Sampler::new(&config.document)?;
        let surface_height = sampler.height(spawn_unit);
        if actor_pose.altitude_meters < surface_height + f64::from(half_height) {
            return Err(invalid(
                "Planet actor center must start above its source surface",
            ));
        }
        config
            .document
            .center
            .translated(
                (spawn_unit * (config.document.radius() + actor_pose.altitude_meters)).to_array(),
            )
            .map_err(|e| invalid(e.to_string()))?;
        let anchor = Anchor::new(
            &config.document,
            Pose {
                altitude_meters: actor_pose.altitude_meters - f64::from(half_height),
                ..actor_pose
            },
        )?;
        let global_light = anchor.basis * DVec3::from(light.direction.map(f64::from));
        let initial_up = anchor.basis.y_axis;
        let initial_forward = -anchor.basis.z_axis;
        let mut out = Self {
            contact: None,
            channel_materials: None,
            channel_wake_strength: 1.,
            last_prepare_ms: 0.,
            config,
            sampler,
            anchor,
            actor_pose,
            meshes: Default::default(),
            packs: Default::default(),
            normals: vec![],
            bed_layers: vec![],
            surfaces: vec![],
            cache: BTreeMap::new(),
            visual: vec![],
            physical: vec![],
            planned_at: actor_pose,
            visual_radius,
            atmosphere_radius: visual_radius,
            horizon: None,
            grass: None,
            environment: None,
            precipitation: None,
            initial_up,
            initial_forward,
            principal_angle: 0.,
            meridian_progress: 0.,
            global_light,
            rebases: 0,
            births: 0,
            retirements: 0,
            distance: 0.,
            angular_path: 0.,
            faces: BTreeSet::new(),
        };
        out.prepare(true)?;
        Ok(out)
    }
    pub fn set_environment(&mut self, environment: Arc<super::environment::State>) -> Result<()> {
        let previous = self.environment.replace(environment);
        if let Err(error) = self.prepare(true) {
            self.environment = previous;
            return Err(error);
        }
        self.precipitation = self.environment.as_ref()
            .and_then(|env| env.config.visual_precipitation)
            .map(|event| super::precipitation::State::new(event.into()));
        Ok(())
    }
    fn refresh_props(&mut self) {
        if let Some(e) = &self.environment {
            e.refresh_instances(
                self.anchor, self.visual_radius, &mut self.meshes, self.visual.len(),
            );
        } else {
            self.meshes.instances.truncate(self.visual.len());
        }
    }
    pub fn set_horizon(&mut self, horizon: Option<super::horizon::Horizon>) -> Result<()> {
        if let Some(h) = horizon {
            h.validate()?;
            if f64::from(h.distance_meters) < self.config.physical_radius_meters + 128. {
                return Err(invalid("Finite horizon must include physical prefetch"));
            }
        }
        if self.horizon == horizon {
            return Ok(());
        }
        let previous = (self.horizon, self.visual_radius);
        self.horizon = horizon;
        self.visual_radius =
            horizon.map_or(self.atmosphere_radius, |h| f64::from(h.distance_meters));
        // All geometry is installed atomically by prepare_inner before publishing
        // this view. The existing vertex/tile budgets remain authoritative.
        if let Err(error) = self.prepare(true) {
            (self.horizon, self.visual_radius) = previous;
            return Err(error);
        }
        Ok(())
    }
    pub fn set_grass(
        &mut self,
        config: Option<super::grass::Config>,
        sources: Vec<super::grass::Source>,
    ) -> Result<()> {
        self.set_grass_prepared(config, sources, None)
    }
    pub fn set_grass_prepared(
        &mut self,
        config: Option<super::grass::Config>,
        sources: Vec<super::grass::Source>,
        prepared: Option<&[u8]>,
    ) -> Result<()> {
        if let Some(config) = config {
            config.validate()?;
            let anchor = Anchor::new(&self.config.document, config.center)?;
            let loaded = prepared
                .map(|bytes| super::grass::Templates::load_prepared(bytes, config, &sources))
                .transpose()?
                .flatten();
            let prepared_templates = loaded.is_some();
            let templates = Arc::new(match loaded {
                Some(t) => t,
                None => super::grass::Templates::compile(&sources, config)?,
            });
            let exclusion = self.environment.as_ref()
                .map(|env|super::groundcover::load_for_grass(&self.config,env,config,&templates)).transpose()?.flatten();
            let origin = super::grass::State::desired_origin(config, anchor, self.anchor);
            let (pack, meadow) = self.grass_pack(config, anchor, origin, &templates)?;
            let contact = super::grass::contact_response(&sources)?;
            self.grass = Some(super::grass::State {
                contact,
                prepared_templates,
                exclusion,
                config,
                anchor,
                origin_cells: origin,
                pack,
                meadow,
                templates,
                sources: Arc::new(sources),
            });
        } else {
            self.grass = None;
        }
        Ok(())
    }
    pub fn prepare_grass(&mut self) -> Result<()> {
        let Some(grass) = &self.grass else {
            return Ok(());
        };
        let origin = super::grass::State::desired_origin(grass.config, grass.anchor, self.anchor);
        if origin == grass.origin_cells {
            return Ok(());
        }
        let (pack, meadow) = self.grass_pack(grass.config, grass.anchor, origin, &grass.templates)?;
        let grass = self.grass.as_mut().unwrap();
        grass.pack = pack;
        grass.meadow = meadow;
        grass.origin_cells = origin;
        Ok(())
    }
    fn grass_pack(
        &self,
        config: super::grass::Config,
        region: Anchor,
        origin_cells: [i32; 2],
        templates: &super::grass::Templates,
    ) -> Result<(Arc<crate::surface_field::Pack>, Arc<Vec<[u32; 4]>>)> {
        let spacing = config.spacing();
        let side = (config.half_cells() * 2) as usize;
        let origin = origin_cells.map(|v| v as f32 * spacing);
        // A second, world-locked lattice samples the same resident triangles.
        // Leave room for snapping the near field to its streaming cells.
        const N: usize = crate::surface_field::MEADOW_SIDE;
        let step = (config.fade()[1] * 2.8 + 16.) / (N / 2) as f32;
        let cell = origin_cells.map(|v| {
            (((v + side as i32 / 2) as f32 * spacing) / step).floor() as i32 - N as i32 / 2
        });
        let far_origin = cell.map(|v| v as f32 * step);
        let far = config.rendering.generated();
        let mut terrain = vec![f32::NAN; if far { N * N } else { 0 }];
        let mut inclines = vec![0.; terrain.len()];
        let mut rows = vec![f32::NAN; side * side];
        let mut slopes = vec![0f32; side * side];
        let viewer = DVec3::from(self.actor_pose.direction);
        for (tile, resource) in &self.cache {
            let (center, cone) = tile.cone();
            if viewer.dot(center)
                < (cone
                    + 400_f64.max(f64::from(step) * N as f64 * 0.75)
                        / self.config.document.radius())
                .cos()
            {
                continue;
            }
            let q = resource.anchor.rotation_to(region);
            let offset = resource.anchor.origin_in(region);
            let positions: Vec<_> = resource
                .asset
                .geometry
                .positions
                .iter()
                .map(|p| q * DVec3::from(p.map(f64::from)) + offset)
                .collect();
            let radial = (region.basis.transpose() * viewer).as_vec3();
            for t in &resource.asset.geometry.triangles[..resource.ground_triangles] {
                super::grass::raster_triangle(
                    t.map(|i| positions[i as usize]),
                    origin,
                    spacing,
                    side,
                    &mut rows,
                    &mut slopes,
                    radial,
                );
                if far {
                    super::grass::raster_triangle(
                        t.map(|i| positions[i as usize]),
                        far_origin,
                        step,
                        N,
                        &mut terrain,
                        &mut inclines,
                        radial,
                    );
                }
            }
        }
        let coverage_at = |xz: [f32; 2], y: f32, cosine: f32| {
            let (unit, altitude) =
                region.unproject(DVec3::new(f64::from(xz[0]), f64::from(y), f64::from(xz[1])));
            let mut soil = 1.;
            if let Some(m) = &self.sampler.hydro {
                let water = m.water(unit, altitude);
                if water.depth_m > 0.12 { return 0.; }
                if let Some(bed) = water.bed {
                    soil = (1. - bed.cover).max(0.).powi(2);
                }
            }
            let angle = DVec3::from(config.center.direction)
                .cross(unit)
                .length()
                .atan2(DVec3::from(config.center.direction).dot(unit));
            soil * config.coverage((angle * region.radius) as f32, altitude as f32, cosine)
                * self
                    .environment
                    .as_ref()
                    .map_or(1., |e| e.grass_coverage(unit))
        };
        let mut meadow = Vec::new();
        for (i, &y) in terrain.iter().enumerate() {
            let (x, z) = (i % N, i / N);
            if !y.is_finite() || x + 1 == N || z + 1 == N {
                continue;
            }
            let gx = cell[0] + x as i32;
            let gz = cell[1] + z as i32;
            let seed = crate::surface_field::hash(
                gx as u32 ^ (gz as u32).wrapping_mul(0x9e3779b9) ^ config.seed,
            );
            let xz = [(gx as f32 + 0.5) * step, (gz as f32 + 0.5) * step];
            if (seed & 65535) as f32 / 65536. >= coverage_at(xz, y, inclines[i]) {
                continue;
            }
            // Pack the local grade so the card foot follows the hillside.
            let grade = |h: f32| (((h - y) / step).clamp(-4., 4.) * 8191.) as i16 as u16 as u32;
            let slopes = grade(terrain[i + 1]) | (grade(terrain[i + N]) << 16);
            meadow.push([xz[0].to_bits(), y.to_bits(), xz[1].to_bits(), slopes]);
        }
        let mut heights = vec![0.; side * side];
        let mut mask = vec![0u32; (side * side).div_ceil(32)];
        for z in 0..side {
            for x in 0..side {
                let i = z * side + x;
                let xz = [
                    origin[0] + (x as f32 + 0.5) * spacing,
                    origin[1] + (z as f32 + 0.5) * spacing,
                ];
                let k = ((z / 16) * (side / 16) + x / 16) * 256 + (z % 16) * 16 + x % 16;
                if !rows[i].is_finite() {
                    // Finite interpolation data outside the occupied field. Missing
                    // roots near the player are an error, never silently floated.
                    let player = self.anchor.origin_in(region);
                    if (f64::from(xz[0]) - player.x).hypot(f64::from(xz[1]) - player.z) < 112. {
                        return Err(invalid(
                            "Resident terrain does not cover the nearby grass roots",
                        ));
                    }
                    heights[k] = 0.;
                    continue;
                }
                heights[k] = rows[i];
                let coverage = coverage_at(xz, rows[i], slopes[i]);
                let seed = crate::surface_field::hash(
                    (origin_cells[0] + x as i32) as u32
                        ^ ((origin_cells[1] + z as i32) as u32).wrapping_mul(0x9e3779b9)
                        ^ config.seed,
                );
                if (seed & 65535) as f32 / 65536. < coverage {
                    mask[k / 32] |= 1u32 << (k % 32);
                }
            }
        }
        let pack = super::grass::pack(config, origin_cells, heights, mask, templates);
        pack.validate().map_err(|e| invalid(e.to_string()))?;
        Ok((pack, Arc::new(meadow)))
    }
    fn resource(&self, tile: Tile) -> Result<Resource> {
        let unit = tile.direction([0.5, 0.5]);
        let sampler = &self.sampler;
        let h = sampler.height(unit);
        let heading = if unit.dot(DVec3::Z).abs() < 0.9 {
            DVec3::Z
        } else {
            DVec3::X
        };
        let pose = Pose {
            direction: unit.to_array(),
            forward: heading.to_array(),
            altitude_meters: h,
        };
        let anchor = Anchor::new(&self.config.document, pose)?;
        let compiled = mesh::compile_prepared(
            &self.config.document,
            &tile.area(self.config.subdivisions),
            &mesh::Projection::Surface { pose },
            sampler,
        )?;
        let mut geometry = Arc::try_unwrap(compiled.geometry).expect("unpublished planet geometry");
        // Canonical material domain is tied to the sphere, not the observing frame.
        // Keep it inside the existing authoring coordinate contract.
        let n = usize::from(self.config.subdivisions);
        let mut coordinates = Vec::with_capacity(geometry.positions.len());
        let mut normals = Vec::with_capacity(geometry.positions.len());
        for y in 0..=n {
            for x in 0..=n {
                let unit = tile.direction([x as f64 / n as f64, y as f64 / n as f64]);
                coordinates.push((unit * 4096.).as_vec3().to_array());
                let normal = continuous_normal(sampler, self.config.document.radius(), unit);
                normals.push((anchor.basis.transpose() * normal).as_vec3().to_array());
            }
        }
        for p in &geometry.positions[coordinates.len()..] {
            let (unit, _) = anchor.unproject(glam::Vec3::from(*p).as_dvec3());
            coordinates.push((unit * 4096.).as_vec3().to_array());
            let normal = continuous_normal(sampler, self.config.document.radius(), unit);
            normals.push((anchor.basis.transpose() * normal).as_vec3().to_array());
        }
        let mut bed = Vec::new();
        let water = sampler.hydro.as_ref().map_or_else(Vec::new, |map| {
            super::hydrography::surface(map, anchor, &geometry, &mut bed)
        });
        // Form the water sheet before adding the fixed obstacles. Their tops
        // receive light and collide, but never become new water emitters.
        let ground_triangles = geometry.triangles.len();
        let (channel_stones, obstacles) = if let Some(map) = sampler.hydro.as_ref() {
            super::hydrography::place(map, anchor, &mut geometry, &mut bed, &mut normals, &mut coordinates)?
        } else { (0, Vec::new()) };
        // Authored detail textures own the projection weights.
        if self.config.material.detail.is_some() {
            bed = Vec::new();
        }
        geometry.material_coordinates = Some(coordinates);
        geometry.validate()?;
        let mut material = self.config.material.clone();
        material.rain.get_or_insert(crate::materials::wet::Receiver::Soil);
        for p in [&mut material.pattern, &mut material.secondary_pattern]
            .into_iter()
            .flatten()
        {
            for f in &mut p.frequency {
                *f *= self.config.document.radius() as f32 / 4096.;
            }
        }
        material.validate()?;
        let asset = Asset {
            id: format!("planet_{}", tile.label()),
            geometry: Arc::new(geometry),
            shading: crate::meshes::Shading::Smooth,
            material,
            rig: None,
            clips: vec![],
        };
        let pack = if self.config.compile_distant_meshes {
            crate::distant::compile(&crate::meshes::Document {
                assets: vec![asset.clone()],
                instances: vec![],
                objects: Default::default(),
            })?
            .first()
            .cloned()
        } else {
            None
        };
        Ok(Resource {
            bed: Arc::new(bed),
            channel_stones,
            obstacles,
            ground_triangles,
            water,
            anchor,
            asset,
            shape: None,
            pack,
            normals: Arc::new(normals),
        })
    }
    pub(crate) fn current_column(&self, center: glam::Vec3) -> Option<(f32, f32, glam::Vec3)> {
        let map = self.sampler.hydro.as_ref()?;
        let (unit, _) = self.anchor.unproject(center.as_dvec3());
        let bed = self.sampler.height(unit);
        let water = map.water(unit, bed);
        let depth = water.depth_m;
        Some((
            self.anchor.project(unit, bed + depth).y as f32,
            depth as f32,
            map.current(self.anchor, water),
        ))
    }

    pub(crate) fn fixed_obstacles(&self, out: &mut Vec<super::hydrography::Obstacle>) {
        for tile in self.cache.values().filter(|r| !r.obstacles.is_empty()) {
            let offset = tile.anchor.origin_in(self.anchor).as_vec3();
            let rotation = tile.anchor.rotation_to(self.anchor).as_quat();
            for obstacle in &tile.obstacles {
                let center = rotation * obstacle.center + offset;
                if center.x.hypot(center.z) < 96. {
                    out.push(super::hydrography::Obstacle {
                        center,
                        current: rotation * obstacle.current,
                        ..*obstacle
                    });
                }
            }
        }
    }

    pub(super) fn draw_hydrography(&self, patch: Option<&super::wet::Patch>, out: &mut Vec<super::hydrography::Draw>) {
        if self.sampler.hydro.is_some() {
            super::hydrography::draw(self.cache.values().map(|r| (r.anchor, r.water.as_slice())), self.anchor, patch, out);
        }
    }
    pub fn prepare(&mut self, force: bool) -> Result<bool> {
        let started = std::time::Instant::now();
        let result = self.prepare_inner(force);
        if result.is_ok() {
            self.last_prepare_ms = started.elapsed().as_secs_f64() * 1000.;
        }
        result
    }
    fn prepare_inner(&mut self, force: bool) -> Result<bool> {
        let r = self.config.document.radius() + self.actor_pose.altitude_meters;
        let unit = DVec3::from(self.actor_pose.direction);
        let old_unit = DVec3::from(self.planned_at.direction);
        let moved = (r * (unit - old_unit)
            + old_unit * (self.actor_pose.altitude_meters - self.planned_at.altitude_meters))
            .length();
        if !force && moved < 64. {
            return Ok(false);
        }
        let request = Request {
            pose: self.actor_pose,
            level: self.config.level,
            // Covers 64m since planning + next <=17m step + <=125m player
            // camera offset, body extent and numerical guard. Refresh uses 3D motion.
            visual_radius_meters: self.visual_radius + 512.,
            physical_radius_meters: self.config.physical_radius_meters + 64.,
        };
        let plan = residency::plan(&self.config.document, &request)?;
        let vertices = plan.visual.len() * (usize::from(self.config.subdivisions) + 1).pow(2);
        if vertices > 2_000_000 {
            return Err(invalid(
                "Planet residence exceeds the2M source-vertex memory budget; previous coverage is retained",
            ));
        }
        if !force && plan.visual == self.visual && plan.physical == self.physical {
            self.planned_at = self.actor_pose;
            return Ok(false);
        }
        let visual_changed = force || plan.visual != self.visual;
        let physical: BTreeSet<_> = plan.physical.iter().copied().collect();
        let mut staged = vec![];
        let mut resident_vertices = 0;
        for &tile in &plan.visual {
            if !self.cache.contains_key(&tile) {
                let mut resource = self.resource(tile)?;
                if physical.contains(&tile) {
                    Self::cook(&mut resource)?;
                }
                resident_vertices += resource.asset.geometry.positions.len();
                staged.push((tile, resource));
            } else {
                resident_vertices += self.cache[&tile].asset.geometry.positions.len();
            }
            if resident_vertices > 2_000_000 {
                return Err(invalid("Refined terrain exceeds 2M resident vertices"));
            }
        }
        // Cooking an existing resource adds only a derivation, not live coverage.
        // All fallible work finishes before changing sets or retiring old resources.
        for tile in &plan.physical {
            if let Some(r) = self.cache.get_mut(tile) {
                Self::cook(r)?;
            }
        }
        self.births += staged.len() as u64;
        let before = self.cache.len();
        self.cache
            .retain(|tile, _| plan.visual.binary_search(tile).is_ok());
        self.retirements += (before - self.cache.len()) as u64;
        self.cache.extend(staged);
        self.visual = plan.visual;
        self.physical = plan.physical;
        self.planned_at = self.actor_pose;
        if visual_changed {
            self.bed_layers = self.visual.iter().map(|t| self.cache[t].bed.clone()).collect();
            self.normals = self
                .visual
                .iter()
                .map(|t| self.cache[t].normals.clone())
                .collect();
            self.meshes.assets = self
                .visual
                .iter()
                .map(|t| self.cache[t].asset.clone())
                .collect();
            self.meshes.instances = self
                .visual
                .iter()
                .map(|t| {
                    let r = &self.cache[t];
                    let (position, rotation) = transform(r.anchor, self.anchor);
                    Instance {
                        id: r.asset.id.clone(),
                        asset: r.asset.id.clone(),
                        position,
                        rotation,
                        scale: 1.,
                        color: self.config.color,
                        playback: None,
                        attachment: None,
                    }
                })
                .collect();
            self.packs = Arc::new(
                self.visual
                    .iter()
                    .filter_map(|t| self.cache[t].pack.clone())
                    .collect(),
            );
        }
        if visual_changed
            && let Some(e) = &self.environment {e.append_assets(&mut self.meshes,&mut self.normals);}
        self.refresh_props();
        self.refresh_surfaces();
        Ok(true)
    }
    fn cook(resource: &mut Resource) -> Result<()> {
        if resource.shape.is_none() {
            let g = &resource.asset.geometry;
            resource.shape = Some(
                SharedShape::trimesh(
                    g.positions
                        .iter()
                        .map(|p| point![p[0], p[1], p[2]])
                        .collect(),
                    g.triangles.clone(),
                )
                .map_err(|e| invalid(format!("Planet collision compilation failed: {e}")))?,
            );
        }
        Ok(())
    }
    fn refresh_surfaces(&mut self) {
        if self.surfaces.len() == self.physical.len()
            && self
                .surfaces
                .iter()
                .zip(&self.physical)
                .all(|(s, t)| s.id == self.cache[t].asset.id)
        {
            for (s, t) in self.surfaces.iter_mut().zip(&self.physical) {
                let (p, q) = transform(self.cache[t].anchor, self.anchor);
                s.pose = Isometry::from_parts(
                    Translation::from(p),
                    UnitQuaternion::new_normalize(Quaternion::new(q[3], q[0], q[1], q[2])),
                );
            }
            return;
        }
        self.surfaces.clear();
        self.surfaces.extend(self.physical.iter().map(|t| {
            let r = &self.cache[t];
            surface(r.asset.id.clone(), r, self.anchor)
        }));
    }
    pub(crate) fn limit_flight_descent(&self, target: &mut glam::Vec3, half: f32) -> bool {
        let mut landed = false;
        for tile in &self.surfaces {
            let bounds = tile.shape.compute_aabb(&tile.pose);
            if target.x < bounds.mins.x || target.x > bounds.maxs.x
                || target.z < bounds.mins.z || target.z > bounds.maxs.z
                || target.y - half > bounds.maxs.y + 0.03
            {
                continue;
            }
            let top = bounds.maxs.y + 1.;
            let ray = Ray::new(point![target.x, top, target.z], -Vector::y());
            if let Some(hit) = tile.shape.cast_ray(&tile.pose, &ray, top - bounds.mins.y + 1., false) {
                let floor = top - hit + half + 0.03;
                if target.y <= floor {
                    target.y = floor;
                    landed = true;
                }
            }
        }
        landed
    }
    /// Called only with the position produced by the kinematic step.
    pub fn transport(&mut self, position: [f32; 3], half_height: f32) -> glam::DQuat {
        let old = self.anchor;
        let local = DVec3::from(position.map(f64::from));
        let (unit, height) = old.unproject(local);
        let previous = old.basis.y_axis;
        let principal = unit
            .dot(self.initial_forward)
            .atan2(unit.dot(self.initial_up));
        let delta = (principal - self.principal_angle + std::f64::consts::PI)
            .rem_euclid(std::f64::consts::TAU)
            - std::f64::consts::PI;
        self.meridian_progress += delta;
        self.principal_angle = principal;
        self.distance += (local - DVec3::new(0., f64::from(half_height), 0.)).length();
        self.angular_path += previous.cross(unit).length().atan2(previous.dot(unit));
        let next = old
            .transported(&self.config.document, unit, height - f64::from(half_height))
            .expect("finite physical position");
        let q = old.rotation_to(next);
        self.actor_pose = Pose {
            direction: unit.to_array(),
            forward: next.pose.forward,
            altitude_meters: height,
        };
        self.anchor = next;
        self.rebases += 1;
        for (tile, i) in self.visual.iter().zip(&mut self.meshes.instances) {
            (i.position, i.rotation) = transform(self.cache[tile].anchor, next);
        }
        self.refresh_props();
        self.refresh_surfaces();
        let axis = unit.abs().max_element();
        for face in residency::FACES {
            if (Tile {
                face,
                level: 0,
                xy: [0, 0],
            })
            .direction([0.5, 0.5])
            .dot(unit)
                >= axis - 1e-10
            {
                self.faces.insert(face);
            }
        }
        q
    }
    pub fn terrain_material_count(&self) -> usize {self.visual.len()}
    pub fn local_light(&self) -> [f32; 3] {
        (self.anchor.basis.transpose() * self.global_light)
            .as_vec3()
            .to_array()
    }
    /// Fixed watershed coordinates, independent of the moving physics anchor.
    pub fn chart_xyz_m(&self) -> Option<[f64; 3]> {
        let map = self.sampler.hydro.as_ref()?;
        let unit = DVec3::from(self.actor_pose.direction);
        let p = map.basis.transpose() * unit;
        if p.y <= 1e-6 {
            return None;
        }
        let scale = self.config.document.radius() / p.y;
        Some([p.x * scale, self.actor_pose.altitude_meters, p.z * scale])
    }
    pub fn perennial_water(&self) -> Option<crate::terrain_workshop::hydrography::Water> {
        let map = self.sampler.hydro.as_ref()?;
        let unit = DVec3::from(self.actor_pose.direction);
        Some(map.water(unit, self.sampler.height(unit)))
    }
    pub fn inspect(&self) -> serde_json::Value {
        let unit = DVec3::from(self.actor_pose.direction);
        let position = self
            .config
            .document
            .center
            .translated(
                (unit * (self.config.document.radius() + self.actor_pose.altitude_meters))
                    .to_array(),
            )
            .expect("validated planet position");
        let planted_sites = self.grass.as_ref()
            .and_then(|g| g.pack.continuous.as_ref()?.plant_mask.as_ref())
            .map(|mask| mask.iter().map(|word| word.count_ones() as usize).sum::<usize>());
        serde_json::json!({"active":true,"session_only":true,"pose":self.actor_pose,"position":position,"actor":self.config.actor,
            "diameter_meters":self.config.document.diameter_meters,"source_id":self.config.document.id,"source_revision":self.config.document.revision,
            "chart_xyz_m":self.chart_xyz_m(),
            "hydrography":self.sampler.hydrography(),"perennial_water":self.perennial_water(),
            "water_triangles":self.cache.values().flat_map(|r| &r.water).map(|b|b.triangles()).sum::<usize>(),
            "channel_materials":self.channel_materials.as_ref().map(|m|serde_json::json!({"resolution":m.size,"rock_width_m":m.metric[0],"gravel_width_m":m.metric[2]})),
            "resident_channel_stone_triangles":self.cache.values().map(|r| r.asset.geometry.triangles.len() - r.ground_triangles).sum::<usize>(),
            "resident_channel_stones":self.cache.values().map(|r| r.channel_stones).sum::<usize>(),
            "channel_wake_strength":self.channel_wake_strength,
            "resident_wet_stones":self.cache.values().map(|r| r.obstacles.len()).sum::<usize>(),
            "terrain_vertices":self.cache.values().map(|r|r.asset.geometry.positions.len()).sum::<usize>(),
            "visual_radius_meters":self.visual_radius,"visual_tiles":self.visual.len(),"physical_tiles":self.physical.len(),
            "habitat":self.environment.as_ref().and_then(|e|e.habitat.as_ref().map(|h|h.inspect(unit,&e.config))),
            "environment":self.environment.as_ref().map(|e|&e.config),"landmark_grounding":self.environment.as_ref().map(|e|e.grounding()),"populations":self.environment.as_ref().map(|e|e.populations()),"horizon":self.horizon,"coverage_mode":if self.horizon.is_some(){"finite_horizon"}else{"atmospheric_omission"},
            "grass":self.grass.as_ref().map(|g|serde_json::json!({"config":g.config,"prepared_templates":g.prepared_templates,"exclusion":g.exclusion.as_ref().map(|b|b.inspect()),"resident_sites":g.pack.heights.len(),"planted_sites":planted_sites,"root_cells":g.origin_cells,"native_botanical_sources":g.sources.len(),"template_triangles":g.templates.levels.iter().map(|l|l.vertices.len()/3).collect::<Vec<_>>(),"geometry_fade_meters":g.config.fade()})),
            "last_prepare_ms":self.last_prepare_ms,
            "rebases":self.rebases,"tile_births":self.births,"tile_retirements":self.retirements,"actual_path_meters":self.distance,
            "angular_path_radians":self.angular_path,"distance_from_spawn_meters":self.config.document.radius()*unit.cross(self.initial_up).length().atan2(unit.dot(self.initial_up)),
            "initial_meridian_progress_radians":self.meridian_progress,
            "visited_faces":self.faces,"geometry_immutable_per_tile":true,"geometric_query_only":false})
    }
}

fn continuous_normal(sampler: &Sampler, radius: f64, unit: DVec3) -> DVec3 {
    if sampler.count == 0 {
        return unit;
    }
    let reference = if unit.z.abs() < 0.9 {
        DVec3::Z
    } else {
        DVec3::X
    };
    let tangent = reference.cross(unit).normalize();
    let bitangent = unit.cross(tangent);
    let step = 0.25f64.min(radius * 0.0001);
    let gradient = |axis: DVec3| {
        (sampler.height((unit + axis * (step / radius)).normalize())
            - sampler.height((unit - axis * (step / radius)).normalize()))
            / (2. * step)
    };
    let factor = radius / (radius + sampler.height(unit));
    (unit - factor * (tangent * gradient(tangent) + bitangent * gradient(bitangent))).normalize()
}

#[cfg(test)]
mod tests {
    use super::*;
    fn source() -> (crate::model::Scene, Config) {
        let mut scene = crate::model::RoomRecipe {
            obstacles: 0,
            ..Default::default()
        }
        .generate()
        .unwrap();
        scene.entities.retain(|e| e.id == "player");
        let p = &mut scene.entities[0];
        p.visible = Some(false);
        p.character_controller = Some(Default::default());
        p.footsteps = None;
        scene.light.atmosphere = Some(crate::atmosphere::Atmosphere {
            density: 0.01,
            sun_strength: 0.,
            ..Default::default()
        });
        let document:Document=serde_json::from_value(serde_json::json!({"version":1,"space_version":1,"id":"normals","revision":1,
            "center":{"cell":["0","0","0"],"offset":[0,0,0]},"diameter_meters":2000.,"surface_gravity_mps2":9.81,
            "base_height_meters":0.,"operations":[{"kind":"noise","seed":731,"wavelength_meters":300.,"amplitude_meters":5.,"octaves":3,"persistence":0.5}]})).unwrap();
        let height = Sampler::new(&document).unwrap().height(DVec3::Y);
        let config = Config {
            document,
            actor: "player".into(),
            spawn: Pose {
                direction: [0., 1., 0.],
                forward: [0., 0., -1.],
                altitude_meters: height + 0.91,
            },
            level: 2,
            subdivisions: 32,
            physical_radius_meters: 128.,
            color: [0.4, 0.6, 0.3],
            material: Default::default(),
            compile_distant_meshes: false,
        };
        (scene, config)
    }
    #[test]
    fn normals_match_across_every_resident_tile_and_face_seam() {
        let (scene, config) = source();
        let world = World::new(config, &scene.light, 0.8).unwrap();
        let mut normals = BTreeMap::new();
        let mut seams = 0;
        for (tile, r) in &world.cache {
            let n = i64::from(world.config.subdivisions);
            let denominator = n << tile.level;
            for y in 0..=n {
                for x in 0..=n {
                    let key = tile.face.key(
                        2 * (i64::from(tile.xy[0]) * n + x) - denominator,
                        2 * (i64::from(tile.xy[1]) * n + y) - denominator,
                        denominator,
                    );
                    let local = DVec3::from(r.normals[(y * (n + 1) + x) as usize].map(f64::from));
                    let global = r.anchor.basis * local;
                    if let Some(previous) = normals.insert(key, global) {
                        assert!(global.distance(previous) < 2e-7);
                        seams += 1;
                    }
                }
            }
        }
        assert!(seams > 1000);
    }
    #[test]
    #[ignore = "requires native GPU"]
    fn derived_normals_have_their_own_resident_payload_identity() {
        let (scene, config) = source();
        let mut e =
            crate::engine::Engine::new_with_mode(scene, crate::engine::ExecutionMode::Continuous)
                .unwrap();
        e.execute(
            crate::engine::Command::SetPlanetRuntime {
                config: Some(Box::new(config)),
            }
            .into(),
        )
        .unwrap();
        let world = e.simulation.planet.as_ref().unwrap();
        let slot = world
            .visual
            .iter()
            .position(|t| t.face == mesh::Face::PositiveY && t.xy == [1, 2])
            .unwrap();
        let mut frame = e.render_frame();
        frame.camera = crate::model::Camera {
            position: [0., 100., 140.],
            target: [0., 0., 0.],
            fov_degrees: 60.,
        };
        let gpu = wgpu::Instance::default();
        let mut renderer = pollster::block_on(crate::render::Renderer::new(&gpu, None)).unwrap();
        renderer.set_visibility_culling(false);
        renderer.set_occlusion_culling(false);
        let before = renderer.capture(&frame, 320, 240).unwrap();
        let uploads = renderer.info()["instancing"]["geometry_uploads"]
            .as_u64()
            .unwrap();
        let mut changed = world.normals.clone();
        let q = glam::Quat::from_rotation_x(0.8);
        changed[slot] = Arc::new(
            changed[slot]
                .iter()
                .map(|n| (q * glam::Vec3::from(*n)).to_array())
                .collect(),
        );
        frame.meshes.apply_smooth_normals(&changed).unwrap();
        let after = renderer.capture(&frame, 320, 240).unwrap();
        assert_eq!(
            renderer.info()["instancing"]["geometry_uploads"]
                .as_u64()
                .unwrap()
                - uploads,
            1
        );
        let a = crate::image_similarity::Image::decode(&before).unwrap();
        let b = crate::image_similarity::Image::decode(&after).unwrap();
        assert!(
            a.pixels
                .iter()
                .zip(&b.pixels)
                .filter(|(a, b)| a != b)
                .count()
                > 100,
            "normal edit must be visible"
        );
        renderer.set_geometry_indexing(false);
        renderer.set_geometry_indexing(true);
        let reference = renderer.capture(&frame, 320, 240).unwrap();
        assert_eq!(
            b.pixels,
            crate::image_similarity::Image::decode(&reference)
                .unwrap()
                .pixels
        );
    }

    #[test]
    #[ignore = "requires native GPU; atmospheric coverage versus a larger native residence"]
    fn distant_coverage_matches_a_larger_residence_at_faces_poles_and_exchange() {
        let gpu = wgpu::Instance::default();
        let mut renderer = pollster::block_on(crate::render::Renderer::new(&gpu, None)).unwrap();
        let mut exposed_pixels = 0;
        for (direction, fov, size) in [
            ([0., 1., 0.], 60., [320, 240]),
            (
                [
                    std::f64::consts::FRAC_1_SQRT_2,
                    std::f64::consts::FRAC_1_SQRT_2,
                    0.,
                ],
                90.,
                [480, 270],
            ),
            ([0., 0., 1.], 45., [320, 320]),
        ] {
            let (mut scene, mut config) = source();
            scene.light.atmosphere.as_mut().unwrap().density = 0.0008;
            config.document.diameter_meters = 12_742_000.;
            config.document.operations.clear();
            config.level = 12;
            config.spawn.direction = direction;
            config.spawn.forward = if direction[2] == 1. {
                [0., 1., 0.]
            } else {
                [0., 0., -1.]
            };
            config.spawn.altitude_meters = 1000.;
            config.compile_distant_meshes = true;
            let mut e = crate::engine::Engine::new_with_mode(
                scene,
                crate::engine::ExecutionMode::Continuous,
            )
            .unwrap();
            e.execute(
                crate::engine::Command::SetPlanetRuntime {
                    config: Some(Box::new(config)),
                }
                .into(),
            )
            .unwrap();
            for exchange in [false, true] {
                if exchange {
                    let world = e.simulation.planet.as_mut().unwrap();
                    world.transport([0., 0.8, -1800.], 0.8);
                    world.prepare(false).unwrap();
                }
                let mut frame = e.render_frame();
                // Same supported player-relative offset; the actor itself is airborne.
                frame.camera = crate::model::Camera {
                    position: [0., 2., 0.],
                    target: [0., 2., -15000.],
                    fov_degrees: fov,
                };
                renderer.set_visibility_culling(true);
                renderer.set_occlusion_culling(true);
                let fast = renderer.capture(&frame, size[0], size[1]).unwrap();
                renderer.set_visibility_culling(false);
                renderer.set_occlusion_culling(false);
                let oracle = renderer.capture(&frame, size[0], size[1]).unwrap();
                let decode = |b: &[u8]| crate::image_similarity::Image::decode(b).unwrap().pixels;
                assert_eq!(
                    decode(&fast),
                    decode(&oracle),
                    "culling must preserve RGB8 at residence exchange"
                );
                let world = e.simulation.planet.as_mut().unwrap();
                let radius = world.visual_radius;
                world.visual_radius = radius * 1.5;
                world.prepare(true).unwrap();
                let mut reference = e.render_frame();
                reference.camera = frame.camera.clone();
                reference.light.atmosphere.as_mut().unwrap().reduce_details = false;
                let expanded = renderer.capture(&reference, size[0], size[1]).unwrap();
                let a = decode(&fast);
                let b = decode(&expanded);
                let maximum = a
                    .iter()
                    .zip(&b)
                    .flat_map(|(a, b)| (0..3).map(move |c| a[c].abs_diff(b[c])))
                    .max()
                    .unwrap();
                assert!(
                    maximum <= 1,
                    "atmospheric omission/detail budget exceeded one RGB8 level: {maximum}"
                );
                // The comparison must contain genuinely missing distant ground,
                // not an empty/background-only annulus hidden by framing.
                frame.light.atmosphere = None;
                reference.light.atmosphere = None;
                let a = decode(&renderer.capture(&frame, size[0], size[1]).unwrap());
                let b = decode(&renderer.capture(&reference, size[0], size[1]).unwrap());
                let visible = a
                    .iter()
                    .zip(&b)
                    .filter(|(a, b)| (0..3).any(|c| a[c].abs_diff(b[c]) > 10))
                    .count();
                assert!(
                    visible > 100,
                    "distant coverage fixture must expose omitted ground without atmosphere: {visible}"
                );
                exposed_pixels += visible;
                let world = e.simulation.planet.as_mut().unwrap();
                world.visual_radius = radius;
                world.prepare(true).unwrap();
            }
        }
        eprintln!(
            "coverage:6 native poses,12 optimized/reference comparisons; exposed annulus pixels={exposed_pixels}"
        );
    }
}
