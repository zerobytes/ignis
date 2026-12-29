//! Independent source-owned coating. Bark geometry/material remain the substrate.
use super::*;
use crate::materials::{
    Material, library,
    recipe::{Mapping, Procedural, Recipe as MaterialRecipe},
};
use serde_json::Value;
use std::sync::{Mutex, OnceLock};
pub const SCENE_VERSION: u32 = 131;
pub const RELIEF_SCENE_VERSION: u32 = 136;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct Relief {
    pub scale_m: f64,
    /// Fraction of the maximum thickness occupied by the variable cushions.
    pub strength: f64,
    /// Maximum edge length on the coating substrate, independent of the bark mesh.
    pub mesh_edge_m: f64,
    pub size_variation: f64,
    pub height_variation: f64,
    pub fullness: f64,
}
impl Default for Relief {
    fn default() -> Self {
        Self {
            scale_m: 0.15,
            strength: 0.8,
            mesh_edge_m: 0.075,
            size_variation: 0.35,
            height_variation: 0.25,
            fullness: 1.1,
        }
    }
}
impl Relief {
    fn validate(&self) -> Result<()> {
        if !self.scale_m.is_finite()
            || !(0.005..=10000.).contains(&self.scale_m)
            || !self.strength.is_finite()
            || !(0. ..=1.).contains(&self.strength)
            || [self.size_variation, self.height_variation]
                .iter()
                .any(|v| !v.is_finite() || !(0. ..=0.8).contains(v))
            || !self.fullness.is_finite()
            || !(0.25..=3.).contains(&self.fullness)
            || !self.mesh_edge_m.is_finite()
            || !(0.001..=10000.).contains(&self.mesh_edge_m)
        {
            return Err(invalid(
                "Moss relief requires scale0.005..10000m, strength0..1, variations0..0.8, fullness0.25..3 and mesh edge0.001..10000m",
            ));
        }
        Ok(())
    }
    fn random(cell: [i64; 3], seed: u32, channel: u64) -> f64 {
        let mut h = (cell[0] as u64).wrapping_mul(0x9e3779b97f4a7c15)
            ^ (cell[1] as u64).wrapping_mul(0xbf58476d1ce4e5b9)
            ^ (cell[2] as u64).wrapping_mul(0x94d049bb133111eb)
            ^ u64::from(seed)
            ^ channel.wrapping_mul(0xd6e8feb86659fd93);
        h = (h ^ (h >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
        h = (h ^ (h >> 27)).wrapping_mul(0x94d049bb133111eb);
        ((h ^ (h >> 31)) >> 11) as f64 / (1u64 << 53) as f64
    }
    fn noise(p: DVec3, seed: u32, channel: u64) -> f64 {
        let floor = p.floor();
        let local = p - floor;
        let f = local * local * (DVec3::splat(3.) - local * 2.);
        let cell = floor.as_i64vec3().to_array();
        let mut v = 0.;
        for z in 0..=1 {
            for y in 0..=1 {
                for x in 0..=1 {
                    let w = if x == 0 { 1. - f.x } else { f.x }
                        * if y == 0 { 1. - f.y } else { f.y }
                        * if z == 0 { 1. - f.z } else { f.z };
                    v += w * Self::random([cell[0] + x, cell[1] + y, cell[2] + z], seed, channel);
                }
            }
        }
        v
    }
    pub(super) fn sample(&self, p: DVec3, seed: u32) -> f64 {
        let mut q = p / self.scale_m;
        let low = q * 0.31;
        q += (DVec3::new(
            Self::noise(low, seed, 41),
            Self::noise(low, seed, 43),
            Self::noise(low, seed, 47),
        ) - DVec3::splat(0.5))
            * 0.6;
        let cell = q.floor().as_i64vec3().to_array();
        let mut density = 0.;
        // Jittered centres and independent sizes/heights replace periodic rows.
        // A smooth power union of overlapping Gaussian cushions keeps one layer.
        for z in -1..=1 {
            for y in -1..=1 {
                for x in -1..=1 {
                    let c = [cell[0] + x, cell[1] + y, cell[2] + z];
                    let centre = DVec3::new(c[0] as f64, c[1] as f64, c[2] as f64)
                        + DVec3::splat(0.05)
                        + DVec3::new(
                            Self::random(c, seed, 1),
                            Self::random(c, seed, 2),
                            Self::random(c, seed, 3),
                        ) * 0.9;
                    let delta = q - centre;
                    let distance2 = delta.length_squared();
                    // Compact support makes entering/leaving neighbour cells exactly smooth.
                    if distance2 >= 1. {
                        continue;
                    }
                    let edge = ((distance2.sqrt() - 0.8) / 0.2).clamp(0., 1.);
                    let window = 1. - edge * edge * (3. - 2. * edge);
                    let radius = 0.5
                        * self.fullness
                        * (1. + self.size_variation * (2. * Self::random(c, seed, 5) - 1.));
                    let amplitude = 1. - self.height_variation * Self::random(c, seed, 7);
                    let axes = DVec3::new(
                        0.85 + 0.3 * Self::random(c, seed, 11),
                        0.85 + 0.3 * Self::random(c, seed, 13),
                        0.85 + 0.3 * Self::random(c, seed, 17),
                    );
                    let d = (q - centre) / axes;
                    let mound = amplitude
                        * window
                        * (-std::f64::consts::LN_2 * d.length_squared() / (radius * radius)).exp();
                    density += mound.powi(8);
                }
            }
        }
        let cushion = density.powf(0.125).min(1.);
        1. - self.strength + self.strength * cushion
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct Layer {
    pub coverage: f64,
    pub seed: u32,
    pub patch_size_m: f64,
    pub fragmentation: f64,
    pub thickness_m: f64,
    pub edge_width_m: f64,
    #[serde(default)]
    pub edge_darkening: f64,
    pub textured: bool,
    pub resolution: u16,
    pub material: MaterialRecipe,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub relief: Option<Relief>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub habitat: Option<super::moss_habitat::Habitat>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub world: Option<super::moss_world::World>,
}
impl Default for Layer {
    fn default() -> Self {
        let mut material = library::Preset::Moss.recipe();
        material.mapping = Mapping::Triplanar;
        Self {
            coverage: 0.4,
            seed: 38491,
            patch_size_m: 0.8,
            fragmentation: 0.8,
            thickness_m: 0.0075,
            edge_width_m: 0.025,
            edge_darkening: 0.4,
            textured: true,
            resolution: 1024,
            material,
            relief: None,
            habitat: None,
            world: None,
        }
    }
}
type CachedTextures = Mutex<Vec<(String, Arc<Procedural>)>>;
static CACHE: OnceLock<CachedTextures> = OnceLock::new();

/// The coating follows the same plant frame as its supporting wood.
pub(crate) fn inherit_support(coating: &mut Material, wood: &Material) {
    coating.plant_wind = wood.plant_wind;
    coating.plant_contact = wood.plant_contact;
    coating.foliage_shade = wood.foliage_shade;
}

impl Layer {
    pub fn validate(&self) -> Result<()> {
        if let Some(world)=&self.world {world.validate()?;}
        if let Some(habitat) = &self.habitat { habitat.validate()?; }
        if let Some(relief) = &self.relief {
            relief.validate()?;
        }
        if !self.edge_darkening.is_finite()
            || !(0. ..=1.).contains(&self.edge_darkening)
            || !self.coverage.is_finite()
            || !(0. ..=1.).contains(&self.coverage)
            || !self.fragmentation.is_finite()
            || !(0. ..=1.).contains(&self.fragmentation)
            || !self.patch_size_m.is_finite()
            || !(0.01..=10000.).contains(&self.patch_size_m)
            || !self.edge_width_m.is_finite()
            || !(0.001..=10000.).contains(&self.edge_width_m)
            || !self.thickness_m.is_finite()
            || !(0.005..=10000.).contains(&self.thickness_m)
            || !matches!(self.resolution, 16 | 32 | 64 | 128 | 256 | 512 | 1024)
            || self.material.anatomy.is_some()
            || self.material.mapping != Mapping::Triplanar
        {
            return Err(invalid(
                "Independent moss requires coverage/fragmentation0..1, positive finite scales, thickness0.005..10000m and a triplanar material",
            ));
        }
        Procedural::runtime(self.material.clone()).validate()
    }
    pub fn geometry_eq(a: Option<&Self>, b: Option<&Self>) -> bool {
        match (a, b) {
            (None, None) => true,
            (Some(a), Some(b)) => {
                a.habitat == b.habitat
                    && a.relief == b.relief
                    && a.coverage == b.coverage
                    && a.seed == b.seed
                    && a.patch_size_m == b.patch_size_m
                    && a.fragmentation == b.fragmentation
                    && a.thickness_m == b.thickness_m
                    && a.edge_width_m == b.edge_width_m
                    && (a.edge_darkening > 0.) == (b.edge_darkening > 0.)
            }
            _ => false,
        }
    }
    pub fn material(&self) -> Result<Material> {
        if self.coverage == 0. {
            return Ok(Material {
                surface: Some(crate::materials::Surface {
                    mode: crate::materials::BlendMode::Mask,
                    opacity: 0.,
                    ..Default::default()
                }),
                ..Default::default()
            });
        }
        if !self.textured {
            let mut r = MaterialRecipe::default();
            r.base.color_roughness = [0.45, 0.45, 0.45, 0.95];
            return Ok(Material {
                procedural: Some(Arc::new(Procedural::runtime(r))),
                ..Default::default()
            });
        }
        let mut material = self.material.clone();
        material.edge_darkening = self.edge_darkening as f32;
        let key = serde_json::to_string(&(&material, self.resolution))
            .map_err(|e| invalid(e.to_string()))?;
        if let Some((_, p)) = CACHE
            .get_or_init(|| Mutex::new(vec![]))
            .lock()
            .map_err(|_| invalid("Moss texture cache unavailable"))?
            .iter()
            .find(|(k, _)| k == &key)
        {
            return Ok(Material {
                procedural: Some(p.clone()),
                ..Default::default()
            });
        }
        let p = Arc::new(Procedural::runtime(material).bake(self.resolution)?);
        let mut cache = CACHE
            .get()
            .unwrap()
            .lock()
            .map_err(|_| invalid("Moss texture cache unavailable"))?;
        if cache.len() >= 4 {
            cache.remove(0);
        }
        cache.push((key, p.clone()));
        Ok(Material {
            procedural: Some(p),
            ..Default::default()
        })
    }
    pub fn noise(&self) -> crate::materials::moss::Moss {
        crate::materials::moss::Moss {
            seed: self.seed,
            patch_size_m: self.patch_size_m as f32,
            fragmentation: self.fragmentation as f32,
            ..Default::default()
        }
    }
}

pub fn inspect(recipe: &Recipe, document: &meshes::Document) -> Result<Value> {
    let Some(settings) = &recipe.settings.moss_layer else {
        return Ok(serde_json::json!({"settings":null,"world_changed":false}));
    };
    let wood = &document.asset(&recipe.parts()[0])?.geometry;
    let coat = document.asset(&format!("{}_moss_layer", recipe.prefix))?;
    let g = &coat.geometry;
    let domain_scale=settings.world.as_ref().and_then(|w|w.prepared.iter().find(|p|p.coating==coat.id))
        .map_or(1.,|p|p.placement.scale);
    let unscaled=g.material_coordinates.as_ref().filter(|_|domain_scale!=1.)
        .map(|rest|rest.iter().map(|p|p.map(|v|v/domain_scale)).collect::<Vec<_>>());
    let support=unscaled.as_ref().or(g.material_coordinates.as_ref());
    fn area(p: &[[f32; 3]], tri: &[[u32; 3]]) -> f64 {
        tri.iter()
            .map(|t| {
                let [a, b, c] = t.map(|i| DVec3::from_array(p[i as usize].map(f64::from)));
                (b - a).cross(c - a).length() * 0.5
            })
            .sum()
    }
    let total = area(&wood.positions, &wood.triangles);
    let covered = if settings.coverage == 0. {
        0.
    } else {
        area(
            support.unwrap_or(&g.positions),
            &g.triangles,
        )
    };
    let max_height = support.map_or(0., |rest| {
        rest.iter()
            .zip(&g.positions)
            .map(|(a, b)| {
                DVec3::from_array(a.map(f64::from)).distance(DVec3::from_array(b.map(f64::from)))
            })
            .fold(0f64, f64::max)
    });
    let edge_example = support.and_then(|rest| {
        rest.iter().zip(&g.positions).enumerate().filter_map(|(i,(a,b))| {
            let p=DVec3::from_array(a.map(f64::from));
            let q=DVec3::from_array(b.map(f64::from));
            let delta=q-p;let h=delta.length();
            let border=g.material_edge.as_ref().map_or_else(
                || settings.relief.is_none() && h<settings.thickness_m*0.85,
                |edge| edge[i]>0. && edge[i]<0.85);
            (h>0.0001 && border).then(||(p.length_squared(),serde_json::json!({"position":q.to_array(),"support_position":p.to_array(),"normal":(delta/h).to_array(),"offset_m":h})))
        }).min_by(|a,b|a.0.total_cmp(&b.0)).map(|v|v.1)
    });
    let interior_offsets = g
        .material_edge
        .as_ref()
        .zip(support)
        .and_then(|(edge, rest)| {
            let mut lo = f64::INFINITY;
            let mut hi = 0f64;
            for ((weight, a), b) in edge.iter().zip(rest).zip(&g.positions) {
                if *weight >= 0.999999 {
                    let h = DVec3::from_array(a.map(f64::from))
                        .distance(DVec3::from_array(b.map(f64::from)));
                    lo = lo.min(h);
                    hi = hi.max(h);
                }
            }
            lo.is_finite().then_some([lo, hi])
        });
    let habitat_distribution = settings.habitat.as_ref().map(|h| {
        let up=DVec3::from_array(h.up).normalize();
        let sun=DVec3::from_array(h.sun_direction).normalize();
        let distribution=|p:&[[f32;3]], triangles:&[[u32;3]]| {
            let mut total=0.;let mut basal=0.;let mut sun_facing=0.;let mut top=0.;let mut height=0.;
            for t in triangles {
                let [a,b,c]=t.map(|i|DVec3::from_array(p[i as usize].map(f64::from)));
                let cross=(b-a).cross(c-a);let area=cross.length()*0.5;
                if area<=1e-20 {continue;}
                let normal=cross.normalize();
                let y=((a+b+c)/3.).dot(up)-h.ground_height_m;
                total+=area;height+=area*y;
                if y<=h.base_falloff_m {basal+=area;}
                if normal.dot(sun)>0.25 {sun_facing+=area;}
                if normal.dot(up)>0.4 {top+=area;}
            }
            serde_json::json!({"area_m2":total,"basal_area_m2":basal,"sun_facing_area_m2":sun_facing,
                "up_facing_area_m2":top,"mean_height_above_ground_m":(total>0.).then_some(height/total)})
        };
        serde_json::json!({"bark":distribution(&wood.positions,&wood.triangles),
            "coating":distribution(support.unwrap_or(&g.positions),&g.triangles),
            "method":"triangle-centroid area bins in source-local coordinates; sun-facing is orientation, not ray visibility",
            "placement":"baked; current scene light is not an input"})
    });
    Ok(
        serde_json::json!({"settings":settings,"prepared_material_domain_scale":domain_scale,"maximum_prepared_world_offset_m":max_height*f64::from(domain_scale),"habitat_distribution":habitat_distribution,"bark_area_m2":total,"covered_bark_area_m2":covered,"covered_fraction":if total>0.{covered/total}else{0.},"coating_vertices":g.positions.len(),"coating_triangles":g.triangles.len(),"maximum_offset_m":max_height,"interior_offset_range_m":interior_offsets,"edge_example":edge_example,"bark_geometry_preserved":true,"texture_independent":true,"edge_weights":g.material_edge.as_ref().map(|e|e.len()),"edge_color_multiplier":1.-settings.edge_darkening,"world_changed":false}),
    )
}
