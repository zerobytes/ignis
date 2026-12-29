//! Upper-body myology. Paths and profiles live in body units. Only the
//! output adapter is concerned with renderer bones, weights and clips.
use super::*;
use glam::{Mat4, Quat};
use std::collections::{BTreeMap, BTreeSet};

mod architecture;
mod atlas;
mod bake;
mod body;
mod contact;
mod dexterity;
mod dynamics;
use dexterity::HandPose;
pub(super) use dynamics::SoftTissue;
mod sections;
mod wrist;
use wrist::WristRun;

pub(super) use bake::Tool;

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
enum Side {
    Left,
    Right,
    #[default]
    Both,
}
impl Side {
    fn includes(self, s: f32) -> bool {
        match self {
            Self::Left => s > 0.,
            Self::Right => s < 0.,
            Self::Both => true,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
enum Build {
    Reduced,
    Lean,
    #[default]
    Standard,
    Athletic,
    Powerful,
    Bodybuilder,
}

impl Build {
    fn mass(self) -> f32 {
        match self {
            Self::Reduced => 0.55,
            Self::Lean => 0.78,
            Self::Standard => 1.,
            Self::Athletic => 1.24,
            Self::Powerful => 1.52,
            Self::Bodybuilder => 1.89,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, default)]
struct Pose {
    /// Additional lateral raise from the authored rest arm, in degrees.
    #[schemars(range(min = 0, max = 105))]
    raise: f32,
    /// Forward shoulder rotation, in degrees.
    #[schemars(range(min=-20,max=90))]
    forward: f32,
    /// Humeral axial rotation, in degrees.
    #[schemars(range(min=-60,max=60))]
    twist: f32,
    /// Flexion added to the slightly bent rest elbow, in degrees.
    #[schemars(range(min=-15,max=110))]
    curl: f32,
    /// Rotation of the hand about the forearm, in degrees.
    #[schemars(range(min=-80,max=80))]
    roll: f32,
    /// Full atlas. Trunk flexion at the lumbar spine.
    #[schemars(range(min=-12,max=20))]
    spine: f32,
    /// Full atlas. Hip flexion.
    #[schemars(range(min=-15,max=65))]
    hip: f32,
    /// Full atlas. Knee flexion.
    #[schemars(range(min = 0, max = 100))]
    knee: f32,
    /// Full atlas. Ankle dorsiflexion.
    #[schemars(range(min=-30,max=25))]
    ankle: f32,
    /// Full atlas. Toe extension.
    #[schemars(range(min=-10,max=35))]
    toes: f32,
    /// Full atlas. Finger flexion.
    #[schemars(range(min = 0, max = 48))]
    grip: f32,
    /// Full atlas. Optional finger and wrist controls.
    hand: HandPose,
    /// Full atlas. Neck flexion.
    #[schemars(range(min=-15,max=20))]
    nod: f32,
    /// Full atlas. Jaw opening.
    #[schemars(range(min = 0, max = 20))]
    jaw: f32,
}

impl Pose {
    fn validate(self, full: bool) -> Result<()> {
        self.hand.validate(full)?;
        if !full
            && [
                self.spine, self.hip, self.knee, self.ankle, self.toes, self.grip, self.nod,
                self.jaw,
            ]
            .iter()
            .any(|&v| v != 0.)
        {
            return Err(invalid("Body pose controls require full_body"));
        }
        for (name, v, min, max) in [
            ("raise", self.raise, 0., 105.),
            ("forward", self.forward, -20., 90.),
            ("twist", self.twist, -60., 60.),
            ("curl", self.curl, -15., 110.),
            ("roll", self.roll, -80., 80.),
            ("spine", self.spine, -12., 20.),
            ("hip", self.hip, -15., 65.),
            ("knee", self.knee, 0., 100.),
            ("ankle", self.ankle, -30., 25.),
            ("toes", self.toes, -10., 35.),
            ("grip", self.grip, 0., 48.),
            ("nod", self.nod, -15., 20.),
            ("jaw", self.jaw, 0., 20.),
        ] {
            if !(min..=max).contains(&v) {
                return Err(invalid(format!("{name} outside {min}..{max} degrees")));
            }
        }
        Ok(())
    }
    fn blend(self, b: Self, t: f32) -> Self {
        let mix = |a: f32, b: f32| a + (b - a) * t;
        Self {
            raise: mix(self.raise, b.raise),
            forward: mix(self.forward, b.forward),
            twist: mix(self.twist, b.twist),
            curl: mix(self.curl, b.curl),
            roll: mix(self.roll, b.roll),
            spine: mix(self.spine, b.spine),
            hip: mix(self.hip, b.hip),
            knee: mix(self.knee, b.knee),
            ankle: mix(self.ankle, b.ankle),
            toes: mix(self.toes, b.toes),
            grip: mix(self.grip, b.grip),
            hand: HandPose::blend(self, b, t),
            nod: mix(self.nod, b.nod),
            jaw: mix(self.jaw, b.jaw),
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, default)]
struct Edit {
    /// Rectus only. Three ordered fractions from pubis to costal attachment.
    intersections: Option<[f32; 3]>,
    /// Rectus only. Depth multipliers for the four bellies, inferior first.
    bellies: Option<[f32; 4]>,
    /// Contact mobility. Zero makes this bundle a fixed obstacle.
    #[schemars(range(min = 0, max = 1))]
    mobility: Option<f32>,
    /// Multiplicative volume, 0.35..2.5.
    volume: Option<f32>,
    /// Width/depth multiplier at constant area, 0.65..1.55.
    aspect: Option<f32>,
    /// Longitudinal position of the belly, 0.25..0.75.
    peak: Option<f32>,
    /// Proximal and distal falloff of a profiled leg bundle. Each 0.5..2,
    /// with larger values narrowing the section sooner away from the peak.
    taper: Option<[f32; 2]>,
    /// Proximal/distal tendon fractions, 0.02..0.32 (up to 0.5 for wrist and ankle runs).
    tendons: Option<[f32; 2]>,
    /// Fraction of longitudinal change compensated by cross section.
    elasticity: Option<f32>,
    /// Voluntary contraction, 0..1, in addition to pose-driven tension.
    contraction: Option<f32>,
    /// Fibre direction adjustment in degrees, -35..35.
    fibre_degrees: Option<f32>,
    /// Extra local offset at the origin, metres, max 0.03 per axis.
    origin_m: Option<[f32; 3]>,
    /// Extra local offset at the insertion, metres, max 0.03 per axis.
    insertion_m: Option<[f32; 3]>,
}
impl Edit {
    fn validate(&self) -> Result<()> {
        for (name, v, min, max) in [
            ("mobility", self.mobility, 0., 1.),
            ("volume", self.volume, 0.35, 2.5),
            ("aspect", self.aspect, 0.65, 1.55),
            ("peak", self.peak, 0.25, 0.75),
            ("elasticity", self.elasticity, 0., 1.),
            ("contraction", self.contraction, 0., 1.),
            ("fibre_degrees", self.fibre_degrees, -35., 35.),
        ] {
            if v.is_some_and(|x| !(min..=max).contains(&x)) {
                return Err(invalid(format!("{name} must lie in {min}..{max}")));
            }
        }
        if self
            .taper
            .is_some_and(|v| v.iter().any(|x| !(0.5..=2.).contains(x)))
        {
            return Err(invalid("Taper factors must be in 0.5..2"));
        }
        if [self.origin_m, self.insertion_m]
            .into_iter()
            .flatten()
            .flatten()
            .any(|x| !(-0.03..=0.03).contains(&x))
        {
            return Err(invalid("Attachment offsets must be within 30 mm per axis"));
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, default)]
struct Settings {
    /// Extend the upper atlas through the pelvis, legs, feet, hands and face.
    full_body: bool,
    /// Strength of neighbouring muscle contact. Zero keeps independent paths.
    #[schemars(range(min = 0, max = 1))]
    contact: f32,
    /// Response of muscle bellies to the posed bone surfaces.
    #[schemars(range(min = 0, max = 1))]
    bone_contact: f32,
    /// Slide the free tendon runs around bone, preserving the two insertions.
    #[schemars(range(min = 0, max = 1))]
    tendon_glide: f32,
    build: Build,
    side: Side,
    /// Lateral abdominal wall span, 0.85..1.25 relative to the skeletal frame.
    #[schemars(range(min = 0.85, max = 1.25))]
    waist: Option<f32>,
    /// Inward sweep from the costal margin to the iliac crest. Default 0.8.
    #[schemars(range(min = 0, max = 1))]
    flank_taper: Option<f32>,
    /// Signed variation between rectus spans. Zero mirrors the defaults.
    #[schemars(range(min = -1, max = 1))]
    rectus_asymmetry: Option<f32>,
    /// Global volume multiplier, 0.5..1.75.
    volume: Option<f32>,
    /// Bundle regions from the measurements report. Multipliers 0.5..1.75.
    regions: BTreeMap<String, f32>,
    /// Rest distance of free belly guides from the limb axis, independent
    /// of section volume. Keys: shoulder (deltoids), arm, forearm. 0.5..1.25.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    belly_reach: BTreeMap<String, f32>,
    /// Values keyed by full bundle id including side, e.g. biceps_long_left.
    edits: BTreeMap<String, Edit>,
    /// Leave empty to include all bundles on the selected side(s).
    only: BTreeSet<String>,
    pose: Pose,
    /// Optional peak at tick 60. The clip returns to pose at tick 120.
    animate_to: Option<Pose>,
}
impl Settings {
    fn regional_volume(&self, zone: &str) -> f32 {
        self.volume.unwrap_or(1.)
            * self.build.mass()
            * self.regions.get(zone).copied().unwrap_or(1.)
    }

    // Relative muscle mass is authored independently of pose and tissue.
    // Reach the full athletic contour gradually, well before maximal builds.
    fn development(volume: f32) -> f32 {
        sections::smooth((volume - 0.85) / 0.95)
    }

    // Half-width of the abdominal wall in the caller's coordinate units.
    fn wall_span(&self, hip: f32, shoulder: f32) -> f32 {
        (hip * 0.69 + shoulder * 0.297) * self.waist.unwrap_or(1.)
    }
    fn coupled(&self) -> bool {
        self.contact > 0. || self.bone_contact > 0. || self.tendon_glide > 0.
    }
    fn validate(&self, bundles: &[Bundle]) -> Result<()> {
        if [self.contact, self.bone_contact, self.tendon_glide]
            .iter()
            .any(|v| !(0.0..=1.).contains(v))
        {
            return Err(invalid("Contact must be in 0..1"));
        }
        if let Some(w) = self.waist
            && (!self.full_body || !(0.85..=1.25).contains(&w))
        {
            return Err(invalid(
                "Waist requires full_body and a multiplier in 0.85..1.25",
            ));
        }
        for (name, value, min) in [
            ("flank_taper", self.flank_taper, 0.),
            ("rectus_asymmetry", self.rectus_asymmetry, -1.),
        ] {
            if value.is_some_and(|v| !self.full_body || !(min..=1.).contains(&v)) {
                return Err(invalid(format!(
                    "{name} requires full_body and a value in {min}..1"
                )));
            }
        }
        self.pose.validate(self.full_body)?;
        if let Some(p) = self.animate_to {
            p.validate(self.full_body)?;
        }
        let volume = self.volume.unwrap_or(1.);
        if !(0.5..=1.75).contains(&volume) {
            return Err(invalid("Volume must be 0.5..1.75"));
        }
        for (zone, &v) in &self.regions {
            if !bundles.iter().any(|b| b.zone == zone) || !(0.5..=1.75).contains(&v) {
                return Err(invalid(format!(
                    "Unknown region or multiplier outside 0.5..1.75: {zone}"
                )));
            }
        }
        for (zone, &reach) in &self.belly_reach {
            if !matches!(zone.as_str(), "shoulder" | "arm" | "forearm")
                || !(0.5..=1.25).contains(&reach)
            {
                return Err(invalid(format!(
                    "Belly reach requires shoulder, arm or forearm and a factor in 0.5..1.25: {zone}"
                )));
            }
        }
        for id in &self.only {
            if !bundles.iter().any(|b| &b.id == id) {
                return Err(invalid(format!("Unknown or excluded muscle bundle {id}")));
            }
        }
        for (id, e) in &self.edits {
            let bundle = bundles
                .iter()
                .find(|b| &b.id == id)
                .filter(|_| self.only.is_empty() || self.only.contains(id))
                .ok_or_else(|| invalid(format!("Unknown or excluded muscle bundle {id}")))?;
            if e.taper.is_some() && bundle.leg_profile().is_none() {
                return Err(invalid(format!(
                    "Taper requires a profiled leg bundle: {id}"
                )));
            }
            if let Some([proximal, distal]) = e.tendons {
                let limit = if bundle.ankle_guide.is_some() || bundle.wrist.is_some() {
                    0.5
                } else {
                    0.32
                };
                if !(0.02..=0.32).contains(&proximal) || !(0.02..=limit).contains(&distal) {
                    return Err(invalid(format!(
                        "Tendon fractions for {id} must be in 0.02..0.32 proximally and 0.02..{limit} distally"
                    )));
                }
            }
            if e.intersections.is_some() || e.bellies.is_some() {
                if !id.starts_with("rectus_abdominis_") {
                    return Err(invalid(
                        "Intersections and bellies require a rectus abdominis bundle",
                    ));
                }
                let [a, b, c] = e.intersections.unwrap_or(sections::INSCRIPTIONS);
                if [a, b - a, c - b, 1. - c]
                    .iter()
                    .any(|d| !(0.12..=0.52).contains(d))
                    || e.bellies
                        .is_some_and(|v| v.iter().any(|x| !(0.5..=1.5).contains(x)))
                {
                    return Err(invalid(
                        "Each rectus interval must span 0.12..0.52 and each belly must be 0.5..1.5",
                    ));
                }
            }
            e.validate()?;
        }
        Ok(())
    }
}

#[derive(Clone, Copy)]
struct Anchor {
    joint: Joint,
    p: Vec3,
}
impl Anchor {
    fn posed(self, xf: &[Mat4]) -> Vec3 {
        xf[self.joint].transform_point3(self.p)
    }
}

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "snake_case")]
enum Form {
    Fusiform,
    Parallel,
    Convergent,
    Pennate,
    Segmented,
    Tendon,
}

struct Bundle {
    id: String,
    zone: &'static str,
    form: Form,
    path: [Anchor; 4],
    across: Vec3,
    // Short auxiliary slips use alternate mesh rings.
    auxiliary: bool,
    sheet: Option<architecture::Sheet>,
    interspace: Option<[ribs::Rib; 2]>,
    // Distal turn for the long tendons that cross the ankle.
    ankle_guide: Option<[Anchor; 2]>,
    route: Vec<Anchor>,
    wrist: Option<WristRun>,
    // Signed lateral excursions in the local anatomical frame.
    waist_bend: f32,
    dorsal_reach: f32,
    development: f32,
    radii: [f32; 2],
    peak: f32,
    tendons: [f32; 2],
    response: f32,
    /// Proximal run supported by the upper arm, and direction of free bow.
    flexor: bool,
    side: f32,
}

struct Sample {
    xf: Vec<Mat4>,
    frame: motion::Frame,
}

impl Body {
    // Author all paths against the same canonical skeleton before fitting
    // either the pivots or their attachments. Avoid applying the map twice.
    fn fit_trunk_atlas(&mut self, recipe: &Recipe, atlas: &mut [Bundle]) {
        let Some(profile) = recipe.trunk_depth else {
            return;
        };
        let axial = self.fit_trunk(profile);
        for bundle in atlas {
            for anchor in &mut bundle.path {
                if axial[anchor.joint] {
                    anchor.p = profile.point(anchor.p);
                }
            }
            if let Some(pair) = &mut bundle.interspace {
                for rib in pair {
                    profile.rib(rib);
                }
            }
        }
    }
    fn pose_sample(&self, pose: Pose, settings: &Settings) -> Sample {
        let mut rotations = vec![];
        let side = settings.side;
        if settings.full_body {
            self.pose_body(pose, side, &mut rotations);
        }
        for &Arm {
            upper,
            lower,
            blade,
            wrist,
            side: s,
            ..
        } in &self.arms
        {
            if !side.includes(s) {
                continue;
            }

            let humerus = (self.at(lower) - self.at(upper)).normalize();
            let forearm = (self.at(wrist) - self.at(lower)).normalize();
            let hinge = humerus.cross(Vec3::NEG_Z).normalize();
            let rise = pose.raise.to_radians();
            let forward = pose.forward.to_radians();
            let girdle =
                Quat::from_rotation_z(s * rise * 0.26) * Quat::from_rotation_y(s * forward * 0.12);
            let arm = Quat::from_rotation_x(forward)
                * Quat::from_rotation_z(s * rise)
                * Quat::from_axis_angle(humerus, s * pose.twist.to_radians());
            let elbow = Quat::from_axis_angle(hinge, pose.curl.to_radians());
            let roll = Quat::from_axis_angle(forearm, s * pose.roll.to_radians());
            rotations.extend([
                (blade, girdle),
                (upper, girdle.inverse() * arm),
                (lower, elbow),
                (wrist, roll * pose.hand.wrist(s, 0.55)),
            ]);
            if settings.full_body {
                self.pose_hand(wrist, s, pose, &mut rotations);
            }
        }
        // Skin transforms around bind-space pivots, with parent motion already applied.
        let mut xf = Vec::with_capacity(self.pivots.len());
        for (i, pivot) in self.pivots.iter().enumerate() {
            let parent = pivot.parent.map_or(Mat4::IDENTITY, |j| xf[j]);
            let q = rotations
                .iter()
                .find(|(j, _)| *j == i)
                .map_or(Quat::IDENTITY, |(_, q)| *q);
            xf.push(parent * Mat4::from_rotation_translation(q, pivot.p - q * pivot.p));
        }
        Sample {
            xf,
            frame: motion::Frame {
                displacement: Vec3::ZERO,
                rotations,
            },
        }
    }
}
