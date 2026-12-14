//! Wall time per phase of the simulation tick, for performance inspection.
//!
//! Always on: one clock read per phase boundary. Values are wall time on the
//! simulation thread, not CPU time, and include any waiting inside a phase.
use serde_json::{Value, json};

const N: usize = PHASES.len();

/// Phases of `Simulation::step`.
pub const PHASES: [&str; 10] = [
    "setup",
    "influence_programs",
    "actors",
    "rigid_bodies",
    "mechanics",
    "granular_scene",
    "granular_solver",
    "after_step",
    "earthwork",
    "extensions",
];

#[derive(Clone, Debug, Default)]
pub struct TickProfile {
    ticks: u64,
    last: [u64; N],
    total: [u64; N],
    peak: [u64; N],
    last_tick: u64,
    total_tick: u64,
    peak_tick: u64,
}

impl TickProfile {
    /// Adds the time since `since` to `phase` and returns now.
    pub fn record(&mut self, phase: usize, since: std::time::Instant) -> std::time::Instant {
        let now = std::time::Instant::now();
        let ns = now.duration_since(since).as_nanos() as u64;
        self.last[phase] = self.last[phase].wrapping_add(ns);
        now
    }
    /// Starts a tick: clears the per-tick values.
    pub fn open(&mut self) {
        self.last = [0; N];
    }
    /// Ends a tick.
    pub fn close(&mut self) {
        let sum: u64 = self.last.iter().sum();
        for i in 0..N {
            self.total[i] += self.last[i];
            self.peak[i] = self.peak[i].max(self.last[i]);
        }
        self.ticks += 1;
        self.last_tick = sum;
        self.total_tick += sum;
        self.peak_tick = self.peak_tick.max(sum);
    }
    /// Nanoseconds of each phase in the last tick, in `PHASES` order.
    pub fn last_ns(&self) -> [u64; N] {
        self.last
    }
    pub fn reset(&mut self) {
        *self = Self::default();
    }
    pub fn inspect(&self) -> Value {
        let ms = |ns: u64| (ns as f64 / 1e4).round() / 100.;
        let mean = |ns: u64| ms(ns / self.ticks.max(1));
        json!({
            "ticks": self.ticks,
            "tick_ms": {"last": ms(self.last_tick), "mean": mean(self.total_tick), "peak": ms(self.peak_tick)},
            "budget_ms": 1000. / 60.,
            "phases": PHASES.iter().enumerate().map(|(i, p)| json!({
                "phase": p, "last_ms": ms(self.last[i]), "mean_ms": mean(self.total[i]), "peak_ms": ms(self.peak[i]),
            })).collect::<Vec<_>>(),
            "method": "Wall time per phase of the 60 Hz simulation tick on the simulation thread",
            "threads": crate::parallel::inspect(),
        })
    }
}

impl TickProfile {
    /// Time spent in the granular solver inside the granular phase: moved
    /// from `granular_scene` to `granular_solver` when the phase closes.
    pub fn solver(&mut self, since: std::time::Instant) {
        let ns = since.elapsed().as_nanos() as u64;
        self.last[6] += ns;
        self.last[5] = self.last[5].wrapping_sub(ns);
    }
}
