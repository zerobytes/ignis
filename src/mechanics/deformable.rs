//! On-demand local solids. A source supplies geometry and material response.
//! Taking a snapshot or publishing a clip never installs a gameplay system.
mod block;
pub(crate) use block::Deform;
mod contact;
mod press;
mod solid;
use crate::{
    engine::Engine,
    meshes::{Asset, Bone, Clip, Geometry, Keyframe, Rig, Shading, Track, Weight, publication},
    model::{Result, invalid},
};
pub(crate) use contact::Sphere;
use glam::{DVec3 as V, Quat};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
pub(crate) use solid::{Domain, Solid, plasticity::Plasticity};
use std::sync::Arc;

#[derive(Clone, Copy, Serialize)]
pub(crate) struct Material {
    pub density_kg_m3: f64,
    pub stiffness_n_m: f64,
    pub bulk_pa: f64,
    pub damping: f64,
    pub compression_gain: f64,
    /// Distributed foundation stiffness per unit mass.
    pub support_s2: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub plasticity: Option<Plasticity>,
}

pub(crate) struct Sample {
    pub domain: Domain,
    pub material: Material,
    pub name: Value,
    pub tint: [f32; 3],
    pub shading: Shading,
    pub clip_id: &'static str,
}

pub(crate) struct Step {
    pub load: Load,
    pub stiffness_scale: f64,
    pub support_scale: f64,
}

pub(crate) trait Spec<P> {
    fn step(&self, phase: P) -> Result<Step>;
    fn build(self) -> Result<(Sample, impl Fn(&Solid, &mut Value))>;
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct Load {
    #[schemars(range(min = 1, max = 480))]
    pub ticks: u32,
    /// Single point load at the sample probe, in the support frame.
    #[serde(default)]
    pub force_n: [f64; 3],
    /// Translational acceleration of the support frame.
    #[serde(default)]
    pub support_m_s2: [f64; 3],
    /// Signed external force along the optional press, in newtons.
    #[serde(default)]
    pub drive_n: f64,
    /// Optional frictionless kinematic contact in local coordinates.
    pub sphere: Option<contact::Sphere>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct Study<S, P> {
    source: S,
    /// Successive holds, 60 Hz, at most 480 ticks total.
    phases: Vec<P>,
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
    /// Exponential velocity decay per second, defaults to the sample material.
    damping: Option<f64>,
    #[serde(default)]
    position: [f32; 3],
    publish: Option<publication::Publish>,
}

impl<S: Spec<P>, P> Study<S, P> {
    pub(crate) fn run(self, engine: &mut Engine) -> Result<Value> {
        publication::prepare(engine, &self.publish, self.position)?;
        let gravity = V::from(self.gravity_m_s2.unwrap_or([0., -9.81, 0.]));
        if gravity.length() > 30.
            || self.damping.is_some_and(|v| !(0.0..=100.).contains(&v))
            || self.phases.is_empty()
            || self.phases.len() > 32
        {
            return Err(invalid(
                "Expected 1..32 phases, gravity <=30 m/s², damping 0..100",
            ));
        }
        if !(0.0..=30.).contains(&self.compression_gain) {
            return Err(invalid("compression_gain must be in 0..30"));
        }
        let backing = self.backing_normal.map(V::from);
        if backing.is_some_and(|n| (n.length() - 1.).abs() > 1e-5) {
            return Err(invalid("backing_normal must have unit length"));
        }
        let press = self.press.as_ref().map(press::Press::slider).transpose()?;
        if self.include_press
            && (press.is_none()
                || self.publish.is_none()
                || self.publish.as_ref().is_some_and(|p| p.id.len() > 58))
        {
            return Err(invalid(
                "include_press requires a press and publication with an id up to 58 bytes",
            ));
        }
        let mut duration = 0;
        let mut steps = Vec::with_capacity(self.phases.len());
        for phase in self.phases {
            let step = self.source.step(phase)?;
            let p = &step.load;
            if p.ticks == 0
                || p.ticks > 480 - duration
                || V::from(p.force_n).length() > 10.
                || V::from(p.support_m_s2).length() > 50.
            {
                return Err(invalid(
                    "Expected <=480 total ticks, force <=10 N and support acceleration <=50 m/s²",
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
            steps.push(step);
        }

        let (
            Sample {
                domain,
                mut material,
                name,
                tint,
                shading,
                clip_id,
            },
            inspect,
        ) = self.source.build()?;
        material.damping = self.damping.unwrap_or(material.damping);
        material.compression_gain = self.compression_gain;
        let mut solid = Solid::new(domain, material.density_kg_m3, material.plasticity)?;
        solid.press = press;
        solid.backing = backing.map(|n| contact::Backing::tangent(n.normalize(), &solid.rest));
        let contact_enabled = solid.press.is_some()
            || solid.has_wall_contact()
            || solid.backing.is_some()
            || steps.iter().any(|p| p.load.sphere.is_some());
        let mut frames = Vec::new();
        if self.publish.is_some() {
            frames.reserve_exact(duration as usize + 1);
            frames.push(solid.x.clone());
        }
        let mut centers = Vec::new();
        if self.include_press
            && let Some(slider) = &solid.press
        {
            centers.reserve_exact(duration as usize + 1);
            centers.push(slider.center());
        }
        let mut tick = 0;
        let mut results = Vec::with_capacity(steps.len());
        let i = solid.probe;
        for step in steps {
            let p = step.load;
            let effective = Material {
                stiffness_n_m: material.stiffness_n_m * step.stiffness_scale,
                support_s2: material.support_s2 * step.support_scale,
                ..material
            };
            let response = solid.advance(
                &p,
                gravity,
                effective,
                solid::Recording {
                    reaction_trace: self.reaction_trace,
                    press_path: self.include_press.then_some(&mut centers),
                    frames: self.publish.as_ref().map(|_| &mut frames),
                },
            )?;
            let contacts = response.contacts;
            tick += p.ticks;
            let (volume, min) = solid.volumes();
            let delta = solid.x[i] - solid.rest[i];
            let mut report = json!({"tick":tick,"stiffness_n_m":effective.stiffness_n_m,"probe_delta_m":delta,
                "displacement_mm":delta.length()*1000.,"peak_mm":response.peak*1000.,
                "peak_volume_error":response.worst_volume_error, "lowest_cell_ratio":response.minimum_cell,
                "sphere_reaction":(p.sphere.is_some() || solid.press.is_some()).then_some(&contacts.reaction),
                "press":solid.press.as_ref().map(press::Slider::report),
                "backing_projections":contacts.backing,
                "object_projections":contacts.object,"wall_projections":contacts.walls,
                "worst_residual_mm":1000.*contacts.residual,
                "volume_ratio":volume/solid.volume,"minimum_cell_ratio":min});
            if let Some(reading) = solid.plasticity_reading() {
                report["plasticity"] = json!(reading);
            }
            inspect(&solid, &mut report);
            results.push(report);
        }
        if let Some(publication) = &self.publish {
            let id = publication.id.as_str();
            let mut assets = vec![clip(id, clip_id, shading, &solid, &frames)?];
            if self.include_press
                && let Some(slider) = &solid.press
            {
                assets.push(press::asset(id, clip_id, slider.radius, &centers)?);
            }
            publication::publish_tinted(engine, assets, self.position, tint)?;
        }
        Ok(
            json!({"sample":name,"nodes":solid.x.len(),"mass_kg":solid.mass,"material": material,"rest_volume_m3":solid.volume,
            "probe_m":solid.rest[i],"contact_enabled":contact_enabled,
            "press_published":self.include_press,"self_contact":solid.has_wall_contact(),"backing":solid.backing,"compression_gain":material.compression_gain,"base_support_s2":material.support_s2,"phases":results,"revision":engine.revision,"published":self.publish.is_some()}),
        )
    }
}

fn clip(id: &str, clip_id: &str, shading: Shading, s: &Solid, frames: &[Vec<V>]) -> Result<Asset> {
    let mut bones = Vec::with_capacity(s.rest.len());
    let mut tracks = Vec::with_capacity(s.rest.len());
    let mut weights = Vec::with_capacity(s.rest.len());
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
        shading,
        rig: Some(Arc::new(Rig { bones, weights })),
        material: Default::default(),
        clips: vec![Arc::new(Clip {
            id: clip_id.into(),
            duration_ticks: frames.len() as u32 - 1,
            tracks,
        })],
    };
    asset.validate()?;
    Ok(asset)
}
