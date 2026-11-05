//! Seeded, geometric wound identity; all relief modifies the shared skin field.
use super::*;
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct KnotSurface {
    pub seed: u64,
    pub coils: f64,
    pub relief_ratio: f64,
    pub rim_ratio: f64,
    pub irregularity: f64,
    pub refinement: u8,
}
impl Default for KnotSurface {
    fn default() -> Self {
        Self {
            seed: 41,
            coils: 1.6,
            relief_ratio: 0.08,
            rim_ratio: 0.04,
            irregularity: 0.4,
            refinement: 1,
        }
    }
}
impl KnotSurface {
    pub fn validate(&self) -> Result<()> {
        if ![
            self.coils,
            self.relief_ratio,
            self.rim_ratio,
            self.irregularity,
        ]
        .iter()
        .all(|v| v.is_finite())
            || self.coils <= 0.
            || self.relief_ratio < 0.
            || self.rim_ratio < 0.
            || !(0. ..=1.).contains(&self.irregularity)
            || self.refinement > 3
        {
            return Err(invalid("Invalid knot relief/refinement parameters"));
        }
        Ok(())
    }
}
pub(super) fn phase(seed: u64, id: &str) -> f64 {
    let mut h = seed;
    for b in id.bytes() {
        h = (h ^ u64::from(b)).wrapping_mul(1099511628211)
    }
    ((h >> 11) as f64 / (1u64 << 53) as f64) * TAU
}
impl Wound {
    fn scalar(&self, base: f64, q: DVec3) -> f64 {
        let Some(style) = &self.surface else {
            unreachable!()
        };
        let x = q.x / self.size.x;
        let z = q.z / self.size.z;
        let rho = x.hypot(z);
        let theta = z.atan2(x);
        let noise = 0.55 * (3. * theta + 6. * rho + self.phase).sin()
            + 0.30 * (7. * theta - 9. * rho - self.phase * 0.7).sin()
            + 0.15 * (11. * theta + 4. * rho + self.phase * 0.3).sin();
        let distorted = rho / (1. + style.irregularity * 0.14 * noise);
        let spiral = theta
            + TAU * style.coils * (1. + 0.12 * self.phase.sin()) * rho
            + style.irregularity * 0.7 * noise
            + self.phase;
        let envelope = smooth(rho / 0.16) * (1. - smooth((rho - 0.72) / 0.38));
        let relief = self.size.y
            * (style.relief_ratio * self.size.x / self.size.y).tanh()
            * spiral.sin()
            * envelope;
        let scaled = DVec3::new(x, (q.y - relief) / self.size.y, z);
        let cut = (1. - scaled.length()) * self.size.min_element();
        let normal_mask = 1. - smooth((q.y.abs() - self.size.y) / (self.size.x * 2.));
        let rim = (self.raised + style.rim_ratio * self.size.x)
            * (-((distorted - 1.03) / 0.19).powi(2)).exp()
            * (1. + 0.20 * style.irregularity * noise);
        let fibres =
            0.30 * self.raised * (spiral + 0.7).sin() * (-((rho - 1.18) / 0.30).powi(2)).exp();
        let height = (rim + fibres) * normal_mask * (1. - smooth((rho - 1.4) / 0.4));
        let body = base - height;
        let k = self.size.min_element() * 0.12;
        let t = (0.5 + 0.5 * (body - cut) / k).clamp(0., 1.);
        cut * (1. - t) + body * t + k * t * (1. - t)
    }
    pub(super) fn apply(&self, mut out: Hit, p: DVec3) -> Hit {
        let q = self.frame.local(p - self.center);
        if self.surface.is_some() && self.near(p) {
            let eps = (self.size.min_element() * 0.0002).max(1e-6);
            let g = DVec3::from_array(std::array::from_fn(|i| {
                let mut d = DVec3::ZERO;
                d[i] = eps;
                (self.scalar(out.d, q + d) - self.scalar(out.d, q - d)) / (2. * eps)
            }));
            let weight = (self.scalar(out.d + eps, q) - self.scalar(out.d - eps, q)) / (2. * eps);
            let d = self.scalar(out.d, q);
            out.g = out.g * weight + self.frame.vector(g);
            out.d = d;
            return out;
        }
        let scaled = q / self.size;
        let len = scaled.length();
        let cut = (1. - len) * self.size.min_element();
        let k = self.size.min_element() * 0.12;
        let t = (0.5 + 0.5 * (out.d - cut) / k).clamp(0., 1.);
        if t < 1. {
            let g =
                self.frame.vector(-scaled / self.size / len.max(1e-12)) * self.size.min_element();
            out.g = g.lerp(out.g, t);
            out.d = cut * (1. - t) + out.d * t + k * t * (1. - t)
        }
        out
    }
    fn extent(&self) -> f64 {
        self.size.max_element() * 2.8 + self.raised
    }
    fn near(&self, p: DVec3) -> bool {
        (p - self.center).abs().max_element() < self.extent()
    }
}
impl Skin {
    // Smooth max is nonexpansive in its two inputs. The wound differs from
    // its plain ellipsoid by at most max(rim displacement, wall displacement).
    // Two such deviations bound the center-to-cell variation conservatively.
    pub(super) fn detail_bound(&self, center: DVec3, half: f64) -> f64 {
        self.wounds
            .iter()
            .filter(|w| (center - w.center).abs().max_element() <= half + w.extent())
            .filter_map(|w| {
                w.surface.as_ref().map(|s| {
                    let q = w.frame.local(center - w.center);
                    let e = half * 3_f64.sqrt();
                    let rho_min = ((q.x.abs() - e).max(0.) / w.size.x)
                        .hypot((q.z.abs() - e).max(0.) / w.size.z);
                    let rho_max = ((q.x.abs() + e) / w.size.x).hypot((q.z.abs() + e) / w.size.z);
                    let radial_lo = rho_min / (1. + 0.14 * s.irregularity);
                    let radial_hi = rho_max / (1. - 0.14 * s.irregularity);
                    let peak_distance =
                        |peak: f64, lo: f64, hi: f64| (lo - peak).max(peak - hi).max(0.);
                    let rim_shape =
                        (-(peak_distance(1.03, radial_lo, radial_hi) / 0.19).powi(2)).exp();
                    let fibres_shape =
                        (-(peak_distance(1.18, rho_min, rho_max) / 0.30).powi(2)).exp();
                    let normal_mask =
                        1. - smooth(((q.y.abs() - e).max(0.) - w.size.y) / (2. * w.size.x));
                    let radial_mask = 1. - smooth((rho_min - 1.4) / 0.4);
                    let rim = ((w.raised + s.rim_ratio * w.size.x)
                        * (1. + 0.2 * s.irregularity)
                        * rim_shape
                        + 0.3 * w.raised * fibres_shape)
                        * normal_mask
                        * radial_mask;
                    let envelope = smooth(rho_max / 0.16) * (1. - smooth((rho_min - 0.72) / 0.38));
                    let relief =
                        w.size.y * (s.relief_ratio * w.size.x / w.size.y).tanh() * envelope;
                    2. * rim.max(relief)
                })
            })
            .sum()
    }
    pub(super) fn detail_level(&self, p: DVec3) -> u8 {
        self.wounds
            .iter()
            .filter(|w| {
                let q = w.frame.local(p - w.center);
                (q.x / w.size.x).hypot(q.z / w.size.z) < 1.7
                    && q.y.abs() < w.size.y + w.size.x * 0.65 + w.raised
            })
            .filter_map(|w| w.surface.as_ref().map(|s| s.refinement))
            .max()
            .unwrap_or(0)
    }
    pub(super) fn project_detail(&self, mut p: DVec3) -> Result<DVec3> {
        for _ in 0..32 {
            let h = self.sample(p);
            if h.d.abs() <= self.error.max(p.abs().max_element() * 2e-7) {
                return Ok(p);
            }
            let n = h.g.length_squared();
            if n < 1e-16 {
                break;
            }
            let step = h.g * h.d / n;
            let mut better = None;
            for j in 0..10 {
                let q = p - step * 0.5_f64.powi(j);
                if self.sample(q).d.abs() < h.d.abs() {
                    better = Some(q);
                    break;
                }
            }
            let Some(q) = better else { break };
            p = q;
        }
        Err(invalid(
            "Knot relief projection did not converge; revise relief or resolution",
        ))
    }
}
pub(super) fn editor(ui: &mut egui::Ui, p: &mut Profile) {
    let mut enabled = p.knot_surface.is_some();
    if ui
        .checkbox(&mut enabled, "Relevo e identidade dos nós")
        .changed()
    {
        p.knot_surface = enabled.then(KnotSurface::default)
    }
    if let Some(s) = &mut p.knot_surface {
        ui.horizontal(|ui| {
            ui.label("Seed dos nós");
            ui.add(egui::DragValue::new(&mut s.seed));
        });
        for (name, v) in [
            ("Voltas da espiral", &mut s.coils),
            ("Relevo / raio", &mut s.relief_ratio),
            ("Borda / raio", &mut s.rim_ratio),
        ] {
            ui.horizontal(|ui| {
                ui.label(name);
                ui.add(egui::DragValue::new(v).speed(0.02));
            });
        }
        ui.add(egui::Slider::new(&mut s.irregularity, 0. ..=1.).text("Irregularidade"));
        ui.add(egui::Slider::new(&mut s.refinement, 0..=3).text("Detalhe local dos nós"));
    }
}
