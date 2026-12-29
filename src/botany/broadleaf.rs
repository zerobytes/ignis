//! One canonical, two-sided blade per recipe. Coordinates are fractions of
//! length, so age, seed and the order in which trees load cannot change it.
use super::*;
use crate::materials::recipe::{Fixed, NormalFilter, Procedural, Recipe as Tile, Sample};
use std::f32::consts::{PI, TAU};

/// Outline of a shared pinnately veined blade in its own unit frame.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Contour {
    #[default]
    Ovate,
    Elliptic,
    Obovate,
    Cordate,
    Deltoid,
    Lobed,
}

impl Contour {
    fn default_shape(&self) -> bool {
        *self == Self::Ovate
    }
    pub const OPTIONS: [(Self, &'static str); 6] = [
        (Self::Ovate, "Oval"),
        (Self::Elliptic, "Elíptico"),
        (Self::Obovate, "Obovado"),
        (Self::Cordate, "Cordiforme"),
        (Self::Deltoid, "Triangular"),
        (Self::Lobed, "Lobado"),
    ];
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct Broadleaf {
    #[serde(skip_serializing_if = "Contour::default_shape")]
    pub contour: Contour,
    pub width_ratio: f32,
    pub vein_pairs: u8,
    pub serration: f32,
    pub thickness_mm: f32,
    pub wax: f32,
    pub fuzz: f32,
}
impl Default for Broadleaf {
    fn default() -> Self {
        Self {
            contour: Contour::Ovate,
            width_ratio: 0.57,
            vein_pairs: 12,
            serration: 0.065,
            thickness_mm: 0.22,
            wax: 0.42,
            fuzz: 0.08,
        }
    }
}
impl Broadleaf {
    pub(super) fn validate(self) -> Result<()> {
        if !(0.15..=0.9).contains(&self.width_ratio)
            || !(4..=20).contains(&self.vein_pairs)
            || !(0.0..=0.14).contains(&self.serration)
            || !(0.03..=2.0).contains(&self.thickness_mm)
            || ![self.wax, self.fuzz]
                .into_iter()
                .all(|x| (0.0..=1.0).contains(&x))
        {
            return Err(invalid("Invalid broadleaf dimensions, venation or surface"));
        }
        Ok(())
    }
    fn radius(self, t: f32) -> f32 {
        let t = t.clamp(0., 1.);
        let belly = (PI * t).sin().max(0.);
        let tip = ((t - 0.79) / 0.21).clamp(0., 1.);
        let width = match self.contour {
            Contour::Ovate => belly.powf(0.64) * (1.18 - 0.45 * t) * (1. - 0.38 * tip),
            Contour::Elliptic => belly.powf(0.72) * (1.04 - 0.08 * t) * (1. - 0.22 * tip),
            Contour::Obovate => belly.powf(0.48) * (0.73 + 0.47 * t),
            Contour::Cordate => belly.powf(0.43) * (1.32 - 0.87 * t) * (1. - 0.7 * tip),
            Contour::Deltoid => (t / 0.29).min((1. - t) / 0.71).powf(0.83) * (1. - 0.28 * tip),
            Contour::Lobed => belly.powf(0.46) * (0.76 + 0.42 * t),
        };
        self.width_ratio * 0.5 * width
    }
    // Veins fan from the rib towards the apex. Keep this field identical
    // for the physical pleats, tooth tips and optical thickness map.
    fn phase(self, t: f32, y: f32) -> f32 {
        let d = y.abs() / self.width_ratio;
        f32::from(self.vein_pairs) * (t - 0.31 * d - 0.14 * d * d) + 0.13 * y.signum()
    }
    pub(super) fn geometry(self, fine: bool) -> meshes::Geometry {
        let rows = if self.contour == Contour::Lobed {
            usize::from(self.vein_pairs) * if fine { 12 } else { 3 }
        } else if fine {
            usize::from(self.vein_pairs) * 8
        } else {
            8
        };
        let cols = if fine { 6 } else { 2 };
        let mut positions = vec![];
        let mut triangles = vec![];
        for i in 0..=rows {
            let x = i as f32 / rows as f32;
            let t = ((x - 0.055) / 0.945).max(0.);
            for j in 0..=cols {
                let v = 2. * j as f32 / cols as f32 - 1.;
                let radius = self.radius(t).max(if x < 0.5 { 0.009 } else { 0.001 });
                let tooth = (self.phase(t, radius * v.signum()) * 2.).rem_euclid(1.);
                let saw = (tooth / 0.72).min((1. - tooth) / 0.28);
                // Cut each sinus between lateral veins, retaining a round lobe
                // at each vein end. The petiole stays fixed at the origin.
                let margin = match self.contour {
                    Contour::Lobed => {
                        let phase = self.phase(t, radius * v.signum());
                        let sinus = (0.5 - 0.5 * (TAU * phase).cos()).powf(1.65);
                        1. - 0.38 * sinus * (PI * t).sin().max(0.).sqrt()
                    }
                    _ => 1.,
                };
                let x = if self.contour == Contour::Cordate {
                    x - 0.118
                        * v.abs().powf(1.4)
                        * (-((t - 0.115) / 0.135).powi(2)).exp()
                        * (t / 0.08).min(1.)
                } else {
                    x
                };
                let y = v
                    * margin
                    * radius
                    * (1. + 0.048 * v)
                    * (1. + self.serration * (saw - 0.48) * v.powi(4));
                let pleat = if fine {
                    0.005 * (TAU * self.phase(t, y)).cos() * v.abs()
                } else {
                    0.
                };
                let z = 0.068 * (PI * x).sin() - 0.088 * x * x
                    + y * (0.29 * x - 0.09)
                    + y.abs() * (0.23 - 0.14 * v.abs())
                    + pleat
                    + 0.012 * v.powi(4) * (17. * t + v).sin() * radius * 3.;
                let a = positions.len() as u32;
                positions.push([x, y, z]);
                if i > 0 && j > 0 {
                    let b = a - cols as u32 - 1;
                    triangles.extend([[b - 1, a - 1, a], [b - 1, a, b]]);
                }
            }
        }
        meshes::Geometry {
            positions,
            triangles,
            material_coordinates: None,
            material_edge: None,
        }
    }
    pub(super) fn transmission(self) -> f32 {
        (-2.55 * self.thickness_mm).exp()
    }
    fn texel(self, x: f32, y: f32) -> Sample {
        let t = ((x - 0.055) / 0.945).clamp(0., 1.);
        let v = (y.abs() / self.radius(t).max(0.009)).min(1.);
        let phase = self.phase(t, y);
        let vein = ((phase + 0.5).rem_euclid(1.) - 0.5).abs();
        let rib = (-(y / (0.003 + 0.008 * (1. - t))).powi(2)).exp();
        let lateral = (-(vein / 0.053).powi(2)).exp() * (1. - 0.54 * v);
        let fine =
            (0.5 + 0.5 * (TAU * (y * 71. + phase * 2.1 + 0.18 * (x * 170.).sin())).cos()).powi(10);
        let vascular = rib.max(lateral * 0.74).max(fine * 0.12);
        let grain = ((x * 253. + y * 139.).sin() * (y * 317. - x * 173.).cos()
            + (x * 743. + y * 367.).cos())
            * 0.023;
        let pleat = (TAU * phase).cos() * (1. - rib);
        let light = 0.94
            + 0.07 * pleat
            + 0.09 * v
            + grain
            + 0.06 * (x * 27. + y * 16.).sin() * (y * 44.).cos();
        let pigment = light + 0.44 * vascular;
        let fuzz = self.fuzz * (0.32 + v * v * 0.68);
        let rough = (0.65 - 0.42 * self.wax + 0.28 * fuzz + grain - 0.06 * vascular).clamp(0.2, 1.);
        let depth = self.thickness_mm * (1. + 2.35 * rib + 0.85 * lateral - 0.17 * v + grain);
        Sample {
            color_roughness: [
                pigment + 0.25 * vascular + 0.06 * v,
                pigment,
                light + 0.28 * vascular + fuzz * 0.24,
                rough,
            ],
            response: [
                0.,
                0.43 + 0.15 * pleat + 0.34 * vascular + grain * (1. + fuzz),
                1.,
                1.,
            ],
            emission: [0., 0., 0., (-2.55 * depth).exp()],
        }
    }
    pub(super) fn program(self) -> Arc<Procedural> {
        use std::sync::{Mutex, Weak};
        static CACHE: Mutex<Vec<(Broadleaf, Weak<Procedural>)>> = Mutex::new(Vec::new());
        let mut cache = CACHE.lock().unwrap_or_else(|e| e.into_inner());
        cache.retain(|(_, p)| p.strong_count() > 0);
        if let Some(p) = cache
            .iter()
            .find(|(k, _)| *k == self)
            .and_then(|(_, p)| p.upgrade())
        {
            return p;
        }
        let mut n = 256;
        let mut samples = Vec::with_capacity(n * n * 4 / 3 + 1);
        for j in 0..n {
            for i in 0..n {
                samples.push(self.texel(
                    ((i as f32 + 0.5) / n as f32 - 0.02) / 0.96,
                    (j as f32 + 0.5) / n as f32 - 0.5,
                ));
            }
        }
        while n > 1 {
            let start = samples.len() - n * n;
            for j in 0..n / 2 {
                for i in 0..n / 2 {
                    let a = start + 2 * (j * n + i);
                    samples.push(
                        samples[a]
                            .mix(samples[a + 1], 0.5)
                            .mix(samples[a + n].mix(samples[a + n + 1], 0.5), 0.5),
                    );
                }
            }
            n /= 2;
        }
        let mut base = Sample::default();
        base.emission[3] = self.transmission();
        base.color_roughness[3] = 0.65 - 0.42 * self.wax + 0.18 * self.fuzz;
        let program = Arc::new(Procedural {
            version: 1,
            recipe: Tile {
                base,
                height_m: 0.00078,
                normal_filter: NormalFilter::Pixel,
                ..Default::default()
            },
            fixed: Some(Fixed {
                resolution: 256,
                samples: Arc::new(samples),
            }),
        });
        cache.push((self, Arc::downgrade(&program)));
        program
    }
}
