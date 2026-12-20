use super::*;
use crate::wind::{CompiledField, Field, Operation as Op, Target};
use crate::mist::{Document as Mist, Preset as MistPreset};
use std::sync::Arc;
impl Engine {
    /// The local optical document. Contacts and gravity currents continue to
    /// use the authored scene, including during a live preview.
    pub fn live_mist(&self) -> &Arc<Mist> {
        self.live_mist.as_ref().unwrap_or(&self.scene.mist)
    }

    /// Source coordinates are fixed to the wind frame, even on a calm day.
    pub fn mist_origin(&self) -> Option<[f32; 3]> {
        if self.planet_view_active() {
            return None;
        }
        if let Some(world) = &self.simulation.planet {
            let frame = world.environment.as_ref()?.wind_frame(world.anchor)?;
            let local = self.simulation.position(&world.config.actor)?;
            return Some((frame.origin + frame.rotation * glam::Vec3::from(local).as_dvec3())
                .as_vec3().to_array());
        }
        Some(self.player_view_config()
            .and_then(|v| self.simulation.position(&v.actor))
            .unwrap_or(self.scene.camera.target))
    }

    pub fn control_live_mist(&mut self, document: Option<Arc<Mist>>) -> Result<()> {
        if let Some(doc) = &document {
            doc.validate()?;
            if !doc.same_currents(&self.scene.mist) {
                return Err(invalid("Live mist cannot change physical gas layers"));
            }
        }
        // An authored interactive gas already publishes the simulation wake.
        // Otherwise keep only optical displacement for the local preview.
        let authored = &self.scene.mist;
        let shared = authored.enabled && authored.interactions && authored.zones.iter().any(|z| z.enabled);
        let preview = document.as_ref().is_some_and(|d| d.active() && d.interactions);
        if !preview || shared {
            self.live_wake = None;
        } else if self.live_wake.is_none() {
            self.live_wake = Some(Box::default());
            self.advance_live_wake();
        }
        self.live_mist = document;
        self.view_revision += 1;
        Ok(())
    }

    pub fn add_live_mist(&mut self, preset: MistPreset, origin: Option<[f32; 3]>) -> Result<()> {
        let p = origin.or_else(|| self.mist_origin())
            .ok_or_else(|| invalid("Choose a local surface with a wind frame"))?;
        let mut doc = self.live_mist().with_preset(preset, p)?;
        if self.live_mist.is_none() || self.live_mist().zones.is_empty() {
            doc.interactions = true;
        }
        doc.enabled = true;
        self.control_live_mist(Some(Arc::new(doc)))
    }

    pub(super) fn advance_live_wake(&mut self) {
        let Some(local) = &mut self.live_wake else { return };
        let sim = &self.simulation;
        sim.collect_body_samples(&mut local.bodies);
        if let Some(world) = &sim.planet {
            let Some(frame) = world.environment.as_ref().and_then(|e| e.wind_frame(world.anchor)) else {
                **local = Default::default();
                return;
            };
            for body in &mut local.bodies {
                body.center = (frame.origin + frame.rotation * body.center.as_dvec3()).as_vec3();
                body.velocity = (frame.rotation * body.velocity.as_dvec3()).as_vec3();
            }
        }
        let wind = crate::wind::grid::Source::local(sim.wind.field.clone(), sim.tick as f64 / 60.);
        local.picture.tick = sim.tick;
        local.wake.update(&local.bodies, &wind, &mut local.picture);
    }

    pub(super) fn inspect_live_mist(&self) -> Value {
        json!({"document": self.live_mist(), "override_active": self.live_mist.is_some(),
            "origin": self.mist_origin(), "session_only": true,
            "wake_active": self.live_mist().active() && self.live_mist().interactions &&
                !self.live_wake.as_ref().map_or(&self.simulation.fluids.picture, |w| &w.picture).wake.is_empty(),
            "enabled_for_view": self.live_mist().active() && self.mist_origin().is_some()})
    }

    pub(crate) fn update_mist(&self, frame: &mut crate::render::RenderFrame) {
        // Planetary regions stay in the environment wind tangent frame as
        // the player moves. Orbital cameras have a different depth domain.
        let tangent = if let Some(world) = &self.simulation.planet {
            let placed = world.environment.as_ref().and_then(|e| e.wind_frame(world.anchor));
            let Some(air) = placed.filter(|_| self.live_mist().active() && !self.planet_view_active()) else {
                frame.meshes.mist = Default::default();
                return;
            };
            Some((air.origin, air.rotation))
        } else {
            None
        };
        let mut eye = glam::Vec3::from(frame.camera.position);
        let mut forward = (glam::Vec3::from(frame.camera.target) - eye).normalize_or_zero();
        if let Some((origin, rotation)) = tangent {
            eye = (origin + rotation * eye.as_dvec3()).as_vec3();
            forward = rotation.as_quat() * forward;
        }
        frame.meshes.mist.update(
            self.live_mist(),
            self.simulation.tick,
            self.revision,
            &self.simulation.earthwork.grids,
            &self.scene.meshes,
            &self.scene.botany,
            &self.scene.entities,
            eye.to_array(),
            forward,
            self.simulation.planet.as_deref(),
        );
        frame.meshes.mist.tangent = tangent;
        frame.meshes.mist.weather = crate::mist::conditions(
            self.scene.earthwork.weather.as_ref(), self.simulation.tick,
        );
        frame
            .meshes
            .mist
            .fluids
            .clone_from(&self.simulation.fluids.picture);
        if let Some(local) = &self.live_wake {
            let picture = &mut frame.meshes.mist.fluids;
            picture.wake.clone_from(&local.picture.wake);
            picture.origin = local.picture.origin;
            picture.tick = local.picture.tick;
        }
    }
    /// Wind arrows over the ground around the camera's target (debug view).
    pub(crate) fn wind_guides(&self, frame: &mut crate::render::RenderFrame) {
        if !self.debug_view.wind {
            return;
        }
        let Some(source) = self.wind_source() else {
            return;
        };
        const SIDE: i32 = 17;
        let camera = &frame.camera;
        let target = glam::DVec3::from(camera.target.map(f64::from));
        let distance = target.distance(glam::DVec3::from(camera.position.map(f64::from)));
        let spacing = (distance / 12.).clamp(0.5, 40.);
        let snapshot = source.field.at_time(source.time);
        let inverse = source.rotation.inverse();
        let center = (target / spacing).floor() * spacing;
        let mut samples = Vec::with_capacity((SIDE * SIDE) as usize);
        for z in -SIDE / 2..=SIDE / 2 {
            for x in -SIDE / 2..=SIDE / 2 {
                let p = glam::DVec3::new(
                    center.x + f64::from(x) * spacing,
                    target.y + 1.,
                    center.z + f64::from(z) * spacing,
                );
                let v = inverse * snapshot.sample(source.origin + source.rotation * p);
                samples.push((p, v));
            }
        }
        let fastest = samples.iter().map(|(_, v)| v.length()).fold(0.5, f64::max);
        for (p, v) in samples {
            let speed = v.length();
            if speed < 1e-3 {
                continue;
            }
            // Longest arrow spans 0.8 cells; color runs blue to red with speed.
            let tip = p + v * (0.8 * spacing / fastest);
            let t = (speed / fastest) as f32;
            let color = [0.2 + 0.8 * t, 0.5 - 0.2 * t, 1. - 0.8 * t];
            let side = glam::DVec3::Y.cross(v).normalize_or_zero() * (0.12 * spacing);
            let back = tip - v / speed * (0.25 * spacing);
            let point = |q: glam::DVec3| q.as_vec3().to_array();
            for (start, end) in [(p, tip), (back + side, tip), (back - side, tip)] {
                frame.route_guides.push(crate::render::LineGuide {
                    start: point(start),
                    end: point(end),
                    color,
                    dashed: false,
                });
            }
        }
    }
    /// The world wind as render frames see it: the simulation's field and
    /// clock, placed in the render frame. A planet places the field through
    /// its environment's wind frame; without one, its grass stays still.
    pub(crate) fn wind_source(&self) -> Option<crate::wind::grid::Source> {
        let field = &self.simulation.wind.field;
        if field.is_calm() {
            return None;
        }
        let time = self.simulation.tick as f64 / 60.;
        match &self.simulation.planet {
            None => Some(crate::wind::grid::Source::local(field.clone(), time)),
            Some(world) => {
                let frame = world.environment.as_ref()?.wind_frame(world.anchor)?;
                Some(crate::wind::grid::Source {
                    field: field.clone(),
                    time,
                    origin: frame.origin,
                    rotation: frame.rotation,
                })
            }
        }
    }
    /// Current destination for read-modify-write, before local emitters.
    pub fn wind_target(&self) -> &Field {
        self.simulation
            .wind
            .base
            .history()
            .0
            .last()
            .and_then(|c| c.field.as_ref())
            .unwrap_or(&self.scene.wind.field)
    }

    /// Capture the immutable evaluator and its simulation clock in seconds.
    pub fn world_wind(&self) -> (std::sync::Arc<CompiledField>, f64) {
        (
            self.simulation.wind.field.clone(),
            self.simulation.tick as f64 / 60.,
        )
    }

    /// Authoritative gameplay input. Does not edit the scene or restart time.
    pub fn control_wind(&mut self, target: Target, duration_seconds: f64) -> Result<()> {
        self.control_wind_with_demands(target, duration_seconds, &[])
    }

    pub(crate) fn control_wind_with_demands(
        &mut self,
        target: Target,
        duration_seconds: f64,
        demands: &[crate::wind::SampleDemand],
    ) -> Result<()> {
        self.runtime_input_open()?;
        let history = self.simulation.wind.base.history().changed(
            self.simulation.tick,
            &target,
            duration_seconds,
        )?;
        self.simulation
            .set_wind_history(std::sync::Arc::new(history), demands)?;
        self.record_runtime(RuntimeCommand::Wind {
            operation: Op::Control {
                target,
                duration_seconds,
            },
        });
        Ok(())
    }

    pub(crate) fn inspect_world_wind(&self) -> Value {
        let mut report = self.simulation.inspect_wind();
        let source = self.wind_source();
        let (field, now) = self.world_wind();
        let history = field.history();
        let last = history.0.last();
        report["clock_seconds"] = json!(now);
        report["playing"] = json!(self.playing);
        report["runtime"] = json!({
            "target":self.wind_target(),
            "target_is_scene":last.is_none_or(|c| c.field.is_none()),
            "mean_mps":field.mean_at(now).to_array(),
            "transition":last.filter(|c| now < c.start() + c.duration_seconds).map(|c| json!({
                "start_tick":c.tick, "duration_seconds":c.duration_seconds, "weight":c.weight(now),
                "remaining_seconds":c.start() + c.duration_seconds - now
            })),
            "history":history, "max_changes":crate::wind::MAX_CHANGES,
        });
        report["mist"] = json!({"document":self.scene.mist,
            "live_override":self.live_mist,
            "enabled_for_view":self.live_mist().active() && self.mist_origin().is_some(),
            "space":if self.planet_active() {"planet environment wind frame metres"} else {"local world metres"}, "max_zones":crate::mist::MAX_ZONES,
            "max_plumes":crate::mist::MAX_PLUMES, "max_banks":crate::mist::MAX_BANKS,
            "weather":crate::mist::conditions(self.scene.earthwork.weather.as_ref(), self.simulation.tick)
                .map(|[humidity,temperature_c,lapse_c_km]|json!({ "humidity":humidity, "temperature_c":temperature_c,"lapse_c_km":lapse_c_km }))});
        report["gpu_grid"] = json!({
            "active": source.is_some(),
            "shape": crate::wind::grid::describe(field.sample_work_at(now)),
            "placement": match (&self.simulation.planet, &source) {
                (None, _) => "scene",
                (Some(_), Some(_)) => "planet environment wind frame",
                (Some(_), None) => "none: the planet environment has no wind frame",
            },
        });
        report
    }
    pub(crate) fn wind_command(&mut self, operation: &Op) -> Result<Value> {
        match operation {
            Op::AddMistPreset { preset, origin } => {
                let doc = self.scene.mist.with_preset(*preset, *origin)?;
                self.wind_command(&Op::SetMist { document: std::sync::Arc::new(doc) })
            }
            Op::SetMist { document } => {
                if self.playing || self.planet_active() {
                    return Err(invalid("Pause a local scene before editing mist"));
                }
                let scene = self.staged_edits(std::iter::once(SceneEdit::SetMist {
                    document: document.clone(),
                }))?;
                self.commit_scene(scene)?;
                Ok(self.inspect_world_wind())
            }
            Op::InspectFluids { after, points } => {
                if points.len() > 128 || !points.iter().flatten().all(|v| v.is_finite()) {
                    return Err(invalid("Up to 128 finite fluid probes"));
                }
                Ok(self.simulation.fluids.inspect(*after, points))
            }
            Op::Inspect => Ok(self.inspect_world_wind()),
            Op::Sample {
                positions,
                time_seconds,
            } => {
                if positions.len() > 4096
                    || !crate::wind::bounded(*time_seconds, 0., MAX_RUNTIME_TICK as f64 / 60.)
                    || positions
                        .iter()
                        .any(|p| !crate::wind::vec(*p, crate::wind::MAX_COORDINATE))
                {
                    return Err(invalid(
                        "Wind sampling requires finite local positions/time and at most4096 samples",
                    ));
                }
                let field = self.simulation.wind.field.at_time(*time_seconds);
                let values: Vec<_> = positions
                    .iter()
                    .map(|p| field.sample(glam::DVec3::from_array(*p)).to_array())
                    .collect();
                Ok(json!({"positions":positions,"time_seconds":time_seconds,"velocity_mps":values}))
            }
            Op::Control {
                target,
                duration_seconds,
            } => {
                self.control_wind(target.clone(), *duration_seconds)?;
                Ok(self.inspect_world_wind())
            }
            Op::Emit { emitter } => {
                self.runtime_input_open()?;
                self.simulation.emit_wind(emitter.clone())?;
                self.record_runtime(RuntimeCommand::Wind {
                    operation: operation.clone(),
                });
                Ok(self.inspect_world_wind())
            }
            Op::Stop { id } => {
                self.runtime_input_open()?;
                let stopped = self.simulation.stop_wind(id.as_deref());
                if id.is_some() && stopped == 0 {
                    return Err(invalid("No live wind emitter with that ID"));
                }
                self.record_runtime(RuntimeCommand::Wind {
                    operation: operation.clone(),
                });
                let mut report = self.inspect_world_wind();
                report["stopped"] = json!(stopped);
                Ok(report)
            }
            Op::SetField { .. } | Op::Preset { .. } if !self.playing => {
                let field = match operation {
                    Op::Preset {
                        preset,
                        heading_degrees,
                    } => {
                        if !heading_degrees.is_finite() {
                            return Err(invalid("Wind preset heading must be finite"));
                        }
                        preset.field(*heading_degrees)
                    }
                    Op::SetField { field } => field.clone(),
                    _ => unreachable!(),
                };
                let mut document = (*self.scene.wind).clone();
                document.field = field;
                self.wind_command(&Op::Replace {
                    document: std::sync::Arc::new(document),
                })
            }
            Op::SetField { .. } | Op::Preset { .. } => Err(invalid("Pause before authoring wind")),
            Op::Replace { document } => {
                if self.playing {
                    return Err(invalid("Pause before authoring wind"));
                }
                let scene = self.staged_edits(std::iter::once(SceneEdit::SetWind {
                    document: document.clone(),
                }))?;
                // The planet adapter admits a new world wind: its reset
                // re-enables the planet with it (free bodies need meshes,
                // which the planet runtime refuses).
                self.commit_scene(scene)?;
                Ok(self.inspect_world_wind())
            }
            Op::Open { .. } | Op::Save { .. } | Op::Load { .. } => Err(invalid(
                "Wind panel/file operations require the editor service",
            )),
        }
    }
}
