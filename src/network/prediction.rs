//! Client prediction with reconciliation (protocol 12).
//!
//! The client keeps the movement inputs it sent and when it sent them. The
//! owned actor is drawn at its last authoritative position (the owner view),
//! moved by the inputs replayed over the time the host has not seen yet:
//! about one round trip before the view arrived, up to now. Each step slides
//! along the fixed boxes of the replicated world, so walking into a wall stops
//! at the wall instead of going through it and snapping back. The actor also
//! follows the ground it can know: the tops of those boxes, the static mesh
//! surfaces of the visual content (content 20) and the earthwork mirror. It
//! climbs rises up to about 45 degrees, snaps down slopes and falls with
//! gravity off ledges.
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
/// Ground this far below the feet still holds the actor (walking downhill).
const SNAP_DOWN: f32 = 0.3;
const GRAVITY: f32 = 9.81;
const MAX_FALL: f32 = 50.;
/// How far below the actor mesh ground is searched.
const FALL_SEARCH: f32 = 50.;

#[derive(Default)]
pub struct Prediction {
    timeline: VecDeque<(Instant, Input)>,
    correction: [f32; 3],
    corrected_at: Option<Instant>,
    /// Round trip estimate in seconds, from the transport.
    pub rtt: f32,
    /// Vertical speed (m/s, down positive) between the last two owner views,
    /// so a fall replays at the speed it already has.
    falling: f32,
    last_view: Option<(u64, f32)>,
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

/// What the client knows of the ground near its actor: replicated fixed
/// boxes, the static mesh surfaces of the content and the earthwork mirror.
struct Ground<'a> {
    boxes: Vec<Aabb>,
    surfaces: Vec<&'a crate::surfaces::Surface>,
    earthwork: Option<&'a crate::earthwork::mirror::Mirror>,
    half: [f32; 3],
    /// The world has ground the client knows (maybe none near the actor).
    known: bool,
}
impl Ground<'_> {
    fn known(&self) -> bool {
        self.known
    }
    /// The highest ground under the actor at `at` no higher than `ceiling`.
    fn support(&self, at: [f32; 3], ceiling: f32) -> Option<f32> {
        use rapier3d::parry::query::Ray;
        let h = self.half;
        let mut best: Option<f32> = None;
        let mut take = |y: f32| {
            if y <= ceiling + 1e-3 && best.is_none_or(|b| y > b) {
                best = Some(y);
            }
        };
        for (c, e) in &self.boxes {
            if (c[0] - at[0]).abs() < e[0] + h[0] && (c[2] - at[2]).abs() < e[2] + h[2] {
                take(c[1] + e[1]);
            }
        }
        if let Some(y) = self.earthwork.and_then(|m| m.height_at(at[0], at[2])) {
            take(y);
        }
        let ray = Ray::new(
            rapier3d::na::Point3::new(at[0], ceiling, at[2]),
            rapier3d::na::Vector3::new(0., -1., 0.),
        );
        for s in &self.surfaces {
            if let Some(t) = s.shape.cast_ray(&s.pose, &ray, FALL_SEARCH, true) {
                take(ceiling - t);
            }
        }
        best
    }
    /// The actor's body above its step height at `at` overlaps a wall.
    fn blocked(&self, at: [f32; 3], feet: f32) -> bool {
        let h = self.half;
        let bottom = feet + STEP_HEIGHT;
        let top = feet + 2. * h[1];
        if top <= bottom {
            return false;
        }
        let body: Aabb = (
            [at[0], (bottom + top) * 0.5, at[2]],
            [h[0], (top - bottom) * 0.5, h[2]],
        );
        if self.boxes.iter().any(|b| overlaps(&body, b)) {
            return true;
        }
        if self
            .earthwork
            .and_then(|m| m.height_at(at[0], at[2]))
            .is_some_and(|y| y > bottom)
        {
            return true;
        }
        let shape = rapier3d::parry::shape::Cuboid::new(rapier3d::na::Vector3::from(body.1));
        let pose = rapier3d::na::Isometry3::translation(body.0[0], body.0[1], body.0[2]);
        self.surfaces.iter().any(|s| {
            rapier3d::parry::query::intersection_test(&pose, &shape, &s.pose, s.shape.as_ref())
                .unwrap_or(false)
        })
    }
}

impl State {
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
        let reach = locomotion.run.speed.max(locomotion.walk.speed) * lead + 2.;
        let near = |c: [f32; 3], h: [f32; 3]| {
            (c[0] - at[0]).abs() <= reach + h[0] && (c[2] - at[2]).abs() <= reach + h[2]
        };
        let region = rapier3d::parry::bounding_volume::Aabb::new(
            rapier3d::na::Point3::new(at[0] - reach, at[1] - FALL_SEARCH, at[2] - reach),
            rapier3d::na::Point3::new(at[0] + reach, at[1] + 2. * half[1] + reach, at[2] + reach),
        );
        let ground = Ground {
            boxes: self
                .replica
                .actors()
                .values()
                .filter(|a| a.appearance.kind == Kind::Fixed)
                .map(|a| (a.position(), a.appearance.size.map(|s| s * 0.5)))
                .filter(|(c, h)| near(*c, *h))
                .collect(),
            surfaces: self
                .surfaces
                .iter()
                .filter(|s| {
                    use rapier3d::parry::bounding_volume::BoundingVolume;
                    s.shape.compute_aabb(&s.pose).intersects(&region)
                })
                .collect(),
            earthwork: self.ground.as_ref(),
            half,
            known: !self.surfaces.is_empty()
                || self.ground.is_some()
                || self
                    .replica
                    .actors()
                    .values()
                    .any(|a| a.appearance.kind == Kind::Fixed),
        };
        // The controller rests a little above the ground: keep that gap.
        let mut feet = at[1] - half[1];
        let below = ground.support(at, feet + STEP_HEIGHT);
        let gap = below.map_or(0., |g| (feet - g).clamp(0., 0.05));
        feet -= gap;
        // Off the ground already: keep falling at the speed the views show.
        let airborne = ground.known() && below.is_none_or(|g| g < feet - SNAP_DOWN);
        let mut fall = if airborne { self.prediction.falling } else { 0. };
        let steps = (lead / STEP).ceil() as usize;
        for i in 0..steps {
            let dt = (lead - i as f32 * STEP).min(STEP);
            let t = start + Duration::from_secs_f32(i as f32 * STEP);
            if let Some(input) = self.prediction.input_at(t) {
                let speed = locomotion.profile(input.mode).speed;
                let n = input.x.hypot(input.z).max(1.);
                let step = [input.x * speed * dt / n, input.z * speed * dt / n];
                for (axis, d) in [(0, step[0]), (2, step[1])] {
                    let mut next = at;
                    next[axis] += d;
                    // Rises steeper than about 45 degrees are walls, as are
                    // bodies above the step height.
                    let rise = ground
                        .support(next, feet + STEP_HEIGHT)
                        .is_some_and(|g| g > feet + d.abs() + 0.02);
                    if !rise && !ground.blocked(next, feet) {
                        at = next;
                    }
                }
            }
            if !ground.known() {
                continue;
            }
            match ground.support(at, feet + STEP_HEIGHT) {
                Some(g) if g >= feet - SNAP_DOWN && fall <= 0. => {
                    feet = g;
                    fall = 0.;
                }
                support => {
                    fall = (fall + GRAVITY * dt).min(MAX_FALL);
                    feet -= fall * dt;
                    if let Some(g) = support.filter(|g| feet <= *g) {
                        feet = g;
                        fall = 0.;
                    }
                }
            }
        }
        at[1] = feet + gap + half[1];
        Some((id, at))
    }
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
        if let Some(o) = &self.owner {
            let p = &mut self.prediction;
            p.falling = match p.last_view {
                Some((tick, y)) if o.tick > tick => {
                    let dt = (o.tick - tick) as f32 / 60.;
                    ((y - o.position[1]) / dt).clamp(0., MAX_FALL)
                }
                _ => 0.,
            };
            p.last_view = Some((o.tick, o.position[1]));
        }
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
