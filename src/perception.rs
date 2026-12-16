//! Sensor observations and bounded pursuit memory. Navigation only receives known goals.
use crate::{
    model::{AreaSearch, Awareness, Entity, FIXED_DT, NpcConfig, Scene},
    navigation::{NavGoal, NavState},
};
use glam::{Vec2, Vec3};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Opt-in spherical field of view. Yaw/FOV/range reuse the awareness policy.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, schemars::JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct SpatialVision {
    pub initial_pitch_degrees: f32,
    pub follow_movement: bool,
}
impl SpatialVision {
    pub fn validate(self) -> crate::model::Result<()> {
        if !self.initial_pitch_degrees.is_finite()
            || !(-90. ..=90.).contains(&self.initial_pitch_degrees)
        {
            return Err(crate::model::invalid(
                "Spatial vision pitch must be in [-90,90] degrees",
            ));
        }
        Ok(())
    }
}

pub fn view_direction(yaw: f32, pitch: f32) -> Vec3 {
    let (sy, cy) = yaw.to_radians().sin_cos();
    let (sp, cp) = pitch.to_radians().sin_cos();
    Vec3::new(sy * cp, sp, -cy * cp)
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, schemars::JsonSchema, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    Unaware,
    Pursuing,
    Investigating,
    Exploring,
    Searching,
    Lost,
    Disabled,
    Dead,
    Suspended,
}
#[derive(Debug, Clone, Copy, Serialize, Deserialize, schemars::JsonSchema, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Source {
    Vision,
    Omniscient,
    Sound,
    Report,
    /// A program's sight stimulus (a flash): a point seen, not an actor.
    Flash,
    /// An actor revealed by a mark status shared with this NPC: confirmed
    /// evidence labelled `mark`, never omniscience.
    Mark,
}
impl Source {
    pub fn is_visual(self) -> bool {
        matches!(self, Self::Vision | Self::Omniscient | Self::Mark)
    }
}
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
pub struct Observation {
    pub instance: Option<crate::identity::Reference>,
    pub life: Option<u64>,
    pub position: [f32; 3],
    pub tick: u64,
    pub source: Source,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub noise_id: Option<u64>,
    /// Slot in the ID-sorted actor catalog; decoded to an ID only during inspection.
    pub actor_index: Option<u16>,
}
impl Observation {
    pub fn current_actor(self, actors: &crate::targeting::Catalog) -> Option<u16> {
        self.actor_index
            .filter(|&a| self.instance.is_some_and(|r| actors.matches(a, r)))
    }
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct NpcState {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub routine: Option<crate::npc_routines::State>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub order: Option<crate::npc_cooperation::State>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tactics: Option<crate::npc_tactics::State>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub circulation: Option<crate::npc_circulation::State>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mind_profile: Option<crate::npc_mind::Profile>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mind_search_points: Option<u8>,
    pub corpse_visual: Option<Observation>,
    pub known_instances: Vec<Option<crate::identity::Reference>>,
    pub known_lives: Vec<u64>,
    pub locomotion_locked: bool,
    #[serde(default)]
    pub known_dead: crate::actor_set::ActorSet,
    #[serde(default)]
    pub communication: crate::communication::State,
    pub phase: Phase,
    pub targeting: crate::targeting::Selection,
    pub knowledge: crate::recognition::Knowledge,
    #[serde(default)]
    pub support: crate::program_policy::Support,
    pub sound_attention: crate::sound_attention::State,
    pub objectives: crate::objectives::State,
    pub territory: crate::territory::State,
    pub reason: String,
    pub decision_tick: u64,
    /// True only for a selected, confirmed visual/omniscient observation; raw sightings are in knowledge.
    pub observed_this_tick: bool,
    pub heard_this_tick: bool,
    pub memory: Option<Observation>,
    /// Linear recency weight, not a statistically calibrated probability.
    pub confidence: f32,
    pub facing_degrees: f32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub facing_pitch_degrees: Option<f32>,
    #[serde(default)]
    pub vision_follows_movement: bool,
    pub search_started_tick: Option<u64>,
    pub search_point: Option<[f32; 3]>,
    pub search_point_index: u8,
    pub skipped_search_points: u8,
    pub point_scan_started_tick: Option<u64>,
    /// Actual XZ distance after losing sight; retained on give-up for diagnostics.
    pub investigation_distance: f32,
    pub distance_accounted_tick: Option<u64>,
}
impl NpcState {
    pub fn new(config: &NpcConfig) -> Self {
        let facing = match config.awareness.clone().unwrap_or_default() {
            Awareness::Perceptive {
                initial_facing_degrees,
                ..
            } => initial_facing_degrees,
            Awareness::Omniscient => 0.,
        };
        Self {
            mind_profile: None,
            routine: None,
            order: None,
            tactics: None,
            circulation: None,
            mind_search_points: None,
            corpse_visual: None,
            known_instances: Vec::new(),
            known_lives: Vec::new(),
            locomotion_locked: false,
            communication: Default::default(),
            phase: Phase::Unaware,
            known_dead: crate::actor_set::ActorSet::EMPTY,
            targeting: Default::default(),
            knowledge: Default::default(),
            support: Default::default(),
            sound_attention: Default::default(),
            objectives: Default::default(),
            territory: Default::default(),
            reason: "awaiting_step".into(),
            decision_tick: 0,
            observed_this_tick: false,
            heard_this_tick: false,
            memory: None,
            confidence: 0.,
            facing_degrees: facing,
            facing_pitch_degrees: config.spatial_vision.map(|v| v.initial_pitch_degrees),
            vision_follows_movement: config.spatial_vision.is_some_and(|v| v.follow_movement),
            search_started_tick: None,
            search_point: None,
            search_point_index: 0,
            skipped_search_points: 0,
            point_scan_started_tick: None,
            investigation_distance: 0.,
            distance_accounted_tick: None,
        }
    }
    pub(crate) fn with_actor_storage(config: &NpcConfig, count: usize) -> Self {
        let mut state = Self::new(config);
        state.size_actor_storage(count);
        state
    }
    fn size_actor_storage(&mut self, count: usize) {
        self.known_instances.resize(count, None);
        self.known_lives.resize(count, 0);
    }
    pub fn die(&mut self) {
        if let Some(r) = &mut self.routine {
            r.suspend_life();
        }
        self.order = None;
        self.tactics = None;
        self.circulation = None;
        self.corpse_visual = None;
        if self.phase == Phase::Dead {
            return;
        }
        self.locomotion_locked = false;
        self.forget(Phase::Dead, "actor_dead");
        self.observed_this_tick = false;
        self.heard_this_tick = false;
        self.objectives = Default::default();
        self.targeting = Default::default();
        self.knowledge = Default::default();
        self.support = Default::default();
        self.sound_attention = Default::default();
        self.communication = Default::default();
    }
    pub fn current_visual(
        &self,
        actor: u16,
        tick: u64,
        actors: &crate::targeting::Catalog,
    ) -> Option<Observation> {
        self.memory
            .filter(|o| {
                self.observed_this_tick
                    && o.tick == tick
                    && o.source.is_visual()
                    && o.current_actor(actors) == Some(actor)
            })
            .or_else(|| {
                self.support
                    .observations
                    .get(actor as usize)
                    .copied()
                    .flatten()
                    .filter(|o| {
                        o.tick == tick
                            && o.source.is_visual()
                            && o.current_actor(actors) == Some(actor)
                    })
            })
    }
    fn recognize_death(
        &mut self,
        observation: Observation,
        dead: crate::actor_set::ActorSet,
    ) -> bool {
        let Some(a) = observation.actor_index else {
            return false;
        };
        self.known_instances[a as usize] = observation.instance;
        self.known_lives[a as usize] = observation.life.unwrap_or(0);
        if !dead.contains(a as usize) {
            self.known_dead.remove(a as usize);
            return false;
        }
        self.known_dead.insert(a as usize);
        if self
            .memory
            .is_some_and(|m| m.instance == observation.instance)
        {
            self.forget(Phase::Lost, "observed_target_dead");
        }
        true
    }
    fn territory_return(&mut self) {
        self.support = Default::default();
        self.forget(Phase::Suspended, "territory_return");
        self.observed_this_tick = false;
        self.heard_this_tick = false;
        if self.knowledge.threshold != 0 {
            self.knowledge = Default::default();
        }
        self.targeting = crate::targeting::Selection {
            reason: crate::targeting::Reason::TerritoryReturn,
            ..Default::default()
        };
        self.sound_attention = crate::sound_attention::State {
            reason: crate::sound_attention::Reason::TerritoryReturn,
            ..Default::default()
        };
        self.objectives.territory_suspend();
    }
    fn forget(&mut self, phase: Phase, reason: &str) {
        self.phase = phase;
        reason.clone_into(&mut self.reason);
        self.memory = None;
        self.sound_attention.synchronize(None);
        self.confidence = 0.;
        self.search_started_tick = None;
        self.search_point = None;
        self.point_scan_started_tick = None;
    }
    fn unexpired_memory(&self, policy: &Awareness, tick: u64) -> Option<Observation> {
        let memory = self.memory?;
        if self.communication.memory_expired(memory, tick) {
            return None;
        }
        if let Awareness::Perceptive {
            memory_ticks,
            search_ticks,
            ..
        } = policy
            && (memory_ticks
                .is_some_and(|limit| tick.saturating_sub(memory.tick) >= u64::from(limit))
                || self.search_started_tick.is_some_and(|start| {
                    search_ticks.is_some_and(|limit| tick.saturating_sub(start) >= u64::from(limit))
                }))
        {
            return None;
        }
        Some(memory)
    }
    pub fn face_velocity(&mut self, velocity: [f32; 2]) {
        self.face_spatial_velocity([velocity[0], 0., velocity[1]]);
    }
    /// Commanded motor orientation, not a hidden-target lookup or body/mesh rotation.
    pub fn face_spatial_velocity(&mut self, velocity: [f32; 3]) {
        if self.facing_pitch_degrees.is_some() && !self.vision_follows_movement {
            return;
        }
        let horizontal = Vec2::new(velocity[0], velocity[2]);
        if self.facing_pitch_degrees.is_some() && Vec3::from(velocity).length_squared() > 1e-8 {
            self.facing_pitch_degrees = Some(velocity[1].atan2(horizontal.length()).to_degrees());
        }
        if horizontal.length_squared() > 1e-8 {
            // Yaw 0 faces -Z; +90 faces +X. Bodies remain axis-aligned.
            self.facing_degrees = velocity[0].atan2(-velocity[2]).to_degrees();
        }
    }
    /// Account resolved physical displacement, not requested speed or straight-line goal distance.
    pub fn record_travel(&mut self, displacement: [f32; 2], limit: Option<f32>, tick: u64) -> bool {
        self.record_spatial_travel([displacement[0], 0., displacement[1]], limit, tick)
    }
    pub fn record_spatial_travel(
        &mut self,
        displacement: [f32; 3],
        limit: Option<f32>,
        tick: u64,
    ) -> bool {
        if !matches!(
            self.phase,
            Phase::Investigating | Phase::Exploring | Phase::Searching
        ) {
            return false;
        }
        self.investigation_distance += Vec3::from(displacement).length();
        self.distance_accounted_tick = Some(tick);
        // One millimetre: contact friction can cancel the tiny final capped velocity.
        // Preserve measured travel rather than rounding it up to the configured limit.
        if limit.is_some_and(|d| self.investigation_distance >= d - 0.001) {
            self.forget(Phase::Lost, "travel_budget_exhausted");
            self.decision_tick = tick;
            return true;
        }
        false
    }
}

pub(crate) fn segment_intersects_box(a: Vec3, b: Vec3, center: Vec3, half: Vec3) -> bool {
    let delta = b - a;
    let (mut enter, mut leave) = (0_f32, 1_f32);
    for axis in 0..3 {
        let (min, max) = (center[axis] - half[axis], center[axis] + half[axis]);
        if delta[axis].abs() < 1e-7 {
            if a[axis] < min || a[axis] > max {
                return false;
            }
        } else {
            let t1 = (min - a[axis]) / delta[axis];
            let t2 = (max - a[axis]) / delta[axis];
            enter = enter.max(t1.min(t2));
            leave = leave.min(t1.max(t2));
            if enter > leave {
                return false;
            }
        }
    }
    true
}

pub(crate) fn segment_intersects_entity(a: Vec3, b: Vec3, e: &Entity, center: Vec3) -> bool {
    if e.geometry.is_box() {
        segment_intersects_box(a, b, center, Vec3::from(e.transform.size) * 0.5)
    } else {
        crate::geometry::Volume::entity(e, center)
            .cast(a, b - a, Vec3::ZERO, false, 1e-7)
            .is_some()
    }
}

/// This is the only stage allowed to read the live target position for perceptive NPCs.
#[allow(clippy::too_many_arguments)]
fn observe(
    scene: &Scene,
    npc: &Entity,
    (npc_index, target_index): (usize, usize),
    target_id: &str,
    positions: &BTreeMap<String, [f32; 3]>,
    orientation: &NpcState,
    tick: u64,
    policy: &Awareness,
    spatial: Option<&crate::combat_spatial::Index>,
    seen: f32,
) -> Option<Observation> {
    // The spatial index holds this tick's positions by entity index, so reading
    // it gives the same values as the id-keyed map without a string search.
    let position = match spatial {
        Some(s) => s.position(target_index)?.to_array(),
        None => crate::runtime_world::position(positions, target_id)?,
    };
    let source = match policy {
        Awareness::Omniscient => Source::Omniscient,
        Awareness::Perceptive {
            vision_range,
            fov_degrees,
            ..
        } => {
            // Eye at 85% of NPC body height; sample the target centre.
            let own = spatial
                .and_then(|s| s.position(npc_index))
                .unwrap_or_else(|| Vec3::from(positions[&npc.id]));
            let eye = own + Vec3::Y * npc.transform.size[1] * 0.35;
            let target = Vec3::from(position);
            let offset = target - eye;
            if offset.length() > *vision_range * seen {
                return None;
            }
            if *fov_degrees < 360. {
                let limit = (fov_degrees * 0.5).to_radians().cos();
                let outside = if let Some(pitch) = orientation.facing_pitch_degrees {
                    offset.length_squared() > 1e-8
                        && view_direction(orientation.facing_degrees, pitch).dot(offset.normalize())
                            + 1e-6
                            < limit
                } else {
                    let horizontal = Vec2::new(offset.x, offset.z);
                    let yaw = orientation.facing_degrees.to_radians();
                    horizontal.length_squared() > 1e-8
                        && Vec2::new(yaw.sin(), -yaw.cos()).dot(horizontal.normalize()) + 1e-6
                            < limit
                };
                if outside {
                    return None;
                }
            }
            let blocked = |index: usize| {
                let e = &scene.entities[index];
                e.id != npc.id
                    && e.id != target_id
                    && e.blocks_vision.unwrap_or(e.body.is_some())
                    && positions.contains_key(&e.id)
                    && segment_intersects_entity(
                        eye,
                        target,
                        e,
                        spatial
                            .and_then(|s| s.position(index))
                            .unwrap_or_else(|| positions[&e.id].into()),
                    )
            };
            let occluded = spatial.map_or_else(
                || (0..scene.entities.len()).any(blocked),
                |s| {
                    s.sight_candidates(eye, target).any(|(index, _)| {
                        let e = &scene.entities[index];
                        index != npc_index
                            && index != target_index
                            && e.blocks_vision.unwrap_or(e.body.is_some())
                            && s.position(index).is_some_and(|at| {
                                segment_intersects_entity(eye, target, e, at)
                            })
                    })
                },
            );
            if occluded {
                return None;
            }
            Source::Vision
        }
    };
    Some(Observation {
        instance: None,
        life: None,
        position,
        tick,
        source,
        noise_id: None,
        actor_index: None,
    })
}

#[derive(Clone, Copy)]
pub struct Stimuli<'a> {
    pub manual: &'a [crate::noise::Noise],
    pub automatic: &'a [crate::noise::Noise],
    pub programs: &'a [crate::noise::Noise],
}

/// Filter audible impulses before selecting the strongest; ties prefer the later command.
/// Reads the listener/occluders, never the source entity or hidden target.
#[allow(clippy::too_many_arguments)]
fn hear(
    scene: &Scene,
    listener_instance: crate::identity::Reference,
    npc: &Entity,
    positions: &BTreeMap<String, [f32; 3]>,
    policy: &Awareness,
    stimuli: Stimuli<'_>,
    state: &mut NpcState,
    active_memory: Option<Observation>,
    spatial: Option<&crate::combat_spatial::Index>,
) -> Option<Observation> {
    use crate::sound_attention::Reason;
    if stimuli.manual.is_empty() && stimuli.automatic.is_empty() && stimuli.programs.is_empty() {
        state.sound_attention.reason = Reason::NoStimuli;
        return None;
    }
    let Awareness::Perceptive {
        hearing: Some(hearing),
        ..
    } = policy
    else {
        state.sound_attention.reason = Reason::HearingDisabled;
        return None;
    };
    let config = npc.npc.as_ref().unwrap().sound_attention;
    let listener = Vec3::from(positions[&npc.id]);
    let mut best = None;
    let mut best_strength = -1_f32;
    // Automatic impulses were generated by the previous physical step; manual commands
    // at this tick happened afterwards and therefore win exact intensity ties.
    for noise in stimuli
        .automatic
        .iter()
        .chain(stimuli.programs)
        .chain(stimuli.manual)
    {
        if noise.emitter_instance == Some(listener_instance) {
            continue;
        }
        let origin = Vec3::from(noise.position);
        let distance_squared = listener.distance_squared(origin);
        let mut radius = noise.radius.min(hearing.range);
        if distance_squared > radius * radius {
            continue;
        }
        let mut indexed = spatial.map(|s| s.ordered_candidates(listener, origin));
        let mut linear = 0..scene.entities.len();
        while let Some(index) = indexed
            .as_mut()
            .map_or_else(|| linear.next(), Iterator::next)
        {
            let obstacle = &scene.entities[index];
            let transmission = obstacle.sound_transmission.unwrap_or(1.);
            if transmission < 1.
                && obstacle.id != npc.id
                && positions.contains_key(&obstacle.id)
                && segment_intersects_entity(
                    listener,
                    origin,
                    obstacle,
                    Vec3::from(positions[&obstacle.id]),
                )
            {
                radius *= transmission;
                if radius == 0. || distance_squared > radius * radius {
                    break;
                }
            }
        }
        if radius == 0. || distance_squared > radius * radius {
            continue;
        }
        if npc
            .npc
            .as_ref()
            .unwrap()
            .territory
            .is_some_and(|c| !c.contains(noise.position))
        {
            state.territory.rejected_sound += 1;
            continue;
        }
        let strength = 1. - distance_squared.sqrt() / radius;
        let observation = Observation {
            instance: None,
            life: None,
            position: noise.position,
            tick: noise.tick,
            source: Source::Sound,
            noise_id: Some(noise.id),
            actor_index: None,
        };
        if state.sound_attention.consider(
            config,
            active_memory,
            state.decision_tick,
            observation,
            strength,
        ) && strength >= best_strength
        {
            best_strength = strength;
            best = Some(observation);
        }
    }
    if let Some(observation) = best {
        state
            .sound_attention
            .accept(config, active_memory, observation, best_strength);
    } else {
        state.sound_attention.reason = if state.sound_attention.audible_candidates == 0 {
            if state.territory.rejected_sound > 0 {
                Reason::OutsideTerritory
            } else {
                Reason::NoAudibleCue
            }
        } else {
            Reason::Rejected
        };
    }
    best
}

pub fn update(
    scene: &Scene,
    positions: &BTreeMap<String, [f32; 3]>,
    tick: u64,
    navigation: &BTreeMap<String, NavState>,
    states: &mut BTreeMap<String, NpcState>,
    goals: &mut BTreeMap<String, Option<NavGoal>>,
) {
    update_with_noises(scene, positions, tick, navigation, states, goals, &[]);
}

pub fn update_with_noises(
    scene: &Scene,
    positions: &BTreeMap<String, [f32; 3]>,
    tick: u64,
    navigation: &BTreeMap<String, NavState>,
    states: &mut BTreeMap<String, NpcState>,
    goals: &mut BTreeMap<String, Option<NavGoal>>,
    noises: &[crate::noise::Noise],
) {
    update_with_stimuli(
        scene,
        positions,
        tick,
        navigation,
        states,
        goals,
        Stimuli {
            manual: noises,
            automatic: &[],
            programs: &[],
        },
    );
}

pub fn update_with_stimuli(
    scene: &Scene,
    positions: &BTreeMap<String, [f32; 3]>,
    tick: u64,
    navigation: &BTreeMap<String, NavState>,
    states: &mut BTreeMap<String, NpcState>,
    goals: &mut BTreeMap<String, Option<NavGoal>>,
    stimuli: Stimuli<'_>,
) {
    let actors = crate::targeting::Catalog::new(scene);
    let lives = vec![0; actors.actors.len()];
    update_with_context(
        scene,
        positions,
        tick,
        navigation,
        states,
        goals,
        Sensors {
            lives: &lives,
            stimuli,
            actors: &actors,
            health: None,
            dead: crate::actor_set::ActorSet::EMPTY,
        },
    );
}
/// What an NPC's `use_program` objective may know of its program now
/// (Marco 21). The simulation builds it before sensing; perception reads it
/// without touching the world.
#[derive(Debug, Clone)]
pub(crate) struct ProgramOffer {
    pub selection: crate::targeting::TargetMode,
    /// A root query around the caster: decide on a target, activate without it.
    pub area: bool,
    pub range: f32,
    pub relation: Option<crate::targeting::Attitude>,
    /// Granted, off cooldown, with charges, not blocked, not waiting a retry.
    pub ready: bool,
    pub retrying: bool,
    pub affordable: bool,
    pub evidence: crate::programs::Evidence,
    /// Status tags the program's dispels remove.
    pub dispels: Vec<String>,
    /// Declares the `heal` role (support reservations).
    pub heal: bool,
    /// Declared roles as `npc_mind::ROLE_*` bits.
    pub roles: u8,
    /// A charge or channel in progress, with its target.
    pub casting: Option<Option<u16>>,
}
#[derive(Debug, Default)]
pub(crate) struct ProgramSense {
    /// Live fields that block sight: base centre, radius, height.
    pub veils: Vec<(Vec3, f32, f32)>,
    /// Per NPC, one entry per objective.
    pub offers: BTreeMap<String, Vec<Option<ProgramOffer>>>,
    /// Status tags per actor slot, when some policy matches dispels.
    pub status_tags: Vec<Vec<String>>,
    /// Heal targets a live NPC execution holds: group, target, holder.
    pub reserved: Vec<(u16, u16, u16)>,
    /// Perception multipliers of actors carrying statuses that set them.
    pub perception: BTreeMap<u16, crate::programs::Perception>,
    /// Program sound stimuli of this tick, as noises.
    pub sounds: Vec<crate::noise::Noise>,
    /// Program sight stimuli still visible.
    pub flashes: Vec<Flash>,
    /// Actors each NPC sees through marks: slot and position.
    pub marks: BTreeMap<String, Vec<(u16, [f32; 3])>>,
    /// Programs version 26: per NPC that picks by threat, who taunts it and
    /// the threat of each actor slot.
    pub threat: BTreeMap<String, ThreatView>,
}
/// What an NPC that picks by threat knows of its table.
#[derive(Debug, Default)]
pub(crate) struct ThreatView {
    pub taunt: Option<u16>,
    pub table: BTreeMap<u16, f64>,
    /// A new target needs this much more threat than the current one (0.1:
    /// 110%).
    pub margin: f32,
}
/// A program sight stimulus a sensor may notice when it has a line of sight
/// to the point.
#[derive(Debug, Clone)]
pub(crate) struct Flash {
    pub id: u64,
    pub tick: u64,
    pub position: [f32; 3],
    pub radius: f32,
    pub emitter: Option<crate::identity::Reference>,
    /// The emitting entity, which never hides its own flash.
    pub emitter_id: String,
    /// Where the emitter stood, when the stimulus reveals it (a direction,
    /// never an identity).
    pub origin: Option<[f32; 3]>,
}
/// Whether the segment crosses one of the upright cylinders.
fn veiled(veils: &[(Vec3, f32, f32)], a: Vec3, b: Vec3) -> bool {
    veils.iter().any(|&(c, r, h)| {
        // Closest approach in the ground plane, then the height there.
        let (p, d) = (Vec2::new(a.x - c.x, a.z - c.z), Vec2::new(b.x - a.x, b.z - a.z));
        let len = d.length_squared();
        let t = if len < 1e-8 { 0. } else { (-p.dot(d) / len).clamp(0., 1.) };
        let near = p + d * t;
        let y = a.y + (b.y - a.y) * t;
        near.length_squared() <= r * r && y >= c.y - 0.1 && y <= c.y + h
    })
}
impl ProgramSense {
    pub(crate) fn mods(&self, slot: u16) -> crate::programs::Perception {
        self.perception.get(&slot).copied().unwrap_or_default()
    }
    fn mark(&self, observer: &str, slot: u16, tick: u64) -> Option<Observation> {
        let &(_, position) = self.marks.get(observer)?.iter().find(|m| m.0 == slot)?;
        Some(Observation {
            instance: None,
            life: None,
            position,
            tick,
            source: Source::Mark,
            noise_id: None,
            actor_index: None,
        })
    }
}
/// What a sensor sees of an actor: its own sight scaled by the target's
/// `seen_range`, or a mark shared with it.
#[allow(clippy::too_many_arguments)]
fn sense_actor(
    scene: &Scene,
    npc: &Entity,
    (npc_index, target_index): (usize, usize),
    target_id: &str,
    slot: u16,
    positions: &BTreeMap<String, [f32; 3]>,
    state: &NpcState,
    tick: u64,
    policy: &Awareness,
    spatial: Option<&crate::combat_spatial::Index>,
    programs: Option<&ProgramSense>,
) -> Option<Observation> {
    let seen = programs.map_or(1., |p| p.mods(slot).seen_range);
    // The same range test `observe` makes, read by entity index: a target out
    // of sight (or absent) skips the string-keyed lookups and occlusion.
    if let (Some(s), Awareness::Perceptive { vision_range, .. }) = (spatial, policy)
        && let Some(own) = s.position(npc_index)
    {
        let beyond = s.position(target_index).is_none_or(|target| {
            let eye = own + Vec3::Y * npc.transform.size[1] * 0.35;
            (target - eye).length() > *vision_range * seen
        });
        if beyond {
            return programs?.mark(&npc.id, slot, tick);
        }
    }
    observe(
        scene,
        npc,
        (npc_index, target_index),
        target_id,
        positions, state, tick, policy, spatial, seen,
    )
    .filter(|o| {
        // Smoke and other vision-blocking fields hide what is behind them.
        let veils = programs.map_or(&[][..], |p| &p.veils);
        veils.is_empty()
            || o.source != Source::Vision
            || !veiled(
                veils,
                Vec3::from(positions[&npc.id]) + Vec3::Y * npc.transform.size[1] * 0.35,
                Vec3::from(o.position),
            )
    })
    .or_else(|| programs?.mark(&npc.id, slot, tick))
}
/// A flash the NPC can see: within its radius and the NPC's sight, with no
/// vision blocker between. It gives a point (or the emitter's), never an actor.
fn glimpse(
    scene: &Scene,
    npc: &Entity,
    listener: crate::identity::Reference,
    positions: &BTreeMap<String, [f32; 3]>,
    policy: &Awareness,
    sense: &ProgramSense,
    spatial: Option<&crate::combat_spatial::Index>,
) -> Option<Observation> {
    let (flashes, veils) = (&sense.flashes, &sense.veils);
    let Awareness::Perceptive { vision_range, .. } = policy else {
        return None;
    };
    let eye = Vec3::from(positions[&npc.id]) + Vec3::Y * npc.transform.size[1] * 0.35;
    let territory = npc.npc.as_ref().and_then(|n| n.territory);
    let mut best: Option<(Observation, f32)> = None;
    for f in flashes {
        if f.emitter == Some(listener) {
            continue;
        }
        let point = Vec3::from(f.position);
        let d = eye.distance(point);
        if d > f.radius.min(*vision_range) {
            continue;
        }
        let blocked = |index: usize| {
            let e = &scene.entities[index];
            e.id != npc.id
                && e.id != f.emitter_id
                && e.blocks_vision.unwrap_or(e.body.is_some())
                && positions.contains_key(&e.id)
                && segment_intersects_entity(
                    eye,
                    point,
                    e,
                    spatial
                        .and_then(|s| s.position(index))
                        .unwrap_or_else(|| positions[&e.id].into()),
                )
        };
        let occluded = spatial.map_or_else(
            || (0..scene.entities.len()).any(blocked),
            |s| s.sight_candidates(eye, point).any(|(i, _)| blocked(i)),
        );
        let at = f.origin.unwrap_or(f.position);
        if occluded || veiled(veils, eye, point) || territory.is_some_and(|c| !c.contains(at)) {
            continue;
        }
        let strength = 1. - d / f.radius.max(0.01);
        if best.as_ref().is_none_or(|(_, s)| strength > *s) {
            best = Some((
                Observation {
                    instance: None,
                    life: None,
                    position: at,
                    tick: f.tick,
                    source: Source::Flash,
                    noise_id: Some(f.id),
                    actor_index: None,
                },
                strength,
            ));
        }
    }
    best.map(|b| b.0)
}
/// A `use_program` decision over this tick's accepted evidence.
#[allow(clippy::too_many_arguments)]
fn program_decision(
    p: crate::program_policy::ProgramPolicy,
    offer: &ProgramOffer,
    sense: &ProgramSense,
    actor: u16,
    own: [f32; 3],
    health: &[Option<crate::vitality::Health>],
    observation: Option<Observation>,
    memory: Option<Observation>,
    support: &[Option<Observation>],
    actors: &crate::targeting::Catalog,
    dead: crate::actor_set::ActorSet,
    tick: u64,
    previous: crate::program_policy::Decision,
    territory: Option<crate::territory::Config>,
    group: Option<u16>,
) -> (
    crate::program_policy::Decision,
    Option<crate::objectives::ProgramAim>,
) {
    use crate::program_policy::{self as ap, Phase};
    use crate::programs::Evidence;
    let no = |phase| {
        (
            ap::Decision {
                phase,
                target: None,
            },
            None,
        )
    };
    if !offer.ready {
        return no(if offer.retrying {
            Phase::Retrying
        } else {
            Phase::Unavailable
        });
    }
    let policy = p.policy();
    let self_only = offer.evidence == Evidence::SelfOnly || offer.selection == crate::targeting::TargetMode::SelfActor;
    let terms = ap::Offer {
        selection: if self_only {
            crate::targeting::TargetMode::SelfActor
        } else {
            offer.selection
        },
        range: offer.range,
        relation: p.relation.or(offer.relation),
        affordable: offer.affordable,
        cast_target: offer.casting.flatten(),
    };
    let mut evidence = ap::Evidence {
        actor,
        position: own,
        health: health[actor as usize],
        target: None,
    };
    let matches = |t: u16| {
        (!p.require_dispel_match
            || sense
                .status_tags
                .get(t as usize)
                .is_some_and(|tags| tags.iter().any(|x| offer.dispels.contains(x))))
            && !(offer.heal
                && group.is_some_and(|g| {
                    sense
                        .reserved
                        .iter()
                        .any(|r| r.0 == g && r.1 == t && r.2 != actor)
                }))
    };
    let (mut decision, point, source, at) = match offer.evidence {
        Evidence::Memory | Evidence::Sound | Evidence::Report if !self_only => {
            // Indirect knowledge gives a point to aim at, never an actor.
            let accepted = |o: &Observation| match offer.evidence {
                Evidence::Memory => o.source.is_visual(),
                Evidence::Sound => {
                    o.source.is_visual() || matches!(o.source, Source::Sound | Source::Flash)
                }
                _ => true,
            };
            let Some(m) = observation
                .filter(|o| accepted(o))
                .or(memory.filter(|o| accepted(o)))
            else {
                return no(Phase::NoEvidence);
            };
            if !offer.affordable {
                return no(Phase::InsufficientResources);
            }
            if let Some(t) = p.vitality_below {
                let Some(h) = health[actor as usize]
                    .filter(|_| t.subject == crate::program_policy::Recipient::Source)
                else {
                    return no(Phase::MissingVitality);
                };
                if h.units * 10000 >= h.maximum * i64::from(t.basis_points) {
                    return no(Phase::VitalitySatisfied);
                }
            }
            let far =
                Vec3::from(own).distance_squared(m.position.into()) > offer.range * offer.range;
            let phase = if far { Phase::OutOfRange } else { Phase::Ready };
            (
                ap::Decision {
                    phase,
                    target: None,
                },
                m.position,
                m.source,
                m.tick,
            )
        }
        _ if self_only => (
            ap::evaluate(policy, &terms, &evidence, previous),
            own,
            Source::Vision,
            tick,
        ),
        _ if p.allies.is_some() => {
            let candidates = actors
                .order()
                .iter()
                .copied()
                .take(actors.actors.len())
                .map(usize::from)
                .filter_map(|a| {
                    let position = if a == actor as usize {
                        own
                    } else {
                        support[a]?.position
                    };
                    if dead.contains(a) {
                        return None;
                    }
                    Some(ap::Target {
                        actor: a as u16,
                        position,
                        health: health[a],
                        relation: actors.attitude(actor, a as u16),
                    })
                });
            let d = ap::choose_ally(policy, &terms, &evidence, previous, candidates, matches);
            let at = d.target.and_then(|t| {
                if t == actor {
                    Some(own)
                } else {
                    support[t as usize].map(|o| o.position)
                }
            });
            (d, at.unwrap_or(own), Source::Vision, tick)
        }
        _ => {
            let current = observation.filter(|o| {
                o.tick == tick && o.source.is_visual() && o.current_actor(actors).is_some()
            });
            evidence.target = current.and_then(|o| {
                o.actor_index.map(|target| ap::Target {
                    actor: target,
                    position: o.position,
                    health: health[target as usize],
                    relation: actors.attitude(actor, target),
                })
            });
            let mut d = ap::evaluate(policy, &terms, &evidence, previous);
            if d.eligible() && !matches(d.target.unwrap()) {
                d.phase = Phase::NoMatchingEffect;
            }
            (d, current.map_or(own, |o| o.position), Source::Vision, tick)
        }
    };
    if decision.eligible() && territory.is_some_and(|c| !c.contains(point)) {
        decision.phase = Phase::OutsideTerritory;
    }
    let aim = decision
        .eligible()
        .then_some(crate::objectives::ProgramAim {
            point,
            source,
            tick: at,
        });
    (decision, aim)
}
pub struct Sensors<'a> {
    pub lives: &'a [u64],
    /// Vitality by actor slot, for program decisions and the mind.
    pub health: Option<&'a [Option<crate::vitality::Health>]>,
    pub dead: crate::actor_set::ActorSet,
    pub stimuli: Stimuli<'a>,
    pub actors: &'a crate::targeting::Catalog,
}
pub fn update_with_context(
    scene: &Scene,
    positions: &BTreeMap<String, [f32; 3]>,
    tick: u64,
    navigation: &BTreeMap<String, NavState>,
    states: &mut BTreeMap<String, NpcState>,
    goals: &mut BTreeMap<String, Option<NavGoal>>,
    sensors: Sensors<'_>,
) {
    let mut reports = Vec::with_capacity(states.len());
    update_with_spatial(
        scene,
        positions,
        tick,
        navigation,
        states,
        goals,
        sensors,
        None,
        &mut reports,
        None,
        None,
    );
}
/// Actor slots by ground cell, built once a tick, so an NPC looks only at the
/// actors its sight can reach instead of every actor in the world. It only
/// narrows the candidates: each one still takes the exact sensor test, in the
/// same order as a full scan, so what an NPC perceives does not change.
pub(crate) struct Nearby {
    cells: std::collections::HashMap<(i32, i32), Vec<u16>>,
    /// Position of each slot in the catalog's logical order.
    rank: Vec<u32>,
    /// Live slots per faction, to count hostile candidates without a scan.
    factions: [u16; crate::targeting::MAX_FACTIONS],
    /// The largest `seen_range` any actor carries this tick.
    seen: f32,
}
const NEARBY_CELL: f32 = 16.;
impl Nearby {
    fn new(
        actors: &crate::targeting::Catalog,
        spatial: &crate::combat_spatial::Index,
        programs: Option<&ProgramSense>,
    ) -> Self {
        let mut rank = vec![0; actors.actors.len()];
        for (i, &slot) in actors.order().iter().enumerate() {
            if let Some(r) = rank.get_mut(slot as usize) {
                *r = i as u32;
            }
        }
        let mut cells: std::collections::HashMap<(i32, i32), Vec<u16>> = Default::default();
        let mut factions = [0; crate::targeting::MAX_FACTIONS];
        for slot in 0..actors.actors.len() as u16 {
            if let Some(f) = actors.faction(slot) {
                factions[f as usize] += 1;
            }
            if let Some(p) = spatial.position(actors.entity(slot)) {
                cells.entry(Self::cell(p)).or_default().push(slot);
            }
        }
        let seen = programs.map_or(1., |p| {
            p.perception
                .values()
                .map(|m| m.seen_range)
                .fold(1f32, f32::max)
        });
        Self {
            cells,
            rank,
            factions,
            seen,
        }
    }
    fn cell(p: Vec3) -> (i32, i32) {
        (
            (p.x / NEARBY_CELL).floor() as i32,
            (p.z / NEARBY_CELL).floor() as i32,
        )
    }
    /// Slots `sense_actor` may see from `eye` with `policy`, plus the slots
    /// marked for `observer`, in catalog order (`by_rank`) or slot order; None
    /// when sight is unbounded or wider than a scan is worth.
    fn candidates(
        &self,
        eye: Vec3,
        policy: &Awareness,
        observer: &str,
        programs: Option<&ProgramSense>,
        by_rank: bool,
    ) -> Option<Vec<u16>> {
        let Awareness::Perceptive { vision_range, .. } = policy else {
            return None;
        };
        let reach = vision_range * self.seen + 0.01;
        if !reach.is_finite() {
            return None;
        }
        let (x0, z0) = Self::cell(eye - Vec3::splat(reach));
        let (x1, z1) = Self::cell(eye + Vec3::splat(reach));
        let span = (i64::from(x1) - i64::from(x0) + 1) * (i64::from(z1) - i64::from(z0) + 1);
        if span > self.cells.len() as i64 {
            return None;
        }
        let cells: Vec<&Vec<u16>> = (x0..=x1)
            .flat_map(|x| (z0..=z1).map(move |z| (x, z)))
            .filter_map(|c| self.cells.get(&c))
            .collect();
        // When sight reaches most actors (a crowd around a boss), the full
        // scan in catalog order is cheaper than gathering and sorting them;
        // the range test in `sense_actor` skips the rest the same way.
        let total: usize = cells.iter().map(|c| c.len()).sum();
        if total * 2 > self.rank.len() {
            return None;
        }
        let mut out = Vec::with_capacity(total);
        for slots in cells {
            out.extend_from_slice(slots);
        }
        if let Some(marks) = programs.and_then(|p| p.marks.get(observer)) {
            out.extend(marks.iter().map(|m| m.0));
        }
        if by_rank {
            out.sort_unstable_by_key(|&s| self.rank.get(s as usize).copied().unwrap_or(u32::MAX));
        } else {
            out.sort_unstable();
        }
        out.dedup();
        Some(out)
    }
    /// Slots hostile to `own`, as a full scan would count them.
    fn hostiles(&self, actors: &crate::targeting::Catalog, own: u16) -> u16 {
        let Some(from) = actors.faction(own) else {
            return 0;
        };
        let mut n = 0;
        for (to, &count) in self.factions.iter().enumerate() {
            if count > 0 && faction_hostile(actors, from, to as u8)
            {
                n += count;
            }
        }
        if faction_hostile(actors, from, from) {
            n -= 1;
        }
        n
    }
}
fn faction_hostile(actors: &crate::targeting::Catalog, from: u8, to: u8) -> bool {
    actors.faction_attitude(from, to) == crate::targeting::Attitude::Hostile
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn update_with_spatial(
    scene: &Scene,
    positions: &BTreeMap<String, [f32; 3]>,
    tick: u64,
    navigation: &BTreeMap<String, NavState>,
    states: &mut BTreeMap<String, NpcState>,
    goals: &mut BTreeMap<String, Option<NavGoal>>,
    sensors: Sensors<'_>,
    spatial: Option<&crate::combat_spatial::Index>,
    reports: &mut crate::communication::Reports,
    programs: Option<&ProgramSense>,
    lod: Option<&crate::simulation_lod::State>,
) {
    let Sensors {
        lives,
        stimuli,
        actors,
        health: vitality,
        dead,
    } = sensors;
    for (a, &index) in actors.actors.iter().enumerate() {
        if dead.contains(a)
            && let Some(state) = states.get_mut(&scene.entities[index as usize].id)
        {
            state.die();
        }
    }
    crate::communication::collect_into(scene, positions, tick, actors, states, reports);
    let empty_navigation = NavState::default();
    goals.retain(|id, _| states.contains_key(id));
    for id in states.keys() {
        if !goals.contains_key(id) {
            goals.insert(id.clone(), None);
        }
    }
    // Entity slots by id, instead of a scan per NPC.
    let index_of: BTreeMap<&str, usize> = scene
        .entities
        .iter()
        .enumerate()
        .map(|(i, e)| (e.id.as_str(), i))
        .collect();
    // Each NPC reads the shared world and writes only its own state and goal,
    // so the pass runs in parallel and gives the same result on any thread count.
    let mut work: Vec<(&String, &mut NpcState, &mut Option<NavGoal>)> = states
        .iter_mut()
        .zip(goals.iter_mut())
        .map(|((id, state), (goal_id, slot))| {
            debug_assert_eq!(id, goal_id);
            (id, state, slot)
        })
        .collect();
    let reports = &*reports;
    let nearby = spatial.map(|s| Nearby::new(actors, s, programs));
    let nearby = nearby.as_ref();
    crate::parallel::for_each_mut(&mut work, |(id, state, slot)| {
        let id: &String = id;
        let state: &mut NpcState = state;
        let slot: &mut Option<NavGoal> = slot;
        // Far NPCs think on some ticks only (level of detail): in between they
        // keep their state and their last goal.
        if lod.is_some_and(|l| !l.thinks(id)) {
            return;
        }
        *slot = None;
        let npc_index = index_of[id.as_str()];
        let npc = &scene.entities[npc_index];
        let config = npc.npc.as_ref().unwrap();
        let mut policy = config.awareness.clone().unwrap_or_default();
        // The NPC's own statuses scale its sight and hearing.
        if let Some(p) = programs
            && let Awareness::Perceptive {
                vision_range,
                hearing,
                ..
            } = &mut policy
        {
            let m = p.mods(actors.slot(npc_index));
            *vision_range *= m.sight_range;
            if let Some(h) = hearing {
                h.range *= m.hearing_range;
            }
        }
        state.size_actor_storage(actors.actors.len());
        state.decision_tick = tick;
        state.support.observations.fill(None);
        state.corpse_visual = None;

        state.observed_this_tick = false;
        state.heard_this_tick = false;
        if state.phase == Phase::Dead {
            return;
        }
        if !config.enabled {
            state.support = Default::default();
            state.territory = crate::territory::State {
                phase: crate::territory::Phase::Disabled,
                ..Default::default()
            };
            state.objectives = crate::objectives::State {
                reason: crate::objectives::Reason::Disabled,
                ..Default::default()
            };
            state.sound_attention = crate::sound_attention::State {
                reason: crate::sound_attention::Reason::Disabled,
                ..Default::default()
            };
            if state.knowledge.threshold != 0 {
                state.knowledge = Default::default();
            }
            state.targeting = crate::targeting::Selection {
                reason: crate::targeting::Reason::Disabled,
                ..Default::default()
            };
            state.forget(Phase::Disabled, "disabled_by_configuration");
            state.search_point_index = 0;
            state.skipped_search_points = 0;
            state.investigation_distance = 0.;
            state.distance_accounted_tick = None;
            return;
        }
        state.territory.begin(config.territory, positions[id], tick);
        if state.territory.blocked() {
            state.support = Default::default();
            state.territory_return();
            *slot = state.territory.return_goal(
                config.territory.unwrap(),
                positions[id],
                npc.transform.size[1] * 0.5,
            );
            return;
        }
        if config.recognition.is_some() {
            state
                .knowledge
                .tracks
                .resize(actors.actors.len(), crate::recognition::Track::default());
            state.knowledge.begin();
        }
        observe_support(
            scene, npc_index, positions, tick, &policy, state, actors, dead, lives, spatial,
            programs, nearby,
        );
        let active_memory = state.unexpired_memory(&policy, tick);
        state.sound_attention.begin(active_memory);
        let visual = select_observation(
            scene, npc_index, positions, tick, &policy, state, actors, dead, lives, spatial,
            programs, nearby,
        );
        // A confirmed corpse can invalidate memory; hidden deaths cannot.
        let active_memory = state.unexpired_memory(&policy, tick);
        if visual.is_none() && state.territory.active_target_departed {
            state
                .territory
                .start(crate::territory::Trigger::TargetLeft, tick);
            state.territory_return();
            *slot = state.territory.return_goal(
                config.territory.unwrap(),
                positions[id],
                npc.transform.size[1] * 0.5,
            );
            return;
        }
        let direct = if let Some(visual) = visual {
            state.sound_attention.reason = crate::sound_attention::Reason::VisualPriority;
            Some(visual)
        } else {
            hear(
                scene,
                actors.entity_reference(npc_index).unwrap(),
                npc,
                positions,
                &policy,
                stimuli,
                state,
                active_memory,
                spatial,
            )
            .or_else(|| {
                glimpse(
                    scene,
                    npc,
                    actors.entity_reference(npc_index).unwrap(),
                    positions,
                    &policy,
                    programs?,
                    spatial,
                )
            })
        };
        let observation = direct.or_else(|| {
            crate::communication::receive(
                reports,
                crate::communication::Listener {
                    scene,
                    actors,
                    npc_index,
                    position: positions[id],
                    tick,
                    active_memory,
                    known_dead: state.known_dead,
                    known_lives: &state.known_lives,
                    known_instances: &state.known_instances,
                },
                &mut state.communication,
            )
        });
        if direct.is_some() && config.communication.is_some() {
            state.communication.reason = crate::communication::Reason::DirectEvidence;
        }
        state.knowledge.finish(config.recognition);
        let actor = actors.slot(npc_index);
        let mut eligible = u8::MAX;
        if let Some(objectives) = &config.objectives {
            for (i, objective) in objectives.iter().enumerate() {
                let previous = state.objectives.program_decisions[i];
                state.objectives.program_decisions[i] = Default::default();
                if let crate::objectives::Action::UseProgram { policy: p, .. } = objective.action {
                    let offer =
                        programs.and_then(|s| Some((s, s.offers.get(id)?.get(i)?.as_ref()?)));
                    let (decision, aim) = match (offer, vitality) {
                        (Some((sense, offer)), Some(health)) => program_decision(
                            p,
                            offer,
                            sense,
                            actor,
                            positions[id],
                            health,
                            observation,
                            active_memory,
                            &state.support.observations,
                            actors,
                            dead,
                            tick,
                            previous,
                            config.territory,
                            config
                                .cooperation
                                .filter(|c| c.reserve_support)
                                .map(|c| c.group),
                        ),
                        _ => (
                            crate::program_policy::Decision {
                                phase: crate::program_policy::Phase::Unavailable,
                                target: None,
                            },
                            None,
                        ),
                    };
                    state.objectives.program_decisions[i] = decision;
                    state.objectives.program_aims[i] = aim;
                    if !decision.eligible() {
                        eligible &= !(1 << i);
                    }
                }
            }
        }
        let mind_context = config.mind.map(|mind| {
            let instance = actors.reference(actor).instance;
            let profile = *state
                .mind_profile
                .get_or_insert_with(|| mind.resolve(instance));
            let mut roles = [0u8; 8];
            let mut need = [0u16; 8];
            if let (Some(objectives), Some(offers)) = (
                config.objectives.as_ref(),
                programs.and_then(|p| p.offers.get(id)),
            ) {
                for (i, _) in objectives.iter().enumerate().take(8) {
                    let Some(o) = offers.get(i).and_then(Option::as_ref) else {
                        continue;
                    };
                    roles[i] = o.roles;
                    need[i] = state.objectives.program_decisions[i]
                        .target
                        .and_then(|t| vitality?[t as usize])
                        .map_or(0, |h| {
                            ((h.maximum - h.units).max(0) as i128 * 10_000
                                / h.maximum.max(1) as i128) as u16
                        });
                }
            }
            crate::npc_mind::Context {
                profile,
                instance,
                health: vitality.and_then(|h| h[actor as usize]),
                roles,
                need,
            }
        });
        let action = state.objectives.select_minded(
            config.objectives.as_deref(),
            observation.or(active_memory),
            observation.is_some_and(|o| o.source.is_visual()),
            tick,
            eligible,
            mind_context,
        );
        let respond = config.objectives.is_none()
            || matches!(action, Some(crate::objectives::Action::Respond));
        let feedback = if state.objectives.changed_this_tick || state.territory.changed_this_tick {
            &empty_navigation
        } else {
            &navigation[id]
        };
        let goal = decide(&policy, observation, tick, feedback, state, respond);
        if let Some(memory) = state.memory.filter(|m| m.source == Source::Report)
            && let Some(receipt) = state.communication.last_received
        {
            let lifetime = (receipt.expires_at - memory.tick).max(1);
            let recency = 1. - tick.saturating_sub(memory.tick) as f32 / lifetime as f32;
            state.confidence = state.confidence.min(recency.max(0.));
        }
        if config.objectives.is_some() && !respond {
            *slot = state.objectives.goal(
                action,
                state.memory,
                positions[id],
                npc.transform.size[1] * 0.5,
            );
        }
        state.sound_attention.synchronize(state.memory);
        if let Some((position, remembered)) = goal {
            let actor_index = state.memory.as_ref().and_then(|m| m.current_actor(actors));
            // Actor identity comes from direct vision or an explicit frozen report.
            let target = actor_index
                .map(|i| &scene.entities[actors.entity(i)])
                .unwrap_or(npc);
            let radius =
                |e: &Entity| Vec2::new(e.transform.size[0], e.transform.size[2]).length() * 0.5;
            *slot = Some(NavGoal {
                excluded_entity: actor_index.map(|i| actors.entity(i) as u16),
                position,
                replan_on_target_change: remembered,
                target_half_height: target.transform.size[1] * 0.5,
                remaining_travel: if remembered {
                    match policy {
                        Awareness::Perceptive {
                            max_investigation_distance,
                            ..
                        } => max_investigation_distance
                            .map(|d| (d - state.investigation_distance).max(0.)),
                        Awareness::Omniscient => None,
                    }
                } else {
                    None
                },
                stop_distance: if remembered {
                    0.4
                } else {
                    config
                        .stop_distance
                        .max(radius(npc) + radius(target) + 0.06)
                },
            });
        }
        // Range to close in to, and whether the target is an ally.
        let approach = match action {
            Some(crate::objectives::Action::UseProgram { policy: p, .. }) => state
                .objectives
                .active
                .and_then(|i| programs?.offers.get(id)?.get(i as usize)?.as_ref())
                .map(|o| {
                    (
                        o.range - p.approach.map_or(0., |a| a.margin),
                        p.allies.is_some(),
                    )
                }),
            _ => None,
        };
        if let Some((range, allies)) = approach
            && let Some(i) = state.objectives.active
            && state.objectives.program_decisions[i as usize].phase
                == crate::program_policy::Phase::Approaching
            && let Some(target) = state.objectives.program_decisions[i as usize].target
            && let Some(observation) = if allies {
                state.support.observations[target as usize]
            } else {
                observation.filter(|o| {
                    o.tick == tick && o.source.is_visual() && o.current_actor(actors).is_some()
                })
            }
        {
            // Ground navigation measures XZ; account for centre-height separation.
            let stop = if config.mobility.is_none() {
                let dy = positions[id][1] - observation.position[1];
                (range * range - dy * dy).max(0.).sqrt()
            } else {
                range
            };
            // Existing navigation has a 2cm arrival tolerance. Stay inside policy range.
            *slot = Some(NavGoal {
                position: observation.position,
                excluded_entity: Some(actors.entity(target) as u16),
                target_half_height: scene.entities[actors.entity(target)].transform.size[1] * 0.5,
                stop_distance: (stop - 0.04).max(0.01),
                remaining_travel: None,
                replan_on_target_change: false,
            });
            state.objectives.destination = Some(observation.position);
            state.objectives.evidence_tick = Some(observation.tick);
        } else if matches!(
            action,
            Some(crate::objectives::Action::UseProgram { .. })
        ) {
            state.objectives.destination = None;
            state.objectives.evidence_tick = None;
        }
        if let Some(c) = config.territory
            && slot.as_ref().is_some_and(|g| !c.contains(g.position))
        {
            state
                .territory
                .start(crate::territory::Trigger::GoalOutside, tick);
            state.territory_return();
            *slot = state
                .territory
                .return_goal(c, positions[id], npc.transform.size[1] * 0.5);
        }
    });
}

/// One bounded support sensor pass per NPC, shared by every support objective.
#[allow(clippy::too_many_arguments)]
fn observe_support(
    scene: &Scene,
    npc_index: usize,
    positions: &BTreeMap<String, [f32; 3]>,
    tick: u64,
    policy: &Awareness,
    state: &mut NpcState,
    actors: &crate::targeting::Catalog,
    dead: crate::actor_set::ActorSet,
    lives: &[u64],
    spatial: Option<&crate::combat_spatial::Index>,
    programs: Option<&ProgramSense>,
    nearby: Option<&Nearby>,
) {
    let npc = &scene.entities[npc_index];
    let config = npc.npc.as_ref().unwrap();
    let enabled = config.objectives.as_ref().is_some_and(|os| {
        os.iter().any(|o| {
            matches!(o.action,
        crate::objectives::Action::UseProgram { policy: p, .. } if p.allies.is_some())
        })
    });
    if !enabled {
        return;
    }
    state.support.observations.resize(actors.actors.len(), None);
    if config.recognition.is_some() {
        state
            .support
            .knowledge
            .tracks
            .resize(actors.actors.len(), crate::recognition::Track::default());
    }
    state.support.knowledge.begin();
    let own = actors.slot(npc_index);
    let near = nearby.zip(spatial).and_then(|(n, s)| {
        let eye = s.position(npc_index)? + Vec3::Y * npc.transform.size[1] * 0.35;
        n.candidates(eye, policy, &npc.id, programs, false)
    });
    let slots: Box<dyn Iterator<Item = usize>> = match near {
        Some(list) => Box::new(list.into_iter().map(usize::from)),
        None => Box::new(0..actors.actors.len()),
    };
    for a in slots {
        let index = actors.actors[a];
        if a == own as usize || actors.attitude(own, a as u16) != crate::targeting::Attitude::Allied
        {
            continue;
        }
        let Some(mut o) = sense_actor(
            scene,
            npc,
            (npc_index, index as usize),
            &scene.entities[index as usize].id,
            a as u16,
            positions,
            state,
            tick,
            policy,
            spatial,
            programs,
        ) else {
            continue;
        };
        o.actor_index = Some(a as u16);
        o.instance = Some(actors.reference(a as u16));
        o.life = Some(lives[a]);
        if config.territory.is_some_and(|c| !c.contains(o.position)) {
            continue;
        }
        let factor = programs.map_or(1., |p| p.mods(a as u16).recognition);
        if !state
            .support
            .knowledge
            .observe_scaled(config.recognition, o, factor)
        {
            continue;
        }
        if state.recognize_death(o, dead) {
            continue;
        }
        state.support.observations[a] = Some(o);
    }
    state.support.knowledge.finish(config.recognition);
}

/// Only sensor-accepted observations are compared. Hidden positions never enter ranking.
#[allow(clippy::too_many_arguments)]
fn select_observation(
    scene: &Scene,
    npc_index: usize,
    positions: &BTreeMap<String, [f32; 3]>,
    tick: u64,
    policy: &Awareness,
    state: &mut NpcState,
    actors: &crate::targeting::Catalog,
    dead: crate::actor_set::ActorSet,
    lives: &[u64],
    spatial: Option<&crate::combat_spatial::Index>,
    programs: Option<&ProgramSense>,
    nearby: Option<&Nearby>,
) -> Option<Observation> {
    use crate::targeting::{Attitude, Reason, Selection};
    let npc = &scene.entities[npc_index];
    let config = npc.npc.as_ref().unwrap();
    state.targeting = Selection::default();
    if let Some(target) = &config.target {
        let prior_memory = state.unexpired_memory(policy, tick);
        let target_index = scene.entities.iter().position(|e| e.id == *target).unwrap();
        let target_slot = actors.slot(target_index);
        let observation = sense_actor(
            scene,
            npc,
            (npc_index, target_index),
            target,
            target_slot,
            positions,
            state,
            tick,
            policy,
            spatial,
            programs,
        )
        .map(|mut o| {
            let index = scene.entities.iter().position(|e| e.id == *target).unwrap();
            o.actor_index = Some(actors.slot(index));
            o.instance = Some(actors.reference(actors.slot(index)));
            o.life = Some(lives[actors.slot(index) as usize]);
            o
        })
        .filter(|o| {
            state
                .territory
                .allow_visual(config.territory, *o, prior_memory)
        });
        let factor = programs.map_or(1., |p| p.mods(target_slot).recognition);
        let confirmed = observation.is_some_and(|o| {
            state
                .knowledge
                .observe_scaled(config.recognition, o, factor)
        });
        if let Some(o) = observation.filter(|_| confirmed)
            && state.recognize_death(o, dead)
        {
            state.corpse_visual = Some(o);
            state.targeting.reason = Reason::ObservedDead;
            return None;
        }
        state.targeting = Selection {
            reason: if observation.is_some() && !confirmed {
                Reason::AwaitingConfirmation
            } else if observation.is_some() {
                Reason::ExplicitObserved
            } else if state.territory.rejected_visual > 0 {
                Reason::OutsideTerritory
            } else {
                Reason::ExplicitUnobserved
            },
            eligible_candidates: 1,
            observed_candidates: u16::from(observation.is_some()),
            confirmed_candidates: u16::from(confirmed),
            observed_actor: observation
                .filter(|_| confirmed)
                .and_then(|o| o.actor_index),
            observed_distance_squared: observation
                .filter(|_| confirmed)
                .as_ref()
                .map(|o| Vec3::from(positions[&npc.id]).distance_squared(o.position.into())),
            incumbent_distance_squared: None,
            nearest_distance_squared: observation
                .filter(|_| confirmed)
                .as_ref()
                .map(|o| Vec3::from(positions[&npc.id]).distance_squared(o.position.into())),
        };
        return observation.filter(|_| confirmed);
    }
    let Some(targeting) = config.targeting else {
        state.targeting.reason = Reason::NoVisualTarget;
        return None;
    };
    let prior = state.memory.as_ref().and_then(|m| m.current_actor(actors));
    let threat = programs.and_then(|p| p.threat.get(&npc.id));
    let threat_of = |slot: u16| threat.and_then(|t| t.table.get(&slot)).copied().unwrap_or(0.);
    let mut best: Option<(Observation, f32)> = None;
    let mut incumbent: Option<(Observation, f32)> = None;
    let mut taunter: Option<(Observation, f32)> = None;
    let own = actors.slot(npc_index);
    let own_position = Vec3::from(positions[&npc.id]);
    // Only the actors sight can reach; the hostile count stays the full one.
    let near = nearby.zip(spatial).and_then(|(n, s)| {
        let eye = s.position(npc_index)? + Vec3::Y * npc.transform.size[1] * 0.35;
        Some((n, n.candidates(eye, policy, &npc.id, programs, true)?))
    });
    if let Some((n, _)) = &near {
        state.targeting.eligible_candidates = n.hostiles(actors, own);
    }
    let all = actors.order().iter().copied().take(actors.actors.len());
    let slots: Box<dyn Iterator<Item = u16>> = match &near {
        Some((_, list)) => Box::new(list.iter().copied()),
        None => Box::new(all),
    };
    for slot in slots {
        let index = actors.entity(slot);
        if own == slot || actors.attitude(own, slot) != Attitude::Hostile {
            continue;
        }
        if near.is_none() {
            state.targeting.eligible_candidates += 1;
        }
        let candidate = &scene.entities[index];
        let Some(mut observation) = sense_actor(
            scene,
            npc,
            (npc_index, index),
            &candidate.id,
            slot,
            positions,
            state,
            tick,
            policy,
            spatial,
            programs,
        ) else {
            continue;
        };
        observation.actor_index = Some(slot);
        observation.instance = Some(actors.reference(slot));
        observation.life = Some(lives[slot as usize]);
        let prior_memory = state.unexpired_memory(policy, tick);
        if !state
            .territory
            .allow_visual(config.territory, observation, prior_memory)
        {
            continue;
        }
        state.targeting.observed_candidates += 1;
        let factor = programs.map_or(1., |p| p.mods(slot).recognition);
        if !state
            .knowledge
            .observe_scaled(config.recognition, observation, factor)
        {
            continue;
        }
        state.targeting.confirmed_candidates += 1;
        if state.recognize_death(observation, dead) {
            continue;
        }
        let distance = own_position.distance_squared(observation.position.into());
        if Some(slot) == prior {
            incumbent = Some((observation, distance));
        }
        if threat.is_some_and(|t| t.taunt == Some(slot)) {
            taunter = Some((observation, distance));
        }
        // Logical instance order is independent of recycled slots, so equality keeps the first candidate.
        // By threat, the most threat first and then the nearest.
        let better = best.as_ref().is_none_or(|(o, d)| match threat {
            Some(_) => {
                let (mine, theirs) = (threat_of(slot), o.actor_index.map_or(0., threat_of));
                mine > theirs || (mine == theirs && distance < *d)
            }
            None => distance < *d,
        });
        if better {
            best = Some((observation, distance));
        }
    }
    let Some((mut chosen, distance)) = best else {
        state.targeting.reason = if state.targeting.confirmed_candidates > 0 {
            Reason::ObservedDead
        } else if state.targeting.observed_candidates > 0 {
            Reason::AwaitingConfirmation
        } else if state.territory.rejected_visual > 0 {
            Reason::OutsideTerritory
        } else {
            Reason::NoObservedHostile
        };
        return None;
    };
    state.targeting.reason = if prior.is_none() {
        Reason::Acquired
    } else {
        Reason::PreviousNotObserved
    };
    state.targeting.nearest_distance_squared = Some(distance);
    state.targeting.observed_distance_squared = Some(distance);
    if let Some((forced, forced_distance)) = taunter {
        state.targeting.reason = Reason::Taunted;
        state.targeting.observed_distance_squared = Some(forced_distance);
        state.targeting.observed_actor = forced.actor_index;
        return Some(forced);
    }
    if let (Some(t), Some((previous, prior_distance))) = (threat, incumbent) {
        state.targeting.incumbent_distance_squared = Some(prior_distance);
        let theirs = previous.actor_index.map_or(0., threat_of);
        let mine = chosen.actor_index.map_or(0., threat_of);
        if chosen.actor_index != previous.actor_index
            && mine > theirs * (1. + f64::from(t.margin))
        {
            state.targeting.reason = Reason::SwitchedThreat;
        } else {
            chosen = previous;
            state.targeting.observed_distance_squared = Some(prior_distance);
            state.targeting.reason = Reason::Retained;
        }
    } else if let Some((previous, prior_distance)) = incumbent {
        state.targeting.incumbent_distance_squared = Some(prior_distance);
        let ratio = 1. - targeting.margin();
        if chosen.actor_index != previous.actor_index && distance < prior_distance * ratio * ratio {
            state.targeting.reason = Reason::SwitchedCloser;
        } else {
            chosen = previous;
            state.targeting.observed_distance_squared = Some(prior_distance);
            state.targeting.reason = Reason::Retained;
        }
    }
    state.targeting.observed_actor = chosen.actor_index;
    Some(chosen)
}

/// Decisions have no access to the world snapshot or the hidden target.
fn decide(
    policy: &Awareness,
    observation: Option<Observation>,
    tick: u64,
    navigation: &NavState,
    state: &mut NpcState,
    execute: bool,
) -> Option<([f32; 3], bool)> {
    if let Some(observation) = observation {
        let heard = observation.source == Source::Sound;
        state.observed_this_tick = observation.source.is_visual();
        state.heard_this_tick = heard;
        state.phase = if !state.observed_this_tick {
            Phase::Investigating
        } else {
            Phase::Pursuing
        };
        let reason = match observation.source {
            Source::Vision => "visual_observation",
            Source::Omniscient => "omniscient_policy",
            Source::Sound => "sound_cue",
            Source::Report => "radio_report",
            Source::Flash => "sight_cue",
            Source::Mark => "mark",
        };
        reason.clone_into(&mut state.reason);
        state.confidence = 1.;
        state.search_started_tick = None;
        state.search_point = None;
        state.search_point_index = 0;
        state.skipped_search_points = 0;
        state.point_scan_started_tick = None;
        state.investigation_distance = 0.;
        state.distance_accounted_tick = None;
        let position = observation.position;
        state.memory = Some(observation);
        if !execute {
            state.phase = Phase::Suspended;
            "objective_owns_movement".clone_into(&mut state.reason);
            return None;
        }
        return Some((position, !state.observed_this_tick));
    }
    let Some(memory) = &state.memory else {
        if state.phase != Phase::Lost {
            state.phase = Phase::Unaware;
            "no_observation".clone_into(&mut state.reason);
        }
        return None;
    };
    if state.communication.memory_expired(*memory, tick) {
        state.forget(Phase::Lost, "report_expired");
        return None;
    }
    let Awareness::Perceptive {
        memory_ticks,
        search_ticks,
        search_turn_degrees_per_second,
        area_search,
        ..
    } = policy
    else {
        unreachable!("enabled omniscient policy always supplies an observation")
    };
    let age = tick.saturating_sub(memory.tick);
    if memory_ticks.is_some_and(|limit| age >= u64::from(limit)) {
        state.forget(Phase::Lost, "memory_expired");
        return None;
    }
    state.confidence = memory_ticks.map_or(1., |limit| 1. - age as f32 / limit as f32);
    if state
        .search_started_tick
        .is_some_and(|start| search_ticks.is_some_and(|limit| tick - start >= u64::from(limit)))
    {
        state.forget(Phase::Lost, "search_budget_exhausted");
        return None;
    }
    if !execute {
        state.phase = Phase::Suspended;
        "objective_owns_movement".clone_into(&mut state.reason);
        return None;
    }

    if state.phase == Phase::Investigating
        && (navigation.status == "arrived"
            || (area_search.is_some() && navigation.status == "unreachable"))
        && navigation.target_position == Some(memory.position)
    {
        state.search_started_tick = Some(tick);
    }
    if let Some(started) = state.search_started_tick {
        if search_ticks.is_some_and(|limit| tick - started >= u64::from(limit)) {
            state.forget(Phase::Lost, "search_budget_exhausted");
        } else if let Some(search) = area_search {
            return explore(
                search,
                memory.position,
                *search_turn_degrees_per_second,
                tick,
                navigation,
                state,
            );
        } else {
            state.phase = Phase::Searching;
            "scan_last_known_position".clone_into(&mut state.reason);
            state.facing_degrees =
                (state.facing_degrees + search_turn_degrees_per_second * FIXED_DT + 180.)
                    .rem_euclid(360.)
                    - 180.;
        }
        return None;
    }
    state.phase = Phase::Investigating;
    (match memory.source {
        Source::Sound => "last_heard_position",
        Source::Report => "last_reported_position",
        Source::Flash => "last_seen_flash",
        _ => "last_known_position",
    })
    .clone_into(&mut state.reason);
    Some((memory.position, true))
}

/// Generate one candidate at a time. Seed rotates a regular ring; it is not a probabilistic model.
fn explore(
    search: &AreaSearch,
    center: [f32; 3],
    turn: f32,
    tick: u64,
    nav: &NavState,
    state: &mut NpcState,
) -> Option<([f32; 3], bool)> {
    if let Some(point) = state.search_point {
        if let Some(started) = state.point_scan_started_tick {
            if tick - started < u64::from(search.scan_ticks) {
                state.phase = Phase::Searching;
                "scan_search_point".clone_into(&mut state.reason);
                state.facing_degrees =
                    (state.facing_degrees + turn * FIXED_DT + 180.).rem_euclid(360.) - 180.;
                return None;
            }
            state.search_point_index += 1;
            state.search_point = None;
            state.point_scan_started_tick = None;
        } else if nav.target_position == Some(point) {
            if nav.status == "arrived" {
                state.point_scan_started_tick = Some(tick);
                state.phase = Phase::Searching;
                "scan_search_point".clone_into(&mut state.reason);
                return None;
            }
            if nav.status == "unreachable" {
                state.skipped_search_points += 1;
                state.search_point_index += 1;
                state.search_point = None;
            }
        }
    }
    let point_limit = state.mind_profile.map_or(search.points, |profile| {
        let fraction = (2500 + profile.intelligence as i32 / 2 + profile.traits[5] as i32 / 4
            - profile.traits[3] as i32 / 5
            + profile.traits[4] as i32 / 10)
            .clamp(1000, 10000);
        (search.points as i32 * fraction / 10000).clamp(1, search.points as i32) as u8
    });
    state.mind_search_points = state.mind_profile.map(|_| point_limit);
    if state.search_point_index >= point_limit {
        state.forget(Phase::Lost, "search_points_exhausted");
        return None;
    }
    let point = *state.search_point.get_or_insert_with(|| {
        let angle = ((search.seed % 360) as f32
            + f32::from(state.search_point_index) * 360. / f32::from(search.points))
        .to_radians();
        [
            center[0] + angle.sin() * search.radius,
            center[1],
            center[2] - angle.cos() * search.radius,
        ]
    });
    state.phase = Phase::Exploring;
    "investigate_search_point".clone_into(&mut state.reason);
    Some((point, true))
}
