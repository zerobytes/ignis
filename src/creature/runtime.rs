//! Environment-reactive pose pipeline. One call per actor per presented frame:
//! gait blend with a distance-driven phase, smooth heading, posture
//! behaviours, planted and predicted supports, pelvis adaptation, limb IK and
//! secondary behaviours. Presentation only: it reads physics and the ground and
//! never moves a body.
use super::registry::{Context, Signals, Stage};
use super::{Compiled, TRACK_SAMPLES};
use crate::meshes::{Asset, MAX_BONES, Track};
use glam::{Mat4, Quat, Vec3};
use std::{any::Any, collections::BTreeMap, f32::consts::PI};

/// Fixed-rate clip ticks per second.
const TICKS: f32 = 60.;
const EDGE: f32 = 0.06;

/// Downward ground query against real colliders: from `from`, at most
/// `distance` metres. Returns the hit point and its normal.
pub trait Ground {
    fn probe(&mut self, from: Vec3, distance: f32) -> Option<(Vec3, Vec3)>;
}
impl<F: FnMut(Vec3, f32) -> Option<(Vec3, Vec3)>> Ground for F {
    fn probe(&mut self, from: Vec3, distance: f32) -> Option<(Vec3, Vec3)> {
        self(from, distance)
    }
}

#[derive(Debug, Clone, Default)]
pub struct Input {
    pub life: u64,
    /// Presentation clock, seconds.
    pub clock: f64,
    /// World point under the body where the feet stand (physical base).
    pub base: Vec3,
    pub velocity: Vec3,
    pub grounded: bool,
    /// Actor height in metres.
    pub height: f32,
    /// Forced heading (radians, 0 faces -Z, positive turns left); else the
    /// body turns toward its travel.
    pub heading: Option<f32>,
    /// World point to look at.
    pub look: Option<Vec3>,
    pub signals: BTreeMap<String, f32>,
    /// Movement mode the actor is driven in; selects mode-specific gaits.
    pub mode: crate::model::MovementMode,
}

#[derive(Debug, Clone, Default)]
struct Foot {
    anchor: Option<(Vec3, Vec3)>,
    /// Ground height (relative to the base) where the foot left and will land.
    lift: f32,
    land: f32,
    /// Standing re-placement step: where it left and progress 0..1.
    shuffle: Option<(Vec3, f32)>,
    /// The anchor is the ball of the foot (heel may be raised).
    on_ball: bool,
    /// Heel lift eased toward its goal, 0..1 of the limb's ball angle.
    lift_heel: f32,
}

#[derive(Default)]
pub struct State {
    life: Option<u64>,
    last: Option<(f64, Vec3)>,
    heading: f32,
    turn: f32,
    speed: f32,
    phase: f32,
    rate: f32,
    idle: f32,
    pelvis: f32,
    feet: Vec<Foot>,
    /// Gait weights eased over time (mode switches blend instead of pop).
    weights: Vec<f32>,
    behaviors: Vec<Vec<Box<dyn Any + Send>>>,
}
impl State {
    pub fn heading(&self) -> f32 {
        self.heading
    }
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct Event {
    pub part: String,
    pub point: [f32; 3],
    pub speed: f32,
}
#[derive(Debug, Clone)]
pub struct Output {
    /// Asset space to world space.
    pub world: Mat4,
    /// Bone local transforms, rig order.
    pub locals: Vec<Mat4>,
    pub events: Vec<Event>,
    pub report: serde_json::Value,
}

fn sample_track(track: &Track, t: f32) -> (Quat, Vec3) {
    let keys = &track.keys;
    let upper = keys.partition_point(|k| (k.tick as f32) <= t);
    let pick = |k: &crate::meshes::Keyframe| {
        (
            Quat::from_array(k.rotation).normalize(),
            Vec3::from(k.translation),
        )
    };
    if upper == 0 {
        return pick(&keys[0]);
    }
    if upper == keys.len() {
        return pick(&keys[upper - 1]);
    }
    let (a, b) = (&keys[upper - 1], &keys[upper]);
    let f = ((t - a.tick as f32) / (b.tick - a.tick) as f32).clamp(0., 1.);
    let (qa, ta) = pick(a);
    let (qb, tb) = pick(b);
    (qa.slerp(qb, f).normalize(), ta.lerp(tb, f))
}

/// Bone locals of a clip at a normalized phase, with fractional ticks.
pub fn sample_clip(asset: &Asset, clip: usize, phase: f32) -> [Mat4; MAX_BONES] {
    let mut out = [Mat4::IDENTITY; MAX_BONES];
    let Some(rig) = &asset.rig else { return out };
    for (i, b) in rig.bones.iter().enumerate() {
        out[i] = Mat4::from_rotation_translation(
            Quat::from_array(b.rotation).normalize(),
            Vec3::from(b.translation),
        );
    }
    let c = &asset.clips[clip];
    let t = phase.rem_euclid(1.) * c.duration_ticks as f32;
    for track in &c.tracks {
        let (q, p) = sample_track(track, t);
        out[track.bone as usize] = Mat4::from_rotation_translation(q, p);
    }
    out
}

/// Weight of a stance interval at `phase`, with smooth edges.
fn stance(interval: [f32; 2], phase: f32) -> f32 {
    let [a, b] = interval;
    if a == 0. && b == 1. {
        return 1.;
    }
    let span = (b - a).rem_euclid(1.);
    let progress = (phase - a).rem_euclid(1.);
    if progress >= span {
        return 0.;
    }
    let t = (progress.min(span - progress) / EDGE).clamp(0., 1.);
    t * t * (3. - 2. * t)
}
/// IK goal of a limb: part, world effector position and normal, and the
/// toe bend (model-space axis, angle) when standing on the ball.
type Target = (usize, Vec3, Vec3, Option<(Vec3, f32)>);
fn smooth(t: f32) -> f32 {
    let t = t.clamp(0., 1.);
    t * t * (3. - 2. * t)
}
fn wrap(a: f32) -> f32 {
    (a + PI).rem_euclid(2. * PI) - PI
}

pub fn animate(c: &Compiled, s: &mut State, input: &Input, ground: &mut impl Ground) -> Output {
    let rig = c.asset.rig.as_ref().expect("compiled creature has a rig");
    let height = if input.height.is_finite() && input.height > 0.01 {
        input.height
    } else {
        c.document.reference_height
    };
    // Asset units to metres, and authored metres to this actor's metres.
    let scale = height / c.height;
    let k = height / c.document.reference_height;
    let supports: Vec<usize> = (0..c.parts.len())
        .filter(|&i| c.parts[i].limb.as_ref().is_some_and(|l| l.support))
        .collect();

    // -------------------------------------------------------------- clock
    let reset = s.life != Some(input.life)
        || s.last.is_none_or(|(t, p)| {
            input.clock < t || input.clock - t > 0.5 || p.distance(input.base) > 2. * k.max(1.)
        });
    if reset {
        *s = State {
            life: Some(input.life),
            heading: s.heading,
            feet: vec![Foot::default(); supports.len()],
            behaviors: c
                .parts
                .iter()
                .map(|p| p.behaviors.iter().map(|b| b.state()).collect())
                .collect(),
            ..Default::default()
        };
        if let Some(h) = input.heading {
            s.heading = h;
        }
    }
    // Frames may be sparse (headless captures): measure over the real gap,
    // smooth over at most 0.1 s, and treat long gaps as a teleport.
    let elapsed = s.last.map_or(0., |(t, _)| (input.clock - t) as f32).max(0.);
    let dt = elapsed.min(0.1);
    let travelled = match s.last {
        Some((_, p)) if elapsed <= 1. => input.base - p,
        _ => Vec3::ZERO,
    };
    // A controller that pops the body up or down a step moves the base in
    // one tick. Keep the hips and the feet where they are in the world and
    // let the pelvis settle instead.
    if travelled.y.abs() > 0.02 * (height / c.document.reference_height) {
        s.pelvis -= travelled.y;
        for foot in &mut s.feet {
            foot.lift -= travelled.y;
            foot.land -= travelled.y;
        }
    }
    s.last = Some((input.clock, input.base));

    // -------------------------------------------------------------- heading
    // Travel measured from the presented base matches what is seen (kinematic
    // controllers may report no body velocity); the input is the fallback.
    let measured = if elapsed > 0. && elapsed <= 1. {
        travelled / elapsed
    } else {
        input.velocity
    };
    let flat = Vec3::new(measured.x, 0., measured.z);
    let flat = if flat.is_finite() { flat } else { Vec3::ZERO };
    let raw_speed = flat.length();
    s.speed += (raw_speed - s.speed) * (1. - (-dt * 12.).exp());
    let turning = c.document.turning;
    let target = input
        .heading
        .or_else(|| (raw_speed > turning.min_speed * k).then(|| (-flat.x).atan2(-flat.z)));
    let before = s.heading;
    if let Some(t) = target {
        let step = turning.rate_degrees.to_radians() * dt;
        s.heading = wrap(s.heading + wrap(t - s.heading).clamp(-step, step));
    }
    if dt > 0. {
        let turn = wrap(s.heading - before) / dt;
        s.turn += (turn - s.turn) * (1. - (-dt * 10.).exp());
    }

    // -------------------------------------------------------------- gaits
    let n = c.gaits.len();
    let speed = s.speed;
    // Gaits of the current mode replace the modeless ones, separately for
    // standing and moving gaits.
    let eligible: Vec<usize> = {
        let pick = |standing: bool| {
            let group = |m: Option<crate::model::MovementMode>| {
                (0..n)
                    .filter(|&g| (c.gaits[g].speed == 0.) == standing && c.gaits[g].mode == m)
                    .collect::<Vec<_>>()
            };
            let own = group(Some(input.mode));
            if own.is_empty() { group(None) } else { own }
        };
        let mut e = pick(true);
        if e.is_empty() {
            e.push(0);
        }
        e.truncate(1);
        e.extend(pick(false));
        e
    };
    let mut goal = vec![0f32; n];
    {
        let m = eligible.len();
        let speeds: Vec<f32> = eligible.iter().map(|&g| c.gaits[g].speed * k).collect();
        if !input.grounded || speed <= speeds[0] || m == 1 {
            goal[eligible[0]] = 1.;
        } else if speed >= speeds[m - 1] {
            goal[eligible[m - 1]] = 1.;
        } else {
            let i = speeds.windows(2).position(|w| speed < w[1]).unwrap();
            // A standing gait hands over early: a slow walk is still a walk.
            let span = if i == 0 {
                speeds[1] * 0.4
            } else {
                speeds[i + 1] - speeds[i]
            };
            let f = ((speed - speeds[i]) / span).min(1.);
            goal[eligible[i]] = 1. - f;
            goal[eligible[i + 1]] = f;
        }
    }
    if s.weights.len() != n {
        s.weights = goal.clone();
    }
    let ease = 1. - (-dt * 10.).exp();
    for (w, g) in s.weights.iter_mut().zip(&goal) {
        *w += (g - *w) * ease;
        if *w < 0.002 {
            *w = 0.;
        }
    }
    let total: f32 = s.weights.iter().sum();
    let weights: Vec<f32> = s.weights.iter().map(|w| w / total.max(1e-6)).collect();
    // Shared phase advances by ground distance over the blended stride, so
    // supports do not slide; cadence is capped above the fastest gait.
    let moving: f32 = (0..n)
        .filter(|&i| c.gaits[i].speed > 0.)
        .map(|i| weights[i])
        .sum();
    if moving > 0.001 && dt > 0. {
        let stride = (0..n)
            .filter(|&i| c.gaits[i].speed > 0.)
            .map(|i| weights[i] * c.gaits[i].stride * k)
            .sum::<f32>()
            / moving;
        let cadence = c
            .gaits
            .iter()
            .filter(|g| g.speed > 0.)
            .map(|g| g.speed / g.stride)
            .fold(0., f32::max);
        let distance = Vec3::new(travelled.x, 0., travelled.z).length();
        let cycles = (distance / stride).min(cadence * 1.3 * elapsed);
        s.phase = (s.phase + cycles).rem_euclid(1.);
        s.rate = cycles / dt;
    } else {
        s.rate = 0.;
    }
    s.idle += dt;

    // -------------------------------------------------------------- base pose
    let mut locals = [Mat4::IDENTITY; MAX_BONES];
    let bones = rig.bones.len();
    let mut rotations = vec![Quat::from_xyzw(0., 0., 0., 0.); bones];
    let mut translations = vec![Vec3::ZERO; bones];
    let mut reference: Vec<Option<Quat>> = vec![None; bones];
    for (g, gait) in c.gaits.iter().enumerate() {
        if weights[g] <= 0. {
            continue;
        }
        let phase = if gait.speed > 0. {
            s.phase
        } else {
            let d = c.asset.clips[gait.clip].duration_ticks as f32;
            (s.idle * TICKS / d).fract()
        };
        let sample = sample_clip(&c.asset, gait.clip, phase);
        for b in 0..bones {
            let (_, q, t) = sample[b].to_scale_rotation_translation();
            let q = match reference[b] {
                Some(r) if r.dot(q) < 0. => -q,
                Some(_) => q,
                None => {
                    reference[b] = Some(q);
                    q
                }
            };
            rotations[b] = Quat::from_vec4(rotations[b].to_array().into()) + q * weights[g];
            translations[b] += t * weights[g];
        }
    }
    for b in 0..bones {
        locals[b] = Mat4::from_rotation_translation(rotations[b].normalize(), translations[b]);
    }

    // -------------------------------------------------------------- frame
    let fastest = c.gaits.iter().map(|g| g.speed).fold(0., f32::max) * k;
    let pace = speed / fastest.max(0.001);
    let lean = (-s.turn / turning.rate_degrees.to_radians()).clamp(-1., 1.)
        * pace.min(1.)
        * turning.lean_degrees.to_radians();
    let yaw = Quat::from_rotation_y(s.heading);
    let forward_w = yaw * Vec3::NEG_Z;
    let right_w = yaw * Vec3::X;
    let rotation = yaw * Quat::from_axis_angle(Vec3::NEG_Z, lean) * c.orientation;
    let world = Mat4::from_translation(input.base)
        * Mat4::from_quat(rotation)
        * Mat4::from_scale(Vec3::splat(scale))
        * Mat4::from_translation(Vec3::new(0., -c.floor, 0.));
    let inverse = world.inverse();
    let to_asset = c.orientation.inverse();
    let (forward, up, right) = (
        to_asset * Vec3::NEG_Z,
        to_asset * Vec3::Y,
        to_asset * Vec3::X,
    );

    // -------------------------------------------------------------- signals
    let mut signals = Signals {
        speed,
        pace,
        turn: s.turn,
        look: input.look.map(|p| inverse.transform_point3(p)),
        named: input.signals.clone(),
        ..Default::default()
    };
    if input.grounded {
        let span = 0.35 * k;
        let mut at = |p: Vec3| {
            ground
                .probe(p + Vec3::Y * span * 2., span * 4.)
                .map(|(h, _)| h.y)
        };
        let base = input.base;
        if let (Some(f), Some(b)) = (at(base + forward_w * span), at(base - forward_w * span)) {
            signals.slope = (f - b).atan2(2. * span);
        }
        if let (Some(l), Some(r)) = (at(base - right_w * span), at(base + right_w * span)) {
            signals.bank = (l - r).atan2(2. * span);
        }
    }

    let mut behaviors = std::mem::take(&mut s.behaviors);
    let mut run = |stage: Stage, locals: &mut [Mat4; MAX_BONES]| {
        for (pi, part) in c.parts.iter().enumerate() {
            for (bi, b) in part.behaviors.iter().enumerate() {
                if b.stage() != stage {
                    continue;
                }
                let mut ctx = Context {
                    rig,
                    locals,
                    world,
                    bones: &part.bones,
                    side: part.side,
                    dt,
                    signals: &signals,
                    forward,
                    up,
                    right,
                };
                b.apply(&mut ctx, behaviors[pi][bi].as_mut());
            }
        }
    };
    run(Stage::Posture, &mut locals);

    // -------------------------------------------------------------- supports
    let mut events = Vec::new();
    let mut limited = 0u32;
    let mut targets: Vec<Target> = Vec::new();
    let mut lower = 0f32;
    let globals = crate::avatar_ik::globals(rig, &locals);
    let standing: f32 = (0..n)
        .filter(|&g| c.gaits[g].speed == 0.)
        .map(|g| weights[g])
        .sum();
    let dominant = (0..n)
        .filter(|&g| c.gaits[g].speed > 0.)
        .max_by(|&a, &b| weights[a].total_cmp(&weights[b]))
        .filter(|&g| weights[g] > 0.);
    for (slot, &pi) in supports.iter().enumerate() {
        let part = &c.parts[pi];
        let limb = part.limb.as_ref().unwrap();
        let busy = s
            .feet
            .iter()
            .enumerate()
            .any(|(i, f)| i != slot && f.shuffle.is_some());
        let foot = &mut s.feet[slot];
        if !input.grounded {
            foot.anchor = None;
            continue;
        }
        // Stance weight over the active gaits; standing gaits without
        // contacts keep every support down.
        let mut weight = 0.;
        for (g, gait) in c.gaits.iter().enumerate() {
            if weights[g] <= 0. {
                continue;
            }
            let phase = if gait.speed > 0. { s.phase } else { 0. };
            weight += weights[g]
                * match gait.contacts.iter().find(|(p, _)| *p == pi) {
                    Some((_, interval)) => stance(*interval, phase),
                    None if gait.speed == 0. => 1.,
                    None => 0.,
                };
        }
        // Gaits asking this limb to stand on its ball (toes).
        let wants_ball: f32 = c
            .gaits
            .iter()
            .enumerate()
            .filter(|(g, _)| weights[*g] > 0.)
            .filter_map(|(g, gait)| {
                let ci = gait.contacts.iter().position(|(p, _)| *p == pi)?;
                gait.ball[ci].then_some(weights[g])
            })
            .sum();
        let tip = limb.chain.bones[2] as usize;
        let tip_m = globals[tip].transform_point3(Vec3::ZERO);
        let tip_w = world.transform_point3(tip_m);
        let animated_normal = world
            .transform_vector3(
                globals[tip].to_scale_rotation_translation().1 * Vec3::from(limb.chain.normal_axis),
            )
            .normalize_or_zero();
        let sole = limb.chain.sole_offset * scale;
        let (reach, step) = (limb.reach * k, limb.step * k);
        let probe = |ground: &mut dyn FnMut(Vec3, f32) -> Option<(Vec3, Vec3)>, p: Vec3| {
            ground(
                Vec3::new(p.x, input.base.y + step + 0.3 * k, p.z),
                2. * step + 0.6 * k,
            )
            .filter(|(_, n)| n.y >= 50f32.to_radians().cos())
        };
        let mut query = |p: Vec3, d: f32| ground.probe(p, d);
        // Standing: a foot left far from where the pose wants it (after a
        // turn in place or a stop) steps there instead of stretching.
        if weight >= 0.5 && standing >= 0.5 {
            if let (None, Some((p, _))) = (foot.shuffle, foot.anchor) {
                let drift = Vec3::new(tip_w.x - p.x, 0., tip_w.z - p.z).length();
                if !busy && drift > 0.12 * k {
                    foot.shuffle = Some((p + Vec3::Y * sole, 0.));
                }
            }
            if let Some((from, t)) = foot.shuffle {
                let t = (t + dt / 0.28).min(1.);
                let goal = probe(&mut query, tip_w).map(|(p, n)| (p + n * sole, p, n));
                let to = goal.map_or(tip_w, |g| g.0);
                let arc = 0.07 * k * (std::f32::consts::PI * t).sin();
                let target = from.lerp(to, smooth(t)) + Vec3::Y * arc;
                targets.push((pi, target, animated_normal, None));
                foot.shuffle = (t < 1.).then_some((from, t));
                foot.on_ball = false;
                foot.lift_heel = 0.;
                if t >= 1. {
                    foot.anchor = goal.map(|g| (g.1, g.2));
                    if let Some((_, p, _)) = goal {
                        events.push(Event {
                            part: part.id.clone(),
                            point: p.to_array(),
                            speed,
                        });
                    }
                } else {
                    foot.anchor = None;
                }
                continue;
            }
        } else {
            foot.shuffle = None;
        }
        if weight >= 0.5 {
            // Planted: hold a world support, revalidated every frame. A limb
            // with toes may stand on its ball: when the gait asks for it, or
            // when the whole sole does not fit (a short ledge).
            let ball_w = limb
                .ball
                .map(|b| world.transform_point3(globals[tip].transform_point3(b)));
            let reference = |on_ball: bool| {
                if on_ball {
                    ball_w.unwrap_or(tip_w)
                } else {
                    tip_w
                }
            };
            let held = foot.anchor.and_then(|(p, _)| {
                let (q, n) = probe(&mut query, p)?;
                let r = reference(foot.on_ball);
                (foot.on_ball == (wants_ball >= 0.5 && ball_w.is_some())
                    && q.distance(p) < 0.04 * k
                    && Vec3::new(r.x - p.x, 0., r.z - p.z).length() < reach)
                    .then_some((p, n))
            });
            let found = match held {
                Some(h) => Some((h, foot.on_ball)),
                None => {
                    // Outline of the supporting sole as it will be placed:
                    // flat on the ground (toes flat when on the ball),
                    // relative to the anchor point.
                    let tip_rot = globals[tip].to_scale_rotation_translation().1;
                    let na = Vec3::from(limb.chain.normal_axis);
                    let up_m = inverse.transform_vector3(Vec3::Y).normalize_or_zero();
                    let level = Quat::from_rotation_arc((tip_rot * na).normalize(), up_m) * tip_rot;
                    let to_tip = globals[tip].inverse();
                    let outline = |toe_only: bool| -> Vec<Vec3> {
                        if limb.sole.is_empty() {
                            let along = forward_w * (limb.footprint[1] * 0.5 * k);
                            let across = right_w * (limb.footprint[0] * 0.5 * k);
                            return vec![along, -along, across, -across];
                        }
                        let origin = if toe_only {
                            limb.ball.unwrap_or(Vec3::ZERO)
                        } else {
                            Vec3::ZERO
                        };
                        limb.sole
                            .iter()
                            .filter(|q| !toe_only || q.toe)
                            .map(|q| {
                                let e = to_tip.transform_point3(
                                    globals[q.bone as usize].transform_point3(q.local),
                                );
                                let w = world.transform_vector3(level * (e - origin));
                                Vec3::new(w.x, 0., w.z)
                            })
                            .collect()
                    };
                    let modes: &[bool] = match (ball_w.is_some(), wants_ball >= 0.5) {
                        (false, _) => &[false],
                        (true, true) => &[true, false],
                        (true, false) => &[false, true],
                    };
                    let mut fallback = None;
                    let mut found = None;
                    'search: for &on_ball in modes {
                        let origin = reference(on_ball);
                        let shape = outline(on_ball);
                        // Foothold search: the supporting sole must rest on
                        // one surface. Nudge the touchdown along the travel
                        // line (off an edge, away from a riser) first.
                        for shift in [
                            0., -0.03, 0.03, -0.06, 0.06, -0.09, 0.09, -0.12, 0.12, -0.16,
                        ] {
                            let at = origin + forward_w * (shift * k);
                            let Some((p, n)) = probe(&mut query, at) else {
                                continue;
                            };
                            if (p.y + sole - tip_w.y).abs() > step {
                                continue;
                            }
                            fallback.get_or_insert(((p, n), on_ball));
                            let flat = shape.iter().all(|o| {
                                probe(&mut query, p + *o).is_some_and(|(q, m)| {
                                    m.dot(n) > 0.9 && n.dot(q - p).abs() < 0.015 * k
                                })
                            });
                            if flat {
                                found = Some(((p, n), on_ball));
                                break 'search;
                            }
                        }
                    }
                    // No clean foothold: stand on the best one; contact
                    // resolution below keeps the sole out of the geometry.
                    found.or(fallback)
                }
            };
            if let Some(((p, _), _)) = found
                && foot.anchor.is_none()
            {
                events.push(Event {
                    part: part.id.clone(),
                    point: p.to_array(),
                    speed,
                });
            }
            foot.anchor = found.map(|f| f.0);
            if let Some(((p, n), on_ball)) = found {
                if on_ball != foot.on_ball {
                    foot.lift_heel = 0.;
                }
                foot.on_ball = on_ball;
                foot.lift = p.y - input.base.y;
                let edge = smooth((weight - 0.5) * 2.);
                let (target, normal, bend) = match (on_ball, limb.ball) {
                    (true, Some(b)) => {
                        // Heel raised about the ball line; toes bent back
                        // flat on the ground.
                        foot.lift_heel += (1. - foot.lift_heel) * (1. - (-dt * 8.).exp());
                        let mut theta = limb.ball_degrees.to_radians() * foot.lift_heel;
                        let na = Vec3::from(limb.chain.normal_axis);
                        let rot = globals[tip].to_scale_rotation_translation().1;
                        let n_m = inverse.transform_vector3(n).normalize_or_zero();
                        let flat_rot = Quat::from_rotation_arc((rot * na).normalize(), n_m) * rot;
                        let bv = flat_rot * b;
                        let ahead = (bv - n_m * n_m.dot(bv)).normalize_or_zero();
                        let axis = n_m.cross(ahead).normalize_or_zero();
                        let p_m = inverse.transform_point3(p);
                        // Lift the heel further while it would cut into what
                        // is behind the ball (the previous slat, a step).
                        let to_tip = globals[tip].inverse();
                        let heel: Vec<Vec3> = limb
                            .sole
                            .iter()
                            .filter(|q| !q.toe)
                            .map(|q| {
                                to_tip.transform_point3(
                                    globals[q.bone as usize].transform_point3(q.local),
                                )
                            })
                            .collect();
                        while theta < 75f32.to_radians() {
                            let raised = Quat::from_axis_angle(axis, theta) * flat_rot;
                            let clear = heel.iter().all(|e| {
                                let w = world.transform_point3(p_m + raised * (*e - b));
                                probe(&mut query, w).is_none_or(|(q, _)| q.y < w.y - 0.003 * k)
                            });
                            if clear {
                                break;
                            }
                            theta += 5f32.to_radians();
                        }
                        let raised = Quat::from_axis_angle(axis, theta) * flat_rot;
                        let ankle = p_m - raised * b;
                        (
                            world.transform_point3(ankle),
                            world.transform_vector3(raised * na).normalize_or_zero(),
                            (axis != Vec3::ZERO).then_some((axis, theta)),
                        )
                    }
                    _ => {
                        foot.lift_heel = 0.;
                        (
                            p + n * sole,
                            animated_normal.lerp(n, edge).normalize_or_zero(),
                            None,
                        )
                    }
                };
                // Lower the pelvis only as much as this leg needs to reach.
                let [a, b, _] = limb.chain.bones.map(|i| {
                    world.transform_point3(globals[i as usize].transform_point3(Vec3::ZERO))
                });
                let length = (a.distance(b) + b.distance(tip_w)) * 0.995;
                let reach_h = Vec3::new(target.x - a.x, 0., target.z - a.z)
                    .length()
                    .min(length);
                let drop = (a.y - target.y) - (length * length - reach_h * reach_h).sqrt();
                // A committed foot must reach its ground: lower fully.
                lower = lower.min(-drop.clamp(0., step) * edge.max(0.85));
                targets.push((pi, target, normal, bend));
            }
        } else {
            foot.anchor = None;
            // Swinging: predict the touchdown, lift over what is below.
            let Some(g) = dominant else { continue };
            let gait = &c.gaits[g];
            let Some(ci) = gait.contacts.iter().position(|(p, _)| *p == pi) else {
                continue;
            };
            let [start, end] = gait.contacts[ci].1;
            let remaining = (start - s.phase).rem_euclid(1.);
            let swing = 1. - (end - start).rem_euclid(1.);
            let u = if swing > 0. {
                1. - remaining / swing
            } else {
                1.
            };
            if s.rate > 0.0001 {
                let seconds = remaining / s.rate;
                let sample = gait.tracks[ci]
                    [((start * TRACK_SAMPLES as f32).round() as usize) % TRACK_SAMPLES];
                let landing = world.transform_point3(sample) + flat * seconds;
                if let Some((p, _)) = probe(&mut query, landing) {
                    let land = p.y - input.base.y;
                    foot.land = if land.abs() <= step { land } else { foot.land };
                }
            }
            let offset = foot.lift + (foot.land - foot.lift) * smooth(u);
            let mut target = tip_w + Vec3::Y * offset;
            // Clear what is under the heel and the toes (step edges, stones).
            let toe = forward_w * (limb.footprint[1] * 0.7 * k);
            let arc = limb.clearance * k * ((1. - u).min(u) * 2.).sqrt();
            for o in [Vec3::ZERO, toe, toe * 0.5] {
                if let Some((p, _)) = probe(&mut query, target + o) {
                    target.y = target.y.max(p.y + sole + arc);
                }
            }
            if target.distance(tip_w) > 0.0005 {
                targets.push((pi, target, animated_normal, None));
            }
        }
    }

    // -------------------------------------------------------------- pelvis
    // Drop quickly to reach a lower support, rise gently.
    let rate = if lower < s.pelvis { 30. } else { 10. };
    s.pelvis += (lower - s.pelvis) * (1. - (-dt * rate).exp());
    if s.pelvis.abs() > 0.00001 {
        let shift = up * (s.pelvis / scale);
        let root = c.root as usize;
        locals[root] = Mat4::from_translation(shift) * locals[root];
    }

    // -------------------------------------------------------------- IK
    for (pi, target, normal, bend) in targets {
        let limb = c.parts[pi].limb.as_ref().unwrap();
        let g = crate::avatar_ik::globals(rig, &locals);
        let tip = g[limb.chain.bones[2] as usize].transform_point3(Vec3::ZERO);
        let mut goal = inverse.transform_point3(target);
        let delta = goal - tip;
        if delta.length() * scale > limb.reach * k {
            limited += 1;
            goal = tip + delta.clamp_length_max(limb.reach * k / scale);
        }
        let n = inverse.transform_vector3(normal).normalize_or_zero();
        if n == Vec3::ZERO || !crate::avatar_ik::solve(rig, &mut locals, &limb.chain, goal, n) {
            limited += 1;
        }
        // Standing on the ball: the toes bend back by the heel lift.
        if let Some((axis, theta)) = bend {
            let g = crate::avatar_ik::globals(rig, &locals);
            let back = Quat::from_axis_angle(axis, -theta);
            for &t in &limb.toes {
                let q = g[t as usize].to_scale_rotation_translation().1;
                crate::avatar_ik::set_global_rotation(rig, &mut locals, t as usize, back * q);
            }
        }
    }

    // -------------------------------------------------------------- contact
    // Final pass against the world: no point of a sole below the ground it
    // is over. A foot that would cut into a step or stone is raised (and the
    // leg re-solved) by the deepest penetration.
    let mut contacts = Vec::new();
    for (slot, &pi) in supports.iter().enumerate() {
        let limb = c.parts[pi].limb.as_ref().unwrap();
        if limb.sole.is_empty() || !input.grounded {
            continue;
        }
        let tip = limb.chain.bones[2] as usize;
        let step = limb.step * k;
        let mut gap = f32::INFINITY;
        for _ in 0..3 {
            let g = crate::avatar_ik::globals(rig, &locals);
            let mut deepest = 0f32;
            gap = f32::INFINITY;
            let on_ball = s.feet[slot].on_ball;
            let mut low = f32::INFINITY;
            for q in &limb.sole {
                let w = world.transform_point3(g[q.bone as usize].transform_point3(q.local));
                let from = Vec3::new(w.x, input.base.y.max(w.y) + step + 0.3 * k, w.z);
                if let Some((hit, _)) = ground.probe(from, from.y - w.y + step + 0.3 * k) {
                    gap = gap.min(w.y - hit.y);
                    if !on_ball || q.toe {
                        low = low.min(w.y - hit.y);
                    }
                    deepest = deepest.max(hit.y - w.y);
                }
            }
            // A planted sole also settles onto its ground when it hovers.
            let planted = s.feet[slot].anchor.is_some();
            let settle = if planted && low.is_finite() && low > 0.003 * k {
                -low.min(0.04 * k)
            } else {
                0.
            };
            if deepest <= 0.002 * k && settle == 0. {
                break;
            }
            let deepest = if deepest > 0.002 * k { deepest } else { settle };
            let end = world.transform_point3(g[tip].transform_point3(Vec3::ZERO));
            let rotation = g[tip].to_scale_rotation_translation().1;
            let normal = rotation * Vec3::from(limb.chain.normal_axis);
            let goal = inverse.transform_point3(end + Vec3::Y * (deepest + 0.001 * k));
            if !crate::avatar_ik::solve(rig, &mut locals, &limb.chain, goal, normal) {
                limited += 1;
                break;
            }
        }
        if gap.is_finite() {
            contacts.push(serde_json::json!({
                "part": c.parts[pi].id,
                "planted": s.feet[slot].anchor.is_some(),
                "on_ball": s.feet[slot].on_ball,
                "gap": gap,
            }));
        }
    }

    run(Stage::Secondary, &mut locals);
    s.behaviors = behaviors;

    Output {
        world,
        locals: locals[..bones].to_vec(),
        events,
        report: serde_json::json!({
            "base": input.base.to_array(),
            "speed": speed,
            "pace": pace,
            "phase": s.phase,
            "heading_degrees": s.heading.to_degrees(),
            "turn": s.turn,
            "pelvis": s.pelvis,
            "slope_degrees": signals.slope.to_degrees(),
            "gaits": c.gaits.iter().zip(&weights).filter(|(_, w)| **w > 0.).map(|(g, w)| serde_json::json!({"name": g.name, "weight": w})).collect::<Vec<_>>(),
            "planted": supports.iter().zip(&s.feet).filter(|(_, f)| f.anchor.is_some()).map(|(p, _)| c.parts[*p].id.clone()).collect::<Vec<_>>(),
            "limited": limited,
            "contacts": contacts,
        }),
    }
}
