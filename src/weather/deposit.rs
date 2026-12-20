//! Snow stores use metres of liquid water equivalent (SWE) over horizontal
//! area. The receiver owns storage, routing and persistence. Rendering depth
//! never participates in transfers.
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct Snow {
    pub density_kg_m3: f64,
    pub melt_mm_h_per_c: f64,
    pub surface_offset_c: f64,
    /// Maximum SWE per square metre of projected crown cover.
    pub canopy_capacity_mm: f64,
    /// Limit the visible relief on wood without changing retained mass.
    pub branch_relief_mm: f64,
    /// Snow thickness giving continuous cover on a flat exposed surface.
    pub full_cover_mm: f64,
}

impl Default for Snow {
    fn default() -> Self {
        Self {
            density_kg_m3: 100.,
            melt_mm_h_per_c: 1.,
            surface_offset_c: 0.,
            canopy_capacity_mm: 3.,
            branch_relief_mm: 60.,
            full_cover_mm: 20.,
        }
    }
}

impl Snow {
    pub(crate) fn valid(self) -> bool {
        (20. ..=917.).contains(&self.density_kg_m3)
            && (0. ..=100.).contains(&self.melt_mm_h_per_c)
            && (-100. ..=100.).contains(&self.surface_offset_c)
            && (0. ..=100.).contains(&self.canopy_capacity_mm)
            && (0. ..=100.).contains(&self.branch_relief_mm)
            && (1. ..=1000.).contains(&self.full_cover_mm)
    }
    pub(crate) fn coverage(self, swe: f64) -> f32 {
        (depth(swe, self.density_kg_m3) * 1000. / self.full_cover_mm).min(1.) as f32
    }
}

/// Portion of a simulation batch inside the event, including short events
/// whose start and end both fall between two surface updates.
pub(crate) fn active_seconds(start: f64, duration: f64, end: f64, dt: f64) -> f64 {
    (end.min(start + duration) - (end - dt).max(start)).max(0.)
}

pub(crate) fn depth(swe: f64, density_kg_m3: f64) -> f64 {
    swe * 1000. / density_kg_m3
}

pub(crate) fn melt_budget(surface_c: f64, mm_h_per_c: f64, seconds: f64) -> f64 {
    surface_c.max(0.) * mm_h_per_c * seconds / 3_600_000.
}

/// Returns the only liquid release from this store. Keep sub-mm inputs
/// in f64 until the receiver actually accepts the water.
pub(crate) fn advance(store: &mut f64, incoming: f64, budget: f64) -> f64 {
    *store += incoming;
    let melt = store.min(budget);
    *store -= melt;
    melt
}

#[derive(Clone, Copy, Default)]
pub(crate) struct Column {
    pub ground: f64,
    pub canopy: f64,
}

impl Column {
    pub fn total(self) -> f64 {
        self.ground + self.canopy
    }
    /// A projected crown intercepts part of the snowfall. Excess falls to
    /// the ground, including when the interception or capacity is reduced.
    /// Both layers share one thaw budget per horizontal square metre.
    pub fn step(&mut self, solid: f64, budget: f64, cover: f64, capacity: f64) -> f64 {
        let held = (self.canopy + solid * cover).min(capacity * cover);
        let through = solid * (1. - cover) + (self.canopy + solid * cover - held);
        self.canopy = held;
        let drip = advance(&mut self.canopy, 0., budget * cover);
        drip + advance(&mut self.ground, through, budget - drip)
    }
}
