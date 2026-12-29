//! A bounded tangent chart sampled once from the preceding relief stack.
use super::*;
use crate::terrain_workshop::hydrography::{Bed, Geology, Lithology, Network, Settings, Water};
use glam::{DMat3, DVec2};
use std::sync::{Arc, Mutex};
mod spray;
mod stones;
mod wakes;
pub(crate) use wakes::Wakes;
pub(super) use stones::place;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Region {
    pub origin: Pose,
    pub resolution: u16,
    pub spacing_meters: f64,
    #[serde(default)]
    pub settings: Settings,
    /// Extra dyadic passes for banks, zero keeps the original raster.
    #[serde(default, skip_serializing_if = "no_detail")]
    pub bank_detail: u8,
}
fn no_detail(level: &u8) -> bool {
    *level == 0
}
impl Region {
    pub(super) fn validate(&self, r: f64) -> Result<()> {
        self.origin.frame()?;
        if self.bank_detail > 4 {
            return Err(invalid("Watershed bank_detail must be in 0..4"));
        }
        if !(17..=513).contains(&self.resolution)
            || self.resolution.is_multiple_of(2)
            || !(0.25..=1000.).contains(&self.spacing_meters)
            || self.spacing_meters * f64::from(self.resolution) > r * 0.2
            || self.origin.altitude_meters != 0.
        {
            return Err(invalid(
                "Watershed requires a zero-altitude chart, odd 17..513 samples, 0.25..1000 m spacing and span <=20% of radius",
            ));
        }
        self.settings.validate(self.spacing_meters)
    }
}

// The high byte of a permanent water vertex carries the shore envelope.
// Basin identifiers need only 19 bits (a chart has at most 513² samples).
#[derive(Clone, Copy, Default)]
pub(super) struct Rim {
    pub lake: u32,
    pub gain: f32,
}
impl Rim {
    fn new(lake: u32, weight: f64) -> Self {
        let gain = wakes::fade((weight as f32 / 0.035).sqrt());
        Self { lake, gain: (gain * 255.).round() / 255. }
    }
    fn packed(self) -> u32 {
        self.lake | ((self.gain * 255.).round() as u32) << 24
    }
    fn midpoint(self, other: Self) -> Self {
        let lake = if self.gain >= other.gain { self.lake } else { other.lake };
        let gain = |r: Self| if r.lake == lake { r.gain } else { 0. };
        Self { lake, gain: (gain(self) + gain(other)) * 0.5 }
    }
}

pub(super) struct Map {
    pub basis: DMat3,
    radius: f64,
    gravity: f32,
    w: usize,
    pub step: f64,
    half: f64,
    detail: u8,
    incision: f64,
    softness: f64,
    cut: Vec<f64>,
    wet_prefix: Vec<u32>,
    basins: Vec<u32>,
    bed: Vec<f64>,
    data: Network,
}
impl Map {
    pub fn prepare(doc: &Document, sampler: &Sampler, r: &Region) -> Result<Arc<Self>> {
        static LAST: Mutex<Option<(Document, Arc<Map>)>> = Mutex::new(None);
        if let Some((_, map)) = LAST.lock().unwrap().as_ref().filter(|(key, _)| key == doc) {
            return Ok(map.clone());
        }
        let w = usize::from(r.resolution);
        doc.orbit_tile_budget(w * w)?;
        let step = r.spacing_meters;
        let half = (w - 1) as f64 * step * 0.5;
        let basis = residency::Anchor::new(doc, r.origin)?.basis;
        let radius = doc.radius();
        let mut heights = (0..w * w)
            .map(|i| {
                let p = DVec3::new(
                    (i % w) as f64 * step - half,
                    radius,
                    (i / w) as f64 * step - half,
                );
                sampler.height((basis * p).normalize())
            })
            .collect::<Vec<_>>();
        let mut cut = heights.clone();
        let mut data = crate::terrain_workshop::watershed(
            &mut heights,
            w,
            step,
            r.settings,
            [-half; 2],
            doc.surface_gravity_mps2,
        )?;
        data.report["bank_detail"] = json!(r.bank_detail);
        data.report["bank_target_m"] = json!(step / f64::from(1u32 << r.bank_detail));
        for (v, h) in cut.iter_mut().zip(&heights) {
            *v -= h;
        }
        // A summed-area table avoids refining dry terrain between valleys.
        let mut wet_prefix = vec![0u32; (w + 1) * (w + 1)];
        for z in 0..w {
            let mut row = 0;
            for x in 0..w {
                row += u32::from(data.water[z * w + x].depth_m > 0.);
                wet_prefix[(z + 1) * (w + 1) + x + 1] = wet_prefix[z * (w + 1) + x + 1] + row;
            }
        }
        // Label connected standing water separately even at the same elevation.
        let mut basins = vec![0; w*w];
        let mut stack = Vec::new();
        let wet = |i: usize| data.water[i].depth_m > 0. && data.water[i].discharge_m3_s == 0.;
        for seed in 0..w*w {
            if basins[seed] != 0 || !wet(seed) { continue; }
            let id = seed as u32 + 1;
            basins[seed] = id;
            stack.push(seed);
            while let Some(i) = stack.pop() {
                for j in [i.wrapping_sub(w), i+w, i.wrapping_sub(1), i+1] {
                    if j < w*w && (j%w).abs_diff(i%w)<=1 && basins[j]==0 && wet(j)
                        && (heights[j]+data.water[j].depth_m-heights[i]-data.water[i].depth_m).abs() < 0.01 {
                        basins[j] = id;
                        stack.push(j);
                    }
                }
            }
        }
        let map = Arc::new(Self {
            basins,
            wet_prefix,
            gravity: doc.surface_gravity_mps2 as f32,
            bed: heights,
            basis,
            radius,
            w,
            step,
            half,
            detail: r.bank_detail,
            incision: r.settings.incision_m,
            softness: r.settings.channel_form.map_or(0., |f| f.bank_softness),
            cut,
            data,
        });
        *LAST.lock().unwrap() = Some((doc.clone(), map.clone()));
        Ok(map)
    }
    pub fn report(&self) -> &Value {
        &self.data.report
    }
    pub(super) fn geology(&self) -> Option<Geology> {
        self.data.channels.as_ref()?.geology()
    }
    /// Coarse search around wet cells. Establishment additionally requires
    /// dry soil at the actual root in the reconstructed terrain.
    pub(super) fn riparian(&self, unit: DVec3) -> bool {
        self.covers(unit, 9.)
    }
    /// Centre of the largest square with clear water at every grid sample.
    /// A long deep channel must not outrank an open basin by area alone.
    pub(super) fn launch_point(&self) -> Option<DVec3> {
        let mut row = vec![0usize; self.w + 1];
        let mut best = 0;
        let mut center = None;
        for (z, cells) in self.data.water.chunks_exact(self.w).enumerate() {
            let mut diagonal = 0;
            for (x, water) in cells.iter().enumerate() {
                let north = row[x + 1];
                let side = if water.depth_m >= 1.5 && water.discharge_m3_s == 0. {
                    1 + north.min(row[x]).min(diagonal)
                } else {
                    0
                };
                diagonal = north;
                row[x + 1] = side;
                if side > best && (side - 1) as f64 * self.step >= 10. {
                    let coord = |i: usize| (i as f64 - 0.5 * (side - 1) as f64) * self.step - self.half;
                    center = Some((self.basis * DVec3::new(coord(x), self.radius, coord(z))).normalize());
                    best = side;
                }
            }
        }
        center
    }

    pub(super) fn lake_id(&self, unit: DVec3) -> u32 {
        self.weights(unit).and_then(|weights| weights.into_iter()
            .filter(|&(i,t)| t > 0. && self.basins[i] != 0)
            .max_by(|a,b| a.1.total_cmp(&b.1)))
            .map_or(0, |(i,_)| self.basins[i])
    }

    pub fn covers(&self, unit: DVec3, pad: f64) -> bool {
        let p = self.basis.transpose() * unit;
        if p.y <= 0. || p.x.abs().max(p.z.abs()) * self.radius > (self.half + pad) * p.y {
            return false;
        }
        let uv = (DVec2::new(p.x, p.z) * (self.radius / p.y) + DVec2::splat(self.half)) / self.step;
        let radius = pad / self.step + 1.;
        let [x, z] = (uv - DVec2::splat(radius))
            .max(DVec2::ZERO)
            .as_uvec2()
            .to_array();
        let [u, v] = (uv + DVec2::splat(radius))
            .ceil()
            .min(DVec2::splat(self.w as f64))
            .as_uvec2()
            .to_array();
        let sum = |i: u32, j: u32| self.wet_prefix[j as usize * (self.w + 1) + i as usize];
        sum(u, v) + sum(x, z) > sum(u, z) + sum(x, v)
    }
    fn weights(&self, unit: DVec3) -> Option<[(usize, f64); 3]> {
        let p = self.basis.transpose() * unit;
        if p.y <= 0. {
            return None;
        }
        let uv = (DVec2::new(p.x, p.z) * (self.radius / p.y) + DVec2::splat(self.half)) / self.step;
        if uv.min_element() < 0. || uv.max_element() >= (self.w - 1) as f64 {
            return None;
        }
        let i = uv.y as usize * self.w + uv.x as usize;
        let [x, z] = uv.fract().to_array();
        Some(if x + z <= 1. {
            [(i, 1. - x - z), (i + 1, x), (i + self.w, z)]
        } else {
            [
                (i + 1, 1. - z),
                (i + self.w, 1. - x),
                (i + 1 + self.w, x + z - 1.),
            ]
        })
    }
    // Quadratic B-splines across the routed cross-sections. The compact
    // support and positive weights keep channel joins continuous and avoid
    // ringing into dry ground. Warp in chart metres, never in camera space.
    fn profile(&self, u: DVec3, bed: Option<f64>) -> (f64, Water, f64, f32, Rim) {
        let mut water = Water::default();
        if !self.covers(u, self.step) {
            return (0., water, 0., 0., Rim::default());
        }
        let local = self.basis.transpose() * u;
        let p = DVec2::new(local.x, local.z) * (self.radius / local.y);
        let edge = (self.half - p.abs().max_element()) / self.step;
        if edge <= 0. {
            return (0., water, 0., 0., Rim::default());
        }
        let scale = self.step.min(8.);
        let point = DVec3::new(p.x, 0., p.y) / scale;
        let offset = |seed| {
            0.21 * noise(point * 0.74, seed)
                + 0.065 * noise(point * 2.36, seed + 1)
                + 0.021 * noise(point * 5.3, seed + 2)
        };
        let warped = p + scale * DVec2::new(offset(6121), offset(3412));
        let uv = (warped + DVec2::splat(self.half)) / self.step;
        let mut cut = 0.;
        let mut above = 0.;
        let channels = self.data.channels.as_ref();
        let base = uv.round();
        let weights = |f: f64| {
            [
                0.5 * (0.5 - f).powi(2),
                0.75 - f * f,
                0.5 * (0.5 + f).powi(2),
            ]
        };
        let wx = weights(uv.x - base.x);
        let wz = weights(uv.y - base.y);
        let mut river = 0.;
        let mut channel_stage = None;
        let mut lake = 0.;
        let mut lake_head = 0.;
        let mut basin_id = 0;
        let mut inflow = DVec2::ZERO;
        let mut mixing = 0.;
        let mut relief = 0.;
        let mut flow = DVec2::ZERO;
        for (j, b) in wz.into_iter().enumerate() {
            let z = base.y as isize + j as isize - 1;
            if z < 0 || z >= self.w as isize {
                continue;
            }
            for (i, a) in wx.into_iter().enumerate() {
                let x = base.x as isize + i as isize - 1;
                if x < 0 || x >= self.w as isize {
                    continue;
                }
                let k = z as usize * self.w + x as usize;
                let weight = a * b;
                let sample = self.data.water[k];
                relief += (self.bed[k] + self.cut[k]) * weight;
                if channels.is_none() {
                    cut += self.cut[k] * weight;
                }
                if sample.discharge_m3_s > 0. {
                    if channels.is_some() { continue; }
                    river += weight;
                    water.depth_m += weight * sample.depth_m;
                    water.discharge_m3_s += weight * sample.discharge_m3_s;
                    flow += weight * DVec2::from(sample.velocity_m_s);
                } else if sample.depth_m > 0. {
                    let head = self.bed[k] + sample.depth_m;
                    if weight > 0. && (lake == 0. || (head - lake_head).abs() < 1e-5) {
                        if lake == 0. { basin_id = self.basins[k]; }
                        lake_head = head;
                        lake += weight;
                        inflow += weight * DVec2::from(sample.velocity_m_s);
                    }
                }
            }
        }
        if let Some(field) = channels {
            // The spline footprint follows the receiving shoreline. Open
            // both sides into that contour, even for an oblique approach.
            // The rising flank of the spline eases into the unflared river.
            let shore = (lake * 1.65).clamp(0., 1.);
            (cut, water, channel_stage) = field.sample(p, warped, shore, |uv| {
                crate::terrain_workshop::hydrography::survey(uv, self.w, self.w, |k| {
                    self.bed[k] + self.cut[k]
                })
            });
        }
        // Break up the lake contour by varying the supporting bed near its
        // rim. The spill plane stays level, including at stream mouths.
        let rim = 4. * lake * (1. - lake).max(0.);
        let ease = |x: f64| {
            let t = x.clamp(0., 1.);
            t * t * (3. - 2. * t)
        };
        let soft = self.softness;
        let basin = ease(lake * 2.5);
        let join = basin * soft;
        let mut shelf = 0.;
        if soft > 0. && lake > 0. {
            // Compress the surveyed relief on both sides of the strand.
            // Keep the underlying river incision separate so the beach
            // cannot dam an inlet. Let the channel flare into the basin.
            let stage = relief - lake_head;
            let width = (0.18 * scale).max(0.15);
            let blend = soft * rim * (1. - ease(stage.abs() / (2. * width)));
            let mouth = ease(cut / (0.31 * self.incision));
            shelf = blend * (0.73 * stage + width * (0.06 + 0.35 * mouth));
        }
        cut += shelf + rim * self.incision.min(1.) * 0.095 * noise(point * 1.7, 931);
        let fade = edge.min(1.);
        let cut = cut.clamp(-self.incision, self.incision) * fade;
        if let Some(h) = bed {
            // A dry neighbour has negative clearance. Blending only positive
            // depths spreads a thin sheet over the whole spline footprint.
            let deficit = (1. - river - lake).max(0.) * 0.046 * self.incision;
            let channel = if channels.is_some() {
                let column = channel_stage.map_or(0., |level| level - h);
                above = (-column).max(0.);
                river = if column > 0. { 1. } else { 0. };
                flow = DVec2::from(water.velocity_m_s);
                column.max(0.)
            } else {
                (water.depth_m - deficit).max(0.) * fade
            };
            let inundation = if lake > 1e-6 {
                (lake_head - h).max(0.)
            } else {
                0.
            };
            water.depth_m = channel.max(inundation);
            if lake > 1e-6 {
                let stage = lake_head - h;
                // The basin imposes its radial level regardless of bank
                // softness. Only the momentum handoff uses the material.
                let tip = channel_stage.map_or_else(
                    || if channel > 0. { channel } else { stage },
                    |level| level - h,
                );
                let signed = stage + (tip - stage).max(0.) * (1. - basin);
                water.depth_m = signed.max(0.);
                above = (-signed).max(0.);
                if self.geology().is_some() {
                    let patch = noise(point * 0.62, 895);
                    let high = 0.58 + 0.29 * patch;
                    let shore = soft * ease(lake * 12.) * ease(1. + stage / high)
                        * (1. - ease((stage - 0.85) / 1.8));
                    if shore > 0. {
                        let bed = water.bed.get_or_insert_default();
                        let mix = (shore as f32 - bed.cover).max(0.);
                        bed.gravel += mix * (0.46 + 0.32 * patch as f32 - bed.gravel);
                        bed.cover += mix;
                    }
                }
            }
            let retained = if channel > 0. && river > 0. {
                water.discharge_m3_s *= (1. - join) / river;
                (1. - join) * channel / water.depth_m.max(channel)
            } else {
                water.discharge_m3_s = 0.;
                0.
            };
            // The channel and the jet describe the same flow across the
            // overlap. Hand velocity over once, without adding discharge.
            let jet = inflow * ((1. - retained) / lake.max(0.4));
            if water.depth_m > 0. {
                water.velocity_m_s = (flow * retained + jet).to_array();
                mixing = jet.length() as f32;
            } else {
                water.velocity_m_s = [0.; 2];
                water.discharge_m3_s = 0.;
            }
        }
        let rim = if lake > 1e-6 && water.discharge_m3_s == 0. {
            Rim::new(basin_id, lake)
        } else {
            Rim::default()
        };
        (cut, water, above, mixing, rim)
    }
    // Use the very same warped footprint as the relief. Dry shore
    // samples retain the signed distance below the resting lake plane.
    pub(super) fn column(&self, u: DVec3, bed: f64) -> (Water, f64, f32, Rim) {
        if self.detail > 0 {
            let (_, water, above, mixing, rim) = self.profile(u, Some(bed));
            return (water, water.depth_m - above, mixing, rim);
        }
        let water = self.water(u, bed);
        let id = self.lake_id(u);
        if id == 0 || water.discharge_m3_s > 0. {
            return (water, water.depth_m, 0., Rim::default());
        }
        let i = id as usize - 1;
        let clearance = if water.depth_m > 0. { water.depth_m } else {
            (self.bed[i] + self.data.water[i].depth_m - bed).min(0.)
        };
        let weight = self.weights(u).unwrap().into_iter()
            .filter(|&(j, _)| self.basins[j] == id).map(|(_, t)| t).sum();
        let speed = DVec2::from(water.velocity_m_s).length() as f32;
        (water, clearance, speed, Rim::new(id, weight))
    }

    pub fn cut(&self, u: DVec3) -> f64 {
        if self.detail > 0 {
            return self.profile(u, None).0;
        }
        self.weights(u)
            .map_or(0., |v| v.into_iter().map(|(i, t)| self.cut[i] * t).sum())
    }
    pub fn water(&self, u: DVec3, bed: f64) -> Water {
        if self.detail > 0 {
            return self.profile(u, Some(bed)).1;
        }
        let mut a = Water::default();
        if let Some(weights) = self.weights(u) {
            let mut lake_head: Option<f64> = None;
            let mut lake_weight = 0.;
            let mut river_weight = 0.;
            let mut head_sum = 0.;
            for (i, t) in weights {
                let v = self.data.water[i];
                if let Some(layer) = v.bed && t > 0. {
                    a.bed.get_or_insert_default().accumulate(layer, t as f32);
                }
                if v.depth_m > 0. && v.discharge_m3_s == 0. && t > 1e-6 {
                    let head = self.bed[i] + v.depth_m;
                    lake_head = Some(lake_head.map_or(head, |h| h.min(head)));
                    lake_weight += t;
                } else if v.discharge_m3_s > 0. {
                    head_sum += (self.bed[i] + v.depth_m) * t;
                    river_weight += t;
                }
                a.depth_m += v.depth_m * t;
                a.discharge_m3_s += v.discharge_m3_s * t;
                for k in 0..2 {
                    a.velocity_m_s[k] += v.velocity_m_s[k] * t;
                }
            }
            // The coarse path interpolates baked levels over wet samples
            // only. Dry terrain defines the intersection, never the stage.
            if river_weight > 0. && self.data.channels.is_some() {
                let level = (head_sum + lake_weight * lake_head.unwrap_or_default())
                    / (river_weight + lake_weight);
                a.depth_m = (level - bed).max(0.);
            } else if let Some(head) = lake_head && river_weight == 0. {
                a.depth_m = (head - bed).max(0.);
            }
            if a.depth_m == 0. {
                a.velocity_m_s = [0.; 2];
                a.discharge_m3_s = 0.;
            }
        }
        a
    }
}

#[derive(Clone, Copy)]
pub(super) struct BankSample {
    depth: f64,
    cut: f64,
}

impl Map {
    pub(super) fn bank_sample(&self, u: DVec3, bed: f64) -> BankSample {
        let (cut, water, ..) = if self.detail > 0 {
            self.profile(u, Some(bed))
        } else {
            (0., self.water(u, bed), 0., 0., Rim::default())
        };
        BankSample { depth: water.depth_m, cut }
    }

    fn split_bank(&self, a: BankSample, b: BankSample, mid: DVec3, length: f64, finest: f64) -> bool {
        let low = a.depth.min(b.depth);
        let high = a.depth.max(b.depth);
        if high > 0.001 && (low <= 0.001
            || low < 0.15 * self.incision * length / self.step
            || (length > self.step * 0.72 && low < self.incision))
        {
            return true;
        }
        // Grading can cross from fill to excavation in the middle of a
        // smooth slope. A change in cut sign is not a shoreline.
        let channel = self.detail > 0 && self.data.channels.is_some();
        let bank = channel && low < self.incision * 0.35;
        let shelf = self.geology().is_some() && length > self.step * 0.35;
        if !(shelf || bank) || (a.cut == 0. && b.cut == 0. && !self.covers(mid, length)) {
            return false;
        }
        let cut = self.cut(mid);
        // Compare incision rather than absolute height so unrelated
        // hillside relief cannot consume the river's refinement budget.
        let tolerance = if high > 0.001 { 0.06 } else { 0.25 };
        (shelf && cut.abs() > 0.05)
            || (bank && (cut - (a.cut + b.cut) * 0.5).abs() > finest * tolerance)
    }
}

// Each decision uses only the shared edge and the fixed regional field.
// Neighbours on different cube faces therefore agree on the split.
pub(super) fn refine(
    map: &Map,
    mut units: Vec<DVec3>,
    mut banks: Vec<BankSample>,
    faces: &mut Vec<[u32; 3]>,
    mut insert: impl FnMut(DVec3) -> Result<BankSample>,
) -> Result<()> {
    let finest = map.step / f64::from(1u32 << map.detail);
    // One final local pass at maximum detail. Only resolve the lip
    // and the wet/dry intersection, never the whole river bottom.
    let passes = 3 + map.detail;
    let contour = map.detail == 4 && map.data.channels.is_some();
    for pass in 0..passes + u8::from(contour) {
        let mut edges = std::collections::HashMap::new();
        let previous = units.len();
        let mut next = Vec::with_capacity(faces.len());
        for tri in faces.drain(..) {
            let mut m = [None; 3];
            for k in 0..3 {
                let a = tri[k];
                let b = tri[(k + 1) % 3];
                let (u, v) = (units[a as usize], units[b as usize]);
                let length = (u - v).length() * map.radius;
                let lip = pass == passes;
                if length <= finest * (if lip { 0.725 } else { 1.45 }) {
                    continue;
                }
                let (left, right) = (banks[a as usize], banks[b as usize]);
                // Only the wet/dry crossing needs the last half-step.
                // Reserve capacity for rocks even on a wide graded bank.
                if lip && (left.depth > 0.001) == (right.depth > 0.001) {
                    continue;
                }
                let key = (a.min(b), a.max(b));
                if let Some(&decision) = edges.get(&key) {
                    m[k] = decision;
                    continue;
                }
                let mid = (u + v).normalize();
                let split = lip || if length <= map.step * 1.45 {
                    map.split_bank(left, right, mid, length, finest)
                } else {
                    map.covers(mid, length * 1.5)
                };
                if split {
                    if units.len() >= 300_000 {
                        return Err(invalid(
                            "Watershed refinement exceeds 300k vertices per tile",
                        ));
                    }
                    banks.push(insert(mid)?);
                    m[k] = Some(units.len() as u32);
                    units.push(mid);
                }
                edges.insert(key, m[k]);
            }
            match m {
                [None, None, None] => next.push(tri),
                [Some(x), Some(y), Some(z)] => {
                    let [a, b, c] = tri;
                    next.extend([[a, x, z], [x, b, y], [z, y, c], [x, y, z]]);
                }
                _ => {
                    let k = (0..3)
                        .find(|&k| m[k].is_some() && m[(k + 2) % 3].is_none())
                        .unwrap();
                    let (a, b, c) = (tri[k], tri[(k + 1) % 3], tri[(k + 2) % 3]);
                    let x = m[k].unwrap();
                    if let Some(y) = m[(k + 1) % 3] {
                        next.push([x, b, y]);
                        // Use the shorter diagonal of the remaining quad
                        // to avoid long fans across the bank.
                        let span = |i: u32, j: u32| units[i as usize].distance_squared(units[j as usize]);
                        if map.detail > 0 && span(a, y) < span(x, c) {
                            next.extend([[a, x, y], [a, y, c]]);
                        } else {
                            next.extend([[a, x, c], [x, y, c]]);
                        }
                    } else {
                        next.extend([[a, x, c], [x, b, c]]);
                    }
                }
            }
        }
        *faces = next;
        if units.len() == previous {
            break;
        }
    }
    Ok(())
}

// Surface runtime only. Encode three 7-bit fields and the rock family
// exactly in one float. The vertex shader unpacks before interpolation.
pub(super) fn bed_vertex(rock: Lithology, bed: Bed, xz: DVec2) -> [f32; 3] {
    let kind = match rock {
        Lithology::Granite => 0,
        Lithology::Basalt => 1,
        Lithology::Gneiss => 2,
        Lithology::Sandstone => 3,
    };
    let q = |v: f32| (v.clamp(0., 1.) * 127.).round() as u32;
    let bits = (kind << 21) | (q(bed.gravel) << 14) | (q(bed.exposure) << 7) | q(bed.cover);
    [-4. - bits as f32, xz.x as f32, xz.y as f32]
}

/// Equivalent circular cross-section at the waterline, in the current
/// local frame. No edits to discharge, bed height or collision geometry.
#[derive(Clone, Copy)]
pub(crate) struct Obstacle {
    pub trail_age: Option<f32>,
    pub seed: u64,
    pub center: glam::Vec3,
    pub velocity: glam::Vec3,
    pub current: glam::Vec3,
    pub head: f32,
    pub radius: f32,
    pub blockage: f32,
}

impl Map {
    // Dimensionless whitewater potential. A fast shallow riffle can
    // aerate without a visible rock. Slow films and still lakes cannot.
    pub(super) fn aeration(&self, water: Water) -> f32 {
        let depth = water.depth_m as f32;
        if depth <= 0.01 || self.gravity <= 0. || water.discharge_m3_s <= 0. {
            return 0.;
        }
        let speed = DVec2::from(water.velocity_m_s).length() as f32;
        let froude = speed / (self.gravity * depth.max(0.055)).sqrt();
        let rough = water.bed.map_or(0.25, |b| b.exposure.max(0.65 * b.gravel));
        // Fast flow alone can remain clear. Reserve a small background
        // contribution for exposed riffles, independent of obstacle impacts.
        wakes::fade((speed - 0.85) / 1.8)
            * wakes::fade((depth - 0.01) / 0.07)
            * wakes::fade((froude - 0.92) / 0.95)
            * (0.035 + 0.22 * rough * rough)
    }

    pub(super) fn current(&self, anchor: residency::Anchor, water: Water) -> glam::Vec3 {
        let [x, z] = water.velocity_m_s;
        (anchor.basis.transpose() * (self.basis * DVec3::new(x, 0., z))).as_vec3()
    }
}

impl Obstacle {
    fn breaking(self) -> f32 {
        if self.trail_age.is_some() { return 0.; }
        wakes::fade((self.current.x.hypot(self.current.z) - 0.65) / 1.65)
            * wakes::fade((self.head / self.radius - 0.04) / 0.24)
    }

    pub fn wet(
        lo: glam::Vec3,
        hi: glam::Vec3,
        surface: f32,
        depth: f32,
        velocity: glam::Vec3,
        current: glam::Vec3,
        gravity: f32,
    ) -> Option<Self> {
        let extent = (hi - lo) * 0.5;
        let radius = (extent.x * extent.z).sqrt().min(4.);
        let immersion = (surface - lo.y).min(depth);
        if radius < 0.06 || immersion <= 0.002 || surface - hi.y >= radius {
            return None;
        }
        let blockage = (immersion / (0.45 * radius)).min(1.)
            * (1. - (surface - hi.y).max(0.) / radius).powi(2);
        let mut center = (hi + lo) * 0.5;
        center.y = surface;
        // Scale the pressure response with incident velocity head. Translation
        // modulates its strength but must never reverse the downstream axis.
        let planar = |v: glam::Vec3| glam::Vec2::new(v.x, v.z);
        let speed = planar(current).length();
        let relative = planar(current - velocity).length();
        let gain = (relative / speed.max(0.02)).clamp(0.55, 1.35);
        let head = if gravity > 0. && speed >= 0.02 {
            (speed * speed / (2. * gravity) * 0.82)
                .min(0.56 * radius).min(0.46 * depth).min(0.29) * gain
        } else { 0. };
        Some(Self {
            trail_age: None,
            seed: u64::from(radius.to_bits()),
            center,
            velocity,
            current,
            head,
            radius,
            blockage,
        })
    }
}

// Keep wet faces and a narrow reserve for intermittent inundation. Projection and shading are
// deferred to the current player frame, independent of the rain window.
#[derive(Clone, Copy)]
pub(super) struct Point {
    rim: Rim,
    pos: glam::Vec3,
    normal: glam::Vec3,
    fall: f32,
    depth: f32,
    current: glam::Vec3,
    aeration: f32,
    mixing: f32,
}
impl Point {
    // Keep vertical displacement radial even on a sloping reach.
    fn surface_normal(self) -> glam::Vec3 {
        self.normal + self.current.normalize_or_zero() * self.fall
    }
}
pub(super) fn surface(
    map: &Map,
    anchor: residency::Anchor,
    g: &crate::meshes::Geometry,
    layers: &mut Vec<[f32; 3]>,
) -> Vec<Batch> {
    let geology = map.geology();
    let mut has_bed = false;
    let to_tile = anchor.basis.transpose() * map.basis;
    let mut points: Vec<_> = g
        .positions
        .iter()
        .map(|p| {
            let (u, bed) = anchor.unproject(glam::Vec3::from(*p).as_dvec3());
            let (v, column, inflow, rim) = map.column(u, bed);
            if let Some(g) = geology {
                has_bed |= v.bed.is_some();
                let p = map.basis.transpose() * u;
                let xz = DVec2::new(p.x, p.z) * (map.radius / p.y.max(0.5));
                layers.push(bed_vertex(g.rock, v.bed.unwrap_or_default(), xz));
            }
            let [x, z] = v.velocity_m_s;
            // Surface rolls persist farther than breaking crests. Only a
            // fast, shallow entry has enough head for visible entrained air.
            let mixing = inflow / (inflow + 1.2);
            let critical = (map.gravity * (column as f32).clamp(0.08, 1.2)).sqrt();
            let impact = wakes::fade((inflow - 0.65 * critical) / critical.max(0.1))
                * wakes::fade((column as f32 - 0.01) / 0.12);
            (
                u,
                bed + column,
                column,
                (to_tile * DVec3::new(x, 0., z)).as_vec3(),
                map.aeration(v).max(0.38 * impact),
                mixing,
                rim,
            )
        })
        .collect();
    if !has_bed {
        *layers = Vec::new();
    }
    // Give every dry corner a single extrapolated water height. Doing this
    // independently per face leaves triangular slits in the shore.
    let mut wet = Vec::new();
    for tri in &g.triangles {
        let Some(head) = tri
            .iter()
            .map(|&i| points[i as usize])
            .filter(|p| p.2 > 0.001)
            .map(|p| p.1)
            .min_by(f64::total_cmp)
        else {
            // One elevation band above the still shoreline. Keep it in
            // separate batches so calm lakes pay no extra draw/upload cost.
            if let Some(id) = tri.iter().find_map(|&i| {
                let p = points[i as usize];
                (p.6.lake != 0 && p.2 > -3. * f64::from(p.6.gain)).then_some(p.6.lake)
            }) {
                wet.push((tri, id));
            }
            continue;
        };
        wet.push((tri, 0));
        for &i in tri {
            let (_, h, d, ..) = &mut points[i as usize];
            if *d >= 0. && *d <= 0.001 {
                *h = h.min(head);
            }
        }
    }
    // Area-weight the actual water triangles before splitting into draw
    // batches. Extrapolated dry tips are for clipping only. Project the
    // grade along the current to avoid tilting the river across the banks.
    if wet.is_empty() {
        return Vec::new();
    }
    let mut area = vec![glam::Vec3::ZERO; points.len()];
    for &(tri, _) in &wet {
        if tri.iter().any(|&i| points[i as usize].2 <= 0.001) {
            continue;
        }
        let [a, b, c] = tri.map(|i| {
            let (u, h, ..) = points[i as usize];
            anchor.project(u, h)
        });
        let n = (b - a).cross(c - a).as_vec3();
        for &i in tri {
            area[i as usize] += n * n.y.signum();
        }
    }
    // Group once in the immutable tile frame. The renderer can reject an
    // entire reach before transforming or uploading any of its vertices.
    let mut blocks = std::collections::BTreeMap::<([i32; 2], u32), Vec<Point>>::new();
    for (tri, reserve) in wet {
        let [x, _, z] = g.positions[tri[0] as usize];
        let out = blocks
            .entry(([(x / 48.).floor() as i32, (z / 48.).floor() as i32], reserve))
            .or_default();
        for &i in tri {
            let (u, h, d, current, aeration, mixing, rim) = points[i as usize];
            let normal = (anchor.basis.transpose() * u).as_vec3();
            let n = area[i as usize];
            let speed = current.length();
            let fall = if speed > 0.001 {
                let fall = n.dot(current) / (speed * n.dot(normal).max(1e-9));
                fall.clamp(0., 1.25)
            } else {
                0.
            };
            out.push(Point {
                rim,
                pos: anchor.project(u, h).as_vec3(),
                normal,
                fall,
                depth: d as f32,
                current,
                aeration,
                mixing,
            });
        }
    }
    blocks
        .into_iter()
        .map(|((_, reserve), points)| {
            let bounds =
                crate::render_visibility::Bounds::points(points.iter().map(|p| p.pos.to_array()));
            Batch {
                reserve,
                bounds,
                points: Arc::new(points),
            }
        })
        .collect()
}

pub(super) struct Batch {
    reserve: u32,
    bounds: crate::render_visibility::Bounds,
    points: Arc<Vec<Point>>,
}
impl Batch {
    pub(super) fn triangles(&self) -> usize {
        self.points.len() / 3
    }
}

#[derive(Clone, Copy)]
pub(super) struct Whitewater {
    pub active_lake: u32,
    pub hull: bool,
    pub foam: f32,
    pub air: f32,
}

impl Whitewater {
    // Permanent water has full geometric coverage (x >= 1) and tag z >= 2.
    // Interpolate the two independent optical contributions in the surplus.
    fn weights(self, depth: f32, air: f32, foam: f32) -> [f32; 3] {
        [1. + self.foam * foam, depth, 2. + self.air * air]
    }
}

#[derive(Clone)]
pub(crate) enum Draw {
    Moving(MovingWater),
    Still(StillWater),
}

#[derive(Clone)]
pub(crate) struct MovingWater {
    optics: Whitewater,
    bounds: crate::render_visibility::Bounds,
    rotation: glam::Quat,
    offset: glam::Vec3,
    points: Arc<Vec<Point>>,
}

/// A resident body of still water in the current render origin.
#[derive(Clone)]
pub(crate) struct StillWater {
    bounds: crate::render_visibility::Bounds,
    chunk: crate::render_earthwork::Chunk,
}

impl StillWater {
    pub(crate) fn new(vertices: Vec<crate::render::Vertex>) -> Self {
        let bounds = crate::render_visibility::Bounds::points(vertices.iter().map(|v| v.position));
        let revision = crate::earthwork::drawn::next_revision();
        Self {
            bounds,
            chunk: crate::render_earthwork::Chunk {
                key: crate::render_earthwork::WATER | (1 << 58) | revision,
                revision,
                level: 0,
                centre: bounds.centre(),
                vertices: Arc::new(vertices),
            },
        }
    }

    pub(crate) fn draw(&self, offset: glam::Vec3) -> Draw {
        let mut water = self.clone();
        if offset != glam::Vec3::ZERO {
            water.bounds = water.bounds.translated(offset);
            water.chunk.centre += offset;
            water.chunk.revision = crate::earthwork::drawn::next_revision();
            for vertex in Arc::make_mut(&mut water.chunk.vertices) {
                vertex.position = (glam::Vec3::from(vertex.position) + offset).to_array();
            }
        }
        Draw::Still(water)
    }

    pub(crate) fn triangles(&self) -> usize {
        self.chunk.vertices.len() / 3
    }
}

/// Use the permanent-water shader with the signed water column at a terrain
/// vertex. In the still-water format RGB is the optical tint, and a negative
/// rest Y carries clarity in metres instead of the current's mixing strength.
pub(crate) fn still_vertex(
    position: [f32; 3],
    column_m: f32,
    color: [f32; 3],
    clarity_m: f32,
) -> crate::render::Vertex {
    let mut vertex = crate::earthwork::vertex(position, [0., 1., 0.], color);
    vertex.rest_position = [0., -clarity_m, 0.];
    vertex.material_projection_weights = [1., column_m, 2.];
    vertex
}

pub(super) fn draw<'a>(
    tiles: impl Iterator<Item = (residency::Anchor, &'a [Batch])>,
    current: residency::Anchor,
    patch: Option<&super::wet::Patch>,
    optics: Whitewater,
    out: &mut Vec<Draw>,
) {
    for (anchor, batches) in tiles {
        if batches.is_empty() {
            continue;
        }
        let rotation = anchor.rotation_to(current).as_quat();
        let offset = anchor.origin_in(current).as_vec3();
        let origin = rotation.inverse() * -offset;
        for batch in batches {
            if batch.reserve != 0 && batch.reserve != optics.active_lake
                && !(optics.hull && batch.bounds.distance_squared(origin) < 50. * 50.) {
                continue;
            }
            let mut bounds = batch.bounds;
            let mut points = batch.points.clone();
            if let Some(patch) = patch
                && bounds.distance_squared(origin) <= 133. * 133.
            {
                for (i, p) in batch.points.iter().enumerate() {
                    let pos = rotation * p.pos + offset;
                    if pos.length_squared() >= 132. * 132. || p.depth <= 0.001 {
                        continue;
                    }
                    if let Some((depth, drift)) = patch.rain_layer(current, pos) {
                        let fade = ((132. - pos.length()) / 60.).min(1.);
                        let rise = depth * fade;
                        let q = &mut Arc::make_mut(&mut points)[i];
                        q.pos += rise * q.normal;
                        q.depth += rise;
                        let added = rotation.inverse() * drift * fade;
                        q.current += added;
                        let speed = added.length();
                        q.mixing = q.mixing.max(speed / (speed + 1.2));
                        bounds.include(q.pos);
                    }
                }
            }
            out.push(Draw::Moving(MovingWater {
                optics,
                bounds,
                rotation,
                offset,
                points,
            }));
        }
    }
}

pub(crate) fn visible_chunks(
    batches: &[Draw],
    vp: glam::Mat4,
    wakes: &Wakes,
    out: &mut Vec<crate::render_earthwork::Chunk>,
) {
    use std::sync::atomic::{AtomicU64, Ordering};
    static REV: AtomicU64 = AtomicU64::new(1);
    out.extend(batches.iter().filter_map(|draw| {
        let Draw::Still(water) = draw else { return None };
        let mut bounds = water.bounds;
        bounds.expand(0.12);
        bounds.visible(vp, glam::Mat4::IDENTITY).then(|| water.chunk.clone())
    }));
    let mut vertices = Vec::new();
    let mut key = crate::render_earthwork::WATER | (1 << 60);
    let mut flush = |vertices: &mut Vec<_>| {
        if vertices.is_empty() {
            return;
        }
        out.push(crate::render_earthwork::Chunk {
            key,
            revision: REV.fetch_add(1, Ordering::Relaxed),
            level: 0,
            centre: glam::Vec3::ZERO,
            vertices: Arc::new(std::mem::take(vertices)),
        });
        key += 1;
    };
    for batch in batches {
        let Draw::Moving(MovingWater {
            optics,
            rotation,
            offset,
            bounds,
            points,
        }) = batch else { continue };
        let world = glam::Mat4::from_rotation_translation(*rotation, *offset);
        let distance2 = bounds.distance_squared(rotation.inverse() * -*offset);
        let local = (wakes.active() && distance2 < 96.*96.)
            || (optics.active_lake != 0 && distance2 < 28.*28.);
        let mut visible = *bounds;
        visible.expand(4.);
        if !visible.visible(vp, world) {
            continue;
        }
        if local {
            for tri in points.chunks_exact(3) {
                let face = [0, 1, 2].map(|i| {
                    let p = tri[i];
                    Point {
                        rim: p.rim,
                        pos: *rotation * p.pos + *offset,
                        normal: *rotation * p.normal,
                        fall: p.fall,
                        current: *rotation * p.current,
                        depth: p.depth,
                        aeration: p.aeration,
                        mixing: p.mixing,
                    }
                });
                // A 48 m batch can straddle the camera. All descendants
                // interpolate this face before at most 36 cm of displacement.
                let mut area = crate::render_visibility::Bounds::points(
                    face.iter().map(|p| p.pos.to_array()),
                );
                area.expand(4.);
                if !area.visible(vp, glam::Mat4::IDENTITY) {
                    continue;
                }
                wakes.emit(face, *optics, &mut vertices);
                if vertices.len() >= 393216 { flush(&mut vertices); }
            }
            continue;
        }
        for p in points.iter() {
            let mut v = crate::earthwork::vertex(
                (*rotation * p.pos + *offset).to_array(),
                (*rotation * p.surface_normal()).to_array(),
                (*rotation * p.current).to_array(),
            );
            v.material = p.rim.packed();
            v.rest_position = [0., p.mixing, 0.];
            v.material_projection_weights = optics.weights(p.depth, p.aeration, p.aeration);
            vertices.push(v);
            if vertices.len() == 393216 {
                flush(&mut vertices);
            }
        }
    }
    flush(&mut vertices);
}
