//! Project-owned radial landmarks and a native wind field. Static landmarks
//! are visual resources, deliberately outside the terrain-heightfield collider.
use super::{Pose, residency::Anchor, runtime};
use crate::{
    meshes,
    model::{Result, invalid},
};
use glam::{DQuat, DVec3, Vec3};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{BufReader, Read},
    path::{Component, Path},
    sync::Arc,
};

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    pub version: u16,
    pub props: Vec<Prop>,
    pub wind: Option<Wind>,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Prop {
    pub scene: String,
    pub pose: Pose,
    pub clear_radius_meters: f64,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Wind {
    pub origin: Pose,
    pub field: crate::wind::Field,
    /// Authored visual compliance of groundcover; not a tissue simulation.
    pub grass_response: f64,
}
struct Landmark {
    anchor: Anchor,
    meshes: meshes::Document,
    normals: Vec<Arc<Vec<[f32; 3]>>>,
}
pub(crate) struct State {
    pub config: Config,
    landmarks: Vec<Landmark>,
    wind: Option<(Anchor, Arc<crate::wind::CompiledField>)>,
}
pub(crate) struct WindFrame {
    pub field: Arc<crate::wind::CompiledField>,
    pub time: f64,
    pub origin: DVec3,
    pub rotation: DQuat,
    pub response: f64,
}
fn file(root: &Path, relative: &str, limit: u64) -> Result<fs::File> {
    let path = Path::new(relative);
    if relative.is_empty()
        || relative.len() > 512
        || !path.components().all(|c| matches!(c, Component::Normal(_)))
    {
        return Err(invalid(
            "Environment resources require relative project paths",
        ));
    }
    let path = root
        .join(path)
        .canonicalize()
        .map_err(|e| invalid(e.to_string()))?;
    if !path.starts_with(root) {
        return Err(invalid("Environment resource escapes project"));
    }
    let f = fs::File::open(path).map_err(|e| invalid(e.to_string()))?;
    let m = f.metadata().map_err(|e| invalid(e.to_string()))?;
    if !m.is_file() || m.len() > limit {
        return Err(invalid("Environment resource exceeds input budget"));
    }
    Ok(f)
}
impl State {
    pub fn load(root: &Path, path: &str, runtime: &runtime::Config) -> Result<Arc<Self>> {
        let root = root.canonicalize().map_err(|e| invalid(e.to_string()))?;
        let config: Config = serde_json::from_reader(BufReader::new(file(&root, path, 65536)?))
            .map_err(|e| invalid(e.to_string()))?;
        if config.version != 1 || config.props.len() > 16 {
            return Err(invalid(
                "Environment requires version1 and at most16 landmark resources",
            ));
        }
        let wind = config
            .wind
            .as_ref()
            .map(|w| {
                if !w.grass_response.is_finite() || !(0. ..=1.).contains(&w.grass_response) {
                    return Err(invalid("Grass wind response requires0..1"));
                }
                Ok((
                    Anchor::new(&runtime.document, w.origin)?,
                    Arc::new(crate::wind::CompiledField::new(&w.field)?),
                ))
            })
            .transpose()?;
        let mut landmarks = Vec::new();
        for (index, prop) in config.props.iter().enumerate() {
            // Ground the authored local zero on the same triangles as the KCC,
            // not on the analytically sampled, potentially finer heightfield.
            if !prop.clear_radius_meters.is_finite()
                || !(0. ..=1000.).contains(&prop.clear_radius_meters)
            {
                return Err(invalid("Landmark clearing radius requires0..1000m"));
            }
            let pose = runtime::ground_pose(runtime, prop.pose, [0., 0.])?;
            let anchor = Anchor::new(&runtime.document, pose)?;
            #[derive(Deserialize)]
            struct Resource {
                version: u32,
                meshes: meshes::Document,
            }
            let resource: Resource = serde_json::from_reader(BufReader::with_capacity(
                1024 * 1024,
                file(&root, &prop.scene, 2 * 1024 * 1024 * 1024)?.take(2 * 1024 * 1024 * 1024 + 1),
            ))
            .map_err(|e| invalid(e.to_string()))?;
            if !(1..=crate::model::SCENE_VERSION).contains(&resource.version) {
                return Err(invalid("Unsupported landmark scene version"));
            }
            let mut meshes = resource.meshes;
            meshes.validate()?;
            if meshes
                .assets
                .iter()
                .any(|a| a.rig.is_some() || !a.clips.is_empty())
                || meshes
                    .instances
                    .iter()
                    .any(|i| i.attachment.is_some() || i.playback.is_some())
            {
                return Err(invalid(
                    "Planet landmarks require static independent native meshes",
                ));
            }
            // Keep every material channel, rest coordinate and geometric moss
            // edge weight. Only resource names and rigid radial placement change.
            let prefix = format!("prop{index}_");
            for a in &mut meshes.assets {
                a.id = format!("{prefix}{}", a.id);
            }
            for i in &mut meshes.instances {
                i.id = format!("{prefix}{}", i.id);
                i.asset = format!("{prefix}{}", i.asset);
            }
            meshes.objects = Default::default();
            meshes.validate()?;
            let normals = meshes
                .assets
                .iter()
                .map(|a| {
                    let mut n = vec![Vec3::ZERO; a.geometry.positions.len()];
                    crate::mesh_normals::accumulate(
                        &a.geometry.triangles,
                        &a.geometry.positions,
                        &mut n,
                    );
                    Arc::new(
                        n.into_iter()
                            .map(|v| v.try_normalize().unwrap_or(Vec3::Y).to_array())
                            .collect(),
                    )
                })
                .collect();
            landmarks.push(Landmark {
                anchor,
                meshes,
                normals,
            });
        }
        Ok(Arc::new(Self {
            config,
            landmarks,
            wind,
        }))
    }
    pub fn grass_coverage(&self, unit: DVec3) -> f32 {
        self.landmarks
            .iter()
            .zip(&self.config.props)
            .map(|(p, c)| {
                let up = p.anchor.basis.y_axis;
                let distance = p.anchor.radius * up.cross(unit).length().atan2(up.dot(unit));
                if c.clear_radius_meters == 0. {
                    1.
                } else {
                    let t = ((distance - c.clear_radius_meters) / 2.).clamp(0., 1.);
                    (t * t * (3. - 2. * t)) as f32
                }
            })
            .fold(1., f32::min)
    }
    pub fn append_assets(
        &self,
        meshes: &mut meshes::Document,
        normals: &mut Vec<Arc<Vec<[f32; 3]>>>,
    ) {
        for p in &self.landmarks {
            meshes.assets.extend(p.meshes.assets.iter().cloned());
            normals.extend(p.normals.iter().cloned());
        }
    }
    pub fn append_instances(&self, current: Anchor, distance: f64, meshes: &mut meshes::Document) {
        for p in &self.landmarks {
            let origin = p.anchor.origin_in(current);
            // Resources remain resident; only finite-horizon instances are emitted.
            if origin.length() > distance + 512. {
                continue;
            }
            let q = p.anchor.rotation_to(current).as_quat();
            meshes
                .instances
                .extend(p.meshes.instances.iter().map(|source| {
                    let mut i = source.clone();
                    i.position = (origin.as_vec3() + q * Vec3::from(source.position)).to_array();
                    i.rotation = (q * glam::Quat::from_array(source.rotation)).to_array();
                    i
                }));
        }
    }
    pub fn wind_frame(&self, anchor: Anchor, time: f64) -> Option<WindFrame> {
        let (origin, field) = self.wind.as_ref()?;
        Some(WindFrame {
            field: field.clone(),
            time,
            origin: anchor.origin_in(*origin),
            rotation: anchor.rotation_to(*origin),
            response: self.config.wind.as_ref()?.grass_response,
        })
    }
}
