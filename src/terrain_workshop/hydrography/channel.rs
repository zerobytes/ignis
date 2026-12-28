//! Continuous channel cross-sections shared by the workshop bake, terrain,
//! collision, water and placement queries. Routing stays on the coarse grid.
use super::geology::BankPosition;
use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct ChannelForm {
    /// Fraction of the broad, rounded alluvial bank profile.
    pub bank_softness: f64,
    pub width_variation: f64,
    pub soil_depth_m: f64,
    pub bedrock_erodibility: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub geology: Option<Geology>,
}

impl Default for ChannelForm {
    fn default() -> Self {
        Self {
            bank_softness: 0.,
            width_variation: 0.32,
            soil_depth_m: 2.,
            bedrock_erodibility: 0.08,
            geology: None,
        }
    }
}

#[derive(Clone, Copy, Default)]
pub(super) struct Section {
    pub stage: f64,
    pub radius: f64,
    pub excavation: f64,
    pub bias: f64,
    pub freeboard: f64,
    pub competence: f64,
}

// Reconstruct the pre-cut terrain in the same coordinates for the axis
// survey and for the graded cross-section at sub-cell resolution.
pub(crate) fn survey(uv: DVec2, width: usize, rows: usize, at: impl Fn(usize) -> f64) -> f64 {
    let uv = uv.clamp(DVec2::ZERO, DVec2::new((width - 1) as f64, (rows - 1) as f64));
    let x = (uv.x as usize).min(width - 2);
    let z = (uv.y as usize).min(rows - 2);
    let row = |i| at(i) + (uv.x - x as f64) * (at(i + 1) - at(i));
    let i = z * width + x;
    row(i) + (uv.y - z as f64) * (row(i + width) - row(i))
}

#[derive(Clone, Copy)]
struct Span {
    branch: usize,
    apron: f64,
    start: DVec2,
    delta: DVec2,
    inv_len_sq: f64,
    from: Section,
    to: Section,
    speed: f64,
    q: f64,
}

// Fraction of a radius available to join the dry lip back to the hillside.
const SHOULDER: f64 = 0.45;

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
    pub(super) visible: usize,
    pub(super) deposited: f64,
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
            visible: 0,
            deposited: 0.,
            soil_removed: 0.,
            rock_removed: 0.,
            form,
        }
    }

    pub(super) fn add(
        &mut self,
        branch: usize,
        mouth: bool,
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
        // Only the terminal link may open sideways into a lake. Reserve
        // this support in the index even on the landward side of the rim.
        let apron = if mouth {
            (2. * self.step).min(1.25 * u.radius.max(v.radius)) * self.form.bank_softness
        } else {
            0.
        };
        let mut start = b;
        let mut from = u;
        let parts = if self.form.bank_softness > 0. {
            (len / 1.5).ceil().clamp(3., 8.) as usize
        } else {
            3
        };
        for k in 1..=parts {
            let t = k as f64 / parts as f64;
            let r = 1. - t;
            let end = b + (c - b) * (t * t * (3. - 2. * t)) + (m * r - n * t) * r * t;
            let to = Section {
                stage: u.stage * r + v.stage * t,
                radius: u.radius * r + v.radius * t,
                excavation: u.excavation * r + v.excavation * t,
                bias: u.bias * r + v.bias * t,
                freeboard: u.freeboard * r + v.freeboard * t,
                competence: u.competence * r + v.competence * t,
            };
            let delta = end - start;
            let pad = DVec2::splat(
                (from.radius.max(to.radius) + apron) * (1. + SHOULDER + 0.52 * self.form.bank_softness),
            );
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
                branch,
                apron,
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

    pub(crate) fn geology(&self) -> Option<Geology> {
        self.form.geology
    }

    // Bed shape can follow bank noise, but stage and current must use the
    // true station on the axis. Return an absolute elevation, not a depth.
    pub(crate) fn sample(
        &self,
        position: DVec2,
        point: DVec2,
        shore: f64,
        terrain: impl FnOnce(DVec2) -> f64,
    ) -> (f64, Water, Option<f64>) {
        let p = (point - self.origin) / self.step;
        let edge = p
            .min_element()
            .min(self.width as f64 - 1. - p.x)
            .min((self.cells.len() / self.width) as f64 - 1. - p.y);
        let mut water = Water::default();
        if edge <= 0. {
            return (0., water, None);
        }
        let mut nearest = f64::INFINITY;
        let mut stage = 0.;
        let mut direction = DVec2::ZERO;
        let mut speed = 0.;
        let mut best = 0.;
        let mut bank = 0.;
        let mut grading = 0_f64;
        let mut competence = 0.;
        let mut inner = 0.;
        let mut margin = 0.;
        let soft = self.form.bank_softness;
        let mut branch = usize::MAX;
        let mut other = 0_f64;
        let mut capacity = 0_f64;
        for &id in &self.cells[p.y as usize * self.width + p.x as usize] {
            let span = &self.spans[id as usize];
            let diff = point - span.start;
            let t = (diff.dot(span.delta) * span.inv_len_sq).clamp(0., 1.);
            let offset = diff - span.delta * t;
            let (a, b) = (span.from, span.to);
            let core = a.radius + (b.radius - a.radius) * t;
            let radius = core + span.apron * shore;
            let r2 = offset.length_squared() / (radius * radius);
            if r2 >= (1. + SHOULDER + 0.52 * soft).powi(2) {
                continue;
            }
            let along = span.delta * span.inv_len_sq.sqrt();
            let axis = position - span.start;
            let station = (axis.dot(span.delta) * span.inv_len_sq).clamp(0., 1.);
            let distance = (axis - span.delta * station).length_squared();
            if distance < nearest {
                nearest = distance;
                stage = a.stage + (b.stage - a.stage) * station;
                bank = a.freeboard + (b.freeboard - a.freeboard) * station;
                direction = along;
            }
            // Move the deepest line towards the outer bank in bends.
            let side = along.perp_dot(offset) / radius;
            let bias = a.bias + (b.bias - a.bias) * t;
            // A long depositional shelf on the inside, shorter on cut
            // banks. Ease to zero slope at the join with undisturbed soil.
            let inner_bank = (-side * bias).clamp(-1., 1.);
            let reach = 1. + soft * (0.32 + 0.20 * inner_bank);
            grading = grading.max(1. - (r2.sqrt() - reach).max(0.) / SHOULDER);
            let lip = 1. - r2 / (reach * reach);
            if lip <= 0. {
                continue;
            }
            let profile = lip * (1. - soft * (1. - lip).powi(2));
            let cut = (a.excavation + (b.excavation - a.excavation) * t)
                * profile
                * (1. + side * bias).min(1. / profile);
            if span.branch != branch {
                other = other.max(cut.min(best));
            }
            if cut > best {
                branch = span.branch;
                capacity = a.excavation + (b.excavation - a.excavation) * t;
                best = cut;
                competence = a.competence + (b.competence - a.competence) * t;
                inner = inner_bank.max(0.);
                margin = 1. - profile;
                // The shallow lateral fan decelerates as it widens.
                speed = span.speed * profile * (core / radius);
                water.discharge_m3_s = span.q;
            }
        }
        if grading == 0. {
            return (0., water, None);
        }
        // Blend only independent branches. Summing nearby chords would
        // deepen a single course every time its subdivision changes.
        if other > 0. && soft > 0. {
            best += soft * ((best * best + other * other).sqrt().min(capacity) - best).max(0.);
        }
        let soil = self.form.soil_depth_m;
        let fade = (edge / 3.).min(1.);
        let cut = if let Some(g) = self.form.geology
            && best > 0.
        {
            let (net, bed) = g.shape(
                self.form,
                point,
                best,
                competence,
                BankPosition { inner, margin },
                fade,
            );
            water.bed = Some(bed);
            // Even a thin mantle can keep a low-flow path through an outcrop.
            bank = bank.min(net * 0.55 + capacity * margin);
            net
        } else {
            (best.min(soil) + (best - soil).max(0.) * self.form.bedrock_erodibility) * fade
        };
        // Grade both shoulders against the same datum. Restore the hillside
        // beyond the dry lip. Keep the excavated floor of a receiving lake.
        let original = terrain((position - self.origin) / self.step);
        let grade = (original - stage - bank) * grading * grading * (3. - 2. * grading) * fade;
        let cut = cut + grade.max(grade * (1. - shore));
        water.velocity_m_s = (direction * speed).to_array();
        (cut, water, (best > 0.).then_some(stage))
    }

    pub(super) fn bake(&mut self, h: &mut [f64], water: &mut [Water], limit: f64) {
        let cell_area = self.step * self.step;
        for (i, v) in water.iter_mut().enumerate() {
            if self.cells[i].is_empty() {
                continue;
            }
            let point = self.origin
                + DVec2::new((i % self.width) as f64, (i / self.width) as f64) * self.step;
            let lake = v.depth_m > 0.;
            let shore = if lake { 1. } else { 0. };
            let (cut, mut river, stage) = self.sample(point, point, shore, |_| h[i]);
            let cut = cut.clamp(-limit, limit);
            if cut == 0. && stage.is_none() {
                continue;
            }
            let mut soil = self.form.soil_depth_m;
            let mut gross = cut;
            if let Some(bed) = river.bed {
                soil = f64::from(bed.soil_depth_m);
                gross += f64::from(bed.deposit_m);
                self.deposited += f64::from(bed.deposit_m) * cell_area;
                self.visible += usize::from(bed.cover * bed.exposure >= 0.5);
                v.bed = Some(bed);
            }
            self.deposited += (-gross).max(0.) * cell_area;
            self.soil_removed += gross.clamp(0., soil) * cell_area;
            self.rock_removed += (gross - soil).max(0.) * cell_area;
            self.exposed += usize::from(gross >= soil);
            h[i] -= cut;
            if lake {
                // Preserve the spill elevation where the channel enters a lake.
                v.depth_m += cut;
            } else if let Some(level) = stage.filter(|&level| level > h[i]) {
                river.depth_m = level - h[i];
                *v = river;
            }
        }
    }
}
