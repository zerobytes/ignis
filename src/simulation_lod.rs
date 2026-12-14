//! Simulation level of detail: NPCs far from every observer think less often,
//! and NPCs in chunks nobody is near sleep.
//!
//! The world is cut into square chunks on the ground plane. Each NPC takes the
//! band of the distance from the nearest observer to its chunk, so a whole
//! chunk changes band together. A band says how often its NPCs think
//! (perception, decisions and the abilities they choose) and whether they keep
//! moving between thoughts. Past the last band an NPC sleeps: it neither
//! thinks nor moves. Which NPCs think on a tick depends only on the tick, the
//! NPC's id and positions inside the simulation, so replays, checkpoints and
//! the multiplayer host all choose the same.
use crate::model::{Result, invalid};
use glam::Vec3;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeMap;

/// Scene that may carry `simulation_lod`.
pub const SCENE_VERSION: u32 = 148;
pub const MAX_BANDS: usize = 8;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Document {
    /// Edge of a chunk on the ground plane, in meters (4 to 1024).
    #[serde(default = "default_chunk")]
    pub chunk_meters: f32,
    /// Players are observers.
    #[serde(default = "yes")]
    pub players: bool,
    /// Other entities that keep the world around them awake (a camera rig,
    /// a quest giver, a siege).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub observers: Vec<String>,
    /// From near to far, by distance from the nearest observer to the chunk.
    pub bands: Vec<Band>,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Band {
    /// The band covers chunks up to this distance, in meters.
    pub within_meters: f32,
    /// NPCs think once every this many ticks (1 to 600).
    #[serde(default = "one")]
    pub think_every_ticks: u32,
    /// NPCs keep walking toward their last goal between thoughts.
    #[serde(default = "yes")]
    pub movement: bool,
}

fn default_chunk() -> f32 {
    32.
}
fn yes() -> bool {
    true
}
fn one() -> u32 {
    1
}

impl Document {
    pub fn validate(&self, scene: &crate::model::Scene) -> Result<()> {
        if scene.version < SCENE_VERSION {
            return Err(invalid(format!(
                "simulation_lod requires scene version {SCENE_VERSION}"
            )));
        }
        if !(4. ..=1024.).contains(&self.chunk_meters) {
            return Err(invalid("simulation_lod.chunk_meters: 4 to 1024"));
        }
        if self.bands.is_empty() || self.bands.len() > MAX_BANDS {
            return Err(invalid(format!(
                "simulation_lod.bands: 1 to {MAX_BANDS} bands"
            )));
        }
        let mut last = 0.;
        for (i, b) in self.bands.iter().enumerate() {
            if !b.within_meters.is_finite() || b.within_meters <= last {
                return Err(invalid(format!(
                    "simulation_lod.bands[{i}].within_meters: finite and farther than the band before"
                )));
            }
            if !(1..=600).contains(&b.think_every_ticks) {
                return Err(invalid(format!(
                    "simulation_lod.bands[{i}].think_every_ticks: 1 to 600"
                )));
            }
            last = b.within_meters;
        }
        if self.observers.len() > 64 {
            return Err(invalid("simulation_lod.observers: at most 64"));
        }
        for o in &self.observers {
            if !scene.entities.iter().any(|e| e.id == *o) {
                return Err(invalid(format!(
                    "simulation_lod.observers: unknown entity {o}"
                )));
            }
        }
        Ok(())
    }
}

/// What one NPC does this tick.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tier {
    /// Band index, `None` asleep.
    pub band: Option<u8>,
    pub think: bool,
    pub moves: bool,
}
impl Tier {
    pub const FULL: Tier = Tier {
        band: Some(0),
        think: true,
        moves: true,
    };
}

/// The tiers of this tick, recomputed at its start. Not saved: positions,
/// the tick and the document give the same tiers again.
#[derive(Clone, Debug, Default)]
pub struct State {
    pub tiers: BTreeMap<String, Tier>,
    pub observers: Vec<[f32; 3]>,
    /// Chunks with NPCs in them, with their band (`None` asleep).
    pub chunks: BTreeMap<(i32, i32), Option<u8>>,
    pub active: bool,
}

/// Stable per-NPC offset, so NPCs of a band think on different ticks.
fn phase(id: &str) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    for b in id.bytes() {
        h = (h ^ b as u64).wrapping_mul(0x100000001b3);
    }
    h
}

/// Distance on the ground plane from a point to a chunk.
fn chunk_distance(doc: &Document, chunk: (i32, i32), p: Vec3) -> f32 {
    let size = doc.chunk_meters;
    let min = [chunk.0 as f32 * size, chunk.1 as f32 * size];
    let dx = (min[0] - p.x).max(p.x - (min[0] + size)).max(0.);
    let dz = (min[1] - p.z).max(p.z - (min[1] + size)).max(0.);
    (dx * dx + dz * dz).sqrt()
}

pub fn chunk_of(doc: &Document, p: [f32; 3]) -> (i32, i32) {
    (
        (p[0] / doc.chunk_meters).floor() as i32,
        (p[2] / doc.chunk_meters).floor() as i32,
    )
}

/// Tiers of every NPC in `npcs` (id, position). Without observers nothing
/// is reduced: a scene with no player and no listed observer runs in full.
pub fn compute<'a>(
    doc: Option<&Document>,
    tick: u64,
    observers: Vec<[f32; 3]>,
    npcs: impl Iterator<Item = (&'a String, [f32; 3])>,
) -> State {
    let Some(doc) = doc.filter(|_| !observers.is_empty()) else {
        return State {
            observers,
            ..Default::default()
        };
    };
    let eyes: Vec<Vec3> = observers.iter().map(|&o| Vec3::from(o)).collect();
    let mut bands: BTreeMap<(i32, i32), Option<u8>> = BTreeMap::new();
    let mut tiers = BTreeMap::new();
    for (id, p) in npcs {
        let chunk = chunk_of(doc, p);
        let band = *bands.entry(chunk).or_insert_with(|| {
            let d = eyes
                .iter()
                .map(|&e| chunk_distance(doc, chunk, e))
                .fold(f32::INFINITY, f32::min);
            doc.bands
                .iter()
                .position(|b| d <= b.within_meters)
                .map(|i| i as u8)
        });
        let tier = match band {
            None => Tier {
                band: None,
                think: false,
                moves: false,
            },
            Some(i) => {
                let b = doc.bands[i as usize];
                let every = u64::from(b.think_every_ticks);
                Tier {
                    band: Some(i),
                    think: every == 1 || tick.wrapping_add(phase(id)).is_multiple_of(every),
                    moves: b.movement,
                }
            }
        };
        tiers.insert(id.clone(), tier);
    }
    State {
        tiers,
        observers,
        chunks: bands,
        active: true,
    }
}

impl State {
    pub fn tier(&self, id: &str) -> Tier {
        self.tiers.get(id).copied().unwrap_or(Tier::FULL)
    }
    pub fn thinks(&self, id: &str) -> bool {
        self.tier(id).think
    }
    pub fn moves(&self, id: &str) -> bool {
        self.tier(id).moves
    }
    /// Counts per band, asleep NPCs and chunks, and optionally every NPC.
    pub fn inspect(&self, doc: Option<&Document>, npcs: bool) -> Value {
        let bands = doc.map_or(0, |d| d.bands.len());
        let mut per_band = vec![json!({"npcs": 0, "thinking": 0}); bands];
        let mut asleep = 0;
        for t in self.tiers.values() {
            match t.band {
                Some(i) => {
                    let b = &mut per_band[i as usize];
                    b["npcs"] = json!(b["npcs"].as_u64().unwrap_or(0) + 1);
                    if t.think {
                        b["thinking"] = json!(b["thinking"].as_u64().unwrap_or(0) + 1);
                    }
                }
                None => asleep += 1,
            }
        }
        let mut out = json!({
            "document": doc,
            "active": self.active,
            "observers": self.observers,
            "bands": per_band,
            "asleep": asleep,
            "thinking": self.tiers.values().filter(|t| t.think).count(),
            "npcs_total": self.tiers.len(),
        });
        out["chunks"] = json!({
            "awake": self.chunks.values().filter(|b| b.is_some()).count(),
            "asleep": self.chunks.values().filter(|b| b.is_none()).count(),
        });
        if npcs {
            out["npcs"] = Value::Object(
                self.tiers
                    .iter()
                    .map(|(id, t)| {
                        (
                            id.clone(),
                            json!({"band": t.band, "think": t.think, "moves": t.moves}),
                        )
                    })
                    .collect(),
            );
        }
        out
    }
}

/// `ignis.simulation_lod`: the document and this tick's bands, counts and
/// chunks, optionally per NPC. Set the document with the scene edit
/// `set_simulation_lod`.
pub struct Inspect;
impl crate::extensions::CommandKind for Inspect {
    fn description(&self) -> &str {
        "Simulation level of detail: the scene's bands and this tick's observers, NPC counts per band, sleeping NPCs and chunks (npcs: true lists each NPC); set it with edit_scene op set_simulation_lod"
    }
    fn schema(&self) -> Value {
        json!({"type": "object", "properties": {"npcs": {"type": "boolean"}}, "additionalProperties": false})
    }
    fn execute(&self, engine: &mut crate::engine::Engine, params: &Value) -> Result<Value> {
        let o = params.as_object().cloned().unwrap_or_default();
        if o.keys().any(|k| k != "npcs") {
            return Err(invalid("ignis.simulation_lod takes only npcs"));
        }
        let npcs = match o.get("npcs") {
            None => false,
            Some(v) => v.as_bool().ok_or_else(|| invalid("npcs: true or false"))?,
        };
        let mut out = engine
            .simulation
            .lod
            .inspect(engine.scene.simulation_lod.as_ref(), npcs);
        out["tick"] = json!(engine.simulation.tick);
        Ok(out)
    }
}
