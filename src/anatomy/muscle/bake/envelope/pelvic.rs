//! Optional adult external volumes in the sacral frame. These are part of
//! the bind surface so a garment fitter can use the same mesh as rendering.
use super::*;
use pelvis::{join, oval};

impl AdultPelvis {
    pub(super) fn apply(&self, grid: &mut Grid, input: &Input) -> Option<Vec3> {
        let s = self.scale.unwrap_or(1.);
        let h = input.recipe.hip_ratio;
        // Anchor the root at the measured pubic surface, including padding.
        let template = (Vec3::new(0., h - 0.037, 0.) - LO) / DX;
        let j = template.round().as_uvec3();
        let z = (1..NZ).find(|&z| grid.field[index(j.x as usize, j.y as usize, z)] > 0.)?;
        let origin = vec3(0., h - 0.037, LO.z + z as f32 * DX);
        let node = |p: Vec3| {
            ((p - LO) / DX)
                .round()
                .max(Vec3::ZERO)
                .as_uvec3()
                .min(UVec3::new(NX as u32, NY as u32, NZ as u32))
        };
        // Cover the largest legal profile, including the blend margin.
        let units = 1800. / s;
        let lo = node(origin + vec3(-65., -175., -83.) / units);
        let hi = node(origin + vec3(65., 70., 87.) / units);
        let depth = 21. * self.pubic_fullness.unwrap_or(1.);
        let half_pad = (input.recipe.pelvis_ratio * 335.).clamp(29., 48.);
        for z in lo.z..hi.z {
            for y in lo.y..hi.y {
                for x in lo.x..hi.x {
                    let p = (LO + vec3(x as f32, y as f32, z as f32) * DX - origin) * units;
                    let pad = oval(p, vec3(0., 14., 7.), vec3(half_pad, 34., depth));
                    let (external, free) = self.external(p);
                    let i = index(x as usize, y as usize, z as usize);
                    // The envelope grid stores positive-inside body units.
                    let support = -join(pad, external, 8. * (1. - free) + 0.5) / units;
                    if support > grid.field[i] {
                        grid.joint[i] = 0;
                    }
                    grid.field[i] = super::contour::union(grid.field[i], support, 7. / units);
                }
            }
        }
        Some(origin)
    }
}
