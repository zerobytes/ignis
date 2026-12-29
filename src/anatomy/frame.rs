//! A continuous rest-space warp shared by bones, muscle paths and attachments.
use super::*;
use crate::{
    engine::Engine,
    extensions::{self, CommandKind},
};
use serde_json::{Value, json};

#[derive(Clone, Copy, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RestFrame {
    pub shoulders: f32,
    pub chest: f32,
    pub waist: f32,
    pub hips: f32,
    pub limb_width: f32,
    pub arm_length: f32,
    pub leg_length: f32,
    pub neck: f32,
    pub head_forward: f32,
    pub jaw: f32,
    /// Vertical drop of the head and rise of the shoulder girdle in stature units.
    #[serde(default)]
    pub head_drop: f32,
    #[serde(default)]
    pub shoulder_lift: f32,
    /// Additional arm cross-section relative to limb width, strongest below the shoulder.
    #[serde(default)]
    pub arm_bulk: f32,
    /// Outward offset of each ankle as a fraction of source stature.
    #[serde(default)]
    pub stance: f32,
    /// Lateral offset at the elbow, shared with the distal arm.
    #[serde(default)]
    pub arm_outset: f32,
}
fn blend(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}
fn smooth(a: f32, b: f32, t: f32) -> f32 {
    let x = ((t - a) / (b - a)).clamp(0., 1.);
    x * x * (3. - 2. * x)
}
impl RestFrame {
    /// Neutral A stance, centred at ground level. Height is the source stature.
    pub fn reshape(&self, positions: &mut [[f32; 3]], height: f32) -> Result<()> {
        let f = *self;
        if !(0.001..=1e5).contains(&height)
            || !(0.0..=0.065).contains(&f.head_drop)
            || !(0.0..=0.05).contains(&f.shoulder_lift)
            || !(0.0..=0.65).contains(&f.arm_bulk)
            || !(0.0..=0.04).contains(&f.arm_outset)
            || !(0.0..=0.09).contains(&f.stance)
            || !(-0.08..=0.1).contains(&f.head_forward)
            || [
                f.shoulders,
                f.chest,
                f.waist,
                f.hips,
                f.limb_width,
                f.arm_length,
                f.leg_length,
                f.neck,
                f.jaw,
            ]
            .iter()
            .any(|v| !(0.65..=1.8).contains(v))
            || positions
                .iter()
                .flatten()
                .any(|v| !(-2. * height..=2. * height).contains(v))
        {
            return Err(invalid(
                "Invalid rest frame or out-of-range source coordinates",
            ));
        }
        for p in positions {
            let [x, y, z] = p.map(|c| c / height);
            let r = x.abs();
            let high = smooth(0.57, 0.78, y);
            // The medial flexors pass closer to the midline near the elbow.
            // Keep their bellies in the arm frame instead of stretching them
            // between the waist and the translated forearm.
            let elbow = smooth(0.51, 0.59, y) * (1. - smooth(0.64, 0.71, y));
            let reach = (0.020 * high).max(0.014 * elbow);
            let arm = smooth(0.100, 0.121, r + reach) * smooth(0.23, 0.32, y);
            let leg = smooth(0.49, 0.34, y);
            // Keep the scapular side of the upper back on the rib cage.
            // Translate the whole lower face together, including the chin.
            let posterior = smooth(0.005, 0.047, z);
            let neck = smooth(0.735, 0.871, y) * (1. - posterior * (1. - smooth(0.84, 0.915, y)));
            let face = smooth(0.823, 0.872, y);
            let jaw = face * smooth(0.954, 0.894, y) * (1. - posterior);
            let rib = smooth(0.585, 0.75, y);
            let belly = blend(f.hips, f.waist, smooth(0.49, 0.59, y));
            let width = blend(
                blend(belly, f.shoulders, rib),
                blend(f.neck, 1., face),
                neck * (1. - smooth(0.04, 0.10, r)),
            );
            let depth = blend(blend(belly, f.chest, rib), blend(f.neck, 1., face), neck);
            let ax = 0.108 + 0.165 * (0.79 - y).max(0.);
            let bulk = f.arm_bulk * smooth(0.83, 0.73, y);
            let arm_x = ax * f.shoulders
                + (r - ax) * f.limb_width * (1. + bulk)
                + f.arm_outset * smooth(0.795, 0.65, y);
            // Widen the stance along with the leg when the inner thighs meet.
            let leg_x = r * blend(f.hips, f.limb_width, smooth(0.035, 0.10, r));
            let spread = f.stance * smooth(0.52, 0.065, y) * smooth(0., 0.034, r);
            let lateral = blend(blend(r * width, leg_x, leg) + spread, arm_x, arm);
            // Lift the shoulder into the neck, fading before the mandible.
            let girdle = smooth(0.64, 0.83, y)
                * (1. - smooth(0.826, 0.91, y))
                * (1. - smooth(0.027, 0.117, r))
                * (0.25 + 0.75 * posterior);
            let drop = neck * f.head_drop;
            let new_y = y - drop + girdle * f.shoulder_lift + (f.leg_length - 1.) * y.min(0.50)
                - arm * (f.arm_length - 1.) * (0.79 - y).max(0.);
            let arm_center = blend(-0.024, 0.023, smooth(0.45, 0.72, y));
            let new_z = z * blend(depth, f.limb_width, arm.max(leg))
                + arm * bulk * (z - arm_center) * f.limb_width
                - neck * f.head_forward
                - jaw * (f.jaw - 1.) * 0.035;
            *p = [
                x.signum() * lateral * blend(1., f.jaw, jaw) * height,
                new_y * height,
                new_z * height,
            ];
        }
        Ok(())
    }
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Input {
    frame: RestFrame,
    height: f32,
    positions: Vec<[f32; 3]>,
}
pub(super) struct Tool;
impl CommandKind for Tool {
    fn description(&self) -> &str {
        "Reshape neutral A-stance rest points with a shared humanoid frame. Use anatomy.templates builds, +Y up, -Z forward."
    }
    fn schema(&self) -> Value {
        extensions::schema_of::<Input>()
    }
    fn execute(&self, _: &mut Engine, params: &Value) -> Result<Value> {
        let mut input: Input = extensions::parse(params, "anatomy.frame")?;
        if !(1..=131072).contains(&input.positions.len()) {
            return Err(invalid("Invalid rest frame point count"));
        }
        input.frame.reshape(&mut input.positions, input.height)?;
        Ok(json!({"positions":input.positions}))
    }
}
