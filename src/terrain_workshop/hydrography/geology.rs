//! A static interpretation of a formed channel, in watershed metres. The
//! resistant surface limits incision before mobile sediment covers the cut.
use super::*;

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Lithology {
    #[default]
    Granite,
    Basalt,
    Gneiss,
    Sandstone,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct Geology {
    /// Colonization potential on stable emergent blocks.
    pub moss_cover: f64,
    pub seed: u32,
    pub rock: Lithology,
    /// Fractional variation of the local soil mantle.
    pub soil_variation: f64,
    /// Upper bound for deposits retained inside the channel.
    pub deposit_m: f64,
    /// Representative spacing of jointed outcrops.
    pub outcrop_scale_m: f64,
    /// Optional fixed stones in surface runtime. Candidate spacing in metres.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stone_spacing_m: Option<f64>,
    /// Upper envelope of jointed blocks, independent of the candidate grid.
    pub boulder_diameter_m: f64,
    /// Fixed subdivision (0..2) or diameter-based refinement (3).
    pub stone_detail: u8,
}
impl Default for Geology {
    fn default() -> Self {
        Self {
            moss_cover: 0.,
            seed: 13,
            rock: Lithology::Granite,
            soil_variation: 0.65,
            deposit_m: 0.48,
            outcrop_scale_m: 7.,
            stone_spacing_m: None,
            boulder_diameter_m: 2.4,
            stone_detail: 1,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Serialize)]
pub struct Bed {
    pub soil_depth_m: f32,
    pub deposit_m: f32,
    pub exposure: f32,
    pub gravel: f32,
    pub cover: f32,
}

impl Bed {
    pub(crate) fn accumulate(&mut self, other: Self, t: f32) {
        self.soil_depth_m += other.soil_depth_m * t;
        self.deposit_m += other.deposit_m * t;
        self.exposure += other.exposure * t;
        self.gravel += other.gravel * t;
        self.cover += other.cover * t;
    }
}

fn smooth(x: f64) -> f64 {
    let t = x.clamp(0., 1.);
    t * t * (3. - 2. * t)
}

pub(super) struct BankPosition {
    pub inner: f64,
    pub margin: f64,
}

impl Geology {
    pub(super) fn validate(self) -> Result<()> {
        if self
            .stone_spacing_m
            .is_some_and(|s| !(0.75..=1000.).contains(&s))
            || !(0.25..=8.).contains(&self.boulder_diameter_m)
            || self.stone_detail > 3
        {
            return Err(invalid(
                "River stones require stone_spacing_m 0.75..1000, boulder_diameter_m 0.25..8 and stone_detail 0..3",
            ));
        }
        if !(0. ..=1.).contains(&self.moss_cover)
            || !(0. ..=1.).contains(&self.soil_variation)
            || !(0. ..=100.).contains(&self.deposit_m)
            || !(0.5..=1000.).contains(&self.outcrop_scale_m)
        {
            return Err(invalid(
                "Channel geology requires moss_cover and soil_variation 0..1, deposit_m 0..100 and outcrop_scale_m 0.5..1000",
            ));
        }
        Ok(())
    }

    pub(super) fn shape(
        self,
        form: ChannelForm,
        point: DVec2,
        potential: f64,
        grade: f64,
        BankPosition { inner, margin }: BankPosition,
        fade: f64,
    ) -> (f64, Bed) {
        let seed = u64::from(self.seed);
        let p = DVec3::new(point.x, 0., point.y) / self.outcrop_scale_m;
        let province = noise(p * 0.16, seed);
        let patch = noise(p, seed + 1);
        let grain = noise(p * 2.7, seed + 2);
        // Neighbouring exposures share the same fabric across the valley.
        let strike = p.x * 0.83 + p.z * 0.56 + 0.33 * patch;
        let ridge = match self.rock {
            Lithology::Granite => 0.75 * patch + 0.25 * grain,
            Lithology::Basalt => (patch * 2. + 0.3 * grain).clamp(-1., 1.),
            Lithology::Gneiss => 0.55 * patch + 0.45 * (strike * 5. + grain).sin(),
            Lithology::Sandstone => 0.65 * (strike * 3.5).sin() + 0.35 * patch,
        };
        let thinning = (0.58 * grade + 0.56 * province + 0.69 * ridge).clamp(-1., 1.);
        let soil = form.soil_depth_m * (1. - self.soil_variation * thinning);
        let gross =
            (potential.min(soil) + (potential - soil).max(0.) * form.bedrock_erodibility) * fade;
        // Inside bends accumulate bars. Protect the thalweg and taper to
        // zero at the dry rim. Steep reaches tend to export fine material.
        let shelter = (0.45 * margin + 0.8 * inner + 0.26 * patch + 0.14 * grain).clamp(0., 1.);
        let deposit =
            (self.deposit_m * shelter * (1. - 0.86 * grade)).min(gross * (0.12 + 0.76 * margin));
        let exposure = smooth(1. + (gross - soil) / 0.12) * (1. - smooth(deposit / 0.065));
        let gravel =
            (0.32 + 0.6 * grade + 0.26 * patch - 0.36 * inner + 0.14 * grain).clamp(0., 1.);
        let cover = smooth(gross / (0.09 + 0.12 * form.soil_depth_m.min(3.)));
        (
            gross - deposit,
            Bed {
                soil_depth_m: soil as f32,
                deposit_m: deposit as f32,
                exposure: exposure as f32,
                gravel: gravel as f32,
                cover: cover as f32,
            },
        )
    }
}
