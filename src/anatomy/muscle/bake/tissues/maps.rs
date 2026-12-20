//! Region labels travel with the distance front. Evaluate gradients in
//! the moving segment frame before interpolating across source boundaries.
use super::*;
use sections::smooth;

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub(super) struct Maps {
    /// Contrast of the fascia thickness map. Zero gives uniform fascia_mm.
    #[schemars(range(min = 0, max = 1))]
    fascia: f32,
    /// Deep adipose contrast relative to zone weights.
    #[schemars(range(min = 0, max = 1))]
    deep: f32,
    /// Superficial adipose contrast relative to zone weights.
    #[schemars(range(min = 0, max = 1))]
    superficial: f32,
    /// Local superficial weights, independent of broad map contrast.
    #[schemars(range(min = 0, max = 2))]
    fingertips: f32,
    #[schemars(range(min = 0, max = 2))]
    palm: f32,
    #[schemars(range(min = 0, max = 2))]
    heel: f32,
    /// Extra deposition on the optional mammary support.
    #[schemars(range(min = 0, max = 2))]
    breast: f32,
    /// Shift lateral deposition from the iliac crest to the outer hip.
    /// Zero preserves the regional weights. Does not affect the medial thigh.
    #[schemars(range(min = 0, max = 1))]
    lateral_hip: f32,
}

impl Default for Maps {
    fn default() -> Self {
        Self {
            fascia: 1.,
            deep: 1.,
            superficial: 1.,
            fingertips: 1.,
            palm: 1.,
            heel: 1.,
            breast: 1.,
            lateral_hip: 0.,
        }
    }
}

#[derive(Clone, Copy, Default, PartialEq)]
pub(super) enum Region {
    #[default]
    Other,
    Neck,
    Face,
    Chest,
    Breast,
    Abdomen,
    Pelvis,
    Upper,
    Forearm,
    Hand,
    Thigh,
    Leg,
    Foot,
}
impl Region {
    pub fn new(zone: &str, id: &str) -> Self {
        match zone {
            "face" => Self::Face,
            "neck" => Self::Neck,
            "thorax" if id == "pec_bust" => Self::Breast,
            "thorax" | "intercostal" => Self::Chest,
            "abdomen" | "lumbar" => Self::Abdomen,
            "pelvis" => Self::Pelvis,
            "arm" => Self::Upper,
            "forearm" => Self::Forearm,
            "hand" => Self::Hand,
            "thigh" => Self::Thigh,
            "leg" => Self::Leg,
            "foot" => Self::Foot,
            _ => Self::Other,
        }
    }
}

pub(super) fn bones(body: &Body) -> Vec<Deposit> {
    let mut result = vec![Deposit::BONE; body.pivots.len()];
    for (j, pivot) in body.pivots.iter().enumerate() {
        let mut label = pivot.parent.map_or(Deposit::BONE, |p| result[p]);
        for a in &body.arms {
            if j == a.upper {
                label.arm = true;
                label.negative = a.side < 0.;
                label.region = Region::Upper;
            } else if j == a.lower {
                label.region = Region::Forearm;
            } else if j == a.wrist {
                label.region = Region::Hand;
            }
        }
        for l in &body.supports {
            if j == l.upper {
                label.negative = body.at(j).x < 0.;
                label.region = Region::Thigh;
            } else if j == l.lower {
                label.region = Region::Leg;
            } else if j == l.end {
                label.region = Region::Foot;
            }
        }
        if pivot.name == "skull" {
            label.region = Region::Face;
        }
        result[j] = label;
    }
    result
}

// Longitudinal station and radial vector in the unrotated shaft frame.
struct Segment {
    inverse: Mat4,
    root: Vec3,
    axis: Vec3,
    reciprocal: f32,
}
impl Segment {
    fn new(b: &Body, s: &Sample, j: Joint, end: Joint) -> Self {
        let root = b.at(j);
        let axis = b.at(end) - root;
        Self {
            inverse: s.xf[j].inverse(),
            root,
            axis,
            reciprocal: axis.length_squared().recip(),
        }
    }
    fn at(&self, p: Vec3) -> (f32, Vec3) {
        let q = self.inverse.transform_point3(p) - self.root;
        let t = (q.dot(self.axis) * self.reciprocal).clamp(0., 1.);
        (t, q - t * self.axis)
    }
}
struct Limbs {
    upper: Segment,
    forearm: Segment,
    thigh: Segment,
    leg: Segment,
    foot: Mat4,
}
impl Limbs {
    fn new(b: &Body, s: &Sample, negative: bool) -> Self {
        let a = b
            .arms
            .iter()
            .find(|a| (a.side < 0.) == negative)
            .expect("bilateral arms");
        let l = b
            .supports
            .iter()
            .find(|l| (b.at(l.upper).x < 0.) == negative)
            .expect("bilateral legs");
        Self {
            upper: Segment::new(b, s, a.upper, a.lower),
            forearm: Segment::new(b, s, a.lower, a.wrist),
            thigh: Segment::new(b, s, l.upper, l.lower),
            leg: Segment::new(b, s, l.lower, l.end),
            foot: s.xf[l.end].inverse(),
        }
    }
}

impl Maps {
    pub(super) fn validate(&self) -> Result<()> {
        if [self.fascia, self.deep, self.superficial, self.lateral_hip]
            .into_iter()
            .any(|x| !(0.0..=1.).contains(&x))
            || [self.fingertips, self.palm, self.heel, self.breast]
                .into_iter()
                .any(|x| !(0.0..=2.).contains(&x))
        {
            return Err(invalid(
                "Tissue map contrast requires 0..1 and localized weights 0..2",
            ));
        }
        Ok(())
    }
}

impl Tissues {
    pub(super) fn apply_maps(
        &self,
        b: &Body,
        s: &Sample,
        TissueDomain { grid, contact }: TissueDomain<'_>,
        labels: &mut [Deposit],
        field: &mut [f32],
        hand_scale: f32,
    ) -> Vec<f32> {
        let limbs = [Limbs::new(b, s, false), Limbs::new(b, s, true)];
        let pelvis = s.xf[0].inverse();
        let chest = s.xf[b.landmark("spine_10")].inverse();
        let waist = s.xf[b.landmark("spine_03")].inverse();
        let hip = b.at(b.supports[0].upper).y;
        let [nx, ny, _] = grid.dims;
        let mut fascia = Vec::with_capacity(labels.len());
        let adipose = !matches!(self.layer, Layer::Fascia);
        let mut outer = Vec::with_capacity(if adipose { labels.len() } else { 0 });
        for (i, g) in labels.iter_mut().enumerate() {
            let p = grid.origin
                + vec3(
                    (i % nx) as f32,
                    (i / nx % ny) as f32,
                    (i / (nx * ny)) as f32,
                ) * grid.pitch;
            let l = &limbs[g.negative as usize];
            // Relative multipliers, not measurements. The thigh's lateral
            // reinforcement is independent of the fat on its medial face.
            let [f, d, u] = match g.region {
                Region::Thigh => {
                    let (t, q) = l.thigh.at(p);
                    let outside = smooth(0.5 + q.x * if g.negative { -12. } else { 12. });
                    let rear = smooth(0.5 + q.z * 11.);
                    let distal = smooth((t - 0.46) / 0.51);
                    let side = smooth(q.x.abs() / 0.044);
                    [
                        0.38 + 0.19 * rear + side * (0.13 + 0.44 * outside),
                        (1.03 + 0.24 * rear + 0.14 * outside) * (1. - 0.64 * distal),
                        (1.05 + 0.13 * rear + 0.11 * (1. - outside)) * (1. - 0.39 * distal),
                    ]
                }
                Region::Leg => {
                    let (t, q) = l.leg.at(p);
                    let calf = smooth((q.z + 0.021) / 0.052) * (1. - smooth((t - 0.31) / 0.53));
                    [0.59 + 0.19 * calf, 0.19 + 0.60 * calf, 0.48 + 0.50 * calf]
                }
                Region::Upper => {
                    let (t, q) = l.upper.at(p);
                    let rear = smooth(0.5 + q.z * 13.);
                    let elbow = smooth((t - 0.60) / 0.40);
                    [
                        0.53,
                        (0.66 + 0.36 * rear) * (1. - 0.61 * elbow),
                        (0.88 + 0.38 * rear) * (1. - 0.37 * elbow),
                    ]
                }
                Region::Forearm => {
                    let (t, _) = l.forearm.at(p);
                    let prox = 1. - smooth((t - 0.13) / 0.79);
                    [0.46 + 0.12 * prox, 0.16 + 0.46 * prox, 0.53 + 0.41 * prox]
                }
                Region::Hand => [0.32, 0.14, 0.57],
                Region::Foot => {
                    let sole = 1. - smooth((l.foot.transform_point3(p).y - 0.003) / 0.023);
                    [0.36 + 0.41 * sole, 0.12, 0.39 + 0.41 * sole]
                }
                Region::Breast => [0.39, 0.69, 0.76],
                Region::Chest => {
                    let rear = smooth(0.5 + chest.transform_point3(p).z * 7.);
                    [0.43 + 0.23 * rear, 0.68 + 0.14 * rear, 0.84 + 0.18 * rear]
                }
                Region::Abdomen => {
                    let q = waist.transform_point3(p);
                    let rear = smooth(0.5 + q.z * 9.);
                    let low = 1. - smooth((q.y - hip - 0.035) / 0.108);
                    [
                        0.31 + 0.53 * rear,
                        1.06 + 0.52 * low - 0.17 * rear,
                        0.98 + 0.23 * low,
                    ]
                }
                Region::Pelvis => {
                    let rear = smooth(0.5 + pelvis.transform_point3(p).z * 9.);
                    [0.52 + 0.24 * rear, 0.57 + 0.67 * rear, 0.70 + 0.52 * rear]
                }
                Region::Neck => [0.35, 0.55, 0.78],
                Region::Face => [0.32, 0.74, 1.10],
                Region::Other => [0.55, 0.66, 0.86],
            };
            fascia.push(1. + self.maps.fascia * (f - 1.));
            if adipose {
                // Bias the existing allocation before diffusion and the
                // body-fat volume solve. Follow the pelvis above the joint
                // and the proximal femur below it, including during flexion.
                if self.maps.lateral_hip > 0. && matches!(g.region, Region::Pelvis | Region::Thigh)
                {
                    let local = pelvis.transform_point3(p);
                    let half = l.thigh.root.x.abs();
                    let (t, radial) = l.thigh.at(p);
                    let sign = l.thigh.root.x.signum();
                    let outer_crest = smooth((local.x.abs() - half * 0.85) / (half * 0.65));
                    let outer_thigh = smooth(sign * radial.x / (half * 0.66));
                    let crest = smooth((local.y - hip - 0.008) / 0.055);
                    let trochanter =
                        smooth((hip + 0.032 - local.y) / 0.065) * (1. - smooth((t - 0.14) / 0.30));
                    g.weight *= 1.
                        + self.maps.lateral_hip
                            * (0.48 * outer_thigh * trochanter - 0.46 * outer_crest * crest);
                }
                let extra = if g.region == Region::Breast {
                    self.maps.breast
                } else {
                    0.
                };
                outer.push(g.weight * (1. + self.maps.superficial * (u - 1.) + 0.62 * extra));
                g.weight *= 1. + self.maps.deep * (d - 1.) + 0.56 * extra;
            }
        }
        let mm = grid.pitch * 1800.;
        grid.filter(
            &mut fascia,
            (9. / mm).ceil() as usize,
            &contact.split,
            Boundary::Regional,
        );
        for (v, k) in field.iter_mut().zip(fascia) {
            *v -= self.fascia_mm * k / mm;
        }
        if !adipose {
            return outer;
        }
        let mut deep: Vec<_> = labels.iter().map(|g| g.weight).collect();
        grid.filter(
            &mut deep,
            (26. / mm).ceil() as usize,
            &contact.split,
            Boundary::Regional,
        );
        grid.filter(
            &mut outer,
            (19. / mm).ceil() as usize,
            &contact.split,
            Boundary::Regional,
        );
        for (g, d) in labels.iter_mut().zip(deep) {
            g.weight = d;
        }
        self.maps.pads(b, s, grid, labels, &mut outer, hand_scale);
        outer
    }
}
impl Maps {
    // Small footprints are evaluated after broad diffusion so their peaks
    // stay on moving fingertips and cannot leak onto a neighbouring limb.
    fn pads(
        &self,
        b: &Body,
        s: &Sample,
        grid: &Grid,
        labels: &[Deposit],
        outer: &mut [f32],
        scale: f32,
    ) {
        let [nx, ny, nz] = grid.dims;
        let mut stamp = |joint: Joint, centre: Vec3, radii: Vec3, region: Region, strength: f32| {
            if strength <= 0. {
                return;
            }
            let xf = s.xf[joint];
            let inv = xf.inverse();
            let start = (xf.transform_point3(centre) - grid.origin) / grid.pitch;
            let reach = Vec3::splat(radii.max_element() / grid.pitch);
            let lo = (start - reach).ceil().as_uvec3();
            let hi = (start + reach).as_uvec3();
            for z in lo.z as usize..=(hi.z as usize).min(nz - 1) {
                for y in lo.y as usize..=(hi.y as usize).min(ny - 1) {
                    for x in lo.x as usize..=(hi.x as usize).min(nx - 1) {
                        let i = x + nx * (y + ny * z);
                        let g = labels[i];
                        if g.region != region || g.negative != (b.at(joint).x < 0.) {
                            continue;
                        }
                        let p = grid.origin + vec3(x as f32, y as f32, z as f32) * grid.pitch;
                        let q = (inv.transform_point3(p) - centre) / radii;
                        outer[i] *= 1. + strength * smooth(1. - q.length_squared());
                    }
                }
            }
        };
        for a in &b.arms {
            let w = b.at(a.wrist);
            stamp(
                a.wrist,
                w + vec3(0., -0.029, -0.010) * scale,
                vec3(0.030, 0.028, 0.019) * scale,
                Region::Hand,
                self.palm * 0.70,
            );
            for digit in b
                .digits
                .iter()
                .filter(|d| d.base == a.wrist && d.segment == if d.finger == 0 { 2 } else { 3 })
            {
                let centre = b.at(digit.joint).lerp(digit.end, 0.66) - Vec3::Z * (0.002 * scale);
                stamp(
                    digit.joint,
                    centre,
                    Vec3::splat(0.007 * scale),
                    Region::Hand,
                    self.fingertips * 0.68,
                );
            }
        }
        for l in &b.supports {
            let a = b.at(l.end);
            stamp(
                l.end,
                vec3(a.x, 0.005, a.z + 0.006),
                vec3(0.028, 0.020, 0.031),
                Region::Foot,
                self.heel * 1.45,
            );
        }
    }
}

impl Bust {
    // A paired non-muscular core follows the thoracic spine. Fit its base
    // to the actual posed pectoral sections on each side. Only the outer
    // deposits compete for the common fat budget.
    pub(super) fn support(
        &self,
        body: &Body,
        r: &Recipe,
        Dissection { atlas, studies }: Dissection<'_>,
        sample: &Sample,
        sources: &mut Sources,
        label: Deposit,
    ) -> Result<()> {
        let xf = sample.xf[body.landmark("spine_10")];
        let inv = xf.inverse();
        let half = r.shoulder_ratio * r.rib_width * 0.43;
        let rx = 0.5 * half * self.breadth;
        let lower = 0.012 + 0.66 * rx;
        // The root stays on the chest as the point of maximum
        // projection descends. Leave a medial margin before deposition.
        let cy = 0.743 - self.drop_mm / 1800.;
        let upper = 0.791 - cy;
        let projection = self.projection_mm / 1800.;

        for side in [-1., 1.] {
            let cx = side * (half * 0.56).max(rx + 0.005);
            let mut front = f32::INFINITY;
            for (bundle, (_, _, poses)) in atlas.iter().zip(studies) {
                if bundle.side != side || !bundle.id.starts_with("pec_") {
                    continue;
                }
                for ring in &poses[0].rings {
                    for j in 0..SIDES {
                        let (sn, cs) = (TAU * j as f32 / SIDES as f32).sin_cos();
                        let q = inv.transform_point3(ring.centre + ring.u * cs + ring.v * sn);
                        let radial = (q.x - cx).powi(2) + (q.y - cy).powi(2);
                        front = front.min(q.z + radial * 12.);
                    }
                }
            }
            if !front.is_finite() {
                return Err(invalid("Missing paired pectoral support"));
            }
            sources.sweep(
                (-12..=12).map(|j| {
                    let (sn, cs) = (j as f32 * TAU / 48.).sin_cos();
                    // Round lower pole and a longer, receding upper slope.
                    // The posterior half stays embedded in pectoral tissue
                    // even when the anterior profile becomes shallow.
                    let rise = sn.max(0.);
                    let dy = sn * if j > 0 { upper } else { lower };
                    let width = rx * cs.max(0.01) * (1. - 0.18 * rise * rise);
                    let taper = smooth(rise);
                    let depth = (projection + 0.022) * 0.5;
                    let rz = depth * cs.max(0.01) * (1. - 0.30 * taper);
                    let z = front - projection + depth + taper * (projection - depth + 0.009);
                    // Follow the rib curvature laterally. Keep the broad
                    // attachment slightly more lateral than the lower pole.
                    let x = cx + side * width * 0.12 * taper;
                    Ring {
                        centre: xf.transform_point3(vec3(x, cy + dy, z)),
                        u: xf.transform_vector3(vec3(width, 0., side * width * 0.28)),
                        v: xf.transform_vector3(Vec3::Z * rz),
                    }
                }),
                label.side(side),
            );
        }
        Ok(())
    }
}
