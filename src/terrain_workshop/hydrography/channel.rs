//! Continuous channel cross-sections shared by the workshop bake, terrain,
//! collision, water and placement queries. Routing stays on the coarse grid.
use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct ChannelForm {
    pub width_variation: f64,
    pub soil_depth_m: f64,
    pub bedrock_erodibility: f64,
}

impl Default for ChannelForm {
    fn default() -> Self {
        Self {
            width_variation: 0.32,
            soil_depth_m: 2.,
            bedrock_erodibility: 0.08,
        }
    }
}

#[derive(Clone, Copy, Default)]
pub(super) struct Section {
    pub radius: f64,
    pub excavation: f64,
    pub bias: f64,
    pub freeboard: f64,
}

#[derive(Clone, Copy)]
struct Span {
    start: DVec2,
    delta: DVec2,
    inv_len_sq: f64,
    from: Section,
    to: Section,
    speed: f64,
    q: f64,
}

pub(crate) struct Channels {
    spans: Vec<Span>,
    cells: Vec<Vec<u32>>,
    width: usize,
    origin: DVec2,
    step: f64,
    work: usize,
    pub(super) length: f64,
    pub(super) width_range: [f64; 2],
    pub(super) exposed: usize,
    pub(super) soil_removed: f64,
    pub(super) rock_removed: f64,
    form: ChannelForm,
}

impl Channels {
    pub(super) fn new(w: usize, rows: usize, origin: DVec2, step: f64, form: ChannelForm) -> Self {
        Self {
            spans: Vec::new(),
            cells: vec![Vec::new(); w * rows],
            width: w,
            origin,
            step,
            work: 0,
            length: 0.,
            width_range: [f64::INFINITY, 0.],
            exposed: 0,
            soil_removed: 0.,
            rock_removed: 0.,
            form,
        }
    }

    pub(super) fn add(
        &mut self,
        points: [DVec2; 4],
        ends: [Section; 2],
        speed: f64,
        q: f64,
    ) -> Result<()> {
        let [a, b, c, d] = points;
        let len = b.distance(c);
        if len < 1e-6 {
            return Ok(());
        }
        // Cubic Hermite interpolation with shared tangent directions. Limit
        // handles by this link's length to avoid loops at uneven junctions.
        let m = (c - a).normalize_or_zero() * len;
        let n = (d - b).normalize_or_zero() * len;
        let [u, v] = ends;
        let mut start = b;
        let mut from = u;
        for k in 1..=3 {
            let t = k as f64 / 3.;
            let r = 1. - t;
            let end = b + (c - b) * (t * t * (3. - 2. * t)) + (m * r - n * t) * r * t;
            let to = Section {
                radius: u.radius * r + v.radius * t,
                excavation: u.excavation * r + v.excavation * t,
                bias: u.bias * r + v.bias * t,
                freeboard: u.freeboard * r + v.freeboard * t,
            };
            let delta = end - start;
            let pad = DVec2::splat(from.radius.max(to.radius));
            let lo = (start.min(end) - pad - self.origin) / self.step;
            let hi = (start.max(end) + pad - self.origin) / self.step;
            let id = self.spans.len();
            if id >= 1_000_000 {
                return Err(invalid(
                    "Channel span budget exceeded; increase spring area",
                ));
            }
            for z in lo.y.max(0.) as usize..=(hi.y as usize).min(self.cells.len() / self.width - 1)
            {
                for x in lo.x.max(0.) as usize..=(hi.x as usize).min(self.width - 1) {
                    self.work += 1;
                    if self.work > 32_000_000 {
                        return Err(invalid(
                            "Channel index exceeds 32M entries; increase spring area or reduce width",
                        ));
                    }
                    self.cells[z * self.width + x].push(id as u32);
                }
            }
            self.length += delta.length();
            self.width_range[0] = self.width_range[0].min(2. * to.radius);
            self.width_range[1] = self.width_range[1].max(2. * to.radius);
            self.spans.push(Span {
                start,
                delta,
                inv_len_sq: delta.length_squared().max(1e-16).recip(),
                from,
                to,
                speed,
                q,
            });
            start = end;
            from = to;
        }
        Ok(())
    }

    pub(crate) fn sample(&self, point: DVec2) -> (f64, Water) {
        let p = (point - self.origin) / self.step;
        let edge = p
            .min_element()
            .min(self.width as f64 - 1. - p.x)
            .min((self.cells.len() / self.width) as f64 - 1. - p.y);
        let mut water = Water::default();
        if edge <= 0. {
            return (0., water);
        }
        let mut best = 0.;
        let mut bank = 0.;
        for &id in &self.cells[p.y as usize * self.width + p.x as usize] {
            let span = &self.spans[id as usize];
            let diff = point - span.start;
            let t = (diff.dot(span.delta) * span.inv_len_sq).clamp(0., 1.);
            let offset = diff - span.delta * t;
            let (a, b) = (span.from, span.to);
            let radius = a.radius + (b.radius - a.radius) * t;
            let profile = 1. - offset.length_squared() / (radius * radius);
            if profile <= 0. {
                continue;
            }
            let along = span.delta * span.inv_len_sq.sqrt();
            // Move the deepest line towards the outer bank in bends.
            let side = along.perp_dot(offset) / radius;
            let bias = a.bias + (b.bias - a.bias) * t;
            let cut = (a.excavation + (b.excavation - a.excavation) * t)
                * profile
                * (1. + side * bias).min(1. / profile);
            if cut > best {
                best = cut;
                bank = a.freeboard + (b.freeboard - a.freeboard) * t;
                water.velocity_m_s = (along * (span.speed * profile)).to_array();
                water.discharge_m3_s = span.q;
            }
        }
        let soil = self.form.soil_depth_m;
        let cut = (best.min(soil) + (best - soil).max(0.) * self.form.bedrock_erodibility)
            * (edge / 3.).min(1.);
        water.depth_m = (cut - bank).max(0.);
        if water.depth_m <= 0. {
            water = Water::default();
        }
        (cut, water)
    }

    pub(super) fn bake(&mut self, h: &mut [f64], water: &mut [Water]) {
        let cell_area = self.step * self.step;
        for (i, v) in water.iter_mut().enumerate() {
            if self.cells[i].is_empty() {
                continue;
            }
            let point = self.origin
                + DVec2::new((i % self.width) as f64, (i / self.width) as f64) * self.step;
            let (cut, river) = self.sample(point);
            if cut <= 0. {
                continue;
            }
            self.soil_removed += cut.min(self.form.soil_depth_m) * cell_area;
            self.rock_removed += (cut - self.form.soil_depth_m).max(0.) * cell_area;
            self.exposed += usize::from(cut >= self.form.soil_depth_m);
            h[i] -= cut;
            if v.depth_m > 0. {
                // Preserve the spill elevation where the channel enters a lake.
                v.depth_m += cut;
            } else {
                *v = river;
            }
        }
    }
}
