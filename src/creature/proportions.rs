//! Races by proportion: derive a new body from a creature by scaling the
//! length and girth of its semantic parts. Mesh, rest pose, clips and bone
//! attachments are rebuilt together, so the result is an ordinary rigid rig.
use super::{Compiled, Document};
use crate::meshes::{Asset, Clip, Geometry, MAX_BONES, Track};
use crate::model::{Result, invalid};
use glam::{Mat3, Mat4, Quat, Vec3};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::Arc;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Shape {
    /// Along the part's bones (1 keeps it).
    #[serde(default = "one")]
    pub length: f32,
    /// Across the part's bones: thickness of flesh and bone spacing.
    #[serde(default = "one")]
    pub girth: f32,
}
fn one() -> f32 {
    1.
}
impl Default for Shape {
    fn default() -> Self {
        Self {
            length: 1.,
            girth: 1.,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Proportions {
    /// Uniform scale of the whole body after the part shapes.
    #[serde(default = "one")]
    pub scale: f32,
    /// Shape per part id; unlisted parts keep theirs. Bones outside every part
    /// follow the nearest bound ancestor.
    #[serde(default)]
    pub parts: BTreeMap<String, Shape>,
}

pub struct Derived {
    pub assets: Vec<Asset>,
    pub document: Document,
}

fn bounded(v: f32, lo: f32, hi: f32) -> bool {
    v.is_finite() && (lo..=hi).contains(&v)
}

/// Builds the derived assets (body and attachments) and creature document.
pub fn derive(
    c: &Compiled,
    assets: &[Asset],
    id: &str,
    asset_id: &str,
    p: &Proportions,
) -> Result<Derived> {
    if !bounded(p.scale, 0.1, 10.) || p.parts.len() > super::MAX_PARTS {
        return Err(invalid("Proportions need scale 0.1..10 and known parts"));
    }
    for (part, s) in &p.parts {
        if !c.parts.iter().any(|x| x.id == *part)
            || !bounded(s.length, 0.2, 5.)
            || !bounded(s.girth, 0.2, 5.)
        {
            return Err(invalid(format!(
                "Proportions: part {part} must exist, length and girth 0.2..5"
            )));
        }
    }
    let rig = c.asset.rig.as_ref().expect("compiled creature has a rig");
    let n = rig.bones.len();
    // Shape of each bone: its part's, else the nearest bound ancestor's.
    let mut owner: Vec<Option<usize>> = vec![None; n];
    for (pi, part) in c.parts.iter().enumerate() {
        for b in &part.bones {
            owner[*b as usize] = Some(pi);
        }
    }
    for i in 0..n {
        if owner[i].is_none()
            && let Some(parent) = rig.bones[i].parent
        {
            owner[i] = owner[parent as usize];
        }
    }
    let shape = |i: usize| -> Shape {
        owner[i]
            .and_then(|pi| p.parts.get(&c.parts[pi].id).copied())
            .unwrap_or_default()
    };
    // Length axis of each bone, in its own space: toward its children.
    let mut axis = vec![Vec3::ZERO; n];
    for b in &rig.bones {
        if let Some(parent) = b.parent {
            axis[parent as usize] += Vec3::from(b.translation);
        }
    }
    let mut stretch = [Mat3::IDENTITY; MAX_BONES];
    for i in 0..n {
        let a = if axis[i].length() > 1e-5 {
            axis[i].normalize()
        } else {
            rig.bones[i]
                .parent
                .map(|p| {
                    let q = Quat::from_array(rig.bones[i].rotation).inverse();
                    (q * axis[p as usize]).normalize_or_zero()
                })
                .unwrap_or(Vec3::Y)
        };
        let s = shape(i);
        let outer = Mat3::from_cols(a * a.x, a * a.y, a * a.z);
        stretch[i] = Mat3::IDENTITY * s.girth + outer * (s.length - s.girth);
    }
    // New rest: a child's offset is stretched in its parent's space.
    let mut bones = rig.bones.clone();
    for b in bones.iter_mut() {
        let t = Vec3::from(b.translation);
        let t = match b.parent {
            Some(parent) => stretch[parent as usize] * t,
            None => t,
        };
        b.translation = (t * p.scale).to_array();
    }
    let old = rig.bind_globals();
    let new_rig = crate::meshes::Rig {
        bones,
        weights: rig.weights.clone(),
    };
    let new = new_rig.bind_globals();
    // Per bone: old rest space -> stretched -> new rest space.
    let deform: Vec<Mat4> = (0..n)
        .map(|i| new[i] * Mat4::from_mat3(stretch[i] * p.scale) * old[i].inverse())
        .collect();
    let positions: Vec<[f32; 3]> = c
        .asset
        .geometry
        .positions
        .iter()
        .zip(&rig.weights)
        .map(|(v, w)| {
            let v = Vec3::from(*v);
            let mut out = Vec3::ZERO;
            for (j, weight) in w.influences() {
                out += deform[j as usize].transform_point3(v) * weight;
            }
            out.to_array()
        })
        .collect();
    let floor = positions.iter().map(|p| p[1]).fold(f32::INFINITY, f32::min);
    let positions: Vec<[f32; 3]> = positions
        .into_iter()
        .map(|p| [p[0], p[1] - floor, p[2]])
        .collect();
    let mut new_rig = new_rig;
    for b in new_rig.bones.iter_mut().filter(|b| b.parent.is_none()) {
        b.translation[1] -= floor;
    }
    // Clips: translation keys are offsets in the parent's space.
    let clips: Vec<Arc<Clip>> = c
        .asset
        .clips
        .iter()
        .map(|clip| {
            Arc::new(Clip {
                id: clip.id.clone(),
                duration_ticks: clip.duration_ticks,
                tracks: clip
                    .tracks
                    .iter()
                    .map(|t| Track {
                        bone: t.bone,
                        keys: t
                            .keys
                            .iter()
                            .map(|k| {
                                let mut k = k.clone();
                                let v = Vec3::from(k.translation);
                                let v = match rig.bones[t.bone as usize].parent {
                                    Some(parent) => stretch[parent as usize] * v,
                                    None => v,
                                };
                                let mut v = v * p.scale;
                                if rig.bones[t.bone as usize].parent.is_none() {
                                    v.y -= floor;
                                }
                                k.translation = v.to_array();
                                k
                            })
                            .collect(),
                    })
                    .collect(),
            })
        })
        .collect();
    let body = Asset {
        id: asset_id.to_string(),
        geometry: Arc::new(Geometry {
            positions,
            triangles: c.asset.geometry.triangles.clone(),
            material_coordinates: c.asset.geometry.material_coordinates.clone(),
            material_edge: c.asset.geometry.material_edge.clone(),
        }),
        shading: c.asset.shading,
        material: c.asset.material.clone(),
        rig: Some(Arc::new(new_rig)),
        clips,
    };
    body.validate()?;
    let mut out = vec![body];
    let mut document = c.document.clone();
    document.id = id.to_string();
    document.asset = asset_id.to_string();
    // Attachments live in their bone's space: stretch them with it.
    for a in document.attachments.iter_mut() {
        let source = assets
            .iter()
            .find(|x| x.id == a.asset)
            .ok_or_else(|| invalid(format!("Attachment asset {} not found", a.asset)))?;
        let bone = rig
            .bones
            .iter()
            .position(|b| b.name == a.bone)
            .ok_or_else(|| invalid(format!("Attachment bone {} not found", a.bone)))?;
        let m = stretch[bone] * p.scale;
        let derived_id = format!("{asset_id}_{}", a.asset);
        let mut asset = source.clone();
        asset.id = derived_id.clone();
        asset.geometry = Arc::new(Geometry {
            positions: source
                .geometry
                .positions
                .iter()
                .map(|v| (m * Vec3::from(*v)).to_array())
                .collect(),
            ..(*source.geometry).clone()
        });
        asset.validate()?;
        out.push(asset);
        a.asset = derived_id;
    }
    document.reference_height = c.document.reference_height
        * (out[0]
            .geometry
            .positions
            .iter()
            .map(|p| p[1])
            .fold(0f32, f32::max)
            / c.height.max(1e-4));
    Ok(Derived {
        assets: out,
        document,
    })
}
