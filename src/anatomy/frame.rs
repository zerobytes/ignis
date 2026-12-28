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
            let arm = smooth(0.100, 0.121, r + 0.020 * high) * smooth(0.23, 0.32, y);
            let leg = smooth(0.49, 0.34, y);
            let neck = smooth(0.79, 0.87, y);
            let face = smooth(0.865, 0.91, y);
            let jaw = face * smooth(0.95, 0.90, y);
            let rib = smooth(0.585, 0.75, y);
            let belly = blend(f.hips, f.waist, smooth(0.49, 0.59, y));
            let width = blend(
                blend(belly, f.shoulders, rib),
                blend(f.neck, 1., face),
                neck * (1. - smooth(0.04, 0.10, r)),
            );
            let depth = blend(blend(belly, f.chest, rib), blend(f.neck, 1., face), neck);
            let ax = 0.108 + 0.165 * (0.79 - y).max(0.);
            let arm_x = ax * f.shoulders + (r - ax) * f.limb_width;
            // Widen the stance along with the leg when the inner thighs meet.
            let leg_x = r * blend(f.hips, f.limb_width, smooth(0.035, 0.10, r));
            let lateral = blend(blend(r * width, leg_x, leg), arm_x, arm);
            let new_y = y + (f.leg_length - 1.) * y.min(0.50)
                - arm * (f.arm_length - 1.) * (0.79 - y).max(0.);
            let new_z = z * blend(depth, f.limb_width, arm.max(leg))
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
