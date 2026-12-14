//! Procedural skin: colour from melanin and blood, pores, fine lines,
//! freckles, veins and oil, evaluated per pixel from rest coordinates (metres)
//! so the pattern sticks to the body while it animates.
use crate::model::{Result, invalid};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Skin {
    /// Brown-black pigment, 0 very fair .. 1 very dark.
    pub melanin: f32,
    /// Red-yellow pigment: warmth of the tone.
    pub pheomelanin: f32,
    /// Blood under the surface: pink to ruddy.
    pub hemoglobin: f32,
    /// Linear RGB multiplier for non-human tones (green orc, grey troll).
    pub tint: [f32; 3],
    /// Pore depth, visible up close.
    pub pores: f32,
    /// Fine lines and creases.
    pub wrinkles: f32,
    /// Freckle density.
    pub freckles: f32,
    /// Visibility of veins under thin skin.
    pub veins: f32,
    /// Blotchy variation of pigment and blood.
    pub mottling: f32,
    /// Shine of the surface oil.
    pub oiliness: f32,
    /// Light scattered under the surface (soft red terminator).
    pub scattering: f32,
    pub seed: u16,
    /// Local colour by bone influence: lips, cheeks, eyelids, knuckles.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub regions: Vec<Region>,
    /// Darkening of creases measured from the rest surface (0..1).
    pub creases: f32,
}
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Region {
    /// Bones of the asset's rig whose skin weights define the region.
    pub bones: Vec<String>,
    /// Added blood, -1..1 (lips and cheeks positive).
    #[serde(default)]
    pub blood: f32,
    /// Added melanin, -1..1 (palms negative, eyelids positive).
    #[serde(default)]
    pub melanin: f32,
}
pub const MAX_REGIONS: usize = 16;
impl Default for Skin {
    fn default() -> Self {
        Self {
            melanin: 0.15,
            pheomelanin: 0.25,
            hemoglobin: 0.5,
            tint: [1.; 3],
            pores: 0.6,
            wrinkles: 0.3,
            freckles: 0.,
            veins: 0.25,
            mottling: 0.4,
            oiliness: 0.35,
            scattering: 0.7,
            seed: 0,
            regions: Vec::new(),
            creases: 0.6,
        }
    }
}
impl Skin {
    pub fn validate(&self) -> Result<()> {
        let unit = [
            self.melanin,
            self.pheomelanin,
            self.hemoglobin,
            self.pores,
            self.wrinkles,
            self.freckles,
            self.veins,
            self.mottling,
            self.oiliness,
            self.scattering,
            self.creases,
        ];
        if unit
            .iter()
            .any(|v| !v.is_finite() || !(0. ..=1.).contains(v))
            || self
                .tint
                .iter()
                .any(|v| !v.is_finite() || !(0. ..=2.).contains(v))
        {
            return Err(invalid("Skin requires channels 0..1 and tint 0..2"));
        }
        if self.regions.len() > MAX_REGIONS
            || self.regions.iter().any(|r| {
                r.bones.is_empty()
                    || r.bones.len() > 64
                    || [r.blood, r.melanin]
                        .iter()
                        .any(|v| !v.is_finite() || !(-1. ..=1.).contains(v))
            })
        {
            return Err(invalid(
                "Skin regions: at most 16, each with 1..64 bones and blood/melanin -1..1",
            ));
        }
        Ok(())
    }
    pub(crate) fn gpu(&self) -> [[f32; 4]; 4] {
        [
            [
                self.melanin,
                self.pheomelanin,
                self.hemoglobin,
                self.scattering,
            ],
            [self.tint[0], self.tint[1], self.tint[2], self.oiliness],
            [self.pores, self.wrinkles, self.freckles, self.veins],
            [self.mottling, f32::from(self.seed), 1., 0.],
        ]
    }
}

/// Per-vertex skin fields for the shader, carried in the vertex colour:
/// added blood, added melanin and crease visibility (1 = open surface).
pub(crate) fn vertex_fields(asset: &crate::meshes::Asset, skin: &Skin) -> Vec<[f32; 3]> {
    use glam::Vec3;
    let g = &asset.geometry;
    let rest = g.material_coordinates.as_deref().unwrap_or(&g.positions);
    let n = rest.len();
    let mut normals = vec![Vec3::ZERO; n];
    let mut neighbours: Vec<Vec<u32>> = vec![Vec::new(); n];
    for t in &g.triangles {
        let [a, b, c] = t.map(|i| Vec3::from(rest[i as usize]));
        let face = (b - a).cross(c - a);
        for (k, &i) in t.iter().enumerate() {
            normals[i as usize] += face;
            for &j in &[t[(k + 1) % 3], t[(k + 2) % 3]] {
                let list = &mut neighbours[i as usize];
                if !list.contains(&j) {
                    list.push(j);
                }
            }
        }
    }
    // Concavity: neighbours above the tangent plane, relative to their distance.
    let mut crease: Vec<f32> = (0..n)
        .map(|i| {
            let p = Vec3::from(rest[i]);
            let normal = normals[i].normalize_or_zero();
            let list = &neighbours[i];
            if list.is_empty() {
                return 0.;
            }
            list.iter()
                .map(|&j| {
                    let d = Vec3::from(rest[j as usize]) - p;
                    normal.dot(d) / d.length().max(1e-6)
                })
                .sum::<f32>()
                / list.len() as f32
        })
        .collect();
    let mut fields = vec![[0f32; 2]; n];
    if let Some(rig) = &asset.rig {
        for r in &skin.regions {
            let bones: Vec<u8> = r
                .bones
                .iter()
                .filter_map(|b| rig.bones.iter().position(|x| x.name == *b).map(|i| i as u8))
                .collect();
            for (v, w) in rig.weights.iter().enumerate() {
                let share: f32 = w
                    .influences()
                    .filter(|(j, _)| bones.contains(j))
                    .map(|(_, x)| x)
                    .sum();
                fields[v][0] += share * r.blood;
                fields[v][1] += share * r.melanin;
            }
        }
    }
    // Soften both over two rings so edges of regions and creases blend.
    for _ in 0..2 {
        let (c, f) = (crease.clone(), fields.clone());
        for i in 0..n {
            let list = &neighbours[i];
            if list.is_empty() {
                continue;
            }
            let k = 1. / (list.len() as f32 + 1.);
            crease[i] = (c[i] + list.iter().map(|&j| c[j as usize]).sum::<f32>()) * k;
            for ch in 0..2 {
                fields[i][ch] =
                    (f[i][ch] + list.iter().map(|&j| f[j as usize][ch]).sum::<f32>()) * k;
            }
        }
    }
    (0..n)
        .map(|i| {
            let open = 1. - (crease[i] * 2.5).clamp(0., 1.) * skin.creases * 0.6;
            [fields[i][0], fields[i][1], open]
        })
        .collect()
}
