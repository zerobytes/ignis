//! Local, rate-dependent plastic flow on the spring lattice. Each constraint
//! keeps its own natural length. Mass and reference cell volumes stay fixed.
use super::{Edge, H, V};
use crate::model::{Result, invalid};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct Plasticity {
    /// Elastic strain relative to the current natural length at onset of flow.
    #[schemars(range(min = 0.001, max = 0.95))]
    yield_strain: f64,
    /// Rate of approach to the yield boundary, per second.
    #[schemars(range(min = 0.01, max = 240))]
    flow_per_s: f64,
    /// Maximum natural length change as a fraction of the original edge length.
    #[schemars(range(min = 0.001, max = 0.6))]
    max_set: f64,
    /// Allow shortening only. Otherwise reverse loading can also change the set.
    #[serde(default)]
    compression_only: bool,
}

pub(super) struct Flow {
    law: Plasticity,
    fraction: f64,
    original: Vec<f64>,
    last_rate: f64,
}

#[derive(Serialize)]
pub(in crate::mechanics::deformable) struct Reading {
    edges_with_set: usize,
    edges_at_limit: usize,
    max_abs_set: f64,
    last_max_set_rate_per_s: f64,
    last_max_speed_m_s: f64,
}

impl Flow {
    pub(super) fn new(law: Plasticity, edges: &[Edge]) -> Result<Self> {
        if !(0.001..=0.95).contains(&law.yield_strain)
            || !(0.01..=240.).contains(&law.flow_per_s)
            || !(0.001..=0.6).contains(&law.max_set)
        {
            return Err(invalid(
                "Plasticity requires yield_strain 0.001..0.95, flow_per_s 0.01..240 and max_set 0.001..0.6",
            ));
        }
        Ok(Self {
            law,
            fraction: -(-law.flow_per_s * H).exp_m1(),
            original: edges.iter().map(|e| e.length).collect(),
            last_rate: 0.,
        })
    }

    // Exactly one update per accepted substep, independent of XPBD sweep count.
    // For fixed distance d, the natural length at yield is d/(1 ± yield).
    // Move only towards it, leaving the elastic part recoverable on unloading.
    pub(super) fn advance(&mut self, x: &[V], edges: &mut [Edge]) {
        self.last_rate = 0.;
        let lower = 1. - self.law.yield_strain;
        let upper = 1. + self.law.yield_strain;
        for (edge, &initial) in edges.iter_mut().zip(&self.original) {
            let distance = x[edge.i].distance(x[edge.j]);
            let target = if distance < edge.length * lower {
                distance / lower
            } else if !self.law.compression_only && distance > edge.length * upper {
                distance / upper
            } else {
                continue;
            };
            let next = (edge.length + self.fraction * (target - edge.length)).clamp(
                initial * (1. - self.law.max_set),
                initial * (1. + self.law.max_set),
            );
            self.last_rate = self
                .last_rate
                .max((next - edge.length).abs() / (initial * H));
            edge.length = next;
        }
    }

    pub(super) fn reading(&self, edges: &[Edge], velocity: &[V]) -> Reading {
        let mut reading = Reading {
            edges_with_set: 0,
            edges_at_limit: 0,
            max_abs_set: 0.,
            last_max_set_rate_per_s: self.last_rate,
            last_max_speed_m_s: velocity
                .iter()
                .map(|v| v.length_squared())
                .fold(0., f64::max)
                .sqrt(),
        };
        for (edge, &initial) in edges.iter().zip(&self.original) {
            let set = (edge.length / initial - 1.).abs();
            reading.edges_with_set += usize::from(set > 1e-9);
            reading.edges_at_limit += usize::from(set >= self.law.max_set - 1e-9);
            reading.max_abs_set = reading.max_abs_set.max(set);
        }
        reading
    }
}
