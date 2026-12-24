//! Cold, regional terrain processing: simultaneous talus transport and routed sediment.
use super::*;
use std::cmp::Ordering;
use std::collections::BinaryHeap;
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Settings {
    pub thermal_iterations: u16,
    pub talus_degrees: f64,
    pub thermal_rate: f64,
    pub fluvial_iterations: u16,
    pub rainfall_meters: f64,
    pub erodibility: f64,
    pub sediment_capacity: f64,
    pub deposition_rate: f64,
    pub maximum_cut_per_iteration_meters: f64,
    pub minimum_channel_area_m2: f64,
    pub boundary_lock_cells: u16,
    pub cliff_protection_degrees: Option<f64>,
}
impl Settings {
    pub(super) fn validate(&self) -> Result<()> {
        if self.thermal_iterations > 256
            || self.fluvial_iterations > 128
            || !self.talus_degrees.is_finite()
            || !(0. ..=85.).contains(&self.talus_degrees)
            || [self.thermal_rate, self.erodibility, self.deposition_rate]
                .iter()
                .any(|v| !v.is_finite() || !(0. ..=1.).contains(v))
            || !self.rainfall_meters.is_finite()
            || !(0. ..=10.).contains(&self.rainfall_meters)
            || !self.sediment_capacity.is_finite()
            || !(0. ..=10.).contains(&self.sediment_capacity)
            || !self.maximum_cut_per_iteration_meters.is_finite()
            || !(0. ..=10.).contains(&self.maximum_cut_per_iteration_meters)
            || !self.minimum_channel_area_m2.is_finite()
            || self.minimum_channel_area_m2 < 0.
            || self
                .cliff_protection_degrees
                .is_some_and(|v| !v.is_finite() || !(0. ..=90.).contains(&v))
        {
            return Err(invalid(
                "Invalid regional erosion rates, metric limits or iteration budget",
            ));
        }
        Ok(())
    }
}
#[derive(Clone, Copy)]
struct Item(f64, usize);
impl PartialEq for Item {
    fn eq(&self, b: &Self) -> bool {
        self.0 == b.0 && self.1 == b.1
    }
}
impl Eq for Item {}
impl PartialOrd for Item {
    fn partial_cmp(&self, b: &Self) -> Option<Ordering> {
        Some(self.cmp(b))
    }
}
impl Ord for Item {
    fn cmp(&self, b: &Self) -> Ordering {
        b.0.total_cmp(&self.0).then_with(|| b.1.cmp(&self.1))
    }
}
pub(super) fn neighbors(i: usize, w: usize, n: usize) -> impl Iterator<Item = (usize, f64)> {
    let x = i % w;
    let z = i / w;
    let depth = n / w;
    (-1i32..=1).flat_map(move |dz| {
        (-1i32..=1).filter_map(move |dx| {
            let a = x as i32 + dx;
            let b = z as i32 + dz;
            if (dx == 0 && dz == 0) || a < 0 || b < 0 || a >= w as i32 || b >= depth as i32 {
                None
            } else {
                Some((
                    b as usize * w + a as usize,
                    if dx != 0 && dz != 0 {
                        std::f64::consts::SQRT_2
                    } else {
                        1.
                    },
                ))
            }
        })
    })
}
pub(super) struct Drainage {
    pub parent: Vec<usize>,
    pub order: Vec<usize>,
    pub area: Vec<f64>,
    pub filled: Vec<f64>,
    pub basin: Vec<usize>,
    pub distance: Vec<f64>,
}
/// Priority-Flood receiver forest. Filled heights are routing potential/water level,
/// not silently written to the authored terrain; every receiver precedes its child.
pub(super) fn drainage(h: &[f64], w: usize, step: f64) -> Drainage {
    let n = h.len();
    let depth = n / w;
    let mut heap = BinaryHeap::new();
    let mut seen = vec![false; n];
    let mut parent = (0..n).collect::<Vec<_>>();
    let mut basin = vec![0; n];
    let mut filled = h.to_vec();
    for i in 0..n {
        let x = i % w;
        let z = i / w;
        if x == 0 || z == 0 || x == w - 1 || z == depth - 1 {
            seen[i] = true;
            basin[i] = i;
            heap.push(Item(h[i], i));
        }
    }
    let mut order = Vec::with_capacity(n);
    let mut distance = vec![0.; n];
    while let Some(Item(level, i)) = heap.pop() {
        order.push(i);
        for (j, d) in neighbors(i, w, n) {
            if !seen[j] {
                seen[j] = true;
                parent[j] = i;
                basin[j] = basin[i];
                distance[j] = distance[i] + d * step;
                filled[j] = h[j].max(level);
                heap.push(Item(filled[j], j));
            }
        }
    }
    let mut area = vec![step * step; n];
    for &i in order.iter().rev() {
        if parent[i] != i {
            area[parent[i]] += area[i];
        }
    }
    Drainage {
        parent,
        order,
        area,
        filled,
        basin,
        distance,
    }
}
pub(super) fn slope(h: &[f64], w: usize, i: usize, step: f64) -> f64 {
    let x = i % w;
    let z = i / w;
    let d = h.len() / w;
    let x0 = if x == 0 { i } else { i - 1 };
    let x1 = if x + 1 == w { i } else { i + 1 };
    let z0 = if z == 0 { i } else { i - w };
    let z1 = if z + 1 == d { i } else { i + w };
    let dx = (h[x1] - h[x0]) / ((x1 - x0).max(1) as f64 * step);
    let dz = (h[z1] - h[z0]) / (((z1 - z0) / w).max(1) as f64 * step);
    dx.hypot(dz).atan().to_degrees()
}
pub(super) fn process(
    h: &mut [f64],
    w: usize,
    step: f64,
    s: &Settings,
) -> Result<serde_json::Value> {
    s.validate()?;
    let n = h.len();
    let depth = n / w;
    let lock = usize::from(s.boundary_lock_cells);
    if lock * 2 >= w.min(depth) {
        return Err(invalid("Erosion boundary lock consumes the region"));
    }
    if n.saturating_mul(usize::from(s.thermal_iterations) + 16 * usize::from(s.fluvial_iterations))
        > 64_000_000
    {
        return Err(invalid(
            "Regional erosion work budget exceeded; reduce iterations/grid or process a larger-spacing source",
        ));
    }
    let editable = (0..n)
        .map(|i| {
            let x = i % w;
            let z = i / w;
            x >= lock
                && z >= lock
                && x + lock < w
                && z + lock < depth
                && s.cliff_protection_degrees
                    .is_none_or(|v| slope(h, w, i, step) < v)
        })
        .collect::<Vec<_>>();
    let before = h.iter().sum::<f64>() * step * step;
    let original = h.to_vec();
    let mut delta = vec![0.; n];
    let talus = s.talus_degrees.to_radians().tan();
    for _ in 0..s.thermal_iterations {
        delta.fill(0.);
        for i in 0..n {
            if !editable[i] {
                continue;
            }
            let mut weights = [(0usize, 0.); 8];
            let mut count = 0;
            let mut sum = 0.;
            let mut maximum = 0f64;
            for (j, d) in neighbors(i, w, n) {
                if editable[j] {
                    let excess = (h[i] - h[j] - talus * d * step).max(0.);
                    if excess > 0. {
                        weights[count] = (j, excess);
                        count += 1;
                        sum += excess;
                        maximum = maximum.max(excess);
                    }
                }
            }
            if sum > 0. {
                let moved = maximum * 0.25 * s.thermal_rate;
                delta[i] -= moved;
                for &(j, v) in &weights[..count] {
                    delta[j] += moved * v / sum;
                }
            }
        }
        for (v, d) in h.iter_mut().zip(&delta) {
            *v += d;
        }
    }
    let mut exported = 0.;
    let mut sediment = vec![0.; n];
    for _ in 0..s.fluvial_iterations {
        let drain = drainage(h, w, step);
        delta.fill(0.);
        sediment.fill(0.);
        for &i in drain.order.iter().rev() {
            let j = drain.parent[i];
            if i == j {
                exported += sediment[i] * step * step;
                continue;
            }
            let distance = if i % w == j % w || i / w == j / w {
                step
            } else {
                step * std::f64::consts::SQRT_2
            };
            let incline = ((h[i] - h[j]) / distance).max(0.);
            if editable[i] {
                let capacity = s.sediment_capacity
                    * s.rainfall_meters
                    * (drain.area[i] / (step * step)).sqrt()
                    * incline.sqrt();
                if sediment[i] > capacity {
                    let deposit = (sediment[i] - capacity) * s.deposition_rate;
                    delta[i] += deposit;
                    sediment[i] -= deposit;
                } else if drain.area[i] >= s.minimum_channel_area_m2 {
                    let cut = ((capacity - sediment[i]) * s.erodibility)
                        .min(s.maximum_cut_per_iteration_meters);
                    delta[i] -= cut;
                    sediment[i] += cut;
                }
            }
            sediment[j] += sediment[i];
        }
        for (v, d) in h.iter_mut().zip(&delta) {
            *v += d;
        }
    }
    if h.iter().any(|v| !v.is_finite() || v.abs() > 1e6) {
        return Err(invalid("Processed terrain exceeds finite height envelope"));
    }
    let after = h.iter().sum::<f64>() * step * step;
    let max_change = h
        .iter()
        .zip(&original)
        .map(|(a, b)| (a - b).abs())
        .fold(0., f64::max);
    Ok(
        serde_json::json!({"thermal_iterations":s.thermal_iterations,"fluvial_iterations":s.fluvial_iterations,"maximum_change_meters":max_change,"exported_sediment_m3":exported,"mass_residual_m3":after-before+exported,"routing":"priority_flood_receiver_forest","boundary":"regional_edges_are_outlets","fluid_solver":false,"cliff_protection_frozen_from_source":true}),
    )
}
