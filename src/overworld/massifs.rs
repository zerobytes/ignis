//! Resident copies of shared, native volumetric rock recipes.
use super::{CELL_METERS, CELLS, Source, TileKey, datum, surface_frame, translated};
use crate::{
    horizon_lod::generated,
    massif::{self, Massif},
    meshes::{Asset, Document, Geometry, Instance},
    model::{Result, invalid},
    procedural_fields::random,
    surfaces::Surface,
};
use glam::{Quat, Vec2, Vec3};
use rapier3d::prelude::*;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, sync::Arc};

#[derive(Debug, Clone, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Rule {
    /// Chance of a massif in a tile whose placement lies in this biome.
    pub occupancy: f64,
    pub minimum_biome_weight: f64,
    /// Templates in local space. The overworld supplies the base position.
    pub templates: Vec<Massif>,
    /// Alternative chains assembled from the same shared templates.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub chains: Vec<Chain>,
}

#[derive(Debug, Clone, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Chain {
    pub anchor: String,
    pub members: Vec<ChainMember>,
}

#[derive(Debug, Clone, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ChainMember {
    pub template: String,
    /// X and Z offset from the anchor, in its rotated local frame.
    pub offset_meters: [f32; 2],
    /// Rotation relative to the anchor, replacing the template's default yaw.
    pub yaw_degrees: f32,
}

pub(super) type Catalog = Vec<Option<BiomeMassifs>>;

pub(super) struct BiomeMassifs {
    occupancy: f64,
    minimum_biome_weight: f64,
    templates: Vec<Template>,
    chains: Vec<Layout>,
}

struct Layout {
    anchor: usize,
    members: Vec<Companion>,
}

struct Companion {
    template: usize,
    offset: Vec3,
    yaw: f32,
}

struct Template {
    id: String,
    parts: Vec<Part>,
    lod: Option<Arc<generated::Pack>>,
    radius: f64,
    footprint: Vec2,
    base_depth: f32,
    ceiling: f32,
    yaw: f32,
}

impl Template {
    fn base_elevation(&self, ground: &Geometry, [x, z]: [f64; 2]) -> Option<f32> {
        if [x, z]
            .iter()
            .any(|p| *p < self.radius || *p > CELL_METERS - self.radius)
        {
            return None;
        }
        let (ground_y, normal) = surface_frame(ground, x as f32, z as f32);
        if normal.y < 0.87 {
            return None;
        }
        let lower_ground = minimum_ground(ground, [x, z], self.radius);
        let height = ground_y.min(lower_ground + self.base_depth - 1.);
        (height >= ground_y - self.base_depth * 0.45).then_some(height)
    }
}

struct Part {
    asset: Asset,
    color: [f32; 3],
    shape: Option<SharedShape>,
}

pub(super) struct Placement {
    biome: usize,
    template: usize,
    pub(super) position: [f32; 3],
    pub(super) yaw: f32,
}

pub(super) fn prepare(biomes: &[super::Biome], resolution: Option<u16>) -> Result<Catalog> {
    let mut ids = std::collections::BTreeSet::new();
    biomes
        .iter()
        .map(|biome| {
            let Some(rule) = &biome.massifs else {
                return Ok(None);
            };
            if !(0. ..=1.).contains(&rule.occupancy)
                || !(0.5..=1.).contains(&rule.minimum_biome_weight)
                || !(1..=4).contains(&rule.templates.len())
                || rule.chains.len() > 8
            {
                return Err(invalid(
                    "Overworld massifs need 1..4 templates, at most 8 chains, occupancy 0..1 and biome weight 0.5..1",
                ));
            }
            let templates: Vec<Template> = rule
                .templates
                .iter()
                .map(|recipe| {
                    recipe.validate()?;
                    if recipe.position != [0.; 3] || !ids.insert(recipe.id.as_str()) {
                        return Err(invalid(
                            "Overworld massif templates need a zero position and a unique ID",
                        ));
                    }
                    let (lo, hi) = massif::Field::new(recipe).bounds();
                    let radius = lo.x.abs().max(hi.x.abs()).hypot(lo.z.abs().max(hi.z.abs()));
                    if radius >= CELL_METERS * 0.45 {
                        return Err(invalid(
                            "Overworld massif footprint must fit inside its generating tile",
                        ));
                    }
                    let mut recipe = recipe.clone();
                    if let Some(material) = &mut recipe.material {
                        super::bake_rock_material(material, resolution)?;
                    }
                    let (assets, _) = massif::build_assets(&recipe)?;
                    let assets = compact(assets, recipe.tile * 2.);
                    let sources: Vec<_> = assets.iter().map(|(asset, _)| asset.clone()).collect();
                    let lod = massif::lod_pack_for_assets(&sources, &recipe)?.map(|mut pack| {
                        for (index, level) in pack.levels.iter_mut().enumerate() {
                            let region = recipe.tile * 4. * (1u32 << index) as f32;
                            level.assets = compact(std::mem::take(&mut level.assets), region);
                        }
                        Arc::new(pack)
                    });
                    let parts = assets
                        .into_iter()
                        .map(|(asset, color)| {
                            let shape = recipe
                                .collision
                                .then(|| {
                                    SharedShape::trimesh_with_flags(
                                        asset
                                            .geometry
                                            .positions
                                            .iter()
                                            .copied()
                                            .map(Point::from)
                                            .collect(),
                                        asset.geometry.triangles.clone(),
                                        TriMeshFlags::FIX_INTERNAL_EDGES,
                                    )
                                    .map_err(|error| invalid(error.to_string()))
                                })
                                .transpose()?;
                            Ok(Part {
                                asset,
                                color,
                                shape,
                            })
                        })
                        .collect::<Result<_>>()?;
                    Ok(Template {
                        id: recipe.id.clone(),
                        parts,
                        lod,
                        radius,
                        footprint: Vec2::new(recipe.shape.width, recipe.shape.depth) * 0.5,
                        base_depth: recipe.base_depth,
                        ceiling: hi.y as f32,
                        yaw: recipe.yaw_degrees.to_radians(),
                    })
                })
                .collect::<Result<_>>()?;
            let chains = prepare_chains(&rule.chains, &templates)?;
            Ok(Some(BiomeMassifs {
                occupancy: rule.occupancy,
                minimum_biome_weight: rule.minimum_biome_weight,
                templates,
                chains,
            }))
        })
        .collect()
}

fn prepare_chains(chains: &[Chain], templates: &[Template]) -> Result<Vec<Layout>> {
    let find = |id: &str| {
        templates
            .iter()
            .position(|template| template.id == id)
            .ok_or_else(|| invalid(format!("Unknown massif template {id} in chain")))
    };
    let mut layouts = Vec::with_capacity(chains.len());
    for chain in chains {
        let anchor = find(&chain.anchor)?;
        if !(1..=3).contains(&chain.members.len()) {
            return Err(invalid(
                "A massif chain needs 1..3 members after its anchor",
            ));
        }
        let mut members = Vec::with_capacity(chain.members.len());
        let mut previous = anchor;
        let mut previous_offset = Vec3::ZERO;
        for member in &chain.members {
            let template = find(&member.template)?;
            let [x, z] = member.offset_meters;
            let offset = Vec3::new(x, 0., z);
            let separation = f64::from(offset.distance(previous_offset));
            if !offset.is_finite()
                || f64::from(offset.length()) + templates[template].radius > CELL_METERS
                || !(0. ..=360.).contains(&member.yaw_degrees.abs())
                || separation <= 0.
                || separation >= templates[previous].radius + templates[template].radius
            {
                return Err(invalid(
                    "Invalid massif chain offset, rotation or separation",
                ));
            }
            members.push(Companion {
                template,
                offset,
                yaw: member.yaw_degrees.to_radians(),
            });
            previous = template;
            previous_offset = offset;
        }
        layouts.push(Layout { anchor, members });
    }
    Ok(layouts)
}

/// Combine same-colour pieces in local groups. The renderer can still cull
/// groups independently, and geometry and collision keep the original faces.
fn compact(pieces: Vec<(Asset, [f32; 3])>, region: f32) -> Vec<(Asset, [f32; 3])> {
    let mut groups = BTreeMap::<([i32; 3], [u32; 3]), (Asset, [f32; 3])>::new();
    for (piece, color) in pieces {
        let mut lo = Vec3::splat(f32::INFINITY);
        let mut hi = Vec3::splat(f32::NEG_INFINITY);
        for &point in &piece.geometry.positions {
            lo = lo.min(Vec3::from(point));
            hi = hi.max(Vec3::from(point));
        }
        let cell = ((lo + hi) * (0.5 / region)).floor().as_ivec3().to_array();
        match groups.entry((cell, color.map(f32::to_bits))) {
            std::collections::btree_map::Entry::Vacant(slot) => {
                slot.insert((piece, color));
            }
            std::collections::btree_map::Entry::Occupied(mut slot) => {
                let mesh = Arc::make_mut(&mut slot.get_mut().0.geometry);
                let start = mesh.positions.len() as u32;
                mesh.positions.extend_from_slice(&piece.geometry.positions);
                mesh.triangles.extend(
                    piece
                        .geometry
                        .triangles
                        .iter()
                        .map(|face| face.map(|i| i + start)),
                );
            }
        }
    }
    groups.into_values().collect()
}

pub(super) fn place(
    key: TileKey,
    seed: u64,
    source: &Source,
    ground: &Geometry,
) -> Result<Vec<Placement>> {
    if source.massifs.iter().all(Option::is_none) {
        return Ok(Vec::new());
    }
    let seed = seed ^ 0x613c728b1a9645a9;
    let origin = datum(key)?;
    for trial in 0..8 {
        let sample = |salt: u64| random(seed ^ (trial * 16 + salt));
        let [x, z] = [sample(0) * CELL_METERS, sample(1) * CELL_METERS];
        let (_, weights) = source.weights(translated(origin, [x, 0., z])?)?;
        let Some((biome, catalog)) =
            source
                .massifs
                .iter()
                .enumerate()
                .find_map(|(index, catalog)| {
                    catalog
                        .as_ref()
                        .filter(|rule| weights[index] >= rule.minimum_biome_weight)
                        .map(|rule| (index, rule))
                })
        else {
            continue;
        };
        if random(seed ^ 0x1b) >= catalog.occupancy || source.water(weights).is_some() {
            continue;
        }
        let template = (sample(2) * catalog.templates.len() as f64) as usize;
        let model = &catalog.templates[template];
        let Some(height) = model.base_elevation(ground, [x, z]) else {
            continue;
        };
        let yaw = model.yaw + (sample(3) as f32 - 0.5) * std::f32::consts::TAU;
        let mut placements = vec![Placement {
            biome,
            template,
            position: [x as f32, height, z as f32],
            yaw,
        }];
        let mut layouts = catalog
            .chains
            .iter()
            .filter(|layout| layout.anchor == template);
        let selection = (random(seed ^ 0x7a8c2e05) * layouts.clone().count() as f64) as usize;
        if let Some(layout) = layouts.nth(selection) {
            let rotation = Quat::from_rotation_y(yaw);
            for member in &layout.members {
                let offset = rotation * member.offset;
                let [x, z] = [x + f64::from(offset.x), z + f64::from(offset.z)];
                let model = &catalog.templates[member.template];
                let Some(height) = model.base_elevation(ground, [x, z]) else {
                    break;
                };
                let (_, weights) = source.weights(translated(origin, [x, 0., z])?)?;
                if weights[biome] < catalog.minimum_biome_weight || source.water(weights).is_some()
                {
                    break;
                }
                placements.push(Placement {
                    biome,
                    template: member.template,
                    position: [x as f32, height, z as f32],
                    yaw: yaw + member.yaw,
                });
            }
        }
        return Ok(placements);
    }
    Ok(Vec::new())
}

fn minimum_ground(mesh: &Geometry, position: [f64; 2], radius: f64) -> f32 {
    let step = CELL_METERS / f64::from(CELLS);
    let start = position.map(|p| ((p - radius) / step).floor() as usize);
    let end = position.map(|p| (((p + radius) / step).ceil() as usize).min(CELLS as usize));
    let stride = CELLS as usize + 1;
    (start[1]..=end[1])
        .flat_map(|z| (start[0]..=end[0]).map(move |x| mesh.positions[z * stride + x][1]))
        .fold(f32::INFINITY, f32::min)
}

pub(super) fn assets(catalog: &Catalog) -> impl Iterator<Item = &Asset> {
    catalog
        .iter()
        .flatten()
        .flat_map(|rule| &rule.templates)
        .flat_map(|template| template.parts.iter().map(|part| &part.asset))
}

pub(super) fn lods(catalog: &Catalog) -> impl Iterator<Item = &Arc<generated::Pack>> {
    catalog
        .iter()
        .flatten()
        .flat_map(|rule| &rule.templates)
        .filter_map(|template| template.lod.as_ref())
}

pub(super) fn id<'a>(catalog: &'a Catalog, placement: &Placement) -> &'a str {
    &catalog[placement.biome].as_ref().unwrap().templates[placement.template].id
}

pub(super) fn aprons(
    catalog: &Catalog,
    placements: &[Placement],
    ground: &Geometry,
    seed: u64,
) -> Vec<super::rock_deposits::Apron> {
    placements
        .iter()
        .enumerate()
        .flat_map(|(index, placement)| {
            let seed = seed ^ (index as u64).wrapping_mul(0x9e3779b97f4a7c15);
            aprons_at(catalog, placement, ground, seed)
                .into_iter()
                .filter(move |apron| {
                    let [x, z] = apron.toe.to_array();
                    let (terrain, _) = surface_frame(ground, x, z);
                    !placements.iter().enumerate().any(|(other, placement)| {
                        other != index
                            && height_at(catalog, placement, x, z, terrain) > terrain + 0.8
                    })
                })
        })
        .collect()
}

fn aprons_at(
    catalog: &Catalog,
    placement: &Placement,
    ground: &Geometry,
    seed: u64,
) -> Vec<super::rock_deposits::Apron> {
    let template = &catalog[placement.biome].as_ref().unwrap().templates[placement.template];
    let root = Vec2::new(placement.position[0], placement.position[2]);
    let tagged = |i: u64, salt: u64| random(seed ^ (i * 19 + salt) ^ 0xa69787);
    (0..5)
        .filter_map(|i| {
            let yaw =
                placement.yaw + ((i as f64 + tagged(i, 0)) / 5. * std::f64::consts::TAU) as f32;
            let outward = Vec2::new(yaw.sin(), yaw.cos());
            let local_yaw = yaw - placement.yaw;
            let local = Vec2::new(local_yaw.sin(), local_yaw.cos());
            let assumed_toe = 1. / (local / template.footprint).length();
            let mut distance = assumed_toe;
            // Find the last exposed rock along this sector when the massif
            // has a collider. Step from beyond the nominal footprint inward.
            for step in 0..10 {
                let trial = assumed_toe * (1.44 - 0.085 * step as f32);
                let point = root + outward * trial;
                if point.min_element() < 0. || point.max_element() > CELL_METERS as f32 {
                    continue;
                }
                let (height, _) = surface_frame(ground, point.x, point.y);
                if height_at(catalog, placement, point.x, point.y, height) > height + 0.8 {
                    distance = trial + 3.;
                    break;
                }
            }
            let toe = root + outward * distance;
            if toe.min_element() <= 0. || toe.max_element() >= CELL_METERS as f32 {
                return None;
            }
            let (_, normal) = surface_frame(ground, toe.x, toe.y);
            let downhill = Vec2::new(normal.x, normal.z);
            let grade = downhill.dot(outward);
            if grade < -0.17 {
                return None;
            }
            let direction = (outward + 1.5 * downhill).normalize_or(outward);
            Some(super::rock_deposits::Apron {
                toe,
                outward: direction,
                length_factor: (0.72 + tagged(i, 1) as f32 * 0.44)
                    * (1. + grade.clamp(-0.15, 0.24)),
            })
        })
        .collect()
}

pub(super) fn chain_height(
    catalog: &Catalog,
    placements: &[Placement],
    x: f32,
    z: f32,
    terrain: f32,
) -> f32 {
    placements
        .iter()
        .map(|placement| height_at(catalog, placement, x, z, terrain))
        .fold(terrain, f32::max)
}

fn height_at(catalog: &Catalog, placement: &Placement, x: f32, z: f32, terrain: f32) -> f32 {
    let template = &catalog[placement.biome].as_ref().unwrap().templates[placement.template];
    if (x - placement.position[0]).hypot(z - placement.position[2]) > template.radius as f32 {
        return terrain;
    }
    let top = terrain.max(placement.position[1] + template.ceiling) + 1.;
    let ray = Ray::new(point![x, top, z], vector![0., -1., 0.]);
    let pose = Isometry::new(placement.position.into(), vector![0., placement.yaw, 0.]);
    template
        .parts
        .iter()
        .filter_map(|part| {
            part.shape
                .as_ref()?
                .cast_ray(&pose, &ray, top - terrain, false)
                .map(|hit| top - hit)
        })
        .fold(terrain, f32::max)
}

pub(super) fn append(
    catalog: &Catalog,
    placement: &Placement,
    key: TileKey,
    chain_index: usize,
    offset: [f32; 3],
    meshes: &mut Document,
    surfaces: &mut Vec<Surface>,
) {
    let template = &catalog[placement.biome].as_ref().unwrap().templates[placement.template];
    let position = (Vec3::from(offset) + Vec3::from(placement.position)).to_array();
    let rotation = Quat::from_rotation_y(placement.yaw).to_array();
    for (part_index, part) in template.parts.iter().enumerate() {
        let [x, z] = key;
        let id = if chain_index == 0 {
            format!("ow_massif_{x}_{z}_{part_index}")
        } else {
            format!("ow_massif_{x}_{z}_chain_{chain_index}_{part_index}")
        };
        let asset = part.asset.id.clone();
        if let Some(shape) = &part.shape {
            surfaces.push(Surface {
                id: id.clone(),
                asset: asset.clone(),
                pose: Isometry::new(position.into(), vector![0., placement.yaw, 0.]),
                shape: shape.clone(),
            });
        }
        meshes.instances.push(Instance {
            id,
            asset,
            position,
            rotation,
            scale: 1.,
            color: part.color,
            playback: None,
            attachment: None,
        });
    }
}
