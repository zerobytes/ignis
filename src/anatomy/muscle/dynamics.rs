//! Opt-in, deterministic local mechanics with optional native clip publication.
mod contact;
mod pelvis;
mod press;
mod regions;
mod solid;
use super::*;
use crate::{
    engine::Engine,
    extensions::{self, CommandKind},
    meshes::{Asset, Bone, Clip, Geometry, Keyframe, Rig, Shading, Track, Weight},
};
use glam::DVec3 as V;
use serde_json::{Value, json};
use solid::{Domain, Solid};
use std::sync::Arc;

pub(in crate::anatomy) struct SoftTissue;

#[derive(Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum Source {
    /// Independent local fat/fascia or ear cartilage sample.
    Regional { region: regions::Region },
    /// Explicit adult local study. Vaginal and anal targets include both walls.
    AdultPelvis {
        target: pelvis::Target,
        /// Opposing wall contact. Defaults to true for channel samples.
        self_contact: Option<bool>,
        scale: Option<f64>,
    },
    /// Posed native atlas. Defaults to human_male and biceps_long_left.
    Muscle {
        recipe: Option<Box<Recipe>>,
        bundle: Option<String>,
        #[serde(default)]
        pose: Pose,
        #[serde(default)]
        build: Build,
    },
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Phase {
    #[schemars(range(min = 1, max = 480))]
    ticks: u32,
    /// Single point load at the sample probe, in the support frame.
    #[serde(default)]
    force_n: [f64; 3],
    /// Translational acceleration of the support frame.
    #[serde(default)]
    support_m_s2: [f64; 3],
    #[serde(default)]
    #[schemars(range(min = 0, max = 1))]
    activation: f64,
    /// Prescribed material pressure in kPa, adult samples only.
    #[serde(default)]
    #[schemars(range(min = 0, max = 20))]
    pressure_kpa: f64,
    /// Signed external force along the optional press, in newtons.
    #[serde(default)]
    drive_n: f64,
    /// Optional frictionless kinematic contact in local coordinates.
    sphere: Option<contact::Sphere>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Study {
    source: Source,
    /// Successive holds, 60 Hz, at most 480 ticks total.
    phases: Vec<Phase>,
    /// Default [0,-9.81,0]. Use [0,0,0] for isolated loading.
    gravity_m_s2: Option<[f64; 3]>,
    /// One moving sphere across all phases. Mutually exclusive with phase spheres.
    press: Option<press::Press>,
    /// Unit inward normal of an optional frictionless plane tangent to the rest sample.
    backing_normal: Option<[f64; 3]>,
    /// Extra edge resistance under compression. Zero keeps linear edges.
    #[serde(default)]
    #[schemars(range(min = 0, max = 30))]
    compression_gain: f64,
    /// Report sphere reaction averaged per playback tick for phases with a sphere.
    #[serde(default)]
    reaction_trace: bool,
    /// Publish the guided sphere as a second rigged asset with suffix _press.
    #[serde(default)]
    include_press: bool,
    /// Exponential velocity decay per second, default 16.
    damping: Option<f64>,
    #[serde(default)]
    position: [f32; 3],
    publish: Option<adapter::Publish>,
}

fn muscle(
    recipe: Option<Recipe>,
    bundle: Option<String>,
    pose: Pose,
    build: Build,
) -> Result<(Solid, String)> {
    let recipe = recipe.unwrap_or_else(|| {
        templates()
            .into_iter()
            .find(|(id, _)| *id == "human_male")
            .unwrap()
            .1
    });
    if recipe.plan != Plan::Humanoid {
        return Err(invalid("Muscle dynamics requires a humanoid"));
    }
    let id = bundle.unwrap_or_else(|| "biceps_long_left".into());
    let mut body = Body::build(&recipe)?;
    body.refine_girdle(recipe.bone_girth);
    let settings = Settings {
        pose,
        build,
        full_body: true,
        ..Default::default()
    };
    let mut atlas = body.atlas(settings.side, &recipe, true);
    body.extend_atlas(&mut atlas, &settings, &recipe);
    settings.validate(&atlas)?;
    let mut b = atlas
        .into_iter()
        .find(|b| b.id == id)
        .ok_or_else(|| invalid("Unknown muscle bundle"))?;
    b.customize(&settings, &recipe);
    let edit = b.resolved_edit(&settings);
    let bind = b.sections(&body.pose_sample(Pose::default(), &settings), None, &edit)?;
    let shape = b.sections(&body.pose_sample(pose, &settings), Some(&bind), &edit)?;
    let mut domain = Domain::default();
    for (s, r) in shape.rings.iter().enumerate() {
        let base = domain.points.len();
        let point = |p: Vec3| (p * recipe.scale_m).as_dvec3();
        domain.points.push(point(r.centre));
        for j in 0..8 {
            let (sin, cos) = (std::f32::consts::TAU * j as f32 / 8.).sin_cos();
            domain.points.push(point(r.centre + r.u * cos + r.v * sin));
            if s + 1 < sections::N {
                domain.prism([base, base + 1 + j, base + 1 + (j + 1) % 8], 9);
            }
        }
        if s == 0 || s + 1 == sections::N {
            domain.fixed.extend(base..base + 9);
        }
    }
    domain.probe = shape.belly.clamp(1, sections::N - 2) * 9 + 1;
    Ok((Solid::new(domain, 1050.)?, id))
}

impl CommandKind for SoftTissue {
    fn description(&self) -> &str {
        "Simulate a local tissue sample in a fixed pose. Report each phase and optionally publish a native motion clip. Use sphere for a fixed path or press and drive_n for force control, backing_normal for a support plane and compression_gain for progressive resistance. Use anatomy.muscles for bundle names. No clinical calibration."
    }
    fn schema(&self) -> Value {
        extensions::schema_of::<Study>()
    }
    fn execute(&self, engine: &mut Engine, params: &Value) -> Result<Value> {
        let input: Study = extensions::parse(params, "anatomy.soft_tissue")?;
        let id = adapter::prepare(engine, &input.publish, input.position)?;
        let gravity = V::from(input.gravity_m_s2.unwrap_or([0., -9.81, 0.]));
        let damping = input.damping.unwrap_or(16.);
        if gravity.length() > 30.
            || !(0.0..=100.).contains(&damping)
            || input.phases.is_empty()
            || input.phases.len() > 32
        {
            return Err(invalid(
                "Expected 1..32 phases, gravity <=30 m/s², damping 0..100",
            ));
        }
        if !(0.0..=30.).contains(&input.compression_gain) {
            return Err(invalid("compression_gain must be in 0..30"));
        }
        let backing = input.backing_normal.map(V::from);
        if backing.is_some_and(|n| (n.length() - 1.).abs() > 1e-5) {
            return Err(invalid("backing_normal must have unit length"));
        }
        let press = input.press.as_ref().map(press::Press::slider).transpose()?;
        if input.include_press && (press.is_none() || input.publish.is_none() || id.len() > 58) {
            return Err(invalid(
                "include_press requires a press and publication with an id up to 58 bytes",
            ));
        }
        let adult = matches!(input.source, Source::AdultPelvis { .. });
        let muscle_sample = matches!(input.source, Source::Muscle { .. });
        let mut duration = 0;
        for p in &input.phases {
            if p.ticks == 0
                || p.ticks > 480 - duration
                || !(0.0..=1.).contains(&p.activation)
                || V::from(p.force_n).length() > 10.
                || V::from(p.support_m_s2).length() > 50.
            {
                return Err(invalid(
                    "Expected <=480 total ticks, activation 0..1, force <=10 N and support acceleration <=50 m/s²",
                ));
            }
            if !(0.0..=20.).contains(&p.pressure_kpa)
                || (!adult && p.pressure_kpa != 0.)
                || (!muscle_sample && p.activation != 0.)
            {
                return Err(invalid(
                    "Activation requires muscle. Pressure 0..20 kPa requires adult_pelvis",
                ));
            }
            if p.drive_n.abs() > 100.
                || (p.drive_n != 0. && press.is_none())
                || (press.is_some() && p.sphere.is_some())
            {
                return Err(invalid(
                    "drive_n requires a press and must be within ±100 N. Use press or sphere separately",
                ));
            }
            if let Some(o) = &p.sphere {
                o.validate(p.ticks)?;
            }
            duration += p.ticks;
        }
        let (mut solid, name, base, lumens) = match input.source {
            Source::Regional { region } => {
                let (s, k) = region.sample()?;
                (s, json!(region), k, vec![])
            }
            Source::AdultPelvis {
                target,
                scale,
                self_contact,
            } => {
                let (s, k, l) =
                    pelvis::sample(target, scale.unwrap_or(1.), self_contact.unwrap_or(true))?;
                (s, json!(target), k, l)
            }
            Source::Muscle {
                recipe,
                bundle,
                pose,
                build,
            } => {
                let (s, id) = muscle(recipe.map(|r| *r), bundle, pose, build)?;
                (s, json!(id), 280., vec![])
            }
        };
        solid.press = press;
        solid.compression_gain = input.compression_gain;
        solid.backing = backing.map(|n| contact::Backing::tangent(n.normalize(), &solid.rest));
        let contact_enabled = solid.press.is_some()
            || solid.has_wall_contact()
            || solid.backing.is_some()
            || input.phases.iter().any(|p| p.sphere.is_some());
        solid.support = if muscle_sample {
            1600.
        } else if adult {
            800.
        } else {
            400.
        };
        let mut frames = Vec::new();
        if input.publish.is_some() {
            frames.reserve_exact(duration as usize + 1);
            frames.push(solid.x.clone());
        }
        let mut centers = Vec::new();
        if input.include_press
            && let Some(slider) = &solid.press
        {
            centers.reserve_exact(duration as usize + 1);
            centers.push(slider.center());
        }
        let mut tick = 0;
        let mut results = Vec::new();
        let i = solid.probe;
        for p in input.phases {
            let stiffness = base * (1. + 9. * p.activation + 0.4 * p.pressure_kpa);
            let response = solid.advance(
                &p,
                gravity,
                stiffness,
                damping,
                solid::Recording {
                    reaction_trace: input.reaction_trace,
                    press_path: input.include_press.then_some(&mut centers),
                    frames: input.publish.as_ref().map(|_| &mut frames),
                },
            )?;
            let contacts = response.contacts;
            tick += p.ticks;
            let channels = lumens.iter().map(|l| l.report(&solid)).collect::<Vec<_>>();
            let (volume, min) = solid.volumes();
            let delta = solid.x[i] - solid.rest[i];
            // Diameters track the same material points in the probe ring.
            let section = muscle_sample.then(|| {
                let span = |k: usize| {
                    let a = i + k;
                    let b = a + 4;
                    json!({"rest":1000.*solid.rest[a].distance(solid.rest[b]),
                        "current":1000.*solid.x[a].distance(solid.x[b])})
                };
                json!({"probe":span(0),"transverse":span(2)})
            });
            results.push(
                json!({"tick":tick,"stiffness_n_m":stiffness,"probe_delta_m":delta,
                "displacement_mm":delta.length()*1000.,"peak_mm":response.peak*1000.,
                "peak_volume_error":response.worst_volume_error, "lowest_cell_ratio":response.minimum_cell,
                "channels":channels,"diameters_mm":section,
                "sphere_reaction":(p.sphere.is_some() || solid.press.is_some()).then_some(&contacts.reaction),
                "press":solid.press.as_ref().map(press::Slider::report),
                "backing_projections":contacts.backing,
                "object_projections":contacts.object,"wall_projections":contacts.walls,
                "worst_residual_mm":1000.*contacts.residual,
                "volume_ratio":volume/solid.volume,"minimum_cell_ratio":min}),
            );
        }
        if input.publish.is_some() {
            let mut assets = vec![clip(id, &solid, &frames)?];
            if input.include_press
                && let Some(slider) = &solid.press
            {
                assets.push(press::asset(id, slider.radius, &centers)?);
            }
            adapter::publish_tinted(engine, assets, input.position, [0.73, 0.29, 0.22])?;
        }
        Ok(
            json!({"sample":name,"nodes":solid.x.len(),"mass_kg":solid.mass,"rest_volume_m3":solid.volume,
            "probe_m":solid.rest[i],"contact_enabled":contact_enabled,
            "press_published":input.include_press,"self_contact":solid.has_wall_contact(),"backing":solid.backing,"compression_gain":solid.compression_gain,"base_support_s2":solid.support,"phases":results,"revision":engine.revision,"published":input.publish.is_some()}),
        )
    }
}

fn clip(id: &str, s: &Solid, frames: &[Vec<V>]) -> Result<Asset> {
    let mut bones = Vec::new();
    let mut tracks = Vec::new();
    let mut weights = Vec::new();
    for (i, p) in s.rest.iter().enumerate() {
        let rotation = Quat::IDENTITY.into();
        bones.push(Bone {
            name: format!("node_{i}"),
            parent: None,
            translation: p.as_vec3().into(),
            rotation,
        });
        weights.push(Weight {
            joints: [i as u8, 0, 0, 0],
            weights: [1., 0., 0., 0.],
            extra: None,
        });
        tracks.push(Track {
            bone: i as u8,
            keys: frames
                .iter()
                .enumerate()
                .map(|(t, x)| Keyframe {
                    tick: t as u32,
                    translation: x[i].as_vec3().into(),
                    rotation,
                })
                .collect(),
        });
    }
    let asset = Asset {
        id: id.into(),
        geometry: Arc::new(Geometry {
            positions: s.rest.iter().map(|p| p.as_vec3().into()).collect(),
            triangles: s.faces.clone(),
            material_coordinates: None,
            material_edge: None,
        }),
        shading: Shading::Smooth,
        rig: Some(Arc::new(Rig { bones, weights })),
        material: Default::default(),
        clips: vec![Arc::new(Clip {
            id: "tissue".into(),
            duration_ticks: frames.len() as u32 - 1,
            tracks,
        })],
    };
    asset.validate()?;
    Ok(asset)
}
