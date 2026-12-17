use super::*;
use crate::programs::Operation as Op;
impl Engine {
    pub(crate) fn programs_command(&mut self, operation: &Op) -> Result<Value> {
        let authoring = |engine: &Self| -> Result<()> {
            if engine.playing || engine.planet_active() {
                return Err(invalid(
                    "Pause the ordinary scene before authoring programs",
                ));
            }
            Ok(())
        };
        // Scoped instance references (`ignis:<scope>:<instance>`) name the
        // actor and target of an activation like their IDs do.
        if let Op::Activate { actor, target, .. } = operation
            && (actor.starts_with("ignis:")
                || target.as_deref().is_some_and(|t| t.starts_with("ignis:")))
        {
            let id = |engine: &Self, r: &str| -> Result<String> {
                let slot = engine.actor_slot(r)?;
                Ok(engine
                    .simulation
                    .actors
                    .id(engine.simulation.definitions(), slot)
                    .to_owned())
            };
            let mut resolved = operation.clone();
            if let Op::Activate { actor, target, .. } = &mut resolved {
                *actor = id(self, actor)?;
                if let Some(t) = target {
                    *t = id(self, t)?;
                }
            }
            return self.programs_command(&resolved);
        }
        match operation {
            Op::Inspect => Ok(self.simulation.inspect_programs()),
            Op::Replace { document } => {
                authoring(self)?;
                self.apply_edits(std::iter::once(SceneEdit::SetPrograms {
                    document: document.clone(),
                }))?;
                Ok(self.simulation.inspect_programs())
            }
            Op::Open { .. } => Err(invalid("The programs panel belongs to the editor service")),
            Op::Put { collection, value } => {
                authoring(self)?;
                let mut document =
                    collection.edited(&self.scene.programs, Some(value.clone()), None)?;
                if document.version < crate::programs::VERSION && !document.is_empty() {
                    // An entry may need a newer version; keep the oldest that validates.
                    let mut probe = self.scene.clone();
                    probe.programs = std::sync::Arc::new(document.clone());
                    if probe.validate().is_err() {
                        document.version = crate::programs::VERSION;
                    }
                }
                self.apply_edits(std::iter::once(SceneEdit::SetPrograms {
                    document: std::sync::Arc::new(document),
                }))?;
                Ok(
                    json!({"collection": collection, "entries": collection.entries(&self.scene.programs).len(),
                          "version": self.scene.programs.version}),
                )
            }
            Op::Remove { collection, id } => {
                authoring(self)?;
                let document = collection.edited(&self.scene.programs, None, Some(id))?;
                self.apply_edits(std::iter::once(SceneEdit::SetPrograms {
                    document: std::sync::Arc::new(document),
                }))?;
                Ok(
                    json!({"collection": collection, "entries": collection.entries(&self.scene.programs).len()}),
                )
            }
            Op::Check { document } => {
                let mut probe = self.scene.clone();
                probe.programs = document.clone();
                Ok(match probe.validate() {
                    Ok(()) => json!({"valid": true}),
                    Err(e) => json!({"valid": false, "error": e.message}),
                })
            }
            Op::Upsert { programs, grants } => {
                authoring(self)?;
                let mut document = (*self.scene.programs).clone();
                document.upsert(programs, grants);
                self.apply_edits(std::iter::once(SceneEdit::SetPrograms {
                    document: std::sync::Arc::new(document),
                }))?;
                Ok(self.simulation.inspect_programs())
            }
            Op::Use {
                actor,
                slot,
                release,
                cursor,
                direction,
            } => {
                let resolved =
                    self.resolve_use(actor, *slot, *release, cursor.as_ref(), *direction)?;
                let Some(op) = resolved else {
                    return Ok(json!({"ignored": "not_held"}));
                };
                let mut out = self.programs_command(&op)?;
                out["resolved"] = serde_json::to_value(&op).unwrap_or_default();
                Ok(out)
            }
            Op::Stop { actor } => {
                if self.simulation.actor_slot_by_id(actor).is_none() {
                    return Err(invalid(format!("{actor} is not an actor")));
                }
                let mut stopped = Vec::new();
                for program in self.simulation.live_programs(actor) {
                    self.programs_command(&Op::Cancel {
                        actor: actor.clone(),
                        program: program.clone(),
                    })?;
                    stopped.push(program);
                }
                Ok(json!({"cancelled": stopped}))
            }
            Op::Sheet { actor, program } => {
                if self.simulation.actor_slot_by_id(actor).is_none() {
                    return Err(invalid(format!("{actor} is not an actor")));
                }
                let base = self
                    .scene
                    .programs
                    .programs
                    .iter()
                    .position(|p| p.id == *program)
                    .filter(|_| self.simulation.programs.is_active())
                    .ok_or_else(|| invalid(format!("Unknown program {program}")))?;
                self.simulation.program_sheet(actor, base)
            }
            Op::Stimuli { after } => Ok(self.simulation.inspect_stimuli(*after)),
            Op::Marks { observer } => {
                if self.simulation.actor_slot_by_id(observer).is_none() {
                    return Err(invalid(format!("{observer} is not an actor")));
                }
                Ok(self.simulation.marks_for(observer))
            }
            Op::Perception { actor } => {
                if self.simulation.actor_slot_by_id(actor).is_none() {
                    return Err(invalid(format!("{actor} is not an actor")));
                }
                Ok(
                    json!({"actor": actor, "perception": self.simulation.perception_of(actor),
                    "tick": self.simulation.tick}),
                )
            }
            Op::Cues { after } => Ok(self.simulation.inspect_cues(*after)),
            Op::Hud { actor } => {
                if self.simulation.actor_slot_by_id(actor).is_none() {
                    return Err(invalid(format!("{actor} is not an actor")));
                }
                Ok(self.simulation.hud(actor))
            }
            Op::Inventory { actor } => {
                if self.simulation.actor_slot_by_id(actor).is_none() {
                    return Err(invalid(format!("{actor} is not an actor")));
                }
                Ok(self.simulation.inspect_inventory(actor))
            }
            Op::Vehicles => Ok(self.simulation.inspect_vehicles()),
            Op::Threat { npc } => {
                if self.simulation.actor_slot_by_id(npc).is_none() {
                    return Err(invalid(format!("{npc} is not an actor")));
                }
                Ok(self.simulation.inspect_threat(npc))
            }
            Op::Loadout { actor } => {
                if self.simulation.actor_slot_by_id(actor).is_none() {
                    return Err(invalid(format!("{actor} is not an actor")));
                }
                Ok(self.simulation.inspect_loadout(actor))
            }
            Op::Activate { .. }
            | Op::Aim { .. }
            | Op::Release { .. }
            | Op::Cancel { .. }
            | Op::Equip { .. }
            | Op::Give { .. }
            | Op::Drop { .. }
            | Op::Order { .. }
            | Op::Pick { .. }
            | Op::EquipItem { .. }
            | Op::ApplyStatus { .. }
            | Op::RemoveStatus { .. }
            | Op::Board { .. }
            | Op::Alight { .. } => {
                if self.planet_active() {
                    return Err(invalid("Programs run in the ordinary scene"));
                }
                self.runtime_input_open()?;
                let queued = self.simulation.queue_program(operation)?;
                self.record_runtime(RuntimeCommand::Programs {
                    operation: operation.clone(),
                });
                Ok(queued)
            }
            Op::Events { after } => {
                let r = &self.simulation.programs;
                Ok(json!({
                    "events": r.events.iter().filter(|e| e.sequence > *after).collect::<Vec<_>>(),
                    "last": r.sequence,
                    "dropped": r.dropped_events,
                    "tick": self.simulation.tick,
                }))
            }
        }
    }

    /// A control slot press or release, as the activation it stands for: the
    /// selection is the target, the cursor on the caster's height (or the
    /// camera's forward) gives the point and direction.
    fn resolve_use(
        &self,
        actor: &str,
        slot: u8,
        release: bool,
        cursor: Option<&crate::programs::Cursor>,
        direction: Option<[f32; 3]>,
    ) -> Result<Option<Op>> {
        let caster = self
            .simulation
            .position(actor)
            .filter(|_| self.simulation.actor_slot_by_id(actor).is_some())
            .ok_or_else(|| invalid(format!("{actor} is not an actor")))?;
        let point = match cursor {
            Some(c) => Some(glam::Vec3::from(crate::picking::point_on_plane(
                &self.scene.camera,
                c.x,
                c.y,
                c.width,
                c.height,
                caster[1],
            )?)),
            None => None,
        };
        let target = self
            .selected_id()
            .filter(|t| *t != actor && self.simulation.actor_slot_by_id(t).is_some())
            .map(str::to_owned);
        let pointer = match cursor {
            Some(c) => {
                let (origin, delta) =
                    crate::picking::ray(&self.scene.camera, c.x, c.y, c.width, c.height)?;
                Some(crate::programs::aim::Ray {
                    origin: origin.to_array(),
                    direction: delta.normalize_or(glam::Vec3::Z).to_array(),
                })
            }
            None => None,
        };
        let inputs = crate::programs::aim::Inputs {
            view: Some(crate::programs::aim::Ray::from_camera(&self.scene.camera)),
            pointer,
            direction,
            seen_tick: None,
        };
        self.resolve_slot(actor, slot, release, target, point, inputs)
    }

    /// A remote session's slot press or release (multiplayer host): aimed at
    /// the target or point the client sent, never at the host's selection.
    pub(crate) fn remote_use(
        &self,
        actor: &str,
        slot: u8,
        release: bool,
        target: Option<String>,
        point: Option<[f32; 3]>,
        inputs: crate::programs::aim::Inputs,
    ) -> Result<Option<Op>> {
        if point.is_some_and(|p| p.iter().any(|v| !v.is_finite())) {
            return Err(invalid("Use: a finite point"));
        }
        inputs.validate()?;
        let target = target.filter(|t| t != actor);
        let point = point.map(glam::Vec3::from);
        self.resolve_slot(actor, slot, release, target, point, inputs)
    }

    fn resolve_slot(
        &self,
        actor: &str,
        slot: u8,
        release: bool,
        selected: Option<String>,
        point: Option<glam::Vec3>,
        inputs: crate::programs::aim::Inputs,
    ) -> Result<Option<Op>> {
        // Aimed by a cursor: a point on the ground or a pointer ray.
        let cursor = point.is_some() || inputs.pointer.is_some();
        use crate::programs::{Activation, AimKind, AimSource, Selector};
        let caster = self
            .simulation
            .position(actor)
            .filter(|_| self.simulation.actor_slot_by_id(actor).is_some())
            .ok_or_else(|| invalid(format!("{actor} is not an actor")))?;
        if !(1..=crate::programs::senses::MAX_CONTROL_SLOTS as u8).contains(&slot)
            || !self.simulation.programs.is_active()
        {
            return Err(invalid("Use: slot 1..10 of a scene with programs"));
        }
        let program = self
            .simulation
            .control_slot(actor, slot)
            .ok_or_else(|| invalid(format!("{actor} has no program in slot {slot}")))?;
        let def = self
            .scene
            .programs
            .program(&program)
            .ok_or_else(|| invalid(format!("Unknown program {program}")))?;
        if release {
            return Ok(
                matches!(def.activation, Activation::Hold { .. }).then(|| Op::Release {
                    actor: actor.to_string(),
                    program,
                }),
            );
        }
        let roots: Vec<&Selector> = def
            .roots()
            .into_iter()
            .map(|i| &def.stages[i].select)
            .collect();
        let wants = |f: fn(&Selector) -> bool| roots.iter().any(|s| f(s));
        let caster = glam::Vec3::from(caster);
        let forward = {
            let c = &self.scene.camera;
            let f = glam::Vec3::from(c.target) - glam::Vec3::from(c.position);
            glam::Vec3::new(f.x, 0., f.z).normalize_or(glam::Vec3::Z)
        };
        // A direction program aimed at an actor flies toward where it stands.
        let toward = point.or_else(|| {
            selected
                .as_deref()
                .and_then(|t| self.simulation.position(t))
                .map(glam::Vec3::from)
        });
        // Stages with aim sources take the game's own direction, if any;
        // others keep the slot's: toward the point or target, else the camera.
        let aimed = def.roots().iter().any(|&i| def.stages[i].aim.is_some());
        let direction = inputs.direction.map(glam::Vec3::from).or_else(|| {
            (!aimed).then(|| {
                toward
                    .map(|p| glam::Vec3::new(p.x - caster.x, 0., p.z - caster.z))
                    .filter(|d| d.length_squared() > 1e-6)
                    .map_or(forward, |d| d.normalize())
            })
        });
        // Aim sources read the target too (a lock-on, an intercept).
        let target = selected
            .filter(|t| self.simulation.actor_slot_by_id(t).is_some())
            .filter(|_| aimed || wants(|s| matches!(s, Selector::Target)));
        let point = wants(|s| matches!(s, Selector::Point))
            .then(|| point.unwrap_or(caster + forward * def.range.min(10.)))
            .filter(|_| target.is_none());
        let aim = Some(AimSource {
            kind: if target.is_some() {
                AimKind::Selection
            } else if cursor {
                AimKind::Cursor
            } else {
                AimKind::Script
            },
            actor: target.clone(),
            tick: Some(self.simulation.tick),
        });
        Ok(Some(Op::Activate {
            actor: actor.to_string(),
            program,
            target,
            point: point.map(|p| p.to_array()),
            direction: direction.map(|d| d.to_array()),
            aim,
            view: inputs.view,
            pointer: inputs.pointer,
            seen_tick: inputs.seen_tick,
        }))
    }
}
