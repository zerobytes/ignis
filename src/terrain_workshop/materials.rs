//! Geographic splat weights and PBR sample baking, using the existing material format.
use super::*;
use crate::materials::recipe::{Fixed, Procedural, Recipe as SurfaceRecipe, Sample};
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Window {
    pub minimum: f64,
    pub maximum: f64,
    pub feather: f64,
}
impl Window {
    fn valid(&self) -> bool {
        [self.minimum, self.maximum, self.feather]
            .iter()
            .all(|v| v.is_finite())
            && self.minimum <= self.maximum
            && self.feather >= 0.
    }
    fn weight(&self, x: f64) -> f64 {
        if self.feather == 0. {
            return if x >= self.minimum && x <= self.maximum {
                1.
            } else {
                0.
            };
        }
        let smooth = |v: f64| {
            let v = v.clamp(0., 1.);
            v * v * (3. - 2. * v)
        };
        smooth((x - self.minimum + self.feather) / self.feather)
            * smooth((self.maximum + self.feather - x) / self.feather)
    }
}
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Climate {
    pub seed: u64,
    pub sea_level_meters: f64,
    pub sea_temperature_celsius: f64,
    pub cooling_celsius_per_km: f64,
    pub humidity: f64,
    pub humidity_variation: f64,
    pub climate_period_meters: f64,
}
impl Climate {
    pub(crate) fn validate(&self) -> Result<()> {
        if !self.sea_level_meters.is_finite()
            || self.sea_level_meters.abs() > 1e6
            || !self.sea_temperature_celsius.is_finite()
            || !self.cooling_celsius_per_km.is_finite()
            || [self.humidity, self.humidity_variation]
                .iter()
                .any(|v| !v.is_finite() || !(0. ..=1.).contains(v))
            || !self.climate_period_meters.is_finite()
            || !(1. ..=1e9).contains(&self.climate_period_meters)
        {
            return Err(invalid(
                "Invalid climate altitude/temperature/humidity/period settings",
            ));
        }
        Ok(())
    }
}
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Layer {
    pub name: String,
    pub strength: f64,
    pub altitude: Window,
    pub slope_degrees: Window,
    pub moisture: Window,
    pub temperature_celsius: Window,
    pub material: SurfaceRecipe,
}
fn layers<'de, D: serde::Deserializer<'de>>(d: D) -> std::result::Result<Vec<Layer>, D::Error> {
    crate::terrain::limited::<D, Layer, 8>(d)
}
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    #[default]
    Baked,
    LayerGroups,
}
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MaterialSet {
    #[serde(default)]
    pub mode: Mode,
    pub resolution: u16,
    pub fallback: SurfaceRecipe,
    #[serde(deserialize_with = "layers")]
    pub layers: Vec<Layer>,
}
impl MaterialSet {
    pub(super) fn validate(&self) -> Result<()> {
        if !matches!(self.resolution, 16 | 32 | 64 | 128 | 256 | 512 | 1024)
            || self.layers.len() > 8
        {
            return Err(invalid(
                "Geographic material requires resolution16..1024 power-of-two and at most8 layers",
            ));
        }
        Procedural::runtime(self.fallback.clone()).validate()?;
        for l in &self.layers {
            if l.name.is_empty()
                || l.name.len() > 64
                || !l.strength.is_finite()
                || !(0. ..=1.).contains(&l.strength)
                || ![
                    &l.altitude,
                    &l.slope_degrees,
                    &l.moisture,
                    &l.temperature_celsius,
                ]
                .iter()
                .all(|w| w.valid())
            {
                return Err(invalid(
                    "Invalid geographic layer name, strength or feathered window",
                ));
            }
            Procedural::runtime(l.material.clone()).validate()?;
        }
        Ok(())
    }
}
fn sample_material(r: &SurfaceRecipe, p: DVec3, n: DVec3) -> Sample {
    // True world-space triplanar evaluation before baking, independent of cliff UV stretch.
    let weights = n.abs().powf(4.);
    let weights = weights / weights.element_sum().max(1e-12);
    // Reduce periodic phase in f64 before entering the material's f32 sampler.
    // Otherwise distant global coordinates erase metre/submetre texture detail.
    let uv = |a: f64, b: f64| {
        [
            (a / f64::from(r.tile_size[0])).rem_euclid(1.) as f32,
            (b / f64::from(r.tile_size[1])).rem_euclid(1.) as f32,
        ]
    };
    let xy = r.evaluate(uv(p.x, p.y), 0.);
    let xz = r.evaluate(uv(p.x, p.z), 0.);
    let yz = r.evaluate(uv(p.y, p.z), 0.);
    blend3(
        xy,
        xz,
        yz,
        [weights.z as f32, weights.y as f32, weights.x as f32],
    )
}
fn blend3(a: Sample, b: Sample, c: Sample, w: [f32; 3]) -> Sample {
    let w = w.map(|v| f64::from(v.max(0.)));
    let sum = w.iter().sum::<f64>().max(1e-20);
    let f = |a: [f32; 4], b: [f32; 4], c: [f32; 4]| {
        std::array::from_fn(|i| {
            ((f64::from(a[i]) * w[0] + f64::from(b[i]) * w[1] + f64::from(c[i]) * w[2]) / sum)
                as f32
        })
    };
    let mut color = f(a.color_roughness, b.color_roughness, c.color_roughness);
    for value in &mut color[..3] {
        *value = value.clamp(0., 2.);
    }
    color[3] = color[3].clamp(0.2, 1.);
    let response = f(a.response, b.response, c.response).map(|v| v.clamp(0., 1.));
    let mut emission = f(a.emission, b.emission, c.emission);
    for value in &mut emission[..3] {
        *value = value.clamp(0., 64.);
    }
    emission[3] = emission[3].clamp(0., 1.);
    Sample {
        color_roughness: color,
        response,
        emission,
    }
}

impl Climate {
    /// Regional estimate from routed catchment and depression storage potential.
    pub(crate) fn conditions(
        &self,
        global: DVec3,
        altitude: f64,
        area: f64,
        water: f64,
        spacing: f64,
    ) -> (f64, f64) {
        let variation = noise(global / self.climate_period_meters, self.seed)
            * self.humidity_variation;
        let wetness = (self.humidity
            + variation
            + 0.12 * (area / (spacing * spacing)).ln_1p()
            + water.min(1.) * 0.3)
            .clamp(0., 1.);
        let temperature = self.sea_temperature_celsius
            - (altitude - self.sea_level_meters) * self.cooling_celsius_per_km / 1000.;
        (wetness, temperature)
    }
}

pub(super) fn attributes(
    p: DVec3,
    n: DVec3,
    g: &Raster,
    r: &Recipe,
    origin: DVec3,
) -> (f64, f64, f64, [f64; 8]) {
    let global = p + origin;
    let area = g.scalar(p.x, p.z, &g.drain.area);
    let water = (g.scalar(p.x, p.z, &g.drain.filled) - g.sample(p.x, p.z).0).max(0.);
    let (wetness, temperature) = r.climate.conditions(global, p.y, area, water, g.patch.spacing_meters);
    let slope = n.y.clamp(-1., 1.).acos().to_degrees();
    let mut weights = [0.; 8];
    for (i, l) in r.materials.layers.iter().enumerate() {
        weights[i] = l.strength
            * l.altitude.weight(p.y)
            * l.slope_degrees.weight(slope)
            * l.moisture.weight(wetness)
            * l.temperature_celsius.weight(temperature);
    }
    (wetness, temperature, slope, weights)
}
fn evaluate(p: DVec3, n: DVec3, g: &Raster, r: &Recipe, origin: DVec3) -> Sample {
    let (_, _, _, weights) = attributes(p, n, g, r, origin);
    let sum = weights.iter().sum::<f64>();
    let global = p + origin;
    let mut result = sample_material(&r.materials.fallback, global, n);
    let mut total = (1. - sum).max(0.);
    // Normalize overlapping biome masks instead of order-dependent overwrite.
    for (l, weight) in r.materials.layers.iter().zip(weights) {
        if weight > 0. {
            let value = sample_material(&l.material, global, n);
            let next = total + weight;
            result = if total == 0. {
                value
            } else {
                result.mix(value, (weight / next) as f32)
            };
            total = next;
        }
    }
    result
}
pub(crate) fn material(mut samples: Vec<Sample>, resolution: u16) -> Result<crate::materials::Material> {
    let mut n = usize::from(resolution);
    let mut start = 0;
    while n > 1 {
        let half = n / 2;
        for y in 0..half {
            for x in 0..half {
                let i = start + 2 * y * n + 2 * x;
                samples.push(
                    samples[i]
                        .mix(samples[i + 1], 0.5)
                        .mix(samples[i + n].mix(samples[i + n + 1], 0.5), 0.5),
                );
            }
        }
        start += n * n;
        n = half;
    }
    let recipe = SurfaceRecipe {
        plane: crate::materials::Plane::Xy,
        tile_size: [1.; 2],
        height_m: 0.,
        ..Default::default()
    };
    let procedural = Procedural {
        version: crate::materials::recipe::VERSION,
        recipe,
        fixed: Some(Fixed {
            resolution,
            samples: Arc::new(samples),
        }),
    };
    procedural.validate()?;
    Ok(crate::materials::Material {
        procedural: Some(Arc::new(procedural)),
        ..Default::default()
    })
}
pub(super) fn heightfield(
    mut geometry: crate::meshes::Geometry,
    g: &Raster,
    r: &Recipe,
) -> Result<(crate::meshes::Geometry, crate::materials::Material)> {
    let origin = relative(r.patch.origin, r.source.datum)?;
    let size = r.materials.resolution;
    let n = usize::from(size);
    let extent = g.extent();
    let mut samples = Vec::with_capacity(crate::materials::recipe::sample_count(size));
    for z in 0..n {
        for x in 0..n {
            let px = ((x as f64 - 1.) / (n - 3) as f64 * extent[0]).clamp(0., extent[0]);
            let pz = ((z as f64 - 1.) / (n - 3) as f64 * extent[1]).clamp(0., extent[1]);
            let (h, d) = g.sample(px, pz);
            let normal = DVec3::new(-d[0], 1., -d[1]).normalize();
            samples.push(evaluate(DVec3::new(px, h, pz), normal, g, r, origin));
        }
    }
    // Padded geographic UV map retains the original shared geometry/smooth normals.
    geometry.material_coordinates = Some(
        geometry
            .positions
            .iter()
            .map(|p| {
                [
                    ((f64::from(p[0]) / extent[0]) * (n - 3) as f64 + 1.5) as f32 / n as f32,
                    ((f64::from(p[2]) / extent[1]) * (n - 3) as f64 + 1.5) as f32 / n as f32,
                    0.,
                ]
            })
            .collect(),
    );
    Ok((geometry, material(samples, size)?))
}
pub(super) fn triangles(
    geometry: crate::meshes::Geometry,
    g: &Raster,
    r: &Recipe,
) -> Result<(crate::meshes::Geometry, crate::materials::Material)> {
    let origin = relative(r.patch.origin, r.source.datum)?;
    let side = (geometry.triangles.len() as f64).sqrt().ceil() as usize;
    let n = (side * 4).next_power_of_two().max(16);
    if n > usize::from(r.materials.resolution) {
        return Err(invalid(
            "Fracture material atlas exceeds requested resolution; increase materials.resolution, reduce tile_cells or use a coarser volume interval",
        ));
    }
    let first = geometry
        .triangles
        .first()
        .ok_or_else(|| invalid("Cannot bake an empty fracture mesh"))?;
    let p = (*first).map(|i| DVec3::from_array(geometry.positions[i as usize].map(f64::from)));
    let normal = (p[1] - p[0]).cross(p[2] - p[0]).normalize();
    let backdrop = evaluate((p[0] + p[1] + p[2]) / 3., normal, g, r, origin);
    let mut samples = vec![backdrop; n * n];
    let mut positions = Vec::with_capacity(geometry.triangles.len() * 3);
    let mut triangles = Vec::with_capacity(geometry.triangles.len());
    let mut uv = Vec::with_capacity(geometry.triangles.len() * 3);
    let slots = n / 4;
    for (id, t) in geometry.triangles.iter().enumerate() {
        let p = t.map(|i| DVec3::from_array(geometry.positions[i as usize].map(f64::from)));
        let normal = (p[1] - p[0]).cross(p[2] - p[0]).normalize();
        let colors = p.map(|p| evaluate(p, normal, g, r, origin));
        let x = id % slots * 4;
        let y = id / slots * 4;
        for dz in 0..4 {
            for dx in 0..4 {
                // One dilated texel around the two-texel triangle interior.
                let mut a = (dx as f32 - 1.).clamp(0., 1.);
                let mut b = (dz as f32 - 1.).clamp(0., 1.);
                if a + b > 1. {
                    let total = a + b;
                    a /= total;
                    b /= total;
                }
                samples[(y + dz) * n + x + dx] =
                    blend3(colors[0], colors[1], colors[2], [1. - a - b, a, b]);
            }
        }
        let i = positions.len() as u32;
        triangles.push([i, i + 1, i + 2]);
        positions.extend(p.map(|p| p.to_array().map(|v| v as f32)));
        uv.extend(
            [
                [x as f32 + 1.5, y as f32 + 1.5, 0.],
                [x as f32 + 2.5, y as f32 + 1.5, 0.],
                [x as f32 + 1.5, y as f32 + 2.5, 0.],
            ]
            .map(|v| [v[0] / n as f32, v[1] / n as f32, 0.]),
        );
    }
    Ok((
        crate::meshes::Geometry {
            positions,
            triangles,
            material_edge: None, material_coordinates: Some(uv),
        },
        material(samples, n as u16)?,
    ))
}

/// Explicit opt-in: choose the dominant geographic layer per face and retain its
/// procedural shader, instead of duplicating a padded atlas tile for every face.
/// Geometry is unchanged; transitions are discrete rather than baked blends.
pub(super) fn layer_groups(
    geometry: crate::meshes::Geometry,
    g: &Raster,
    r: &Recipe,
) -> Result<Vec<(crate::meshes::Geometry, crate::materials::Material)>> {
    let origin = relative(r.patch.origin, r.source.datum)?;
    let mut buckets = vec![vec![]; (r.materials.layers.len() + 1) * 3];
    for triangle in &geometry.triangles {
        let p = triangle.map(|i| DVec3::from_array(geometry.positions[i as usize].map(f64::from)));
        let normal = (p[1] - p[0]).cross(p[2] - p[0]).normalize();
        let (_, _, _, weights) = attributes((p[0] + p[1] + p[2]) / 3., normal, g, r, origin);
        let mut layer = r.materials.layers.len();
        let mut best = (1. - weights.iter().sum::<f64>()).max(0.);
        for (i, &w) in weights.iter().enumerate().take(r.materials.layers.len()) {
            if w > best {
                best = w;
                layer = i;
            }
        }
        let abs = normal.abs();
        let axis = if abs.x >= abs.y && abs.x >= abs.z {
            0
        } else if abs.y >= abs.z {
            1
        } else {
            2
        };
        buckets[layer * 3 + axis].push(*triangle);
    }
    let mut output = vec![];
    for (key, triangles) in buckets.into_iter().enumerate() {
        if triangles.is_empty() {
            continue;
        }
        let mut map = std::collections::HashMap::new();
        let mut positions = vec![];
        let mut faces = vec![];
        for triangle in triangles {
            faces.push(triangle.map(|old| {
                *map.entry(old).or_insert_with(|| {
                    let new = positions.len() as u32;
                    positions.push(geometry.positions[old as usize]);
                    new
                })
            }));
        }
        let layer = key / 3;
        let mut recipe = if layer < r.materials.layers.len() {
            r.materials.layers[layer].material.clone()
        } else {
            r.materials.fallback.clone()
        };
        recipe.plane = match key % 3 {
            0 => crate::materials::Plane::Yz,
            1 => crate::materials::Plane::Xz,
            _ => crate::materials::Plane::Xy,
        };
        let procedural = Procedural::runtime(recipe);
        procedural.validate()?;
        output.push((
            crate::meshes::Geometry {
                positions,
                triangles: faces,
                material_edge: None, material_coordinates: None,
            },
            crate::materials::Material {
                procedural: Some(Arc::new(procedural)),
                ..Default::default()
            },
        ));
    }
    Ok(output)
}
