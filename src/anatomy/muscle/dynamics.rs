//! Anatomy-specific rest shapes, material response and measurements.
mod pelvis;
mod regions;
use super::*;
use crate::{
    engine::Engine,
    extensions::{self, CommandKind},
    mechanics::deformable::{Domain, Load, Material, Sample, Solid, Spec, Sphere, Step, Study},
    meshes::Shading,
};
use glam::DVec3 as V;
use serde_json::{Value, json};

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
    sphere: Option<Sphere>,
}

fn muscle(
    recipe: Option<Recipe>,
    bundle: Option<String>,
    pose: Pose,
    build: Build,
) -> Result<(Domain, String)> {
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
    body.refine_girdle(&recipe);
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
    body.fit_trunk_atlas(&recipe, std::slice::from_mut(&mut b));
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
    Ok((domain, id))
}

impl CommandKind for SoftTissue {
    fn description(&self) -> &str {
        "Simulate a local tissue sample in a fixed pose. Report each phase and optionally publish a native motion clip. Use sphere for a fixed path or press and drive_n for force control, backing_normal for a support plane and compression_gain for progressive resistance. Use anatomy.muscles for bundle names. No clinical calibration."
    }
    fn schema(&self) -> Value {
        extensions::schema_of::<Study<Source, Phase>>()
    }
    fn execute(&self, engine: &mut Engine, params: &Value) -> Result<Value> {
        let input: Study<Source, Phase> = extensions::parse(params, "anatomy.soft_tissue")?;
        input.run(engine)
    }
}

impl Spec<Phase> for Source {
    fn step(&self, p: Phase) -> Result<Step> {
        if !(0.0..=1.).contains(&p.activation)
            || !(0.0..=20.).contains(&p.pressure_kpa)
            || (!matches!(self, Self::AdultPelvis { .. }) && p.pressure_kpa != 0.)
            || (!matches!(self, Self::Muscle { .. }) && p.activation != 0.)
        {
            return Err(invalid(
                "Activation 0..1 requires muscle. Pressure 0..20 kPa requires adult_pelvis",
            ));
        }
        Ok(Step {
            load: Load {
                ticks: p.ticks,
                force_n: p.force_n,
                support_m_s2: p.support_m_s2,
                drive_n: p.drive_n,
                sphere: p.sphere,
            },
            stiffness_scale: 1. + 9. * p.activation + 0.4 * p.pressure_kpa,
            support_scale: 1. + 5. * p.activation + 0.2 * p.pressure_kpa,
        })
    }

    fn build(self) -> Result<(Sample, impl Fn(&Solid, &mut Value))> {
        let muscle_sample = matches!(self, Self::Muscle { .. });
        let (domain, name, stiffness_n_m, density_kg_m3, support_s2, lumens) = match self {
            Source::Regional { region } => {
                let (s, k, density) = region.sample();
                (s, json!(region), k, density, 400., vec![])
            }
            Source::AdultPelvis {
                target,
                scale,
                self_contact,
            } => {
                let (s, k, l) =
                    pelvis::sample(target, scale.unwrap_or(1.), self_contact.unwrap_or(true))?;
                (s, json!(target), k, 1030., 800., l)
            }
            Source::Muscle {
                recipe,
                bundle,
                pose,
                build,
            } => {
                let (s, id) = muscle(recipe.map(|r| *r), bundle, pose, build)?;
                (s, json!(id), 280., 1050., 1600., vec![])
            }
        };

        let sample = Sample {
            domain,
            name,
            material: Material {
                density_kg_m3,
                stiffness_n_m,
                bulk_pa: 350_000.,
                support_s2,
                damping: 16.,
                compression_gain: 0.,
                plasticity: None,
            },
            tint: [0.73, 0.29, 0.22],
            shading: Shading::Smooth,
            clip_id: "tissue",
        };
        Ok((sample, move |solid: &Solid, report: &mut Value| {
            let i = solid.probe;
            report["channels"] = Value::Array(lumens.iter().map(|l| l.report(solid)).collect());
            // Diameters track the same material points in the probe ring.
            report["diameters_mm"] = if muscle_sample {
                let span = |k: usize| {
                    let a = i + k;
                    let b = a + 4;
                    json!({"rest":1000.*solid.rest[a].distance(solid.rest[b]),
                        "current":1000.*solid.x[a].distance(solid.x[b])})
                };
                json!({"probe":span(0),"transverse":span(2)})
            } else {
                Value::Null
            };
        }))
    }
}
