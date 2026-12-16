//! Optional adult external volumes in the sacral frame. These are part of
//! the bind surface so a garment fitter can use the same mesh as rendering.
use super::*;
use sections::smooth;

#[derive(Clone, Copy, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
enum Anatomy {
    Penile,
    Vulvar,
}

#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct Pelvis {
    anatomy: Anatomy,
    /// External volume scale relative to the template, 0.75..1.25.
    #[schemars(range(min = 0.75, max = 1.25))]
    scale: Option<f32>,
}

impl Pelvis {
    pub(super) fn validate(&self) -> Result<()> {
        if !(0.75..=1.25).contains(&self.scale.unwrap_or(1.)) {
            return Err(invalid("Adult pelvic scale must be 0.75..1.25"));
        }
        Ok(())
    }
    pub(super) fn apply(&self, grid: &mut Grid, input: &Input) {
        let s = self.scale.unwrap_or(1.);
        let h = input.recipe.hip_ratio;
        // Anchor the root at the measured pubic surface, including padding.
        let template = (Vec3::new(0., h - 0.037, 0.) - LO) / DX;
        let j = template.round().as_uvec3();
        let Some(z) = (1..NZ).find(|&z| grid.field[index(j.x as usize, j.y as usize, z)] > 0.)
        else {
            return;
        };
        let origin = vec3(0., h - 0.037, LO.z + z as f32 * DX);
        let node = |p: Vec3| {
            ((p - LO) / DX)
                .round()
                .max(Vec3::ZERO)
                .as_uvec3()
                .min(UVec3::new(NX as u32, NY as u32, NZ as u32))
        };
        let lo = node(origin + vec3(-0.037, -0.085, -0.047) * s);
        let hi = node(origin + vec3(0.037, 0.042, 0.06) * s);
        for z in lo.z..hi.z {
            for y in lo.y..hi.y {
                for x in lo.x..hi.x {
                    let p = (LO + vec3(x as f32, y as f32, z as f32) * DX - origin) * (1000. / s);
                    let oval = |centre: Vec3, r: Vec3| {
                        (1. - ((p - centre) / r).length()) * r.min_element()
                    };
                    let mound = oval(vec3(0., 4., 5.), vec3(23., 21., 11.));
                    let union = super::contour::union;
                    let shape = match self.anatomy {
                        Anatomy::Penile => {
                            let sac = oval(vec3(0., -28., 6.), vec3(14., 19., 14.));
                            let t = ((-p.y - 1.) / 42.).clamp(0., 1.);
                            let axis = vec3(0., -1. - t * 42., -5. - smooth(t) * 12.);
                            let shaft = 9.4 - (p - axis).length();
                            union(mound, union(sac, shaft, 3.), 4.)
                        }
                        Anatomy::Vulvar => {
                            let mut q = p;
                            q.x = q.x.abs();
                            let t = ((-q.y - 5.) / 28.).clamp(0., 1.);
                            let fold = vec3(5.5 - 2. * t, -5. - t * 28., 1. + t * t * 22.);
                            let side = 7.5 - ((q - fold) * vec3(1., 0.81, 0.84)).length();
                            union(mound, side, 3.)
                        }
                    };
                    let i = index(x as usize, y as usize, z as usize);
                    let support = shape * s * 0.001;
                    if support > grid.field[i] {
                        grid.joint[i] = 0;
                    }
                    grid.field[i] = union(grid.field[i], support, 0.004 * s);
                }
            }
        }
    }
}
