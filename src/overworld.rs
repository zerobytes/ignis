//! Seeded planar terrain. A world file describes fields, never a list of tiles.
use crate::materials::{Material, recipe::Sample};
use crate::meshes::{Asset, Document, Geometry, Instance, Shading};
use crate::model::{Light, Result, invalid};
use crate::terrain::surface::{Compiled, Domain, Draft};
use crate::world_space::{CELL_METERS, Coordinates, Position};
use rapier3d::prelude::*;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, sync::Arc};

const CELLS: u32 = 64;
const TEXTURE: u16 = 128;
const MAX_BIOMES: usize = 8;
type TileKey = [i64; 2];

mod grass;
mod lighting;
pub use lighting::BiomeLighting;
pub(crate) use lighting::LightField;
pub(crate) mod ground_cover;
mod massifs;
mod rock_deposits;
pub(crate) mod vegetation;
mod water;

pub use massifs::{Chain as MassifChain, ChainMember as MassifChainMember, Rule as MassifRule};
pub use rock_deposits::Placement as RockPlacement;

#[derive(Debug, Clone, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Config {
    pub version: u16,
    pub name: String,
    pub seed: u64,
    pub start: Position,
    pub tile_radius: u8,
    pub blend: f64,
    pub temperature: Draft,
    pub moisture: Draft,
    pub biomes: Vec<Biome>,
    pub light: Light,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub appearance: Option<Appearance>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vegetation: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct Appearance {
    pub shadow_follows_player: bool,
    pub near_clip_meters: Option<f32>,
    pub weather_lighting: Option<crate::weather::Lighting>,
    pub terrain_variation: Option<Draft>,
    pub terrain_detail: Option<Arc<crate::materials::Detail>>,
    pub terrain_grain: bool,
    pub rock_material_resolution: Option<u16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ground_cover: Option<ground_cover::Settings>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub ground_cover_layers: Vec<ground_cover::Settings>,
    /// Legacy surface material. Accepted when loading older worlds.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub water_material: Option<Material>,
}

#[derive(Debug, Clone, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Biome {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lighting: Option<BiomeLighting>,
    pub id: String,
    /// Climate coordinates: temperature and moisture, each normalized 0..1.
    pub climate: [f64; 2],
    pub relief: Draft,
    pub color: [f32; 3],
    pub detail_color: [f32; 3],
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub surface: Option<BiomeSurface>,
    pub water_level_meters: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub water_appearance: Option<BiomeWater>,
    #[serde(default)]
    pub rocks: Vec<RockRule>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub massifs: Option<Box<MassifRule>>,
}

#[derive(Debug, Clone, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BiomeWater {
    pub color: [f32; 3],
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clarity_m: Option<f32>,
    /// Legacy surface material. Water optics use color and clarity instead.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub material: Option<Material>,
}

#[derive(Debug, Clone, Copy, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BiomeSurface {
    pub exposed_color: [f32; 3],
    pub exposed_slope_degrees: [f32; 2],
    pub roughness: f32,
}

#[derive(Debug, Clone, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RockRule {
    pub candidates: u16,
    pub recipe: crate::rocks::Recipe,
    pub scale: [f32; 2],
    pub color: [f32; 3],
    pub collision: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub material: Option<Box<Material>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub variants: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub placement: Option<RockPlacement>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lod: Option<RockLod>,
}

#[derive(Debug, Clone, Copy, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RockLod {
    /// Distances for the unscaled rock. Horizon accounts for instance scale.
    pub distances_meters: [f32; 2],
    pub details: [u8; 2],
}

struct RockAsset {
    biome: usize,
    rule: RockRule,
    scales: [f32; 4],
    variants: Vec<RockVariant>,
}

struct RockVariant {
    asset: Asset,
    half_height: f32,
    shapes: Option<Vec<SharedShape>>,
    lod: Option<Arc<crate::horizon_lod::generated::Pack>>,
}

struct Prop {
    asset: usize,
    variant: usize,
    position: [f32; 3],
    yaw: f32,
    scale: usize,
}

pub(crate) struct Source {
    temperature: Compiled,
    moisture: Compiled,
    detail: Compiled,
    relief: Vec<Compiled>,
    rocks: Vec<RockAsset>,
    rock_exposure: Option<Compiled>,
    massifs: massifs::Catalog,
    ground_cover: Option<ground_cover::Prepared>,
    config: Arc<Config>,
}

struct SurfaceSample {
    height: f64,
    climate: [f64; 2],
    weights: [f64; MAX_BIOMES],
    water: Option<f32>,
}

fn datum(cell: TileKey) -> Result<Position> {
    Position::normalize(Coordinates {
        cell: [cell[0], 0, cell[1]],
        offset: [0.; 3],
    })
    .map_err(|error| invalid(error.to_string()))
}

fn translated(point: Position, offset: [f64; 3]) -> Result<Position> {
    point
        .translated(offset)
        .map_err(|error| invalid(error.to_string()))
}

impl Source {
    pub(crate) fn new(
        config: Arc<Config>,
        ground_cover: Option<ground_cover::Prepared>,
    ) -> Result<Self> {
        let start: Coordinates = config.start.into();
        let rock_resolution = config.appearance.as_ref().and_then(|a| a.rock_material_resolution);
        if rock_resolution.is_some_and(|n| !matches!(n, 16 | 32 | 64 | 128 | 256 | 512 | 1024)) {
            return Err(invalid("Overworld rock material resolution must be a power of two from 16 to 1024"));
        }
        if config.version != 1
            || !(1..=2).contains(&config.tile_radius)
            || !(0.002..=0.5).contains(&config.blend)
            || config.biomes.is_empty()
            || config.biomes.len() > MAX_BIOMES
            || start.cell[1] != 0
            || start.offset[1] != 0.
        {
            return Err(invalid(
                "Invalid overworld version, tile radius, biome count, blend or start datum",
            ));
        }
        config.light.validate()?;
        for profile in config.biomes.iter().filter_map(|b| b.lighting) {
            profile.validate()?;
        }
        if let Some(appearance) = &config.appearance {
            if appearance
                .near_clip_meters
                .is_some_and(|near| !(0.01..=1.).contains(&near))
            {
                return Err(invalid("Overworld near clip must lie within 0.01..=1 m"));
            }
            if let Some(lighting) = appearance.weather_lighting {
                lighting.validate()?;
            }
            if let Some(detail) = &appearance.terrain_detail {
                detail.validate()?;
            }
            if let Some(material) = &appearance.water_material {
                material.validate()?;
            }
        }
        let domain = Domain::Plane {
            datum: datum([0; 2])?,
        };
        let compile = |draft: &Draft, limit: [f64; 2]| -> Result<Compiled> {
            let program = draft.clone().prepare()?;
            if program.range_meters[0] < limit[0] || program.range_meters[1] > limit[1] {
                return Err(invalid(
                    "Overworld field exceeds its certified climate or elevation range",
                ));
            }
            let field = program.compile(domain)?;
            field.sample(config.start)?;
            Ok(field)
        };
        let mut relief = Vec::with_capacity(config.biomes.len());
        let mut rocks = Vec::new();
        for (index, biome) in config.biomes.iter().enumerate() {
            if biome.id.is_empty()
                || biome.id.len() > 48
                || config.biomes[..index]
                    .iter()
                    .any(|other| other.id == biome.id)
                || !biome.climate.iter().all(|v| (0. ..=1.).contains(v))
                || !biome
                    .color
                    .iter()
                    .chain(&biome.detail_color)
                    .all(|v| (0. ..=1.).contains(v))
                || biome
                    .water_level_meters
                    .is_some_and(|v| !(-2000. ..=2000.).contains(&v))
            {
                return Err(invalid(
                    "Invalid overworld biome name, climate, colors or water level",
                ));
            }
            if let Some(water) = &biome.water_appearance {
                if biome.water_level_meters.is_none()
                    || !water.color.iter().all(|value| (0. ..=1.).contains(value))
                    || water.clarity_m.is_some_and(|m| !(0.05..=100.).contains(&m))
                {
                    return Err(invalid(
                        "Biome water appearance requires a level, valid linear RGB and clarity0.05..100m",
                    ));
                }
                if let Some(material) = &water.material {
                    material.validate()?;
                }
            }
            if let Some(surface) = biome.surface {
                let [first, full] = surface.exposed_slope_degrees;
                if !(0. ..full).contains(&first)
                    || full > 90.
                    || !(0.2..=1.).contains(&surface.roughness)
                    || !surface.exposed_color.iter().all(|v| (0. ..=1.).contains(v))
                {
                    return Err(invalid(
                        "Invalid overworld exposed surface colors, slope or roughness",
                    ));
                }
            }
            relief.push(compile(&biome.relief, [-2000., 2000.])?);
            if biome.rocks.len() > 4 {
                return Err(invalid(
                    "Overworld supports at most four rock rules per biome",
                ));
            }
            for (rule_index, rule) in biome.rocks.iter().enumerate() {
                rocks.push(RockAsset::new(index, rule_index, rule.clone(), rock_resolution)?);
            }
        }
        if rocks
            .iter()
            .map(|rock| u32::from(rock.rule.candidates))
            .sum::<u32>()
            > 4096
        {
            return Err(invalid(
                "Overworld rock candidate budget exceeds 4096 per tile",
            ));
        }
        let temperature = compile(&config.temperature, [0., 1.])?;
        let moisture = compile(&config.moisture, [0., 1.])?;
        let default_detail = Draft {
            nodes: vec![crate::terrain::surface::Node::Noise {
                seed: (config.seed ^ (config.seed >> 32)) as u32,
                period_meters: 64,
                octaves: 4,
                persistence: 0.54,
                amplitude_meters: 1.,
                style: crate::terrain::NoiseKind::Smooth,
            }],
            output: 0,
        };
        let detail = if let Some(variation) = config
            .appearance
            .as_ref()
            .and_then(|a| a.terrain_variation.as_ref())
        {
            compile(variation, [-1., 1.])?
        } else {
            default_detail.prepare()?.compile(domain)?
        };
        let rock_exposure = rocks.iter().any(|rock| rock.rule.placement.is_some()).then(|| {
            Draft {
                nodes: vec![crate::terrain::surface::Node::Noise {
                    seed: (config.seed ^ config.seed.rotate_left(32)) as u32 ^ 0xa41b7c22,
                    period_meters: 256,
                    octaves: 3,
                    persistence: 0.58,
                    amplitude_meters: 1.,
                    style: crate::terrain::NoiseKind::Smooth,
                }],
                output: 0,
            }.prepare()?.compile(domain)
        }).transpose()?;
        Ok(Self {
            temperature,
            moisture,
            detail,
            relief,
            rocks,
            rock_exposure,
            massifs: massifs::prepare(&config.biomes, rock_resolution)?,
            ground_cover,
            config,
        })
    }

    fn weights(&self, point: Position) -> Result<([f64; 2], [f64; MAX_BIOMES])> {
        let climate = [
            self.temperature.sample(point)?,
            self.moisture.sample(point)?,
        ];
        let mut weights = [0.; MAX_BIOMES];
        for (biome, score) in self.config.biomes.iter().zip(&mut weights) {
            *score =
                (biome.climate[0] - climate[0]).powi(2) + (biome.climate[1] - climate[1]).powi(2);
        }
        let scores = &mut weights[..self.config.biomes.len()];
        let nearest = scores.iter().copied().fold(f64::INFINITY, f64::min);
        for score in &mut *scores {
            *score = (1. - (*score - nearest) / self.config.blend)
                .max(0.)
                .powi(2);
        }
        let sum: f64 = scores.iter().sum();
        for score in scores {
            *score /= sum;
        }
        Ok((climate, weights))
    }

    fn color_roughness(
        &self,
        point: Position,
        weights: [f64; MAX_BIOMES],
        slope: f32,
    ) -> Result<[f32; 4]> {
        let grain = (self.detail.sample(point)? * 0.5 + 0.5) as f32;
        let mut color = [0.; 3];
        let mut roughness = 0.;
        for (biome, weight) in self.config.biomes.iter().zip(weights) {
            let weight = weight as f32;
            let (exposed, exposed_color, ground_roughness) =
                biome.surface.map_or((0., [0.; 3], 0.93), |surface| {
                    let [bare, full] = surface.exposed_slope_degrees;
                    let t = ((slope - bare) / (full - bare)).clamp(0., 1.);
                    (
                        t * t * (3. - 2. * t),
                        surface.exposed_color,
                        surface.roughness,
                    )
                });
            for (channel, value) in color.iter_mut().enumerate() {
                let ground =
                    biome.color[channel] * (1. - grain) + biome.detail_color[channel] * grain;
                let rock = exposed_color[channel] * (1.12 - 0.24 * grain);
                *value += weight * (ground * (1. - exposed) + rock * exposed).min(1.);
            }
            roughness += weight * (ground_roughness * (1. - exposed) + 0.86 * exposed);
        }
        Ok([color[0], color[1], color[2], roughness.clamp(0.2, 1.)])
    }

    fn water(&self, weights: [f64; MAX_BIOMES]) -> Option<f32> {
        self.water_biome(weights).map(|(_, level)| level)
    }

    fn water_biome(&self, weights: [f64; MAX_BIOMES]) -> Option<(usize, f32)> {
        self.config
            .biomes
            .iter()
            .zip(weights)
            .enumerate()
            .find_map(|(index, (biome, weight))| {
                let level = biome.water_level_meters?;
                (weight > 0.65).then_some((index, level))
            })
    }

    fn sample(&self, point: Position) -> Result<SurfaceSample> {
        let (climate, weights) = self.weights(point)?;
        let mut height = 0.;
        for (field, weight) in self.relief.iter().zip(weights) {
            if weight > 0. {
                height += weight * field.sample(point)?;
            }
        }
        Ok(SurfaceSample {
            height,
            climate,
            weights,
            water: self.water(weights),
        })
    }

    pub(crate) fn inspect(&self, point: Position) -> Result<serde_json::Value> {
        let coordinates: Coordinates = point.into();
        let origin = datum([coordinates.cell[0], coordinates.cell[2]])?;
        let horizontal = translated(origin, [coordinates.offset[0], 0., coordinates.offset[2]])?;
        let sample = self.sample(horizontal)?;
        let ground_cover = self
            .ground_cover
            .as_ref()
            .map(|cover| {
                cover.layers.iter().try_fold(0., |total, layer| {
                    Ok::<_, crate::model::Error>(total + layer.mask(horizontal, sample.weights, 0.)?)
                })
            })
            .transpose()?;
        Ok(serde_json::json!({
            "position": point, "height_meters": sample.height, "climate": sample.climate,
            "biomes": self.config.biomes.iter().zip(sample.weights)
                .map(|(biome, weight)| (&biome.id, weight)).collect::<BTreeMap<_, _>>(),
            "water_level_meters": sample.water, "surface_color": &self.color_roughness(horizontal, sample.weights, 0.)?[..3],
            "level_ground_cover_weight": ground_cover,
            "lighting": self.inspect_light(sample.weights),
        }))
    }
}

struct Tile {
    light_weights: Vec<[f32; MAX_BIOMES]>,
    ground: Asset,
    shape: SharedShape,
    water: Vec<crate::planet::hydrography::StillWater>,
    props: Vec<Prop>,
    massifs: Vec<massifs::Placement>,
}

fn mesh(
    id: String,
    positions: Vec<[f32; 3]>,
    triangles: Vec<[u32; 3]>,
    material_coordinates: Option<Vec<[f32; 3]>>,
    material: Material,
) -> Asset {
    Asset {
        id,
        geometry: Arc::new(Geometry {
            positions,
            triangles,
            material_coordinates,
            material_edge: None,
        }),
        material,
        shading: Shading::Smooth,
        rig: None,
        clips: Vec::new(),
    }
}

fn bake_rock_material(material: &mut Material, resolution: Option<u16>) -> Result<()> {
    if let (Some(resolution), Some(program)) = (resolution, &material.procedural)
        && program.fixed.is_none()
    {
        material.procedural = Some(Arc::new(program.bake(resolution)?));
    }
    Ok(())
}

impl RockAsset {
    fn new(biome: usize, index: usize, rule: RockRule, resolution: Option<u16>) -> Result<Self> {
        let variant_count = rule.variants.unwrap_or(1);
        if let Some(placement) = rule.placement {
            placement.validate()?;
        }
        let detail = rule.recipe.resolve().detail;
        if let Some(lod) = rule.lod {
            let [near, far] = lod.distances_meters;
            let [medium_detail, far_detail] = lod.details;
            if !(1. ..=250.).contains(&near)
                || !(near..=1000.).contains(&far) || far <= near
                || medium_detail >= detail || far_detail >= medium_detail
            {
                return Err(invalid(
                    "Overworld rock LOD needs increasing distances and decreasing mesh detail",
                ));
            }
        }
        if !rule.scale.iter().all(|v| (0.05..=12.).contains(v))
            || rule.scale[0] > rule.scale[1]
            || !rule.color.iter().all(|v| (0. ..=1.).contains(v))
            || rule.recipe.detail.is_some_and(|value| value > if rule.lod.is_some() { 5 } else { 4 })
            || !(1..=4).contains(&variant_count)
            || rule
                .recipe
                .size
                .is_some_and(|size| size.iter().any(|v| *v > 50.))
        {
            return Err(invalid("Invalid overworld rock scale, color, size, detail or variant count"));
        }
        let mut material = rule.material.as_deref().cloned().unwrap_or_else(|| Material {
                pattern: Some(crate::materials::Pattern {
                    kind: crate::materials::PatternKind::Ridged,
                    frequency: [1.26, 1.42, 1.13],
                    low: [0.57, 0.53, 0.5],
                    high: [1.11, 1.04, 0.99],
                    bump: 0.043,
                    warp: 0.34,
                    octaves: 3,
                    seed: 37,
                    contrast: 1.36,
                }),
                ..Default::default()
        });
        material.validate()?;
        bake_rock_material(&mut material, resolution)?;
        let [min, max] = rule.scale;
        let scales = std::array::from_fn(|i| min + (max - min) * i as f32 / 3.);
        let variants = (0..variant_count).map(|variant| {
            let mut recipe = rule.recipe.clone();
            recipe.seed ^= u64::from(variant).wrapping_mul(0x9e3779b97f4a7c15);
            let mut rock = crate::rocks::generate(&recipe)?;
            let extent = rock.extents();
            let half_height = extent[1] * 0.5;
            if rule.material.is_none() {
                rock.geometry.material_coordinates = None;
            }
            let id = if variant == 0 {
                format!("world_rock_{biome}_{index}")
            } else {
                format!("world_rock_{biome}_{index}_{variant}")
            };
            let asset = Asset {
                id,
                geometry: Arc::new(rock.geometry),
                shading: if rule.lod.is_some() { Shading::Smooth } else { Shading::Flat },
                material: material.clone(),
                rig: None,
                clips: Vec::new(),
            };
            let lod = rule.lod.map(|settings| {
                use crate::horizon_lod::generated::{Level, Pack};
                let levels = settings.distances_meters.into_iter().zip(settings.details)
                    .enumerate().map(|(index, (distance_m, detail))| {
                        let mut recipe = recipe.clone();
                        recipe.detail = Some(detail);
                        let coarse = crate::rocks::generate(&recipe)?;
                        let coarse_extent = coarse.extents();
                        let mut geometry = coarse.geometry;
                        // Both meshes are centered by the generator. Fit their
                        // extents so switching keeps the sole on the ground.
                        for point in &mut geometry.positions {
                            for axis in 0..3 {
                                point[axis] *= extent[axis] / coarse_extent[axis].max(1e-6);
                            }
                        }
                        geometry.material_coordinates = rule.material.as_ref()
                            .map(|_| geometry.positions.clone());
                        let mut mesh = asset.clone();
                        mesh.id = format!("{}_lod{}", asset.id, index + 1);
                        mesh.geometry = Arc::new(geometry);
                        Ok(Level { distance_m, assets: vec![(mesh, rule.color)] })
                    }).collect::<Result<Vec<_>>>()?;
                let pack = Pack {
                    owner: format!("rock:{}", asset.id),
                    source: vec![(asset.id.clone(), asset.geometry.clone())],
                    source_triangles: asset.geometry.triangles.len(),
                    center: [0.; 3],
                    half_extents: None,
                    hysteresis: 0.12,
                    levels,
                    clusters: None,
                };
                pack.validate()?;
                Ok::<_, crate::model::Error>(Arc::new(pack))
            }).transpose()?;
            let shapes = rule.collision.then(|| {
                scales
                    .iter()
                    .map(|&scale| {
                        SharedShape::trimesh_with_flags(
                            asset
                                .geometry
                                .positions
                                .iter()
                                .map(|p| Point::from(p.map(|v| v * scale)))
                                .collect(),
                            asset.geometry.triangles.clone(),
                            TriMeshFlags::FIX_INTERNAL_EDGES,
                        )
                        .map_err(|error| invalid(error.to_string()))
                    })
                    .collect::<Result<Vec<_>>>()
            }).transpose()?;
            Ok(RockVariant { asset, half_height, shapes, lod })
        }).collect::<Result<_>>()?;
        Ok(Self {
            biome,
            rule,
            scales,
            variants,
        })
    }
}

fn surface_frame(geometry: &Geometry, x: f32, z: f32) -> (f32, glam::Vec3) {
    let step = CELL_METERS as f32 / CELLS as f32;
    let (u, v) = (x / step, z / step);
    let (ix, iz) = (
        (u.floor() as u32).min(CELLS - 1),
        (v.floor() as u32).min(CELLS - 1),
    );
    let (fx, fz) = (u - ix as f32, v - iz as f32);
    let k = iz * (CELLS + 1) + ix;
    let [a, b, c, d] =
        [k, k + 1, k + CELLS + 1, k + CELLS + 2].map(|i| geometry.positions[i as usize][1]);
    let (height, dx, dz) = if fx + fz <= 1. {
        (a + (b - a) * fx + (c - a) * fz, b - a, c - a)
    } else {
        (d + (c - d) * (1. - fx) + (b - d) * (1. - fz), d - c, d - b)
    };
    (
        height,
        glam::Vec3::new(-dx / step, 1., -dz / step).normalize(),
    )
}

fn surface_height(geometry: &Geometry, x: f32, z: f32) -> (f32, f32) {
    let (height, normal) = surface_frame(geometry, x, z);
    (height, normal.x.hypot(normal.z) / normal.y)
}

impl Tile {
    fn slopes(origin: Position, vertices: &[[f32; 3]], source: &Source) -> Result<Vec<f32>> {
        let step = CELL_METERS / f64::from(CELLS);
        let height = |x: i32, z: i32| -> Result<f64> {
            if (0..=CELLS as i32).contains(&x) && (0..=CELLS as i32).contains(&z) {
                return Ok(f64::from(
                    vertices[(z as u32 * (CELLS + 1) + x as u32) as usize][1],
                ));
            }
            let point = translated(origin, [f64::from(x) * step, 0., f64::from(z) * step])?;
            Ok(f64::from(source.sample(point)?.height as f32))
        };
        let mut slopes = Vec::with_capacity(vertices.len());
        for z in 0..=CELLS as i32 {
            for x in 0..=CELLS as i32 {
                let dx = height(x + 1, z)? - height(x - 1, z)?;
                let dz = height(x, z + 1)? - height(x, z - 1)?;
                slopes.push((dx.hypot(dz) / (2. * step)).atan().to_degrees() as f32);
            }
        }
        Ok(slopes)
    }

    fn slope_at(slopes: &[f32], offset: [f64; 2]) -> f32 {
        let [x, z] = offset.map(|m| (m * f64::from(CELLS) / CELL_METERS) as f32);
        let i = (x.floor() as u32).min(CELLS - 1);
        let j = (z.floor() as u32).min(CELLS - 1);
        let fx = x - i as f32;
        let fz = z - j as f32;
        let vertex = (j * (CELLS + 1) + i) as usize;
        let row = (CELLS + 1) as usize;
        let a = slopes[vertex] + (slopes[vertex + 1] - slopes[vertex]) * fx;
        let b = slopes[vertex + row] + (slopes[vertex + row + 1] - slopes[vertex + row]) * fx;
        a + (b - a) * fz
    }

    fn new(key: TileKey, source: &Source) -> Result<Self> {
        let id = format!("ground_{}_{}", key[0], key[1]);
        let origin = datum(key)?;
        let count = ((CELLS + 1) * (CELLS + 1)) as usize;
        let mut vertices = Vec::with_capacity(count);
        let mut water = Vec::with_capacity(count);
        let mut light_weights = Vec::with_capacity(count);
        let mut uv = Vec::with_capacity(count);
        let tex = u32::from(TEXTURE);
        for z in 0..=CELLS {
            for x in 0..=CELLS {
                let (u, v) = (
                    f64::from(x) / f64::from(CELLS),
                    f64::from(z) / f64::from(CELLS),
                );
                let (x, z) = (u * CELL_METERS, v * CELL_METERS);
                let sample = source.sample(translated(origin, [x, 0., z])?)?;
                vertices.push([x as f32, sample.height as f32, z as f32]);
                water.push(source.water_biome(sample.weights));
                light_weights.push(sample.weights.map(|w| w as f32));
                uv.push(
                    [u, v, 0.].map(|c| ((c * f64::from(tex - 3) + 1.5) / f64::from(tex)) as f32),
                );
            }
        }
        let mut faces = Vec::with_capacity((2 * CELLS * CELLS) as usize);
        for z in 0..CELLS {
            for x in 0..CELLS {
                let a = z * (CELLS + 1) + x;
                let b = a + CELLS + 1;
                faces.extend([[a, b, a + 1], [a + 1, b, b + 1]]);
            }
        }
        let shape = SharedShape::trimesh_with_flags(
            vertices.iter().copied().map(Point::from).collect(),
            faces.clone(),
            TriMeshFlags::FIX_INTERNAL_EDGES,
        )
        .map_err(|e| invalid(e.to_string()))?;
        let has_surface = source.config.biomes.iter().any(|b| b.surface.is_some());
        let slopes = (has_surface || source.ground_cover.is_some())
            .then(|| Self::slopes(origin, &vertices, source))
            .transpose()?;
        let mut samples = Vec::with_capacity(crate::materials::recipe::sample_count(TEXTURE));
        let mut active_ground_layers = [false; 2];
        for z in 0..tex {
            for x in 0..tex {
                let offset = [x, z].map(|s| {
                    ((f64::from(s) - 1.) / f64::from(tex - 3)).clamp(0., 1.) * CELL_METERS
                });
                let point = translated(origin, [offset[0], 0., offset[1]])?;
                let (_, weights) = source.weights(point)?;
                let slope = slopes
                    .as_deref()
                    .map_or(0., |slopes| Self::slope_at(slopes, offset));
                let mut color_roughness = source.color_roughness(point, weights, slope)?;
                if !has_surface {
                    color_roughness[3] = 0.93;
                }
                let mut sample = Sample {
                    color_roughness,
                    ..Default::default()
                };
                if let Some(cover) = &source.ground_cover {
                    sample.response[1] = 0.;
                    // Masks use spare channels in the atlas, separate from the
                    // height and emission of the sampled surface layers.
                    for (index, layer) in cover.layers.iter().enumerate() {
                        let weight = layer.mask(point, weights, slope)?;
                        if index == 0 {
                            sample.response[1] = weight;
                        } else {
                            sample.emission[0] = weight;
                        }
                        active_ground_layers[index] |= weight > 0.;
                    }
                }
                samples.push(sample);
            }
        }
        let appearance = source.config.appearance.as_ref();
        let mut ground_material = crate::terrain_workshop::atlas_material(samples, TEXTURE)?;
        if appearance.is_some_and(|a| a.terrain_grain) {
            ground_material.terrain_grain = Some([1.5 / f32::from(TEXTURE),
                f32::from(TEXTURE) / f32::from(TEXTURE - 3)]);
        } else {
            ground_material.detail = appearance.and_then(|a| a.terrain_detail.clone());
        }
        if let Some(cover) = &source.ground_cover {
            for (index, layer) in cover.layers.iter().enumerate() {
                if active_ground_layers[index] {
                    ground_material.planar_overlays[index] = Some(layer.material.clone());
                    ground_material.planar_overlay_tile = key.map(|coordinate| coordinate as u32);
                }
            }
        }
        let ground = mesh(id, vertices, faces, Some(uv), ground_material);
        let water = water::surface(&ground.geometry, &water, &source.config.biomes);
        let mut props = Vec::new();
        let seed = source.config.seed
            ^ crate::procedural_fields::random(key[0] as u64)
                .to_bits()
                .rotate_left(17)
            ^ crate::procedural_fields::random(key[1] as u64)
                .to_bits()
                .rotate_left(41);
        let massifs = massifs::place(key, seed, source, &ground.geometry)?;
        let aprons = if source.rock_exposure.is_some() {
            massifs::aprons(&source.massifs, &massifs, &ground.geometry, seed)
        } else {
            Vec::new()
        };
        for (asset, rock) in source.rocks.iter().enumerate() {
            for candidate in 0..u64::from(rock.rule.candidates) {
                let id = seed
                    ^ (asset as u64).rotate_left(32)
                    ^ candidate.wrapping_mul(0x9e3779b97f4a7c15);
                let random = |salt| crate::procedural_fields::random(id ^ salt);
                let candidate = rock_deposits::candidate(rock.rule.placement, &aprons, id);
                let [x, z] = candidate.point.to_array();
                if rock.rule.placement.is_some()
                    && (x < 0. || z < 0. || x >= CELL_METERS as f32 || z >= CELL_METERS as f32)
                {
                    continue;
                }
                let position = translated(origin, [f64::from(x), 0., f64::from(z)])?;
                let (_, weights) = source.weights(position)?;
                let minimum_weight = if rock.rule.placement.is_some() { 0.4 } else { 0.46 };
                if weights[rock.biome] < minimum_weight {
                    continue;
                }
                let (height, slope) = surface_height(&ground.geometry, x, z);
                if slope > 0.95 || source.water(weights).is_some_and(|level| height < level) {
                    continue;
                }
                if let Some(placement) = rock.rule.placement {
                    let blend = ((weights[rock.biome] - 0.4) / 0.36).clamp(0., 1.);
                    let biome_density = blend * blend * (3. - 2. * blend);
                    let probability = rock_deposits::acceptance(
                        placement, source, position, &ground.geometry, &candidate, height, slope,
                    )?;
                    if random(5) >= biome_density * f64::from(probability)
                        || massifs::chain_height(&source.massifs, &massifs, x, z, height) > height + 0.24
                    {
                        continue;
                    }
                }
                let scale = ((candidate.size * 4.) as usize).min(3);
                let variant = (random(4) * rock.variants.len() as f64) as usize;
                props.push(Prop {
                    asset,
                    variant,
                    scale,
                    yaw: candidate.yaw,
                    position: [x, height + rock.variants[variant].half_height * rock.scales[scale] * 0.48, z],
                });
            }
        }
        Ok(Self {
            ground,
            light_weights,
            shape,
            water,
            props,
            massifs,
        })
    }
}

pub(crate) struct World {
    pub lighting: Option<Arc<LightField>>,
    pub config: Arc<Config>,
    pub source: Source,
    pub meshes: Document,
    pub center: TileKey,
    tiles: BTreeMap<TileKey, Tile>,
    water: Vec<crate::planet::hydrography::Draw>,
    vegetation: Option<vegetation::State>,
    lods: Option<Arc<crate::mesh_lods::Document>>,
    terrain_meshes: Option<Document>,
}

impl World {
    pub fn new(
        config: Arc<Config>,
        vegetation: Option<Arc<vegetation::Prepared>>,
        ground_cover: Option<ground_cover::Prepared>,
    ) -> Result<Self> {
        let source = Source::new(config.clone(), ground_cover)?;
        let mut lods = vegetation.as_ref().map(|plants| plants.lods.clone());
        let generated: Vec<_> = massifs::lods(&source.massifs).chain(
            source.rocks.iter().flat_map(|rock| &rock.variants).filter_map(|variant| variant.lod.as_ref()),
        ).cloned().collect();
        if !generated.is_empty() {
            let document = Arc::make_mut(lods.get_or_insert_with(Default::default));
            document.generated.extend(generated);
        }
        let start: Coordinates = config.start.into();
        let center = [start.cell[0], start.cell[2]];
        let mut world = Self {
            lighting: None,
            config,
            source,
            meshes: Document::default(),
            center,
            tiles: BTreeMap::new(),
            water: Vec::new(),
            vegetation: vegetation.map(vegetation::State::new),
            lods,
            terrain_meshes: None,
        };
        world.move_to(center)?;
        Ok(world)
    }

    pub fn point(&self, local: [f32; 3]) -> Result<Position> {
        translated(datum(self.center)?, local.map(f64::from))
    }

    pub fn camera_clip(&self) -> Option<crate::render::Clip> {
        Some(crate::render::Clip {
            near: self.config.appearance.as_ref()?.near_clip_meters?,
            far: crate::picking::FAR,
            reverse_z: false,
        })
    }

    pub fn origin_from_start(&self) -> glam::DVec3 {
        let start: Coordinates = self.config.start.into();
        let tile_offset = |i, axis| {
            (i128::from(self.center[i]) - i128::from(start.cell[axis])) as f64 * CELL_METERS
        };
        glam::DVec3::new(tile_offset(0, 0), 0., tile_offset(1, 2))
    }

    pub fn align_shadow(&self, light: &mut Light, player: [f32; 3]) {
        if !self
            .config
            .appearance
            .as_ref()
            .is_some_and(|a| a.shadow_follows_player)
        {
            return;
        }
        let Some(shadow) = &mut light.shadow else {
            return;
        };
        use glam::DVec3;
        let direction = DVec3::from(light.direction.map(f64::from)).normalize();
        let up = if direction.y.abs() > 0.95 {
            DVec3::Z
        } else {
            DVec3::Y
        };
        let right = direction.cross(up).normalize();
        let mut center =
            DVec3::from(player.map(f64::from)) + DVec3::from(shadow.center.map(f64::from));
        let origin = self.origin_from_start();
        // Shift the orthographic map by integer texels. Larger steps let a
        // walking player reuse the static pass, including across terrain tiles.
        let step = 64. * f64::from(shadow.extent) / f64::from(shadow.resolution);
        for axis in [right, right.cross(direction), direction] {
            let phase = ((center + origin).dot(axis) / step).fract();
            center += axis * ((phase.round() - phase) * step);
        }
        shadow.center = center.as_vec3().to_array();
    }

    pub fn spawn_local(&self, half: f32) -> Result<[f32; 3]> {
        let start: Coordinates = self.config.start.into();
        let x = start.offset[0] as f32;
        let z = start.offset[2] as f32;
        let tile = &self.tiles[&self.center];
        let (y, _) = surface_height(&tile.ground.geometry, x, z);
        let y = massifs::chain_height(&self.source.massifs, &tile.massifs, x, z, y);
        Ok([x, y + half + 0.1, z])
    }

    pub fn move_to(&mut self, center: TileKey) -> Result<Vec<crate::surfaces::Surface>> {
        let radius = i64::from(self.config.tile_radius);
        let mut keys = Vec::new();
        let mut missing = Vec::new();
        for z in -radius..=radius {
            for x in -radius..=radius {
                let key = [center[0].checked_add(x), center[1].checked_add(z)];
                let [Some(x), Some(z)] = key else {
                    return Err(invalid("Overworld coordinate domain exhausted"));
                };
                let key = [x, z];
                if !self.tiles.contains_key(&key) {
                    missing.push(key);
                }
                keys.push(key);
            }
        }
        let prepared = crate::parallel::map(&missing, |&key| {
            Tile::new(key, &self.source).map(|tile| (key, tile))
        })
        .into_iter()
        .collect::<Result<Vec<_>>>()?;
        self.tiles.retain(|key, _| keys.contains(key));
        self.tiles.extend(prepared);
        self.center = center;
        self.refresh_lighting();
        self.water.clear();
        let mut meshes = Document::default();
        meshes
            .assets
            .extend(self.source.rocks.iter().flat_map(|rock| &rock.variants).map(|variant| variant.asset.clone()));
        meshes.assets.extend(massifs::assets(&self.source.massifs).cloned());
        let mut surfaces = Vec::with_capacity(keys.len());
        for (key, tile) in &self.tiles {
            let x = ((i128::from(key[0]) - i128::from(center[0])) as f64 * CELL_METERS) as f32;
            let z = ((i128::from(key[1]) - i128::from(center[1])) as f64 * CELL_METERS) as f32;
            surfaces.push(crate::surfaces::Surface {
                id: tile.ground.id.clone(),
                asset: tile.ground.id.clone(),
                pose: Isometry::translation(x, 0., z),
                shape: tile.shape.clone(),
            });
            let mut add = |asset: &Asset, color| {
                meshes.assets.push(asset.clone());
                meshes.instances.push(Instance {
                    id: asset.id.clone(),
                    asset: asset.id.clone(),
                    position: [x, 0., z],
                    rotation: [0., 0., 0., 1.],
                    scale: 1.,
                    color,
                    playback: None,
                    attachment: None,
                });
            };
            add(&tile.ground, [1.; 3]);
            let water_offset = glam::Vec3::new(x, 0., z);
            self.water.extend(tile.water.iter().map(|batch| batch.draw(water_offset)));
            for (index, prop) in tile.props.iter().enumerate() {
                let rock = &self.source.rocks[prop.asset];
                let variant = &rock.variants[prop.variant];
                let id = format!("rock_{}_{}_{index}", key[0], key[1]);
                let position = [x + prop.position[0], prop.position[1], z + prop.position[2]];
                if let Some(shapes) = &variant.shapes {
                    surfaces.push(crate::surfaces::Surface {
                        id: id.clone(),
                        asset: variant.asset.id.clone(),
                        pose: Isometry::new(position.into(), vector![0., prop.yaw, 0.]),
                        shape: shapes[prop.scale].clone(),
                    });
                }
                meshes.instances.push(Instance {
                    id,
                    asset: variant.asset.id.clone(),
                    position,
                    rotation: glam::Quat::from_rotation_y(prop.yaw).to_array(),
                    scale: rock.scales[prop.scale],
                    color: rock.rule.color,
                    playback: None,
                    attachment: None,
                });
            }
            for (chain_index, placement) in tile.massifs.iter().enumerate() {
                massifs::append(
                    &self.source.massifs,
                    placement,
                    *key,
                    chain_index,
                    [x, 0., z],
                    &mut meshes,
                    &mut surfaces,
                );
            }
        }
        if self.vegetation.is_some() {
            self.terrain_meshes = Some(meshes.clone());
        }
        self.meshes = meshes;
        Ok(surfaces)
    }

    fn refresh_vegetation_at(&mut self, point: Position) -> Result<()> {
        let Some(state) = self.vegetation.as_mut() else {
            return Ok(());
        };
        if state.refresh(&self.source, &self.tiles, self.center, point)? {
            self.meshes.clone_from(
                self.terrain_meshes
                    .as_ref()
                    .expect("vegetated terrain base"),
            );
            state.append(&mut self.meshes, self.center);
        }
        Ok(())
    }

    pub fn refresh_vegetation(&mut self, local: [f32; 3]) -> Result<()> {
        if self.vegetation.is_none() {
            return Ok(());
        }
        self.refresh_vegetation_at(self.point(local)?)
    }

    pub fn vegetation(&self) -> Option<&Arc<vegetation::Prepared>> {
        self.vegetation.as_ref().map(|state| &state.prepared)
    }

    pub fn lods(&self) -> Option<&Arc<crate::mesh_lods::Document>> {
        self.lods.as_ref()
    }

    pub fn massif_info(&self) -> Result<Vec<serde_json::Value>> {
        self.tiles.iter().flat_map(|(key, tile)| {
            tile.massifs.iter().enumerate().map(move |(chain_index, placement)| {
                let position = translated(datum(*key)?, placement.position.map(f64::from))?;
                Ok(serde_json::json!({"id": massifs::id(&self.source.massifs, placement),
                    "position": position, "chain_index": chain_index, "yaw_degrees": placement.yaw.to_degrees()}))
            })
        }).collect()
    }

    pub(crate) fn ground_cover(&self) -> Option<&ground_cover::Prepared> {
        self.source.ground_cover.as_ref()
    }

    pub fn vegetation_info(&self) -> Option<serde_json::Value> {
        self.vegetation.as_ref().map(vegetation::State::inspect)
    }

    pub fn grass_frame(&self) -> Option<crate::planet::grass::Frame> {
        self.vegetation.as_ref()?.grass_frame(self.center)
    }

    pub(crate) fn draw_water(&self, frame: &mut crate::meshes::Frame, tick: u64) {
        if !self.water.is_empty() {
            frame.perennial.clone_from(&self.water);
            frame.water_film = Some(Arc::new(water::frame(tick, self.origin_from_start())));
        }
    }

    pub(crate) fn water_info(&self) -> serde_json::Value {
        let triangles = self.tiles.values().flat_map(|tile| &tile.water)
            .map(crate::planet::hydrography::StillWater::triangles)
            .sum::<usize>();
        serde_json::json!({
            "renderer": "hydrography", "resident_batches": self.water.len(),
            "resident_triangles": triangles,
        })
    }

    pub fn keys(&self) -> impl Iterator<Item = [i64; 2]> + '_ {
        self.tiles.keys().copied()
    }
}
