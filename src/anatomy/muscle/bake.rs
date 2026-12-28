//! Compact deformation bake. Three control points per elliptical section
//! span every position on that section, including simultaneous translation,
//! rotation and non-uniform radial change.
mod bust;
mod envelope;
mod pelvis;
mod tissues;
use super::sections::{N, Ring, Shape};
use super::*;
use crate::{
    engine::Engine,
    extensions::{self, CommandKind},
    materials::{Material, recipe as surface},
    meshes::{Asset, Bone, Clip, Geometry, Keyframe, MAX_BONES, Rig, Shading, Track, Weight},
};
use bust::Bust;
use pelvis::AdultPelvis;
use serde_json::{Value, json};
use std::{f32::consts::TAU, sync::Arc};

#[derive(Clone, Copy, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
enum AdultAnatomy {
    Penile,
    Vulvar,
}

// Alternating signs on a lattice face would give one dual edge four
// incident triangles. Move the nearer positive corner across zero.
// This fills subcell gaps in tissues and releases subcell contacts in
// the positive-inside envelope. Each pass can only remove positive nodes.
fn resolve_checkerboards(
    d: &mut [f32],
    nx: usize,
    ny: usize,
    cell: f32,
    protected: impl Fn(usize) -> bool,
) -> Result<()> {
    let plane = nx * ny;
    let mut changed = true;
    for _ in 0..12 {
        changed = false;
        for i in plane + nx + 1..d.len() - plane - nx - 1 {
            if d[i] > 0. {
                continue;
            }
            for (a, b) in [(1, nx), (nx, plane), (plane, 1)] {
                for step in [i + a, i - a] {
                    if d[step] > 0. && d[i + b] > 0. && d[step + b] <= 0. {
                        let (near, far) = if d[step] < d[i + b] {
                            (step, i + b)
                        } else {
                            (i + b, step)
                        };
                        let k = if protected(near) { far } else { near };
                        if protected(k) {
                            return Err(invalid("Ambiguous medial contact on anatomy lattice"));
                        }
                        d[k] = -0.05 * cell;
                        changed = true;
                    }
                }
            }
        }
        if !changed {
            break;
        }
    }
    if changed {
        return Err(invalid("Ambiguous anatomy lattice"));
    }
    Ok(())
}

pub(crate) struct Tool;

/// Each bundle corresponds to one edit, bind shape and sequence of posed shapes.
#[derive(Clone, Copy)]
struct Dissection<'a> {
    atlas: &'a [Bundle],
    studies: &'a [(Edit, Shape, Vec<Shape>)],
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Input {
    /// A humanoid recipe from anatomy.templates, version 1.
    recipe: Recipe,
    #[serde(default)]
    settings: Settings,
    /// Replace the dissection with a continuous full-body tissue study.
    envelope: Option<envelope::Envelope>,
    /// Evaluate a posed volume up to the selected tissue layer, without skin.
    tissues: Option<tissues::Tissues>,
    /// Publish just the muscle rigs, without visible skeletal geometry.
    #[serde(default)]
    muscles_only: bool,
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

const CLIP: &str = "muscle_pose";

impl CommandKind for Tool {
    fn description(&self) -> &str {
        "Compile upper-body or full_body muscles from a humanoid anatomy.templates recipe. Omit publish to discover ids. Set settings.pose and optionally animate_to. Use pose.hand for pinch, opposition, finger_curl, spread, wrist_flex and deviation. Use tissues for a static posed interstitial, fascia, adipose or skin study (replace envelope with a tissue_presets entry from anatomy.templates). Set tissues.layer to skin for a fitted surface over superficial adipose with optional tissues.skin controls (thickness_mm, tension, regional_contrast). Use tissues.body_fat_percent for mass-based distribution instead of deep_mm and superficial_mm. Use tissues.maps for regional fascia, deep and superficial deposition and local pads. Optional tissues.bust defines chest projection, breadth and drop. For adult fitting studies opt in with tissues.adult_pelvis.anatomy (penile or vulvar) independently of physique. Both tissues and envelope accept adult_pelvis with an optional matching penile or vulvar shape object. Omit adult_pelvis for a neutral surface. Set muscles_only to omit bones or envelope for a continuous bilateral surface. Use detailed for measurements, settings.contact for neighbouring tissues, bone_contact for skeletal support, tendon_glide for routing and section_bundles for cross sections."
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
        body.refine_girdle(&input.recipe);
        let settings = &input.settings;
        let scale = input.recipe.scale_m;
        let mut atlas = body.atlas(settings.side, &input.recipe, settings.full_body);
        if settings.full_body {
            body.extend_atlas(&mut atlas, settings, &input.recipe);
            for bundle in &mut atlas {
                if matches!(
                    bundle.id.rsplit_once('_').map(|v| v.0),
                    Some(
                        "sternocleidomastoid"
                            | "splenius_capitis"
                            | "levator_scapulae"
                            | "trap_upper"
                    )
                ) {
                    bundle.zone = "neck";
                }
            }
        }
        settings.validate(&atlas)?;
        let dissection = input.envelope.is_none() && input.tissues.is_none();
        if !dissection {
            if input.muscles_only || (input.envelope.is_some() && input.tissues.is_some()) {
                return Err(invalid(
                    "Choose only one of muscles_only, envelope or tissues",
                ));
            }
            if !settings.full_body
                || !matches!(settings.side, Side::Both)
                || !settings.only.is_empty()
                || input.recipe.wings.is_some()
                || input.recipe.tail.is_some()
            {
                return Err(invalid(
                    "Tissue requires the complete bilateral full_body atlas without appendages",
                ));
            }
            if let Some(env) = &input.envelope {
                env.validate(&atlas)?;
            }
            if let Some(t) = &input.tissues {
                if settings.animate_to.is_some() {
                    return Err(invalid(
                        "Tissue studies are static. Rebuild for each settings.pose",
                    ));
                }
                t.validate(&atlas)?;
            }
        }
        atlas.retain(|b| settings.only.is_empty() || settings.only.contains(&b.id));
        if input
            .section_bundles
            .iter()
            .any(|id| !atlas.iter().any(|b| &b.id == id))
        {
            return Err(invalid("Unknown or excluded section bundle"));
        }
        body.fit_arm_bellies(&mut atlas, settings);
        for bundle in &mut atlas {
            bundle.customize(settings, &input.recipe);
        }
        body.fit_trunk_atlas(&input.recipe, &mut atlas);
        let rest = body.pose_sample(Pose::default(), settings);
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
                body.pose_sample(pose, settings)
            })
            .collect();

        // All anatomical neighbours must be available together before
        // the renderer partitions the atlas into independent rigs.
        let mut studies = Vec::with_capacity(atlas.len());
        for bundle in &atlas {
            let edit = bundle.resolved_edit(settings);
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
        // Pack largest first. Account for the exact number of shared joint
        // carriers, rather than reserving four fresh carriers for every slip.
        let mut order: Vec<_> = (0..atlas.len()).collect();
        let cost = |b: &Bundle| {
            if !b.route.is_empty() {
                N
            } else if b.auxiliary {
                3 * N.div_ceil(2)
            } else {
                3 * N
            }
        };
        order.sort_by_key(|&i| std::cmp::Reverse(cost(&atlas[i])));
        let mut rigid_radii = vec![];
        let mut groups: Vec<Vec<usize>> = vec![];
        let mut usage: Vec<(usize, BTreeSet<Joint>)> = vec![];
        for i in order {
            let b = &atlas[i];
            let extra = cost(b);
            let mut carriers = BTreeSet::new();
            if !b.route.is_empty() {
                carriers.insert(b.path[0].joint);
            } else if settings.full_body {
                carriers.extend(b.path.map(|a| a.joint));
            }
            let batch = usage
                .iter()
                .position(|(used, joints)| {
                    // Keep digital runs together in the frame of their wrist.
                    (b.route.is_empty() || joints.contains(&b.path[0].joint))
                        && used + extra + joints.union(&carriers).count() <= MAX_BONES
                })
                .unwrap_or_else(|| {
                    groups.push(vec![]);
                    usage.push(Default::default());
                    usage.len() - 1
                });
            usage[batch].0 += extra;
            usage[batch].1.extend(carriers);
            groups[batch].push(i);
        }
        for (batch, group) in groups.iter().enumerate() {
            let name = if batch == 0 && input.muscles_only {
                id.to_owned()
            } else {
                format!("{id}_m{batch:02}")
            };
            let mut mesh = Batch {
                compact: settings.full_body,
                ..Default::default()
            };
            for &index in group {
                let bundle = &atlas[index];
                let (edit, bind, poses) = &studies[index];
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
                        "asset":if !dissection{id}else{name.as_str()},"origin":anchor(bundle.path[0]),"insertion":anchor(bundle.path[3]),
                        "bind":measures(bind),"start":measures(&poses[0]),
                        "peak":measures(&poses[peak])}));
                }
                if dissection {
                    mesh.add(bundle, edit, bind, poses, scale, step, &samples);
                }
            }
            if dissection {
                rigid_radii.push(std::mem::take(&mut mesh.rigid_radii));
                parts.push(mesh.asset(name, material.clone(), duration as u32)?);
            }
        }
        let joints = body.pivots.len();
        let dissection = Dissection {
            atlas: &atlas,
            studies: &studies,
        };
        let mut tissue_report = None;
        if let Some(t) = &input.tissues {
            let (asset, info) = t.compile(&body, &input, dissection, &samples[0], id)?;
            tissue_report = Some(info);
            parts.push(asset);
        } else if let Some(env) = &input.envelope {
            parts.push(envelope::compile(
                &body, &input, dissection, &samples, step, env, id,
            )?);
        } else if !input.muscles_only {
            let mut frames = samples.into_iter().map(|s| s.frame).collect::<Vec<_>>();
            if settings.full_body {
                let active: BTreeSet<_> = frames
                    .iter()
                    .flat_map(|f| f.rotations.iter())
                    .filter(|(_, q)| *q != Quat::IDENTITY)
                    .map(|&(j, _)| j)
                    .collect();
                for frame in &mut frames {
                    frame.rotations.retain(|(j, _)| active.contains(j));
                }
            }
            let skeleton = body.asset(id, scale, &frames, CLIP)?;
            parts.insert(0, skeleton);
        }
        let mut report = json!({"recipe":input.recipe,"settings":settings,"duration_ticks":duration,
            "muscles_only":input.muscles_only,"joints":joints,"bundles":atlas.iter().map(|b|&b.id).collect::<Vec<_>>(),
            "assets":parts.iter().map(|a|&a.id).collect::<Vec<_>>(),
            "vertices":parts.iter().map(|a|a.geometry.positions.len()).sum::<usize>(),
            "triangles":parts.iter().map(|a|a.geometry.triangles.len()).sum::<usize>(),
            "position":input.position,"published":input.publish.is_some()});
        if let Some(env) = &input.envelope {
            report["envelope"] = json!(env);
            report["bind_outlines_m"] =
                envelope::measure::outlines(&parts[0].geometry, &input.recipe);
        }
        if let Some(info) = tissue_report {
            report["tissues"] = info;
            report["duration_ticks"] = json!(0);
        }
        if settings.full_body && parts.len() > 1 && duration > 1 {
            report["control_tolerance_mm"] = json!(compact_clips(
                &mut parts,
                usize::from(!input.muscles_only),
                &rigid_radii
            )?);
        }
        report["animation_keys"] = json!(key_count(&parts));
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
            if let Some(t) = &input.tissues {
                adapter::publish_tinted(engine, parts, input.position, t.color())?;
            } else {
                adapter::publish_assets(engine, parts, input.position)?;
            }
            report["id"] = json!(id);
        }
        report["revision"] = json!(engine.revision);
        Ok(report)
    }
}

#[derive(Default)]
struct Batch {
    compact: bool,
    carriers: BTreeMap<Joint, u8>,
    rigid_radii: BTreeMap<u8, f32>,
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
    // Share a moving coordinate system between rings attached to the
    // same joint. Only residual deformation needs local translation keys.
    fn carrier(&mut self, j: Joint, samples: &[Sample], scale: f32) -> u8 {
        if let Some(&bone) = self.carriers.get(&j) {
            return bone;
        }
        let bone = self.bones.len() as u8;
        self.bones.push(Bone {
            name: format!("carrier_{j}"),
            parent: None,
            translation: [0.; 3],
            rotation: Quat::IDENTITY.into(),
        });
        let mut keys: Vec<_> = samples
            .iter()
            .enumerate()
            .map(|(tick, s)| {
                let xf = s.xf[j];
                Keyframe {
                    tick: tick as u32,
                    translation: (xf.w_axis.truncate() * scale).into(),
                    rotation: Quat::from_mat4(&xf).normalize().into(),
                }
            })
            .collect();
        if keys
            .iter()
            .all(|k| k.translation == keys[0].translation && k.rotation == keys[0].rotation)
        {
            keys.truncate(1);
        }
        self.tracks.push(Track { bone, keys });
        self.carriers.insert(j, bone);
        bone
    }

    #[allow(clippy::too_many_arguments)]
    fn add(
        &mut self,
        b: &Bundle,
        edit: &Edit,
        bind: &Shape,
        poses: &[Shape],
        scale: f32,
        step: usize,
        samples: &[Sample],
    ) {
        let start = self.vertices.len() as u32;
        let sides = SIDES as u32;
        let slope = edit
            .fibre_degrees
            .unwrap_or(match b.form {
                Form::Parallel if b.interspace.is_some() => 32.,
                Form::Pennate => 16.,
                Form::Convergent => 7.,
                _ => 0.,
            })
            .to_radians()
            .tan()
            * b.side;
        let stride = if b.auxiliary { 2 } else { 1 };
        for i in (0..N).step_by(stride) {
            let r = bind.rings[i];
            let t = b.station(i);
            let joint = b.path[match i {
                0 => 0,
                i if i == N - 1 => 3,
                i if i <= N / 2 => 1,
                _ => 2,
            }]
            .joint;
            let guided = !b.route.is_empty();
            let joint = if guided { b.path[0].joint } else { joint };
            let parent = self.compact.then(|| self.carrier(joint, samples, scale));
            let first = self.bones.len() as u8;
            if guided {
                // A rigid transverse section needs one frame, not three
                // independent control points. The centre travels with its guide.
                let frame = |r: Ring| {
                    let x = r.u.normalize();
                    let z = x.cross(r.v).normalize();
                    Quat::from_mat3(&glam::Mat3::from_cols(x, z.cross(x), z)).normalize()
                };
                self.rigid_radii
                    .insert(first, scale * r.u.length().max(r.v.length()));
                let inverse = frame(r).conjugate();
                self.bones.push(Bone {
                    name: format!("{}_{}", b.id, i),
                    parent,
                    translation: (r.centre * scale).into(),
                    rotation: Quat::IDENTITY.into(),
                });
                let cadence = if i == 0 || i == N - 1 { 1 } else { step };
                let mut keys: Vec<_> = poses
                    .iter()
                    .enumerate()
                    .step_by(cadence)
                    .map(|(tick, p)| {
                        let ring = p.rings[i];
                        let xf = samples[tick].xf[joint];
                        let local = Quat::from_mat4(&xf).normalize().conjugate();
                        Keyframe {
                            tick: tick as u32,
                            translation: (local * (ring.centre - xf.w_axis.truncate()) * scale)
                                .into(),
                            rotation: (local * frame(ring) * inverse).normalize().into(),
                        }
                    })
                    .collect();
                if keys
                    .iter()
                    .all(|k| k.translation == keys[0].translation && k.rotation == keys[0].rotation)
                {
                    keys.truncate(1);
                }
                self.tracks.push(Track { bone: first, keys });
            } else {
                for k in 0..3 {
                    let bone = self.bones.len() as u8;
                    self.bones.push(Bone {
                        name: format!("{}_{}_{}", b.id, i, k),
                        parent,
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
                            translation: {
                                let v = control(p.rings[i], k);
                                let local = if parent.is_some() {
                                    let xf = samples[tick].xf[joint];
                                    glam::Mat3::from_mat4(xf).transpose()
                                        * (v - xf.w_axis.truncate())
                                } else {
                                    v
                                };
                                (local * scale).into()
                            },
                            rotation: Quat::IDENTITY.into(),
                        })
                        .collect();
                    // A single constant key suffices for stationary controls.
                    if keys.iter().all(|key| {
                        key.translation == keys[0].translation
                            || (self.compact
                                && Vec3::from(key.translation)
                                    .distance_squared(keys[0].translation.into())
                                    < 1e-12)
                    }) {
                        keys.truncate(1);
                    }
                    self.tracks.push(Track { bone, keys });
                }
            }
            let [a, d] = b.tendons;
            let v = if matches!(b.form, Form::Segmented) {
                // Map each contractile span to a complete tendon-to-tendon chart.
                [0.035, 0.245, 0.5, 0.755, 0.965, 0.755, 0.5, 0.245][i % 8]
            } else if matches!(b.form, Form::Tendon) {
                0.04 + 0.065 * t
            } else if t < a {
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
                // Allocate more of the periodic chart to the broad face of
                // a flat sheet. The derivative stays positive around the ring.
                let flatness = ((r.u.length() / r.v.length() - 1.) * 0.16).clamp(0., 0.40);
                let phase = angle - flatness * 2. * sin * cos;
                let fibre = phase + slope * (t - 0.5) * bind.length / (b.radii[0] + b.radii[1]);
                let (s, c) = fibre.sin_cos();
                let idx = self.vertices.len() as u32;
                self.vertices.push((p * scale).into());
                self.coords.push([s, v, c]);
                // Barycentric coordinates of the ring vertex. A rigid
                // translation of each control reproduces the posed ellipse.
                let bary = |k: f32| (1. + 2. / 2.02 * (angle - TAU * k / 3.).cos()) / 3.;
                self.weights.push(Weight {
                    joints: if guided {
                        [first, 0, 0, 0]
                    } else {
                        [first, first + 1, first + 2, 0]
                    },
                    weights: if guided {
                        [1., 0., 0., 0.]
                    } else {
                        [bary(0.), bary(1.), bary(2.), 0.]
                    },
                    extra: None,
                });
                if i != 0 {
                    let next = start + (i / stride) as u32 * sides + (j as u32 + 1) % sides;
                    self.triangles
                        .extend([[idx - sides, next - sides, idx], [idx, next - sides, next]]);
                }
            }
        }
        let end = start + ((N - 1) / stride) as u32 * sides;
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
        base: sample([0.32, 0.046, 0.036, 0.51], 0.27),
        layers: vec![
            Layer {
                field: Field::Noise,
                frequency: [30, 3],
                octaves: 2,
                seed: 49,
                target: sample([0.76, 0.156, 0.101, 0.43], 0.76),
                ..Default::default()
            },
            Layer {
                field: Field::Waves,
                frequency: [30, 1],
                octaves: 1,
                strength: 0.24,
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

// Keep the peak and return keys exact. Bound interpolation error at every
// original sample in asset metres, including the one-tick attachments.
fn reduce_ring(
    input: &[Track],
    output: &mut [Track],
    duration: u32,
    attachment: f32,
    interior: f32,
    radius: f32,
) {
    // All three controls use the same retained times. This preserves the
    // centroid of a rotating attachment in its carrier frame between keys.
    let keys = &input.iter().max_by_key(|t| t.keys.len()).unwrap().keys;
    let n = keys.len();
    if n <= 2 {
        return;
    }
    let limit = if n == duration as usize + 1 {
        attachment
    } else {
        interior
    };
    let mid = n / 2;
    let mut keep = vec![false; n];
    let mut stack = vec![(0, mid), (mid, n - 1)];
    while let Some((a, b)) = stack.pop() {
        keep[a] = true;
        keep[b] = true;
        let mut max = (limit * 0.001).powi(2);
        let mut split = None;
        for track in input.iter().filter(|t| t.keys.len() == n) {
            let p = |i: usize| Vec3::from(track.keys[i].translation);
            for i in a + 1..b {
                let t = (keys[i].tick - keys[a].tick) as f32 / (keys[b].tick - keys[a].tick) as f32;
                let mut error = p(a).lerp(p(b), t).distance_squared(p(i));
                if radius > 0. {
                    // The chord swept by the outermost point bounds rotational
                    // error across the entire rigid section, in asset metres.
                    let q = |k: usize| Quat::from_array(track.keys[k].rotation).normalize();
                    let dot = q(a).slerp(q(b), t).dot(q(i));
                    let chord = 2. * radius * (1. - dot * dot).max(0.).sqrt();
                    error = (error.sqrt() + chord).powi(2);
                }
                if error > max {
                    max = error;
                    split = Some(i);
                }
            }
        }
        if let Some(k) = split {
            stack.extend([(a, k), (k, b)]);
        }
    }
    for (track, src) in output.iter_mut().zip(input) {
        if src.keys.len() == n {
            track.keys = src
                .keys
                .iter()
                .zip(&keep)
                .filter(|(_, on)| **on)
                .map(|(k, _)| k.clone())
                .collect();
        }
    }
}

fn key_count(parts: &[Asset]) -> usize {
    parts
        .iter()
        .flat_map(|a| &a.clips)
        .flat_map(|c| &c.tracks)
        .map(|t| t.keys.len())
        .sum()
}

// Work against the original control samples for every candidate, so errors
// never accumulate. Do not resample the skeleton or parent rotations.
fn compact_clips(
    parts: &mut [Asset],
    first: usize,
    rigid_radii: &[BTreeMap<u8, f32>],
) -> Result<Value> {
    let original: Vec<_> = parts
        .iter()
        .skip(first)
        .map(|p| p.clips[0].clone())
        .collect();
    for factor in [1., 1.5, 2., 3., 4., 6.] {
        let attachment = 0.12 * factor;
        let interior = 0.38 * factor;
        for ((p, source), radii) in parts.iter_mut().skip(first).zip(&original).zip(rigid_radii) {
            let clip = Arc::make_mut(&mut p.clips[0]);
            let bones = &p.rig.as_ref().unwrap().bones;
            let mut i = 0;
            while i < source.tracks.len() {
                if bones[source.tracks[i].bone as usize].parent.is_none() {
                    i += 1;
                    continue;
                }
                let radius = radii.get(&source.tracks[i].bone);
                let n = if radius.is_some() { 1 } else { 3 };
                reduce_ring(
                    &source.tracks[i..i + n],
                    &mut clip.tracks[i..i + n],
                    source.duration_ticks,
                    attachment,
                    interior,
                    radius.copied().unwrap_or(0.),
                );
                i += n;
            }
        }
        if key_count(parts) <= crate::meshes::MAX_KEYS {
            return Ok(json!({"attachments":attachment,"interior":interior}));
        }
    }
    Err(invalid(
        "Full-body motion exceeds the clip budget. Isolate a side or reduce combined motion",
    ))
}
