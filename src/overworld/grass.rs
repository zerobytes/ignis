//! Planar terrain adapter for the shared botanical blade field.
use super::{Biome, MAX_BIOMES, Source, Tile, TileKey, surface_frame};
use crate::model::{Result, invalid};
use crate::planet::grass;
use crate::surface_field::{self, Pack, SIDE};
use crate::world_space::{CELL_METERS, Coordinates, Position};
use glam::{Mat4, Vec3};
use serde::Deserialize;
use std::{collections::BTreeMap, sync::Arc};

const BLOCK: usize = SIDE as usize;
const SITES: usize = BLOCK * BLOCK;
// Keep root addresses exact across physics-origin changes. The shared field's
// validated minimum spacing is large enough to retain every f32 bit at this scale.
const UNITS: i128 = 1 << 27;
const CELL: i128 = CELL_METERS as i128 * UNITS;
type Key = [i128; 2];

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Settings {
    profile: grass::Config,
    foliage: String,
    plume: Option<String>,
    biomes: BTreeMap<String, f32>,
    #[serde(default)]
    biome_styles: BTreeMap<String, BiomeStyle>,
    wind_response: f32,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(deny_unknown_fields)]
struct BiomeStyle {
    height_scale: f32,
    width_scale: f32,
    seedhead_scale: f32,
    tint: [f32; 3],
}

const NEUTRAL_STYLE: grass::BlockStyle = [1., 1., 1., 0., 1., 1., 1., 0.];

pub(super) struct Prepared {
    config: grass::Config,
    occupancy: [f32; MAX_BIOMES],
    styles: Option<[grass::BlockStyle; MAX_BIOMES]>,
    contact: grass::Contact,
    templates: grass::Templates,
    casts_shadows: bool,
    wind_response: Option<f32>,
    pitch: i128,
}

impl Prepared {
    pub fn load(
        settings: Settings,
        biomes: &[Biome],
        read: impl Fn(&str) -> Result<crate::botany::Recipe>,
    ) -> Result<Self> {
        let config = settings.profile;
        config.validate()?;
        let spacing = f64::from(config.spacing()) * UNITS as f64;
        if !(1. ..=CELL as f64).contains(&spacing)
            || spacing.fract() != 0.
            || settings.biomes.is_empty()
            || !(0. ..=10.).contains(&settings.wind_response)
        {
            return Err(invalid(
                "Invalid overworld grass spacing, biomes or wind response",
            ));
        }
        let mut occupancy = [0.; MAX_BIOMES];
        for (name, value) in settings.biomes {
            let id = biomes
                .iter()
                .position(|b| b.id == name)
                .ok_or_else(|| invalid(format!("Unknown grass biome {name}")))?;
            if !(0. ..=1.).contains(&value) {
                return Err(invalid("Grass biome occupancy must lie within 0..1"));
            }
            occupancy[id] = value;
        }
        let mut styles = [NEUTRAL_STYLE; MAX_BIOMES];
        let have_styles = !settings.biome_styles.is_empty();
        for (name, style) in settings.biome_styles {
            let id = biomes
                .iter()
                .position(|b| b.id == name)
                .ok_or_else(|| invalid(format!("Unknown grass style biome {name}")))?;
            if !(0.1..=2.).contains(&style.height_scale)
                || !(0.1..=2.).contains(&style.width_scale)
                || !(0. ..=1.).contains(&style.seedhead_scale)
                || !style.tint.iter().all(|value| (0. ..=2.).contains(value))
            {
                return Err(invalid(
                    "Invalid biome grass height, width, seedhead scale or tint",
                ));
            }
            let [r, g, b] = style.tint;
            styles[id] = [
                style.height_scale,
                style.width_scale,
                style.seedhead_scale,
                0.,
                r,
                g,
                b,
                0.,
            ];
        }
        let mut sources = Vec::new();
        for (path, role) in [
            (Some(settings.foliage), grass::Role::Foliage),
            (settings.plume, grass::Role::Plume),
        ] {
            if let Some(path) = path {
                if !path.ends_with(".ignis-botany") {
                    return Err(invalid("Overworld grass requires .ignis-botany sources"));
                }
                sources.push(grass::Source {
                    role,
                    recipe: Box::new(read(&path)?),
                });
            }
        }
        let templates = grass::Templates::compile(&sources, config)?;
        let contact = grass::contact_response(&sources)?;
        Ok(Self {
            config,
            occupancy,
            styles: have_styles.then_some(styles),
            contact,
            templates,
            casts_shadows: sources.iter().any(|s| s.recipe.settings.shadows.cast),
            wind_response: (settings.wind_response > 0.).then_some(settings.wind_response),
            pitch: spacing as i128,
        })
    }
}

struct Block {
    heights: [f32; SITES],
    mask: [u32; SITES / 32],
    style: grass::BlockStyle,
}

#[derive(Default)]
pub(super) struct State {
    blocks: BTreeMap<Key, Block>,
    start: Key,
    pack: Option<Arc<Pack>>,
    block_styles: Option<Arc<[grass::BlockStyle]>>,
    prepared_blocks: usize,
    planted_sites: usize,
}

fn coordinates(units: i128) -> Result<(i64, f64)> {
    let cell = i64::try_from(units.div_euclid(CELL))
        .map_err(|_| invalid("Grass reached the overworld coordinate boundary"))?;
    Ok((cell, units.rem_euclid(CELL) as f64 / UNITS as f64))
}

impl State {
    pub fn refresh(
        &mut self,
        prepared: &Prepared,
        source: &Source,
        tiles: &BTreeMap<TileKey, Tile>,
        player: Position,
    ) -> Result<()> {
        let position: Coordinates = player.into();
        let step = prepared.pitch * i128::from(SIDE);
        let side = i128::from(prepared.config.half_cells() * 2 / SIDE);
        let start = [0, 2].map(|axis| {
            let units = i128::from(position.cell[axis]) * CELL
                + (position.offset[axis] * UNITS as f64).floor() as i128;
            // Advance in two-block strips and reuse every surviving block.
            units.div_euclid(2 * step) * 2 - side / 2
        });
        if self.pack.is_some() && self.start == start {
            return Ok(());
        }
        let resident = |key: Key| (0..2).all(|i| (start[i]..start[i] + side).contains(&key[i]));
        let mut missing = Vec::new();
        for z in start[1]..start[1] + side {
            for x in start[0]..start[0] + side {
                if !self.blocks.contains_key(&[x, z]) {
                    missing.push([x, z]);
                }
            }
        }
        let incoming = crate::parallel::map(&missing, |&key| {
            Self::block(prepared, source, tiles, key).map(|block| (key, block))
        })
        .into_iter()
        .collect::<Result<Vec<_>>>()?;
        self.blocks.retain(|&key, _| resident(key));
        self.blocks.extend(incoming);
        let mut heights = Vec::with_capacity(self.blocks.len() * SITES);
        let mut mask = Vec::with_capacity(heights.capacity() / 32);
        let mut styles = prepared
            .styles
            .map(|_| Vec::with_capacity(self.blocks.len()));
        for z in start[1]..start[1] + side {
            for x in start[0]..start[0] + side {
                let block = &self.blocks[&[x, z]];
                heights.extend(block.heights);
                mask.extend(block.mask);
                if let Some(styles) = &mut styles {
                    styles.push(block.style);
                }
            }
        }
        self.start = start;
        self.prepared_blocks = missing.len();
        self.planted_sites = mask.iter().map(|word| word.count_ones() as usize).sum();
        self.block_styles = styles.map(Arc::from);
        // Keep shader coordinates near zero. Stable root IDs use the separate
        // integer lattice address, including when this local chart wraps.
        let origin = start
            .map(|k| (k.rem_euclid(1024) * i128::from(SIDE)) as f32 * prepared.config.spacing());
        self.pack = Some(grass::pack_at(
            prepared.config,
            origin,
            heights,
            mask,
            &prepared.templates,
        ));
        Ok(())
    }

    fn block(
        prepared: &Prepared,
        source: &Source,
        tiles: &BTreeMap<TileKey, Tile>,
        key: Key,
    ) -> Result<Block> {
        let mut block = Block {
            heights: [0.; SITES],
            mask: [0; SITES / 32],
            style: NEUTRAL_STYLE,
        };
        let first = key.map(|v| v * i128::from(SIDE));
        let middle = |i| coordinates((first[i] + i128::from(SIDE / 2)) * prepared.pitch);
        let (cx, x) = middle(0)?;
        let (cz, z) = middle(1)?;
        let point = Position::normalize(Coordinates {
            cell: [cx, 0, cz],
            offset: [x, 0., z],
        })
        .map_err(|error| invalid(error.to_string()))?;
        let (_, weights) = source.weights(point)?;
        if let Some(styles) = &prepared.styles {
            // Favor the prevailing habitat while blending across its edges.
            let contributions = weights.map(|weight| (weight * weight) as f32);
            let total = contributions.iter().sum::<f32>();
            block.style = std::array::from_fn(|axis| {
                styles
                    .iter()
                    .zip(contributions)
                    .map(|(style, weight)| style[axis] * weight)
                    .sum::<f32>()
                    / total
            });
        }
        let mut habitat = weights
            .iter()
            .zip(prepared.occupancy)
            .map(|(&w, v)| w as f32 * v)
            .sum::<f32>();
        if let Some(cover) = &source.ground_cover {
            habitat *= cover.grass_share(point, weights)?;
        }
        let water = source.water(weights);
        let axis = |root| -> Result<Vec<(i64, f32)>> {
            (0..SIDE)
                .map(|i| {
                    coordinates((root + i128::from(i)) * prepared.pitch + prepared.pitch / 2)
                        .map(|(cell, offset)| (cell, offset as f32))
                })
                .collect()
        };
        let columns = axis(first[0])?;
        let rows = axis(first[1])?;
        for (iz, &(cz, z)) in rows.iter().enumerate() {
            for (ix, &(cx, x)) in columns.iter().enumerate() {
                let i = iz * BLOCK + ix;
                let Some(tile) = tiles.get(&[cx, cz]) else {
                    continue;
                };
                let (y, normal) = surface_frame(&tile.ground.geometry, x, z);
                block.heights[i] = y;
                if habitat <= 0. || water.is_some_and(|level| level - y > 0.045) {
                    continue;
                }
                let root_x = (first[0] + ix as i128) as u32;
                let root_z = (first[1] + iz as i128) as u32;
                let seed = surface_field::hash(
                    root_x ^ root_z.wrapping_mul(0x9e3779b9) ^ prepared.config.seed,
                );
                let coverage = habitat * prepared.config.coverage(0., y, normal.y);
                if ((seed & 65535) as f32 / 65536.) < coverage {
                    block.mask[i / 32] |= 1 << (i % 32);
                }
            }
        }
        Ok(block)
    }

    pub fn frame(&self, prepared: &Prepared, center: TileKey) -> Option<grass::Frame> {
        let pack = self.pack.as_ref()?;
        let roots = self.start.map(|v| v * i128::from(SIDE));
        let offset: [f32; 2] = std::array::from_fn(|i| {
            let units = roots[i] * prepared.pitch - i128::from(center[i]) * CELL;
            (units as f64 / UNITS as f64 - f64::from(pack.origin[i])) as f32
        });
        Some(grass::Frame {
            water: None,
            snow: None,
            exclusion: None,
            contact: prepared.contact,
            config: prepared.config,
            pack: pack.clone(),
            planar_origin: Some(roots.map(|v| v as u32)),
            block_styles: self.block_styles.clone(),
            source_hash: prepared.templates.source_hash,
            transform: Mat4::from_translation(Vec3::new(offset[0], 0., offset[1])),
            radius: 0.,
            terrain_materials: 0,
            casts_shadows: prepared.casts_shadows,
            wind_response: prepared.wind_response,
        })
    }

    pub fn inspect(&self) -> serde_json::Value {
        let style = self.pack.as_ref().zip(self.block_styles.as_deref()).map(|(pack, styles)| {
            let row = pack.tiles[0] as usize;
            let [height, width, seedheads, _, r, g, b, _] = styles[styles.len() / 2 + row / 2];
            serde_json::json!({"height_scale": height, "width_scale": width, "seedhead_scale": seedheads, "tint": [r, g, b]})
        });
        serde_json::json!({"blocks": self.blocks.len(), "prepared_blocks": self.prepared_blocks,
            "planted_sites": self.planted_sites, "window_origin": self.start.map(|v| v.to_string()), "window_center_style": style})
    }
}
