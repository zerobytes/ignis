//! Runtime of `crate::programs`: activations, executions, stage runs and their
//! carriers, driven once per tick.
//!
//! Order inside a tick (after the influence step): mechanics events of program
//! bodies (impacts deliver, other events fire armed stages), queued requests in
//! arrival order, charge/channel/toggle/recast timers, conditions, volume and
//! aura pulses, chain jumps, then finished executions are dropped.
use super::*;
use crate::influence::{CauseKind, HolderRef, registry::RawComponent, runtime::Packet, value};
use crate::mechanics::EventKind as MechanicsEvent;
use crate::programs::{
    self as pg, Activation, Center, EventKind, Hit, Phase, Selector, Trigger,
    registry::{
        self as reg, Action, AssemblySpec, CarrierOp, Delivery, EffectOp, LaunchCx, Persist,
        Selection, ShapeOp, ThrowSpec, World,
    },
};
use glam::Vec3;
use serde_json::{Value as Json, json};
use std::sync::Arc;

#[path = "programs_aim.rs"]
mod aim;
#[path = "programs_control.rs"]
mod control;
#[path = "programs_cues.rs"]
mod cues;
#[path = "programs_fields.rs"]
mod fields;
#[path = "programs_forms.rs"]
mod forms;
#[path = "programs_items.rs"]
mod items;
#[path = "programs_npc.rs"]
mod npc;
#[path = "programs_reactions.rs"]
mod reactions;
#[path = "programs_senses.rs"]
mod senses;
#[path = "programs_status.rs"]
mod status;
#[path = "programs_summons.rs"]
mod summons;
#[path = "programs_threat.rs"]
mod threat;
#[path = "programs_vehicles.rs"]
mod vehicles;

#[derive(Clone)]
struct CompiledProgram {
    roots: Vec<usize>,
    carriers: Vec<Arc<dyn CarrierOp>>,
    effects: Vec<Vec<Arc<dyn EffectOp>>>,
    queries: Vec<Option<Arc<dyn ShapeOp>>>,
    aims: Vec<Option<Arc<dyn pg::aim::AimOp>>>,
}

/// Version 27: a tick and where each live actor (slot) stood at its start.
pub(crate) type RewindFrame = (u64, Vec<(u16, [f32; 3])>);

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
enum Request {
    Board {
        actor: String,
        vehicle: Option<String>,
        seat: Option<String>,
    },
    Alight {
        actor: String,
    },
    Activate {
        actor: String,
        program: usize,
        target: Option<String>,
        point: Option<Vec3>,
        direction: Option<Vec3>,
        #[serde(default)]
        aim: Option<pg::AimSource>,
        #[serde(default)]
        chain: u8,
        /// Version 17 aim inputs (view, pointer, given direction).
        #[serde(default)]
        inputs: pg::aim::Inputs,
    },
    Release {
        actor: String,
        program: usize,
    },
    /// Version 17: new aim inputs (and target) for a live execution.
    Aim {
        actor: String,
        program: usize,
        target: Option<String>,
        inputs: pg::aim::Inputs,
    },
    Cancel {
        actor: String,
        program: usize,
    },
    Equip {
        actor: String,
        slot: String,
        source: Option<String>,
    },
    Give {
        actor: String,
        item: String,
        count: i32,
    },
    Drop {
        actor: String,
        item: String,
        count: u32,
    },
    Order {
        actor: String,
        order: pg::SummonOrder,
        summon: Option<String>,
    },
    Pick {
        actor: String,
        body: Option<String>,
    },
    EquipItem {
        actor: String,
        slot: String,
        item: Option<String>,
    },
    ApplyStatus {
        target: String,
        status: usize,
        instigator: Option<String>,
        ticks: Option<u32>,
    },
    RemoveStatus {
        target: String,
        status: usize,
    },
}

#[derive(Default, Clone, Debug, serde::Serialize, serde::Deserialize)]
struct ActorState {
    ready: BTreeMap<usize, u64>,
    global: u64,
    tags: BTreeMap<String, u64>,
    /// (stored, tick of the next recharge).
    charges: BTreeMap<usize, (u8, u64)>,
}

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
enum Mode {
    Charging {
        since: u64,
    },
    Channel {
        since: u64,
        next: u64,
    },
    Toggle {
        next: u64,
    },
    Recast {
        until: u64,
        left: u8,
    },
    /// Combo: the last step fired and the deadline for the next press.
    Combo {
        until: u64,
        step: u8,
    },
    Done,
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
struct Listener {
    stage: usize,
    depth: u8,
    selection: Selection,
    previous: f64,
    /// Condition deadline; None for events.
    until: Option<u64>,
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
struct Execution {
    id: u64,
    /// Effective program (the document's, or a patched variant).
    program: usize,
    /// Document program it was activated as (cooldowns, charges, requests).
    #[serde(default)]
    base: usize,
    /// Source that granted it and the parameters it brought.
    #[serde(default)]
    source: Option<String>,
    #[serde(default)]
    params: pg::ParameterSet,
    actor: String,
    target: Option<String>,
    point: Option<Vec3>,
    direction: Vec3,
    charge: f64,
    mode: Mode,
    fired: u16,
    listeners: Vec<Listener>,
    /// Where the aim came from, when the request said.
    #[serde(default)]
    aim: Option<pg::AimSource>,
    /// Automatic links behind it: 0 by hand, 1 a reaction, 2 a reaction to one.
    #[serde(default)]
    chain: u8,
    /// Version 6: the seed recorded at activation and the random stream's
    /// state now (critical hits, chance, scatter).
    #[serde(default)]
    seed: u64,
    #[serde(default)]
    rng: u64,
    /// Version 17: the aim inputs, updated by the `aim` operation.
    #[serde(default)]
    inputs: pg::aim::Inputs,
    /// Version 17: root stages' frozen aims.
    #[serde(default)]
    frozen: Vec<aim::FrozenAim>,
    /// Version 24: ticks damage has pushed this cast back so far.
    #[serde(default)]
    pushed: u32,
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
struct Run {
    id: u64,
    execution: u64,
    stage: usize,
    depth: u8,
    selection: Selection,
    previous: f64,
    bodies: Vec<String>,
    persist: Persist,
    next: u64,
    left: u32,
    pulses: u32,
    visited: Vec<String>,
    factor: f64,
}

type AttributePair = (Option<BTreeMap<String, f64>>, Option<BTreeMap<String, f64>>);

/// Grants (in document order) and the first control of each entity, so a
/// loadout reads its own entries instead of scanning every grant.
#[derive(Default, Debug)]
pub(crate) struct EntityIndex {
    pub grants: BTreeMap<String, Vec<usize>>,
    pub controls: BTreeMap<String, usize>,
}
impl EntityIndex {
    fn new(d: &pg::Document) -> Self {
        let mut index = Self::default();
        for (i, g) in d.grants.iter().enumerate() {
            index.grants.entry(g.entity.clone()).or_default().push(i);
        }
        for (i, c) in d.controls.iter().enumerate() {
            index.controls.entry(c.entity.clone()).or_insert(i);
        }
        index
    }
}

#[derive(Default, Clone, serde::Serialize, serde::Deserialize)]
pub(crate) struct Runtime {
    /// Document and compiled programs are rebuilt from the scene on restore.
    #[serde(skip)]
    pub document: Arc<pg::Document>,
    /// The document's grants and controls by entity; rebuilt with the document.
    #[serde(skip)]
    pub(crate) by_entity: Arc<EntityIndex>,
    #[serde(skip)]
    compiled: Vec<CompiledProgram>,
    /// Document programs, then patched variants; rebuilt on restore.
    #[serde(skip)]
    pub(crate) effective: Vec<pg::Program>,
    /// Patched variants in creation order: document program and patch IDs.
    pub(crate) variants: Vec<(usize, Vec<String>)>,
    /// Loadout slots per actor: slot → source.
    pub(crate) equipped: BTreeMap<String, BTreeMap<String, String>>,
    pub(crate) statuses: Vec<status::StatusInstance>,
    pub(crate) motions: Vec<status::MotionState>,
    pub(crate) next_status: u64,
    /// Stimuli for sensors and inspection, oldest first.
    pub(crate) stimuli: VecDeque<senses::StimulusRecord>,
    pub(crate) stimulus_sequence: u64,
    pub(crate) dropped_stimuli: u64,
    /// Stimuli per source this tick.
    #[serde(default)]
    stimulus_counts: BTreeMap<String, u8>,
    pending: Vec<Request>,
    executions: Vec<Execution>,
    runs: Vec<Run>,
    actors: BTreeMap<String, ActorState>,
    pub events: VecDeque<pg::Event>,
    pub sequence: u64,
    pub dropped_events: u64,
    next_execution: u64,
    next_run: u64,
    mechanics_cursor: u64,
    /// Accepted requests since the simulation started; replays refuse them.
    pub requests_total: u64,
    pub dropped_firings: u64,
    firings_this_tick: usize,
    /// Version 5: passives running per actor, cursors of what reactions read,
    /// media each holder is inside, and the automatic budget.
    #[serde(default)]
    passives: BTreeSet<(String, usize)>,
    #[serde(default)]
    receipt_cursor: u64,
    #[serde(default)]
    reaction_cursor: u64,
    #[serde(default)]
    media_inside: BTreeMap<String, Vec<usize>>,
    #[serde(default)]
    automatic_this_tick: usize,
    #[serde(default)]
    pub dropped_reactions: u64,
    /// Chain of the execution delivering now, and what it caused (packets,
    /// status events) when it was automatic; read by the next reactions.
    #[serde(default)]
    delivering_chain: u8,
    #[serde(default)]
    chain_packets: BTreeMap<u64, u8>,
    #[serde(default)]
    chain_events: BTreeMap<u64, u8>,
    /// Live summons (version 9).
    #[serde(default)]
    pub(crate) summons: Vec<summons::Summoned>,
    /// Live fields, their counter, overlaps waiting on rules (version 10).
    #[serde(default)]
    pub(crate) fields: Vec<fields::FieldLive>,
    #[serde(default)]
    next_field: u64,
    #[serde(default)]
    field_contacts: BTreeMap<String, u64>,
    #[serde(default)]
    fields_placed: bool,
    #[serde(default)]
    pub dropped_fields: u64,
    /// Version 11: own gravity scale of dynamic actors under a gravity
    /// status, restored when it ends.
    #[serde(default)]
    pub floating: BTreeMap<String, f32>,
    /// Version 12: inventories per actor and the structures built so far.
    #[serde(default)]
    pub(crate) inventories: BTreeMap<String, items::Inventory>,
    #[serde(default)]
    pub(crate) built: u64,
    /// Version 21: mount → velocity the rider asked for this tick (not saved:
    /// rebuilt from the input every tick).
    #[serde(skip)]
    pub(crate) steered: Vec<(String, Vec3)>,
    /// Version 24: where each player last moved or aimed, on the ground
    /// plane ([x, z], unit); the facing that angles read.
    #[serde(default)]
    pub(crate) headings: BTreeMap<String, [f32; 2]>,
    /// Version 24: deaths read by the kill and death reactions (the total
    /// seen, dropped ones included).
    #[serde(default)]
    death_cursor: u64,
    /// Version 25: actors a status or a taming made count as another
    /// faction, with the faction they go back to.
    #[serde(default)]
    pub(crate) faction_base: BTreeMap<String, Option<String>>,
    /// Version 26: threat tables of the NPCs that pick by threat.
    #[serde(default)]
    pub(crate) threat: BTreeMap<String, threat::ThreatTable>,
    /// Deaths seen when the threat tables were last cleaned.
    #[serde(default)]
    pub(crate) threat_deaths: u64,
    /// Version 27: where each live actor stood at the start of recent ticks
    /// (lag compensation), oldest first.
    #[serde(default)]
    pub(crate) rewind: std::collections::VecDeque<RewindFrame>,
    /// Version 22: view kick per actor, [pitch, yaw] in degrees, and the
    /// share kept each tick.
    #[serde(default)]
    pub(crate) kicks: BTreeMap<String, ([f32; 2], f32)>,
    /// Version 29: occupant → (vehicle, seat).
    #[serde(default)]
    pub(crate) seats: BTreeMap<String, (String, String)>,
    /// Version 29: next waypoint of each vehicle on its route.
    #[serde(default)]
    pub(crate) routes: BTreeMap<String, usize>,
    /// Version 29: vehicles steered last tick (true) or parked with their
    /// wheels braked (false).
    #[serde(default)]
    pub(crate) vehicles_driven: BTreeMap<String, bool>,
    /// Version 29: player drivers' input this tick, by vehicle (not saved:
    /// rebuilt from the input every tick).
    #[serde(skip)]
    pub(crate) vehicle_inputs: Vec<(usize, Vec3)>,
    /// Velocity asked of actor vehicles this tick, to seat occupants where
    /// the vehicle will be.
    #[serde(skip)]
    pub(crate) vehicle_velocity: BTreeMap<String, Vec3>,
    /// Version 20: items lying in the world, by body: item and count.
    #[serde(default)]
    pub(crate) loose: BTreeMap<String, (String, u32)>,
    #[serde(default)]
    pub(crate) next_loose: u64,
    /// Version 15: NPC activations waiting for their outcome, and when each
    /// NPC control slot may try again after a refusal.
    #[serde(default)]
    npc_requests: Vec<npc::NpcRequest>,
    #[serde(default)]
    pub(crate) npc_retry: BTreeMap<String, BTreeMap<u8, u64>>,
    /// Heal targets held for support groups (cooperation `reserve_support`).
    #[serde(default)]
    pub(crate) npc_leases: Vec<npc::NpcLease>,
    /// Version 16: spawned actors and the NPC template they came from; grants
    /// and controls naming the template apply to them.
    #[serde(default)]
    pub(crate) spawned: BTreeMap<String, String>,
    /// Version 14: actors whose collider a form resized.
    #[serde(default)]
    pub(crate) resized: BTreeMap<String, forms::Resized>,
    /// Version 13: cues played (kept for clients), the event they read up to.
    #[serde(default)]
    pub(crate) cue_log: std::collections::VecDeque<cues::CuePlayed>,
    #[serde(default)]
    cue_cursor: u64,
    #[serde(default)]
    cue_sequence: u64,
    #[serde(default)]
    pub dropped_cues: u64,
    #[serde(default)]
    cues_playing: usize,
    /// The scene's particles with the playing cues; rebuilt, never saved.
    #[serde(skip)]
    cue_particles: Option<Arc<crate::particles::Document>>,
    #[serde(skip)]
    cue_particles_dirty: bool,
    /// Wall time of the program step by phase; diagnostics, never saved.
    #[serde(skip)]
    pub(crate) profile: Profile,
}

/// Phases of the program step, in order.
pub(crate) const PHASES: [&str; 8] = [
    "statuses",
    "summons",
    "fields",
    "mechanics_events",
    "automatic",
    "requests",
    "timers_and_runs",
    "cues",
];

/// Wall time per phase of the program step, in nanoseconds: the last tick,
/// the sum since the last reset and the worst tick.
#[derive(Clone, Debug, Default)]
pub(crate) struct Profile {
    pub ticks: u64,
    pub last: [u64; 8],
    pub total: [u64; 8],
    pub peak: [u64; 8],
    pub last_tick: u64,
    pub peak_tick: u64,
    pub total_tick: u64,
}
impl Profile {
    fn record(&mut self, phase: usize, since: std::time::Instant) -> std::time::Instant {
        let now = std::time::Instant::now();
        let ns = now.duration_since(since).as_nanos() as u64;
        self.last[phase] = ns;
        self.total[phase] += ns;
        self.peak[phase] = self.peak[phase].max(ns);
        now
    }
    fn close(&mut self) {
        let sum: u64 = self.last.iter().sum();
        self.ticks += 1;
        self.last_tick = sum;
        self.total_tick += sum;
        self.peak_tick = self.peak_tick.max(sum);
    }
    pub fn inspect(&self) -> Json {
        let us = |ns: u64| (ns as f64 / 1000.).round() / 1.;
        let mean = |ns: u64| us(ns / self.ticks.max(1));
        json!({
            "ticks": self.ticks,
            "tick_us": {"last": us(self.last_tick), "mean": mean(self.total_tick), "peak": us(self.peak_tick)},
            "phases": PHASES.iter().enumerate().map(|(i, p)| (p.to_string(), json!({
                "last_us": us(self.last[i]), "mean_us": mean(self.total[i]), "peak_us": us(self.peak[i])
            }))).collect::<BTreeMap<_, _>>(),
        })
    }
}

impl Runtime {
    pub fn is_active(&self) -> bool {
        !self.compiled.is_empty()
    }
    /// Takes a saved state over this freshly compiled runtime (variants already
    /// rebuilt, see `restore_programs`): the document and compiled programs
    /// stay, pulse shapes come back from their carriers.
    pub(crate) fn restore(&mut self, mut saved: Runtime) -> crate::model::Result<()> {
        let bad = || crate::model::invalid("Saved programs do not match the scene");
        saved.document = self.document.clone();
        saved.by_entity = self.by_entity.clone();
        saved.compiled = std::mem::take(&mut self.compiled);
        saved.effective = std::mem::take(&mut self.effective);
        let stages = |p: usize| saved.effective.get(p).map(|p| p.stages.len());
        for e in &saved.executions {
            let n = stages(e.program).ok_or_else(bad)?;
            if e.listeners.iter().any(|l| l.stage >= n) {
                return Err(bad());
            }
        }
        for run in &mut saved.runs {
            let program = saved
                .executions
                .iter()
                .find(|e| e.id == run.execution)
                .map(|e| e.program)
                .ok_or_else(bad)?;
            let carrier = saved
                .compiled
                .get(program)
                .and_then(|c| c.carriers.get(run.stage))
                .ok_or_else(bad)?;
            if let Persist::Pulses { shape, .. } = &mut run.persist {
                *shape = carrier.pulse_shape().ok_or_else(bad)?;
            }
        }
        if saved.pending.iter().any(|r| match r {
            Request::Activate { program, .. }
            | Request::Release { program, .. }
            | Request::Aim { program, .. }
            | Request::Cancel { program, .. } => stages(*program).is_none(),
            Request::ApplyStatus { status, .. } | Request::RemoveStatus { status, .. } => {
                *status >= saved.document.statuses.len()
            }
            Request::Equip { .. } => false,
            Request::Give { item, .. } | Request::Drop { item, .. } => {
                !saved.document.items.iter().any(|i| i.id == *item)
            }
            Request::Pick { .. } | Request::Order { .. } | Request::Alight { .. } => false,
            Request::Board { vehicle, .. } => vehicle
                .as_ref()
                .is_some_and(|v| !saved.document.vehicles.iter().any(|x| x.id == *v)),
            Request::EquipItem { item, .. } => item
                .as_ref()
                .is_some_and(|i| !saved.document.items.iter().any(|x| x.id == *i)),
        }) || saved
            .statuses
            .iter()
            .any(|x| x.status >= saved.document.statuses.len())
            || saved
                .fields
                .iter()
                .any(|f| f.def >= saved.document.fields.len())
        {
            return Err(bad());
        }
        *self = saved;
        Ok(())
    }
}

/// The simulation as carriers see it.
struct SimWorld<'a> {
    sim: &'a mut Simulation,
    /// Version 27: the tick the shooter's client was showing, for rays.
    rewind: Option<u64>,
}
impl World for SimWorld<'_> {
    fn tick(&self) -> u64 {
        self.sim.tick
    }
    fn position(&self, entity: &str) -> Option<Vec3> {
        self.sim.entity_position(entity)
    }
    fn actors(&self) -> Vec<(String, Vec3)> {
        let mut out = Vec::new();
        for (a, &index) in self.sim.actors.actors.iter().enumerate() {
            if self.sim.vitality.dead(a) {
                continue;
            }
            let id = &self.sim.scene.entities[index as usize].id;
            if let Some(p) = self.sim.entity_position(id) {
                out.push((id.clone(), p));
            }
        }
        out
    }
    fn attitude(&self, from: &str, to: &str) -> Option<crate::targeting::Attitude> {
        let a = self.sim.actor_slot_by_id(from)?;
        let b = self.sim.actor_slot_by_id(to)?;
        Some(self.sim.actors.attitude(a, b))
    }
    fn raycast(
        &self,
        from: Vec3,
        direction: Vec3,
        range: f32,
        exclude: &str,
    ) -> Option<(Vec3, Option<String>)> {
        let s = &*self.sim;
        let skip = s.handles.get(exclude).copied();
        let predicate =
            |_: ColliderHandle, c: &Collider| skip.is_none_or(|h| c.parent() != Some(h));
        let query = s.broad.as_query_pipeline(
            s.narrow.query_dispatcher(),
            &s.bodies,
            &s.colliders,
            QueryFilter::default()
                .exclude_sensors()
                .predicate(&predicate),
        );
        let dir = direction.normalize_or_zero();
        if dir == Vec3::ZERO {
            return None;
        }
        let ray = Ray::new(point![from.x, from.y, from.z], vector![dir.x, dir.y, dir.z]);
        let (collider, hit) = query.cast_ray_and_get_normal(&ray, range, true)?;
        let point = from + dir * hit.time_of_impact;
        let entity = s
            .names
            .get(&collider)
            .map(|&slot| s.contact_names[slot].clone())
            .filter(|id| s.scene.entities.iter().any(|e| e.id == *id));
        Some((point, entity))
    }
    fn ray_hits(
        &self,
        from: Vec3,
        direction: Vec3,
        range: f32,
        exclude: &str,
        all: bool,
    ) -> Vec<pg::registry::RayHit> {
        self.sim
            .program_ray_hits(from, direction, range, exclude, all, self.rewind)
    }
    fn throw(&mut self, spec: ThrowSpec<'_>) -> crate::model::Result<()> {
        use crate::mechanics::{Action, Anchor, Origin, ThrowRope};
        let action = Action::Throw {
            id: spec.id,
            template: spec.template.to_string(),
            origin: match spec.at {
                Some(at) => Origin::Point {
                    position: at.to_array(),
                },
                None => Origin::Entity {
                    id: spec.caster.to_string(),
                    offset: spec.offset.to_array(),
                },
            },
            direction: spec.direction.to_array(),
            speed: spec.speed,
            ignore_entity: Some(spec.caster.to_string()),
            fixed: spec.fixed,
            rope: spec.rope.map(|(template, length)| ThrowRope {
                template: template.to_string(),
                anchor: Anchor::Entity {
                    id: spec.caster.to_string(),
                    offset: spec.offset.to_array(),
                },
                length,
                attachments: vec![],
            }),
            companions: vec![],
        };
        action.validate(&self.sim.scene.mechanics, &self.sim.scene)?;
        let id = match &action {
            Action::Throw { id, .. } => id.clone(),
            _ => unreachable!(),
        };
        self.sim.queue_mechanics(action)?;
        if let Some(g) = spec.guidance {
            use crate::physics::mechanics::{Flight, Homing};
            self.sim.set_flight(
                &id,
                Flight {
                    homing: g.homing.map(|h| match h {
                        Ok(e) => Homing::Entity(e),
                        Err(p) => Homing::Point(p),
                    }),
                    turn: g.turn,
                    pierce: g.pierce,
                    bounce: g.bounce,
                    restitution: g.restitution,
                    return_after: g.return_after,
                    owner: spec.caster.to_string(),
                    returning: false,
                    hit: vec![],
                },
            );
        }
        Ok(())
    }
    fn spawn_assembly(&mut self, spec: AssemblySpec<'_>) -> crate::model::Result<Vec<String>> {
        use crate::mechanics::{Action, Anchor, PlacedLink};
        let caster = self
            .sim
            .entity_position(spec.caster)
            .ok_or_else(|| crate::model::invalid("caster has no position"))?;
        let yaw = spec.direction.x.atan2(spec.direction.z).to_degrees();
        let spawn = Action::Spawn {
            id: spec.id.clone(),
            assembly: spec.assembly.to_string(),
            position: (caster + spec.offset).to_array(),
            rotation: [0., yaw, 0.],
            velocity: (spec.direction * spec.speed).to_array(),
            instigator: Some(spec.caster.to_string()),
        };
        let mechanics = self.sim.scene.mechanics.clone();
        spawn.validate(&mechanics, &self.sim.scene)?;
        let parts: Vec<String> = mechanics
            .assembly(spec.assembly)
            .map(|a| {
                a.parts
                    .iter()
                    .map(|p| format!("{}.{}", spec.id, p.id))
                    .collect()
            })
            .unwrap_or_default();
        self.sim.queue_mechanics(spawn)?;
        let mut bodies = parts;
        if let Some((template, part, socket, length)) = spec.tether {
            let body = format!("{}.{part}", spec.id);
            let start = match socket {
                Some(name) => Anchor::Socket {
                    entity: spec.caster.to_string(),
                    name: name.to_string(),
                },
                None => Anchor::Entity {
                    id: spec.caster.to_string(),
                    offset: spec.offset.to_array(),
                },
            };
            let attach = Action::Attach {
                link: PlacedLink {
                    id: format!("{body}.rope"),
                    template: template.to_string(),
                    start,
                    end: Anchor::Body {
                        id: body.clone(),
                        offset: [0.; 3],
                    },
                    length,
                    attachments: vec![],
                },
            };
            attach.validate(&mechanics, &self.sim.scene)?;
            self.sim.queue_mechanics(attach)?;
            // The tethered part first: `reel` effects pull the rope of the first body.
            bodies.retain(|b| *b != body);
            bodies.insert(0, body);
        }
        Ok(bodies)
    }
}

impl Simulation {
    fn is_actor(&self, id: &str) -> bool {
        self.scene.entities.iter().any(|e| {
            e.id == id
                && (e.npc.is_some() || e.vitality.is_some() || e.character_controller.is_some())
        })
    }
    pub(crate) fn entity_position(&self, id: &str) -> Option<Vec3> {
        match self.handles.get(id) {
            Some(h) => {
                let t = self.bodies[*h].translation();
                Some(Vec3::new(t.x, t.y, t.z))
            }
            None => self
                .scene
                .entities
                .iter()
                .find(|e| e.id == id)
                .map(|e| Vec3::from(e.transform.position)),
        }
    }

    pub(crate) fn insert_programs(&mut self) {
        let document = self.scene.programs.clone();
        let mut r = Runtime {
            by_entity: Arc::new(EntityIndex::new(&document)),
            document: document.clone(),
            mechanics_cursor: self.mechanics.sequence,
            ..Default::default()
        };
        if !document.is_empty() {
            for p in &document.programs {
                let compiled = self.compile_program(p);
                match compiled {
                    Ok(c) => {
                        r.compiled.push(c);
                        r.effective.push(p.clone());
                    }
                    // Validated with the scene; a registry change after loading
                    // leaves the document inactive rather than half compiled.
                    Err(_) => {
                        r.compiled.clear();
                        r.effective.clear();
                        break;
                    }
                }
            }
            for l in &document.loadouts {
                r.equipped.insert(l.entity.clone(), l.slots.clone());
            }
            for v in &document.inventories {
                let mut inv = items::Inventory {
                    capacity: v.capacity,
                    ..Default::default()
                };
                for c in &v.items {
                    let per = document
                        .items
                        .iter()
                        .find(|i| i.id == c.item)
                        .map_or(1, |i| i.stack);
                    let mut left = c.count;
                    for s in inv.stacks.iter_mut().filter(|s| s.0 == c.item) {
                        let put = left.min(per - s.1);
                        s.1 += put;
                        left -= put;
                    }
                    while left > 0 {
                        inv.stacks.push((c.item.clone(), left.min(per)));
                        left -= left.min(per);
                    }
                }
                for (slot, item) in &v.equipped {
                    inv.equipped.insert(slot.clone(), item.clone());
                    if let Some(src) = document
                        .items
                        .iter()
                        .find(|i| i.id == *item)
                        .and_then(|i| i.source.clone())
                    {
                        r.equipped
                            .entry(v.entity.clone())
                            .or_default()
                            .insert(slot.clone(), src);
                    }
                }
                r.inventories.insert(v.entity.clone(), inv);
            }
        }
        self.programs = r;
    }

    fn compile_program(&self, p: &pg::Program) -> crate::model::Result<CompiledProgram> {
        let reg = reg::registry();
        Ok(CompiledProgram {
            roots: p.roots(),
            carriers: p
                .stages
                .iter()
                .map(|s| reg.carrier(&s.carrier, &self.scene))
                .collect::<crate::model::Result<_>>()?,
            effects: p
                .stages
                .iter()
                .map(|s| {
                    s.effects
                        .iter()
                        .map(|e| reg.effect(e, &self.scene))
                        .collect::<crate::model::Result<Vec<_>>>()
                })
                .collect::<crate::model::Result<_>>()?,
            queries: p
                .stages
                .iter()
                .map(|s| match &s.select {
                    Selector::Query { shape, .. } => reg.shape(shape).map(Some),
                    _ => Ok(None),
                })
                .collect::<crate::model::Result<_>>()?,
            aims: p
                .stages
                .iter()
                .map(|s| s.aim.as_ref().map(|a| reg.aim(a)).transpose())
                .collect::<crate::model::Result<_>>()?,
        })
    }

    /// Validate and queue a request for the next tick.
    pub(crate) fn queue_program(
        &mut self,
        operation: &pg::Operation,
    ) -> crate::model::Result<Json> {
        use crate::model::invalid;
        let r = &self.programs;
        if !r.is_active() {
            return Err(invalid("Programs require a programs document"));
        }
        if r.pending.len() >= pg::MAX_PENDING {
            return Err(invalid("At most 1024 program requests per tick"));
        }
        let program_index = |actor: &str, program: &str| -> crate::model::Result<usize> {
            let p = r
                .document
                .programs
                .iter()
                .position(|p| p.id == program)
                .ok_or_else(|| invalid(format!("Unknown program {program}")))?;
            if self.grant_for(actor, p).is_none() {
                return Err(invalid(format!("{actor} is not granted {program}")));
            }
            Ok(p)
        };
        let status_index = |status: &str| -> crate::model::Result<usize> {
            r.document
                .statuses
                .iter()
                .position(|s| s.id == status)
                .ok_or_else(|| invalid(format!("Unknown status {status}")))
        };
        let actor_known = |actor: &str| -> crate::model::Result<()> {
            if self.actor_slot_by_id(actor).is_none() {
                return Err(invalid(format!("{actor} is not an actor")));
            }
            Ok(())
        };
        let request = match operation {
            pg::Operation::Activate {
                actor,
                program,
                target,
                point,
                direction,
                aim,
                view,
                pointer,
                seen_tick,
            } => {
                let p = program_index(actor, program)?;
                let inputs = pg::aim::Inputs {
                    view: *view,
                    pointer: *pointer,
                    direction: *direction,
                    seen_tick: *seen_tick,
                };
                inputs.validate()?;
                if self.actor_slot_by_id(actor).is_none() {
                    return Err(invalid("Programs are activated by actors"));
                }
                if target
                    .as_ref()
                    .is_some_and(|t| self.actor_slot_by_id(t).is_none())
                    || point.is_some_and(|p| p.iter().any(|v| !v.is_finite() || v.abs() > 1e5))
                    || direction.is_some_and(|d| {
                        d.iter().any(|v| !v.is_finite()) || Vec3::from(d).length_squared() < 1e-8
                    })
                    || aim.as_ref().is_some_and(|a| {
                        matches!(
                            a.kind,
                            pg::AimKind::Passive | pg::AimKind::Reaction | pg::AimKind::Listener
                        )
                    })
                {
                    return Err(invalid(
                        "Program activation: known target actor, finite point, nonzero direction; aim kinds passive, reaction and listener are the runtime's own",
                    ));
                }
                Request::Activate {
                    actor: actor.clone(),
                    program: p,
                    target: target.clone(),
                    point: point.map(Vec3::from),
                    direction: direction.map(|d| Vec3::from(d).normalize()),
                    aim: aim.clone(),
                    chain: 0,
                    inputs,
                }
            }
            pg::Operation::Release { actor, program } => Request::Release {
                actor: actor.clone(),
                program: program_index(actor, program)?,
            },
            pg::Operation::Aim {
                actor,
                program,
                target,
                direction,
                view,
                pointer,
            } => {
                let inputs = pg::aim::Inputs {
                    view: *view,
                    pointer: *pointer,
                    direction: *direction,
                    seen_tick: None,
                };
                inputs.validate()?;
                if target
                    .as_ref()
                    .is_some_and(|t| self.actor_slot_by_id(t).is_none())
                {
                    return Err(invalid("Program aim: a known target actor"));
                }
                Request::Aim {
                    actor: actor.clone(),
                    program: program_index(actor, program)?,
                    target: target.clone(),
                    inputs,
                }
            }
            pg::Operation::Cancel { actor, program } => Request::Cancel {
                actor: actor.clone(),
                program: program_index(actor, program)?,
            },
            pg::Operation::Equip {
                actor,
                slot,
                source,
            } => {
                actor_known(actor)?;
                if !pg::label(slot)
                    || source
                        .as_ref()
                        .is_some_and(|s| r.document.source(s).is_none())
                {
                    return Err(invalid("Equip: a label slot and a known source"));
                }
                let slots = r.equipped.get(actor).map_or(0, |s| s.len());
                if source.is_some() && slots >= pg::sources::MAX_SLOTS {
                    return Err(invalid("Equip: at most 16 slots per actor"));
                }
                Request::Equip {
                    actor: actor.clone(),
                    slot: slot.clone(),
                    source: source.clone(),
                }
            }
            pg::Operation::Give { actor, item, count } => {
                actor_known(actor)?;
                if !r.document.items.iter().any(|i| i.id == *item)
                    || *count == 0
                    || count.unsigned_abs() > 9999
                {
                    return Err(invalid("Give: a known item, count ±1..9999"));
                }
                Request::Give {
                    actor: actor.clone(),
                    item: item.clone(),
                    count: *count,
                }
            }
            pg::Operation::Drop { actor, item, count } => {
                actor_known(actor)?;
                if !r
                    .document
                    .items
                    .iter()
                    .any(|i| i.id == *item && i.world.is_some())
                    || !(1..=9999).contains(count)
                {
                    return Err(invalid("Drop: a known item with a world body, count1..9999"));
                }
                Request::Drop {
                    actor: actor.clone(),
                    item: item.clone(),
                    count: *count,
                }
            }
            pg::Operation::Order {
                actor,
                order,
                summon,
            } => {
                actor_known(actor)?;
                if let pg::SummonOrder::Attack { target } = order {
                    actor_known(target)?;
                }
                Request::Order {
                    actor: actor.clone(),
                    order: order.clone(),
                    summon: summon.clone(),
                }
            }
            pg::Operation::Pick { actor, body } => {
                actor_known(actor)?;
                Request::Pick {
                    actor: actor.clone(),
                    body: body.clone(),
                }
            }
            pg::Operation::EquipItem { actor, slot, item } => {
                actor_known(actor)?;
                if !pg::label(slot)
                    || item.as_ref().is_some_and(|i| {
                        r.document
                            .items
                            .iter()
                            .find(|x| x.id == *i)
                            .is_none_or(|x| x.source.is_none())
                    })
                {
                    return Err(invalid(
                        "Equip item: a label slot and a known item with a source",
                    ));
                }
                let slots = r.equipped.get(actor).map_or(0, |s| s.len());
                if item.is_some() && slots >= pg::sources::MAX_SLOTS {
                    return Err(invalid("Equip item: at most 16 slots per actor"));
                }
                Request::EquipItem {
                    actor: actor.clone(),
                    slot: slot.clone(),
                    item: item.clone(),
                }
            }
            pg::Operation::ApplyStatus {
                target,
                status,
                instigator,
                ticks,
            } => {
                actor_known(target)?;
                if let Some(i) = instigator {
                    actor_known(i)?;
                }
                if ticks.is_some_and(|t| !(1..=3_600_000).contains(&t)) {
                    return Err(invalid("Apply status: ticks1..3600000"));
                }
                Request::ApplyStatus {
                    target: target.clone(),
                    status: status_index(status)?,
                    instigator: instigator.clone(),
                    ticks: *ticks,
                }
            }
            pg::Operation::Board {
                actor,
                vehicle,
                seat,
            } => {
                actor_known(actor)?;
                if let Some(v) = vehicle
                    && !r.document.vehicles.iter().any(|x| x.id == *v)
                {
                    return Err(invalid(format!("Unknown vehicle {v}")));
                }
                Request::Board {
                    actor: actor.clone(),
                    vehicle: vehicle.clone(),
                    seat: seat.clone(),
                }
            }
            pg::Operation::Alight { actor } => {
                actor_known(actor)?;
                Request::Alight {
                    actor: actor.clone(),
                }
            }
            pg::Operation::RemoveStatus { target, status } => {
                actor_known(target)?;
                Request::RemoveStatus {
                    target: target.clone(),
                    status: status_index(status)?,
                }
            }
            _ => unreachable!("only requests are queued"),
        };
        self.programs.pending.push(request);
        self.programs.requests_total += 1;
        Ok(json!({"queued":true,"tick":self.tick}))
    }

    fn program_event(&mut self, kind: EventKind, e: &Execution, f: impl FnOnce(&mut pg::Event)) {
        let r = &mut self.programs;
        if r.events.len() == pg::EVENTS {
            r.events.pop_front();
            r.dropped_events += 1;
        }
        r.sequence += 1;
        let mut event = pg::Event {
            sequence: r.sequence,
            tick: self.tick,
            kind,
            execution: e.id,
            program: r.effective[e.program].id.clone(),
            actor: e.actor.clone(),
            stage: None,
            reason: None,
            targets: vec![],
            point: None,
            value: 0.,
            packets: vec![],
            source: None,
            status: None,
            aim: None,
            seed: None,
        };
        f(&mut event);
        self.programs.events.push_back(event);
    }

    #[allow(clippy::too_many_arguments)]
    fn value_context<'a>(
        &self,
        attributes: &'a AttributePair,
        program: [f64; 3],
        mass: Option<f32>,
        speed: Option<f32>,
        params: &'a pg::ParameterSet,
        geometry: value::Geometry,
        rng: Option<&'a std::cell::Cell<u64>>,
    ) -> value::EmitContext<'a> {
        value::EmitContext {
            mass,
            relative_speed: speed,
            causer: attributes.0.as_ref(),
            instigator: attributes.0.as_ref(),
            target: attributes.1.as_ref(),
            program,
            params: Some(&params.values),
            geometry,
            rng,
        }
    }
    /// The readings of a program with no delivery: the caster's own health
    /// and speed.
    pub(crate) fn caster_geometry(&self, caster: &str) -> value::Geometry {
        let mut g = value::NO_GEOMETRY;
        g[5] = self.health_share(caster);
        g[6] = f64::from(self.actor_speed(caster));
        g
    }
    /// Vitality as a share of its maximum, 0..1; 1 without vitality.
    pub(crate) fn health_share(&self, actor: &str) -> f64 {
        self.actor_slot_by_id(actor)
            .and_then(|a| self.vitality.state.actors.get(a as usize).copied().flatten())
            .map_or(1., |h| h.units as f64 / h.maximum.max(1) as f64)
    }
    /// Where an actor faces on the ground plane: an NPC's facing, a player's
    /// last heading (movement or aim), else its horizontal velocity.
    pub(crate) fn actor_facing(&self, actor: &str) -> Option<Vec3> {
        if let Some(n) = self.npcs.get(actor) {
            let yaw = n.facing_degrees.to_radians();
            return Some(Vec3::new(yaw.sin(), 0., -yaw.cos()));
        }
        if let Some(h) = self.programs.headings.get(actor) {
            return Some(Vec3::new(h[0], 0., h[1]));
        }
        let h = self.handles.get(actor)?;
        let v = self.bodies[*h].linvel();
        let flat = Vec3::new(v.x, 0., v.z);
        (flat.length_squared() > 0.0025).then(|| flat.normalize())
    }
    /// Degrees between where `target` faces and where `from` stands, 0 (in
    /// front) to 180 (behind); 0 when it faces nowhere.
    pub(crate) fn facing_angle(&self, target: &str, from: Vec3) -> f64 {
        let (Some(f), Some(t)) = (self.actor_facing(target), self.entity_position(target)) else {
            return 0.;
        };
        let to = Vec3::new(from.x - t.x, 0., from.z - t.z);
        if to.length_squared() < 1e-6 {
            return 0.;
        }
        f64::from(f.angle_between(to.normalize()).to_degrees())
    }
    /// Distances, hit height, facing angle, health and speed of a delivery
    /// on `target`.
    fn delivery_geometry(
        &self,
        caster: &str,
        delivery: &Delivery,
        target: Option<&str>,
    ) -> value::Geometry {
        let point = delivery.point;
        let mut g = self.caster_geometry(caster);
        g[7] = delivery.power.unwrap_or(1.);
        // A rewound hit reads the target where the shooter saw it.
        let seen = delivery
            .center
            .filter(|_| target.is_some() && target == delivery.targets.first().map(String::as_str));
        let Some(t) = seen.or_else(|| target.and_then(|t| self.entity_position(t))) else {
            return g;
        };
        let from = self.entity_position(caster).unwrap_or(point);
        let height = target
            .and_then(|id| self.entity_index(id))
            .map(|i| &self.scene.entities[i])
            .map_or(1.8, |e| e.transform.size[1].max(0.01));
        let hit = ((point.y - (t.y - height * 0.5)) / height).clamp(0., 1.);
        let target = target.unwrap_or_default();
        g[0] = f64::from(from.distance(t));
        g[1] = f64::from(point.distance(t));
        g[2] = f64::from(hit);
        g[3] = self.facing_angle(target, from);
        g[4] = self.health_share(target);
        g
    }

    /// Per-tick program step.
    pub(crate) fn step_programs(&mut self) {
        if !self.programs.is_active() {
            return;
        }
        self.programs.firings_this_tick = 0;
        self.programs.stimulus_counts.clear();
        let tick = self.tick;
        let mut at = std::time::Instant::now();
        self.record_rewind();
        self.corpse_looks();
        self.step_statuses();
        self.step_kicks();
        self.step_forms();
        at = self.programs.profile.record(0, at);
        self.step_summons();
        self.refresh_factions();
        self.step_threat();
        at = self.programs.profile.record(1, at);
        self.step_fields();
        at = self.programs.profile.record(2, at);
        // Recharge.
        for s in self.programs.actors.values_mut() {
            for (p, (count, next)) in s.charges.iter_mut() {
                let max = self.programs.effective[*p].charges.map_or(0, |c| c.max);
                let every = self.programs.effective[*p]
                    .charges
                    .map_or(1, |c| c.recharge_ticks);
                while *count < max && tick >= *next {
                    *count += 1;
                    *next += u64::from(every);
                }
            }
        }
        self.program_mechanics_events();
        at = self.programs.profile.record(3, at);
        self.program_automatic();
        at = self.programs.profile.record(4, at);
        let requests = std::mem::take(&mut self.programs.pending);
        let from = self.programs.sequence;
        for request in requests {
            self.program_request(request);
        }
        self.npc_retries(from);
        at = self.programs.profile.record(5, at);
        self.program_timers();
        self.cast_movement();
        self.program_runs();
        self.refresh_factions();
        // Drop finished runs and executions.
        // One pass keeps the survivors in order; the events only record, so
        // emitting them after the pass is the same as removing one by one.
        let live: BTreeSet<u64> = self.programs.runs.iter().map(|r| r.execution).collect();
        let finished = |e: &Execution| {
            e.mode == Mode::Done
                && !live.contains(&e.id)
                && !e.listeners.iter().any(|l| l.until.is_some())
        };
        if self.programs.executions.iter().any(finished) {
            let (done, keep): (Vec<_>, Vec<_>) = std::mem::take(&mut self.programs.executions)
                .into_iter()
                .partition(finished);
            self.programs.executions = keep;
            for e in done {
                self.program_event(EventKind::Finished, &e, |_| {});
            }
        }
        at = self.programs.profile.record(6, at);
        self.step_cues();
        self.programs.profile.record(7, at);
        self.programs.profile.close();
    }

    fn program_mechanics_events(&mut self) {
        let events: Vec<crate::mechanics::Event> = self
            .mechanics
            .events_after(self.programs.mechanics_cursor, None)
            .into_iter()
            .cloned()
            .collect();
        self.programs.mechanics_cursor = self.mechanics.sequence;
        for e in events {
            let Some(ri) = self
                .programs
                .runs
                .iter()
                .position(|r| r.bodies.contains(&e.subject))
            else {
                continue;
            };
            let run_id = self.programs.runs[ri].id;
            if e.kind == MechanicsEvent::Removed {
                self.programs.runs[ri].bodies.retain(|b| *b != e.subject);
                continue;
            }
            let selection = Selection {
                point: Vec3::from(e.position),
                direction: self.programs.runs[ri].selection.direction,
                targets: e
                    .other
                    .iter()
                    .filter(|o| {
                        e.kind == MechanicsEvent::Impact
                            && self.scene.entities.iter().any(|x| x.id == **o)
                    })
                    .cloned()
                    .collect(),
                ..Default::default()
            };
            if e.kind == MechanicsEvent::Impact {
                self.impact_stimulus(ri, Vec3::from(e.position));
                let delivery = Delivery {
                    point: selection.point,
                    direction: selection.direction,
                    targets: selection.targets.clone(),
                    magnitude: f64::from(e.value),
                    body: Some(e.subject.clone()),
                    speed: Some(e.value),
                    mass: (e.mass > 0.).then_some(e.mass),
                    normal: e.normal.map(Vec3::from),
                    incoming: e.incoming.map(Vec3::from),
                    ..Default::default()
                };
                self.deliver(run_id, delivery, true);
                continue;
            }
            let (exec, stage, depth, previous) = {
                let r = &self.programs.runs[ri];
                (r.execution, r.stage, r.depth, r.previous)
            };
            let Some(e_index) = self.execution_index(exec) else {
                continue;
            };
            let p = self.programs.executions[e_index].program;
            let next: Vec<usize> = self.programs.effective[p].stages[stage]
                .next
                .iter()
                .filter_map(|n| self.programs.effective[p].stage(n))
                .collect();
            for child in next {
                let when = self.programs.effective[p].stages[child].when.clone();
                let fires = match (&when, e.kind) {
                    (Trigger::EnteredMedium { tags }, MechanicsEvent::EnteredMedium)
                    | (Trigger::LeftMedium { tags }, MechanicsEvent::LeftMedium) => {
                        tags.is_empty() || tags.iter().any(|t| e.other_tags.contains(t))
                    }
                    (Trigger::Expired, MechanicsEvent::Expired)
                    | (Trigger::Fuse, MechanicsEvent::Fuse)
                    | (Trigger::CameToRest, MechanicsEvent::CameToRest) => true,
                    _ => false,
                };
                if fires {
                    self.fire(
                        exec,
                        child,
                        depth + 1,
                        selection.clone(),
                        previous,
                        f64::from(e.value),
                    );
                }
            }
        }
    }

    fn execution_index(&self, id: u64) -> Option<usize> {
        self.programs.executions.iter().position(|e| e.id == id)
    }

    fn reject(&mut self, actor: &str, program: usize, reason: &str) {
        let e = Execution {
            id: 0,
            program,
            base: program,
            source: None,
            params: Default::default(),
            actor: actor.to_string(),
            target: None,
            point: None,
            direction: Vec3::Z,
            charge: 0.,
            mode: Mode::Done,
            fired: 0,
            listeners: vec![],
            aim: None,
            chain: 0,
            seed: 0,
            rng: 0,
            inputs: Default::default(),
            frozen: vec![],
            pushed: 0,
        };
        self.program_event(EventKind::Rejected, &e, |ev| {
            ev.reason = Some(reason.to_string())
        });
    }

    /// Choose and pay the costs of one phase, all or nothing.
    fn pay_phase(&mut self, e: usize, phase: Phase) -> Result<(), String> {
        let ex = &self.programs.executions[e];
        let program = &self.programs.effective[ex.program];
        let costs: Vec<pg::Cost> = program
            .costs
            .iter()
            .filter(|c| c.phase == phase)
            .cloned()
            .collect();
        let items: Vec<pg::items::ItemCost> = program
            .consumes
            .iter()
            .filter(|c| c.phase == phase)
            .cloned()
            .collect();
        if !items.is_empty() {
            let actor = ex.actor.clone();
            if let Some(missing) = self.has_item_costs(&actor, &items) {
                return Err(missing);
            }
            // Bars first: when they cannot be paid nothing is taken.
            self.pay_bar_costs(e, costs)?;
            for c in &items {
                self.take_items(&actor, &c.item, c.count, "consume");
            }
            return Ok(());
        }
        self.pay_bar_costs(e, costs)
    }

    fn pay_bar_costs(&mut self, e: usize, costs: Vec<pg::Cost>) -> Result<(), String> {
        let ex = &self.programs.executions[e];
        if costs.is_empty() {
            return Ok(());
        }
        let holder = HolderRef::Entity(ex.actor.clone());
        let attributes = (
            self.influence_attributes(&holder),
            None::<BTreeMap<String, f64>>,
        );
        let cx = self.value_context(
            &attributes,
            [ex.charge, 0., 0.],
            None,
            None,
            &ex.params,
            self.caster_geometry(&ex.actor),
            None,
        );
        let mut chosen: Vec<(String, i64)> = Vec::new();
        for c in &costs {
            let options = std::iter::once((&c.bar, &c.units))
                .chain(c.fallback.iter().map(|f| (&f.bar, &f.units)));
            let mut paid = false;
            for (bar, units) in options {
                let units = value::units(units.eval(&cx));
                let already: i64 = chosen.iter().filter(|x| x.0 == *bar).map(|x| x.1).sum();
                if self
                    .influence_level(&holder, bar)
                    .is_some_and(|v| v >= already + units)
                {
                    chosen.push((bar.clone(), units));
                    paid = true;
                    break;
                }
            }
            if !paid {
                return Err(format!("insufficient {}", c.bar));
            }
        }
        if self.pay_influence(&holder, &chosen) {
            Ok(())
        } else {
            Err("cost".into())
        }
    }

    fn program_request(&mut self, request: Request) {
        let tick = self.tick;
        match request {
            Request::Activate {
                actor,
                program,
                target,
                point,
                direction,
                aim,
                chain,
                inputs,
            } => {
                let on_death = aim.as_ref().is_some_and(|a| a.kind == pg::AimKind::Reaction)
                    && matches!(
                        self.programs.document.programs[program]
                            .reaction
                            .as_ref()
                            .map(|r| &r.on),
                        Some(pg::automatic::ReactionOn::Died {})
                    );
                if self
                    .actor_slot_by_id(&actor)
                    .is_none_or(|a| self.vitality.dead(a as usize) && !on_death)
                {
                    return self.reject(&actor, program, "actor_unavailable");
                }
                // Passives and reactions start only by themselves.
                let kind = aim.as_ref().map(|a| a.kind);
                let automatic = match self.programs.document.programs[program].activation {
                    Activation::Passive { .. } => kind == Some(pg::AimKind::Passive),
                    Activation::Reaction => kind == Some(pg::AimKind::Reaction),
                    _ => true,
                };
                if !automatic {
                    return self.reject(&actor, program, "automatic");
                }
                // A live execution of the same program: recast, toggle off or busy.
                if let Some(i) = self
                    .programs
                    .executions
                    .iter()
                    .position(|e| e.base == program && e.mode != Mode::Done && e.actor == actor)
                {
                    match self.programs.executions[i].mode {
                        Mode::Toggle { .. } => {
                            self.programs.executions[i].mode = Mode::Done;
                            let snapshot = e_clone(&self.programs.executions[i]);
                            self.program_event(EventKind::Cancelled, &snapshot, |ev| {
                                ev.reason = Some("toggled_off".into())
                            });
                        }
                        Mode::Combo { until, step } if tick <= until => {
                            let (window, steps) = match self.programs.effective
                                [self.programs.executions[i].program]
                                .activation
                            {
                                Activation::Combo {
                                    window_ticks,
                                    steps,
                                } => (window_ticks, steps),
                                _ => (0, 0),
                            };
                            // A stunned attacker loses the rest of the combo.
                            let pi = self.programs.executions[i].program;
                            if let Some(reason) =
                                self.program_blocked(&actor, &self.programs.effective[pi])
                            {
                                self.programs.executions[i].mode = Mode::Done;
                                return self.reject(&actor, program, &reason);
                            }
                            if let Err(reason) = self.pay_phase(i, Phase::Recast) {
                                return self.reject(&actor, program, &reason);
                            }
                            let step = step + 1;
                            let ex = &mut self.programs.executions[i];
                            if target.is_some() {
                                ex.target = target.clone();
                            }
                            if point.is_some() {
                                ex.point = point;
                            }
                            if let Some(d) = direction {
                                ex.direction = d.normalize_or(ex.direction);
                            }
                            self.programs.executions[i].mode = if step >= steps {
                                Mode::Done
                            } else {
                                Mode::Combo {
                                    until: tick + u64::from(window),
                                    step,
                                }
                            };
                            let id = self.programs.executions[i].id;
                            self.fire_combo(id, step);
                        }
                        Mode::Recast { until, left } if tick <= until && left > 0 => {
                            if let Err(reason) = self.pay_phase(i, Phase::Recast) {
                                return self.reject(&actor, program, &reason);
                            }
                            self.programs.executions[i].mode = Mode::Recast {
                                until,
                                left: left - 1,
                            };
                            let id = self.programs.executions[i].id;
                            self.fire_roots(id, Phase::Recast);
                        }
                        _ => self.reject(&actor, program, "busy"),
                    }
                    return;
                }
                // The loadout now: which source grants it, with which parameters
                // and patches; then the actor's blocks and requirements.
                let listener = kind == Some(pg::AimKind::Listener);
                let Some(grant) = self.grant_for(&actor, program).or_else(|| {
                    listener.then(|| status::Granted {
                        program,
                        source: None,
                        origin: "listener".into(),
                    })
                }) else {
                    return self.reject(&actor, program, "not_granted");
                };
                let params = grant
                    .source
                    .as_ref()
                    .and_then(|s| self.programs.document.source(s))
                    .map(|s| s.params.clone())
                    .unwrap_or_default();
                let patches = self.patches_for(&actor, program);
                let effective = match self.program_variant(program, &patches) {
                    Ok(i) => i,
                    Err(_) => return self.reject(&actor, program, "patch_invalid"),
                };
                let mut def = self.programs.effective[effective].clone();
                if let Some(t) = params.cooldown_ticks {
                    def.cooldown.ticks = t;
                }
                if let Some(r) = params.range {
                    def.range = r;
                }
                if let Some(reason) = self.program_blocked(&actor, &def) {
                    return self.reject(&actor, program, &reason);
                }
                if self.programs.executions.len() >= pg::MAX_EXECUTIONS {
                    return self.reject(&actor, program, "execution_budget");
                }
                let state = self.programs.actors.entry(actor.clone()).or_default();
                if tick < state.global
                    || def
                        .tags
                        .iter()
                        .any(|t| state.tags.get(t).is_some_and(|&r| tick < r))
                    || state.ready.get(&program).is_some_and(|&r| tick < r)
                {
                    return self.reject(&actor, program, "cooldown");
                }
                if let Some(c) = def.charges {
                    let entry = state
                        .charges
                        .entry(program)
                        .or_insert((c.max, tick + u64::from(c.recharge_ticks)));
                    if entry.0 == 0 {
                        return self.reject(&actor, program, "no_charges");
                    }
                }
                // Range of explicit targets and points.
                let caster = self.entity_position(&actor).unwrap_or(Vec3::ZERO);
                let aim_point =
                    point.or_else(|| target.as_ref().and_then(|t| self.entity_position(t)));
                if aim_point.is_some_and(|p| p.distance(caster) > def.range) {
                    return self.reject(&actor, program, "out_of_range");
                }
                let direction = direction
                    .or_else(|| aim_point.map(|p| (p - caster).normalize_or_zero()))
                    .filter(|d| *d != Vec3::ZERO)
                    .unwrap_or(Vec3::Z);
                if self.programs.headings.contains_key(&actor) {
                    let flat = Vec3::new(direction.x, 0., direction.z);
                    if flat.length_squared() > 1e-6 {
                        let f = flat.normalize();
                        self.programs.headings.insert(actor.clone(), [f.x, f.z]);
                    }
                }
                self.programs.next_execution += 1;
                let id = self.programs.next_execution;
                // Recorded with the execution; replays and saves draw the same.
                let seed = {
                    let r = pg::automatic::roll(
                        &[&actor, &self.programs.document.programs[program].id],
                        tick ^ id.rotate_left(32),
                    );
                    (r * (1u64 << 53) as f64) as u64
                };
                let mode = match def.activation {
                    Activation::Press => Mode::Done,
                    Activation::Hold { .. } | Activation::Cast { .. } => {
                        Mode::Charging { since: tick }
                    }
                    Activation::Channel { pulse_ticks, .. } => Mode::Channel {
                        since: tick,
                        next: tick + u64::from(pulse_ticks),
                    },
                    Activation::Toggle { pulse_ticks } => Mode::Toggle {
                        next: tick + u64::from(pulse_ticks),
                    },
                    Activation::Recast {
                        window_ticks,
                        max_recasts,
                    } => Mode::Recast {
                        until: tick + u64::from(window_ticks),
                        left: max_recasts,
                    },
                    Activation::Combo { window_ticks, .. } => Mode::Combo {
                        until: tick + u64::from(window_ticks),
                        step: 1,
                    },
                    Activation::Passive { pulse_ticks } if pulse_ticks > 0 => Mode::Toggle {
                        next: tick + u64::from(pulse_ticks),
                    },
                    Activation::Passive { .. } | Activation::Reaction => Mode::Done,
                };
                self.programs.executions.push(Execution {
                    id,
                    program: effective,
                    base: program,
                    source: grant.source.clone(),
                    params,
                    actor: actor.clone(),
                    target,
                    point: aim_point,
                    direction,
                    charge: 0.,
                    mode,
                    fired: 0,
                    listeners: vec![],
                    aim,
                    chain,
                    seed,
                    rng: seed,
                    inputs,
                    frozen: vec![],
                    pushed: 0,
                });
                let i = self.programs.executions.len() - 1;
                if let Err(reason) = self.pay_phase(i, Phase::Start) {
                    self.programs.executions.pop();
                    return self.reject(&actor, program, &reason);
                }
                let state = self.programs.actors.get_mut(&actor).unwrap();
                if let Some(c) = def.charges {
                    let entry = state.charges.get_mut(&program).unwrap();
                    if entry.0 == c.max {
                        entry.1 = tick + u64::from(c.recharge_ticks);
                    }
                    entry.0 -= 1;
                }
                state
                    .ready
                    .insert(program, tick + u64::from(def.cooldown.ticks));
                state.global = state
                    .global
                    .max(tick + u64::from(def.cooldown.global_ticks));
                for t in &def.cooldown.tags {
                    let until = tick + u64::from(t.ticks);
                    let slot = state.tags.entry(t.tag.clone()).or_insert(0);
                    *slot = (*slot).max(until);
                }
                let e = e_clone(&self.programs.executions[i]);
                let origin = grant.origin.clone();
                let seed = (self.programs.document.version >= 6).then_some(e.seed);
                self.program_event(EventKind::Activated, &e, |ev| {
                    ev.targets = e.target.iter().cloned().collect();
                    ev.point = e.point.map(|p| p.to_array());
                    ev.source = e.source.clone();
                    ev.reason = Some(origin);
                    ev.aim = e.aim.clone();
                    ev.seed = seed;
                    ev.stage =
                        (!patches.is_empty()).then(|| format!("patches:{}", patches.join(",")));
                });
                self.fire_roots(id, Phase::Start);
            }
            Request::Aim {
                actor,
                program,
                target,
                inputs,
            } => {
                // Only what was sent changes; a done execution ignores it.
                if let Some(e) = self
                    .programs
                    .executions
                    .iter_mut()
                    .find(|e| e.actor == actor && e.base == program && e.mode != Mode::Done)
                {
                    if target.is_some() {
                        e.target = target;
                    }
                    if inputs.view.is_some() {
                        e.inputs.view = inputs.view;
                    }
                    if inputs.pointer.is_some() {
                        e.inputs.pointer = inputs.pointer;
                    }
                    if inputs.direction.is_some() {
                        e.inputs.direction = inputs.direction;
                    }
                }
            }
            Request::Release { actor, program } => {
                let Some(i) = self.programs.executions.iter().position(|e| {
                    e.actor == actor && e.base == program && matches!(e.mode, Mode::Charging { .. })
                }) else {
                    return self.reject(&actor, program, "not_charging");
                };
                self.release(i);
            }
            Request::Cancel { actor, program } => {
                let Some(i) =
                    self.programs.executions.iter().position(|e| {
                        e.actor == actor && e.base == program && e.mode != Mode::Done
                    })
                else {
                    return self.reject(&actor, program, "no_active_execution");
                };
                self.programs.executions[i].mode = Mode::Done;
                let e = e_clone(&self.programs.executions[i]);
                self.program_event(EventKind::Cancelled, &e, |_| {});
            }
            Request::Equip {
                actor,
                slot,
                source,
            } => self.set_slot(&actor, slot, source),
            Request::Give { actor, item, count } => {
                if count > 0 {
                    self.add_items(&actor, &item, count.unsigned_abs(), "operation");
                } else if !self.take_items(&actor, &item, count.unsigned_abs(), "operation") {
                    self.item_rejected(&actor, &item, "take:missing");
                }
            }
            Request::Drop { actor, item, count } => self.drop_item(&actor, &item, count),
            Request::Pick { actor, body } => self.pick_item(&actor, body.as_deref()),
            Request::Order {
                actor,
                order,
                summon,
            } => self.order_summons(&actor, order, summon.as_deref()),
            Request::EquipItem { actor, slot, item } => self.equip_item(&actor, slot, item),
            Request::ApplyStatus {
                target,
                status,
                instigator,
                ticks,
            } => {
                self.apply_status(&target, status, instigator.as_deref(), ticks);
            }
            Request::RemoveStatus { target, status } => {
                let id = self.programs.document.statuses[status].id.clone();
                self.remove_statuses(&target, "removed", |s| s.id == id);
            }
            Request::Board {
                actor,
                vehicle,
                seat,
            } => {
                self.board(&actor, vehicle.as_deref(), seat.as_deref());
            }
            Request::Alight { actor } => {
                self.alight(&actor);
            }
        }
    }

    fn release(&mut self, i: usize) {
        let tick = self.tick;
        let Mode::Charging { since } = self.programs.executions[i].mode else {
            return;
        };
        let (min_ticks, max_ticks) =
            match self.programs.effective[self.programs.executions[i].program].activation {
                Activation::Hold {
                    min_ticks,
                    max_ticks,
                } => (min_ticks, max_ticks),
                // A cast fires by itself when its time is up; a manual release waits.
                Activation::Cast { ticks } if tick >= since + u64::from(ticks) => (ticks, ticks),
                _ => return,
            };
        let held = tick.saturating_sub(since);
        self.programs.executions[i].mode = Mode::Done;
        if held < u64::from(min_ticks) {
            let e = e_clone(&self.programs.executions[i]);
            return self.program_event(EventKind::Cancelled, &e, |ev| {
                ev.reason = Some("released_early".into())
            });
        }
        let charge = (held as f64 / f64::from(max_ticks)).clamp(0., 1.);
        self.programs.executions[i].charge = charge;
        if let Err(reason) = self.pay_phase(i, Phase::Release) {
            let e = e_clone(&self.programs.executions[i]);
            return self.program_event(EventKind::Cancelled, &e, |ev| ev.reason = Some(reason));
        }
        let e = e_clone(&self.programs.executions[i]);
        self.program_event(EventKind::Released, &e, |ev| ev.value = charge);
        self.fire_roots(e.id, Phase::Release);
    }

    fn program_timers(&mut self) {
        let tick = self.tick;
        let mut i = 0;
        while i < self.programs.executions.len() {
            let program = self.programs.executions[i].program;
            let activation = self.programs.effective[program].activation;
            match (self.programs.executions[i].mode, activation) {
                (Mode::Charging { since }, Activation::Hold { max_ticks, .. })
                | (Mode::Charging { since }, Activation::Cast { ticks: max_ticks })
                    if tick >= since + u64::from(max_ticks) =>
                {
                    self.release(i);
                }
                (
                    Mode::Channel { since, next },
                    Activation::Channel {
                        pulse_ticks,
                        max_ticks,
                    },
                ) if tick >= next => {
                    if tick > since + u64::from(max_ticks) {
                        self.programs.executions[i].mode = Mode::Done;
                    } else {
                        self.pulse(i, next + u64::from(pulse_ticks), Some(since));
                    }
                }
                (Mode::Toggle { next }, Activation::Toggle { pulse_ticks })
                | (Mode::Toggle { next }, Activation::Passive { pulse_ticks })
                    if tick >= next =>
                {
                    self.pulse(i, next + u64::from(pulse_ticks), None);
                }
                (Mode::Recast { until, .. } | Mode::Combo { until, .. }, _) if tick > until => {
                    self.programs.executions[i].mode = Mode::Done;
                }
                _ => {}
            }
            // Conditions.
            let id = self.programs.executions[i].id;
            let mut fire = Vec::new();
            {
                let e = &self.programs.executions[i];
                let holder = HolderRef::Entity(e.actor.clone());
                let attributes = (
                    self.influence_attributes(&holder),
                    None::<BTreeMap<String, f64>>,
                );
                let program = &self.programs.effective[e.program];
                for (k, l) in e.listeners.iter().enumerate() {
                    if let Trigger::Condition {
                        value, at_least, ..
                    } = &program.stages[l.stage].when
                    {
                        let cx = self.value_context(
                            &attributes,
                            [e.charge, 0., l.previous],
                            None,
                            None,
                            &e.params,
                            self.caster_geometry(&e.actor),
                            None,
                        );
                        if value.eval(&cx) >= *at_least {
                            fire.push(k);
                        }
                    }
                }
            }
            for k in fire.into_iter().rev() {
                let l = self.programs.executions[i].listeners.remove(k);
                self.fire(id, l.stage, l.depth, l.selection, l.previous, 0.);
            }
            if let Some(e) = self.programs.executions.get_mut(i) {
                e.listeners.retain(|l| l.until.is_none_or(|u| tick <= u));
            }
            i += 1;
        }
    }

    fn pulse(&mut self, i: usize, next: u64, channel_since: Option<u64>) {
        match self.pay_phase(i, Phase::Pulse) {
            Ok(()) => {
                let e = &mut self.programs.executions[i];
                e.mode = match channel_since {
                    Some(since) => Mode::Channel { since, next },
                    None => Mode::Toggle { next },
                };
                let e = e_clone(e);
                self.program_event(EventKind::Pulse, &e, |_| {});
                self.fire_roots(e.id, Phase::Pulse);
            }
            Err(reason) => {
                self.programs.executions[i].mode = Mode::Done;
                let e = e_clone(&self.programs.executions[i]);
                self.program_event(EventKind::Cancelled, &e, |ev| ev.reason = Some(reason));
            }
        }
    }

    fn fire_roots(&mut self, execution: u64, phase: Phase) {
        let Some(i) = self.execution_index(execution) else {
            return;
        };
        let p = self.programs.executions[i].program;
        let roots: Vec<usize> = self.programs.compiled[p]
            .roots
            .iter()
            .copied()
            .filter(|&s| self.programs.effective[p].stages[s].when.phase() == Some(phase))
            .collect();
        let e = &self.programs.executions[i];
        let caster = self.entity_position(&e.actor).unwrap_or(Vec3::ZERO);
        let selection = Selection {
            point: e.point.unwrap_or(caster),
            direction: e.direction,
            targets: e.target.iter().cloned().collect(),
            ..Default::default()
        };
        for s in roots {
            self.fire(execution, s, 1, selection.clone(), 0., 0.);
        }
    }

    /// Move units between two of a holder's bars, within the receiving bar's capacity.
    fn transfer_bars(&mut self, target: &str, from: &str, to: &str, amount: Option<i64>) -> i64 {
        let holder = HolderRef::Entity(target.to_string());
        let (Some(have), Some((level, capacity))) = (
            self.influence_level(&holder, from),
            self.influence_level_capacity(&holder, to),
        ) else {
            return 0;
        };
        let room = (capacity - level).max(0);
        let moved = have.min(room).min(amount.unwrap_or(i64::MAX)).max(0);
        if moved > 0 && self.pay_influence(&holder, &[(from.into(), moved), (to.into(), -moved)]) {
            moved
        } else {
            0
        }
    }

    /// A defensive status on `target` (block, parry, evasion) changes the
    /// subtracting components a program delivers to it.
    fn defend(
        &mut self,
        e: &Execution,
        target: &str,
        raw: &mut Vec<RawComponent>,
        c: &crate::influence::Compiled,
    ) {
        use crate::influence::Polarity;
        let doc = self.programs.document.clone();
        let tags = &self.programs.effective[e.program].tags;
        let mut instances: Vec<&status::StatusInstance> = self
            .programs
            .statuses
            .iter()
            .filter(|s| s.target == target && doc.statuses[s.status].defense.is_some())
            .collect();
        instances.sort_by_key(|s| s.id);
        let hits = |f: &pg::Defense, r: &RawComponent| {
            let want = c.natures.mask(&f.natures).unwrap_or(0);
            r.polarity == Polarity::Subtract
                && r.amount > 0
                && (f.natures.is_empty()
                    || (0..c.natures.names.len())
                        .any(|k| r.natures & 1u128 << k != 0 && c.natures.lineage[k] & want != 0))
        };
        let attacker = self.entity_position(&e.actor);
        let Some((index, f)) = instances.iter().find_map(|s| {
            let f = doc.statuses[s.status].defense.as_ref()?;
            let against =
                f.against_tags.is_empty() || f.against_tags.iter().any(|t| tags.contains(t));
            let facing = f.arc_degrees.is_none_or(|arc| {
                attacker.is_some_and(|p| self.facing_angle(target, p) as f32 <= arc * 0.5)
            });
            (against && facing && raw.iter().any(|r| hits(f, r))).then_some((s.status, f))
        }) else {
            return;
        };
        let mut stopped = 0i64;
        for r in raw.iter_mut().filter(|r| hits(f, r)) {
            let keep = match f.kind {
                pg::DefenseKind::Block => (r.amount as f64 * (1. - f.reduce)).round() as i64,
                _ => 0,
            };
            stopped += r.amount - keep;
            r.amount = keep;
        }
        raw.retain(|r| r.amount > 0);
        let reason = match f.kind {
            pg::DefenseKind::Block => "blocked",
            pg::DefenseKind::Parry => "parried",
            pg::DefenseKind::Evade => "evaded",
        };
        self.program_event(EventKind::Defended, e, |ev| {
            ev.reason = Some(reason.into());
            ev.targets = vec![target.to_string()];
            ev.value = stopped as f64;
        });
        if f.kind == pg::DefenseKind::Block
            && let Some(p) = &f.posture
            && let (Ok(natures), Some(&bar)) = (
                c.natures.mask(std::slice::from_ref(&p.nature)),
                c.bar_index.get(&p.bar),
            )
        {
            let amount = (stopped as f64 * p.factor).round() as i64;
            if amount > 0 {
                let packet = Packet {
                    target: HolderRef::Entity(target.to_string()),
                    causer: Some(HolderRef::Entity(e.actor.clone())),
                    instigator: Some(HolderRef::Entity(e.actor.clone())),
                    cause: CauseKind::Ability,
                    emitter: Some(format!("{}.posture", doc.statuses[index].id)),
                    components: vec![RawComponent {
                        amount,
                        natures,
                        polarity: Polarity::Subtract,
                        bar: Some(bar),
                    }],
                    contact: None,
                    relative_speed: None,
                    depth: 0,
                };
                let bodies = self.influence_bodies(&[]);
                let _ = self.resolve_influence(packet, &bodies, false);
            }
        }
        if f.kind == pg::DefenseKind::Parry
            && let Some(r) = &f.riposte_status
            && let Some(si) = doc.statuses.iter().position(|s| &s.id == r)
        {
            self.apply_status(&e.actor, si, Some(target), None);
        }
        if f.consume {
            let id = doc.statuses[index].id.clone();
            self.remove_statuses(target, "consumed", |s| s.id == id);
        }
    }

    /// Fire the roots of combo step `step`: `combo {step}` stages and `recast` ones.
    fn fire_combo(&mut self, execution: u64, step: u8) {
        let Some(i) = self.execution_index(execution) else {
            return;
        };
        let p = self.programs.executions[i].program;
        let roots: Vec<usize> = self.programs.compiled[p]
            .roots
            .iter()
            .copied()
            .filter(|&s| match self.programs.effective[p].stages[s].when {
                Trigger::Combo { step: want } => want == step,
                Trigger::Recast => true,
                _ => false,
            })
            .collect();
        let e = &self.programs.executions[i];
        let caster = self.entity_position(&e.actor).unwrap_or(Vec3::ZERO);
        let selection = Selection {
            point: e.point.unwrap_or(caster),
            direction: e.direction,
            targets: e.target.iter().cloned().collect(),
            ..Default::default()
        };
        for s in roots {
            self.fire(execution, s, 1, selection.clone(), 0., 0.);
        }
    }

    /// Whose grants and controls an actor uses: its own, else (spawned) its
    /// template's.
    pub(crate) fn grant_entity<'a>(&'a self, actor: &'a str) -> &'a str {
        let index = &self.programs.by_entity;
        match self.programs.spawned.get(actor) {
            Some(t)
                if !index.grants.contains_key(actor) && !index.controls.contains_key(actor) =>
            {
                t
            }
            _ => actor,
        }
    }

    /// The execution an actor is charging, casting or channelling, if any:
    /// what its presentation shows as a cast.
    pub(crate) fn program_casting(&self, actor: &str) -> Option<u64> {
        self.programs
            .executions
            .iter()
            .find(|e| {
                e.actor == actor && matches!(e.mode, Mode::Charging { .. } | Mode::Channel { .. })
            })
            .map(|e| e.id)
    }

    /// Resolve a stage's selector.
    fn select(
        &self,
        e: &Execution,
        stage: usize,
        inherited: &Selection,
        aimed: Option<pg::aim::Aimed>,
    ) -> Selection {
        let mut selection = self.select_unaimed(e, stage, inherited, aimed.as_ref());
        if let Some(a) = aimed {
            selection.direction = a.direction;
            if matches!(self.programs.effective[e.program].stages[stage].select, Selector::Inherit)
                && let Some(point) = a.point
            {
                selection.point = point;
            }
            selection.follow = a.follow;
            selection.origin = a.origin;
        }
        selection
    }

    /// A stage's selector, with an aim's point and direction standing for the
    /// activation's.
    fn select_unaimed(
        &self,
        e: &Execution,
        stage: usize,
        inherited: &Selection,
        aimed: Option<&pg::aim::Aimed>,
    ) -> Selection {
        let (e_point, e_direction) = match aimed {
            Some(a) => (a.point.or(e.point), a.direction),
            None => (e.point, e.direction),
        };
        let p = &self.programs.effective[e.program];
        let caster = self.entity_position(&e.actor).unwrap_or(Vec3::ZERO);
        let target_point = e.target.as_ref().and_then(|t| self.entity_position(t));
        let world = |s: &Self, dead: bool| -> Vec<(String, Vec3)> {
            let mut out = Vec::new();
            for (a, &index) in s.actors.actors.iter().enumerate() {
                if s.vitality.dead(a) != dead {
                    continue;
                }
                let id = &s.scene.entities[index as usize].id;
                if let Some(pos) = s.entity_position(id) {
                    out.push((id.clone(), pos));
                }
            }
            out
        };
        match &p.stages[stage].select {
            Selector::Inherit => inherited.clone(),
            Selector::Caster => Selection {
                point: caster,
                direction: e_direction,
                targets: vec![e.actor.clone()],
                ..Default::default()
            },
            Selector::Target => Selection {
                point: target_point.unwrap_or(inherited.point),
                direction: e_direction,
                targets: e.target.iter().cloned().collect(),
                ..Default::default()
            },
            Selector::Point => Selection {
                point: e_point.or(target_point).unwrap_or(inherited.point),
                direction: e_direction,
                targets: vec![],
                ..Default::default()
            },
            Selector::Direction => Selection {
                point: caster,
                direction: e_direction,
                targets: vec![],
                ..Default::default()
            },
            Selector::Query { center, filter, .. } => {
                let c = match center {
                    Center::Inherit => inherited.point,
                    Center::Caster => caster,
                    Center::Target => target_point.unwrap_or(inherited.point),
                    Center::Point => e_point.or(target_point).unwrap_or(inherited.point),
                };
                let direction = inherited.direction;
                let shape = self.programs.compiled[e.program].queries[stage]
                    .clone()
                    .expect("compiled query");
                Selection {
                    point: c,
                    direction,
                    targets: self.query(
                        &e.actor,
                        &*shape,
                        c,
                        direction,
                        filter,
                        &world(self, filter.dead),
                        &[],
                    ),
                    ..Default::default()
                }
            }
        }
    }

    /// No fixed or dynamic body (that blocks vision) crosses the segment;
    /// `ignore` are the ends' own bodies.
    pub(crate) fn line_clear(&self, from: Vec3, to: Vec3, ignore: &[&str]) -> bool {
        !self.scene.entities.iter().any(|e| {
            matches!(e.body, Some(BodyKind::Fixed | BodyKind::Dynamic))
                && e.blocks_vision != Some(false)
                && !ignore.contains(&e.id.as_str())
                && self
                    .entity_position(&e.id)
                    .is_some_and(|c| crate::perception::segment_intersects_entity(from, to, e, c))
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn query(
        &self,
        caster: &str,
        shape: &dyn ShapeOp,
        center: Vec3,
        direction: Vec3,
        filter: &pg::Filter,
        candidates: &[(String, Vec3)],
        exclude: &[String],
    ) -> Vec<String> {
        let caster_slot = self.actor_slot_by_id(caster);
        let mut found: Vec<(f32, &String)> = candidates
            .iter()
            .filter(|(id, p)| {
                (filter.include_caster || id != caster)
                    && !exclude.contains(id)
                    && shape.contains(center, direction.normalize_or(Vec3::Z), *p)
                    && filter.status.as_ref().is_none_or(|s| {
                        self.carries_status(id, s, filter.status_by_caster.then_some(caster))
                    })
                    && (!filter.line_of_sight || self.line_clear(center, *p, &[caster, id]))
                    && filter
                        .component
                        .as_ref()
                        .is_none_or(|c| self.component(id, c).is_some())
                    && (!filter.summoned_by_caster
                        || self
                            .programs
                            .summons
                            .iter()
                            .any(|s| s.entity == *id && s.owner == caster))
                    && filter.health.is_none_or(|[lo, hi]| {
                        let h = self.health_share(id) as f32;
                        lo <= h && h <= hi
                    })
                    && filter.facing_degrees.is_none_or(|[lo, hi]| {
                        let from = self.entity_position(caster).unwrap_or(center);
                        let a = self.facing_angle(id, from) as f32;
                        lo <= a && a <= hi
                    })
                    && filter.relation.is_none_or(|r| {
                        caster_slot
                            .zip(self.actor_slot_by_id(id))
                            .is_some_and(|(a, b)| {
                                a == b && r == crate::targeting::Attitude::Allied
                                    || self.actors.attitude(a, b) == r
                            })
                    })
            })
            .map(|(id, p)| (p.distance(center), id))
            .collect();
        found.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(b.1)));
        found
            .into_iter()
            .take(filter.max_targets as usize)
            .map(|(_, id)| id.clone())
            .collect()
    }

    /// Fire one stage: budget, selection, carrier, immediate deliveries, listeners.
    fn fire(
        &mut self,
        execution: u64,
        stage: usize,
        depth: u8,
        inherited: Selection,
        previous: f64,
        magnitude: f64,
    ) {
        let Some(i) = self.execution_index(execution) else {
            return;
        };
        let p = self.programs.executions[i].program;
        let budget = self.programs.effective[p].budget;
        let live = self
            .programs
            .runs
            .iter()
            .filter(|r| r.execution == execution)
            .count();
        let over = depth > budget.max_depth
            || self.programs.executions[i].fired >= budget.max_runs
            || live >= budget.max_live as usize
            || self.programs.runs.len() >= pg::MAX_RUNS
            || self.programs.firings_this_tick >= pg::MAX_FIRINGS_PER_TICK;
        let stage_id = self.programs.effective[p].stages[stage].id.clone();
        if over {
            self.programs.dropped_firings += 1;
            let e = e_clone(&self.programs.executions[i]);
            return self.program_event(EventKind::BudgetExceeded, &e, |ev| {
                ev.stage = Some(stage_id)
            });
        }
        self.programs.firings_this_tick += 1;
        self.programs.executions[i].fired += 1;
        let aimed = self.stage_aim(i, stage, &inherited);
        let e = e_clone(&self.programs.executions[i]);
        let selection = self.select(&e, stage, &inherited, aimed);
        self.programs.next_run += 1;
        let run_id = self.programs.next_run;
        let prefix = format!("pg{}.{}.{}", e.id, stage_id, run_id);
        let carrier = self.programs.compiled[p].carriers[stage].clone();
        let attributes = (
            self.influence_attributes(&HolderRef::Entity(e.actor.clone())),
            None::<BTreeMap<String, f64>>,
        );
        let rng = std::cell::Cell::new(e.rng);
        let launched = {
            let program = [e.charge, magnitude, previous];
            let value_cx = value::EmitContext {
                mass: None,
                relative_speed: None,
                causer: attributes.0.as_ref(),
                instigator: attributes.0.as_ref(),
                target: None,
                program,
                params: Some(&e.params.values),
                geometry: self.caster_geometry(&e.actor),
                rng: Some(&rng),
            };
            let actor = e.actor.clone();
            let rewind = e.inputs.seen_tick;
            let mut world = SimWorld { sim: self, rewind };
            carrier.launch(
                &mut world,
                &LaunchCx {
                    caster: &actor,
                    selection: &selection,
                    prefix: &prefix,
                    value: &value_cx,
                },
            )
        };
        if let Some(x) = self.execution_index(e.id) {
            self.programs.executions[x].rng = rng.get();
        }
        let launched = match launched {
            Ok(l) => l,
            Err(err) => {
                return self.program_event(EventKind::Rejected, &e, |ev| {
                    ev.stage = Some(stage_id);
                    ev.reason = Some(err.to_string());
                });
            }
        };
        self.program_event(EventKind::Stage, &e, |ev| {
            ev.stage = Some(stage_id.clone());
            ev.targets = selection.targets.clone();
            ev.point = Some(selection.point.to_array());
            ev.value = magnitude;
        });
        // A root stage sounds at the caster (a cast); an armed one where it acts.
        if let Some(stimulus) = self.programs.effective[p].stages[stage].stimulus.clone() {
            let root = self.programs.compiled[p].roots.contains(&stage);
            let at = if root {
                self.entity_position(&e.actor).unwrap_or(selection.point)
            } else {
                selection.point
            };
            let origin = format!("{}.{stage_id}", self.programs.effective[p].id);
            self.emit_stimulus(&stimulus, at, &e.actor, origin);
        }
        // Event and condition listeners armed by this stage.
        let tick = self.tick;
        let next: Vec<usize> = self.programs.effective[p].stages[stage]
            .next
            .iter()
            .filter_map(|n| self.programs.effective[p].stage(n))
            .collect();
        for child in next {
            let until = match &self.programs.effective[p].stages[child].when {
                Trigger::Event { .. } => None,
                Trigger::Condition { within_ticks, .. } => Some(tick + u64::from(*within_ticks)),
                _ => continue,
            };
            if let Some(ex) = self.programs.executions.get_mut(i) {
                ex.listeners.push(Listener {
                    stage: child,
                    depth: depth + 1,
                    selection: selection.clone(),
                    previous,
                    until,
                });
            }
        }
        let (left, every) = match &launched.persist {
            Persist::Pulses { count, every, .. } => (*count, *every),
            Persist::Chain { jumps, delay, .. } => (u32::from(*jumps), *delay),
            Persist::Sweep { ticks, start, .. } => (*ticks, *start),
            Persist::None | Persist::Flight { .. } => (0, 0),
        };
        let sweep = matches!(launched.persist, Persist::Sweep { .. });
        self.programs.runs.push(Run {
            id: run_id,
            execution,
            stage,
            depth,
            selection: selection.clone(),
            previous,
            bodies: launched.bodies,
            persist: launched.persist,
            next: tick + u64::from(every),
            left,
            pulses: 0,
            visited: if sweep {
                vec![]
            } else {
                selection.targets.iter().take(1).cloned().collect()
            },
            factor: 1.,
        });
        for d in launched.deliveries {
            self.deliver(run_id, d, false);
        }
    }

    /// Apply a stage's effects to one delivery, then fire `after` (and `impact`) stages.
    fn deliver(&mut self, run_id: u64, delivery: Delivery, impact: bool) {
        let Some(ri) = self.programs.runs.iter().position(|r| r.id == run_id) else {
            return;
        };
        let (execution, stage, depth, previous) = {
            let r = &self.programs.runs[ri];
            (r.execution, r.stage, r.depth, r.previous)
        };
        let Some(i) = self.execution_index(execution) else {
            return;
        };
        let e = e_clone(&self.programs.executions[i]);
        self.programs.delivering_chain = e.chain;
        let p = e.program;
        let program_id = self.programs.effective[p].id.clone();
        let stage_id = self.programs.effective[p].stages[stage].id.clone();
        let caster_attributes = self.influence_attributes(&HolderRef::Entity(e.actor.clone()));
        let program_values = [e.charge, delivery.magnitude, previous];
        let mut actions = Vec::new();
        let rng = std::cell::Cell::new(e.rng);
        {
            let attributes = (caster_attributes.clone(), None::<BTreeMap<String, f64>>);
            let geometry = self.delivery_geometry(
                &e.actor,
                &delivery,
                delivery.targets.first().map(String::as_str),
            );
            let cx = self.value_context(
                &attributes,
                program_values,
                delivery.mass,
                delivery.speed,
                &e.params,
                geometry,
                Some(&rng),
            );
            for op in &self.programs.compiled[p].effects[stage] {
                op.actions(&cx, &mut actions);
            }
        }
        let mut applied = 0f64;
        let mut packets = Vec::new();
        for action in actions {
            match action {
                Action::Influence { components } => {
                    let Some(c) = self.influence.compiled.clone() else {
                        continue;
                    };
                    for target in &delivery.targets {
                        let holder = HolderRef::Entity(target.clone());
                        let attributes = (
                            caster_attributes.clone(),
                            self.influence_attributes(&holder),
                        );
                        let geometry = self.delivery_geometry(&e.actor, &delivery, Some(target));
                        let cx = self.value_context(
                            &attributes,
                            program_values,
                            delivery.mass,
                            delivery.speed,
                            &e.params,
                            geometry,
                            Some(&rng),
                        );
                        let mut raw: Vec<RawComponent> = components
                            .iter()
                            .filter_map(|comp| {
                                Some(RawComponent {
                                    amount: value::units(comp.amount.eval(&cx)),
                                    natures: c
                                        .natures
                                        .mask(
                                            comp.natures_param
                                                .as_ref()
                                                .and_then(|n| e.params.natures.get(n))
                                                .unwrap_or(&comp.natures),
                                        )
                                        .ok()?,
                                    polarity: comp.polarity,
                                    bar: comp
                                        .bar
                                        .as_ref()
                                        .and_then(|b| c.bar_index.get(b).copied()),
                                })
                            })
                            .filter(|r| r.amount > 0)
                            .collect();
                        self.defend(&e, target, &mut raw, &c);
                        if raw.is_empty() {
                            continue;
                        }
                        let packet = Packet {
                            target: holder,
                            causer: Some(match &delivery.body {
                                Some(b) => HolderRef::Body(b.clone()),
                                None => HolderRef::Entity(e.actor.clone()),
                            }),
                            instigator: Some(HolderRef::Entity(e.actor.clone())),
                            cause: CauseKind::Ability,
                            emitter: Some(format!("{program_id}.{stage_id}")),
                            components: raw,
                            contact: impact.then_some(delivery.point),
                            relative_speed: delivery.speed,
                            depth: 0,
                        };
                        let bodies = self.influence_bodies(&[]);
                        if let Ok(receipts) =
                            self.resolve_influence(packet, &bodies, false)
                        {
                            for r in receipts.iter().take(1) {
                                applied +=
                                    r.components.iter().map(|c| c.applied as f64).sum::<f64>();
                                packets.push(r.packet);
                            }
                        }
                    }
                }
                Action::Impulse {
                    strength,
                    direction,
                } => {
                    for target in &delivery.targets {
                        let Some(&h) = self.handles.get(target) else {
                            continue;
                        };
                        if !self.bodies[h].is_dynamic() {
                            continue;
                        }
                        let p = self.entity_position(target).unwrap_or(delivery.point);
                        let dir = match direction {
                            pg::PushDirection::Away => {
                                (p - delivery.point + Vec3::Y * 0.3).normalize_or(Vec3::Y)
                            }
                            pg::PushDirection::Along => delivery.direction.normalize_or(Vec3::Z),
                            pg::PushDirection::Up => Vec3::Y,
                        };
                        let v = dir * strength as f32;
                        self.bodies[h].apply_impulse(vector![v.x, v.y, v.z], true);
                    }
                }
                Action::Reel { stage: s, speed } => {
                    let Some(k) = self.programs.effective[p].stage(&s) else {
                        continue;
                    };
                    let rope = self
                        .programs
                        .runs
                        .iter()
                        .filter(|r| r.execution == execution && r.stage == k)
                        .find_map(|r| r.bodies.first().cloned())
                        .map(|b| format!("{b}.rope"));
                    if let Some(rope) = rope {
                        let _ =
                            self.queue_mechanics(crate::mechanics::Action::Reel { rope, speed });
                    }
                }
                Action::Status { status, ticks } => {
                    let Some(k) = self
                        .programs
                        .document
                        .statuses
                        .iter()
                        .position(|s| s.id == status)
                    else {
                        continue;
                    };
                    for target in &delivery.targets {
                        if self.apply_status(target, k, Some(&e.actor), ticks) {
                            applied += 1.;
                        }
                    }
                }
                Action::Dispel { tags, max } => {
                    for target in &delivery.targets {
                        let doc = &self.programs.document;
                        let mut ids: Vec<u64> = self
                            .programs
                            .statuses
                            .iter()
                            .filter(|s| {
                                s.target == *target
                                    && doc.statuses[s.status].tags.iter().any(|t| tags.contains(t))
                            })
                            .map(|s| s.id)
                            .collect();
                        // Newest first.
                        ids.sort_unstable_by(|a, b| b.cmp(a));
                        if let Some(m) = max {
                            ids.truncate(m as usize);
                        }
                        applied += self.remove_status_instances(target, "dispelled", &ids) as f64;
                    }
                }
                Action::Steal { tags, max } => {
                    for target in &delivery.targets {
                        applied += self.steal_statuses(&e.actor, target, &tags, max) as f64;
                    }
                }
                Action::Cooldown {
                    programs,
                    change_ticks,
                } => {
                    for target in &delivery.targets {
                        applied += self.change_cooldowns(target, &programs, change_ticks) as f64;
                    }
                }
                Action::Board { vehicle, seat } => {
                    for target in &delivery.targets {
                        applied += f64::from(u8::from(self.board(
                            target,
                            vehicle.as_deref(),
                            seat.as_deref(),
                        )));
                    }
                }
                Action::Alight => {
                    for target in &delivery.targets {
                        applied += f64::from(u8::from(self.alight(target)));
                    }
                }
                Action::Taunt { ticks } => {
                    applied += self.taunt(&e.actor, &delivery.targets, ticks) as f64;
                }
                Action::Tame { ticks, limit } => {
                    applied += self.tame(&e, &delivery.targets, ticks, limit) as f64;
                }
                Action::Revive { units } => {
                    let source = self.actor_slot_by_id(&e.actor);
                    for target in &delivery.targets {
                        let (Some(a), Some(s)) = (self.actor_slot_by_id(target), source) else {
                            continue;
                        };
                        if self.vitality.revive(
                            a as usize,
                            units.unwrap_or(i64::MAX),
                            self.tick,
                            &self.actors,
                            s as usize,
                            e.id,
                        ) {
                            applied += 1.;
                        }
                    }
                }
                Action::Displace { who, motion } => {
                    if self.displace(
                        &e.actor,
                        who,
                        &motion,
                        delivery.point,
                        delivery.direction,
                        &delivery.targets,
                    ) {
                        applied += 1.;
                    }
                }
                Action::Stimulus(stimulus) => {
                    let origin = format!("{}.{stage_id}", self.programs.effective[e.program].id);
                    if self.emit_stimulus(&stimulus, delivery.point, &e.actor, origin) {
                        applied += 1.;
                    }
                }
                Action::Interrupt => {
                    applied += self.interrupt(&e.actor, &delivery.targets);
                }
                Action::Field { field, ticks } => {
                    if let Some(def) = self
                        .programs
                        .document
                        .fields
                        .iter()
                        .position(|f| f.id == field)
                    {
                        let made = self.create_field(
                            def,
                            delivery.point,
                            ticks,
                            Some(e.actor.clone()),
                            "effect",
                        );
                        applied += f64::from(u8::from(made.is_some()));
                    }
                }
                Action::Wind(wind) => {
                    use crate::wind::emitters::Anchor;
                    let base = format!("{program_id}.{stage_id}.{}", e.id);
                    let entity = |entity: &str| Anchor::Entity {
                        entity: entity.into(),
                        socket: None,
                        offset: wind.offset,
                        direction: wind.direction,
                    };
                    let placed: Vec<(String, Anchor)> = match wind.attach {
                        pg::WindAttach::Point => {
                            let d = delivery.direction.as_dvec3().normalize_or(glam::DVec3::NEG_Z);
                            vec![(
                                base,
                                Anchor::Point {
                                    position: delivery.point.as_dvec3().to_array(),
                                    direction: d.to_array(),
                                },
                            )]
                        }
                        pg::WindAttach::Caster => vec![(base, entity(&e.actor))],
                        pg::WindAttach::Targets => delivery
                            .targets
                            .iter()
                            .take(8)
                            .map(|t| (format!("{base}.{t}"), entity(t)))
                            .collect(),
                    };
                    for (id, anchor) in placed {
                        if self.emit_wind(wind.emitter(id, anchor)).is_ok() {
                            applied += 1.;
                        }
                    }
                }
                Action::Give { item, count } => {
                    for target in &delivery.targets {
                        applied += f64::from(self.add_items(target, &item, count, "give"));
                    }
                }
                Action::Component { component, value } => {
                    for target in &delivery.targets {
                        match self.apply_component(target, &component, value.clone()) {
                            Ok(()) => applied += 1.,
                            Err(err) => {
                                let ev = e.clone_shallow();
                                self.program_event(EventKind::Rejected, &ev, |x| {
                                    x.stage = Some(stage_id.clone());
                                    x.reason = Some(format!("component:{}", err.message));
                                });
                            }
                        }
                    }
                }
                Action::Build { structure } => {
                    match self.build(&e.actor, &structure, delivery.point, delivery.direction) {
                        None => applied += 1.,
                        Some(why) => {
                            let ev = e.clone_shallow();
                            self.program_event(EventKind::Rejected, &ev, |x| {
                                x.stage = Some(stage_id.clone());
                                x.reason = Some(format!("build:{why}"));
                                x.point = Some(delivery.point.to_array());
                            });
                        }
                    }
                }
                Action::Summon {
                    template,
                    count,
                    ticks,
                    limit,
                } => {
                    applied +=
                        self.summon(&e, &template, count, ticks, limit, delivery.point) as f64;
                }
                Action::Transfer { from, to, amount } => {
                    for target in &delivery.targets {
                        applied += self.transfer_bars(target, &from, &to, amount) as f64;
                    }
                }
                Action::Signal { name } => {
                    let ev = e.clone_shallow();
                    self.program_event(EventKind::Signal, &ev, |x| {
                        x.stage = Some(stage_id.clone());
                        x.reason = Some(name.clone());
                        x.point = Some(delivery.point.to_array());
                    });
                    self.signal_listeners(&name, e.base, &e.actor, &delivery);
                    // Fire listeners waiting for this name.
                    let Some(i) = self.execution_index(execution) else {
                        continue;
                    };
                    let mut fire = Vec::new();
                    let listeners = std::mem::take(&mut self.programs.executions[i].listeners);
                    let mut keep = Vec::new();
                    for l in listeners {
                        match &self.programs.effective[p].stages[l.stage].when {
                            Trigger::Event { name: n } if *n == name => fire.push(l),
                            _ => keep.push(l),
                        }
                    }
                    self.programs.executions[i].listeners = keep;
                    for l in fire {
                        let selection = Selection {
                            point: delivery.point,
                            direction: delivery.direction,
                            targets: delivery.targets.clone(),
                            normal: delivery.normal,
                            incoming: delivery.incoming,
                            ..Default::default()
                        };
                        self.fire(
                            execution,
                            l.stage,
                            l.depth,
                            selection,
                            l.previous,
                            delivery.magnitude,
                        );
                    }
                }
            }
        }
        if let Some(x) = self.execution_index(execution) {
            self.programs.executions[x].rng = rng.get();
        }
        self.program_event(EventKind::Delivered, &e, |ev| {
            ev.stage = Some(stage_id.clone());
            ev.targets = delivery.targets.clone();
            ev.point = Some(delivery.point.to_array());
            ev.value = applied;
            ev.packets = packets.clone();
        });
        if e.chain > 0 {
            for packet in packets {
                self.programs.chain_packets.insert(packet, e.chain);
            }
        }
        self.programs.delivering_chain = 0;
        // After / impact children.
        let next: Vec<usize> = self.programs.effective[p].stages[stage]
            .next
            .iter()
            .filter_map(|n| self.programs.effective[p].stage(n))
            .collect();
        let selection = Selection {
            point: delivery.point,
            direction: delivery.direction,
            targets: delivery.targets.clone(),
            normal: delivery.normal,
            incoming: delivery.incoming,
            ..Default::default()
        };
        for child in next {
            let fires = match &self.programs.effective[p].stages[child].when {
                Trigger::After => true,
                Trigger::Impact { min_speed, hit } => {
                    impact
                        && delivery.speed.unwrap_or(0.) >= *min_speed
                        && match hit {
                            Hit::Any => true,
                            Hit::Actor => delivery.targets.iter().any(|t| self.is_actor(t)),
                            Hit::Surface => !delivery.targets.iter().any(|t| self.is_actor(t)),
                        }
                }
                _ => false,
            };
            if fires {
                self.fire(
                    execution,
                    child,
                    depth + 1,
                    selection.clone(),
                    applied,
                    delivery.magnitude,
                );
            }
        }
    }

    /// Volume/aura pulses, chain jumps and run lifetimes.
    fn program_runs(&mut self) {
        let tick = self.tick;
        let ids: Vec<u64> = self.programs.runs.iter().map(|r| r.id).collect();
        for id in ids {
            let Some(ri) = self.programs.runs.iter().position(|r| r.id == id) else {
                continue;
            };
            let r = &self.programs.runs[ri];
            if r.left == 0 || tick < r.next {
                continue;
            }
            let Some(ei) = self.execution_index(r.execution) else {
                continue;
            };
            let actor = self.programs.executions[ei].actor.clone();
            let candidates: Vec<(String, Vec3)> = {
                let world = SimWorld {
                    sim: self,
                    rewind: None,
                };
                world.actors()
            };
            let r = &self.programs.runs[ri];
            let delivery = match &r.persist {
                Persist::Pulses {
                    every,
                    shape,
                    filter,
                    anchor,
                    trap,
                    ..
                } => {
                    let trap = *trap;
                    let center = match anchor {
                        Ok(p) => Some(*p),
                        Err(entity) => self.entity_position(entity),
                    };
                    let every = *every;
                    let Some(center) = center else {
                        self.programs.runs[ri].left = 0;
                        continue;
                    };
                    let targets = self.query(
                        &actor,
                        &**shape,
                        center,
                        r.selection.direction,
                        filter,
                        &candidates,
                        &[],
                    );
                    let pulses = r.pulses + 1;
                    let rr = &mut self.programs.runs[ri];
                    rr.left -= 1;
                    rr.pulses = pulses;
                    rr.next = tick + u64::from(every);
                    // A trap waits armed and silent until someone steps in.
                    if let Some((arm, uses)) = trap {
                        let Persist::Pulses { trap, .. } = &mut rr.persist else {
                            unreachable!()
                        };
                        if arm > 0 {
                            *trap = Some((arm - 1, uses));
                            continue;
                        }
                        if targets.is_empty() {
                            continue;
                        }
                        *trap = Some((0, uses - 1));
                        if uses <= 1 {
                            rr.left = 0;
                        }
                    }
                    Delivery {
                        point: center,
                        direction: rr.selection.direction,
                        targets,
                        magnitude: f64::from(pulses),
                        ..Default::default()
                    }
                }
                Persist::Chain {
                    radius,
                    falloff,
                    delay,
                    filter,
                    ..
                } => {
                    let last = r.visited.last().cloned();
                    let from = last.as_deref().and_then(|l| self.entity_position(l));
                    let Some(from) = from else {
                        self.programs.runs[ri].left = 0;
                        continue;
                    };
                    let sphere = SphereShape(*radius);
                    let mut f = filter.clone();
                    f.max_targets = 1;
                    let (falloff, delay) = (*falloff, *delay);
                    let next =
                        self.query(&actor, &sphere, from, Vec3::Z, &f, &candidates, &r.visited);
                    let rr = &mut self.programs.runs[ri];
                    let Some(next) = next.into_iter().next() else {
                        rr.left = 0;
                        continue;
                    };
                    rr.left -= 1;
                    rr.next = tick + u64::from(delay);
                    rr.factor *= falloff;
                    rr.visited.push(next.clone());
                    let point = candidates
                        .iter()
                        .find(|c| c.0 == next)
                        .map_or(from, |c| c.1);
                    Delivery {
                        point,
                        direction: (point - from).normalize_or(Vec3::Z),
                        targets: vec![next],
                        magnitude: rr.factor,
                        ..Default::default()
                    }
                }
                Persist::Sweep {
                    path,
                    radius,
                    filter,
                    last,
                    ..
                } => {
                    let (path, radius, filter, last) =
                        (path.clone(), *radius, filter.clone(), *last);
                    let aim = r.selection.direction;
                    let total = r.pulses + r.left;
                    let t = if total < 2 {
                        0.
                    } else {
                        r.pulses as f32 / (total - 1) as f32
                    };
                    let Some(now) = self.sweep_point(&actor, &path, aim, t) else {
                        self.programs.runs[ri].left = 0;
                        continue;
                    };
                    let from = last.unwrap_or(now);
                    let segment = SegmentShape(from, now, radius);
                    let visited = r.visited.clone();
                    let targets =
                        self.query(&actor, &segment, now, aim, &filter, &candidates, &visited);
                    let rr = &mut self.programs.runs[ri];
                    rr.left -= 1;
                    rr.next = tick + 1;
                    rr.pulses += 1;
                    if let Persist::Sweep { last, .. } = &mut rr.persist {
                        *last = Some(now);
                    }
                    if targets.is_empty() {
                        continue;
                    }
                    rr.visited.extend(targets.iter().cloned());
                    Delivery {
                        point: now,
                        direction: (now - from).normalize_or(aim),
                        targets,
                        magnitude: 1.,
                        ..Default::default()
                    }
                }
                Persist::None | Persist::Flight { .. } => continue,
            };
            self.deliver(id, delivery, false);
        }
        self.flight_stimuli();
        // Runs end when nothing is carried any more.
        self.programs
            .runs
            .retain(|r| !r.bodies.is_empty() || r.left > 0);
    }

    pub fn inspect_programs(&self) -> Json {
        let r = &self.programs;
        let mode = |m: &Mode| match m {
            Mode::Charging { since } => json!({"kind":"charging","since":since}),
            Mode::Channel { since, next } => {
                json!({"kind":"channel","since":since,"next_pulse":next})
            }
            Mode::Toggle { next } => json!({"kind":"toggle","next_pulse":next}),
            Mode::Recast { until, left } => json!({"kind":"recast","until":until,"left":left}),
            Mode::Combo { until, step } => json!({"kind":"combo","until":until,"step":step}),
            Mode::Done => json!({"kind":"done"}),
        };
        json!({
            "active": r.is_active(),
            "document": r.document,
            "registry": reg::registry().names(),
            "executions": r.executions.iter().map(|e| json!({
                "id": e.id, "program": r.effective[e.program].id, "actor": e.actor,
                "target": e.target, "charge": e.charge, "seed": e.seed, "mode": mode(&e.mode), "stage_runs": e.fired,
                "listeners": e.listeners.iter().map(|l| r.effective[e.program].stages[l.stage].id.clone()).collect::<Vec<_>>(),
            })).collect::<Vec<_>>(),
            "runs": r.runs.iter().map(|x| {
                let program = r.executions.iter().find(|e| e.id == x.execution).map(|e| e.program);
                json!({"id": x.id, "execution": x.execution,
                    "stage": program.map(|p| r.effective[p].stages[x.stage].id.clone()),
                    "depth": x.depth, "bodies": x.bodies, "remaining": x.left, "visited": x.visited})
            }).collect::<Vec<_>>(),
            "cooldowns": r.actors.iter().map(|(a, s)| (a.clone(), json!({
                "programs": s.ready.iter().map(|(p, t)| (r.document.programs[*p].id.clone(), *t)).collect::<BTreeMap<_, _>>(),
                "global": s.global, "tags": s.tags,
                "charges": s.charges.iter().map(|(p, c)| (r.document.programs[*p].id.clone(), json!({"stored":c.0,"next":c.1}))).collect::<BTreeMap<_, _>>(),
            }))).collect::<BTreeMap<_, _>>(),
            "events": r.events.iter().rev().take(32).collect::<Vec<_>>(),
            "last_event": r.sequence,
            "dropped": {"events": r.dropped_events, "firings": r.dropped_firings, "reactions": r.dropped_reactions, "fields": r.dropped_fields},
            "profile": r.profile.inspect(),
            "forms": self.inspect_forms(),
            "live": {"executions": r.executions.len(), "runs": r.runs.len(), "statuses": r.statuses.len(),
                     "fields": r.fields.len(), "summons": r.summons.len(), "motions": r.motions.len()},
            "fields": self.inspect_fields(),
            "inventories": r.inventories.iter().map(|(a, v)| (a.clone(), json!({"stacks": v.stacks, "equipped": v.equipped}))).collect::<BTreeMap<_, _>>(),
            "kicks": r.kicks.iter().map(|(a, (k, _))| (a.clone(), k.to_vec())).collect::<BTreeMap<_, _>>(),
            "loose": r.loose.iter().map(|(b, (item, count))| json!({"body": b, "item": item, "count": count})).collect::<Vec<_>>(),
            "summons": r.summons.iter().map(|x| json!({"entity": x.entity, "owner": x.owner, "until": x.until, "order": x.order})).collect::<Vec<_>>(),
            "passives": r.passives.iter().map(|(a, p)| json!({"actor": a, "program": r.document.programs[*p].id})).collect::<Vec<_>>(),
            "requests_total": r.requests_total,
            "equipped": r.equipped,
            "statuses": r.statuses.iter().map(|x| json!({
                "status": r.document.statuses[x.status].id, "target": x.target,
                "instigator": x.instigator, "stacks": x.stacks, "since": x.since, "until": x.until,
            })).collect::<Vec<_>>(),
            "motions": r.motions.iter().map(|m| json!({"actor": m.actor, "velocity": m.velocity.to_array(), "until": m.until})).collect::<Vec<_>>(),
            "variants": r.variants.iter().map(|(b, p)| json!({"program": r.document.programs[*b].id, "patches": p})).collect::<Vec<_>>(),
            "tick": self.tick,
        })
    }
}

/// Points within a radius of a segment (a sweep's path this tick).
struct SegmentShape(Vec3, Vec3, f32);
impl ShapeOp for SegmentShape {
    fn contains(&self, _: Vec3, _: Vec3, p: Vec3) -> bool {
        let (a, b) = (self.0, self.1);
        let ab = b - a;
        let t = if ab.length_squared() < 1e-8 {
            0.
        } else {
            ((p - a).dot(ab) / ab.length_squared()).clamp(0., 1.)
        };
        p.distance(a + ab * t) <= self.2
    }
}

struct SphereShape(f32);
impl ShapeOp for SphereShape {
    fn contains(&self, c: Vec3, _: Vec3, p: Vec3) -> bool {
        p.distance(c) <= self.0
    }
}

/// Copy of an execution's identity for events (listeners are not copied).
fn e_clone(e: &Execution) -> Box<Execution> {
    Box::new(Execution {
        id: e.id,
        program: e.program,
        base: e.base,
        source: e.source.clone(),
        params: e.params.clone(),
        actor: e.actor.clone(),
        target: e.target.clone(),
        point: e.point,
        direction: e.direction,
        charge: e.charge,
        mode: e.mode,
        fired: e.fired,
        listeners: vec![],
        aim: e.aim.clone(),
        chain: e.chain,
        seed: e.seed,
        rng: e.rng,
        inputs: e.inputs.clone(),
        frozen: vec![],
        pushed: e.pushed,
    })
}
impl Execution {
    fn clone_shallow(&self) -> Box<Execution> {
        e_clone(self)
    }
}
