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
pub(crate) mod vegetation;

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
    pub vegetation: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Biome {
    pub id: String,
    /// Climate coordinates: temperature and moisture, each normalized 0..1.
    pub climate: [f64; 2],
    pub relief: Draft,
    pub color: [f32; 3],
    pub detail_color: [f32; 3],
    pub water_level_meters: Option<f32>,
    #[serde(default)]
    pub rocks: Vec<RockRule>,
}

#[derive(Debug, Clone, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RockRule {
    pub candidates: u16,
    pub recipe: crate::rocks::Recipe,
    pub scale: [f32; 2],
    pub color: [f32; 3],
    pub collision: bool,
}

struct RockAsset {
    biome: usize,
    asset: Asset,
    rule: RockRule,
    scales: [f32; 4],
    half_height: f32,
    shapes: Option<Vec<SharedShape>>,
}

struct Prop {
    asset: usize,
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
    pub(crate) fn new(config: Arc<Config>) -> Result<Self> {
        let start: Coordinates = config.start.into();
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
            relief.push(compile(&biome.relief, [-2000., 2000.])?);
            if biome.rocks.len() > 4 {
                return Err(invalid(
                    "Overworld supports at most four rock rules per biome",
                ));
            }
            for (rule_index, rule) in biome.rocks.iter().enumerate() {
                rocks.push(RockAsset::new(index, rule_index, rule.clone())?);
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
        let detail = Draft {
            nodes: vec![crate::terrain::surface::Node::Noise {
                seed: (config.seed ^ (config.seed >> 32)) as u32,
                period_meters: 64,
                octaves: 4,
                persistence: 0.54,
                amplitude_meters: 1.,
                style: crate::terrain::NoiseKind::Smooth,
            }],
            output: 0,
        }
        .prepare()?
        .compile(domain)?;
        Ok(Self {
            temperature,
            moisture,
            detail,
            relief,
            rocks,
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

    fn color(&self, point: Position, weights: [f64; MAX_BIOMES]) -> Result<[f32; 3]> {
        let grain = (self.detail.sample(point)? * 0.5 + 0.5) as f32;
        let mut color = [0.; 3];
        for (biome, weight) in self.config.biomes.iter().zip(weights) {
            for (channel, value) in color.iter_mut().enumerate() {
                *value += weight as f32
                    * (biome.color[channel] * (1. - grain) + biome.detail_color[channel] * grain);
            }
        }
        Ok(color)
    }

    fn water(&self, weights: [f64; MAX_BIOMES]) -> Option<f32> {
        self.config
            .biomes
            .iter()
            .zip(weights)
            .find_map(|(biome, weight)| {
                (weight > 0.65)
                    .then_some(biome.water_level_meters)
                    .flatten()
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
        Ok(serde_json::json!({
            "position": point, "height_meters": sample.height, "climate": sample.climate,
            "biomes": self.config.biomes.iter().zip(sample.weights)
                .map(|(biome, weight)| (&biome.id, weight)).collect::<BTreeMap<_, _>>(),
            "water_level_meters": sample.water, "surface_color": self.color(horizontal, sample.weights)?,
        }))
    }
}

struct Tile {
    ground: Asset,
    shape: SharedShape,
    water: Option<Asset>,
    props: Vec<Prop>,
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

impl RockAsset {
    fn new(biome: usize, index: usize, rule: RockRule) -> Result<Self> {
        if !rule.scale.iter().all(|v| (0.05..=12.).contains(v))
            || rule.scale[0] > rule.scale[1]
            || !rule.color.iter().all(|v| (0. ..=1.).contains(v))
            || rule.recipe.detail.is_some_and(|value| value > 2)
            || rule
                .recipe
                .size
                .is_some_and(|size| size.iter().any(|v| *v > 50.))
        {
            return Err(invalid(
                "Invalid overworld rock scale, color, size or detail",
            ));
        }
        let rock = crate::rocks::generate(&rule.recipe)?;
        let half_height = rock.extents()[1] * 0.5;
        let mut asset = mesh(
            format!("world_rock_{biome}_{index}"),
            rock.geometry.positions,
            rock.geometry.triangles,
            None,
            Material {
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
            },
        );
        asset.shading = Shading::Flat;
        let [min, max] = rule.scale;
        let scales = std::array::from_fn(|i| min + (max - min) * i as f32 / 3.);
        let shapes = if rule.collision {
            Some(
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
                    .collect::<Result<Vec<_>>>()?,
            )
        } else {
            None
        };
        Ok(Self {
            biome,
            asset,
            rule,
            scales,
            half_height,
            shapes,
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
    fn new(key: TileKey, source: &Source) -> Result<Self> {
        let id = format!("ground_{}_{}", key[0], key[1]);
        let origin = datum(key)?;
        let count = ((CELLS + 1) * (CELLS + 1)) as usize;
        let mut vertices = Vec::with_capacity(count);
        let mut water = Vec::with_capacity(count);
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
                water.push(sample.water);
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
        let mut samples = Vec::with_capacity(crate::materials::recipe::sample_count(TEXTURE));
        for z in 0..tex {
            for x in 0..tex {
                let offset = [x, z].map(|s| {
                    ((f64::from(s) - 1.) / f64::from(tex - 3)).clamp(0., 1.) * CELL_METERS
                });
                let point = translated(origin, [offset[0], 0., offset[1]])?;
                let (_, weights) = source.weights(point)?;
                let [r, g, b] = source.color(point, weights)?;
                samples.push(Sample {
                    color_roughness: [r, g, b, 0.93],
                    ..Default::default()
                });
            }
        }
        let ground = mesh(
            id,
            vertices,
            faces,
            Some(uv),
            crate::terrain_workshop::atlas_material(samples, TEXTURE)?,
        );
        let geometry = &ground.geometry;
        let mut water_positions = Vec::new();
        let mut water_faces = Vec::new();
        for face in &geometry.triangles {
            let ids = face.map(|i| i as usize);
            if let [Some(a), Some(b), Some(c)] = ids.map(|i| water[i])
                && a == b
                && a == c
                && ids.iter().any(|&i| geometry.positions[i][1] < a)
            {
                let start = water_positions.len() as u32;
                water_positions.extend(ids.map(|i| {
                    let [x, _, z] = geometry.positions[i];
                    [x, a, z]
                }));
                water_faces.push([start, start + 1, start + 2]);
            }
        }
        let water = (!water_faces.is_empty()).then(|| {
            mesh(
                format!("water_{}_{}", key[0], key[1]),
                water_positions,
                water_faces,
                None,
                Material {
                    reflectance: Some(crate::materials::Reflectance {
                        roughness: 0.38,
                        f0: 0.03,
                        metallic: 0.,
                    }),
                    ..Default::default()
                },
            )
        });
        let mut props = Vec::new();
        let seed = source.config.seed
            ^ crate::procedural_fields::random(key[0] as u64)
                .to_bits()
                .rotate_left(17)
            ^ crate::procedural_fields::random(key[1] as u64)
                .to_bits()
                .rotate_left(41);
        for (asset, rock) in source.rocks.iter().enumerate() {
            for candidate in 0..u64::from(rock.rule.candidates) {
                let id = seed
                    ^ (asset as u64).rotate_left(32)
                    ^ candidate.wrapping_mul(0x9e3779b97f4a7c15);
                let random = |salt| crate::procedural_fields::random(id ^ salt);
                let x = (random(0) * CELL_METERS) as f32;
                let z = (random(1) * CELL_METERS) as f32;
                let (_, weights) =
                    source.weights(translated(origin, [f64::from(x), 0., f64::from(z)])?)?;
                if weights[rock.biome] < 0.46 {
                    continue;
                }
                let (height, slope) = surface_height(&ground.geometry, x, z);
                if slope > 0.95 || source.water(weights).is_some_and(|level| height < level) {
                    continue;
                }
                let scale = (random(2) * 4.) as usize;
                props.push(Prop {
                    asset,
                    scale,
                    yaw: (random(3) * std::f64::consts::TAU) as f32,
                    position: [x, height + rock.half_height * rock.scales[scale] * 0.48, z],
                });
            }
        }
        Ok(Self {
            ground,
            shape,
            water,
            props,
        })
    }
}

pub(crate) struct World {
    pub config: Arc<Config>,
    pub source: Source,
    pub meshes: Document,
    pub center: TileKey,
    tiles: BTreeMap<TileKey, Tile>,
    vegetation: Option<vegetation::State>,
    terrain_meshes: Option<Document>,
}

impl World {
    pub fn new(config: Arc<Config>, vegetation: Option<Arc<vegetation::Prepared>>) -> Result<Self> {
        let source = Source::new(config.clone())?;
        let start: Coordinates = config.start.into();
        let center = [start.cell[0], start.cell[2]];
        let mut world = Self {
            config,
            source,
            meshes: Document::default(),
            center,
            tiles: BTreeMap::new(),
            vegetation: vegetation.map(vegetation::State::new),
            terrain_meshes: None,
        };
        world.move_to(center)?;
        Ok(world)
    }

    pub fn point(&self, local: [f32; 3]) -> Result<Position> {
        translated(datum(self.center)?, local.map(f64::from))
    }

    pub fn spawn_local(&self, half: f32) -> Result<[f32; 3]> {
        let start: Coordinates = self.config.start.into();
        let x = start.offset[0] as f32;
        let z = start.offset[2] as f32;
        let (y, _) = surface_height(&self.tiles[&self.center].ground.geometry, x, z);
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
        let mut meshes = Document::default();
        meshes
            .assets
            .extend(self.source.rocks.iter().map(|rock| rock.asset.clone()));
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
            if let Some(water) = &tile.water {
                add(water, [0.061, 0.137, 0.122]);
            }
            for (index, prop) in tile.props.iter().enumerate() {
                let rock = &self.source.rocks[prop.asset];
                let id = format!("rock_{}_{}_{index}", key[0], key[1]);
                let position = [x + prop.position[0], prop.position[1], z + prop.position[2]];
                if let Some(shapes) = &rock.shapes {
                    surfaces.push(crate::surfaces::Surface {
                        id: id.clone(),
                        asset: rock.asset.id.clone(),
                        pose: Isometry::new(position.into(), vector![0., prop.yaw, 0.]),
                        shape: shapes[prop.scale].clone(),
                    });
                }
                meshes.instances.push(Instance {
                    id,
                    asset: rock.asset.id.clone(),
                    position,
                    rotation: glam::Quat::from_rotation_y(prop.yaw).to_array(),
                    scale: rock.scales[prop.scale],
                    color: rock.rule.color,
                    playback: None,
                    attachment: None,
                });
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

    pub fn vegetation_info(&self) -> Option<serde_json::Value> {
        self.vegetation.as_ref().map(vegetation::State::inspect)
    }

    pub fn grass_frame(&self) -> Option<crate::planet::grass::Frame> {
        self.vegetation.as_ref()?.grass_frame(self.center)
    }

    pub fn keys(&self) -> impl Iterator<Item = [i64; 2]> + '_ {
        self.tiles.keys().copied()
    }
}
