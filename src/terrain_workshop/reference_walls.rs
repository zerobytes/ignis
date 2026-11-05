//! Rigid placement of the actual approved rock field inside one terrain CSG field.
use super::*;
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Placement {
    pub origin: [f64; 3],
    pub yaw_degrees: f64,
    pub width_meters: f64,
    pub height_meters: f64,
    pub seed: u64,
}
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Settings {
    pub template: crate::rock_wall::Settings,
    pub placements: Vec<Placement>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recess_meters: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub protrusion_meters: Option<f64>,
    #[serde(default = "default_alignment")]
    pub alignment_cosine: f64,
    #[serde(default = "default_wall_angle")]
    pub minimum_wall_degrees: f64,
}
fn default_alignment() -> f64 {
    0.7
}
fn default_wall_angle() -> f64 {
    45.
}
impl Settings {
    pub(super) fn validate(&self) -> Result<()> {
        self.template.validate()?;
        if !self.alignment_cosine.is_finite()
            || !(-1. ..=1.).contains(&self.alignment_cosine)
            || !self.minimum_wall_degrees.is_finite()
            || !(0. ..90.).contains(&self.minimum_wall_degrees)
        {
            return Err(invalid(
                "Reference wall alignment cosine must be -1..1 and minimum wall angle0..<90degrees",
            ));
        }
        if [self.recess_meters, self.protrusion_meters]
            .into_iter()
            .flatten()
            .any(|v| !v.is_finite() || !(0. ..=1000.).contains(&v))
        {
            return Err(invalid(
                "Reference wall recess/protrusion must be finite0..1000m",
            ));
        }
        if self.placements.is_empty() || self.placements.len() > 256 {
            return Err(invalid("Reference walls require1..256rigid placements"));
        }
        for p in &self.placements {
            if p.origin.iter().any(|v| !v.is_finite() || v.abs() > 100000.)
                || !p.yaw_degrees.is_finite()
            {
                return Err(invalid(
                    "Reference wall origin/yaw must be finite in the local authoring domain",
                ));
            }
            let mut s = self.template.clone();
            s.width_meters = p.width_meters;
            s.height_meters = p.height_meters;
            s.seed = p.seed;
            s.validate()?;
        }
        Ok(())
    }
}
struct Patch {
    field: crate::rock_wall::Prepared,
    origin: DVec3,
    tangent: glam::DVec2,
    inward: glam::DVec2,
    half_width: f64,
    height: f64,
    depth: f64,
    front: f64,
    margin: f64,
    vertical_margin: f64,
}
impl Patch {
    fn local(&self, p: DVec3) -> DVec3 {
        let d = p - self.origin;
        let horizontal = glam::DVec2::new(d.x, d.z);
        DVec3::new(
            self.tangent.dot(horizontal),
            d.y,
            self.inward.dot(horizontal),
        )
    }
    fn active(&self, p: DVec3) -> f64 {
        (self.half_width + self.margin - p.x.abs())
            .min(p.y + self.vertical_margin)
            .min(self.height + self.vertical_margin - p.y)
            .min(p.z + self.front)
            .min(self.depth - p.z)
    }
    fn cut(&self, p: DVec3) -> f64 {
        (self.half_width - p.x.abs())
            .min(p.y)
            .min(self.height - p.y)
            .min(p.z + self.front)
            .min(self.depth - p.z)
    }
}
pub(super) struct Prepared {
    patches: Vec<Patch>,
    bins: Vec<Vec<usize>>,
    nx: usize,
    nz: usize,
    bin_meters: f64,
    surface: super::surface_distance::Grid,
    recess: f64,
    protrusion: f64,
    collar: f64,
    alignment: f64,
    maximum_up: f64,
}
impl Prepared {
    pub(super) fn new(s: &Settings, g: &Raster, step: f64) -> Result<Self> {
        let extent = g.extent();
        s.validate()?;
        let bin_meters = 8.;
        let nx = (extent[0] / bin_meters).ceil() as usize;
        let nz = (extent[1] / bin_meters).ceil() as usize;
        if nx.saturating_mul(nz) > 1_000_000 {
            return Err(invalid("Reference wall spatial index exceeds1M cells"));
        }
        let mut out = Self {
            patches: vec![],
            bins: vec![vec![]; nx * nz],
            nx,
            nz,
            bin_meters,
            surface: super::surface_distance::Grid::new(g),
            collar: 2. * step,
            alignment: s.alignment_cosine,
            maximum_up: s.minimum_wall_degrees.to_radians().cos(),
            recess: s.recess_meters.unwrap_or(
                s.template.relief_meters
                    * s.template.pattern.as_ref().map_or(1., |p| p.intensity)
                    * 0.5,
            ),
            protrusion: s.protrusion_meters.unwrap_or(
                s.template.relief_meters
                    * s.template.pattern.as_ref().map_or(1., |p| p.intensity)
                    * 1.5,
            ),
        };
        for p in &s.placements {
            let mut recipe = s.template.clone();
            recipe.width_meters = p.width_meters;
            recipe.height_meters = p.height_meters;
            recipe.seed = p.seed;
            let angle = p.yaw_degrees.rem_euclid(360.).to_radians();
            let (sin, cos) = angle.sin_cos();
            let front = if recipe.continuous_cover {
                2. * recipe.relief_meters * recipe.pattern.as_ref().map_or(1., |p| p.intensity) + 2.
            } else {
                recipe.depth_meters * 5.
            };
            let tangent = glam::DVec2::new(cos, sin);
            let inward = glam::DVec2::new(-sin, cos);
            let patch = Patch {
                field: crate::rock_wall::prepare(&recipe)?,
                origin: DVec3::from_array(p.origin),
                tangent,
                inward,
                half_width: p.width_meters * 0.5,
                height: p.height_meters,
                depth: recipe.depth_meters,
                front,
                margin: recipe.block_meters * recipe.pattern.as_ref().map_or(1., |p| p.scale) * 0.5,
                vertical_margin: recipe.layer_meters
                    * recipe.pattern.as_ref().map_or(1., |p| p.scale)
                    * 0.25,
            };
            let mut lo = glam::DVec2::splat(f64::INFINITY);
            let mut hi = glam::DVec2::splat(f64::NEG_INFINITY);
            for x in [
                -patch.half_width - patch.margin,
                patch.half_width + patch.margin,
            ] {
                for z in [-front, patch.depth] {
                    let q = glam::DVec2::new(p.origin[0], p.origin[2]) + tangent * x + inward * z;
                    lo = lo.min(q);
                    hi = hi.max(q);
                }
            }
            // Two sample intervals retain neighboring negative lattice values
            // and Hermite normals without imposing a fixed artistic resolution.
            lo -= glam::DVec2::splat(out.collar);
            hi += glam::DVec2::splat(out.collar);
            let x0 = (lo.x / bin_meters).floor().max(0.) as usize;
            let z0 = (lo.y / bin_meters).floor().max(0.) as usize;
            let x1 = (hi.x / bin_meters).floor().max(0.) as usize;
            let z1 = (hi.y / bin_meters).floor().max(0.) as usize;
            let index = out.patches.len();
            out.patches.push(patch);
            for z in z0..=z1.min(nz - 1) {
                for x in x0..=x1.min(nx - 1) {
                    out.bins[z * nx + x].push(index);
                }
            }
        }
        Ok(out)
    }
    pub(super) fn density(&self, p: DVec3, base: f64, g: &Raster) -> f64 {
        let x = ((p.x / self.bin_meters).floor().max(0.) as usize).min(self.nx - 1);
        let z = ((p.z / self.bin_meters).floor().max(0.) as usize).min(self.nz - 1);
        let candidates = &self.bins[z * self.nx + x];
        let mut cut = f64::NEG_INFINITY;
        for &i in candidates {
            let patch = &self.patches[i];
            cut = cut.max(patch.active(patch.local(p)));
        }
        if cut < -self.collar {
            return base;
        }
        let cap = self.recess.max(self.protrusion) + 1.;
        let wall = self.surface.query(g, p, cap + 2., Some(self.maximum_up));
        let Some(wall_point) = wall.point else {
            return base;
        };
        let gradient = g.sample(wall_point.x, wall_point.z).1;
        let Some(inward) = glam::DVec2::new(gradient[0], gradient[1]).try_normalize() else {
            return base;
        };
        cut = f64::NEG_INFINITY;
        for &i in candidates {
            let patch = &self.patches[i];
            let alignment = (patch.inward.dot(inward) - self.alignment) * patch.half_width;
            cut = cut.max(patch.cut(patch.local(p)).min(alignment));
        }
        if cut < -self.collar {
            return base;
        }
        let distance = self.surface.query(g, p, cap, None).distance;
        let signed = if base >= 0. { distance } else { -distance };
        let mut solid = signed - cut.clamp(0., self.recess);
        for &i in candidates {
            let patch = &self.patches[i];
            let q = patch.local(p);
            let alignment = (patch.inward.dot(inward) - self.alignment) * patch.half_width;
            if patch.active(q).min(alignment) >= -self.collar {
                let back = glam::DVec2::new(patch.origin.x, patch.origin.z)
                    + patch.tangent * q.x
                    + patch.inward * q.z.max(patch.depth);
                let ceiling = g.sample(back.x, back.y).0 - p.y;
                let stone = patch
                    .field
                    .sample_front(q)
                    .0
                    .min(ceiling)
                    .min(alignment)
                    .min(patch.active(q));
                solid = solid.max(stone.min(signed + self.protrusion));
            }
        }
        solid
    }
    pub(super) fn bounds(&self, owner: [f64; 4], mut low: f64, mut high: f64) -> (f64, f64) {
        let x0 = (owner[0] / self.bin_meters).floor().max(0.) as usize;
        let z0 = (owner[1] / self.bin_meters).floor().max(0.) as usize;
        let x1 = (owner[2] / self.bin_meters).floor().max(0.) as usize;
        let z1 = (owner[3] / self.bin_meters).floor().max(0.) as usize;
        for z in z0..=z1.min(self.nz - 1) {
            for x in x0..=x1.min(self.nx - 1) {
                for &i in &self.bins[z * self.nx + x] {
                    let p = &self.patches[i];
                    low = low.min(p.origin.y - p.vertical_margin);
                    high = high.max(p.origin.y + p.height + p.vertical_margin);
                }
            }
        }
        (low, high)
    }
}

pub(super) fn derive(
    recipe: &Recipe,
    template: crate::rock_wall::Settings,
    span: f64,
    probe: f64,
    min_drop: f64,
) -> Result<Settings> {
    template.validate()?;
    if !span.is_finite()
        || !(4. ..=128.).contains(&span)
        || !probe.is_finite()
        || !(1. ..=32.).contains(&probe)
        || !min_drop.is_finite()
        || min_drop <= 0.
    {
        return Err(invalid(
            "Reference wall derivation requires span4..128m, probe1..32m, positive minimum drop",
        ));
    }
    let (g, _) = recipe.bake()?;
    let stride = (span * 0.55 / g.patch.spacing_meters).floor().max(1.) as usize;
    let mut placements: Vec<Placement> = vec![];
    for z in (0..usize::from(g.patch.cells[1])).step_by(stride) {
        for x in (0..usize::from(g.patch.cells[0])).step_by(stride) {
            let mut best = None;
            let mut score = 1.5;
            for rz in z..(z + stride).min(usize::from(g.patch.cells[1])) {
                for rx in x..(x + stride).min(usize::from(g.patch.cells[0])) {
                    let grad = g.gradients[rz * g.width() + rx];
                    let length = grad[0].hypot(grad[1]);
                    if length > score {
                        score = length;
                        best = Some((rx, rz, glam::DVec2::new(grad[0], grad[1]) / length));
                    }
                }
            }
            let Some((rx, rz, n)) = best else { continue };
            let center = glam::DVec2::new(
                rx as f64 * g.patch.spacing_meters,
                rz as f64 * g.patch.spacing_meters,
            );
            let a = center - n * probe;
            let b = center + n * probe;
            let low = g.sample(a.x, a.y).0;
            let high = g.sample(b.x, b.y).0;
            if high - low < min_drop {
                continue;
            }
            if placements.iter().any(|p| {
                (glam::DVec2::new(p.origin[0], p.origin[2]) - center).length() < span * 0.4
                    && (p.origin[1] - low).abs() < min_drop
                    && (p.height_meters - (high - low)).abs() < min_drop
                    && {
                        let a = p.yaw_degrees.to_radians();
                        glam::DVec2::new(-a.sin(), a.cos()).dot(n) > 0.9
                    }
            }) {
                continue;
            }
            let yaw = (-n.x).atan2(n.y).to_degrees();
            placements.push(Placement {
                origin: [center.x, low, center.y],
                yaw_degrees: yaw,
                width_meters: span,
                height_meters: high - low,
                seed: template.seed ^ ((rx as u64) << 32) ^ rz as u64,
            });
            if placements.len() > 256 {
                return Err(invalid(
                    "Derived reference wall count exceeds256; increase span or narrow authoring region",
                ));
            }
        }
    }
    let result = Settings {
        template,
        placements,
        recess_meters: None,
        protrusion_meters: None,
        alignment_cosine: default_alignment(),
        minimum_wall_degrees: default_wall_angle(),
    };
    result.validate()?;
    Ok(result)
}
