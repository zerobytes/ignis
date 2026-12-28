//! Explicit cold authoring stages shared by handmade and seeded regional terrain.
use crate::{
    model::{Result, invalid},
    procedural_fields::{DomainWarp, noise},
    world_space::{CELL_METERS, Coordinates, Position},
};
use glam::DVec3;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::sync::Arc;
mod erosion;
pub mod hydrography;
mod materials;
pub(crate) use materials::material as atlas_material;
mod reference_walls;
mod surface_distance;
mod volume;
pub use erosion::Settings as Erosion;
pub(crate) fn drainage_potential(heights: &[f64], width: usize, step: f64) -> (Vec<f64>, Vec<f64>) {
    let drain = erosion::drainage(heights, width, step);
    (drain.area, drain.filled)
}
pub(crate) fn watershed(h: &mut [f64], w: usize, step: f64, settings: hydrography::Settings, origin: [f64; 2], gravity: f64) -> Result<hydrography::Network> {
    let mut drain = erosion::drainage(h, w, step);
    hydrography::generate(h, w, step, settings, origin, gravity, &mut drain)
}
pub use materials::{Climate, Layer, MaterialSet, Window};
pub use volume::{RockSurface, TileWindow};

pub const MAX_RECIPE_BYTES: usize = 8 * 1024 * 1024;
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Recipe {
    pub version: u16,
    pub source: crate::terrain::Document,
    pub patch: crate::terrain::Patch,
    #[serde(default)]
    pub warp: Option<DomainWarp>,
    #[serde(default)]
    pub erosion: Option<Erosion>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hydrography: Option<hydrography::Settings>,
    pub climate: Climate,
    pub materials: MaterialSet,
    #[serde(default)]
    pub rocks: Option<RockSurface>,
}
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Publication {
    pub recipe: Recipe,
    pub prefix: String,
    pub anchor: Position,
    pub frame_origin: Position,
    #[serde(default)]
    pub domain: Option<crate::landforms::Domain>,
    pub collision: bool,
    #[serde(default)]
    pub replace_existing: bool,
    /// Select tiles from the same global field/grid without cropping/rebaking the source.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tile_window: Option<TileWindow>,
}
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Operation {
    Describe,
    DeriveReferenceWalls {
        recipe: Box<Recipe>,
        template: Box<crate::rock_wall::Settings>,
        span_meters: f64,
        probe_meters: f64,
        minimum_drop_meters: f64,
    },
    Inspect {
        recipe: Box<Recipe>,
    },
    Process {
        recipe: Box<Recipe>,
    },
    Publish {
        publication: Box<Publication>,
    },
    SaveRecipe {
        path: String,
        recipe: Box<Recipe>,
    },
    LoadRecipe {
        path: String,
    },
    InspectAccesses {
        document: Box<crate::terrain::Document>,
        operation: usize,
        first_level: u32,
        levels: u16,
    },
    SampleSurface {
        recipe: Box<Recipe>,
        points: Vec<[f64; 2]>,
    },
    PublishWarpedVolume {
        publication: Box<crate::volume_terrain::Publication>,
        warp: DomainWarp,
    },
    SampleWarpedVolume {
        document: Box<crate::volume_terrain::Document>,
        warp: DomainWarp,
        points: Vec<[f64; 3]>,
    },
}
pub(crate) struct Raster {
    patch: crate::terrain::Patch,
    heights: Vec<f64>,
    gradients: Vec<[f64; 2]>,
    drain: erosion::Drainage,
    network: Option<hydrography::Network>,
}
impl Raster {
    fn width(&self) -> usize {
        usize::from(self.patch.cells[0]) + 1
    }
    fn extent(&self) -> [f64; 2] {
        self.patch
            .cells
            .map(|v| f64::from(v) * self.patch.spacing_meters)
    }
    fn sample(&self, x: f64, z: f64) -> (f64, [f64; 2]) {
        let u = (x / self.patch.spacing_meters).clamp(0., f64::from(self.patch.cells[0]));
        let v = (z / self.patch.spacing_meters).clamp(0., f64::from(self.patch.cells[1]));
        let ix = (u.floor() as usize).min(usize::from(self.patch.cells[0]) - 1);
        let iz = (v.floor() as usize).min(usize::from(self.patch.cells[1]) - 1);
        let a = iz * self.width() + ix;
        let [u, v] = [u - ix as f64, v - iz as f64];
        let w = self.width();
        let (ids, weights) = if u + v <= 1. {
            ([a, a + 1, a + w], [1. - u - v, u, v])
        } else {
            ([a + w + 1, a + w, a + 1], [u + v - 1., 1. - u, 1. - v])
        };
        let height = (0..3).map(|i| self.heights[ids[i]] * weights[i]).sum();
        let gradient = std::array::from_fn(|axis| {
            (0..3)
                .map(|i| self.gradients[ids[i]][axis] * weights[i])
                .sum()
        });
        (height, gradient)
    }
    fn scalar(&self, x: f64, z: f64, values: &[f64]) -> f64 {
        let u = (x / self.patch.spacing_meters).clamp(0., f64::from(self.patch.cells[0]));
        let v = (z / self.patch.spacing_meters).clamp(0., f64::from(self.patch.cells[1]));
        let ix = (u.floor() as usize).min(usize::from(self.patch.cells[0]) - 1);
        let iz = (v.floor() as usize).min(usize::from(self.patch.cells[1]) - 1);
        let i = iz * self.width() + ix;
        let w = self.width();
        let a = u - ix as f64;
        let b = v - iz as f64;
        (values[i] * (1. - a) + values[i + 1] * a) * (1. - b)
            + (values[i + w] * (1. - a) + values[i + w + 1] * a) * b
    }
    fn geometry(&self) -> crate::meshes::Geometry {
        let w = self.width();
        let step = self.patch.spacing_meters;
        let positions = self
            .heights
            .iter()
            .enumerate()
            .map(|(i, &h)| {
                [
                    (i % w) as f32 * step as f32,
                    h as f32,
                    (i / w) as f32 * step as f32,
                ]
            })
            .collect();
        let mut triangles = Vec::with_capacity(
            usize::from(self.patch.cells[0]) * usize::from(self.patch.cells[1]) * 2,
        );
        for z in 0..u32::from(self.patch.cells[1]) {
            for x in 0..u32::from(self.patch.cells[0]) {
                let i = z * w as u32 + x;
                triangles.extend([
                    [i, i + w as u32, i + 1],
                    [i + 1, i + w as u32, i + w as u32 + 1],
                ]);
            }
        }
        crate::meshes::Geometry {
            positions,
            triangles,
            material_edge: None, material_coordinates: None,
        }
    }
}
pub(crate) fn relative(p: Position, origin: Position) -> Result<DVec3> {
    let a: Coordinates = p.into();
    let b: Coordinates = origin.into();
    let mut d = [0.; 3];
    for (i, value) in d.iter_mut().enumerate() {
        let cell = i128::from(a.cell[i]) - i128::from(b.cell[i]);
        if cell.abs() > 1_000_000_000 {
            return Err(invalid(
                "Regional authoring reference too far away; rebase the source datum",
            ));
        }
        *value = cell as f64 * CELL_METERS + a.offset[i] - b.offset[i];
    }
    let d = DVec3::from_array(d);
    if d.abs().max_element() > 1e12 {
        return Err(invalid("Regional field precision envelope exceeded"));
    }
    Ok(d)
}
impl Recipe {
    pub fn validate(&self) -> Result<()> {
        self.source.validate()?;
        let n = self.patch.validate()?;
        if self.version != 1
            || n.saturating_mul(self.source.work_per_point()) > 64_000_000
            || self.patch.cells.contains(&0)
            || self
                .patch
                .cells
                .iter()
                .any(|&v| f64::from(v) * self.patch.spacing_meters > 10000.)
        {
            return Err(invalid(
                "Terrain workshop version1, regional extent or source work budget exceeded",
            ));
        }
        if let Some(w) = &self.warp {
            w.validate()?;
            if w.axes[1] != 0. {
                return Err(invalid(
                    "Height-surface warp requires axes[1]=0; use warped volume sampling for vertical warps",
                ));
            }
        }
        if let Some(e) = &self.erosion {
            e.validate()?;
        }
        if let Some(s) = self.hydrography { s.validate(self.patch.spacing_meters)?; }
        self.climate.validate()?;
        self.materials.validate()?;
        if let Some(r) = &self.rocks {
            r.validate()?;
        }
        if relative(self.patch.origin, self.source.datum)?.y.abs() > 1e-9 {
            return Err(invalid(
                "Terrain source chart and patch must share the vertical datum",
            ));
        }
        Ok(())
    }
    fn bake(&self) -> Result<(Raster, serde_json::Value)> {
        self.validate()?;
        let sampler = crate::terrain::Sampler::new(&self.source)?;
        let width = usize::from(self.patch.cells[0]) + 1;
        let depth = usize::from(self.patch.cells[1]) + 1;
        let step = self.patch.spacing_meters;
        let base = relative(self.patch.origin, self.source.datum)?;
        let mut heights = Vec::with_capacity(width * depth);
        for z in 0..depth {
            for x in 0..width {
                let local = base + DVec3::new(x as f64 * step, 0., z as f64 * step);
                let local = self.warp.as_ref().map_or(local, |w| w.apply(local));
                let p = self
                    .source
                    .datum
                    .translated([local.x, local.y, local.z])
                    .map_err(|e| invalid(e.to_string()))?;
                heights.push(sampler.sample(p)?.ok_or_else(|| {
                    invalid("Warped region lies outside the fixed source; supply an authored halo")
                })?);
            }
        }
        let processing = if let Some(e) = &self.erosion {
            erosion::process(&mut heights, width, step, e)?
        } else {
            serde_json::json!({"erosion":false})
        };
        let mut drain = erosion::drainage(&heights, width, step);
        let network = self.hydrography.map(|s| {
            hydrography::generate(&mut heights, width, step, s, [0.; 2], 9.81, &mut drain)
        }).transpose()?;
        let gradients = (0..heights.len())
            .map(|i| {
                let x = i % width;
                let z = i / width;
                let a = if x == 0 { i } else { i - 1 };
                let b = if x + 1 == width { i } else { i + 1 };
                let c = if z == 0 { i } else { i - width };
                let d = if z + 1 == depth { i } else { i + width };
                [
                    (heights[b] - heights[a]) / ((b - a).max(1) as f64 * step),
                    (heights[d] - heights[c]) / (((d - c) / width).max(1) as f64 * step),
                ]
            })
            .collect();
        let lo = heights.iter().copied().fold(f64::INFINITY, f64::min);
        let hi = heights.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        for height in [lo, hi] {
            let t = self.climate.sea_temperature_celsius
                - (height - self.climate.sea_level_meters) * self.climate.cooling_celsius_per_km
                    / 1000.;
            if !t.is_finite() {
                return Err(invalid(
                    "Climate coefficients overflow the processed height range",
                ));
            }
        }
        let max_area = drain.area.iter().copied().fold(0., f64::max);
        let pond_volume = drain
            .filled
            .iter()
            .zip(&heights)
            .map(|(a, b)| a - b)
            .sum::<f64>()
            * step
            * step;
        let report = serde_json::json!({"samples":heights.len(),"height_range_meters":[lo,hi],"maximum_catchment_area_m2":max_area,"depression_storage_m3":pond_volume,"processing":processing,"warp":self.warp,"hydrography":network.as_ref().map(|v|&v.report),"regional_hydrology":true,"streaming":false,"warnings":self.warnings()});
        Ok((
            Raster {
                patch: self.patch.clone(),
                heights,
                gradients,
                drain,
                network,
            },
            report,
        ))
    }
    fn warnings(&self) -> Vec<&'static str> {
        let mut out = vec![
            "Regional edges are drainage outlets. Solve the catchment with a halo before dividing it into streaming tiles.",
            "Baked geography is not a calibrated geological/climate simulation.",
        ];
        if let Some(w) = &self.warp
            && w.amplitude_meters / w.period_meters > 0.15
        {
            out.push(
                "Strong domain warp may fold/compress features and erase intended access widths.",
            );
        }
        if self
            .source
            .operations
            .iter()
            .any(|v| matches!(v, crate::terrain::Operation::NaturalTerraces { .. }))
            && self
                .erosion
                .as_ref()
                .is_some_and(|e| e.cliff_protection_degrees.is_none())
        {
            out.push("Erosion also wears terrace cliffs; enable cliff protection or use small rates to retain their architecture.");
        }
        if self.source.operations.iter().any(|op| matches!(op,crate::terrain::Operation::Ridge{width_meters,depth_meters,height_meters,end_fade,..} if *height_meters>0.6*depth_meters || *height_meters>0.6*width_meters*end_fade)) {
            out.push("A ridge is very tall relative to its cross-section/end fade. Width is length ALONG the azimuth; depth is the CROSS-ridge span. Keep this only for intentional blades/spires.");
        }
        if self.rocks.is_some() {
            out.push("Volumetric fracture detail is a finite authoring bake; grid interval limits the smallest resolvable flake.");
        }
        if let Some(r) = &self.rocks
            && let Some(wear) = r
                .reference_walls
                .as_ref()
                .map_or(r.edge_wear.as_ref(), |s| s.template.edge_wear.as_ref())
            && wear.active()
        {
            out.push("Edge wear is subtractive convex-edge geometry, not global geological erosion or a concave-junction repair.");
            if wear.width_meters < 2. * r.resolution_meters
                || (wear.chip_frequency > 0. && wear.chip_size_meters < 2. * r.resolution_meters)
            {
                out.push("Edge wear width/chip size is below two grid intervals; fine cuts can alias or disappear. Refine a smaller authoring crop instead of increasing the world budget.");
            }
        }
        out
    }
}
fn processed_source(r: &Recipe, g: &Raster) -> crate::terrain::Document {
    crate::terrain::Document {
        version: crate::terrain::VERSION,
        space_version: crate::world_space::VERSION,
        id: format!("processed_{:.20}", r.source.id),
        revision: 1,
        datum: r.source.datum,
        base: crate::terrain::Base::Samples {
            patch: r.patch.clone(),
            heights: g.heights.iter().map(|&v| v as f32).collect(),
        },
        operations: vec![],
        water_level_meters: r.source.water_level_meters,
    }
}
pub fn inspect(recipe: &Recipe, include_source: bool) -> Result<serde_json::Value> {
    let (g, mut report) = recipe.bake()?;
    if include_source {
        report["document"] = serde_json::to_value(processed_source(recipe, &g))
            .map_err(|e| invalid(e.to_string()))?;
    }
    Ok(report)
}
pub fn sample_surface(recipe: &Recipe, points: Vec<[f64; 2]>) -> Result<serde_json::Value> {
    if points.len() > 4096 {
        return Err(invalid("At most4096 surface inspection points"));
    }
    let (g, _) = recipe.bake()?;
    let appearance_origin = relative(recipe.patch.origin, recipe.source.datum)?;
    let extent = g.extent();
    let mut samples = Vec::with_capacity(points.len());
    for [x, z] in points {
        if !x.is_finite() || !z.is_finite() || x < 0. || z < 0. || x > extent[0] || z > extent[1] {
            return Err(invalid(
                "Surface inspection points must lie in the local processed region",
            ));
        }
        let (h, grad) = g.sample(x, z);
        let p = DVec3::new(x, h, z);
        let normal = DVec3::new(-grad[0], 1., -grad[1]).normalize();
        let (moisture, temperature, slope, weights) =
            materials::attributes(p, normal, &g, recipe, appearance_origin);
        let i = (z / g.patch.spacing_meters).round() as usize * g.width()
            + (x / g.patch.spacing_meters).round() as usize;
        let layers = recipe
            .materials
            .layers
            .iter()
            .zip(weights)
            .map(|(l, weight)| serde_json::json!({"name":l.name,"weight":weight}))
            .collect::<Vec<_>>();
        samples.push(serde_json::json!({"position":p.to_array(),"normal":normal.to_array(),"slope_degrees":slope,"moisture":moisture,"temperature_celsius":temperature,"layer_weights":layers,"catchment_area_m2":g.drain.area[i],"water":g.network.as_ref().map(|n|n.water[i]),"outlet_index":g.drain.basin[i],"downstream_distance_meters":g.drain.distance[i],"depression_water_level_meters":g.drain.filled[i]}));
    }
    Ok(
        serde_json::json!({"samples":samples,"fluid_simulation":false,"surface_stage":"processed_height_field_before_volumetric_detail","normal_kind":"interpolated_source_gradient","navigation_proof":false}),
    )
}
pub fn warped_volume(
    p: crate::volume_terrain::Publication,
    warp: DomainWarp,
) -> Result<(Vec<crate::engine::SceneEdit>, serde_json::Value)> {
    let collision = p.collision;
    let compiled = crate::volume_terrain::compile_warped(&p.document, &p.grid, &warp)?;
    if compiled.geometry.triangles.is_empty() {
        return Err(invalid("Warped volume region has no surface"));
    }
    let report = compiled.report.clone();
    let (asset, instance, _) = crate::volume_terrain::publication_from(p, compiled);
    let id = instance.id.clone();
    let mut edits = vec![
        crate::engine::SceneEdit::Mesh {
            edit: crate::meshes::Edit::PutAsset { asset },
        },
        crate::engine::SceneEdit::Mesh {
            edit: crate::meshes::Edit::PutInstance { instance },
        },
    ];
    if let Some(enabled) = collision {
        edits.push(crate::engine::SceneEdit::SetMeshCollision {
            instance: id,
            enabled,
        });
    }
    Ok((edits, report))
}
pub fn describe() -> serde_json::Value {
    serde_json::json!({"version":1,"guide":"docs/terrain-creator-guide.md","stages":["source","domain_warp","thermal_transport","fluvial_transport","hydrography","drainage_and_climate","optional_volumetric_fractures","geographic_material_bake","plane_or_sphere_publication"],"units":"metres, degrees, square metres; explicit dimensionless rates","source_of_truth":"recipe, not the generated scene","control_help":{"rocks.reference_walls":"template and placements are authoritative (legacy rocks shape controls unused); same prepared field as publish_fractured_rock; derive_reference_walls emits editable drafts; fine geometry required","materials.mode":"baked blends geographic samples; layer_groups chooses dominant layer per face and retains procedural shading without per-triangle atlas","rocks.edge_wear":"optional metric convex-edge chamfers and seeded chips; see docs/terrain-creator-guide.pt-BR.md; keep width/chip size at least two sampling intervals","ridge.width_meters":"full longitudinal length along the azimuth axis","ridge.depth_meters":"full transverse span across the ridge","sample_surface":"processed raster and interpolated source gradients, before volumetric detail; query_ground_traversal inspects final actor traversal"},"operations":["derive_reference_walls","describe","inspect","process","publish","save_recipe","load_recipe","inspect_accesses","sample_warped_volume","publish_warped_volume","sample_surface"],"budgets":{"recipe_bytes":MAX_RECIPE_BYTES,"erosion_work":64000000,"volume_samples_per_tile":2200000,"volume_samples_per_publication":16000000,"texture_samples_per_publication":4000000},"warning":"No planet runtime or global watershed streaming is inferred from a local publication."})
}
pub fn publication(
    p: Publication,
    scene: &crate::model::Scene,
) -> Result<(Vec<crate::engine::SceneEdit>, serde_json::Value)> {
    if !crate::terrain::id_valid(&p.prefix) || p.prefix.len() > 24 {
        return Err(invalid(
            "Workshop prefix requires an identifier of at most24 characters",
        ));
    }
    let namespace = format!("{}_", p.prefix);
    let owned = |id: &str| {
        id.strip_prefix(&namespace)
            .is_some_and(|v| v.parse::<u32>().is_ok())
    };
    let old_instances = scene
        .meshes
        .instances
        .iter()
        .filter(|i| owned(&i.id))
        .collect::<Vec<_>>();
    let old_assets = scene
        .meshes
        .assets
        .iter()
        .filter(|a| owned(&a.id))
        .collect::<Vec<_>>();
    if (!old_instances.is_empty() || !old_assets.is_empty()) && !p.replace_existing {
        return Err(invalid(
            "Workshop prefix already exists; choose a new prefix or explicitly set replace_existing=true",
        ));
    }
    if scene
        .meshes
        .instances
        .iter()
        .any(|i| !owned(&i.id) && owned(&i.asset))
    {
        return Err(invalid(
            "Workshop assets are referenced outside this namespace; choose a new prefix",
        ));
    }
    let (raster, mut report) = p.recipe.bake()?;
    let frame = crate::landforms::domain::Frame::new(p.anchor, p.domain.as_ref())?;
    let offset = p
        .anchor
        .project(p.frame_origin, 10000., 0.001)
        .map_err(|e| invalid(e.to_string()))?;
    if p.tile_window.is_some() && p.recipe.rocks.is_none() {
        return Err(invalid(
            "Tile windows require volume rocks; heightfield publication remains unchanged",
        ));
    }
    let pieces = if let Some(rocks) = &p.recipe.rocks {
        let (geometry, quality) = volume::compile(&raster, rocks, p.tile_window)?;
        report["fracture_bake"] = quality;
        geometry
    } else {
        vec![raster.geometry()]
    };
    let mut shaded = vec![];
    for geometry in pieces {
        if p.recipe.materials.mode == materials::Mode::LayerGroups {
            shaded.extend(materials::layer_groups(geometry, &raster, &p.recipe)?);
        } else if p.recipe.rocks.is_none() {
            shaded.push(materials::heightfield(geometry, &raster, &p.recipe)?);
        } else {
            shaded.push(materials::triangles(geometry, &raster, &p.recipe)?);
        }
    }
    let instance_count = shaded.len();
    let mut edits = vec![];
    for old in old_instances {
        if scene.collision_meshes.contains(&old.id) {
            edits.push(crate::engine::SceneEdit::SetMeshCollision {
                instance: old.id.clone(),
                enabled: false,
            });
        }
        edits.push(crate::engine::SceneEdit::Mesh {
            edit: crate::meshes::Edit::RemoveInstance { id: old.id.clone() },
        });
    }
    for old in old_assets {
        edits.push(crate::engine::SceneEdit::Mesh {
            edit: crate::meshes::Edit::RemoveAsset { id: old.id.clone() },
        });
    }
    let mut texture_samples = 0usize;
    let mut vertices = 0;
    let mut triangles = 0;
    for (i, (mut geometry, material)) in shaded.into_iter().enumerate() {
        if let Some(m) = &material.procedural
            && let Some(f) = &m.fixed
        {
            texture_samples += f.samples.len();
        }
        if texture_samples > 4_000_000 {
            return Err(invalid(
                "Workshop material sample budget exceeded; reduce atlas resolution or publish smaller authoring regions",
            ));
        }
        for point in &mut geometry.positions {
            let q = frame.project(DVec3::from_array(point.map(f64::from)))?;
            *point = q.to_array().map(|v| v as f32);
        }
        geometry.validate()?;
        vertices += geometry.positions.len();
        triangles += geometry.triangles.len();
        let id = format!("{}_{i}", p.prefix);
        let shading = if p.recipe.rocks.is_some() {
            crate::meshes::Shading::Flat
        } else {
            crate::meshes::Shading::Smooth
        };
        let asset = crate::meshes::Asset {
            id: id.clone(),
            geometry: Arc::new(geometry),
            shading,
            material,
            rig: None,
            clips: vec![],
        };
        let instance = crate::meshes::Instance {
            id: id.clone(),
            asset: id.clone(),
            position: offset,
            rotation: [0., 0., 0., 1.],
            scale: 1.,
            color: [1.; 3],
            playback: None,
            attachment: None,
        };
        edits.extend([
            crate::engine::SceneEdit::Mesh {
                edit: crate::meshes::Edit::PutAsset { asset },
            },
            crate::engine::SceneEdit::Mesh {
                edit: crate::meshes::Edit::PutInstance { instance },
            },
            crate::engine::SceneEdit::SetMeshCollision {
                instance: id,
                enabled: p.collision,
            },
        ]);
    }
    report["vertices"] = serde_json::json!(vertices);
    report["triangles"] = serde_json::json!(triangles);
    report["material_mode"] =
        serde_json::to_value(p.recipe.materials.mode).map_err(|e| invalid(e.to_string()))?;
    report["texture_samples"] = serde_json::json!(texture_samples);
    report["instances"] = serde_json::json!(instance_count);
    report["collision"] = serde_json::json!(p.collision);
    report["radial_chart"] = serde_json::json!(frame.spherical());
    Ok((edits, report))
}
pub fn accesses(
    document: &crate::terrain::Document,
    op: usize,
    first: u32,
    count: u16,
) -> Result<serde_json::Value> {
    document.validate()?;
    if count == 0 || count > 64 {
        return Err(invalid("Inspect1..64 level connections per request"));
    }
    let Some(crate::terrain::Operation::NaturalTerraces { center, settings }) =
        document.operations.get(op)
    else {
        return Err(invalid("Expected NaturalTerraces operation"));
    };
    let sampler = crate::terrain::Sampler::new(document)?;
    let total = (settings.radius_meters / settings.tread_meters).floor() as u32;
    let mut routes = vec![];
    for level in first..first.saturating_add(u32::from(count)).min(total) {
        for connection in 0..settings.connections.len() {
            let mut points = vec![];
            for j in 0..=16 {
                let r = settings.radius_meters
                    - (f64::from(level) + f64::from(j) / 16.) * settings.tread_meters;
                let xz = settings.route_point_for_level(r, connection, i64::from(level))?;
                let p = center
                    .translated([xz[0], 0., xz[1]])
                    .map_err(|e| invalid(e.to_string()))?;
                points.push(
                    serde_json::json!({"local_xz":xz,"point":p,"height_meters":sampler.sample(p)?}),
                );
            }
            routes.push(serde_json::json!({"lower_level":level,"upper_level":level+1,"connection":connection,"points":points}));
        }
    }
    Ok(
        serde_json::json!({"routes":routes,"independent_levels":settings.access_layout.is_some(),"surface_stage":"source_before_workshop_warp_and_erosion","automatic_navigation_proof":false,"note":"Traverse a tread to reach its next independently positioned ascent; routes are separate inspection guides."}),
    )
}

pub fn derive_reference_walls(
    recipe: &Recipe,
    template: crate::rock_wall::Settings,
    span: f64,
    probe: f64,
    min_drop: f64,
) -> Result<serde_json::Value> {
    let result = reference_walls::derive(recipe, template, span, probe, min_drop)?;
    Ok(
        serde_json::json!({"reference_walls":result,"source_unchanged":true,"world_changed":false,"placement_is_draft":true}),
    )
}
