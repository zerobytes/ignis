//! Optional site hydraulics. Depth is the liquid volume divided by cell
//! area. Solid displacement contributes head, never liquid inventory.
use super::{Field, Grid, Result, Site, WET, invalid, volume};
use glam::Vec3;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Displacer {
    pub site: String,
    /// Entity or mechanics body. A missing (e.g. despawned) body is inactive.
    pub body: String,
    #[serde(default)]
    pub offset: [f32; 3],
    pub radius: f32,
}

impl Displacer {
    pub(super) fn valid(&self, sites: &[Site]) -> bool {
        sites.iter().any(|s| s.id == self.site)
            && !self.body.is_empty()
            && self.body.len() <= 128
            && self.offset.iter().all(|v| v.abs() <= 1000.)
            && (0.05..=10.).contains(&self.radius)
    }
}

impl Field {
    pub(crate) fn exclusion(&self, c: usize) -> f32 {
        self.excluded.get(c).copied().unwrap_or_default()
    }
    pub(crate) fn displaced_volume(&self, cell: f32) -> f64 {
        self.excluded.iter().map(|&v| f64::from(v)).sum::<f64>() * f64::from(cell * cell)
    }
    pub(crate) fn storage_bytes(&self) -> usize {
        self.depth.capacity() * 4
            + self.flux.capacity() * 16
            + self.meshed.capacity() * 4
            + self.meshed_flow.capacity() * 8
            + self.excluded.capacity() * 4
            + self.mixture_bytes()
            + self.erosion_bytes()
            + self.wet.capacity()
            + self.stale.capacity()
            + self.changed.capacity()
    }
    pub(crate) fn erosion_bytes(&self) -> usize {
        (self.sediment.capacity() + self.worn.capacity() + self.carry.capacity()) * 4
            + self.sediment_material.capacity()
            + self.carry_material.capacity()
    }
}

// Project the submerged part of each sphere onto the height field.
// Four-by-four quadrature softens cell crossings. Use the largest occupied
// thickness in a column so overlapping proxies cannot count it twice.
pub(crate) fn displace(g: &mut Grid, spheres: &[(Vec3, f32)]) {
    if g.water.excluded.is_empty() {
        return;
    }
    g.water.excluded.fill(0.);
    for &(p, radius) in spheres {
        let (x0, x1, z0, z1) = g.window(p, radius + g.cell);
        for z in z0..z1 {
            for x in x0..x1 {
                let c = g.index(x, z);
                let d = g.water.depth[c];
                if d <= WET {
                    continue;
                }
                let lo = g.column_top(c) - p.y;
                if lo >= radius || lo + d <= -radius {
                    continue;
                }
                let (cx, cz) = g.centre(x, z);
                let mut sum = 0.;
                for j in 0..4 {
                    let dz = cz - p.z + (j as f32 - 1.5) * 0.25 * g.cell;
                    for i in 0..4 {
                        let dx = cx - p.x + (i as f32 - 1.5) * 0.25 * g.cell;
                        let r2 = radius * radius - dx * dx - dz * dz;
                        if r2 > 0. {
                            let h = r2.sqrt();
                            sum += ((lo + d).min(h) - lo.max(-h)).max(0.);
                        }
                    }
                }
                g.water.excluded[c] = g.water.excluded[c].max(sum / 16.);
            }
        }
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Axis {
    X,
    Z,
}

/// Sum signed rates directly on the solver faces, not interpolated velocities.
pub fn rates(g: &Grid, axis: Axis, face: usize, start: usize, end: usize) -> Result<(f64, f64)> {
    let (width, length) = match axis {
        Axis::X => (g.nx, g.nz),
        Axis::Z => (g.nz, g.nx),
    };
    if g.water.flux.is_empty() || face > width || start >= end || end > length {
        return Err(invalid(
            "Discharge requires simulated water and a valid grid face and transverse [start,end) range",
        ));
    }
    let mut positive = 0_f64;
    let mut negative = 0_f64;
    for t in start..end {
        let (index, a) = match axis {
            Axis::X => (t * g.nx + face, 0),
            Axis::Z => (face * g.nx + t, 2),
        };
        if face > 0 {
            let stride = if a == 0 { 1 } else { g.nx };
            positive += f64::from(g.water.flux[index - stride][a]);
        }
        if face < width {
            negative += f64::from(g.water.flux[index][a + 1]);
        }
    }
    Ok((positive, negative))
}

pub fn discharge(g: &Grid, axis: Axis, face: usize, start: usize, end: usize) -> Result<Value> {
    let (positive, negative) = rates(g, axis, face, start, end)?;
    Ok(json!({"axis":axis,"face":face,"start":start,"end":end,
        "width_m": (end-start) as f32 *g.cell,
        "positive_m3_s":positive,"negative_m3_s":negative,"net_m3_s":positive-negative}))
}

/// Accounting interval begins after tools have exchanged water but before
/// springs and drains. A restored checkpoint starts a fresh interval.
#[derive(Clone, Debug, Default, Serialize)]
pub(crate) struct Balance {
    before_m3: f64,
    pub(crate) sources_m3: f64,
    drains_m3: f64,
    pub(super) evaporation_m3: f64,
    pub(super) boundary_m3: f64,
    after_m3: f64,
    residual_m3: f64,
}

impl Grid {
    pub(crate) fn begin_balance(&mut self) {
        self.water.balance = Some(Balance {
            before_m3: volume(self),
            ..Default::default()
        });
    }
    pub(crate) fn record_source(&mut self, moved: f32) {
        if let Some(b) = &mut self.water.balance {
            b.sources_m3 += f64::from(moved.max(0.));
            b.drains_m3 += f64::from((-moved).max(0.));
        }
    }
    pub(crate) fn finish_balance(&mut self) {
        let after = volume(self);
        if let Some(b) = &mut self.water.balance {
            b.after_m3 = after;
            b.residual_m3 =
                after - b.before_m3 - b.sources_m3 + b.drains_m3 + b.evaporation_m3 + b.boundary_m3;
        }
    }
}
