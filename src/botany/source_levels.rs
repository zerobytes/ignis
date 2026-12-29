//! Horizon levels for plants placed as plain meshes. A scene may hold the bake
//! of a botanical source (a meadow or a shrub library) without the recipe; the
//! generator regrows the same plant at coarser tolerances and hands the
//! result to Horizon's generator-neutral path (`horizon_lod::generated`).
//!
//! A pack is made only when the scene still holds the exact geometry the
//! source bakes to, so the levels always describe what is drawn up close.
use super::{Recipe, bake};
use crate::{
    horizon_lod::generated::{Level, Pack},
    meshes::{self, Asset},
    model::{Result, invalid},
};
use glam::Vec3;
use std::sync::Arc;

/// Candidate level tolerances as fractions of the plant's extent: a level
/// starts where the plant spans about this many pixels. Candidates that save
/// too little are skipped, so small plants begin further down the list.
const RELATIVE_TOLERANCE: [f32; 5] = [1. / 2400., 1. / 600., 1. / 160., 1. / 60., 1. / 20.];
/// Distance per metre of tolerance where it spans about one pixel of a
/// 1000-pixel-high, 60-degree view.
const PIXEL_DISTANCE: f32 = 1000. / (2. * 0.577_350_3);
/// Projected size, in pixels, where a plant becomes crossed panels.
const FAR_PIXELS: f32 = 12.;
/// A level is kept only when it removes at least this share of triangles.
const MINIMUM_GAIN: f32 = 0.2;

pub fn owner(prefix: &str) -> String {
    format!("botany:{prefix}")
}

/// Builds the pack for one source, or explains why its levels do not apply.
pub fn pack(recipe: &Recipe, scene: &meshes::Document) -> Result<Pack> {
    let full = bake::compile(recipe)?;
    let mut source = vec![];
    let mut colours = vec![];
    for a in &full.document.assets {
        let Some(placed) = scene.assets.iter().find(|s| s.id == a.id) else {
            // A library may drop a part that bakes to nothing visible.
            if area(&a.geometry) <= 1e-9 {
                continue;
            }
            return Err(invalid(format!("Scene has no asset {}", a.id)));
        };
        if placed.geometry != a.geometry {
            return Err(invalid(format!(
                "Asset {} differs from what the source bakes to",
                a.id
            )));
        }
        let colour = scene
            .instances
            .iter()
            .find(|i| i.asset == a.id)
            .map_or([1.; 3], |i| i.color);
        source.push((placed.clone(), colour));
        colours.push(colour);
    }
    let (lo, hi) = source
        .iter()
        .flat_map(|(a, _)| a.geometry.positions.iter())
        .fold((Vec3::MAX, Vec3::MIN), |(lo, hi), p| {
            (lo.min(Vec3::from(*p)), hi.max(Vec3::from(*p)))
        });
    if !lo.is_finite() || !hi.is_finite() {
        return Err(invalid("Plant source has no geometry"));
    }
    let span = (hi - lo).length().max(1e-3);
    let triangles = |assets: &[(Asset, [f32; 3])]| {
        assets
            .iter()
            .map(|(a, _)| a.geometry.triangles.len())
            .sum::<usize>()
    };
    let source_triangles = triangles(&source);
    let mut previous = source_triangles;
    let mut levels: Vec<Level> = vec![];
    for (k, fraction) in RELATIVE_TOLERANCE.into_iter().enumerate() {
        let detail = bake::Detail {
            flexible_segments: 0,
            tolerance: f64::from(span * fraction),
        };
        let Ok(baked) = bake::compile_with(&detail.recipe(recipe), Some(detail)) else {
            break;
        };
        let assets: Vec<_> = baked
            .document
            .assets
            .iter()
            .filter_map(|a| {
                let n = source.iter().position(|(s, _)| s.id == a.id)?;
                let s = &source[n].0;
                Some((
                    Asset {
                        id: format!("{}~level{}", a.id, k + 1),
                        geometry: a.geometry.clone(),
                        shading: s.shading,
                        material: s.material.clone(),
                        rig: None,
                        clips: vec![],
                    },
                    colours[n],
                ))
            })
            .filter(|(a, _)| !a.geometry.triangles.is_empty())
            .collect();
        if levels.len() + 1 == crate::horizon_lod::generated::MAX_LEVELS {
            break;
        }
        let count = triangles(&assets);
        if count as f32 > previous as f32 * (1. - MINIMUM_GAIN) || assets.is_empty() {
            continue;
        }
        previous = count;
        levels.push(Level {
            distance_m: span * fraction * PIXEL_DISTANCE,
            assets,
        });
    }
    // Last, a few pixels across: each part becomes two crossed panels sized
    // to its silhouette coverage.
    let far = span * PIXEL_DISTANCE / FAR_PIXELS;
    if levels.last().is_none_or(|l| l.distance_m < far) {
        let assets: Vec<_> = source
            .iter()
            .filter(|(a, _)| a.material.procedural.is_none())
            .filter_map(|(a, colour)| {
                Some((
                    Asset {
                        id: format!("{}~panels", a.id),
                        geometry: Arc::new(panels(&a.geometry)?),
                        shading: meshes::Shading::Flat,
                        material: a.material.clone(),
                        rig: None,
                        clips: vec![],
                    },
                    *colour,
                ))
            })
            .collect();
        if !assets.is_empty() && triangles(&assets) < previous {
            levels.push(Level {
                distance_m: far,
                assets,
            });
        }
    }
    if levels.is_empty() {
        return Err(invalid("Coarser levels would not draw fewer triangles"));
    }
    let pack = Pack {
        owner: owner(&recipe.prefix),
        source: source
            .into_iter()
            .map(|(a, _)| (a.id, Arc::clone(&a.geometry)))
            .collect(),
        source_triangles,
        center: ((lo + hi) * 0.5).to_array(),
        half_extents: None,
        hysteresis: 0.1,
        clusters: None,
        levels,
    };
    pack.validate()?;
    Ok(pack)
}

fn area(g: &meshes::Geometry) -> f32 {
    g.triangles
        .iter()
        .map(|t| {
            let p = |i: u32| Vec3::from(g.positions[i as usize]);
            (p(t[1]) - p(t[0])).cross(p(t[2]) - p(t[0])).length() * 0.5
        })
        .sum()
}

/// A level asset with its instance colour.
type Coloured = (Asset, [f32; 3]);

/// Persisted form, kept beside a saved scene. Sources are named by geometry
/// digest, so a pack whose plant changed since is simply not restored.
#[derive(serde::Serialize, serde::Deserialize)]
struct Stored {
    owner: String,
    source: Vec<(String, [u8; 32])>,
    source_triangles: usize,
    center: [f32; 3],
    hysteresis: f32,
    levels: Vec<(f32, Vec<Coloured>)>,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct File {
    format: String,
    packs: Vec<Stored>,
}

const FORMAT: &str = "IGSRCLV1";
pub const FILE_NAME: &str = "source-levels.json";
pub const MAX_BYTES: usize = 512 * 1024 * 1024;

pub fn encode(packs: &[Arc<Pack>], scene: &meshes::Document) -> Result<Vec<u8>> {
    let packs = packs
        .iter()
        .filter(|p| p.owner.starts_with("botany:") && p.matches(scene))
        .map(|p| Stored {
            owner: p.owner.clone(),
            source: p
                .source
                .iter()
                .map(|(id, _)| {
                    let a = scene.assets.iter().find(|a| &a.id == id).expect("matched");
                    (id.clone(), crate::distant::digest(a))
                })
                .collect(),
            source_triangles: p.source_triangles,
            center: p.center,
            hysteresis: p.hysteresis,
            levels: p
                .levels
                .iter()
                .map(|l| (l.distance_m, l.assets.clone()))
                .collect(),
        })
        .collect();
    serde_json::to_vec(&File {
        format: FORMAT.into(),
        packs,
    })
    .map_err(|e| invalid(format!("Source levels could not be encoded: {e}")))
}

/// Packs from `bytes` whose sources are still in `scene` unchanged.
pub fn decode(bytes: &[u8], scene: &meshes::Document) -> Vec<Arc<Pack>> {
    let Ok(file) = serde_json::from_slice::<File>(bytes) else {
        return vec![];
    };
    if file.format != FORMAT {
        return vec![];
    }
    file.packs
        .into_iter()
        .filter_map(|s| {
            let source = s
                .source
                .iter()
                .map(|(id, digest)| {
                    let a = scene.assets.iter().find(|a| &a.id == id)?;
                    (crate::distant::digest(a) == *digest)
                        .then(|| (id.clone(), Arc::clone(&a.geometry)))
                })
                .collect::<Option<Vec<_>>>()?;
            let pack = Pack {
                owner: s.owner,
                source,
                source_triangles: s.source_triangles,
                center: s.center,
                half_extents: None,
                hysteresis: s.hysteresis,
                clusters: None,
                levels: s
                    .levels
                    .into_iter()
                    .map(|(distance_m, assets)| Level { distance_m, assets })
                    .collect(),
            };
            pack.validate().ok()?;
            Some(Arc::new(pack))
        })
        .collect()
}

/// Two crossed vertical panels through the part's bounds, each face drawn
/// both ways, shrunk so their area matches the part's projected coverage.
fn panels(g: &meshes::Geometry) -> Option<meshes::Geometry> {
    let (lo, hi) = g
        .positions
        .iter()
        .fold((Vec3::MAX, Vec3::MIN), |(lo, hi), p| {
            (lo.min(Vec3::from(*p)), hi.max(Vec3::from(*p)))
        });
    let size = hi - lo;
    if !size.is_finite() || size.y <= 1e-4 || size.x.max(size.z) <= 1e-4 {
        return None;
    }
    let p = |i: u32| Vec3::from(g.positions[i as usize]);
    let (mut front, mut side) = (0f32, 0f32);
    for t in &g.triangles {
        let n = (p(t[1]) - p(t[0])).cross(p(t[2]) - p(t[0])) * 0.5;
        front += n.z.abs();
        side += n.x.abs();
    }
    // Leaves overlap, so coverage never exceeds the full panel.
    let cover = |area: f32, width: f32| (area / (width * size.y).max(1e-6)).clamp(0.05, 1.).sqrt();
    let centre = (lo + hi) * 0.5;
    let mut positions = vec![];
    let mut triangles = vec![];
    for (axis, k) in [
        (Vec3::X * size.x, cover(front, size.x)),
        (Vec3::Z * size.z, cover(side, size.z)),
    ] {
        let half = axis * 0.5 * k;
        let bottom = lo.y + size.y * (1. - k) * 0.5;
        let top = hi.y - size.y * (1. - k) * 0.5;
        let base = positions.len() as u32;
        for (h, y) in [(-half, bottom), (half, bottom), (half, top), (-half, top)] {
            positions.push([centre.x + h.x, y, centre.z + h.z]);
        }
        triangles.extend([
            [base, base + 1, base + 2],
            [base, base + 2, base + 3],
            [base, base + 2, base + 1],
            [base, base + 3, base + 2],
        ]);
    }
    Some(meshes::Geometry {
        positions,
        triangles,
        material_coordinates: None,
        material_edge: None,
    })
}
