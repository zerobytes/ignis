//! Original, data-driven anatomy. All construction is in a right-handed
//! reference frame (+Y up, -Z forward). Only the adapter knows scene assets.
mod adapter;
mod frame;
pub use frame::RestFrame;
mod growth;
mod skin;
pub use skin::SkinLayer;
pub use growth::MuscleGrowth;
mod trunk;
pub use trunk::TrunkDepth;
mod axial;
mod hand;
mod head;
pub use head::Head;
mod limbs;
mod motion;
mod muscle;
mod ribs;
mod shape;
pub(crate) use adapter::register;

use crate::model::{Result, invalid};
use glam::{Vec3, vec3};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use shape::Sculpture;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Plan {
    Humanoid,
    Quadruped,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Wings {
    /// Projected distance between extended tips in metres.
    #[schemars(range(min = 0.4, max = 16.0))]
    pub span_m: f32,
    #[schemars(range(min = 3, max = 6))]
    pub rays: u8,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Tail {
    #[schemars(range(min = 0.1, max = 6.0))]
    pub length_m: f32,
    #[schemars(range(min = 4, max = 40))]
    pub segments: u8,
    /// Total horizontal turn, signed degrees.
    #[schemars(range(min=-150,max=150))]
    pub curl_degrees: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Recipe {
    pub version: u8,
    pub plan: Plan,
    /// Reference stature (human) or withers (quadruped), metres.
    #[schemars(range(min = 0.35, max = 3.5))]
    pub scale_m: f32,
    /// Hip or hindlimb pivot height / reference scale.
    pub hip_ratio: f32,
    /// Shoulder joint separation / reference scale.
    pub shoulder_ratio: f32,
    /// Resting shoulder slope, from the original level girdle to a
    /// lowered scapula and outer clavicle. Humanoids only.
    #[serde(default)]
    #[schemars(range(min = 0., max = 1.))]
    pub shoulder_slope: f32,
    /// Hip joint separation / reference scale.
    pub pelvis_ratio: f32,
    /// Knee fraction of vertical hip-to-ankle distance from the hip.
    #[schemars(range(min = 0.3, max = 0.7))]
    pub thigh_share: f32,
    #[schemars(range(min = 0.55, max = 2.0))]
    pub bone_girth: f32,
    #[schemars(range(min = 0.65, max = 1.4))]
    pub skull_scale: f32,
    /// Shared human skull, jaw and facial attachment proportions.
    #[serde(default)]
    pub head: Head,
    /// Thoracic width independent of shoulder separation.
    #[serde(default = "unit_scale")]
    #[schemars(range(min = 0.55, max = 1.95))]
    pub rib_width: f32,
    /// Anteroposterior multipliers of the bind skeleton and muscle anchors.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trunk_depth: Option<TrunkDepth>,
    /// Lateral spread of the lower thoracic arch.
    #[serde(default = "unit_scale")]
    #[schemars(range(min = 0.80, max = 1.20))]
    pub costal_flare: f32,
    /// Iliac crest offset relative to the hip joints.
    #[serde(default = "unit_scale")]
    #[schemars(range(min = 0.85, max = 1.18))]
    pub iliac_flare: f32,
    /// Humanoid hand lengths, girth and spacing relative to the wrist.
    #[serde(default = "unit_scale")]
    #[schemars(range(min = 0.65, max = 2.0))]
    pub hand_scale: f32,
    /// Additional lateral elbow and wrist clearance, in units of stature.
    #[serde(default)]
    #[schemars(range(min = 0., max = 0.045))]
    pub arm_clearance: f32,
    /// Required for v2 humanoids. V1 retains legacy limb placement.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub proportions: Option<Proportions>,
    pub wings: Option<Wings>,
    pub tail: Option<Tail>,
}

/// Absolute bind directions in model space. Positive forward points toward -Z.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Proportions {
    #[schemars(range(min = 0.07, max = 0.42))]
    pub upper_arm_ratio: f32,
    #[schemars(range(min = 0.07, max = 0.42))]
    pub forearm_ratio: f32,
    #[schemars(range(min = 0., max = 70.))]
    pub upper_arm_out_deg: f32,
    #[schemars(range(min = 0., max = 70.))]
    pub forearm_out_deg: f32,
    #[schemars(range(min=-55.,max=55.))]
    pub upper_arm_forward_deg: f32,
    #[schemars(range(min=-55.,max=55.))]
    pub forearm_forward_deg: f32,
}
impl Proportions {
    fn segment(side: f32, length: f32, out: f32, forward: f32) -> Vec3 {
        let (x, y) = out.to_radians().sin_cos();
        let (z, plane) = forward.to_radians().sin_cos();
        vec3(side * x * plane, -y * plane, -z) * length
    }
    fn validate(self) -> Result<()> {
        for (name, v, lo, hi) in [
            ("upper_arm_ratio", self.upper_arm_ratio, 0.07, 0.42),
            ("forearm_ratio", self.forearm_ratio, 0.07, 0.42),
            ("upper_arm_out_deg", self.upper_arm_out_deg, 0., 70.),
            ("forearm_out_deg", self.forearm_out_deg, 0., 70.),
            (
                "upper_arm_forward_deg",
                self.upper_arm_forward_deg,
                -55.,
                55.,
            ),
            ("forearm_forward_deg", self.forearm_forward_deg, -55., 55.),
        ] {
            if !(lo..=hi).contains(&v) {
                return Err(invalid(format!("proportions.{name} must be {lo}..{hi}")));
            }
        }
        Ok(())
    }
}
fn unit_scale() -> f32 {
    1.
}

pub fn templates() -> [(&'static str, Recipe); 6] {
    let female = Recipe {
        version: 1,
        plan: Plan::Humanoid,
        scale_m: 1.67,
        hip_ratio: 0.527,
        shoulder_ratio: 0.205,
        shoulder_slope: 0.,
        pelvis_ratio: 0.119,
        thigh_share: 0.51,
        bone_girth: 0.95,
        skull_scale: 1.,
        head: Head::default(),
        rib_width: 1.,
        trunk_depth: None,
        costal_flare: 1.,
        iliac_flare: 1.,
        hand_scale: 1.,
        arm_clearance: 0.,
        proportions: None,
        wings: None,
        tail: None,
    };
    let male = Recipe {
        scale_m: 1.8,
        shoulder_ratio: 0.232,
        pelvis_ratio: 0.105,
        bone_girth: 1.08,
        ..female.clone()
    };
    let canine = Recipe {
        version: 1,
        plan: Plan::Quadruped,
        scale_m: 0.72,
        hip_ratio: 0.9,
        shoulder_ratio: 0.285,
        shoulder_slope: 0.,
        pelvis_ratio: 0.24,
        thigh_share: 0.48,
        bone_girth: 1.,
        skull_scale: 1.,
        head: Head::default(),
        rib_width: 1.,
        trunk_depth: None,
        costal_flare: 1.,
        iliac_flare: 1.,
        hand_scale: 1.,
        arm_clearance: 0.,
        proportions: None,
        wings: None,
        tail: Some(Tail {
            length_m: 0.57,
            segments: 20,
            curl_degrees: 35.,
        }),
    };
    [
        (
            "human_female_long_leg",
            Recipe {
                scale_m: 1.78,
                hip_ratio: 0.557,
                thigh_share: 0.535,
                ..female.clone()
            },
        ),
        (
            "human_male_compact",
            Recipe {
                scale_m: 1.66,
                hip_ratio: 0.5,
                bone_girth: 1.18,
                shoulder_ratio: 0.247,
                ..male.clone()
            },
        ),
        ("human_female", female),
        ("human_male", male),
        (
            "winged_canid",
            Recipe {
                wings: Some(Wings {
                    span_m: 2.95,
                    rays: 5,
                }),
                ..canine.clone()
            },
        ),
        ("canid", canine),
    ]
}

#[derive(Serialize)]
struct Limits {
    hip_ratio: (f32, f32),
    shoulder_ratio: (f32, f32),
    pelvis_ratio: (f32, f32),
}
impl Plan {
    fn limits(self) -> Limits {
        match self {
            Self::Humanoid => Limits {
                hip_ratio: (0.47, 0.57),
                shoulder_ratio: (0.17, 0.27),
                pelvis_ratio: (0.085, 0.15),
            },
            Self::Quadruped => Limits {
                hip_ratio: (0.78, 1.02),
                shoulder_ratio: (0.22, 0.4),
                pelvis_ratio: (0.18, 0.34),
            },
        }
    }
}

impl Limits {
    const HUMANOID_V2: Self = Self {
        hip_ratio: (0.29, 0.60),
        shoulder_ratio: (0.12, 0.44),
        pelvis_ratio: (0.06, 0.24),
    };
}
impl Recipe {
    fn rib_span(&self) -> f32 {
        (if self.version == 2 {
            0.214
        } else {
            self.shoulder_ratio
        }) * self.rib_width
    }
    fn trunk_span(&self) -> f32 {
        if self.version == 2 {
            self.rib_span()
        } else {
            self.shoulder_ratio
        }
    }
    pub fn validate(&self) -> Result<()> {
        let limits = match (self.version, self.plan, self.proportions) {
            (1, plan, None) => plan.limits(),
            (2, Plan::Humanoid, Some(p)) if self.arm_clearance == 0. => {
                p.validate()?;
                Limits::HUMANOID_V2
            }
            _ => {
                return Err(invalid(
                    "Use v1 without proportions or v2 humanoid with proportions and zero arm_clearance",
                ));
            }
        };
        let v2 = self.version == 2;
        for (name, v, (lo, hi)) in [
            ("scale_m", self.scale_m, (0.35, 3.5)),
            ("hip_ratio", self.hip_ratio, limits.hip_ratio),
            ("shoulder_ratio", self.shoulder_ratio, limits.shoulder_ratio),
            ("shoulder_slope", self.shoulder_slope, (0., 1.)),
            ("pelvis_ratio", self.pelvis_ratio, limits.pelvis_ratio),
            (
                "thigh_share",
                self.thigh_share,
                if v2 { (0.3, 0.7) } else { (0.42, 0.58) },
            ),
            (
                "bone_girth",
                self.bone_girth,
                if v2 { (0.55, 2.0) } else { (0.7, 1.4) },
            ),
            (
                "skull_scale",
                self.skull_scale,
                if v2 { (0.65, 1.4) } else { (0.8, 1.2) },
            ),
            (
                "rib_width",
                self.rib_width,
                if v2 { (0.55, 1.95) } else { (0.82, 1.18) },
            ),
            ("costal_flare", self.costal_flare, (0.80, 1.20)),
            ("iliac_flare", self.iliac_flare, (0.85, 1.18)),
            (
                "hand_scale",
                self.hand_scale,
                if v2 { (0.65, 2.0) } else { (0.9, 1.45) },
            ),
            ("arm_clearance", self.arm_clearance, (0., 0.045)),
        ] {
            if !(lo..=hi).contains(&v) {
                return Err(invalid(format!(
                    "{name} must be {lo}..{hi} for {:?}",
                    self.plan
                )));
            }
        }
        if let Some(depth) = self.trunk_depth {
            if self.plan != Plan::Humanoid {
                return Err(invalid("trunk_depth requires a humanoid"));
            }
            depth.validate()?;
        }
        self.head.validate()?;
        if self.plan != Plan::Humanoid
            && (self.head != Head::default()
                || self.rib_width != 1.
                || self.costal_flare != 1.
                || self.iliac_flare != 1.)
        {
            return Err(invalid(
                "Head, rib and iliac proportions require a humanoid",
            ));
        }
        if self.plan != Plan::Humanoid
            && (self.hand_scale != 1. || self.arm_clearance != 0. || self.shoulder_slope != 0.)
        {
            return Err(invalid(
                "Shoulder slope, hand scale and arm clearance require a humanoid",
            ));
        }
        if let Some(w) = self.wings {
            let min = (1.2 * self.scale_m).max(0.4);
            if !(min..=16.).contains(&w.span_m) || !(3..=6).contains(&w.rays) {
                return Err(invalid(format!(
                    "Wings require span_m {min}..16 and 3..6 rays"
                )));
            }
        }
        if let Some(t) = self.tail
            && (!(0.1..=6.).contains(&t.length_m)
                || !(4..=40).contains(&t.segments)
                || !(-150.0..=150.).contains(&t.curl_degrees))
        {
            return Err(invalid(
                "Tail requires length_m 0.1..6, segments 4..40, curl_degrees -150..150",
            ));
        }
        Ok(())
    }
}

type Joint = usize;
struct Pivot {
    name: String,
    parent: Option<Joint>,
    p: Vec3,
}
struct Arm {
    blade: Joint,
    upper: Joint,
    lower: Joint,
    wrist: Joint,
    side: f32,
    phase: f32,
}
struct Support {
    upper: Joint,
    lower: Joint,
    end: Joint,
    bend: f32,
    phase: f32,
}
struct Phalanx {
    base: Joint,
    joint: Joint,
    finger: usize,
    segment: usize,
    end: Vec3,
}

#[derive(Default)]
struct Body {
    ribs: [Vec<ribs::Rib>; 2],
    digits: Vec<Phalanx>,
    pivots: Vec<Pivot>,
    shape: Sculpture,
    supports: Vec<Support>,
    arms: Vec<Arm>,
}
impl Body {
    fn joint(&mut self, name: impl Into<String>, parent: Option<Joint>, p: Vec3) -> Joint {
        let i = self.pivots.len();
        self.pivots.push(Pivot {
            name: name.into(),
            parent,
            p,
        });
        i
    }
    fn at(&self, j: Joint) -> Vec3 {
        self.pivots[j].p
    }
    fn build(recipe: &Recipe) -> Result<Self> {
        recipe.validate()?;
        let mut body = Self::default();
        let (root, chest) = body.axial(recipe);
        for (side, s) in [("left", 1.), ("right", -1.)] {
            body.limbs(recipe, root, chest, side, s);
            if let Some(w) = recipe.wings {
                body.wing(recipe, chest, w, side, s);
            }
        }
        if let Some(t) = recipe.tail {
            body.tail(recipe, root, t);
        }
        Ok(body)
    }
}
