//! A small authored solid, independent of visual material and scene physics.
use super::*;
use crate::extensions::{self, CommandKind};

pub(crate) struct Deform;

#[derive(Deserialize, JsonSchema)]
#[serde(tag = "profile", rename_all = "snake_case", deny_unknown_fields)]
enum Profile {
    /// Illustrative soft, compressible elastic material.
    Foam {},
    /// Illustrative dense, volume-resistant elastic material.
    Rubber {},
    Custom {
        #[schemars(range(min = 10, max = 10000))]
        density_kg_m3: f64,
        /// Stiffness per lattice edge, not a continuum modulus.
        #[schemars(range(min = 1, max = 100000))]
        stiffness_n_m: f64,
        #[schemars(range(min = 100, max = 10000000))]
        bulk_pa: f64,
    },
}

impl Profile {
    fn resolve(self, plasticity: Option<Plasticity>) -> Result<Material> {
        let (density_kg_m3, stiffness_n_m, bulk_pa, damping) = match self {
            Self::Foam {} => (120., 60., 4000., 30.),
            Self::Rubber {} => (1050., 540., 350_000., 9.),
            Self::Custom {
                density_kg_m3,
                stiffness_n_m,
                bulk_pa,
            } => {
                if !(10.0..=10_000.).contains(&density_kg_m3)
                    || !(1.0..=100_000.).contains(&stiffness_n_m)
                    || !(100.0..=10_000_000.).contains(&bulk_pa)
                {
                    return Err(invalid(
                        "Expected density 10..10000 kg/m³, edge stiffness 1..100000 N/m and bulk modulus 100..10000000 Pa",
                    ));
                }
                (density_kg_m3, stiffness_n_m, bulk_pa, 16.)
            }
        };
        Ok(Material {
            density_kg_m3,
            stiffness_n_m,
            bulk_pa,
            damping,
            compression_gain: 0.,
            support_s2: 0.,
            plasticity,
        })
    }
}

#[derive(Default, Clone, Copy, Deserialize, JsonSchema, Serialize)]
#[serde(rename_all = "snake_case")]
enum Mount {
    /// Fix the bottom face. Probe the top centre.
    #[default]
    Base,
    /// Clamp the negative X face. Probe the opposite end at mid height.
    End,
    /// No fixed nodes. Probe the top centre.
    Free,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Block {
    /// Width X, height Y and depth Z in metres. Origin at the centre of the base.
    size_m: [f64; 3],
    material: Profile,
    /// Optional permanent edge strain. Omit for a reversible block.
    plasticity: Option<Plasticity>,
    #[serde(default)]
    mount: Mount,
    /// Multiply stiffness of edges in the top face. Default 1.
    #[schemars(range(min = 1, max = 20))]
    top_reinforcement: Option<f64>,
    /// Visual tint only, RGB in 0..1.
    color: Option<[f32; 3]>,
}

// Fixed resolution makes per-edge coefficients comparable for equal dimensions.
const NX: usize = 7;
const NY: usize = 5;
const NZ: usize = 5;
const LAYER: usize = NX * NZ;
const MID: usize = LAYER / 2;

impl Spec<Load> for Block {
    fn step(&self, load: Load) -> Result<Step> {
        Ok(Step {
            load,
            stiffness_scale: 1.,
            support_scale: 1.,
        })
    }

    fn build(self) -> Result<(Sample, impl Fn(&Solid, &mut Value))> {
        let size = V::from(self.size_m);
        let tint = self.color.unwrap_or([0.12, 0.56, 0.72]);
        let reinforcement = self.top_reinforcement.unwrap_or(1.);
        if size.min_element() < 0.01
            || size.max_element() > 1.
            || size.max_element() > size.min_element() * 12.
            || !(1.0..=20.).contains(&reinforcement)
            || tint.iter().any(|c| !(0.0..=1.).contains(c))
        {
            return Err(invalid(
                "Block dimensions must be 0.01..1 m with aspect ratio <=12, reinforcement 1..20 and color channels 0..1",
            ));
        }
        let material = self.material.resolve(self.plasticity)?;
        let bottom = MID;
        let top = (NY - 1) * LAYER + MID;
        let probe = if matches!(self.mount, Mount::End) {
            NY / 2 * LAYER + MID + NX / 2
        } else {
            top
        };
        let mut domain = Domain {
            points: Vec::with_capacity(NX * NY * NZ),
            cells: Vec::with_capacity((NX - 1) * (NY - 1) * (NZ - 1) * 6),
            probe,
            ..Default::default()
        };
        if reinforcement > 1. {
            domain
                .layers
                .push(((NY - 1) * LAYER..NY * LAYER, 1. / reinforcement));
        }
        for y in 0..NY {
            for z in 0..NZ {
                for x in 0..NX {
                    let i = domain.points.len();
                    domain.points.push(
                        size * V::new(
                            x as f64 / (NX - 1) as f64 - 0.5,
                            y as f64 / (NY - 1) as f64,
                            z as f64 / (NZ - 1) as f64 - 0.5,
                        ),
                    );
                    if (matches!(self.mount, Mount::Base) && y == 0)
                        || (matches!(self.mount, Mount::End) && x == 0)
                    {
                        domain.fixed.insert(i);
                    }
                    if x + 1 < NX && z + 1 < NZ && y + 1 < NY {
                        domain.prism([i, i + 1, i + NX + 1], LAYER);
                        domain.prism([i, i + NX, i + NX + 1], LAYER);
                    }
                }
            }
        }
        let sample = Sample {
            domain,
            material,
            tint,
            name: json!({"kind":"block","size_m":self.size_m,"mount":self.mount,"top_reinforcement":reinforcement}),
            shading: Shading::Flat,
            clip_id: "deformation",
        };
        Ok((sample, move |solid: &Solid, report: &mut Value| {
            // Track a pair of material points so rigid translation does not count as strain.
            let height = solid.x[top].distance(solid.x[bottom]);
            report["centre_span_mm"] = json!(1000. * height);
            report["shortening_mm"] = json!(1000. * (size.y - height));
        }))
    }
}

impl CommandKind for Deform {
    fn description(&self) -> &str {
        "Simulate a block on demand. Omit source.plasticity for elasticity or set yield_strain, flow_per_s and max_set for permanent deformation. Choose foam, rubber or custom properties, dimensions, base/end/free mounting and phase loads. Report deflection, centre shortening, volume and contact reactions. Optionally publish a baked clip. No live world solver."
    }
    fn schema(&self) -> Value {
        extensions::schema_of::<Study<Block, Load>>()
    }
    fn execute(&self, engine: &mut Engine, params: &Value) -> Result<Value> {
        let study: Study<Block, Load> = extensions::parse(params, "materials.deform")?;
        study.run(engine)
    }
}
