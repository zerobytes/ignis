//! Contact is authored on the emitting entity. A reader can query the current
//! motion without knowing which other systems also consume the same component.
use crate::{
    components::ComponentKind,
    model::{Entity, Result, Scene, invalid},
};
use glam::Vec3;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const NAME: &str = "contact_force";

#[derive(Debug, Clone, Copy, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Emitter {
    pub enabled: bool,
    /// When omitted, follow force participation for existing projects.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub collides: Option<bool>,
    #[serde(default = "unit")]
    pub strength: f32,
}
fn unit() -> f32 {
    1.
}
impl Default for Emitter {
    fn default() -> Self {
        Self {
            enabled: false,
            collides: None,
            strength: 1.,
        }
    }
}
impl Emitter {
    pub fn active(self) -> bool {
        self.enabled && self.strength > 0.
    }
    pub fn collides(self) -> bool {
        self.collides.unwrap_or_else(|| self.active())
    }
    pub fn read(state: &crate::components::State, entity: &Entity) -> Self {
        state
            .get(entity, NAME)
            .and_then(|v| Self::deserialize(v).ok())
            .unwrap_or_default()
    }
    pub fn sample(self, position: Vec3, velocity: Vec3) -> Option<Sample> {
        self.active().then_some(Sample {
            position,
            velocity,
            strength: self.strength,
        })
    }
}

pub(crate) struct Kind;
impl ComponentKind for Kind {
    fn validate(&self, v: &Value, _: &Entity, _: &Scene) -> Result<()> {
        let emitter = Emitter::deserialize(v).map_err(|e| invalid(e.to_string()))?;
        if !(0.0..=4.0).contains(&emitter.strength) {
            return Err(invalid("Contact force strength must be in 0..4"));
        }
        Ok(())
    }
    fn schema(&self) -> Value {
        serde_json::to_value(schemars::schema_for!(Emitter)).unwrap()
    }
    fn description(&self) -> &str {
        "Emit pressure and optionally expose a solid boundary independently. Strength is a dimensionless multiplier (0..4)."
    }
}

/// Metres and metres per second in the current physics frame. A stationary
/// emitter can still exert pressure. Direction follows the actual velocity.
#[derive(Clone, Copy, Debug)]
pub struct Sample {
    pub position: Vec3,
    pub velocity: Vec3,
    pub strength: f32,
}
impl Sample {
    pub fn direction(self) -> Vec3 {
        self.velocity.normalize_or_zero()
    }
}

/// A piece of an emitting body relative to its centre, in world axes.
#[derive(Clone, Copy)]
pub enum Shape {
    Box { half: Vec3 },
    Capsule { a: Vec3, b: Vec3, radius: f32 },
}
