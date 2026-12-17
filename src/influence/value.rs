//! Value: a number that is a literal, an attribute read, a context reading or a
//! small expression of them. Evaluated once per emission, outside the stages.
use super::LIMIT;
use crate::model::{Result, invalid};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

const MAX_DEPTH: usize = 8;
const MAX_TERMS: usize = 8;

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Value {
    Literal {
        value: f64,
    },
    /// A reading of the interaction that produced the packet.
    Context {
        name: ContextName,
    },
    /// An intrinsic attribute of a participant (profile attributes plus holder overrides).
    Attribute {
        name: String,
        #[serde(default)]
        of: Participant,
        /// Used when the participant has no such attribute.
        #[serde(default)]
        default: f64,
    },
    /// A value of the parameter set the granting source injects (programs;
    /// `default` elsewhere or when the source has none).
    Param {
        name: String,
        #[serde(default)]
        default: f64,
    },
    Product {
        terms: Vec<Value>,
    },
    Sum {
        terms: Vec<Value>,
    },
    Power {
        base: Box<Value>,
        exponent: f64,
    },
    Clamp {
        value: Box<Value>,
        min: f64,
        max: f64,
    },
    /// Programs version 6: piecewise-linear curve of `input` through `points`
    /// (`[x, y]`, x increasing, 2..16), flat beyond the ends.
    Curve {
        input: Box<Value>,
        points: Vec<[f64; 2]>,
    },
    /// Programs version 6: uniform in `min..max` from the execution's random
    /// stream (the midpoint outside programs).
    Random {
        min: f64,
        max: f64,
    },
    /// Programs version 6: `then` with probability `chance` (clamped 0..1)
    /// from the execution's random stream, else `otherwise` (a critical hit).
    Chance {
        chance: Box<Value>,
        then: Box<Value>,
        otherwise: Box<Value>,
    },
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ContextName {
    /// Mass of the causer body, kg (0 when the causer is not a body).
    Mass,
    /// Relative speed of the contact, m/s (0 without a contact).
    RelativeSpeed,
    /// ½ m v², joules.
    KineticEnergy,
    /// Charge fraction of a held activation, 0..1 (programs; 0 elsewhere).
    Charge,
    /// Magnitude carried into a program stage: impact speed, event value or a
    /// chain's remaining factor (0 elsewhere).
    Magnitude,
    /// Units applied by the previous stage of a program (life steal; 0 elsewhere).
    Previous,
    /// Programs version 6: metres from the caster to the target (0 elsewhere).
    CasterDistance,
    /// Programs version 6: metres from the delivery point (an explosion's
    /// centre) to the target (0 elsewhere).
    PointDistance,
    /// Programs version 6: where on the target's height the delivery point is,
    /// 0 at the feet and 1 at the top (a headshot zone; 0.5 elsewhere).
    HitHeight,
    /// Programs version 24: degrees between where the target faces and where
    /// the caster stands, 0 (in front of it) to 180 (behind it); 0 elsewhere
    /// or when the target faces nowhere.
    FacingAngle,
    /// Programs version 24: the target's vitality as a share of its maximum,
    /// 0..1 (1 elsewhere or without vitality).
    TargetHealth,
    /// Programs version 24: the caster's vitality share, 0..1.
    CasterHealth,
    /// Programs version 24: the caster's speed, m/s (0 elsewhere).
    CasterSpeed,
    /// Programs version 27: the share of a penetrating ray's power left when
    /// it reached the target, 0..1 (1 for the first hit and elsewhere).
    Penetration,
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Participant {
    /// The holder whose emitter fired.
    #[default]
    Causer,
    Instigator,
    Target,
}

/// What a value can read while an emitter fires.
pub struct EmitContext<'a> {
    pub mass: Option<f32>,
    pub relative_speed: Option<f32>,
    pub causer: Option<&'a BTreeMap<String, f64>>,
    pub instigator: Option<&'a BTreeMap<String, f64>>,
    pub target: Option<&'a BTreeMap<String, f64>>,
    /// Program context (charge, magnitude, previous); zero outside programs.
    pub program: [f64; 3],
    /// Parameter set of the source that granted the program.
    pub params: Option<&'a BTreeMap<String, f64>>,
    /// Programs: caster distance, point distance, hit height, facing angle,
    /// target health, caster health, caster speed and penetration (see
    /// `ContextName`).
    pub geometry: Geometry,
    /// Programs: the execution's random stream.
    pub rng: Option<&'a std::cell::Cell<u64>>,
}

/// Readings of a program delivery, in `ContextName` order from caster distance.
pub type Geometry = [f64; 8];
/// The readings when there is no delivery (outside programs).
pub const NO_GEOMETRY: Geometry = [0., 0., 0.5, 0., 1., 1., 0., 1.];

/// Whether a serialized document reads the version-27 penetration share.
pub fn json_uses_penetration(v: &serde_json::Value) -> bool {
    match v {
        serde_json::Value::Object(m) => {
            (m.get("kind").and_then(|k| k.as_str()) == Some("context")
                && m.get("name").and_then(|k| k.as_str()) == Some("penetration"))
                || m.values().any(json_uses_penetration)
        }
        serde_json::Value::Array(a) => a.iter().any(json_uses_penetration),
        _ => false,
    }
}

/// Whether a serialized document holds a version-24 reading anywhere.
pub fn json_uses_state(v: &serde_json::Value) -> bool {
    match v {
        serde_json::Value::Object(m) => {
            (m.get("kind").and_then(|k| k.as_str()) == Some("context")
                && matches!(
                    m.get("name").and_then(|k| k.as_str()),
                    Some("facing_angle" | "target_health" | "caster_health" | "caster_speed")
                ))
                || m.values().any(json_uses_state)
        }
        serde_json::Value::Array(a) => a.iter().any(json_uses_state),
        _ => false,
    }
}

/// Whether a serialized document holds a version-6 value anywhere.
pub fn json_uses_rich(v: &serde_json::Value) -> bool {
    match v {
        serde_json::Value::Object(m) => {
            let kind = m.get("kind").and_then(|k| k.as_str());
            let name = m.get("name").and_then(|k| k.as_str());
            matches!(kind, Some("curve" | "random" | "chance"))
                || (kind == Some("context")
                    && matches!(
                        name,
                        Some("caster_distance" | "point_distance" | "hit_height")
                    ))
                || m.values().any(json_uses_rich)
                || json_uses_state(v)
                || json_uses_penetration(v)
        }
        serde_json::Value::Array(a) => a.iter().any(json_uses_rich),
        _ => false,
    }
}

/// Next number in 0..1 from a splitmix64 stream.
pub fn next_unit(state: &std::cell::Cell<u64>) -> f64 {
    let s = state.get().wrapping_add(0x9e37_79b9_7f4a_7c15);
    state.set(s);
    let mut z = s;
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^= z >> 31;
    (z >> 11) as f64 / (1u64 << 53) as f64
}

impl Value {
    /// Whether it uses anything of programs version 6.
    pub fn is_rich(&self) -> bool {
        match self {
            Self::Curve { .. } | Self::Random { .. } | Self::Chance { .. } => true,
            Self::Context { name } => matches!(
                name,
                ContextName::CasterDistance | ContextName::PointDistance | ContextName::HitHeight
            ),
            Self::Product { terms } | Self::Sum { terms } => terms.iter().any(Self::is_rich),
            Self::Power { base: v, .. } | Self::Clamp { value: v, .. } => v.is_rich(),
            _ => false,
        }
    }
}

/// Round to the nearest unit and saturate to 0..LIMIT.
pub fn units(v: f64) -> i64 {
    if !v.is_finite() || v <= 0. {
        0
    } else {
        v.round().min(LIMIT as f64) as i64
    }
}

impl Value {
    pub fn validate(&self, depth: usize) -> Result<()> {
        if depth > MAX_DEPTH {
            return Err(invalid("Value nesting exceeds 8"));
        }
        let ok = match self {
            Self::Literal { value } => value.is_finite() && value.abs() <= 1e15,
            Self::Context { .. } => true,
            Self::Attribute { name, default, .. } | Self::Param { name, default } => {
                !name.is_empty() && name.len() <= 80 && default.is_finite()
            }
            Self::Product { terms } | Self::Sum { terms } => {
                if terms.is_empty() || terms.len() > MAX_TERMS {
                    false
                } else {
                    for t in terms {
                        t.validate(depth + 1)?;
                    }
                    true
                }
            }
            Self::Power { base, exponent } => {
                base.validate(depth + 1)?;
                exponent.is_finite() && exponent.abs() <= 8.
            }
            Self::Clamp { value, min, max } => {
                value.validate(depth + 1)?;
                min.is_finite() && max.is_finite() && min <= max
            }
            Self::Curve { input, points } => {
                input.validate(depth + 1)?;
                (2..=16).contains(&points.len())
                    && points
                        .iter()
                        .all(|p| p[0].is_finite() && p[1].is_finite() && p[1].abs() <= 1e15)
                    && points.windows(2).all(|w| w[0][0] < w[1][0])
            }
            Self::Random { min, max } => {
                min.is_finite() && max.is_finite() && min <= max && max.abs() <= 1e15
            }
            Self::Chance {
                chance,
                then,
                otherwise,
            } => {
                chance.validate(depth + 1)?;
                then.validate(depth + 1)?;
                otherwise.validate(depth + 1)?;
                true
            }
        };
        if ok {
            Ok(())
        } else {
            Err(invalid(
                "Value: finite literals, 1..8 terms, |exponent|<=8, min<=max, curves of 2..16 points with increasing x",
            ))
        }
    }
    pub fn eval(&self, cx: &EmitContext<'_>) -> f64 {
        let v = match self {
            Self::Literal { value } => *value,
            Self::Context { name } => {
                let m = f64::from(cx.mass.unwrap_or(0.));
                let s = f64::from(cx.relative_speed.unwrap_or(0.));
                match name {
                    ContextName::Mass => m,
                    ContextName::RelativeSpeed => s,
                    ContextName::KineticEnergy => 0.5 * m * s * s,
                    ContextName::Charge => cx.program[0],
                    ContextName::Magnitude => cx.program[1],
                    ContextName::Previous => cx.program[2],
                    ContextName::CasterDistance => cx.geometry[0],
                    ContextName::PointDistance => cx.geometry[1],
                    ContextName::HitHeight => cx.geometry[2],
                    ContextName::FacingAngle => cx.geometry[3],
                    ContextName::TargetHealth => cx.geometry[4],
                    ContextName::CasterHealth => cx.geometry[5],
                    ContextName::CasterSpeed => cx.geometry[6],
                    ContextName::Penetration => cx.geometry[7],
                }
            }
            Self::Attribute { name, of, default } => {
                let map = match of {
                    Participant::Causer => cx.causer,
                    Participant::Instigator => cx.instigator,
                    Participant::Target => cx.target,
                };
                map.and_then(|m| m.get(name)).copied().unwrap_or(*default)
            }
            Self::Param { name, default } => cx
                .params
                .and_then(|m| m.get(name))
                .copied()
                .unwrap_or(*default),
            Self::Product { terms } => terms.iter().map(|t| t.eval(cx)).product(),
            Self::Sum { terms } => terms.iter().map(|t| t.eval(cx)).sum(),
            Self::Power { base, exponent } => base.eval(cx).powf(*exponent),
            Self::Clamp { value, min, max } => value.eval(cx).clamp(*min, *max),
            Self::Curve { input, points } => {
                let x = input.eval(cx);
                let first = points[0];
                let last = points[points.len() - 1];
                if x <= first[0] {
                    first[1]
                } else if x >= last[0] {
                    last[1]
                } else {
                    points
                        .windows(2)
                        .find(|w| x <= w[1][0])
                        .map_or(last[1], |w| {
                            let t = (x - w[0][0]) / (w[1][0] - w[0][0]);
                            w[0][1] + (w[1][1] - w[0][1]) * t
                        })
                }
            }
            Self::Random { min, max } => match cx.rng {
                Some(r) => min + (max - min) * next_unit(r),
                None => (min + max) * 0.5,
            },
            Self::Chance {
                chance,
                then,
                otherwise,
            } => {
                let p = chance.eval(cx).clamp(0., 1.);
                let hit = cx.rng.is_some_and(|r| next_unit(r) < p);
                if hit {
                    then.eval(cx)
                } else {
                    otherwise.eval(cx)
                }
            }
        };
        if v.is_finite() { v } else { 0. }
    }
}
