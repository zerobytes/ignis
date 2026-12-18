//! Shared external fitting geometry. Distances use reference millimetres
//! at 1.8 m stature, with +X towards anatomical left and +Z posterior.
use super::*;
use sections::smooth;

#[derive(Clone, Copy, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct AdultPelvis {
    pub anatomy: AdultAnatomy,
    /// Overall external scale, independent of physique.
    #[schemars(range(min = 0.75, max = 1.25))]
    pub scale: Option<f32>,
    /// Longitudinal extent of the external structures.
    #[schemars(range(min = 0.8, max = 1.2))]
    pub length: Option<f32>,
    /// Transverse extent of the external structures.
    #[schemars(range(min = 0.8, max = 1.2))]
    pub width: Option<f32>,
    /// Depth of the pubic pad before regional adipose deposition.
    #[schemars(range(min = 0.7, max = 1.3))]
    pub pubic_fullness: Option<f32>,
    /// Local multipliers for the penile profile only.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub penile: Option<Penile>,
    /// Local multipliers for the vulvar profile only.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub vulvar: Option<Vulvar>,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub(super) struct Penile {
    /// Length along the downward axis from the fixed root.
    #[schemars(range(min = 0.6, max = 1.5))]
    pub shaft_length: f32,
    /// Shaft cross section, independent of the scrotal lobes.
    #[schemars(range(min = 0.7, max = 1.3))]
    pub shaft_diameter: f32,
    /// Linear scale of both lobes about their common attachment.
    #[schemars(range(min = 0.7, max = 1.3))]
    pub scrotal_scale: f32,
}
impl Default for Penile {
    fn default() -> Self {
        Self {
            shaft_length: 1.,
            shaft_diameter: 1.,
            scrotal_scale: 1.,
        }
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub(super) struct Vulvar {
    /// Transverse thickness of the labia majora.
    #[schemars(range(min = 0.7, max = 1.3))]
    labial_thickness: f32,
    /// Centre spacing of the outer folds.
    #[schemars(range(min = 0.8, max = 1.2))]
    labial_spacing: f32,
    /// Anterior prominence of the anatomical left fold.
    #[schemars(range(min = 0.6, max = 1.4))]
    left_projection: f32,
    /// Anterior prominence of the anatomical right fold.
    #[schemars(range(min = 0.6, max = 1.4))]
    right_projection: f32,
}
impl Default for Vulvar {
    fn default() -> Self {
        Self {
            labial_thickness: 1.,
            labial_spacing: 1.,
            left_projection: 1.,
            right_projection: 1.,
        }
    }
}

pub(super) fn oval(p: Vec3, center: Vec3, radii: Vec3) -> f32 {
    (((p - center) / radii).length() - 1.) * radii.min_element()
}

pub(super) fn join(a: f32, b: f32, radius: f32) -> f32 {
    a.min(b) - (radius - (a - b).abs()).max(0.).powi(2) / (4. * radius)
}

impl AdultPelvis {
    pub(super) fn validate(&self) -> Result<()> {
        if !(0.75..=1.25).contains(&self.scale.unwrap_or(1.))
            || !(0.8..=1.2).contains(&self.length.unwrap_or(1.))
            || !(0.8..=1.2).contains(&self.width.unwrap_or(1.))
            || !(0.7..=1.3).contains(&self.pubic_fullness.unwrap_or(1.))
        {
            return Err(invalid(
                "Adult pelvis requires scale 0.75..1.25, length and width 0.8..1.2, pubic_fullness 0.7..1.3",
            ));
        }
        if matches!(self.anatomy, AdultAnatomy::Penile) && self.vulvar.is_some()
            || matches!(self.anatomy, AdultAnatomy::Vulvar) && self.penile.is_some()
        {
            return Err(invalid("Adult pelvis shape controls must match anatomy"));
        }
        if let Some(p) = self.penile
            && (!(0.6..=1.5).contains(&p.shaft_length)
                || !(0.7..=1.3).contains(&p.shaft_diameter)
                || !(0.7..=1.3).contains(&p.scrotal_scale))
        {
            return Err(invalid(
                "Expected shaft_length 0.6..1.5, shaft_diameter and scrotal_scale 0.7..1.3",
            ));
        }
        if let Some(v) = self.vulvar
            && (!(0.7..=1.3).contains(&v.labial_thickness)
                || !(0.8..=1.2).contains(&v.labial_spacing)
                || !(0.6..=1.4).contains(&v.left_projection)
                || !(0.6..=1.4).contains(&v.right_projection))
        {
            return Err(invalid(
                "Expected labial_thickness 0.7..1.3, labial_spacing 0.8..1.2, left_projection and right_projection 0.6..1.4",
            ));
        }
        Ok(())
    }

    // Smoothly localize meshing detail to the external folds.
    pub(super) fn fold_weight(&self, p: Vec3) -> f32 {
        let q = p / vec3(self.width.unwrap_or(1.), self.length.unwrap_or(1.), 1.);
        smooth((58. - q.x.abs()) / 30.)
            * smooth((65. - (q.y + 22.).abs()) / 30.)
            * smooth((67. - q.z.abs()) / 32.)
    }

    /// Signed distance and fraction free from the root attachment.
    pub(super) fn external(&self, local: Vec3) -> (f32, f32) {
        let q = local / vec3(self.width.unwrap_or(1.), self.length.unwrap_or(1.), 1.);
        match self.anatomy {
            AdultAnatomy::Penile => {
                let p = self.penile.unwrap_or_default();
                let length = 71. * p.shaft_length;
                let t = (-q.y / length).clamp(0., 1.);
                let axis = vec3(0., -length * t, -12. - 31. * (1. - (1. - t).powi(3)));
                let shaft = (q - axis).length()
                    - p.shaft_diameter * (15. - 2. * t + 1.5 * smooth((t - 0.73) / 0.22));
                let mut sac = f32::INFINITY;
                let anchor = vec3(0., -6., -4.);
                for s in [-1., 1.] {
                    let centre = anchor + vec3(9. * s, -34. + 2. * s, 0.) * p.scrotal_scale;
                    let lobe = oval(q, centre, vec3(16., 34., 20.) * p.scrotal_scale);
                    sac = join(sac, lobe, 9.);
                }
                (join(shaft, sac, 4.), smooth((-q.y - 6.) / 46.))
            }
            AdultAnatomy::Vulvar => {
                let v = self.vulvar.unwrap_or_default();
                // Both folds root on one bed. Grow their anterior halves
                // independently, keeping the posterior attachment fixed.
                let t = ((-q.y + 3.) / 52.).clamp(0., 1.);
                let belly = 4. * t * (1. - t);
                let x = (9. + 3. * belly - 3. * t) * v.labial_spacing;
                let z = -8. + 30. * t * t;
                let r = 9. + 3. * belly - 2. * t;
                let fold = |side: f32, projection: f32| {
                    let depth = (11. + 5. * belly) * projection;
                    let axis = vec3(side * x, 3. - 52. * t, z - 0.5 * depth);
                    oval(
                        q,
                        axis,
                        vec3(r * v.labial_thickness, r * 1.3, 11. + 0.5 * depth),
                    )
                };
                let pair = join(
                    fold(1., v.left_projection),
                    fold(-1., v.right_projection),
                    3.,
                );
                let bed = oval(q, vec3(0., -19., 12.), vec3(21., 33., 24.));
                (join(bed, pair, 5.), 0.)
            }
        }
    }
}
