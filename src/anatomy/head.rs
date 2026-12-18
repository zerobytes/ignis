//! A common skull-local coordinate map for the cranial shell, mandibular
//! pivot, teeth, neck insertions and the facial attachment atlas.
use super::*;

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct Head {
    #[schemars(range(min = 0.84, max = 1.18))]
    pub width: f32,
    #[schemars(range(min = 0.84, max = 1.16))]
    pub height: f32,
    #[schemars(range(min = 0.84, max = 1.18))]
    pub depth: f32,
    #[schemars(range(min = 0.78, max = 1.30))]
    pub jaw_width: f32,
    #[schemars(range(min = 0.80, max = 1.25))]
    pub jaw_height: f32,
    #[schemars(range(min = 0.90, max = 1.16))]
    pub cheek_width: f32,
    /// Forward displacement in fractions of stature at unit skull scale.
    #[schemars(range(min=-0.006,max=0.012))]
    pub projection: f32,
}
impl Default for Head {
    fn default() -> Self {
        Self {
            width: 1.,
            height: 1.,
            depth: 1.,
            jaw_width: 1.,
            jaw_height: 1.,
            cheek_width: 1.,
            projection: 0.,
        }
    }
}
impl Head {
    pub(super) fn validate(self) -> Result<()> {
        for (name, x, min, max) in [
            ("width", self.width, 0.84, 1.18),
            ("height", self.height, 0.84, 1.16),
            ("depth", self.depth, 0.84, 1.18),
            ("jaw_width", self.jaw_width, 0.78, 1.30),
            ("jaw_height", self.jaw_height, 0.80, 1.25),
            ("cheek_width", self.cheek_width, 0.90, 1.16),
            ("projection", self.projection, -0.006, 0.012),
        ] {
            if !(min..=max).contains(&x) {
                return Err(invalid(format!("head.{name} must be {min}..{max}")));
            }
        }
        Ok(())
    }
    pub(super) fn map(self, p: Vec3) -> Vec3 {
        let ease = |t: f32| {
            let u = t.clamp(0., 1.);
            u * u * (3. - 2. * u)
        };
        let lower = ease((0.004 - p.y) / 0.032);
        let cheek = (-((p.y - 0.005) / 0.013).powi(2)).exp() * ease((-p.z + 0.003) / 0.035);
        let face = ease((-p.z - 0.017) / 0.038) * ease((0.035 - p.y) / 0.039);
        vec3(
            p.x * self.width
                * (1. + (self.jaw_width - 1.) * lower + (self.cheek_width - 1.) * cheek),
            p.y * if p.y < 0. {
                self.jaw_height
            } else {
                self.height
            },
            p.z * self.depth - self.projection * face,
        )
    }
}
