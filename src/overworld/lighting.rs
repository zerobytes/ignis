//! Spatial light response. The shared light still owns time, weather and shadows.
use super::*;

#[derive(Clone, Copy, Debug, Deserialize, Serialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct BiomeLighting {
    /// Linear multipliers on the weather-resolved direct and diffuse lobes.
    pub direct_gain: f32,
    pub fill_gain: f32,
    pub direct_color: [f32; 3],
    pub fill_color: [f32; 3],
    /// Absolute local overrides. Missing channels inherit the current air.
    pub fog_color: Option<[f32; 3]>,
    pub fog_density: Option<f32>,
}

impl Default for BiomeLighting {
    fn default() -> Self {
        Self {
            direct_gain: 1.,
            fill_gain: 1.,
            direct_color: [1.; 3],
            fill_color: [1.; 3],
            fog_color: None,
            fog_density: None,
        }
    }
}

impl BiomeLighting {
    pub(super) fn validate(self) -> Result<()> {
        if ![self.direct_gain, self.fill_gain]
            .into_iter()
            .all(|v| (0. ..=4.).contains(&v))
            || !self
                .direct_color
                .into_iter()
                .chain(self.fill_color)
                .chain(self.fog_color.into_iter().flatten())
                .chain(self.fog_density)
                .all(|v| (0. ..=1.).contains(&v))
        {
            return Err(invalid(
                "Biome lighting requires gains 0..4, linear RGB and fog density per meter 0..1",
            ));
        }
        Ok(())
    }
}

type Layers = [[f32; 4]; 3];

impl Source {
    // Premultiply before blending so a gain of zero contributes no tint.
    // The two spare alpha channels encode independent air override coverage.
    fn lighting_at(&self, weights: [f32; MAX_BIOMES]) -> Layers {
        let mut out = [[0.; 4]; 3];
        for (biome, w) in self.config.biomes.iter().zip(weights) {
            let p = biome.lighting.unwrap_or_default();
            for (i, direct) in p.direct_color.into_iter().enumerate() {
                out[0][i] += w * p.direct_gain * direct;
                out[1][i] += w * p.fill_gain * p.fill_color[i];
                out[2][i] += w * p.fog_color.unwrap_or_default()[i];
            }
            if p.fog_color.is_some() {
                out[0][3] += w;
            }
            if let Some(density) = p.fog_density {
                out[1][3] += w;
                out[2][3] += w * density;
            }
        }
        out
    }

    pub(super) fn inspect_light(&self, weights: [f64; MAX_BIOMES]) -> serde_json::Value {
        let [direct, fill, fog] = self.lighting_at(weights.map(|v| v as f32));
        serde_json::json!({"direct_multiplier":&direct[..3],"fill_multiplier":&fill[..3],
            "fog_color_contribution":&fog[..3],"fog_color_weight":direct[3],
            "fog_density_contribution":fog[3],"fog_density_weight":fill[3]})
    }
}

#[derive(Debug)]
pub(crate) struct LightField {
    pub side: u32,
    pub pixels: Vec<[u16; 4]>,
    pub step_m: f32,
    pub min_m: f32,
}

impl World {
    pub(crate) fn set_lighting(&mut self, id: &str, lighting: Option<BiomeLighting>) -> Result<()> {
        if let Some(p) = lighting {
            p.validate()?;
        }
        let index = self
            .config
            .biomes
            .iter()
            .position(|b| b.id == id)
            .ok_or_else(|| invalid("Unknown overworld biome"))?;
        let config = Arc::make_mut(&mut self.config);
        config.biomes[index].lighting = lighting;
        self.source.config = self.config.clone();
        self.refresh_lighting();
        Ok(())
    }

    pub(super) fn refresh_lighting(&mut self) {
        if !self.config.biomes.iter().any(|b| b.lighting.is_some()) {
            self.lighting = None;
            return;
        }
        let r = i64::from(self.config.tile_radius);
        let n = CELLS as usize;
        let side = (2 * r + 1) as usize * n + 1;
        let mut pixels = vec![[0; 4]; 3 * side * side];
        for (&[x, z], tile) in &self.tiles {
            let left = (x - self.center[0] + r) as usize * n;
            let top = (z - self.center[1] + r) as usize * n;
            for (i, &weights) in tile.light_weights.iter().enumerate() {
                let offset = (top + i / (n + 1)) * side + left + i % (n + 1);
                for (layer, value) in self.source.lighting_at(weights).into_iter().enumerate() {
                    pixels[layer * side * side + offset] =
                        value.map(|v| half::f16::from_f32(v).to_bits());
                }
            }
        }
        self.lighting = Some(Arc::new(LightField {
            side: side as u32,
            pixels,
            step_m: (CELL_METERS / f64::from(CELLS)) as f32,
            min_m: -(r as f32) * CELL_METERS as f32,
        }));
    }
}
