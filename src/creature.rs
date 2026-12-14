//! Creatures: semantic body plans bound to any rig, parameterized part
//! behaviours and an environment-reactive presentation pipeline.
//!
//! Nothing here knows "human". A body plan is a graph of named parts of
//! registered kinds (spine, limb, tail, wing...). A binding maps each part to
//! bones of a concrete rig; rig bone names live only in that binding. The same
//! part kinds and behaviours serve humanoids, quadrupeds and anything else.
//! The pipeline is presentation only: it reads physical state and the ground,
//! never moves a body and never feeds simulation.
pub mod behaviors;
pub mod gltf;
pub mod groom;
pub mod proportions;
pub mod registry;
pub mod runtime;

use crate::meshes::{Asset, MAX_BONES, Rig};
use crate::model::{Result, invalid};
use glam::{Mat4, Quat, Vec3};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, sync::Arc};

pub const VERSION: u16 = 1;
pub const SCENE_VERSION: u32 = 145;
pub const MAX_PARTS: usize = 64;
pub const MAX_GAITS: usize = 8;
pub const MAX_BEHAVIORS: usize = 8;
pub const MAX_BYTES: usize = 256 * 1024;

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Side {
    #[default]
    Center,
    Left,
    Right,
}

/// A registered behaviour attached to a part, with its own parameters.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Behavior {
    pub kind: String,
    #[serde(default)]
    pub params: serde_json::Value,
}

/// One semantic part. `bones` is the binding: rig bones ordered from the part's
/// base to its tip, each a descendant of the previous one.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Part {
    pub id: String,
    /// Registered part kind: spine, pelvis, neck, head, jaw, limb, digits,
    /// tail, wing, ear, appendage, or a kind a game registers.
    pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent: Option<String>,
    #[serde(default)]
    pub side: Side,
    pub bones: Vec<String>,
    /// Kind parameters (for a limb: role, footprint, pole...).
    #[serde(default)]
    pub params: serde_json::Value,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub behaviors: Vec<Behavior>,
}

/// When a support part touches the ground inside a gait cycle.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Contact {
    pub part: String,
    /// Normalized cycle interval; start > end wraps through zero. [0, 1] is
    /// a full-cycle support (standing).
    pub stance: [f32; 2],
    /// What touches the ground: the whole sole, or only the ball and toes
    /// (heel raised, toes bent flat).
    #[serde(default, skip_serializing_if = "Support::is_sole")]
    pub support: Support,
}
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Support {
    #[default]
    Sole,
    Ball,
}
impl Support {
    pub fn is_sole(&self) -> bool {
        *self == Self::Sole
    }
}

/// An in-place cycle used at a natural speed. Gaits are sorted by speed and
/// blended by the actor's real speed with a shared, distance-driven phase.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Gait {
    pub name: String,
    pub clip: String,
    /// Natural speed in metres per second for a creature of `reference_height`.
    /// Zero is a standing gait, played on its own clock.
    pub speed: f32,
    /// Distance per full cycle in metres at `reference_height`.
    #[serde(default)]
    pub stride: f32,
    #[serde(default)]
    pub contacts: Vec<Contact>,
    /// Only used while the actor moves in this mode (walk, sneak, run).
    /// Gaits of the current mode replace the gaits without one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode: Option<crate::model::MovementMode>,
}

/// How the body turns toward its travel direction.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Turning {
    pub rate_degrees: f32,
    /// Lean into a curve, at full turn rate and the fastest gait.
    pub lean_degrees: f32,
    /// Below this speed the body keeps its heading.
    pub min_speed: f32,
}
impl Default for Turning {
    fn default() -> Self {
        Self {
            rate_degrees: 540.,
            lean_degrees: 6.,
            min_speed: 0.15,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Document {
    pub version: u16,
    pub id: String,
    /// Mesh asset with the rig and clips.
    pub asset: String,
    /// Calibrates the rig to the engine's -Z forward / +Y up.
    #[serde(default = "identity")]
    pub orientation: [f32; 4],
    /// Height (metres) the gait speeds and strides were authored for. The
    /// actor's real height scales them.
    pub reference_height: f32,
    pub parts: Vec<Part>,
    pub gaits: Vec<Gait>,
    #[serde(default)]
    pub turning: Turning,
    /// Rigid assets that follow a bone (eyes, horns, gear). Their geometry is
    /// in that bone's space.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub attachments: Vec<Attachment>,
}
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Attachment {
    pub asset: String,
    pub bone: String,
}
fn identity() -> [f32; 4] {
    [0., 0., 0., 1.]
}

pub(crate) fn label(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 64
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'))
}
pub(crate) fn bounded(v: f32, min: f32, max: f32) -> bool {
    v.is_finite() && (min..=max).contains(&v)
}

/// Rig queries shared by validation, compilation and the MCP rig summary.
pub struct RigView<'a> {
    pub rig: &'a Rig,
    pub rest: [Mat4; MAX_BONES],
}
impl<'a> RigView<'a> {
    pub fn new(rig: &'a Rig) -> Self {
        Self {
            rig,
            rest: rig.bind_globals(),
        }
    }
    pub fn index(&self, name: &str) -> Result<u8> {
        self.rig
            .bones
            .iter()
            .position(|b| b.name == name)
            .map(|i| i as u8)
            .ok_or_else(|| invalid(format!("Unknown rig bone {name}")))
    }
    pub fn descends(&self, child: u8, ancestor: u8) -> bool {
        let mut cursor = self.rig.bones[child as usize].parent;
        for _ in 0..MAX_BONES {
            match cursor {
                Some(p) if p == ancestor => return true,
                Some(p) => cursor = self.rig.bones[p as usize].parent,
                None => return false,
            }
        }
        false
    }
    pub fn position(&self, bone: u8) -> Vec3 {
        self.rest[bone as usize].transform_point3(Vec3::ZERO)
    }
}

/// A part after binding: bone indices and compiled kind/behaviours.
pub struct CompiledPart {
    pub id: String,
    pub kind: String,
    pub parent: Option<usize>,
    pub side: Side,
    pub bones: Vec<u8>,
    pub limb: Option<registry::Limb>,
    pub behaviors: Vec<Arc<dyn registry::BehaviorOp>>,
}
pub struct CompiledGait {
    pub name: String,
    pub clip: usize,
    pub speed: f32,
    pub stride: f32,
    /// (part index, stance interval).
    pub contacts: Vec<(usize, [f32; 2])>,
    /// Ball support per contact.
    pub ball: Vec<bool>,
    pub mode: Option<crate::model::MovementMode>,
    /// Model-space effector position per contact, sampled over the cycle.
    pub tracks: Vec<Vec<Vec3>>,
}
/// Everything the pipeline needs, resolved once per document and asset.
pub struct Compiled {
    pub document: Document,
    pub asset: Asset,
    pub parts: Vec<CompiledPart>,
    pub gaits: Vec<CompiledGait>,
    pub orientation: Quat,
    /// Lowest rest vertex: the sole plane in asset space.
    pub floor: f32,
    pub height: f32,
    pub root: u8,
    /// (asset id, bone index).
    pub attachments: Vec<(String, u8)>,
}
pub const TRACK_SAMPLES: usize = 32;

impl Document {
    pub fn validate(&self, assets: &[Asset]) -> Result<()> {
        self.compile(assets).map(|_| ())
    }
    pub fn compile(&self, assets: &[Asset]) -> Result<Compiled> {
        if self.version != VERSION || !label(&self.id) {
            return Err(invalid("Creature requires version 1 and a label id"));
        }
        if serde_json::to_vec(self)
            .map_err(|e| invalid(e.to_string()))?
            .len()
            > MAX_BYTES
        {
            return Err(invalid("Creature document exceeds 256 KiB"));
        }
        let asset = assets
            .iter()
            .find(|a| a.id == self.asset)
            .ok_or_else(|| invalid(format!("Creature asset {} not found", self.asset)))?;
        let rig = asset
            .rig
            .as_ref()
            .ok_or_else(|| invalid("Creature asset needs a rig"))?;
        let orientation = Quat::from_array(self.orientation);
        let t = self.turning;
        if !orientation.is_finite()
            || (orientation.length_squared() - 1.).abs() > 0.001
            || !bounded(self.reference_height, 0.01, 1000.)
            || !bounded(t.rate_degrees, 1., 3600.)
            || !bounded(t.lean_degrees, 0., 45.)
            || !bounded(t.min_speed, 0., 10.)
        {
            return Err(invalid(
                "Creature needs a unit orientation, reference height 0.01..1000 m and turning rate 1..3600, lean 0..45, min speed 0..10",
            ));
        }
        if self.parts.is_empty() || self.parts.len() > MAX_PARTS {
            return Err(invalid("Creature needs 1..64 parts"));
        }
        let view = RigView::new(rig);
        let registry = registry::registry();
        let mut ids = BTreeMap::new();
        let mut owner = [None::<usize>; MAX_BONES];
        let mut parts = Vec::with_capacity(self.parts.len());
        for (i, p) in self.parts.iter().enumerate() {
            if !label(&p.id) || ids.insert(p.id.clone(), i).is_some() {
                return Err(invalid(format!("Part id {} must be a unique label", p.id)));
            }
            let parent = match &p.parent {
                // Parents come first, so the graph has no cycle.
                Some(name) => Some(*ids.get(name).filter(|&&j| j < i).ok_or_else(|| {
                    invalid(format!(
                        "Part {}: parent {name} must be listed before it",
                        p.id
                    ))
                })?),
                None => None,
            };
            if p.bones.is_empty() || p.bones.len() > 32 {
                return Err(invalid(format!("Part {} binds 1..32 bones", p.id)));
            }
            let bones = p
                .bones
                .iter()
                .map(|b| view.index(b))
                .collect::<Result<Vec<_>>>()?;
            for w in bones.windows(2) {
                if !view.descends(w[1], w[0]) {
                    return Err(invalid(format!(
                        "Part {}: bone {} does not descend from {}",
                        p.id, rig.bones[w[1] as usize].name, rig.bones[w[0] as usize].name
                    )));
                }
            }
            for &b in &bones {
                if let Some(other) = owner[b as usize].replace(i) {
                    return Err(invalid(format!(
                        "Bone {} is bound to parts {} and {}",
                        rig.bones[b as usize].name, self.parts[other].id, p.id
                    )));
                }
            }
            let kind = registry.part_kind(&p.kind)?;
            let limb = kind.compile(p, &bones, &view, asset)?;
            if p.behaviors.len() > MAX_BEHAVIORS {
                return Err(invalid(format!("Part {}: at most 8 behaviours", p.id)));
            }
            let behaviors = p
                .behaviors
                .iter()
                .map(|b| {
                    registry
                        .behavior_kind(&b.kind)?
                        .compile(&b.params, p, &bones, &view)
                        .map_err(|e| invalid(format!("Part {} behaviour {}: {e}", p.id, b.kind)))
                })
                .collect::<Result<Vec<_>>>()?;
            parts.push(CompiledPart {
                id: p.id.clone(),
                kind: p.kind.clone(),
                parent,
                side: p.side,
                bones,
                limb,
                behaviors,
            });
        }
        drop(registry);
        if self.gaits.is_empty() || self.gaits.len() > MAX_GAITS {
            return Err(invalid("Creature needs 1..8 gaits"));
        }
        let mut gaits = Vec::with_capacity(self.gaits.len());
        let mut names = std::collections::BTreeSet::new();
        for (i, g) in self.gaits.iter().enumerate() {
            let clip = asset
                .clips
                .iter()
                .position(|c| c.id == g.clip)
                .ok_or_else(|| invalid(format!("Gait {}: clip {} not in asset", g.name, g.clip)))?;
            if !label(&g.name)
                || !names.insert(&g.name)
                || !bounded(g.speed, 0., 100.)
                || (g.speed > 0. && !bounded(g.stride, 0.01, 100.))
                || (i == 0 && g.speed != 0.)
                || self.gaits[..i]
                    .iter()
                    .rev()
                    .find(|o| o.mode == g.mode)
                    .is_some_and(|o| g.speed <= o.speed)
                || g.contacts.len() > registry::MAX_SUPPORTS
            {
                return Err(invalid(format!(
                    "Gait {}: unique label, first gait standing (speed 0), speeds ascending within a mode 0..100 m/s, moving gaits need stride 0.01..100 m",
                    g.name
                )));
            }
            let mut contacts = Vec::with_capacity(g.contacts.len());
            let mut ball = Vec::with_capacity(g.contacts.len());
            for c in &g.contacts {
                let part = *ids
                    .get(&c.part)
                    .ok_or_else(|| invalid(format!("Gait {}: unknown part {}", g.name, c.part)))?;
                let supports = parts[part].limb.as_ref().is_some_and(|l| l.support);
                if !supports
                    || c.stance.iter().any(|v| !bounded(*v, 0., 1.))
                    || c.stance[0] == c.stance[1]
                    || contacts.iter().any(|(p, _)| *p == part)
                {
                    return Err(invalid(format!(
                        "Gait {}: contact {} needs a support limb, once, with stance start != end in 0..1",
                        g.name, c.part
                    )));
                }
                if c.support == Support::Ball
                    && parts[part].limb.as_ref().is_none_or(|l| l.ball.is_none())
                {
                    return Err(invalid(format!(
                        "Gait {}: ball support on {} needs toes bound on that limb",
                        g.name, c.part
                    )));
                }
                contacts.push((part, c.stance));
                ball.push(c.support == Support::Ball);
            }
            gaits.push(CompiledGait {
                name: g.name.clone(),
                clip,
                speed: g.speed,
                stride: g.stride,
                contacts,
                ball,
                mode: g.mode,
                tracks: vec![],
            });
        }
        let positions = &asset.geometry.positions;
        let floor = positions.iter().map(|p| p[1]).fold(f32::INFINITY, f32::min);
        let height = positions
            .iter()
            .map(|p| p[1])
            .fold(f32::NEG_INFINITY, f32::max)
            - floor;
        if !height.is_finite() || height <= 0.0001 {
            return Err(invalid("Creature asset has no height"));
        }
        let root = rig
            .bones
            .iter()
            .position(|b| b.parent.is_none())
            .ok_or_else(|| invalid("Rig has no root"))? as u8;
        if self.attachments.len() > 16 {
            return Err(invalid("Creature has at most 16 attachments"));
        }
        let attachments =
            self.attachments
                .iter()
                .map(|a| {
                    let found = assets.iter().find(|x| x.id == a.asset).ok_or_else(|| {
                        invalid(format!("Attachment asset {} not found", a.asset))
                    })?;
                    if found.id == asset.id {
                        return Err(invalid("A creature cannot attach its own body"));
                    }
                    Ok((a.asset.clone(), view.index(&a.bone)?))
                })
                .collect::<Result<Vec<_>>>()?;
        let mut compiled = Compiled {
            attachments,
            document: self.clone(),
            asset: asset.clone(),
            parts,
            gaits,
            orientation,
            floor,
            height,
            root,
        };
        for g in 0..compiled.gaits.len() {
            let tracks = compiled.gaits[g]
                .contacts
                .iter()
                .map(|&(part, _)| {
                    (0..TRACK_SAMPLES)
                        .map(|k| {
                            let locals = runtime::sample_clip(
                                &compiled.asset,
                                compiled.gaits[g].clip,
                                k as f32 / TRACK_SAMPLES as f32,
                            );
                            let globals = crate::avatar_ik::globals(rig, &locals);
                            let tip = compiled.parts[part].limb.as_ref().unwrap().chain.bones[2];
                            globals[tip as usize].transform_point3(Vec3::ZERO)
                        })
                        .collect()
                })
                .collect();
            compiled.gaits[g].tracks = tracks;
        }
        Ok(compiled)
    }
}

/// Scene-level checks: unique documents bound to the scene's assets, and
/// actors pointing at existing creatures.
pub fn validate_scene(scene: &crate::model::Scene) -> Result<()> {
    if scene.creatures.is_empty()
        && scene
            .entities
            .iter()
            .chain(&scene.npc_templates)
            .all(|e| e.creature.is_none())
    {
        return Ok(());
    }
    if scene.version < SCENE_VERSION || scene.creatures.len() > 64 {
        return Err(invalid(
            "Creatures require scene145 and at most 64 documents",
        ));
    }
    let mut ids = std::collections::BTreeSet::new();
    for c in &scene.creatures {
        if !ids.insert(c.id.as_str()) {
            return Err(invalid(format!("Duplicate creature {}", c.id)));
        }
        c.validate(&scene.meshes.assets)?;
    }
    for e in scene.entities.iter().chain(&scene.npc_templates) {
        if let Some(id) = &e.creature {
            if !ids.contains(id.as_str()) {
                return Err(invalid(format!("Entity {}: unknown creature {id}", e.id)));
            }
            if !matches!(
                e.body,
                Some(crate::model::BodyKind::Player | crate::model::BodyKind::Npc)
            ) {
                return Err(invalid(format!(
                    "Entity {}: creatures animate players and NPCs",
                    e.id
                )));
            }
            if e.avatar.is_some() {
                return Err(invalid(format!(
                    "Entity {}: a creature replaces the avatar presentation; remove avatar",
                    e.id
                )));
            }
        }
    }
    Ok(())
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Operation {
    /// Registered part kinds and behaviours, documents and actors using them.
    Inspect,
    /// A body-plan template (humanoid, quadruped) to copy and bind.
    Template {
        name: String,
    },
    /// Rig hierarchy, rest positions and sides of a mesh asset, for binding.
    RigSummary {
        asset: String,
    },
    /// Check a document against the scene's assets without changing anything.
    Validate {
        document: Box<Document>,
    },
    /// Add or replace a creature document (an undoable scene edit).
    Put {
        document: Box<Document>,
    },
    Remove {
        id: String,
    },
    /// Import a skinned glTF (.glb/.gltf) as a mesh asset with its rig,
    /// weights and animations (resampled at the tick, keys reduced to
    /// `tolerance_degrees`, default 0.5). Replaces an asset of the same id.
    ImportGltf {
        path: String,
        asset: String,
        #[serde(default)]
        tolerance_degrees: Option<f32>,
    },
    /// Derive a new body from a creature by scaling the length and girth of
    /// its parts (races by proportion). Writes the new asset(s) and a copy of
    /// the creature document bound to them.
    Derive {
        creature: String,
        id: String,
        asset: String,
        proportions: proportions::Proportions,
    },
    /// Grow hair strands (scalp, brows, lashes, beard) on a rigged body
    /// asset. Writes a hair asset rigged like the body; attach it to the
    /// creature (`attachments`) with any bone.
    Groom {
        body: String,
        asset: String,
        groom: Box<groom::Groom>,
    },
    /// Last presentation state of an actor: gaits, phase, planted supports.
    Report {
        entity: String,
    },
}

/// Compact rig description for an AI writing a binding: hierarchy, rest
/// positions in asset space, side by X sign and chain depth.
pub fn rig_summary(asset: &Asset) -> Result<serde_json::Value> {
    let rig = asset
        .rig
        .as_ref()
        .ok_or_else(|| invalid("Asset has no rig"))?;
    let view = RigView::new(rig);
    let mut children = vec![0u16; rig.bones.len()];
    for b in &rig.bones {
        if let Some(p) = b.parent {
            children[p as usize] += 1;
        }
    }
    let positions = &asset.geometry.positions;
    let floor = positions.iter().map(|p| p[1]).fold(f32::INFINITY, f32::min);
    let top = positions
        .iter()
        .map(|p| p[1])
        .fold(f32::NEG_INFINITY, f32::max);
    let bones: Vec<_> = rig
        .bones
        .iter()
        .enumerate()
        .map(|(i, b)| {
            let p = view.position(i as u8);
            serde_json::json!({
                "name": b.name,
                "parent": b.parent.map(|p| rig.bones[p as usize].name.clone()),
                "position": [round(p.x), round(p.y), round(p.z)],
                "side": if p.x > 0.01 { "left" } else if p.x < -0.01 { "right" } else { "center" },
                "children": children[i],
            })
        })
        .collect();
    Ok(serde_json::json!({
        "asset": asset.id,
        "floor": floor,
        "height": top - floor,
        "bones": bones,
        "clips": asset.clips.iter().map(|c| serde_json::json!({"id": c.id, "duration_ticks": c.duration_ticks})).collect::<Vec<_>>(),
        "note": "Positions are rest-pose asset space. Side assumes the rig faces -Z; check orientation.",
    }))
}
fn round(v: f32) -> f32 {
    (v * 1000.).round() / 1000.
}

/// Body-plan templates: parts and kinds without bones, as starting points an
/// AI copies and binds. Required bone counts come from the part kinds.
pub fn template(name: &str) -> Result<serde_json::Value> {
    let part = |id: &str,
                kind: &str,
                parent: Option<&str>,
                side: &str,
                bones: u8,
                params: serde_json::Value| {
        serde_json::json!({"id": id, "kind": kind, "parent": parent, "side": side, "bones_needed": bones, "params": params})
    };
    let support = serde_json::json!({"role": "support"});
    let free = serde_json::json!({"role": "free"});
    let parts = match name {
        "humanoid" => vec![
            part("pelvis", "pelvis", None, "center", 1, serde_json::json!({})),
            part(
                "spine",
                "spine",
                Some("pelvis"),
                "center",
                2,
                serde_json::json!({}),
            ),
            part(
                "neck",
                "neck",
                Some("spine"),
                "center",
                1,
                serde_json::json!({}),
            ),
            part(
                "head",
                "head",
                Some("neck"),
                "center",
                1,
                serde_json::json!({}),
            ),
            part("leg_l", "limb", Some("pelvis"), "left", 3, support.clone()),
            part("leg_r", "limb", Some("pelvis"), "right", 3, support.clone()),
            part("arm_l", "limb", Some("spine"), "left", 3, free.clone()),
            part("arm_r", "limb", Some("spine"), "right", 3, free.clone()),
        ],
        "quadruped" => vec![
            part("pelvis", "pelvis", None, "center", 1, serde_json::json!({})),
            part(
                "spine",
                "spine",
                Some("pelvis"),
                "center",
                2,
                serde_json::json!({}),
            ),
            part(
                "neck",
                "neck",
                Some("spine"),
                "center",
                1,
                serde_json::json!({}),
            ),
            part(
                "head",
                "head",
                Some("neck"),
                "center",
                1,
                serde_json::json!({}),
            ),
            part("hind_l", "limb", Some("pelvis"), "left", 3, support.clone()),
            part(
                "hind_r",
                "limb",
                Some("pelvis"),
                "right",
                3,
                support.clone(),
            ),
            part("fore_l", "limb", Some("spine"), "left", 3, support.clone()),
            part("fore_r", "limb", Some("spine"), "right", 3, support.clone()),
            part(
                "tail",
                "tail",
                Some("pelvis"),
                "center",
                2,
                serde_json::json!({}),
            ),
        ],
        _ => return Err(invalid("Templates: humanoid, quadruped")),
    };
    Ok(serde_json::json!({
        "template": name,
        "parts": parts,
        "note": "Copy, add or remove parts (a tail or wings on a humanoid), bind bones from rig_summary, then add gaits and behaviours.",
        "registered": registry::registry().names(),
    }))
}
