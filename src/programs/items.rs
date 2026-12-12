//! Items, inventories and structures (version 12). An item is a stackable
//! thing an actor carries in an inventory of stacks; equipping it in a slot
//! makes its source active. Programs consume items as costs (ammunition,
//! reagents), hand them out with the `give` effect (loot, crafting), and
//! place structures with the `build` effect, paid in items.
use super::{Document, Phase, label};
use crate::model::{Result, Scene, invalid};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const MAX_ITEMS: usize = 128;
pub const MAX_INVENTORIES: usize = 64;
pub const MAX_STRUCTURES: usize = 32;
/// Stacks per inventory.
pub const MAX_STACKS: u8 = 64;
pub const MAX_STACK: u32 = 9999;

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct ItemDef {
    pub id: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    /// How many fit in one stack (1..9999).
    #[serde(default = "one")]
    pub stack: u32,
    /// Active while the item is equipped in a slot (a sword, a rifle).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    /// Version 20: mechanics body template of the item lying in the world;
    /// without it the item cannot be dropped.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub world: Option<String>,
}
fn one() -> u32 {
    1
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct ItemCount {
    pub item: String,
    #[serde(default = "one")]
    pub count: u32,
}

/// Initial inventory of an actor.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct InventoryDef {
    pub entity: String,
    /// Stacks it holds (1..64).
    #[serde(default = "sixteen")]
    pub capacity: u8,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub items: Vec<ItemCount>,
    /// Slot → item, equipped from the start (the item must be carried).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub equipped: BTreeMap<String, String>,
}
pub(crate) fn sixteen() -> u8 {
    16
}

/// Something the `build` effect places: a fixed mechanics body.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct StructureDef {
    pub id: String,
    /// A rigid mechanics body template.
    pub template: String,
    /// Items taken from the builder.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cost: Vec<ItemCount>,
    /// Horizontal grid the position snaps to, metres (0 = no snap, ..10).
    #[serde(default = "one_f32")]
    pub grid: f32,
    /// Yaw snap, degrees (0 = free, ..180).
    #[serde(default = "ninety")]
    pub yaw_step_degrees: f32,
}
fn one_f32() -> f32 {
    1.
}
fn ninety() -> f32 {
    90.
}

/// Items a program takes from its caster in a phase, all or nothing with
/// its bar costs.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct ItemCost {
    #[serde(default)]
    pub phase: Phase,
    pub item: String,
    #[serde(default = "one")]
    pub count: u32,
}

pub(super) fn uses(d: &Document) -> bool {
    !d.items.is_empty()
        || !d.inventories.is_empty()
        || !d.structures.is_empty()
        || d.programs.iter().any(|p| !p.consumes.is_empty())
}

pub(super) fn validate(d: &Document, scene: &Scene) -> Result<()> {
    if d.items.len() > MAX_ITEMS
        || d.inventories.len() > MAX_INVENTORIES
        || d.structures.len() > MAX_STRUCTURES
    {
        return Err(invalid(
            "Programs: items<=128, inventories<=64, structures<=32",
        ));
    }
    let item = |id: &str| d.items.iter().find(|i| i.id == id);
    let counts = |c: &[ItemCount]| {
        c.len() <= 16
            && c.iter()
                .all(|x| item(&x.item).is_some() && (1..=MAX_STACK).contains(&x.count))
    };
    for (n, i) in d.items.iter().enumerate() {
        let ok = label(&i.id)
            && !d.items[..n].iter().any(|j| j.id == i.id)
            && i.tags.len() <= 8
            && i.tags.iter().all(|t| label(t))
            && (1..=MAX_STACK).contains(&i.stack)
            && i.source.as_ref().is_none_or(|s| d.source(s).is_some())
            && i.world.as_ref().is_none_or(|t| {
                scene.mechanics.body_templates.iter().any(|b| b.id == *t)
            });
        if !ok {
            return Err(invalid(format!(
                "Item {}: unique label, tags<=8, stack1..9999, a known source and world body template",
                i.id
            )));
        }
    }
    for (n, v) in d.inventories.iter().enumerate() {
        let mut stacks = 0u32;
        let mut carried: BTreeMap<&str, u32> = BTreeMap::new();
        for c in &v.items {
            *carried.entry(&c.item).or_default() += c.count;
        }
        for (id, count) in &carried {
            stacks += item(id).map_or(u32::MAX / 2, |i| count.div_ceil(i.stack));
        }
        let ok = scene.entities.iter().any(|e| e.id == v.entity)
            && !d.inventories[..n].iter().any(|w| w.entity == v.entity)
            && (1..=MAX_STACKS).contains(&v.capacity)
            && counts(&v.items)
            && stacks <= u32::from(v.capacity)
            && v.equipped.len() <= super::sources::MAX_SLOTS
            && v.equipped.iter().all(|(slot, i)| {
                label(slot)
                    && carried.contains_key(i.as_str())
                    && item(i).is_some_and(|x| x.source.is_some())
            });
        if !ok {
            return Err(invalid(format!(
                "Inventory of {}: one per known entity, capacity1..64 stacks holding its items, counts1..9999, equipped items carried and with a source",
                v.entity
            )));
        }
    }
    for (n, s) in d.structures.iter().enumerate() {
        let rigid = scene
            .mechanics
            .template(&s.template)
            .is_some_and(|t| t.representation == crate::mechanics::Representation::Rigid);
        let ok = label(&s.id)
            && !d.structures[..n].iter().any(|t| t.id == s.id)
            && rigid
            && counts(&s.cost)
            && s.grid.is_finite()
            && (0. ..=10.).contains(&s.grid)
            && s.yaw_step_degrees.is_finite()
            && (0. ..=180.).contains(&s.yaw_step_degrees);
        if !ok {
            return Err(invalid(format!(
                "Structure {}: unique label, a rigid mechanics template, cost of known items (<=16, 1..9999), grid0..10m, yaw step0..180°",
                s.id
            )));
        }
    }
    for p in &d.programs {
        if p.consumes.len() > 8
            || p.consumes
                .iter()
                .any(|c| item(&c.item).is_none() || !(1..=MAX_STACK).contains(&c.count))
        {
            return Err(invalid(format!(
                "Program {}: consumes<=8 known items, counts1..9999",
                p.id
            )));
        }
    }
    Ok(())
}
