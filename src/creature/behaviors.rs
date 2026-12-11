//! Native part behaviours. Each is parameterized so the same kind serves a
//! dog's tail and a monkey's, a human torso and a horse's back.
use super::registry::{BehaviorKind, BehaviorOp, Context, Registry, Stage, parse};
use super::{Part, RigView, bounded};
use crate::model::{Result, invalid};
use glam::{Quat, Vec3};
use serde::Deserialize;
use std::{any::Any, sync::Arc};

pub(super) fn register(r: &mut Registry) {
    r.behavior("level", Arc::new(Kind::Level))
        .behavior("breathe", Arc::new(Kind::Breathe))
        .behavior("look", Arc::new(Kind::Look))
        .behavior("spring", Arc::new(Kind::Spring))
        .behavior("wag", Arc::new(Kind::Wag))
        .behavior("counterbalance", Arc::new(Kind::Counterbalance));
}

enum Kind {
    Level,
    Breathe,
    Look,
    Spring,
    Wag,
    Counterbalance,
}
fn check(ok: bool, what: &str) -> Result<()> {
    if ok {
        Ok(())
    } else {
        Err(invalid(what.to_string()))
    }
}
impl BehaviorKind for Kind {
    fn compile(
        &self,
        params: &serde_json::Value,
        _: &Part,
        bones: &[u8],
        _: &RigView<'_>,
    ) -> Result<Arc<dyn BehaviorOp>> {
        Ok(match self {
            Kind::Level => {
                let p: Level = parse(params)?;
                check(
                    bounded(p.slope, -1., 1.)
                        && bounded(p.bank, -1., 1.)
                        && bounded(p.max_degrees, 0., 60.)
                        && bounded(p.pace_lean_degrees, -45., 45.)
                        && bounded(p.turn_lean_degrees, -45., 45.),
                    "level: slope/bank -1..1, max_degrees 0..60, pace/turn lean -45..45",
                )?;
                Arc::new(p)
            }
            Kind::Breathe => {
                let p: Breathe = parse(params)?;
                check(
                    bounded(p.rate, 0.01, 5.)
                        && bounded(p.amplitude_degrees, 0., 20.)
                        && bounded(p.effort_gain, 0., 10.),
                    "breathe: rate 0.01..5 Hz, amplitude 0..20 degrees, effort_gain 0..10",
                )?;
                Arc::new(p)
            }
            Kind::Look => {
                let p: Look = parse(params)?;
                check(
                    bounded(p.max_yaw_degrees, 0., 180.)
                        && bounded(p.max_pitch_degrees, 0., 90.)
                        && bounded(p.speed_degrees, 1., 3600.),
                    "look: max yaw 0..180, max pitch 0..90, speed 1..3600 degrees",
                )?;
                Arc::new(p)
            }
            Kind::Spring => {
                let p: Spring = parse(params)?;
                check(
                    bones.len() >= 2
                        && bounded(p.frequency, 0.1, 30.)
                        && bounded(p.damping, 0., 2.)
                        && bounded(p.gravity, 0., 50.)
                        && bounded(p.max_degrees, 1., 180.),
                    "spring: 2+ bones, frequency 0.1..30 Hz, damping 0..2, gravity 0..50, max 1..180 degrees",
                )?;
                Arc::new(p)
            }
            Kind::Wag => {
                let p: Wag = parse(params)?;
                check(
                    bounded(p.frequency, 0.01, 20.)
                        && bounded(p.amplitude_degrees, 0., 90.)
                        && bounded(p.base, 0., 1.)
                        && bounded(p.delay, 0., 1.)
                        && super::label(&p.signal),
                    "wag: frequency 0.01..20 Hz, amplitude 0..90, base 0..1, delay 0..1, signal label",
                )?;
                Arc::new(p)
            }
            Kind::Counterbalance => {
                let p: Counterbalance = parse(params)?;
                check(
                    bounded(p.turn_degrees, -90., 90.)
                        && bounded(p.max_degrees, 0., 90.)
                        && bounded(p.pace_lift_degrees, -90., 90.),
                    "counterbalance: turn -90..90, max 0..90, pace_lift -90..90 degrees",
                )?;
                Arc::new(p)
            }
        })
    }
}

/// Spreads a rotation about `axis` (asset space) evenly over the part's bones.
fn spread(ctx: &mut Context<'_>, axis: Vec3, radians: f32) {
    if radians == 0. || ctx.bones.is_empty() {
        return;
    }
    let share = Quat::from_axis_angle(axis, radians / ctx.bones.len() as f32);
    for i in 0..ctx.bones.len() {
        let b = ctx.bones[i];
        ctx.rotate_global(b, share);
    }
}
fn approach(value: f32, target: f32, rate: f32) -> f32 {
    value + (target - value).clamp(-rate, rate)
}

/// Torso follows the ground and leans with speed and curves.
#[derive(Deserialize)]
#[serde(deny_unknown_fields, default)]
struct Level {
    /// Share of the ground slope taken by the part (humans small, quadrupeds ~1).
    slope: f32,
    bank: f32,
    max_degrees: f32,
    /// Forward lean at the fastest gait.
    pace_lean_degrees: f32,
    /// Lean into a turn at 1 rad/s.
    turn_lean_degrees: f32,
}
impl Default for Level {
    fn default() -> Self {
        Self {
            slope: 0.3,
            bank: 0.,
            max_degrees: 15.,
            pace_lean_degrees: 0.,
            turn_lean_degrees: 0.,
        }
    }
}
impl BehaviorOp for Level {
    fn stage(&self) -> Stage {
        Stage::Posture
    }
    fn state(&self) -> Box<dyn Any + Send> {
        Box::new([0f32; 2])
    }
    fn apply(&self, ctx: &mut Context<'_>, state: &mut (dyn Any + Send)) {
        let s = state.downcast_mut::<[f32; 2]>().unwrap();
        let max = self.max_degrees.to_radians();
        let s_ = ctx.signals;
        let pitch = (s_.slope * self.slope
            + s_.pace.min(1.5) * self.pace_lean_degrees.to_radians())
        .clamp(-max, max);
        let roll =
            (s_.bank * self.bank + s_.turn * self.turn_lean_degrees.to_radians()).clamp(-max, max);
        // Smooth so a single probe step does not snap the torso.
        let k = 1. - (-ctx.dt * 8.).exp();
        s[0] += (pitch - s[0]) * k;
        s[1] += (roll - s[1]) * k;
        let (right, forward) = (ctx.right, ctx.forward);
        // Leaning forward (uphill) is a negative rotation about +right.
        spread(ctx, right, -s[0]);
        spread(ctx, forward, s[1]);
    }
}

/// Chest rise and fall, faster and deeper with effort.
#[derive(Deserialize)]
#[serde(deny_unknown_fields, default)]
struct Breathe {
    rate: f32,
    amplitude_degrees: f32,
    effort_gain: f32,
}
impl Default for Breathe {
    fn default() -> Self {
        Self {
            rate: 0.25,
            amplitude_degrees: 1.2,
            effort_gain: 2.,
        }
    }
}
impl BehaviorOp for Breathe {
    fn stage(&self) -> Stage {
        Stage::Secondary
    }
    fn state(&self) -> Box<dyn Any + Send> {
        Box::new(0f32)
    }
    fn apply(&self, ctx: &mut Context<'_>, state: &mut (dyn Any + Send)) {
        let phase = state.downcast_mut::<f32>().unwrap();
        let effort = ctx.signals.pace.clamp(0., 1.5) * self.effort_gain;
        *phase = (*phase + ctx.dt * self.rate * (1. + effort)).fract();
        let angle = (std::f32::consts::TAU * *phase).sin()
            * self.amplitude_degrees.to_radians()
            * (1. + effort * 0.5);
        let right = ctx.right;
        spread(ctx, right, angle);
    }
}

/// Head and neck turn toward a target within limits, at a limited speed.
#[derive(Deserialize)]
#[serde(deny_unknown_fields, default)]
struct Look {
    max_yaw_degrees: f32,
    max_pitch_degrees: f32,
    speed_degrees: f32,
}
impl Default for Look {
    fn default() -> Self {
        Self {
            max_yaw_degrees: 70.,
            max_pitch_degrees: 40.,
            speed_degrees: 240.,
        }
    }
}
impl BehaviorOp for Look {
    fn stage(&self) -> Stage {
        Stage::Secondary
    }
    fn state(&self) -> Box<dyn Any + Send> {
        Box::new([0f32; 2])
    }
    fn apply(&self, ctx: &mut Context<'_>, state: &mut (dyn Any + Send)) {
        let s = state.downcast_mut::<[f32; 2]>().unwrap();
        let globals = ctx.globals();
        let base = globals[ctx.bones[0] as usize].transform_point3(Vec3::ZERO);
        let (mut yaw, mut pitch) = (0., 0.);
        if let Some(target) = ctx.signals.look {
            let d = target - base;
            let along = d.dot(ctx.forward);
            let side = d.dot(ctx.right);
            let up = d.dot(ctx.up);
            if d.length() > 0.001 {
                // Positive yaw turns toward -right (left), about +up.
                yaw = (-side).atan2(along);
                pitch = up.atan2((along * along + side * side).sqrt());
            }
            // Behind the creature: relax instead of snapping across.
            if yaw.abs() > self.max_yaw_degrees.to_radians() * 1.5 {
                yaw = 0.;
                pitch = 0.;
            }
        }
        yaw = yaw.clamp(
            -self.max_yaw_degrees.to_radians(),
            self.max_yaw_degrees.to_radians(),
        );
        pitch = pitch.clamp(
            -self.max_pitch_degrees.to_radians(),
            self.max_pitch_degrees.to_radians(),
        );
        let rate = self.speed_degrees.to_radians() * ctx.dt;
        s[0] = approach(s[0], yaw, rate);
        s[1] = approach(s[1], pitch, rate);
        let (up, right) = (ctx.up, ctx.right);
        spread(ctx, up, s[0]);
        // Looking up is a negative rotation about +right (face toward +up).
        spread(ctx, right, -s[1]);
    }
}

/// Inertial chain: each joint lags behind the animated pose like a damped
/// spring, with optional droop. Tails, ears, antennae, loose cloth.
#[derive(Deserialize)]
#[serde(deny_unknown_fields, default)]
struct Spring {
    frequency: f32,
    damping: f32,
    gravity: f32,
    max_degrees: f32,
}
impl Default for Spring {
    fn default() -> Self {
        Self {
            frequency: 4.,
            damping: 0.6,
            gravity: 0.,
            max_degrees: 60.,
        }
    }
}
#[derive(Default)]
struct Chain {
    points: Vec<Vec3>,
    velocities: Vec<Vec3>,
}
impl BehaviorOp for Spring {
    fn stage(&self) -> Stage {
        Stage::Secondary
    }
    fn state(&self) -> Box<dyn Any + Send> {
        Box::new(Chain::default())
    }
    fn apply(&self, ctx: &mut Context<'_>, state: &mut (dyn Any + Send)) {
        let c = state.downcast_mut::<Chain>().unwrap();
        let n = ctx.bones.len();
        if c.points.len() != n || ctx.dt <= 0. {
            let g = ctx.globals();
            c.points = ctx
                .bones
                .iter()
                .map(|&b| {
                    ctx.world
                        .transform_point3(g[b as usize].transform_point3(Vec3::ZERO))
                })
                .collect();
            c.velocities = vec![Vec3::ZERO; n];
            return;
        }
        let inverse = ctx.world.inverse();
        let omega = std::f32::consts::TAU * self.frequency;
        let down = ctx.world.transform_vector3(-ctx.up).normalize_or_zero();
        let dt = ctx.dt.min(1. / 30.);
        for i in 1..n {
            let g = ctx.globals();
            let parent = ctx
                .world
                .transform_point3(g[ctx.bones[i - 1] as usize].transform_point3(Vec3::ZERO));
            let animated = ctx
                .world
                .transform_point3(g[ctx.bones[i] as usize].transform_point3(Vec3::ZERO));
            let length = parent.distance(animated);
            if length < 0.0001 {
                continue;
            }
            // Semi-implicit damped spring toward the animated joint.
            let accel = (animated - c.points[i]) * omega * omega
                - c.velocities[i] * 2. * self.damping * omega
                + down * self.gravity;
            c.velocities[i] += accel * dt;
            c.points[i] += c.velocities[i] * dt;
            // Keep the bone length and the angular limit.
            let mut dir = (c.points[i] - parent).normalize_or_zero();
            let rest = (animated - parent) / length;
            if dir == Vec3::ZERO {
                dir = rest;
            }
            let angle = rest.angle_between(dir);
            let max = self.max_degrees.to_radians();
            if angle > max {
                let axis = rest.cross(dir).normalize_or_zero();
                if axis != Vec3::ZERO {
                    dir = Quat::from_axis_angle(axis, max) * rest;
                }
            }
            c.points[i] = parent + dir * length;
            // Turn the parent bone so its child lands on the simulated point.
            let from = inverse.transform_vector3(rest).normalize_or_zero();
            let to = inverse.transform_vector3(dir).normalize_or_zero();
            if from != Vec3::ZERO && to != Vec3::ZERO {
                let b = ctx.bones[i - 1];
                ctx.rotate_global(b, Quat::from_rotation_arc(from, to));
            }
        }
        c.points[0] = {
            let g = ctx.globals();
            ctx.world
                .transform_point3(g[ctx.bones[0] as usize].transform_point3(Vec3::ZERO))
        };
    }
}

/// Side-to-side wave along a chain, driven by a signal (a dog's excitement).
#[derive(Deserialize)]
#[serde(deny_unknown_fields, default)]
struct Wag {
    frequency: f32,
    amplitude_degrees: f32,
    /// Amplitude share with the signal at zero.
    base: f32,
    signal: String,
    /// Phase delay from base to tip, in cycles.
    delay: f32,
}
impl Default for Wag {
    fn default() -> Self {
        Self {
            frequency: 2.,
            amplitude_degrees: 20.,
            base: 0.2,
            signal: "arousal".into(),
            delay: 0.15,
        }
    }
}
impl BehaviorOp for Wag {
    fn stage(&self) -> Stage {
        Stage::Secondary
    }
    fn state(&self) -> Box<dyn Any + Send> {
        Box::new(0f32)
    }
    fn apply(&self, ctx: &mut Context<'_>, state: &mut (dyn Any + Send)) {
        let phase = state.downcast_mut::<f32>().unwrap();
        *phase = (*phase + ctx.dt * self.frequency).fract();
        let amount = (self.base + ctx.signals.get(&self.signal)).clamp(0., 1.);
        let amplitude = self.amplitude_degrees.to_radians() * amount / ctx.bones.len() as f32;
        let up = ctx.up;
        for i in 0..ctx.bones.len() {
            let wave = (std::f32::consts::TAU * (*phase - self.delay * i as f32)).sin();
            let b = ctx.bones[i];
            ctx.rotate_global(b, Quat::from_axis_angle(up, wave * amplitude));
        }
    }
}

/// Swings a chain against turns and lifts it with pace (a running monkey's or
/// a lizard's tail, arms held out on a beam).
#[derive(Deserialize)]
#[serde(deny_unknown_fields, default)]
struct Counterbalance {
    /// Sweep at 1 rad/s of turn, opposite to the turn.
    turn_degrees: f32,
    max_degrees: f32,
    /// Lift at the fastest gait.
    pace_lift_degrees: f32,
}
impl Default for Counterbalance {
    fn default() -> Self {
        Self {
            turn_degrees: 20.,
            max_degrees: 45.,
            pace_lift_degrees: 0.,
        }
    }
}
impl BehaviorOp for Counterbalance {
    fn stage(&self) -> Stage {
        Stage::Secondary
    }
    fn state(&self) -> Box<dyn Any + Send> {
        Box::new([0f32; 2])
    }
    fn apply(&self, ctx: &mut Context<'_>, state: &mut (dyn Any + Send)) {
        let s = state.downcast_mut::<[f32; 2]>().unwrap();
        let max = self.max_degrees.to_radians();
        let sweep = (-ctx.signals.turn * self.turn_degrees.to_radians()).clamp(-max, max);
        let lift =
            (ctx.signals.pace.min(1.5) * self.pace_lift_degrees.to_radians()).clamp(-max, max);
        let k = 1. - (-ctx.dt * 6.).exp();
        s[0] += (sweep - s[0]) * k;
        s[1] += (lift - s[1]) * k;
        let (up, right) = (ctx.up, ctx.right);
        spread(ctx, up, s[0]);
        spread(ctx, right, -s[1]);
    }
}
