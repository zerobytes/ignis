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
    /// Broad wound wood and routed cable guides; omitted preserves Recipe 15.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub growth: Option<WoundGrowth>,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct WoundGrowth {
    pub elongation: f64,
    pub shoulder_width: f64,
    pub swelling: f64,
    pub cable_flow: f64,
    pub asymmetry: f64,
}
impl Default for WoundGrowth {
    fn default() -> Self {
        Self {
            elongation: 2.2,
            shoulder_width: 0.65,
            swelling: 0.55,
            cable_flow: 0.85,
            asymmetry: 0.5,
        }
    }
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
            growth: None,
        }
    }
}
impl KnotSurface {
    pub fn validate(&self) -> Result<()> {
        if let Some(g) = &self.growth
            && (![
                g.elongation,
                g.shoulder_width,
                g.swelling,
                g.cable_flow,
                g.asymmetry,
            ]
            .iter()
            .all(|v| v.is_finite())
                || g.elongation <= 0.
                || g.shoulder_width <= 0.
                || g.swelling < 0.
                || !(0. ..=1.).contains(&g.cable_flow)
                || !(0. ..=1.).contains(&g.asymmetry))
        {
            return Err(invalid("Invalid wound growth dimensions/flow"));
        }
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
    fn grown_scalar(&self, base: f64, q: DVec3, style: &KnotSurface, growth: &WoundGrowth) -> f64 {
        let x = q.x / self.size.x;
        // The opening meanders along the grain; its sides and ends have
        // different widths instead of a uniform circular raised ring.
        let bend = growth.asymmetry
            * 0.22
            * (2.3 * x + self.phase).sin()
            * (-x * x).exp()
            * (1. - smooth((q.z.abs() / self.size.z - 1.5) / 1.5));
        let z = q.z / self.size.z - bend;
        let theta = z.atan2(x);
        let rho = x.hypot(z);
        let noise = 0.55 * (3. * theta + 2.7 * x + self.phase).sin()
            + 0.30 * (5. * theta - 4.1 * x - self.phase * 0.7).sin()
            + 0.15 * (9. * theta + 5. * x + self.phase * 0.3).sin();
        let aperture =
            rho / (1. + 0.18 * growth.asymmetry * noise * (1. - smooth((rho - 1.2) / 0.8)));
        let spiral = theta + TAU * style.coils * rho + self.phase + 0.4 * noise;
        let envelope = smooth(rho / 0.16) * (1. - smooth((rho - 0.78) / 0.35));
        let relief = self.size.y
            * (style.relief_ratio * self.size.z / self.size.y).tanh()
            * (0.7 * spiral.sin() + 0.3 * (spiral * 2. + 3. * x).sin())
            * envelope;
        let cut = (1. - aperture.hypot((q.y - relief) / self.size.y)) * self.size.min_element();
        let width = growth.shoulder_width * (1. + 0.22 * growth.asymmetry * noise);
        let shoulder = (-((rho - 1.08) / width).powi(2)).exp();
        let side = 0.45 + 0.55 * theta.sin().powi(2);
        let fibres = 1. + 0.10 * style.irregularity * (8. * rho + 2. * theta + self.phase).sin();
        let normal_mask = 1. - smooth((q.y.abs() - self.size.y) / (2. * self.size.z));
        let radial_mask = 1. - smooth((rho - 1.8) / 1.2);
        let height = (self.raised + growth.swelling * self.size.z)
            * shoulder
            * side
            * fibres
            * (1. + 0.30 * growth.asymmetry * noise)
            * normal_mask
            * radial_mask;
        let body = base - height;
        let k = self.size.min_element() * 0.28;
        let t = (0.5 + 0.5 * (body - cut) / k).clamp(0., 1.);
        cut * (1. - t) + body * t + k * t * (1. - t)
    }
    fn scalar(&self, base: f64, q: DVec3) -> f64 {
        let Some(style) = &self.surface else {
            unreachable!()
        };
        if let Some(growth) = &style.growth {
            return self.grown_scalar(base, q, style, growth);
        }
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
        self.size.max_element()
            * if self.surface.as_ref().is_some_and(|s| s.growth.is_some()) {
                3.2
            } else {
                2.8
            }
            + self.raised
    }
    fn near(&self, p: DVec3) -> bool {
        (p - self.center).abs().max_element() < self.extent()
    }
}
impl Skin {
    /// Bend the existing cable guides around the wound before extracting the
    /// common skin. Segment endpoints share the same displacement function;
    /// component identities and rest-space material arcs are retained.
    pub(super) fn route_wound(&mut self, wound: &Wound) -> Result<()> {
        let Some(growth) = wound.surface.as_ref().and_then(|s| s.growth.as_ref()) else {
            return Ok(());
        };
        let groups: BTreeMap<usize, BTreeSet<usize>> =
            self.capsules.iter().fold(BTreeMap::new(), |mut m, c| {
                m.entry(c.organ).or_default().insert(c.group);
                m
            });
        // A routed root has one inherited strand, not a new connective core.
        // Keep it eligible so growth around a basal wound follows that strand
        // continuously from the stem into its root continuation.
        let cores: BTreeSet<usize> = groups
            .values()
            .filter(|g| g.len() > 1)
            .filter_map(|g| g.first().copied())
            .collect();
        let displace = |p: DVec3, radius: f64| {
            let q = wound.frame.local(p - wound.center);
            let x = q.x / wound.size.x;
            let z = q.z / wound.size.z;
            let envelope = (1. - smooth((x.abs() - 0.25) / 1.75))
                * (1. - smooth((z.abs() - 0.7) / 2.0))
                * (1. - smooth((q.y.abs() - radius - wound.size.y) / (2. * wound.size.z)));
            let delta = growth.cable_flow
                * wound.size.z
                * (z / 0.7 + 0.35 * growth.asymmetry * wound.phase.sin()).tanh()
                * envelope;
            p + wound.frame.b() * delta
        };
        for c in &mut self.capsules {
            if cores.contains(&c.group) {
                continue;
            }
            let a = displace(c.a, c.r);
            let end = displace(c.a + c.ab, c.r + c.dr);
            let ab = end - a;
            if !a.is_finite()
                || !end.is_finite()
                || a.abs().max_element().max(end.abs().max_element()) + c.r.max(c.r + c.dr) > 10000.
                || ab.length_squared() < 1e-18
            {
                return Err(invalid(
                    "Wound cable flow exceeds coordinate/segment precision",
                ));
            }
            let rotation = glam::DQuat::from_rotation_arc(c.ab.normalize(), ab.normalize());
            c.frame.t = rotation * c.frame.t;
            c.frame.n = super::super::bake::normal(c.frame.t, rotation * c.frame.n);
            c.a = a;
            c.ab = ab;
            c.inv = 1. / ab.length_squared();
            self.lipschitz = self
                .lipschitz
                .max(2. + c.dr.abs() / ab.length() + 4. * c.dk.abs() / ab.length());
        }
        self.nodes.clear();
        self.tree(0, self.capsules.len());
        Ok(())
    }
    // Smooth max is nonexpansive in its two inputs. The wound differs from
    // its plain ellipsoid by at most max(rim displacement, wall displacement).
    // Two such deviations bound the center-to-cell variation conservatively.
    pub(super) fn detail_bound(&self, center: DVec3, half: f64) -> f64 {
        self.wounds
            .iter()
            .filter(|w| (center - w.center).abs().max_element() <= half + w.extent())
            .filter_map(|w| {
                w.surface.as_ref().map(|s| {
                    if let Some(g) = &s.growth {
                        let q = w.frame.local(center - w.center);
                        let e = half * 3_f64.sqrt();
                        let lo = ((q.x.abs() - e).max(0.) / w.size.x)
                            .hypot((q.z.abs() - e).max(0.) / w.size.z);
                        let hi = ((q.x.abs() + e) / w.size.x).hypot((q.z.abs() + e) / w.size.z);
                        let bend = 0.22
                            * g.asymmetry
                            * (1. - smooth((((q.z.abs() - e).max(0.) / w.size.z) - 1.5) / 1.5));
                        let radial_lo = (lo - bend).max(0.);
                        let radial_hi = hi + bend;
                        let distance = (radial_lo - 1.08).max(1.08 - radial_hi).max(0.);
                        let shoulder =
                            (-(distance / (g.shoulder_width * (1. + 0.22 * g.asymmetry))).powi(2))
                                .exp();
                        let normal =
                            1. - smooth(((q.y.abs() - e).max(0.) - w.size.y) / (2. * w.size.z));
                        let radial = 1. - smooth((radial_lo - 1.8) / 1.2);
                        let wall =
                            smooth(radial_hi / 0.16) * (1. - smooth((radial_lo - 0.78) / 0.35));
                        let aperture = 0.18 * g.asymmetry * (1. - smooth((radial_lo - 1.2) / 0.8));
                        // Cell-local amplitude bounds keep refinement near the
                        // actual shoulders/opening, not an entire padded box.
                        return 2.
                            * ((w.raised + g.swelling * w.size.z)
                                * (1. + 0.30 * g.asymmetry)
                                * (1. + 0.10 * s.irregularity)
                                * shoulder
                                * normal
                                * radial
                                + w.size.y * (s.relief_ratio * w.size.z / w.size.y).tanh() * wall
                                + w.size.min_element()
                                    * (bend + radial_hi * aperture / (1. - aperture)));
                    }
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
                (q.x / w.size.x).hypot(q.z / w.size.z)
                    < if w.surface.as_ref().is_some_and(|s| s.growth.is_some()) {
                        2.3
                    } else {
                        1.7
                    }
                    && q.y.abs() < w.size.y + w.size.x * 0.65 + w.raised
            })
            .filter_map(|w| w.surface.as_ref().map(|s| s.refinement))
            .max()
            .unwrap_or(0)
    }
    pub(super) fn project_detail(&self, mut p: DVec3) -> Result<DVec3> {
        let origin = p;
        // The blended guide normal is a useful first direction, but is not
        // always the derivative of a deeply deformed wound field. Preserve the
        // existing successful path, then retry with derivatives of the actual
        // scalar field when that direction stalls. Never accept a point merely
        // because the iteration budget was exhausted.
        for numerical in [false, true] {
            for _ in 0..32 {
                let h = self.sample(p);
                if h.d.abs() <= self.error.max(p.abs().max_element() * 2e-7) {
                    return Ok(p);
                }
                let g = if numerical {
                    let e = (self.cell * 0.001).max(1e-7);
                    let derivative = |axis: DVec3| {
                        (self.sample(p + axis * e).d - self.sample(p - axis * e).d) / (2. * e)
                    };
                    DVec3::new(
                        derivative(DVec3::X),
                        derivative(DVec3::Y),
                        derivative(DVec3::Z),
                    )
                } else {
                    h.g
                };
                let n = g.length_squared();
                if n < 1e-16 {
                    break;
                }
                let mut step = g * h.d / n;
                if numerical {
                    step = step.clamp_length_max(self.cell * 2.);
                }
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
        }
        // At a medial ridge both normals can vanish or point into a competing
        // cable. Search only the immediate extraction neighborhood for a sign
        // bracket, then solve the actual field. This retains the same surface
        // tolerance and refuses patches with no nearby crossing.
        let initial = self.sample(origin).d;
        for radius in [0.125, 0.25, 0.5, 1., 2.] {
            let mut nearest: Option<DVec3> = None;
            for z in -1..=1 {
                for y in -1..=1 {
                    for x in -1..=1 {
                        if x == 0 && y == 0 && z == 0 {
                            continue;
                        }
                        let direction = DVec3::new(x as f64, y as f64, z as f64).normalize();
                        let mut a = origin;
                        let mut b = origin + direction * (self.cell * radius);
                        let mut da = initial;
                        if self.sample(b).d.is_sign_positive() == da.is_sign_positive() {
                            continue;
                        }
                        for _ in 0..48 {
                            let q = (a + b) * 0.5;
                            let d = self.sample(q).d;
                            if d.abs() <= self.error.max(q.abs().max_element() * 2e-7) {
                                if nearest.is_none_or(|v| {
                                    q.distance_squared(origin) < v.distance_squared(origin)
                                }) {
                                    nearest = Some(q);
                                }
                                break;
                            }
                            if d.is_sign_positive() == da.is_sign_positive() {
                                a = q;
                                da = d;
                            } else {
                                b = q;
                            }
                        }
                    }
                }
            }
            if let Some(q) = nearest {
                return Ok(q);
            }
        }
        Err(invalid(format!(
            "Knot relief projection did not converge near {:?} (residual {}, cell {}m); revise relief or resolution",
            origin.to_array(),
            self.sample(p).d,
            self.cell
        )))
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
        let mut grown = s.growth.is_some();
        if ui
            .checkbox(&mut grown, "Madeira engrossada e fibras contornando o nó")
            .changed()
        {
            s.growth = grown.then(WoundGrowth::default)
        }
        if let Some(g) = &mut s.growth {
            for (name, v) in [
                ("Alongamento da cavidade", &mut g.elongation),
                ("Largura do engrossamento", &mut g.shoulder_width),
                ("Volume de cicatrização", &mut g.swelling),
            ] {
                ui.horizontal(|ui| {
                    ui.label(name);
                    ui.add(egui::DragValue::new(v).speed(0.02));
                });
            }
            ui.add(egui::Slider::new(&mut g.cable_flow, 0. ..=1.).text("Desvio dos feixes"));
            ui.add(egui::Slider::new(&mut g.asymmetry, 0. ..=1.).text("Assimetria da abertura"));
        }
    }
}
