//! Regional depth in the rest frame. Leave the pelvis, skull and free limbs
//! alone. The shoulder socket stays at its authored anterior offset.
use super::*;

#[derive(Clone, Copy, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TrunkDepth {
    #[schemars(range(min = 0.55, max = 1.5))]
    pub chest: f32,
    #[schemars(range(min = 0.55, max = 1.5))]
    pub waist: f32,
}

impl TrunkDepth {
    pub(super) fn validate(self) -> Result<()> {
        if ![self.chest, self.waist]
            .into_iter()
            .all(|v| (0.55..=1.5).contains(&v))
        {
            return Err(invalid("Chest and waist depth must be in 0.55..1.5"));
        }
        Ok(())
    }
    pub(super) fn factor(self, y: f32) -> f32 {
        let ramp = |a: f32, b: f32| {
            let u = ((y - a) / (b - a)).clamp(0., 1.);
            u * u * (3. - 2. * u)
        };
        let low = 1. + (self.waist - 1.) * ramp(0.51, 0.60);
        let high = 1. + (self.chest - 1.) * (1. - ramp(0.80, 0.88));
        low + (high - low) * ramp(0.635, 0.74)
    }
    pub(super) fn point(self, mut p: Vec3) -> Vec3 {
        p.z *= self.factor(p.y);
        p
    }
    pub(super) fn rib(self, rib: &mut ribs::Rib) {
        rib.front = rib.front.map(|p| self.point(p));
        rib.back = rib.back.map(|p| self.point(p));
    }
}
impl Body {
    pub(super) fn fit_trunk(&mut self, profile: TrunkDepth) -> Vec<bool> {
        let axial: Vec<_> = self
            .pivots
            .iter()
            .map(|p| p.name.starts_with("spine_") || p.name.starts_with("scapula_"))
            .collect();
        for (pivot, &fit) in self.pivots.iter_mut().zip(&axial) {
            if fit {
                pivot.p = profile.point(pivot.p);
            }
        }
        for (p, &owner) in self.shape.positions.iter_mut().zip(&self.shape.owners) {
            if axial[owner] {
                *p = profile.point((*p).into()).into();
            }
        }
        for rib in self.ribs.iter_mut().flatten() {
            profile.rib(rib);
        }
        axial
    }
}
