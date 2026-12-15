//! Interpolation of the other actors on a remote client.
//!
//! Frames arrive at 10 Hz. Drawing each actor where the last frame put it
//! makes it jump every 100 ms and stand still in between. Instead, the client
//! keeps the last few positions of every actor and draws them `DELAY_TICKS`
//! in the past on an estimate of the host's clock, between the two frames
//! around that moment. A lost frame only widens the gap that is
//! interpolated; when the newest frame is late or lost, actors keep their last
//! velocity for up to one frame. The owned actor is drawn by prediction instead.
use super::replica::Replica;
use std::{
    cell::Cell,
    collections::{HashMap, VecDeque},
    time::Instant,
};

/// How far in the past others are drawn: one frame plus margin for jitter.
pub const DELAY_TICKS: f64 = 7.;
const SAMPLES: usize = 4;
const TICK_HZ: f64 = 60.;
/// Past the newest frame (one was lost), keep moving this long at most.
const EXTRAPOLATE_TICKS: f64 = 6.;
/// A move this long between two frames is a teleport: no sliding through.
const TELEPORT_METERS: f32 = 8.;

/// One frame of an actor: host tick, position and life.
type Sample = (u64, [f32; 3], u64);
/// One frame of a free aerodynamic body: host tick, position, rotation.
type PoseSample = (u64, [f32; 3], glam::Quat);

pub struct Interpolation {
    samples: HashMap<u64, VecDeque<Sample>>,
    /// Free aerodynamic bodies by mesh instance (protocol 13).
    poses: HashMap<u32, VecDeque<PoseSample>>,
    epoch: Instant,
    /// Host seconds minus local seconds, smoothed over arrivals.
    offset: Option<f64>,
    /// The drawn host tick never goes back.
    drawn: Cell<f64>,
}
impl Default for Interpolation {
    fn default() -> Self {
        Self {
            samples: HashMap::new(),
            poses: HashMap::new(),
            epoch: Instant::now(),
            offset: None,
            drawn: Cell::new(0.),
        }
    }
}
impl Interpolation {
    /// Records the actors of a frame just applied.
    pub fn record(&mut self, replica: &Replica, now: Instant) {
        let Some(tick) = replica.tick() else { return };
        let local = now.duration_since(self.epoch).as_secs_f64();
        let sample = tick as f64 / TICK_HZ - local;
        // Late frames pull the clock back slowly, early ones quickly.
        self.offset = Some(match self.offset {
            None => sample,
            Some(o) if sample > o => o + (sample - o) * 0.5,
            Some(o) => o + (sample - o) * 0.05,
        });
        let actors = replica.actors();
        self.samples.retain(|id, _| actors.contains_key(id));
        for a in actors.values() {
            let list = self.samples.entry(a.id).or_default();
            if list.back().is_some_and(|s| s.0 >= tick) {
                continue;
            }
            list.push_back((tick, a.position(), a.life));
            if list.len() > SAMPLES {
                list.pop_front();
            }
        }
        self.record_poses(replica, tick);
    }
    /// Records the aerodynamic body poses the replica holds after a frame.
    fn record_poses(&mut self, replica: &Replica, tick: u64) {
        let wind = replica.wind();
        self.poses.retain(|id, _| wind.contains_key(id));
        for w in wind.values() {
            let list = self.poses.entry(w.instance).or_default();
            if list.back().is_some_and(|s| s.0 >= tick) {
                continue;
            }
            list.push_back((tick, w.position(), glam::Quat::from_array(w.rotation())));
            if list.len() > SAMPLES {
                list.pop_front();
            }
        }
    }
    /// Where aerodynamic body `instance` is drawn at host tick `t`: position
    /// linear and rotation slerped between the frames around `t`, on the same
    /// delay as the actors; `current` when unknown or newer.
    pub fn pose(
        &self,
        instance: u32,
        t: Option<f64>,
        current: ([f32; 3], [f32; 4]),
    ) -> ([f32; 3], [f32; 4]) {
        let (Some(t), Some(list)) = (t, self.poses.get(&instance)) else {
            return current;
        };
        if list.back().is_none_or(|last| t >= last.0 as f64) {
            return current;
        }
        for pair in list.iter().collect::<Vec<_>>().windows(2) {
            let (a, b) = (pair[0], pair[1]);
            if t < a.0 as f64 || t >= b.0 as f64 {
                continue;
            }
            let span = glam::Vec3::from(a.1).distance(glam::Vec3::from(b.1));
            if span > TELEPORT_METERS {
                return (a.1, a.2.to_array());
            }
            let k = ((t - a.0 as f64) / (b.0 - a.0) as f64) as f32;
            let p = glam::Vec3::from(a.1).lerp(glam::Vec3::from(b.1), k);
            return (p.to_array(), a.2.slerp(b.2, k).to_array());
        }
        list.front().map_or(current, |s| (s.1, s.2.to_array()))
    }
    /// The host tick drawn now.
    pub fn render_tick(&self, now: Instant) -> Option<f64> {
        let local = now.duration_since(self.epoch).as_secs_f64();
        let t = (local + self.offset?) * TICK_HZ - DELAY_TICKS;
        let t = t.max(self.drawn.get());
        self.drawn.set(t);
        Some(t)
    }
    /// Where actor `id` is drawn at host tick `t`; `current` when unknown.
    pub fn position(&self, id: u64, t: Option<f64>, current: [f32; 3]) -> [f32; 3] {
        let (Some(t), Some(list)) = (t, self.samples.get(&id)) else {
            return current;
        };
        let Some(last) = list.back() else {
            return current;
        };
        if t >= last.0 as f64 {
            // A lost frame leaves no newer sample: keep moving at the last
            // velocity for a short while instead of stopping and jumping.
            let ahead = (t - last.0 as f64).min(EXTRAPOLATE_TICKS);
            let Some(prev) = list.iter().rev().nth(1) else {
                return current;
            };
            let span = (0..3)
                .map(|i| (last.1[i] - prev.1[i]).powi(2))
                .sum::<f32>()
                .sqrt();
            if ahead <= 0. || prev.2 != last.2 || span > TELEPORT_METERS {
                return current;
            }
            let k = (ahead / (last.0 - prev.0) as f64) as f32;
            return [0, 1, 2].map(|i| last.1[i] + (last.1[i] - prev.1[i]) * k);
        }
        for pair in list.iter().collect::<Vec<_>>().windows(2) {
            let (a, b) = (pair[0], pair[1]);
            if t < a.0 as f64 || t >= b.0 as f64 {
                continue;
            }
            let span = (0..3)
                .map(|i| (b.1[i] - a.1[i]).powi(2))
                .sum::<f32>()
                .sqrt();
            if a.2 != b.2 || span > TELEPORT_METERS {
                return a.1;
            }
            let k = ((t - a.0 as f64) / (b.0 - a.0) as f64) as f32;
            return [0, 1, 2].map(|i| a.1[i] + (b.1[i] - a.1[i]) * k);
        }
        list.front().map_or(current, |s| s.1)
    }
    pub fn inspect(&self, now: Instant) -> serde_json::Value {
        serde_json::json!({
            "delay_ms": DELAY_TICKS / TICK_HZ * 1000.,
            "tracked": self.samples.len(),
            "tracked_poses": self.poses.len(),
            "render_tick": self.render_tick(now),
        })
    }
}
