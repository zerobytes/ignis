//! Compact deformation bake. Three control points per elliptical section
//! span every position on that section, including simultaneous translation,
//! rotation and non-uniform radial change.
use super::sections::{N, Ring, Shape};
use super::*;
use crate::{
    engine::Engine,
    extensions::{self, CommandKind},
    materials::{Material, recipe as surface},
    meshes::{Asset, Bone, Clip, Geometry, Keyframe, MAX_BONES, Rig, Shading, Track, Weight},
};
use serde_json::{Value, json};
use std::{f32::consts::TAU, sync::Arc};

pub(crate) struct Tool;

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Input {
    /// A humanoid recipe from anatomy.templates, version 1.
    recipe: Recipe,
    #[serde(default)]
    settings: Settings,
    #[serde(default)]
    position: [f32; 3],
    /// Include bind anchors, lengths, peak section areas and volume estimates.
    #[serde(default)]
    detailed: bool,
    /// Bundle names for section geometry at the start and peak, in asset metres.
    #[serde(default)]
    section_bundles: BTreeSet<String>,
    /// Omit to inspect without editing. Use a new id up to 60 characters.
    publish: Option<adapter::Publish>,
}

// Keep the two attachments synchronized with the skeleton at every
// tick. Interior keys share a coarser cadence that includes the peak.
// Contact can animate previously stationary sections. Six ticks keeps
// even 76 fully moving bundles within the native document key budget.
const CONTACT_STEP: usize = 6;
const STEP: usize = 5;
const SIDES: usize = 24;
const PER_ASSET: usize = MAX_BONES / (3 * N);
const CLIP: &str = "muscle_pose";

impl CommandKind for Tool {
    fn description(&self) -> &str {
        "Compile torso and arm muscles from a humanoid anatomy.templates recipe. Omit publish to discover ids. Set settings.pose and optionally animate_to. Use detailed for measurements, settings.contact for neighbouring tissues, bone_contact for skeletal support, tendon_glide for routing and section_bundles for cross sections."
    }
    fn schema(&self) -> Value {
        extensions::schema_of::<Input>()
    }
    fn execute(&self, engine: &mut Engine, params: &Value) -> Result<Value> {
        let input: Input = extensions::parse(params, "anatomy.muscles")?;
        let id = adapter::prepare(engine, &input.publish, input.position)?;
        if id.len() > 60 {
            return Err(invalid("Muscle study id exceeds 60 bytes"));
        }
        if input.recipe.plan != Plan::Humanoid {
            return Err(invalid("The current muscle atlas requires a humanoid"));
        }
        let mut body = Body::build(&input.recipe)?;
        body.refine_girdle(input.recipe.bone_girth);
        let settings = &input.settings;
        let scale = input.recipe.scale_m;
        let mut atlas = body.atlas(settings.side, input.recipe.skull_scale);
        settings.validate(&atlas)?;
        atlas.retain(|b| settings.only.is_empty() || settings.only.contains(&b.id));
        if input
            .section_bundles
            .iter()
            .any(|id| !atlas.iter().any(|b| &b.id == id))
        {
            return Err(invalid("Unknown or excluded section bundle"));
        }
        for bundle in &mut atlas {
            bundle.customize(settings, scale);
        }
        let rest = body.pose_sample(Pose::default(), settings.side);
        let duration = if settings.animate_to.is_some() {
            120
        } else {
            1
        };
        let samples: Vec<_> = (0..=duration)
            .map(|tick| {
                let t = 0.5 - 0.5 * (TAU * tick as f32 / duration as f32).cos();
                let pose = settings
                    .pose
                    .blend(settings.animate_to.unwrap_or(settings.pose), t);
                body.pose_sample(pose, settings.side)
            })
            .collect();

        // All anatomical neighbours must be available together before
        // the renderer partitions the atlas into independent rigs.
        let mut studies = Vec::with_capacity(atlas.len());
        for bundle in &atlas {
            let edit = settings.edits.get(&bundle.id).cloned().unwrap_or_default();
            let bind = bundle.sections(&rest, None, &edit)?;
            let poses = samples
                .iter()
                .map(|s| bundle.sections(s, Some(&bind), &edit))
                .collect::<Result<Vec<_>>>()?;
            studies.push((edit, bind, poses));
        }
        let mut contacts = json!({});
        let step = if settings.coupled() {
            for (tick, sample) in samples.iter().enumerate().step_by(CONTACT_STEP) {
                let mut pose: Vec<_> = studies
                    .iter()
                    .map(|(_, _, poses)| poses[tick].clone())
                    .collect();
                let summarize = tick == 0 || tick == duration / 2;
                let summary =
                    contact::solve(&body, sample, &atlas, settings, scale, &mut pose, summarize)?;
                if summarize {
                    contacts[if tick == 0 { "start" } else { "peak" }] = summary;
                }
                for ((_, _, poses), shape) in studies.iter_mut().zip(pose) {
                    poses[tick] = shape;
                }
            }
            CONTACT_STEP
        } else {
            STEP
        };
        let mut sections = json!({});
        let mut parts = vec![];
        let mut stats = vec![];
        let material = tissue()?;
        for (batch, group) in atlas.chunks(PER_ASSET).enumerate() {
            let name = format!("{id}_m{batch:02}");
            let mut mesh = Batch::default();
            for (offset, bundle) in group.iter().enumerate() {
                let (edit, bind, poses) = &studies[batch * PER_ASSET + offset];
                let peak = if duration == 1 { 0 } else { duration / 2 };
                if input.section_bundles.contains(&bundle.id) {
                    let data = |shape: &Shape| {
                        shape
                            .rings
                            .map(|r| json!({"center":r.centre*scale,"u":r.u*scale,"v":r.v*scale}))
                    };
                    sections[&bundle.id] =
                        json!({"start":data(&poses[0]),"peak":data(&poses[peak])});
                }
                if input.detailed {
                    let anchor = |point: Anchor| {
                        json!({"joint":body.pivots[point.joint].name,
                        "bind_m":point.p*scale,
                        "local_m":(point.p-body.at(point.joint))*scale})
                    };
                    let measures = |shape: &Shape| {
                        json!({"length_mm":shape.length*scale*1000.,
                        "origin_m":shape.rings[0].centre*scale,
                        "insertion_m":shape.rings[N-1].centre*scale,
                        "max_section_center_m":shape.rings[shape.belly].centre*scale,
                        "section_cm2":shape.peak_area*scale.powi(2)*1e4,
                        "volume_cm3":shape.volume*scale.powi(3)*1e6})
                    };
                    stats.push(json!({"id":bundle.id,"region":bundle.zone,"form":bundle.form,
                        "asset":name,"origin":anchor(bundle.path[0]),"insertion":anchor(bundle.path[3]),
                        "bind":measures(bind),"start":measures(&poses[0]),
                        "peak":measures(&poses[peak])}));
                }
                mesh.add(bundle, edit, bind, poses, scale, step);
            }
            parts.push(mesh.asset(name, material.clone(), duration as u32)?);
        }
        let joints = body.pivots.len();
        let frames = samples.into_iter().map(|s| s.frame).collect::<Vec<_>>();
        let skeleton = body.asset(id, scale, &frames, CLIP)?;
        parts.insert(0, skeleton);
        let mut report = json!({"recipe":input.recipe,"settings":settings,"duration_ticks":duration,
            "joints":joints,"bundles":atlas.iter().map(|b|&b.id).collect::<Vec<_>>(),
            "assets":parts.iter().map(|a|&a.id).collect::<Vec<_>>(),
            "vertices":parts.iter().map(|a|a.geometry.positions.len()).sum::<usize>(),
            "triangles":parts.iter().map(|a|a.geometry.triangles.len()).sum::<usize>(),
            "position":input.position,"published":input.publish.is_some()});
        if settings.coupled() {
            report["contact_scores"] = contacts;
        }
        if !input.section_bundles.is_empty() {
            report["sections"] = sections;
        }
        if input.detailed {
            report["measurements"] = Value::Array(stats);
        }
        if input.publish.is_some() {
            adapter::publish_assets(engine, parts, input.position)?;
            report["id"] = json!(id);
        }
        report["revision"] = json!(engine.revision);
        Ok(report)
    }
}

#[derive(Default)]
struct Batch {
    vertices: Vec<[f32; 3]>,
    coords: Vec<[f32; 3]>,
    triangles: Vec<[u32; 3]>,
    bones: Vec<Bone>,
    weights: Vec<Weight>,
    tracks: Vec<Track>,
}

fn control(r: Ring, k: usize) -> Vec3 {
    let (sin, cos) = (TAU * k as f32 / 3.).sin_cos();
    // Equilateral triangle just outside the parametric unit circle.
    r.centre + (r.u * cos + r.v * sin) * 2.02
}

impl Batch {
    fn add(
        &mut self,
        b: &Bundle,
        edit: &Edit,
        bind: &Shape,
        poses: &[Shape],
        scale: f32,
        step: usize,
    ) {
        let start = self.vertices.len() as u32;
        let sides = SIDES as u32;
        let slope = edit
            .fibre_degrees
            .unwrap_or(match b.form {
                Form::Pennate => 16.,
                Form::Convergent => 7.,
                _ => 0.,
            })
            .to_radians()
            .tan()
            * b.side;
        for i in 0..N {
            let r = bind.rings[i];
            let t = i as f32 / (N - 1) as f32;
            let first = self.bones.len() as u8;
            for k in 0..3 {
                let bone = self.bones.len() as u8;
                self.bones.push(Bone {
                    name: format!("{}_{}_{}", b.id, i, k),
                    parent: None,
                    translation: (control(r, k) * scale).into(),
                    rotation: Quat::IDENTITY.into(),
                });
                let cadence = if i == 0 || i == N - 1 { 1 } else { step };
                let mut keys: Vec<_> = poses
                    .iter()
                    .enumerate()
                    .step_by(cadence)
                    .map(|(tick, p)| Keyframe {
                        tick: tick as u32,
                        translation: (control(p.rings[i], k) * scale).into(),
                        rotation: Quat::IDENTITY.into(),
                    })
                    .collect();
                // A single constant key suffices for stationary controls.
                if keys
                    .iter()
                    .all(|key| key.translation == keys[0].translation)
                {
                    keys.truncate(1);
                }
                self.tracks.push(Track { bone, keys });
            }
            let [a, d] = b.tendons;
            let v = if t < a {
                0.13 * t / a
            } else if t > 1. - d {
                1. - 0.13 * (1. - t) / d
            } else {
                0.13 + 0.74 * (t - a) / (1. - a - d)
            };
            for j in 0..SIDES {
                let angle = TAU * j as f32 / SIDES as f32;
                let (sin, cos) = angle.sin_cos();
                let p = r.centre + r.u * cos + r.v * sin;
                let fibre = angle + slope * (t - 0.5) * bind.length / (b.radii[0] + b.radii[1]);
                let (s, c) = fibre.sin_cos();
                let idx = self.vertices.len() as u32;
                self.vertices.push((p * scale).into());
                self.coords.push([s, v, c]);
                // Barycentric coordinates of the ring vertex. A rigid
                // translation of each control reproduces the posed ellipse.
                let bary = |k: f32| (1. + 2. / 2.02 * (angle - TAU * k / 3.).cos()) / 3.;
                self.weights.push(Weight {
                    joints: [first, first + 1, first + 2, 0],
                    weights: [bary(0.), bary(1.), bary(2.), 0.],
                    extra: None,
                });
                if i != 0 {
                    let next = start + i as u32 * sides + (j as u32 + 1) % sides;
                    self.triangles
                        .extend([[idx - sides, next - sides, idx], [idx, next - sides, next]]);
                }
            }
        }
        let end = start + (N - 1) as u32 * sides;
        for j in 1..sides - 1 {
            self.triangles.extend([
                [start, start + j + 1, start + j],
                [end, end + j, end + j + 1],
            ]);
        }
    }

    fn asset(self, id: String, material: Material, duration_ticks: u32) -> Result<Asset> {
        let asset = Asset {
            id,
            geometry: Arc::new(Geometry {
                positions: self.vertices,
                triangles: self.triangles,
                material_coordinates: Some(self.coords),
                material_edge: None,
            }),
            material,
            shading: Shading::Smooth,
            rig: Some(Arc::new(Rig {
                bones: self.bones,
                weights: self.weights,
            })),
            clips: vec![Arc::new(Clip {
                id: CLIP.into(),
                duration_ticks,
                tracks: self.tracks,
            })],
        };
        asset.validate()?;
        Ok(asset)
    }
}

/// Longitudinal procedural fibres. Both ends of the periodic chart are
/// tendon. Bake the varying connective tissue fraction into the fixed tile.
fn tissue() -> Result<Material> {
    use surface::{Field, Layer, Mapping, Procedural, Recipe, Sample};
    let sample = |color_roughness, height| Sample {
        color_roughness,
        response: [0., height, 1., 1.],
        ..Default::default()
    };
    let recipe = Recipe {
        mapping: Mapping::Fiber { repeats: 1 },
        height_m: 0.00048,
        base: sample([0.29, 0.026, 0.029, 0.51], 0.27),
        layers: vec![
            Layer {
                field: Field::Noise,
                frequency: [26, 2],
                octaves: 2,
                seed: 49,
                target: sample([0.72, 0.123, 0.072, 0.43], 0.76),
                ..Default::default()
            },
            Layer {
                field: Field::Waves,
                frequency: [30, 1],
                octaves: 1,
                strength: 0.36,
                seed: 19,
                target: sample([0.19, 0.016, 0.018, 0.54], 0.12),
                ..Default::default()
            },
        ],
        ..Default::default()
    };
    let mut surface = Procedural::runtime(recipe).bake(64)?;
    let fixed = surface.fixed.as_mut().unwrap();
    let tile = Arc::make_mut(&mut fixed.samples);
    let n = fixed.resolution as usize;
    for (i, texel) in tile[..n * n].iter_mut().enumerate() {
        let v = ((i / n) as f32 + 0.5) / n as f32;
        let streak = texel.response[1];
        let mask = ((0.19 - v.min(1. - v) + 0.07 * (streak - 0.5)) / 0.128).clamp(0., 1.);
        let tint = sample([0.70, 0.556, 0.409, 0.40], 0.34 + 0.45 * streak);
        *texel = texel.mix(tint, mask * mask * (3. - 2. * mask));
    }
    let mut src = 0;
    let mut size = n;
    while size > 1 {
        let dst = src + size * size;
        for j in 0..size / 2 {
            for i in 0..size / 2 {
                let k = src + 2 * (i + j * size);
                let avg = |k: usize| tile[k].mix(tile[k + 1], 0.5);
                tile[dst + j * (size / 2) + i] = avg(k).mix(avg(k + size), 0.5);
            }
        }
        src = dst;
        size /= 2;
    }
    Ok(Material {
        procedural: Some(Arc::new(surface)),
        ..Default::default()
    })
}
