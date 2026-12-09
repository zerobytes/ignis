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
        };
        if ok {
            Ok(())
        } else {
            Err(invalid(
                "Value: finite literals, 1..8 terms, |exponent|<=8, min<=max",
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
        };
        if v.is_finite() { v } else { 0. }
    }
}
