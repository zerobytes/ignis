//! Local adult support, evaluated before connective fill. Values in the
//! pelvic frame are millimetres at reference height, positive Z posterior.
use super::*;
use sections::smooth;

const CONTACT_BLEND: f32 = 12.;

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct AdultPelvis {
    anatomy: AdultAnatomy,
    /// Overall external scale, independent of physique.
    #[schemars(range(min = 0.75, max = 1.25))]
    scale: Option<f32>,
    /// Longitudinal extent of the external structures.
    #[schemars(range(min = 0.8, max = 1.2))]
    length: Option<f32>,
    /// Transverse extent of the external structures.
    #[schemars(range(min = 0.8, max = 1.2))]
    width: Option<f32>,
    /// Depth of the pubic pad before regional adipose deposition.
    #[schemars(range(min = 0.7, max = 1.3))]
    pubic_fullness: Option<f32>,
}

pub(super) struct Frame {
    anatomy: AdultAnatomy,
    origin: Vec3,
    inverse: Mat4,
    units: f32,
    half_pad: f32,
    depth: f32,
    length: f32,
    width: f32,
    lift: Quat,
}

impl AdultPelvis {
    pub fn validate(&self) -> Result<()> {
        if !(0.75..=1.25).contains(&self.scale.unwrap_or(1.))
            || !(0.8..=1.2).contains(&self.length.unwrap_or(1.))
            || !(0.8..=1.2).contains(&self.width.unwrap_or(1.))
            || !(0.7..=1.3).contains(&self.pubic_fullness.unwrap_or(1.))
        {
            return Err(invalid(
                "Adult pelvis requires scale 0.75..1.25, length and width 0.8..1.2, pubic_fullness 0.7..1.3",
            ));
        }
        Ok(())
    }

    pub fn frame(&self, input: &Input, sample: &Sample) -> Frame {
        let r = &input.recipe;
        let origin = r.pubic_symphysis() - vec3(0., 0.014, 0.011);
        let xf = sample.xf[0];
        // The sacrum carries the root. Flexing both thighs also lifts
        // the free portion slightly, without moving the pubic attachment.
        let flexion = input.settings.pose.hip.max(0.).to_radians();
        Frame {
            anatomy: self.anatomy,
            origin: xf.transform_point3(origin),
            inverse: xf.inverse(),
            units: 1800. / self.scale.unwrap_or(1.),
            half_pad: (r.pelvis_ratio * 335.).clamp(29., 48.),
            depth: 21. * self.pubic_fullness.unwrap_or(1.),
            length: self.length.unwrap_or(1.),
            width: self.width.unwrap_or(1.),
            lift: Quat::from_rotation_x(-0.82 * flexion),
        }
    }
}

fn oval(p: Vec3, center: Vec3, radii: Vec3) -> f32 {
    (((p - center) / radii).length() - 1.) * radii.min_element()
}

fn join(a: f32, b: f32, radius: f32) -> f32 {
    a.min(b) - (radius - (a - b).abs()).max(0.).powi(2) / (4. * radius)
}

impl Frame {
    pub fn contains_row(&self, row: Vec3) -> bool {
        let p = (row - self.origin).abs() * self.units;
        p.y < 220. && p.z < 220.
    }

    // Distance to the external support and how freely it can move
    // relative to the underlying thigh. The upper root remains attached.
    fn external(&self, local: Vec3) -> (f32, f32) {
        let stretch = vec3(self.width, self.length, 1.);
        let q = local / stretch;
        match self.anatomy {
            AdultAnatomy::Penile => {
                let t = (-q.y / 71.).clamp(0., 1.);
                let axis = vec3(0., -71. * t, -12. - 31. * (1. - (1. - t).powi(3)));
                let shaft = (q - axis).length() - (15. - 2. * t + 1.5 * smooth((t - 0.73) / 0.22));
                let mut sac = f32::INFINITY;
                for s in [-1., 1.] {
                    let lobe = oval(q, vec3(9. * s, -40. + 2. * s, -4.), vec3(16., 34., 20.));
                    sac = join(sac, lobe, 9.);
                }
                (join(shaft, sac, 4.), smooth((-q.y - 6.) / 46.))
            }
            AdultAnatomy::Vulvar => {
                let t = ((-q.y + 2.) / 49.).clamp(0., 1.);
                let axis = vec3(10.5 - 4. * t, 2. - 49. * t, -10. + 32. * t * t);
                let delta = vec3(q.x.abs(), q.y, q.z) - axis;
                let fold = (delta * vec3(1., 0.85, 0.75)).length() - (11. - 3. * t);
                // Keep the paired folds on a common perineal bed.
                let bed = oval(q, vec3(0., -20., 25.), vec3(17., 31., 22.));
                (join(bed, fold, 4.), 0.)
            }
        }
    }

    // The medial thigh bears against the combined volume. Following the
    // distance to each lobe here stamps a negative of each into the leg.
    // Use a broad transverse contact patch and run it out gradually along
    // the leg. The finer distance field still defines the free surface.
    fn clearance(&self, q: Vec3, along: f32, cell: f32, free: f32, external: f32) -> f32 {
        let gap = 2.25 * cell + 1.5;
        let span = 25. * self.width + gap;
        let dz = q.z + 12.;
        let depth = if dz > 0. { 42. } else { 69. };
        // Release the posterior side earlier so the patch cannot cut
        // through the whole depth of a flexed pair of adductors.
        let axial = smooth((along - 38.) / 88.);
        let radius = span * (1. - (dz / depth).powi(2)) - (span + CONTACT_BLEND) * axial;
        // Retain a grid-resolvable gap even at the tip or for a narrow
        // profile where the fitted patch alone could miss the surface.
        let patch = -join(q.x.abs() - radius, external - gap, CONTACT_BLEND);
        // Keep the proximal attachment intact. Negative distances below
        // the contact patch let the ordinary inter-thigh plane take over.
        join(patch, (free - 0.55) * 40., CONTACT_BLEND)
    }

    /// Apply the inter-thigh partition to the legs only. Compose the
    /// pelvic support afterwards, replacing that bound wherever the new
    /// structure crosses the midline. All returned distances are in cells.
    pub fn compose(
        &self,
        point: Vec3,
        pitch: f32,
        base: f32,
        limit: f32,
        gain: f32,
    ) -> Option<(f32, f32, f32)> {
        let p = self.inverse.transform_vector3(point - self.origin) * self.units;
        if p.x.abs() > 95. {
            return None;
        }
        let cell = pitch * self.units;
        let pad = oval(p, vec3(0., 14., 7.), vec3(self.half_pad, 34., self.depth));
        // Fade across the *projected* footprint. A radial attenuation
        // alone starts depositing fat again in front of the free surface,
        // leaving a second, disconnected rim at higher percentages.
        let q = match self.anatomy {
            AdultAnatomy::Penile => self.lift * p,
            AdultAnatomy::Vulvar => p,
        };
        let (external, free) = self.external(q);
        let lateral = q.x.abs() / self.width;
        let along = -q.y / self.length;
        let space = match self.anatomy {
            AdultAnatomy::Penile => self.clearance(q, along, cell, free, external),
            AdultAnatomy::Vulvar => f32::NEG_INFINITY,
        };
        // Keep the deposition shadow longer than the pressure patch.
        // At high flexion its far end lies in front of the moving tip.
        let relief = smooth((72. - lateral) / 55.)
            * smooth((along + 30. - lateral * 0.36) / 60.)
            * smooth((165. - along) / 72.)
            * smooth((95. - q.z) / 68.);
        if pad.min(external) > 48. && relief == 0. && space <= -CONTACT_BLEND {
            return None;
        }
        let trunk = join(base * cell, pad, 13.);
        let inside = -join(-trunk, -space, CONTACT_BLEND);
        let d = join(inside, external, 8. * (1. - free) + 0.5) / cell;
        let allowance = (1.5 + 110. * (1. - relief)) / cell;
        let mut bound = limit.min((external - 1.5) / cell);
        if relief > 0. {
            bound = bound.max(d - allowance);
        }
        bound = bound.max(space.min(external - 1.5) / cell).min(d);
        let weight = if bound >= 0. {
            0.
        } else {
            // Ease the deposition rate down before the hard contact
            // limit, or the fat builds a lip around the edge of the patch.
            gain * (1. - relief) * smooth(-space / CONTACT_BLEND)
        };
        Some((d, bound, weight))
    }
}
