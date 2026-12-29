//! A shared, tiled surface for areas of the terrain atlas selected by climate.
use super::{CELL_METERS, MAX_BIOMES, TEXTURE, datum};
use crate::materials::{
    raster,
    recipe::{PlanarOverlay, Sample},
    stochastic,
};
use crate::model::{Result, invalid};
use crate::terrain::{
    NoiseKind,
    surface::{Compiled, Domain, Draft, Node},
};
use crate::world_space::Position;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, path::PathBuf, sync::Arc};

#[derive(Debug, Clone, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Settings {
    pub diffuse: String,
    pub arm: String,
    pub displacement: String,
    pub width_meters: u16,
    pub relief_meters: f32,
    pub patch_meters: u32,
    pub biomes: BTreeMap<String, f32>,
    #[serde(default = "default_minimum_cover")]
    pub minimum_cover: f32,
    #[serde(default)]
    pub grass_suppression: f32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub anti_tiling: Option<stochastic::Settings>,
}

fn default_minimum_cover() -> f32 {
    0.24
}

#[derive(Clone)]
pub(crate) struct Prepared {
    pub layers: Vec<Layer>,
}

#[derive(Clone)]
pub(crate) struct Layer {
    pub material: Arc<PlanarOverlay>,
    occupancy: [f32; MAX_BIOMES],
    patch: Compiled,
    minimum_cover: f32,
    grass_suppression: f32,
}

impl Prepared {
    pub fn load(
        world: &super::Config,
        resolve: impl Fn(&str) -> Result<PathBuf>,
    ) -> Result<Option<Self>> {
        let Some(appearance) = &world.appearance else {
            return Ok(None);
        };
        let settings = appearance.ground_cover.iter().chain(&appearance.ground_cover_layers);
        if settings.clone().count() > 2 {
            return Err(invalid("Overworld supports at most two ground cover layers"));
        }
        let layers = settings
            .map(|settings| Layer::load(settings, world, &resolve))
            .collect::<Result<Vec<_>>>()?;
        for (index, layer) in layers.iter().enumerate() {
            if layers[..index].iter().any(|previous| {
                previous.occupancy.iter().zip(layer.occupancy)
                    .any(|(&a, b)| a > 0. && b > 0.)
            }) {
                return Err(invalid("Ground cover layers must target distinct biomes"));
            }
        }
        Ok((!layers.is_empty()).then_some(Self { layers }))
    }

    pub fn grass_share(&self, point: Position, weights: [f64; MAX_BIOMES]) -> Result<f32> {
        let mut share = 1.;
        for layer in &self.layers {
            if layer.grass_suppression > 0. {
                share -= layer.grass_suppression * layer.mask(point, weights, 0.)?;
            }
        }
        Ok(share.clamp(0., 1.))
    }

}

impl Layer {
    fn load(
        settings: &Settings,
        world: &super::Config,
        resolve: impl Fn(&str) -> Result<PathBuf>,
    ) -> Result<Self> {
        if !settings.width_meters.is_power_of_two()
            || settings.width_meters > 32
            || !(0. ..=0.05).contains(&settings.relief_meters)
            || !(16..=1024).contains(&settings.patch_meters)
            || !settings.patch_meters.is_power_of_two()
            || !(0. ..=1.).contains(&settings.minimum_cover)
            || !(0. ..=1.).contains(&settings.grass_suppression)
            || settings.biomes.is_empty()
        {
            return Err(invalid(
                "Invalid overworld ground cover scale, biome mask or grass suppression",
            ));
        }
        if let Some(anti_tiling) = &settings.anti_tiling {
            anti_tiling.validate()?;
        }
        let mut occupancy = [0.; MAX_BIOMES];
        for (name, &strength) in &settings.biomes {
            let index = world
                .biomes
                .iter()
                .position(|biome| &biome.id == name)
                .filter(|&index| index < MAX_BIOMES)
                .ok_or_else(|| invalid(format!("Unknown ground cover biome {name}")))?;
            if !(0. ..=1.).contains(&strength) {
                return Err(invalid("Ground cover strength must lie within 0..1"));
            }
            occupancy[index] = strength;
        }
        let patch = Draft {
            nodes: vec![Node::Noise {
                seed: world.seed as u32 ^ 0x3a5e_d217,
                period_meters: settings.patch_meters,
                octaves: 3,
                persistence: 0.47,
                amplitude_meters: 0.5,
                style: NoiseKind::Smooth,
            }],
            output: 0,
        }
        .prepare()?
        .compile(Domain::Plane {
            datum: datum([0; 2])?,
        })?;

        let mut side = 0;
        let (color, c) = raster::decode(&resolve(&settings.diffuse)?, &mut side, true)?;
        if side > 1024 {
            return Err(invalid("Ground cover supports PNGs up to 1024 px"));
        }
        let (arm, a) = raster::decode(&resolve(&settings.arm)?, &mut side, true)?;
        let (height, h) = raster::decode(&resolve(&settings.displacement)?, &mut side, false)?;
        let linear: [f32; 256] = std::array::from_fn(|i| {
            let value = i as f32 / 255.;
            if value <= 0.04045 {
                value / 12.92
            } else {
                ((value + 0.055) / 1.055).powf(2.4)
            }
        });
        let samples = color
            .chunks_exact(c)
            .zip(arm.chunks_exact(a))
            .zip(height.chunks_exact(h))
            .map(|((rgb, arm), height)| Sample {
                color_roughness: [
                    linear[rgb[0] as usize],
                    linear[rgb[1] as usize],
                    linear[rgb[2] as usize],
                    (f32::from(arm[1]) / 255.).clamp(0.2, 1.),
                ],
                response: [
                    0.,
                    f32::from(height[0]) / 255.,
                    1.,
                    f32::from(arm[0]) / 255.,
                ],
                ..Default::default()
            })
            .collect();
        let mut program = crate::terrain_workshop::atlas_material(samples, side as u16)?
            .procedural
            .ok_or_else(|| invalid("Missing compiled ground cover pixels"))?;
        if let Some(anti_tiling) = &settings.anti_tiling {
            Arc::make_mut(&mut program).recipe.anti_tiling = Some(anti_tiling.clone());
        }
        Ok(Self {
            material: Arc::new(PlanarOverlay {
                program,
                coordinates: [
                    CELL_METERS as f32 / f32::from(settings.width_meters),
                    0.,
                    settings.relief_meters,
                    1.5 / f32::from(TEXTURE),
                ],
            }),
            patch,
            minimum_cover: settings.minimum_cover,
            occupancy,
            grass_suppression: settings.grass_suppression,
        })
    }

    pub fn mask(&self, point: Position, weights: [f64; MAX_BIOMES], slope: f32) -> Result<f32> {
        let squared = weights.map(|weight| weight * weight);
        let share = squared
            .iter()
            .zip(self.occupancy)
            .map(|(weight, cover)| weight * f64::from(cover))
            .sum::<f64>()
            / squared.iter().sum::<f64>();
        if share == 0. {
            return Ok(0.);
        }
        let roll = (self.patch.sample(point)? + 0.5) as f32;
        let smooth = |t: f32| {
            let t = t.clamp(0., 1.);
            t * t * (3. - 2. * t)
        };
        Ok(share as f32
            * (self.minimum_cover + (1. - self.minimum_cover) * smooth((roll - 0.22) / 0.47))
            * (1. - smooth((slope - 18.) / 26.)))
    }
}
