//! Sole bridge between the anatomy compiler and the general Ignis mesh API.
use super::*;
use crate::{
    engine::{Engine, SceneEdit},
    extensions::{self, CommandKind, Registry},
    meshes::{
        self, Asset, Bone, Clip, Edit, Geometry, Instance, Keyframe, Playback, Rig, Shading, Track,
        Weight,
    },
};
use glam::Quat;
use serde_json::{Value, json};
use std::sync::Arc;

pub(crate) fn register(r: &mut Registry) -> Result<()> {
    r.command("anatomy.templates", Arc::new(Templates))?;
    r.command("anatomy.compile", Arc::new(Compile))?;
    r.command("anatomy.muscles", Arc::new(muscle::Tool))?;
    r.command("anatomy.soft_tissue", Arc::new(muscle::SoftTissue))?;
    Ok(())
}
struct Templates;
struct Compile;
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Empty {}

impl CommandKind for Templates {
    fn description(&self) -> &str {
        "List editable anatomy recipes, full humanoid physiques for anatomy.muscles, plan limits and scene revision."
    }
    fn schema(&self) -> Value {
        extensions::schema_of::<Empty>()
    }
    fn execute(&self, engine: &mut Engine, params: &Value) -> Result<Value> {
        let _: Empty = extensions::parse(params, "anatomy.templates")?;
        let recipes: std::collections::BTreeMap<_, _> = templates().into_iter().collect();
        let physiques: Value =
            serde_json::from_str(include_str!("physiques.json"))
                .map_err(|e| invalid(format!("Invalid physique library: {e}")))?;
        let tissue_presets: Value =
            serde_json::from_str(include_str!("tissues.json"))
                .map_err(|e| invalid(format!("Invalid tissue library: {e}")))?;
        Ok(
            json!({"revision":engine.revision,"templates":recipes,"tissue_presets":tissue_presets,"physiques":physiques,
        "limits":{"humanoid":Plan::Humanoid.limits(),"quadruped":Plan::Quadruped.limits()},
        "usage":"Pass a template recipe to anatomy.compile or a complete physiques entry to anatomy.muscles. For a static study without skin, replace envelope with tissues from tissue_presets. Omit publish for inspection. Wings require span_m >= 1.2 * scale_m. Set wings or tail to null to omit."}),
        )
    }
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct Publish {
    /// New asset and instance identifier. Existing names are protected.
    pub(super) id: String,
    pub(super) expected_revision: u64,
}

#[derive(Deserialize, JsonSchema, Clone, Copy)]
#[serde(rename_all = "snake_case")]
enum Ground {
    Plane,
    FixedScene,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Input {
    recipe: Recipe,
    /// Origin at floor level. Motion travels toward negative Z.
    #[serde(default)]
    position: [f32; 3],
    /// Include named pivots and parent indices in the reply.
    #[serde(default)]
    detailed: bool,
    /// Optional two-cycle clip on a plane or sampled fixed scene colliders.
    walk: Option<Ground>,
    /// Omit for a read-only preview. Publication resets paused simulation.
    publish: Option<Publish>,
}

impl CommandKind for Compile {
    fn description(&self) -> &str {
        "Compile an original articulated skeleton from an anatomy.templates recipe. Inspect privately by default or create an undoable mesh with publish."
    }
    fn schema(&self) -> Value {
        extensions::schema_of::<Input>()
    }
    fn execute(&self, engine: &mut Engine, params: &Value) -> Result<Value> {
        let input: Input = extensions::parse(params, "anatomy.compile")?;
        let id = prepare(engine, &input.publish, input.position)?;
        let origin = Vec3::from(input.position);
        let body = Body::build(&input.recipe)?;
        let scale = input.recipe.scale_m;
        let stride = if input.recipe.plan == Plan::Humanoid {
            0.47
        } else {
            0.79
        };
        let frames = match input.walk {
            None => Vec::new(),
            Some(Ground::Plane) => body.walk(stride, |_| Some(0.))?,
            Some(Ground::FixedScene) => {
                if engine.planet_active() {
                    return Err(invalid("Fixed scene probes require an ordinary scene"));
                }
                body.walk(stride, |p| {
                    let from = origin + vec3(p.x, 0.24, p.z) * scale;
                    engine
                        .simulation
                        .fixed_floor(from, 0.48 * scale)
                        .map(|y| (y - origin.y) / scale)
                })?
            }
        };
        let mut report = json!({"recipe":input.recipe,"joints":body.pivots.len(),
            "vertices":body.shape.positions.len(),"triangles":body.shape.triangles.len(),
            "supports":body.supports.iter().map(|leg|{
                let (lo,hi)=body.sole(leg);
                json!({"pivot":body.pivots[leg.end].name,"bounds_m":[lo*scale,hi*scale],
                    "reach_m":scale*(body.at(leg.upper).distance(body.at(leg.lower))+body.at(leg.lower).distance(body.at(leg.end)))})
            }).collect::<Vec<_>>(),
            "published":input.publish.is_some(),"position":input.position});
        if input.detailed {
            report["pivots"] = json!(
                body.pivots
                    .iter()
                    .map(|j| json!({"name":j.name,"parent":j.parent,"bind_m":j.p*scale}))
                    .collect::<Vec<_>>()
            );
        }
        if !frames.is_empty() {
            report["walk"] = json!({"ticks":frames.len()-1,"distance_m":stride*2.*scale,
                "root_m":frames.iter().step_by(15).map(|f|f.displacement*scale).collect::<Vec<_>>()});
        }
        let asset = body.asset(id, scale, &frames, "walk")?;
        if input.publish.is_some() {
            publish_assets(engine, vec![asset], input.position)?;
            report["id"] = json!(id);
        }
        report["revision"] = json!(engine.revision);
        Ok(report)
    }
}

pub(super) fn prepare<'a>(
    engine: &Engine,
    publish: &'a Option<Publish>,
    position: [f32; 3],
) -> Result<&'a str> {
    let id = if let Some(p) = publish {
        engine.guard(Some(p.expected_revision))?;
        if engine.playing || engine.planet_active() {
            return Err(invalid("Pause an ordinary scene to publish anatomy"));
        }
        let doc = &engine.scene.meshes;
        if doc.assets.iter().any(|a| a.id == p.id) || doc.instances.iter().any(|a| a.id == p.id) {
            return Err(invalid("Choose a new anatomy asset and instance id"));
        }
        p.id.as_str()
    } else {
        "anatomy_preview"
    };
    let origin = Vec3::from(position);
    if !origin.is_finite() || origin.abs().max_element() > 9990. {
        return Err(invalid("Invalid anatomy origin"));
    }
    Ok(id)
}

pub(super) fn publish_assets(
    engine: &mut Engine,
    assets: Vec<Asset>,
    position: [f32; 3],
) -> Result<()> {
    publish_tinted(engine, assets, position, [0.89, 0.76, 0.57])
}

pub(super) fn publish_tinted(
    engine: &mut Engine,
    assets: Vec<Asset>,
    position: [f32; 3],
    tint: [f32; 3],
) -> Result<()> {
    let mut edits = Vec::new();
    let parent = assets[0].id.clone();
    for (index, asset) in assets.into_iter().enumerate() {
        let doc = &engine.scene.meshes;
        if doc.assets.iter().any(|a| a.id == asset.id)
            || doc.instances.iter().any(|i| i.id == asset.id)
        {
            return Err(invalid(format!(
                "Asset or instance already exists: {}",
                asset.id
            )));
        }
        let instance = Instance {
            id: asset.id.clone(),
            asset: asset.id.clone(),
            position: if index == 0 { position } else { [0.; 3] },
            rotation: Quat::IDENTITY.into(),
            scale: 1.,
            color: if index == 0 && asset.material.procedural.is_none() {
                tint
            } else {
                [1.; 3]
            },
            attachment: (index != 0).then(|| meshes::Attachment {
                parent: parent.clone(),
                bone: None,
            }),
            playback: asset.clips.first().map(|clip| Playback {
                clip: clip.id.clone(),
                offset_ticks: 0,
                looping: false,
            }),
        };
        edits.push(SceneEdit::Mesh {
            edit: Edit::PutAsset { asset },
        });
        edits.push(SceneEdit::Mesh {
            edit: Edit::PutInstance { instance },
        });
    }
    engine.apply_edits(edits.into_iter())
}

impl Body {
    pub(super) fn asset(
        self,
        id: &str,
        scale: f32,
        frames: &[motion::Frame],
        clip_name: &str,
    ) -> Result<Asset> {
        if self.pivots.len() > meshes::MAX_BONES {
            return Err(invalid("Anatomy exceeds renderer joint capacity"));
        }
        let bones: Vec<_> = self
            .pivots
            .iter()
            .map(|j| Bone {
                name: j.name.clone(),
                parent: j.parent.map(|i| i as u8),
                translation: ((j.p - j.parent.map_or(Vec3::ZERO, |i| self.at(i))) * scale).into(),
                rotation: Quat::IDENTITY.into(),
            })
            .collect();
        let mut clips = vec![];
        if let Some(first) = frames.first() {
            let mut tracks = vec![];
            for i in std::iter::once(0).chain(first.rotations.iter().map(|(i, _)| *i)) {
                let keys = frames
                    .iter()
                    .enumerate()
                    .map(|(tick, f)| {
                        let delta = if i == 0 {
                            f.displacement * scale
                        } else {
                            Vec3::ZERO
                        };
                        let q = f
                            .rotations
                            .iter()
                            .find(|(j, _)| *j == i)
                            .map_or(Quat::IDENTITY, |(_, q)| *q);
                        Keyframe {
                            tick: tick as u32,
                            translation: (Vec3::from(bones[i].translation) + delta).into(),
                            rotation: q.normalize().into(),
                        }
                    })
                    .collect();
                tracks.push(Track {
                    bone: i as u8,
                    keys,
                });
            }
            clips.push(Arc::new(Clip {
                id: clip_name.into(),
                duration_ticks: frames.len() as u32 - 1,
                tracks,
            }));
        }
        let geometry = Geometry {
            positions: self
                .shape
                .positions
                .into_iter()
                .map(|p| (Vec3::from(p) * scale).into())
                .collect(),
            triangles: self.shape.triangles,
            material_coordinates: None,
            material_edge: None,
        };
        let weights = self
            .shape
            .owners
            .into_iter()
            .map(|j| Weight {
                joints: [j as u8, 0, 0, 0],
                weights: [1., 0., 0., 0.],
                extra: None,
            })
            .collect();
        let asset = Asset {
            id: id.into(),
            geometry: Arc::new(geometry),
            shading: Shading::Smooth,
            rig: Some(Arc::new(Rig { bones, weights })),
            material: Default::default(),
            clips,
        };
        asset.validate()?;
        Ok(asset)
    }
}
