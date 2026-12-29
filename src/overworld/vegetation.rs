//! Resident populations for planar worlds. Every instance is regenerated from
//! global coordinates and a shared, native botanical template.
use super::*;
use crate::botany::{representations, species::Profile};
use crate::wind;
use glam::{Quat, Vec3};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::File,
    io::{BufReader, BufWriter, Read, Write},
    path::Path,
};

type Key = [i128; 2];
type Band = [f64; 4];
const EVERYWHERE: Band = [-1e6, -1e6, 1e6, 1e6];
const DRY: Band = [-1e6, -1e6, 0., 0.03];

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Config {
    version: u16,
    #[serde(default)]
    wind: wind::Document,
    #[serde(default = "default_impostor_pixels")]
    impostor_pixels: usize,
    profiles: Vec<Template>,
    layers: Vec<Layer>,
    grass: Option<grass::Settings>,
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct Template {
    profile: String,
    seeds: Vec<u64>,
    #[serde(default)]
    projected_lod: bool,
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct Layer {
    id: String,
    cell_meters: u16,
    divisions: u8,
    radius: u8,
    patch_meters: u32,
    rules: Vec<Rule>,
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct Rule {
    species: String,
    biomes: BTreeMap<String, f64>,
    #[serde(default)]
    biome_weight: Option<Band>,
    scale: [f32; 2],
    #[serde(default = "everywhere")]
    elevation: Band,
    #[serde(default = "everywhere")]
    slope: Band,
    #[serde(default = "everywhere")]
    cover: Band,
    #[serde(default = "dry")]
    water_depth: Band,
    #[serde(default)]
    float: bool,
    #[serde(default)]
    follow_slope: bool,
    #[serde(default)]
    bury_meters: f32,
}

fn everywhere() -> Band {
    EVERYWHERE
}
fn default_impostor_pixels() -> usize {
    128
}
fn dry() -> Band {
    DRY
}

struct PreparedLayer {
    spec: Layer,
    rules: Vec<(usize, Vec<(usize, f64)>)>,
    patch: Compiled,
}

struct Variant {
    parts: Vec<Instance>,
}

struct Species {
    id: String,
    variants: Vec<Variant>,
    source_triangles: usize,
    representations: Vec<serde_json::Value>,
}

pub(crate) struct Prepared {
    pub wind: wind::Document,
    layers: Vec<PreparedLayer>,
    species: Vec<Species>,
    assets: Vec<Asset>,
    biomes: Vec<String>,
    cached_templates: usize,
    pub lods: Arc<crate::mesh_lods::Document>,
    grass: Option<grass::Prepared>,
}

// Limit the local input stream independently of the size of a generated tree.
// Fixed bark texels are derived once per species, never serialized per variant.
const CACHE_LIMIT: u64 = representations::MAX_BYTES as u64;

#[derive(Serialize, Deserialize)]
struct BakedTemplate {
    key: [u8; 32],
    document: Document,
    pack: Option<representations::Pack>,
}

impl BakedTemplate {
    fn bark_slots(&mut self, profile: &Profile, restore: bool) -> Option<()> {
        let Some(bark) = &profile.settings.bark_material else { return Some(()) };
        let mut shared = None;
        for material in self.document.assets.iter_mut().map(|a| &mut a.material)
            .chain(self.pack.iter_mut().flat_map(|p| p.materials.iter_mut())) {
            let Some(program) = &mut material.procedural else { continue };
            if program.recipe != bark.recipe { continue; }
            if restore && program.fixed.is_none() {
                if shared.is_none() { shared = Some(bark.build().ok()?); }
                *program = shared.as_ref()?.clone();
            } else if !restore && program.fixed.as_ref().is_some_and(|f| f.resolution == bark.resolution) {
                Arc::make_mut(program).fixed = None;
            }
        }
        Some(())
    }
}

fn cached_template(path: &Path, key: [u8; 32], projected_lod: bool, profile: &Profile) -> Option<BakedTemplate> {
    let meta = path.symlink_metadata().ok()?;
    if !meta.is_file() || meta.len() > CACHE_LIMIT {
        return None;
    }
    let mut file = BufReader::new(File::open(path).ok()?.take(CACHE_LIMIT));
    let mut stored: BakedTemplate = ciborium::de::from_reader(&mut file).ok()?;
    if stored.key != key || stored.pack.is_some() != projected_lod {
        return None;
    }
    stored.bark_slots(profile, true)?;
    stored.document.validate().ok()?;
    if let Some(pack) = &mut stored.pack {
        pack.validate().ok()?;
        pack.bind(&stored.document).ok()?;
    }
    Some(stored)
}

fn save_template(path: &Path, source: &BakedTemplate, profile: &Profile) -> Option<()> {
    let mut baked = BakedTemplate {
        key: source.key, document: source.document.clone(), pack: source.pack.clone()
    };
    baked.bark_slots(profile, false)?;
    let mut temp = tempfile::NamedTempFile::new_in(path.parent()?).ok()?;
    {
        let mut writer = BufWriter::new(temp.as_file_mut());
        ciborium::ser::into_writer(&baked, &mut writer).ok()?;
        writer.flush().ok()?;
    }
    if temp.as_file().metadata().ok()?.len() > CACHE_LIMIT {
        return None;
    }
    temp.persist(path).ok()?;
    Some(())
}

impl Prepared {
    pub(crate) fn load(
        config: Config,
        world: &super::Config,
        cache: Option<&Path>,
        read: impl Fn(&str) -> Result<Profile>,
        read_botany: impl Fn(&str) -> Result<crate::botany::Recipe>,
    ) -> Result<Arc<Self>> {
        if config.version != 1
            || config.profiles.is_empty()
            || config.profiles.len() > 32
            || config.layers.is_empty()
            || config.layers.len() > 4
            || world.biomes.len() > MAX_BIOMES
            || !config.wind.bodies.is_empty()
            || !matches!(config.impostor_pixels, 128 | 256)
        {
            return Err(invalid(
                "Invalid overworld vegetation version, count or wind bodies",
            ));
        }
        let grass = config
            .grass
            .map(|settings| grass::Prepared::load(settings, &world.biomes, read_botany))
            .transpose()?;
        let profiles: Vec<_> = config
            .profiles
            .iter()
            .map(|spec| {
                if !spec.profile.ends_with(".ignis-species")
                    || !(1..=4).contains(&spec.seeds.len())
                    || spec.seeds.iter().copied().collect::<BTreeSet<_>>().len() != spec.seeds.len()
                {
                    return Err(invalid(
                        "Vegetation templates require .ignis-species and 1..4 distinct seeds",
                    ));
                }
                Ok((read(&spec.profile)?, spec))
            })
            .collect::<Result<_>>()?;
        let mut names = BTreeSet::new();
        if profiles.iter().any(|(p, _)| !names.insert(p.id.as_str())) {
            return Err(invalid(
                "Overworld vegetation uses each species profile once",
            ));
        }
        let domain = Domain::Plane {
            datum: super::datum([0; 2])?,
        };
        let mut ids = BTreeSet::new();
        let mut candidates = 0u32;
        let mut layers = Vec::new();
        for (i, layer) in config.layers.into_iter().enumerate() {
            let width = u32::from(layer.cell_meters);
            let radius = u32::from(layer.radius);
            if !matches!(width, 16 | 32 | 64 | 128 | 256 | 512)
                || !(1..=4).contains(&radius)
                || width * (1 + radius) > 1024 * u32::from(world.tile_radius)
                || !(2..=24).contains(&layer.divisions)
                || !layer.patch_meters.is_power_of_two()
                || !(16..=2048).contains(&layer.patch_meters)
                || layer.id.is_empty()
                || layer.id.len() > 20
                || !ids.insert(layer.id.clone())
                || layer.rules.is_empty()
                || layer.rules.len() > 48
            {
                return Err(invalid(
                    "Invalid vegetation layer grid, reach, patch period or rules",
                ));
            }
            candidates += (1 + 2 * radius).pow(2) * u32::from(layer.divisions).pow(2);
            let mut rules = Vec::new();
            for rule in &layer.rules {
                if rule.biomes.is_empty()
                    || !rule.scale.iter().all(|v| (0.05..=4.).contains(v))
                    || rule.scale[0] > rule.scale[1]
                    || !(0. ..=3.).contains(&rule.bury_meters)
                    || rule.biome_weight.is_some_and(|band| {
                        !band.iter().all(|v| (0. ..=1.).contains(v))
                            || !crate::planet::population::valid_band(band)
                    })
                    || ![rule.elevation, rule.slope, rule.cover, rule.water_depth]
                        .into_iter()
                        .all(|band| {
                            band.iter().all(|x| x.is_finite())
                                && crate::planet::population::valid_band(band)
                        })
                {
                    return Err(invalid("Invalid plant placement weights, scale or niche"));
                }
                let species = profiles
                    .iter()
                    .position(|(profile, _)| profile.id == rule.species)
                    .ok_or_else(|| {
                        invalid(format!("Unknown vegetation species {}", rule.species))
                    })?;
                let biomes = rule
                    .biomes
                    .iter()
                    .map(|(name, &weight)| {
                        let id = world
                            .biomes
                            .iter()
                            .position(|biome| biome.id == *name)
                            .ok_or_else(|| invalid(format!("Unknown vegetation biome {name}")))?;
                        if !(0. ..=1.).contains(&weight) {
                            return Err(invalid("Plant occupancy must lie within 0..1"));
                        }
                        Ok((id, weight))
                    })
                    .collect::<Result<_>>()?;
                rules.push((species, biomes));
            }
            let patch = Draft {
                nodes: vec![crate::terrain::surface::Node::Noise {
                    seed: ((world.seed ^ world.seed.rotate_right(32)) as u32)
                        .wrapping_add(8411 + i as u32 * 337),
                    period_meters: layer.patch_meters,
                    octaves: 3,
                    persistence: 0.52,
                    amplitude_meters: 0.5,
                    style: crate::terrain::NoiseKind::Smooth,
                }],
                output: 0,
            }
            .prepare()?
            .compile(domain)?;
            layers.push(PreparedLayer {
                spec: layer,
                rules,
                patch,
            });
        }
        if candidates > 65_536 {
            return Err(invalid(
                "Overworld vegetation exceeds its resident candidate budget",
            ));
        }

        let jobs: Vec<_> = profiles
            .iter()
            .enumerate()
            .flat_map(|(i, (p, spec))| {
                spec.seeds
                    .iter()
                    .enumerate()
                    .map(move |(j, &seed)| (i, j, p, seed, spec.projected_lod))
            })
            .collect();
        // Reuse the botanical compiler and the same projected representations
        // used by the planet adapter, outside simulation and render callbacks.
        let built = crate::parallel::map(&jobs, |&(i, j, p, seed, lod)| {
            let prefix = format!("ow_plant_{i}_{j}");
            let path = cache.map(|root| root.join(format!("{prefix}.cbor")));
            let mut hash = ring::digest::Context::new(&ring::digest::SHA256);
            hash.update(b"ignis-overworld-vegetation-2");
            hash.update(env!("IGNIS_BUILD_ID").as_bytes());
            hash.update(&seed.to_le_bytes());
            hash.update(&[u8::from(lod)]);
            hash.update(&(config.impostor_pixels as u16).to_le_bytes());
            hash.update(&serde_json::to_vec(p).map_err(|error| invalid(error.to_string()))?);
            let mut key = [0; 32];
            key.copy_from_slice(hash.finish().as_ref());
            if let Some(stored) = path.as_deref().and_then(|path| cached_template(path, key, lod, p)) {
                return Ok((i, stored, true));
            }
            let (recipe, compiled) = p
                .prepare(prefix, seed, p.development.reference_age_years, [0.; 3])
                .map_err(|err| invalid(format!("{} seed {seed}: {}", p.id, err.message)))?;
            let pack = lod
                .then(|| {
                    representations::compile_with_images(
                        &recipe,
                        &compiled.document,
                        &compiled,
                        config.impostor_pixels,
                    )
                })
                .transpose()
                .map_err(|err| invalid(format!("{} render package: {}", p.id, err.message)))?;
            let baked = BakedTemplate {
                key,
                document: compiled.document,
                pack,
            };
            if let Some(path) = path.as_deref() {
                save_template(path, &baked, p);
            }
            Ok((i, baked, false))
        })
        .into_iter()
        .collect::<Result<Vec<_>>>()?;
        let mut species: Vec<_> = profiles
            .iter()
            .map(|(profile, _)| Species {
                id: profile.id.clone(),
                variants: vec![],
                source_triangles: 0,
                representations: vec![],
            })
            .collect();
        let mut assets = Vec::new();
        let mut lods = crate::mesh_lods::Document::default();
        let mut cached_templates = 0;
        for (i, baked, cached) in built {
            cached_templates += usize::from(cached);
            species[i].source_triangles += baked
                .document
                .assets
                .iter()
                .map(|a| a.geometry.triangles.len())
                .sum::<usize>();
            species[i].variants.push(Variant {
                parts: baked.document.instances,
            });
            assets.extend(baked.document.assets);
            if let Some(pack) = baked.pack {
                species[i].representations.push(serde_json::json!({
                    "geometry_levels": 1 + pack.levels.len(),
                    "horizon_parts": pack.clustered.len(),
                    "leaf_models": pack.foliage.len(),
                    "hemi_octahedral": pack.impostor.as_ref().map(|a| [a.grid as usize * a.grid as usize, a.frame_px as usize]),
                    "warnings": pack.warnings,
                }));
                lods.botanical.push(Arc::new(pack));
            }
        }
        Ok(Arc::new(Self {
            wind: config.wind,
            layers,
            species,
            assets,
            biomes: world.biomes.iter().map(|biome| biome.id.clone()).collect(),
            cached_templates,
            lods: Arc::new(lods),
            grass,
        }))
    }
}

struct Plant {
    biome: usize,
    species: usize,
    variant: usize,
    position: Position,
    elevation: f32,
    rotation: [f32; 4],
    scale: f32,
    slot: u32,
}

#[derive(Default)]
struct Resident {
    center: Option<Key>,
    cells: BTreeMap<Key, Vec<Plant>>,
}

pub(super) struct State {
    pub prepared: Arc<Prepared>,
    terrain_center: Option<TileKey>,
    layers: Vec<Resident>,
    grass: grass::State,
}

fn cell(point: Position, size: u16) -> Key {
    let p: Coordinates = point.into();
    [0, 2].map(|i| {
        i128::from(p.cell[i]) * (1024 / i128::from(size))
            + (p.offset[i] / f64::from(size)).floor() as i128
    })
}

fn origin(key: Key, size: u16) -> Result<Position> {
    let steps = 1024 / i128::from(size);
    let [cell_x, cell_z] = key.map(|index| {
        i64::try_from(index.div_euclid(steps))
            .map_err(|_| invalid("Vegetation reached the world coordinate boundary"))
    });
    let [x, z] = key.map(|index| index.rem_euclid(steps) as f64 * f64::from(size));
    Position::normalize(Coordinates {
        cell: [cell_x?, 0, cell_z?],
        offset: [x, 0., z],
    })
    .map_err(|err| invalid(err.to_string()))
}

impl State {
    pub fn new(prepared: Arc<Prepared>) -> Self {
        Self {
            layers: (0..prepared.layers.len())
                .map(|_| Resident::default())
                .collect(),
            terrain_center: None,
            prepared,
            grass: grass::State::default(),
        }
    }

    pub fn refresh(
        &mut self,
        source: &Source,
        terrain: &BTreeMap<TileKey, Tile>,
        center: TileKey,
        position: Position,
    ) -> Result<bool> {
        if let Some(prepared) = &self.prepared.grass {
            self.grass.refresh(prepared, source, terrain, position)?;
        }
        let mut changed = self.terrain_center != Some(center);
        for (index, (resident, layer)) in self
            .layers
            .iter_mut()
            .zip(&self.prepared.layers)
            .enumerate()
        {
            let key = cell(position, layer.spec.cell_meters);
            if resident.center == Some(key) {
                continue;
            }
            let radius = i128::from(layer.spec.radius);
            let mut missing = Vec::new();
            for z in -radius..=radius {
                for x in -radius..=radius {
                    let candidate = [key[0] + x, key[1] + z];
                    if !resident.cells.contains_key(&candidate) {
                        missing.push(candidate);
                    }
                }
            }
            let next = crate::parallel::map(&missing, |&key| {
                layer
                    .populate(key, index, source, terrain, &self.prepared.species)
                    .map(|plants| (key, plants))
            })
            .into_iter()
            .collect::<Result<Vec<_>>>()?;
            resident
                .cells
                .retain(|[x, z], _| (x - key[0]).abs() <= radius && (z - key[1]).abs() <= radius);
            resident.cells.extend(next);
            resident.center = Some(key);
            changed = true;
        }
        self.terrain_center = Some(center);
        Ok(changed)
    }

    pub fn append(&self, target: &mut Document, center: TileKey) {
        target.assets.extend(self.prepared.assets.iter().cloned());
        for (i, layer) in self.layers.iter().enumerate() {
            for ([x, z], plants) in &layer.cells {
                for plant in plants {
                    let position: Coordinates = plant.position.into();
                    let local = |axis, tile| {
                        ((i128::from(position.cell[axis]) - i128::from(tile)) as f64 * CELL_METERS
                            + position.offset[axis]) as f32
                    };
                    let parts = &self.prepared.species[plant.species].variants[plant.variant].parts;
                    for (part, template) in parts.iter().enumerate() {
                        let mut instance = template.clone();
                        instance.id = format!("plant_{i}_{x}_{z}_{}_{part}", plant.slot);
                        instance.position =
                            [local(0, center[0]), plant.elevation, local(2, center[1])];
                        instance.rotation = plant.rotation;
                        instance.scale = plant.scale;
                        target.instances.push(instance);
                    }
                }
            }
        }
    }

    pub fn inspect(&self) -> serde_json::Value {
        let mut species = BTreeMap::<&str, usize>::new();
        let mut biomes = BTreeMap::<&str, BTreeMap<&str, usize>>::new();
        let layers: Vec<_> = self.layers.iter().zip(&self.prepared.layers).map(|(r, layer)| {
            let mut count = 0;
            for plant in r.cells.values().flatten() {
                let name = self.prepared.species[plant.species].id.as_str();
                *species.entry(name).or_default() += 1;
                let biome = self.prepared.biomes[plant.biome].as_str();
                *biomes.entry(biome).or_default().entry(name).or_default() += 1;
                count += 1;
            }
            serde_json::json!({"id": layer.spec.id, "regions": r.cells.len(), "placements": count})
        }).collect();
        serde_json::json!({
            "layers":layers, "species":species,
            "species_by_dominant_biome":biomes,
            "templates":self.prepared.species.iter().map(|s|serde_json::json!({
                "id":s.id,"variants":s.variants.len(),"source_triangles":s.source_triangles,"representations":s.representations,
            })).collect::<Vec<_>>(),
            "projected_packages":self.prepared.lods.botanical.len(),
            "cached_templates":self.prepared.cached_templates,
            "grass":self.prepared.grass.as_ref().map(|_| self.grass.inspect()),
        })
    }

    pub fn grass_frame(&self, center: TileKey) -> Option<crate::planet::grass::Frame> {
        self.grass.frame(self.prepared.grass.as_ref()?, center)
    }
}

impl PreparedLayer {
    fn populate(
        &self,
        key: Key,
        layer: usize,
        source: &Source,
        terrain: &BTreeMap<TileKey, Tile>,
        species: &[Species],
    ) -> Result<Vec<Plant>> {
        use crate::planet::population::band;
        let start = origin(key, self.spec.cell_meters)?;
        let width = f64::from(self.spec.cell_meters);
        let divisions = u32::from(self.spec.divisions);
        let step = width / f64::from(divisions);
        let seed = source.config.seed
            ^ (layer as u64).wrapping_mul(0xa0761d6478bd642f)
            ^ crate::procedural_fields::random(key[0] as u64)
                .to_bits()
                .rotate_left(17)
            ^ crate::procedural_fields::random(key[1] as u64)
                .to_bits()
                .rotate_left(41);
        let mut plants = Vec::new();
        let mut weights = Vec::with_capacity(self.rules.len());
        for z in 0..divisions {
            for x in 0..divisions {
                let slot = z * divisions + x;
                let rng = |salt| {
                    crate::procedural_fields::random(
                        seed ^ u64::from(slot).wrapping_mul(0x9e3779b97f4a7c15) ^ salt,
                    )
                };
                let point = translated(
                    start,
                    [
                        (f64::from(x) + rng(0)) * step,
                        0.,
                        (f64::from(z) + rng(1)) * step,
                    ],
                )?;
                let p: Coordinates = point.into();
                let Some(tile) = terrain.get(&[p.cell[0], p.cell[2]]) else {
                    continue;
                };
                let (height, normal) = surface_frame(
                    &tile.ground.geometry,
                    p.offset[0] as f32,
                    p.offset[2] as f32,
                );
                let slope = f64::from(normal.y.clamp(0., 1.).acos().to_degrees());
                let (_, biome) = source.weights(point)?;
                let water = source.water(biome);
                let depth = water.map_or(-1e6, |surface| f64::from(surface - height));
                let cover = self.patch.sample(point)? + 0.5;
                weights.clear();
                for ((_, occupancy), rule) in self.rules.iter().zip(&self.spec.rules) {
                    let total = occupancy.iter().map(|&(i, w)| biome[i] * w).sum::<f64>();
                    let habitat = rule.biome_weight.map_or(1., |window| {
                        band(
                            window,
                            occupancy
                                .iter()
                                .map(|&(i, _)| biome[i])
                                .sum::<f64>()
                                .clamp(0., 1.),
                        )
                    });
                    weights.push(
                        total
                            * habitat
                            * band(rule.elevation, f64::from(height))
                            * band(rule.slope, slope)
                            * band(rule.cover, cover)
                            * band(rule.water_depth, depth),
                    );
                }
                let mut draw = rng(2) * weights.iter().sum::<f64>().max(1.);
                let Some(rule_index) = weights.iter().position(|weight| {
                    draw -= weight;
                    draw < 0.
                }) else {
                    continue;
                };
                let rule = &self.spec.rules[rule_index];
                let i = self.rules[rule_index].0;
                let scale = rule.scale[0] + (rule.scale[1] - rule.scale[0]) * rng(3) as f32;
                let n = species[i].variants.len();
                let variant = (rng(4) * n as f64) as usize;
                let yaw = Quat::from_rotation_y((rng(5) * std::f64::consts::TAU) as f32);
                let rotation = if rule.follow_slope {
                    Quat::from_rotation_arc(Vec3::Y, normal) * yaw
                } else {
                    yaw
                };
                let elevation = if rule.float {
                    water.unwrap_or(height)
                } else {
                    height
                };
                plants.push(Plant {
                    biome: (1..source.config.biomes.len()).fold(0, |best, candidate| {
                        if biome[candidate] > biome[best] {
                            candidate
                        } else {
                            best
                        }
                    }),
                    species: i,
                    variant,
                    position: point,
                    elevation: elevation - rule.bury_meters * scale,
                    rotation: rotation.to_array(),
                    scale,
                    slot,
                });
            }
        }
        Ok(plants)
    }
}
