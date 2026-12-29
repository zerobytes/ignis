//! Topology-preserving rest surface for an existing body mesh, in metres.
use super::*;
use crate::{
    engine::Engine,
    extensions::{self, CommandKind},
    materials::{Material, skin::Skin},
    meshes::{Asset, Shading},
};
use serde_json::{Value, json};
use std::sync::Arc;

#[derive(Clone, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct SkinLayer {
    pub thickness_mm: f32,
    pub tension: f32,
    pub material: Skin,
}
impl Default for SkinLayer {
    fn default() -> Self {
        Self {
            thickness_mm: 1.5,
            tension: 0.65,
            material: Skin::default(),
        }
    }
}

impl SkinLayer {
    /// Source must be outward wound. Retains source vertex order and rig.
    pub fn bake(&self, source: &Asset, id: String) -> Result<Asset> {
        if !(0.0..=5.0).contains(&self.thickness_mm) || !(0.0..=1.0).contains(&self.tension) {
            return Err(invalid("Expected thickness 0..5 mm and tension 0..1"));
        }
        self.material.validate()?;
        let g = &source.geometry;
        let v: Vec<_> = g.positions.iter().copied().map(Vec3::from).collect();
        let n = v.len();
        let mut normals = vec![Vec3::ZERO; n];
        let mut weights = vec![0f32; n];
        let mut faces = Vec::with_capacity(g.triangles.len());
        for tri in &g.triangles {
            let [i, j, k] = tri.map(|a| a as usize);
            if i >= n || j >= n || k >= n {
                return Err(invalid("Invalid skin index"));
            }
            let area = (v[j] - v[i]).cross(v[k] - v[i]);
            if !area.is_finite() || area.length_squared() == 0.0 {
                return Err(invalid("Degenerate skin triangle"));
            }
            for a in [i, j, k] {
                normals[a] += area;
                weights[a] += 2.;
            }
            faces.push(([i, j, k], area));
        }
        for a in &mut normals {
            *a = a
                .try_normalize()
                .ok_or_else(|| invalid("Missing skin normal"))?
        }
        // Diffuse only along mesh edges, even where two limbs are in contact.
        let mut p = v.clone();
        let mut sum = vec![Vec3::ZERO; n];
        for _ in 0..12 {
            sum.fill(Vec3::ZERO);
            for &([i, j, k], _) in &faces {
                sum[i] += p[j] + p[k];
                sum[j] += p[k] + p[i];
                sum[k] += p[i] + p[j];
            }
            for i in 0..n {
                p[i] = p[i].lerp(sum[i] / weights[i], 0.55)
            }
        }
        let mut offset: Vec<_> = (0..n)
            .map(|i| {
                normals[i]
                    * (self.thickness_mm * 0.001
                        + self.tension * (p[i] - v[i]).dot(normals[i]).clamp(0., 0.005))
            })
            .collect();
        let mut bad = vec![false; n];
        for _ in 0..18 {
            for i in 0..n {
                p[i] = v[i] + offset[i]
            }
            bad.fill(false);
            for &([i, j, k], a) in &faces {
                if (p[j] - p[i]).cross(p[k] - p[i]).dot(a) < 0.05 * a.length_squared() {
                    bad[i] = true;
                    bad[j] = true;
                    bad[k] = true;
                }
            }
            if !bad.contains(&true) {
                let mut result = source.clone();
                result.id = id;
                result.shading = Shading::Smooth;
                result.material = Material {
                    skin: Some(self.material.clone()),
                    ..Default::default()
                };
                let geo = Arc::make_mut(&mut result.geometry);
                geo.positions = p.into_iter().map(Into::into).collect();
                geo.material_coordinates = None;
                geo.material_edge = None;
                result.validate()?;
                return Ok(result);
            }
            for i in 0..n {
                if bad[i] {
                    offset[i] *= 0.5
                }
            }
        }
        Err(invalid(
            "Unstable skin surface; reduce thickness or tension",
        ))
    }
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Input {
    asset: String,
    #[serde(default)]
    layer: SkinLayer,
    #[serde(default)]
    position: [f32; 3],
    publish: Option<adapter::Publish>,
}
pub(super) struct Tool;
impl CommandKind for Tool {
    fn description(&self) -> &str {
        "Bake procedural skin on an outward-wound body asset in metres. Publish a new instance or inspect counts."
    }
    fn schema(&self) -> Value {
        extensions::schema_of::<Input>()
    }
    fn execute(&self, e: &mut Engine, params: &Value) -> Result<Value> {
        let input: Input = extensions::parse(params, "anatomy.skin")?;
        crate::meshes::publication::prepare(e, &input.publish, input.position)?;
        let src = e
            .scene
            .meshes
            .assets
            .iter()
            .find(|a| a.id == input.asset)
            .ok_or_else(|| invalid("Body asset not found"))?;
        let asset = input.layer.bake(
            src,
            input
                .publish
                .as_ref()
                .map_or_else(|| src.id.clone(), |p| p.id.clone()),
        )?;
        let vertices = asset.geometry.positions.len();
        let rigged = asset.rig.is_some();
        if input.publish.is_some() {
            adapter::publish_tinted(e, vec![asset], input.position, [1.; 3])?;
        }
        Ok(
            json!({"vertices":vertices,"rigged":rigged,"revision":e.revision,"published":input.publish.map(|p|p.id)}),
        )
    }
}
