//! Client prediction with reconciliation (protocol 12).
//!
//! The client keeps the movement inputs it sent and when it sent them. The
//! owned actor is drawn at its last authoritative position (the owner view),
//! moved by the inputs replayed over the time the host has not seen yet:
//! about one round trip before the view arrived, up to now. Each step slides
//! along the fixed boxes of the replicated world, so walking into a wall stops
//! at the wall instead of going through it and snapping back.
//!
//! When a new owner view arrives the replayed position jumps to agree with
//! it. The jump is kept as a display correction that fades out over about a
//! tenth of a second; a jump larger than `SNAP_METERS` is shown at once.
use super::{client::State, protocol::INPUT_TTL_MS, replica::Kind};
use crate::physics::Input;
use std::{
    collections::VecDeque,
    time::{Duration, Instant},
};

/// Inputs older than this are dropped (the last one is kept).
const HISTORY: Duration = Duration::from_secs(2);
/// The longest replay; a view older than this is not extrapolated further.
const MAX_REPLAY: f32 = 0.5;
const STEP: f32 = 1. / 60.;
/// Corrections fade by this rate per second.
const FADE: f32 = 12.;
pub const SNAP_METERS: f32 = 2.;
/// Boxes whose top is this close above the feet are steps or floor.
const STEP_HEIGHT: f32 = 0.3;

#[derive(Default)]
pub struct Prediction {
    timeline: VecDeque<(Instant, Input)>,
    correction: [f32; 3],
    corrected_at: Option<Instant>,
    /// Round trip estimate in seconds, from the transport.
    pub rtt: f32,
    pub corrections: u64,
    pub snaps: u64,
    pub error_sum: f64,
    pub error_max: f32,
}
impl Prediction {
    /// Records an input the moment it is sent.
    pub fn sent(&mut self, input: Input, at: Instant) {
        self.timeline.push_back((at, input));
        while self.timeline.len() > 1
            && self
                .timeline
                .get(1)
                .is_some_and(|(t, _)| at.duration_since(*t) > HISTORY)
        {
            self.timeline.pop_front();
        }
    }
    /// The input the host applies at client time `t`, if still fresh there.
    fn input_at(&self, t: Instant) -> Option<Input> {
        let i = self.timeline.partition_point(|(at, _)| *at <= t);
        let (at, input) = self.timeline.get(i.checked_sub(1)?)?;
        (t.duration_since(*at) <= Duration::from_millis(INPUT_TTL_MS)).then_some(*input)
    }
    fn faded(&self, now: Instant) -> [f32; 3] {
        let Some(at) = self.corrected_at else {
            return [0.; 3];
        };
        let k = (-FADE * now.duration_since(at).as_secs_f32()).exp();
        self.correction.map(|c| c * k)
    }
    pub fn inspect(&self) -> serde_json::Value {
        serde_json::json!({
            "rtt_ms": self.rtt * 1000.,
            "corrections": self.corrections,
            "snaps": self.snaps,
            "mean_error_m": if self.corrections == 0 { 0. } else { self.error_sum / self.corrections as f64 },
            "max_error_m": self.error_max,
            "inputs": self.timeline.len(),
        })
    }
}

/// Axis-aligned box: centre and half size.
type Aabb = ([f32; 3], [f32; 3]);
fn overlaps(a: &Aabb, b: &Aabb) -> bool {
    (0..3).all(|i| (a.0[i] - b.0[i]).abs() < a.1[i] + b.1[i])
}

impl State {
    /// The owned actor's replayed position now, without the display correction.
    fn replayed(&self, now: Instant) -> Option<(u64, [f32; 3])> {
        let owner = self.owner.as_ref().filter(|o| o.alive)?;
        let locomotion = owner.locomotion?;
        let arrived = self.owner_at?;
        let lead = (now.saturating_duration_since(arrived).as_secs_f32() + self.prediction.rtt)
            .min(MAX_REPLAY);
        let mut at = owner.position;
        let start = now.checked_sub(Duration::from_secs_f32(lead))?;
        let id = owner.actor.actor;
        let half = self
            .replica
            .actors()
            .get(&id)
            .map_or([0.3, 0.9, 0.3], |a| a.appearance.size.map(|s| s * 0.5));
        // Fixed boxes the replay could reach, minus floor and steps.
        let reach = locomotion.run.speed.max(locomotion.walk.speed) * lead + 2.;
        let feet = at[1] - half[1];
        let walls: Vec<Aabb> = self
            .replica
            .actors()
            .values()
            .filter(|a| a.appearance.kind == Kind::Fixed)
            .map(|a| (a.position(), a.appearance.size.map(|s| s * 0.5)))
            .filter(|(c, h)| {
                c[1] + h[1] > feet + STEP_HEIGHT
                    && (c[0] - at[0]).abs() <= reach + h[0]
                    && (c[2] - at[2]).abs() <= reach + h[2]
            })
            .collect();
        let steps = (lead / STEP).ceil() as usize;
        for i in 0..steps {
            let dt = (lead - i as f32 * STEP).min(STEP);
            let t = start + Duration::from_secs_f32(i as f32 * STEP);
            let Some(input) = self.prediction.input_at(t) else {
                continue;
            };
            let speed = locomotion.profile(input.mode).speed;
            let n = input.x.hypot(input.z).max(1.);
            let step = [input.x * speed * dt / n, input.z * speed * dt / n];
            // Slide: each axis moves unless it would enter a wall.
            for (axis, d) in [(0, step[0]), (2, step[1])] {
                let mut next = at;
                next[axis] += d;
                if !walls.iter().any(|w| overlaps(&(next, half), w)) {
                    at = next;
                }
            }
        }
        Some((id, at))
    }
    /// Protocol 12 prediction: where the owned actor is drawn, as an offset
    /// from its replicated position.
    pub fn predicted_offset(&self) -> Option<(u64, [f32; 3])> {
        let now = Instant::now();
        let (id, at) = self.replayed(now)?;
        let base = self.replica.actors().get(&id)?.position();
        let c = self.prediction.faded(now);
        Some((id, [0, 1, 2].map(|i| at[i] + c[i] - base[i])))
    }
    /// Call around replacing the owner view: keeps what was drawn continuous.
    pub fn shown(&self, now: Instant) -> Option<[f32; 3]> {
        let (_, at) = self.replayed(now)?;
        let c = self.prediction.faded(now);
        Some([0, 1, 2].map(|i| at[i] + c[i]))
    }
    pub fn reconcile(&mut self, before: Option<[f32; 3]>, now: Instant) {
        let (Some(before), Some((_, after))) = (before, self.replayed(now)) else {
            self.prediction.corrected_at = None;
            return;
        };
        let e = [0, 1, 2].map(|i| before[i] - after[i]);
        let size = (e[0] * e[0] + e[1] * e[1] + e[2] * e[2]).sqrt();
        let p = &mut self.prediction;
        p.corrections += 1;
        p.error_sum += f64::from(size);
        p.error_max = p.error_max.max(size);
        if size > SNAP_METERS {
            p.snaps += 1;
            p.corrected_at = None;
        } else {
            p.correction = e;
            p.corrected_at = Some(now);
        }
    }
}
