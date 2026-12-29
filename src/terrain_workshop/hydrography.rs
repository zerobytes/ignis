//! Regional perennial water. The routing forest belongs to terrain generation.
//! Its equilibrium storage is separate from transient Earthwork inventories.
use super::{
    erosion::{self, Drainage},
    *,
};
mod channel;
mod geology;
mod inflow;
pub use channel::ChannelForm;
pub use geology::{Bed, Geology, Lithology};
use channel::{Channels, Section};
pub(crate) use channel::survey;
use glam::DVec2;
use serde_json::{Value, json};

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct Settings {
    pub spring_area_m2: f64,
    /// Short, isolated shore drains remain diffuse. Lake outlets are exempt.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub min_inlet_length_m: Option<f64>,
    pub recharge_mm_day: f64,
    pub bankfull_width_m: f64,
    pub incision_m: f64,
    pub min_lake_area_m2: f64,
    pub min_lake_depth_m: f64,
    /// E-folding distance of excess kinetic energy. None keeps discharge-only flow.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub current_decay_m: Option<f64>,
    /// Lateral bend amplitude in local bankfull widths.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub meander: Option<f64>,
    /// Only publish perennial reaches that have a receiving lake in this chart.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lake_bound: Option<bool>,
    /// Variable cross-sections with an erodible soil mantle above bedrock.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub channel_form: Option<ChannelForm>,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            spring_area_m2: 100_000.,
            min_inlet_length_m: None,
            recharge_mm_day: 2.,
            bankfull_width_m: 12.,
            incision_m: 1.2,
            min_lake_area_m2: 500.,
            min_lake_depth_m: 0.25,
            current_decay_m: None,
            meander: None,
            lake_bound: None,
            channel_form: None,
        }
    }
}
impl Settings {
    pub(crate) fn validate(self, step: f64) -> Result<()> {
        if let Some(g) = self.channel_form.and_then(|form| form.geology) {
            g.validate()?;
        }
        if let Some(form) = self.channel_form
            && (!(0.0..=1.).contains(&form.bank_softness)
                || !(0.0..=0.65).contains(&form.width_variation)
                || !(0.0..=1000.).contains(&form.soil_depth_m)
                || !(0.0..=1.).contains(&form.bedrock_erodibility)
                || (form.soil_depth_m == 0. && form.bedrock_erodibility == 0.))
        {
            return Err(invalid(
                "Channel form needs bank softness 0..1, width variation 0..0.65, soil depth 0..1000 m and rock erodibility 0..1 with some erodible material",
            ));
        }
        if self.min_inlet_length_m.is_some_and(|m| !(0.0..=1e7).contains(&m)) {
            return Err(invalid("min_inlet_length_m must be in 0..10000000 metres"));
        }
        if self.meander.is_some_and(|x| !(0.0..=2.).contains(&x)) {
            return Err(invalid("meander must be in 0..2 bankfull widths"));
        }
        if self
            .current_decay_m
            .is_some_and(|x| !(0.1..=1000.).contains(&x))
        {
            return Err(invalid(
                "current_decay_m must be between 0.1 and 1000 metres",
            ));
        }
        if !(1.0..=1e14).contains(&self.spring_area_m2)
            || !(0.001..=500.).contains(&self.recharge_mm_day)
            || !(0.1..=2000.).contains(&self.bankfull_width_m)
            || !(0.01..=100.).contains(&self.incision_m)
            || !(0.0..=1e14).contains(&self.min_lake_area_m2)
            || !(0.0..=10000.).contains(&self.min_lake_depth_m)
            || self.bankfull_width_m > step * 32.
        {
            return Err(invalid(
                "Invalid watershed parameters or channel width exceeds 32 sampling intervals",
            ));
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Default, Serialize)]
pub struct Water {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bed: Option<Bed>,
    pub depth_m: f64,
    pub velocity_m_s: [f64; 2],
    pub discharge_m3_s: f64,
}
pub(crate) struct Network {
    pub water: Vec<Water>,
    pub report: Value,
    pub channels: Option<Channels>,
}

pub(super) fn generate(
    h: &mut [f64],
    w: usize,
    step: f64,
    s: Settings,
    origin: [f64; 2],
    gravity: f64,
    d: &mut Drainage,
) -> Result<Network> {
    s.validate(step)?;
    let n = h.len();
    let rows = n / w;
    let point = |i: usize| DVec2::new((i % w) as f64, (i / w) as f64) * step + DVec2::from(origin);
    // Prefer steepest descent on slopes. Keep Priority-Flood's acyclic
    // receivers through flats and across natural spillways.
    d.area.fill(step * step);
    for &i in &d.order {
        if d.parent[i] == i {
            continue;
        }
        let mut slope = 0.;
        for (j, l) in erosion::neighbors(i, w, n) {
            let drop = (d.filled[i] - d.filled[j]) / l;
            if drop > slope {
                slope = drop;
                d.parent[i] = j;
            }
        }
        let p = d.parent[i];
        d.basin[i] = d.basin[p];
        d.distance[i] = d.distance[p] + point(i).distance(point(p));
    }
    for &i in d.order.iter().rev() {
        let p = d.parent[i];
        if p != i {
            d.area[p] += d.area[i];
        }
    }
    let mut water = vec![Water::default(); n];
    let mut basin_cell = vec![usize::MAX; n];
    let mut lakes = Vec::new();
    let mut lake_count = 0;
    let mut component = Vec::new();
    for &i in &d.order {
        let level = d.filled[i];
        if basin_cell[i] != usize::MAX || level <= h[i] {
            continue;
        }
        component.clear();
        component.push(i);
        basin_cell[i] = i;
        let mut deepest = i;
        let mut outlet = d.parent[i];
        let mut cursor = 0;
        while cursor < component.len() {
            let k = component[cursor];
            cursor += 1;
            if h[k] < h[deepest] {
                deepest = k
            }
            let p = d.parent[k];
            if h[p] >= level && d.area[p] > d.area[outlet] {
                outlet = p
            }
            for (j, _) in erosion::neighbors(k, w, n) {
                if basin_cell[j] == usize::MAX && h[j] < level && d.filled[j] == level {
                    component.push(j);
                    basin_cell[j] = i;
                }
            }
        }
        let area = component.len() as f64 * step * step;
        if area < s.min_lake_area_m2 || level - h[deepest] < s.min_lake_depth_m {
            continue;
        }
        lake_count += 1;
        for &j in &component {
            water[j].depth_m = level - h[j];
        }
        lakes.push((area, deepest, outlet, level, i));
    }
    lakes.sort_by(|a, b| b.0.total_cmp(&a.0));
    let mut hidden = vec![false; n];
    if let Some(minimum) = s.min_inlet_length_m.filter(|m| *m > 0.) {
        // Longest continuous path from a spring to each shore crossing.
        // Propagate the decision back up the entire tributary, stopping
        // at lake cells. Catchment areas and spill connections stay intact.
        let mut length = vec![0_f64; n];
        for &i in d.order.iter().rev() {
            let p = d.parent[i];
            if i == p || d.area[i] < s.spring_area_m2 {
                continue;
            }
            if water[i].depth_m > 0. {
                length[p] = minimum;
                continue;
            }
            let path = length[i] + point(i).distance(point(p));
            if water[p].depth_m > 0. {
                hidden[i] = path < minimum;
            } else {
                length[p] = length[p].max(path);
            }
        }
        for &i in &d.order {
            if water[i].depth_m == 0. && hidden[d.parent[i]] {
                hidden[i] = true;
            }
        }
    }
    // Count edges entering each connected basin before carving changes dry
    // cells into channels. Many springs may share a single mouth.
    let mut mouths = vec![0u32; n];
    let mut diffuse = vec![0u32; n];
    for (i, &p) in d.parent.iter().enumerate() {
        if water[i].depth_m == 0. && d.area[i] >= s.spring_area_m2 && water[p].depth_m > 0. {
            if hidden[i] {
                diffuse[basin_cell[p]] += 1;
            } else {
                mouths[basin_cell[p]] += 1;
            }
        }
    }
    let lakes: Vec<_> = lakes
        .iter()
        .take(32)
        .map(|&(area, k, p, level, id)| {
            json!({"area_m2":area, "inlet_count":mouths[id], "diffuse_drains":diffuse[id], "deepest_xz_m":point(k).to_array(),
               "spill_xz_m":point(p).to_array(), "level_m":level, "max_depth_m":level-h[k]})
        })
        .collect();
    // Work back from receivers. A lake accepts all inflows. Its spillway
    // can itself feed a second lake. Keep the catchment area of every cell
    // even when a boundary-draining reach is excluded from publication.
    let closed = s.lake_bound.unwrap_or(false);
    let mut destination = vec![usize::MAX; n];
    let mut incoming = vec![0u8; n];
    let mut excluded = 0usize;
    for &i in &d.order {
        let p = d.parent[i];
        if water[i].depth_m > 0. {
            destination[i] = i;
        } else if i != p {
            destination[i] = destination[p];
        }
        if i != p && !hidden[i] && d.area[i] >= s.spring_area_m2 {
            if closed && destination[i] == usize::MAX {
                excluded += 1;
            } else {
                incoming[p] += 1;
            }
        }
    }
    let active =
        |i: usize| !hidden[i] && d.area[i] >= s.spring_area_m2 && (!closed || destination[i] != usize::MAX);
    let mut upstream = (0..n).collect::<Vec<_>>();
    for &i in &d.order {
        let p = d.parent[i];
        if active(i) && (upstream[p] == p || d.area[upstream[p]] < d.area[i]) {
            upstream[p] = i;
        }
    }
    let scale_at = |i: usize| (d.area[i] / s.spring_area_m2).powf(0.24).min(2.5);
    let amplitude = s.meander.unwrap_or(0.);
    let softness = s.channel_form.map_or(0., |f| f.bank_softness);
    let mut bends = Vec::new();
    if amplitude > 0. {
        // One shared point per node, including junctions. Integrate phase
        // along the channel, so widening downstream changes wavelength
        // continuously. Smooth over the dominant valley path on both sides.
        let mut phase = vec![0.; n];
        bends = (0..n).map(point).collect();
        for &i in &d.order {
            let p = d.parent[i];
            if !active(i) || i == p || water[i].depth_m > 0. {
                continue;
            }
            let width = (s.bankfull_width_m * scale_at(i)).max(2. * step);
            let valley = DVec3::new(point(i).x, 0., point(i).y) / (9. * width);
            let wavelength = (12. + softness * (4. * noise(valley, 812) - 1.5)) * width;
            phase[i] = phase[p] + std::f64::consts::TAU * point(i).distance(point(p)) / wavelength;
            let mut a = i;
            let mut b = i;
            let mut mean = point(i);
            let mut weight = 1.;
            let count = (2. * width / step).ceil().min(12.) as usize;
            for j in 1..=count {
                if water[upstream[a]].depth_m == 0. {
                    a = upstream[a];
                }
                if water[b].depth_m == 0. {
                    b = d.parent[b];
                }
                let t = 1. - j as f64 / (count + 1) as f64;
                mean += (point(a) + point(b)) * t;
                weight += 2. * t;
            }
            let tangent = (point(b) - point(a)).normalize_or_zero();
            let normal = DVec2::new(-tangent.y, tangent.x);
            let angle = phase[i] + (0.39 * phase[i]).sin() * 0.65;
            let bank = (mean / weight - point(i)).dot(normal);
            let lateral =
                bank + amplitude * width * (0.78 * angle.cos() + 0.22 * (angle * 1.73).cos());
            // Confine bends where valley walls rise quickly. Pin lake and
            // spring connections, and never move a node out of the chart.
            let grade = (d.filled[a] - d.filled[b]).abs() / point(a).distance(point(b)).max(step);
            let taper =
                point(a).distance(point(i)).min(point(b).distance(point(i))) / (1.6 * width);
            let edge = (i % w).min(w - 1 - i % w).min(i / w).min(rows - 1 - i / w) as f64 * step;
            let limit = (1.6 * width).min((4. + 2. * softness) * step).min(edge);
            let bend = lateral * taper.min(1.) / (1. + grade * 6.);
            bends[i] += normal
                * if s.channel_form.is_some() {
                    // A hard clamp flattens consecutive crests into long chords.
                    let excursion = amplitude
                        * width
                        * (0.64 * angle.sin()
                            + 0.28 * (1.91 * angle + 0.8).sin()
                            + 0.08 * (3.28 * angle).sin());
                    // Follow broad bends in open valleys. A steep cross-slope
                    // on the proposed side constrains the lateral excursion.
                    let side = normal * excursion.signum() * (width / step);
                    let x = (i % w) as f64 + side.x;
                    let z = (i / w) as f64 + side.y;
                    let j = (z.round() as usize).min(rows - 1) * w + (x.round() as usize).min(w - 1);
                    let wall = (h[j] - d.filled[i]).max(0.) / width;
                    let swing = excursion * (1. + softness * (0.34 + 0.36 * noise(valley, 97)))
                        / (1. + softness * 2. * wall);
                    let offset = (bank + swing) * taper.min(1.) / (1. + grade * 2.5);
                    limit * (offset / limit.max(1e-6)).tanh()
                } else {
                    bend.clamp(-limit, limit)
                };
        }
        // Relax the D8 staircase and rapid changes in valley orientation.
        // Jacobi updates preserve junctions regardless of traversal order.
        let mut next = bends.clone();
        for _ in 0..8 {
            for &i in &d.order {
                let p = d.parent[i];
                if !active(i) || upstream[i] == i || i == p || water[i].depth_m > 0. {
                    continue;
                }
                next[i] = bends[i] * 0.5 + (bends[upstream[i]] + bends[p]) * 0.25;
            }
            std::mem::swap(&mut bends, &mut next);
        }
    }
    let centre = |i: usize| {
        if !bends.is_empty() {
            return bends[i];
        }
        let p = point(i);
        if upstream[i] == i || d.parent[i] == i || d.filled[i] > h[i] {
            return p;
        }
        p + ((point(upstream[i]) + point(d.parent[i])) * 0.5 - p).clamp_length_max(0.38 * step)
    };
    // Solve d(v²)/ds = 2g slope - (v² - v_base²)/L analytically.
    // Store discharge-weighted excess energy at each receiving node. A lake
    // absorbs the inflow and its outlet starts again at base speed.
    let mut energy = Vec::new();
    let mut peak_speed = 0f64;
    let mut carried_reaches = 0usize;
    if let Some(decay) = s.current_decay_m {
        energy.resize(n, 0f64);
        for &i in d.order.iter().rev() {
            let p = d.parent[i];
            if i == p || !active(i) || water[i].depth_m > 0. {
                continue;
            }
            let distance = centre(i).distance(centre(p)).max(1e-6);
            let fall = (d.filled[i] - d.filled[p]).max(0.);
            let loss = -(-distance / decay).exp_m1();
            let inherited = energy[i] / d.area[i];
            let gained = 2. * gravity * fall * decay / distance * loss;
            let exit = ((1. - loss) * inherited + gained).min(25.);
            energy[p] += exit * d.area[i];
            energy[i] = exit;
            carried_reaches += usize::from(inherited > 0. && fall == 0.);
        }
    }
    let mut springs = Vec::new();
    let mut confluences = 0;
    let mut length = 0.;
    let mut work = 0usize;
    let mut cut = vec![0f64; n];
    let mut peak_q = 0f64;
    let mut spring_count = 0;
    // A new spring opens gradually. Keep lake outlets and the main stem
    // through each confluence at their established section.
    let mut opening = Vec::new();
    if closed || s.channel_form.is_some() {
        opening.resize(n, 1.);
        for &i in d.order.iter().rev() {
            if !active(i) || destination[i] == i || incoming[i] > 1 {
                continue;
            }
            let a = upstream[i];
            opening[i] = if a == i {
                0.
            } else {
                (opening[a] + centre(a).distance(centre(i)) / (3. * s.bankfull_width_m)).min(1.)
            };
        }
    }
    let mut channels = s
        .channel_form
        .map(|form| Channels::new(w, rows, origin.into(), step, form));
    let mut sections = Vec::new();
    let mut branch = Vec::new();
    if let Some(form) = s.channel_form {
        // Distances run along the routed channel, independent of grid axes.
        // A lake initiates a fresh longitudinal profile at its spillway.
        let mut distance = vec![0.; n];
        let mut phase = vec![0.; n];
        let mut to_lake = vec![f64::INFINITY; n];
        for &i in &d.order {
            if destination[i] == i {
                to_lake[i] = 0.;
            } else if active(i) {
                let p = d.parent[i];
                to_lake[i] = to_lake[p] + centre(i).distance(centre(p));
            }
        }
        sections.resize(n, Section::default());
        branch.resize(n, usize::MAX);
        // A spill constrains every reach below it, even when the principal
        // tributary at a junction comes from a different catchment.
        let mut ceiling = vec![f64::INFINITY; n];
        for &i in d.order.iter().rev() {
            if !active(i) {
                continue;
            }
            let a = upstream[i];
            let p = d.parent[i];
            if destination[i] == i {
                ceiling[i] = d.filled[i];
            }
            ceiling[p] = ceiling[p].min(ceiling[i]);
            if destination[i] == i {
                continue;
            }
            branch[i] = if branch[a] == usize::MAX { i } else { branch[a] };
            let scale = scale_at(i);
            let width = s.bankfull_width_m * scale;
            let len = centre(a).distance(centre(i));
            if a == i {
                distance[i] = f64::INFINITY;
            } else {
                distance[i] = distance[a] + len;
                phase[i] = phase[a] + std::f64::consts::TAU * len / (6. * width.max(step));
            }
            let angle = phase[i] + 0.58 * (0.47 * phase[i]).sin();
            let bend = (centre(i) - centre(a))
                .normalize_or_zero()
                .perp_dot((centre(p) - centre(i)).normalize_or_zero());
            let pool = 0.5 + 0.5 * (angle + 0.9).cos();
            let shore = (distance[i].min(to_lake[i]) / (3. * width)).min(1.);
            let inland = shore * shore * (3. - 2. * shore);
            let variation = 0.66 * (angle - 0.5).sin() + 0.34 * (0.53 * angle + 1.2).sin();
            let width_factor = 1. + form.width_variation * variation * inland
                + 0.38 * (1. - inland) + softness * 0.44 * (1. - inland).powi(4);
            let growth = opening[i];
            let radius = (0.5 * width * width_factor * (0.50 + 0.50 * growth)).max(step * 0.86);
            let scour = (0.35 + 0.15 * scale + 0.33 * pool + 0.22 * bend.abs()).min(1.);
            let excavation = s.incision_m * scour * (0.28 + 0.72 * growth);
            let freeboard = 0.15
                * excavation.min(form.soil_depth_m + excavation * form.bedrock_erodibility)
                * inland;
            sections[i] = Section {
                stage: 0.,
                radius,
                excavation,
                // Local fall plus the inherited energy of upstream reaches.
                competence: if form.geology.is_some() {
                    let slope = (d.filled[i] - d.filled[p]).max(0.)
                        / centre(i).distance(centre(p)).max(0.25 * step);
                    let carry = energy.get(i).copied().unwrap_or(0.) / (2. * gravity.max(1e-6));
                    let power = slope * width + carry;
                    power / (power + 0.45)
                } else { 0. },
                bias: -(bend * 2.8).clamp(-0.75, 0.75),
                freeboard,
            };
        }
        // Survey the bent axis, not the original D8 route. Work upstream
        // from fixed lake levels so every tributary shares its junction's
        // stage and no reach rises in the direction of flow.
        for &i in &d.order {
            let p = d.parent[i];
            sections[i].stage = if destination[i] == i || i == p || !active(i) {
                d.filled[i]
            } else {
                let uv = (centre(i) - DVec2::from(origin)) / step;
                let level = channel::survey(uv, w, rows, |k| h[k]) - sections[i].freeboard;
                level.min(ceiling[i]).max(sections[p].stage)
            };
        }
    }
    let mut inlets = Vec::new();
    // Carve a continuous cross-section around each reach, taking the deepest
    // cut at junctions instead of summing overlapping incisions.
    for &i in &d.order {
        let p = d.parent[i];
        if !active(i) || i == p || destination[i] == i {
            continue;
        }
        let q = d.area[i] * s.recharge_mm_day / 86_400_000.;
        peak_q = peak_q.max(q);
        if incoming[i] == 0 {
            spring_count += 1;
            if springs.len() < 32 {
                let outlet = if closed { destination[i] } else { d.basin[i] };
                springs.push(json!({"xz_m":centre(i).to_array(),"head_m":d.filled[i],"discharge_m3_s":q,"outlet_xz_m":point(outlet).to_array()}));
            }
        }
        if incoming[i] > 1 {
            confluences += 1;
        }
        let a = centre(i);
        let ab = centre(p) - a;
        if ab.length_squared() < 1e-12 {
            continue;
        }
        length += ab.length();
        let scale = scale_at(i);
        let r = (s.bankfull_width_m * 0.5 * scale).max(step * if closed { 1.35 } else { 0.8 });
        let depth = s.incision_m * (0.55 + 0.18 * scale);
        let base = if let Some(form) = s.channel_form {
            let section = sections[i];
            let depth = section.excavation.min(form.soil_depth_m)
                + (section.excavation - form.soil_depth_m).max(0.) * form.bedrock_erodibility;
            q / (section.radius * (depth - section.freeboard).max(1e-6))
        } else {
            q / (r * depth)
        };
        let speed = energy
            .get(i)
            .map_or(base, |v2| (base * base + v2).sqrt())
            .min(5.);
        peak_speed = peak_speed.max(speed);
        if destination[p] == p && speed > 0. && q > 0. {
            // Average the approach over the last bend, rather than aiming
            // an entire plume along the final raster edge.
            let approach = centre(p) - centre(upstream[i]);
            inlets.push(inflow::Inlet {
                cell: p,
                axis: (ab + 0.5 * approach).normalize_or(ab.normalize()),
                radius: sections.get(i).map_or(r, |section| section.radius),
                speed,
                discharge: q,
            });
        }
        if let Some(field) = channels.as_mut() {
            let prev = upstream[i];
            let next = d.parent[p];
            let end = if active(p) && destination[p] != p {
                sections[p]
            } else {
                Section {
                    stage: sections[p].stage,
                    freeboard: 0.,
                    ..sections[i]
                }
            };
            let b = centre(p);
            let after = if destination[p] == p {
                b + ab
            } else {
                centre(next)
            };
            field.add(
                branch[i],
                destination[p] == p,
                [centre(prev), a, b, after],
                [sections[i], end],
                speed,
                q,
            )?;
            // Continue through the last wet lake node. A round cap at the
            // first dry node otherwise pinches a diagonal spillway shut.
            if destination[prev] == prev {
                let lip = Section {
                    stage: sections[prev].stage,
                    freeboard: 0.,
                    ..sections[i]
                };
                let start = centre(prev);
                field.add(branch[i], true, [start, start, a, b], [lip, sections[i]], speed, q)?;
            }
            continue;
        }
        let reach = (a - point(i))
            .abs()
            .max((centre(p) - point(i)).abs())
            .max_element();
        let pad = if bends.is_empty() {
            (r / step).ceil() as usize + 1
        } else {
            ((r + reach) / step).ceil() as usize
        };
        work += (2 * pad + 1).pow(2);
        if work > 32_000_000 {
            return Err(invalid(
                "Channel raster work exceeded 32M samples; increase spring area or reduce width",
            ));
        }
        for z in (i / w).saturating_sub(pad)..=(i / w + pad).min(rows - 1) {
            for x in (i % w).saturating_sub(pad)..=(i % w + pad).min(w - 1) {
                let j = z * w + x;
                let delta = point(j) - a;
                let t = (delta.dot(ab) / ab.length_squared()).clamp(0., 1.);
                let growth = if closed {
                    opening[i] + t * (opening[p] - opening[i])
                } else {
                    1.
                };
                let radius = r * (0.68 + 0.32 * growth);
                let profile = 1. - (delta - ab * t).length_squared() / (radius * radius);
                if profile <= 0. {
                    continue;
                }
                let edge = x.min(z).min(w - 1 - x).min(rows - 1 - z) as f64;
                let section = profile * profile * (edge / 3.).min(1.) * (0.25 + 0.75 * growth);
                // Continue the bed through the shallow lip of an inlet or
                // spillway without changing the lake's horizontal surface.
                if destination[j] == j {
                    if d.filled[j] == d.filled[p] || d.filled[j] == d.filled[i] {
                        let lake_depth = d.filled[j] - h[j];
                        cut[j] = cut[j].max(depth * section - lake_depth);
                        water[j].depth_m = lake_depth + cut[j];
                    }
                    continue;
                }
                let head = (d.filled[i] + t * (d.filled[p] - d.filled[i])).min(h[j]);
                let incision = ((h[j] - head) + depth * section)
                    .min(s.incision_m)
                    .min(s.incision_m * section * 2.);
                let mut wet = incision - (h[j] - head);
                if closed {
                    // A lateral sample above the projected head used to erase
                    // an entire reach on steep slopes. Retain a wetted core
                    // within the excavation budget, tapering to zero at banks.
                    wet = wet.max(0.48 * depth * section);
                }
                if wet <= 0.
                    || wet < water[j].depth_m
                    || (wet == water[j].depth_m && q <= water[j].discharge_m3_s)
                {
                    continue;
                }
                cut[j] = incision;
                water[j] = Water {
                    bed: None,
                    depth_m: wet,
                    velocity_m_s: (ab.normalize() * speed * profile).to_array(),
                    discharge_m3_s: q,
                };
            }
        }
    }
    for (y, c) in h.iter_mut().zip(cut) {
        *y -= c;
    }
    if let Some(field) = channels.as_mut() {
        field.bake(h, &mut water, s.incision_m);
        length = field.length;
    }
    inflow::spread(&mut water, &basin_cell, w, step, s.current_decay_m, &inlets)?;
    let volume = water.iter().map(|v| v.depth_m).sum::<f64>() * step * step;
    let mut report = json!({
        "spring_count":spring_count,"springs":springs,"confluences":confluences,
        "current_decay_m":s.current_decay_m,"peak_channel_speed_m_s":peak_speed,
        "flat_reaches_with_inherited_current":carried_reaches,
        "channel_length_m":length,"peak_discharge_m3_s":peak_q,"lake_count":lake_count,
        "lakes":lakes,"storage_m3":volume,"sample_m":step,"meander":amplitude,
        "excluded_boundary_reaches":excluded,
        "outlets":if closed {"receiving_lakes"} else {"regional_boundary"}
    });
    if let Some(field) = &channels {
        report["channel_form"] = json!({
            "settings":s.channel_form,
            "bank_width_range_m":if length>0. {field.width_range} else {[0.;2]},
            "excavated_soil_m3":field.soil_removed,
            "excavated_rock_m3":field.rock_removed,
            "bedrock_samples":field.exposed,
        });
        if field.geology().is_some() {
            report["channel_form"]["sediment_m3"] = json!(field.deposited);
            report["channel_form"]["visible_rock_samples"] = json!(field.visible);
        }
    }
    Ok(Network {
        water,
        report,
        channels,
    })
}
