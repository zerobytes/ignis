//! Fields (version 10): tagged areas of the world (fire, water, smoke, oil,
//! grass) that apply a status to whoever stands in them and react to each
//! other by rules (fire spreads into grass, water puts fire out). Programs
//! create them with the `field` effect; scenes place them.
use super::{Document, label};
use crate::model::{Result, Scene, invalid};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

pub const MAX_FIELDS: usize = 32;
pub const MAX_RULES: usize = 32;
pub const MAX_PLACED: usize = 128;
/// Live fields at once in a scene; creations past it are dropped and counted.
pub const MAX_LIVE: usize = 256;

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct FieldDef {
    pub id: String,
    /// What it is ("fogo", "agua", "fumaca", "grama"); rules and media match these.
    #[serde(default)]
    pub tags: Vec<String>,
    /// Radius of the upright cylinder, metres (0.2..50).
    pub radius: f32,
    /// Height of the cylinder above its centre's ground, metres (0.1..50).
    #[serde(default = "two")]
    pub height: f32,
    /// Lifetime in ticks; 0 lasts until a rule removes it.
    #[serde(default)]
    pub ticks: u32,
    /// Applied (refreshed) to every actor inside, every `every_ticks`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
    #[serde(default = "every")]
    pub every_ticks: u32,
    /// Drawn as a flat disc of this colour.
    #[serde(default = "grey")]
    pub color: [f32; 3],
    /// Version 19: NPC sight does not cross it (smoke, fog, a dust cloud).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub blocks_vision: bool,
}
fn two() -> f32 {
    2.
}
fn every() -> u32 {
    15
}
fn grey() -> [f32; 3] {
    [0.5, 0.5, 0.5]
}

/// What happens when a field tagged `a` overlaps a field (or a mechanics
/// medium) tagged `b` for `after_ticks`.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct FieldRule {
    pub a: String,
    pub b: String,
    #[serde(default)]
    pub after_ticks: u32,
    /// `a` goes out (water puts fire out).
    #[serde(default)]
    pub remove_a: bool,
    /// `b` goes out (fields only).
    #[serde(default)]
    pub remove_b: bool,
    /// `b` turns into this field, at its place (fire spreading into grass).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub b_becomes: Option<String>,
    /// A new field appears between them (steam from fire and water).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub create: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct PlacedField {
    pub field: String,
    pub position: [f32; 3],
}

pub(super) fn uses(d: &Document) -> bool {
    !d.fields.is_empty() || !d.field_rules.is_empty() || !d.placed_fields.is_empty()
}

pub(super) fn validate(d: &Document, scene: &Scene) -> Result<()> {
    if d.fields.len() > MAX_FIELDS
        || d.field_rules.len() > MAX_RULES
        || d.placed_fields.len() > MAX_PLACED
    {
        return Err(invalid(
            "Programs: fields<=32, field rules<=32, placed fields<=128",
        ));
    }
    let known = |id: &str| d.fields.iter().any(|f| f.id == id);
    let tags = |t: &[String]| t.len() <= 8 && t.iter().all(|x| label(x));
    for (i, f) in d.fields.iter().enumerate() {
        let ok = label(&f.id)
            && !d.fields[..i].iter().any(|g| g.id == f.id)
            && tags(&f.tags)
            && f.radius.is_finite()
            && (0.2..=50.).contains(&f.radius)
            && f.height.is_finite()
            && (0.1..=50.).contains(&f.height)
            && f.ticks <= 3_600_000
            && (1..=3600).contains(&f.every_ticks)
            && f.status.as_ref().is_none_or(|s| d.status(s).is_some())
            && f.color
                .iter()
                .all(|c| c.is_finite() && (0. ..=1.).contains(c));
        if !ok {
            return Err(invalid(format!(
                "Field {}: unique label, tags<=8, radius0.2..50m, height0.1..50m, ticks<=3600000, every1..3600 ticks, a known status, colour0..1",
                f.id
            )));
        }
    }
    for r in &d.field_rules {
        let ok = label(&r.a)
            && label(&r.b)
            && r.after_ticks <= 36_000
            && r.b_becomes.as_ref().is_none_or(|f| known(f))
            && r.create.as_ref().is_none_or(|f| known(f))
            && (r.remove_a || r.remove_b || r.b_becomes.is_some() || r.create.is_some())
            && !(r.remove_b && r.b_becomes.is_some());
        if !ok {
            return Err(invalid(format!(
                "Field rule {}+{}: tags, after<=36000 ticks, known fields, at least one outcome, not both remove_b and b_becomes",
                r.a, r.b
            )));
        }
    }
    for p in &d.placed_fields {
        if !known(&p.field) || !p.position.iter().all(|v| v.is_finite() && v.abs() <= 1e5) {
            return Err(invalid(format!(
                "Placed field {}: known field, finite position",
                p.field
            )));
        }
    }
    let _ = scene;
    Ok(())
}
