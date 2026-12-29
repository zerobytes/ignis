use super::*;
impl Engine {
    pub fn planet_active(&self) -> bool {
        self.simulation.planet.is_some()
    }
    pub(crate) fn player_location_label(&self) -> String {
        let ([x, y, z], kind) = if let Some(world) = &self.simulation.planet {
            if let Some(xyz) = world.chart_xyz_m() {
                let water = world.perennial_water().unwrap_or_default();
                let kind = if water.depth_m <= 0.001 {
                    "Solo"
                } else if water.discharge_m3_s > 0. {
                    "Rio"
                } else {
                    "Lago"
                };
                (xyz, kind)
            } else {
                let p = glam::DVec3::from(world.actor_pose.direction)
                    * (world.config.document.radius() + world.actor_pose.altitude_meters);
                (p.to_array(), "Planeta")
            }
        } else if let Some(position) = self.player_view_config()
            .and_then(|v| self.simulation.position(&v.actor))
        {
            (position.map(f64::from), "Jogador")
        } else {
            return String::new();
        };
        let speed = self.simulation.planet.as_ref().and_then(|w| w.boat.as_ref())
            .map_or_else(String::new, |b| b.label());
        format!(" | {kind}{speed} · X {x:.1} Y {y:.1} Z {z:.1} m")
    }
    pub fn lake_waves_active(&self) -> bool {
        self.simulation.planet.as_ref().is_some_and(|w| w.swell.is_some())
    }
    pub fn set_lake_waves(&mut self, config: Option<crate::planet::swell::Config>) -> Result<Value> {
        let world = self.simulation.planet.as_mut().ok_or_else(|| invalid("Lake waves require a planet"))?;
        world.swell = config.map(|c| crate::planet::swell::State::new(world, c, self.simulation.tick)).transpose()?;
        self.view_revision += 1;
        Ok(json!({"lake":world.swell.as_ref().map(|s|s.lake),"config":config}))
    }
    pub fn sample_planet_water(&self, local_xz_m: [f32; 2]) -> Result<Option<crate::planet::swell::Surface>> {
        let world = self.simulation.planet.as_ref().ok_or_else(|| invalid("Water sampling requires a planet"))?;
        let [x,z] = local_xz_m;
        if !x.is_finite() || !z.is_finite() {
            return Err(invalid("Expected finite local offsets"));
        }
        Ok(world.water_surface(glam::Vec3::new(x,0.,z)).filter(|s|s.depth_m>0.))
    }
    pub fn planet_boat_active(&self) -> bool {
        self.simulation.planet.as_ref().is_some_and(|w| w.boat.is_some())
    }
    pub fn set_planet_boat(&mut self, config: Option<crate::planet::boat::Config>) -> Result<Value> {
        if self.execution_mode != ExecutionMode::Continuous || self.planet_view_active() {
            return Err(invalid("Boat requires continuous local player view"));
        }
        let actor = self.player_view_actor().ok_or_else(|| invalid("Boat requires player camera"))?;
        let e = self.simulation.actors.entity(actor as u16);
        let half = self.simulation.definitions().entities[e].transform.size[1] * 0.5;
        let world = self.simulation.planet.as_mut().ok_or_else(|| invalid("Boat requires a planet"))?;
        if let Some(config) = config {
            let boat = crate::planet::boat::State::launch(world, config, half)?;
            if let Some(contact) = &mut world.contact {
                contact.helm(boat.attitude());
            }
            world.boat = Some(boat);
            self.inspection_flight = None;
            let camera = &mut self.player_view.as_mut().unwrap().config;
            camera.mode = crate::player_view::Mode::ThirdPerson;
            camera.third_person.distance_meters = 9.;
            camera.third_person.shoulder_offset = 0.45;
            camera.pitch_degrees = -16.;
            camera.yaw_degrees = config.heading_degrees.rem_euclid(360.);
            self.simulation.prepare_planet_step()?;
        } else {
            world.boat = None;
        }
        self.input = Input::default();
        self.input_revision += 1;
        self.view_revision += 1;
        Ok(json!({"active":self.planet_boat_active()}))
    }
    pub(super) fn boat_motion(&mut self) -> Option<inspection_flight::Motion> {
        let world = self.simulation.planet.as_mut()?;
        let view = self.player_view.as_mut()?;
        let mut boat = world.boat.take()?;
        let (delta, turn) = boat.step(world, self.input, self.simulation.tick);
        world.boat = Some(boat);
        view.config.yaw_degrees = (view.config.yaw_degrees + turn.to_degrees()).rem_euclid(360.);
        let half = self.scene.entities[0].transform.size[1] * 0.5;
        Some(inspection_flight::Motion {
            actor: view.reference,
            target: (glam::Vec3::Y * half + delta).to_array(),
        })
    }
    pub(crate) fn set_plant_contact(
        &mut self,
        settings: crate::planet::contact::Settings,
    ) -> Result<()> {
        let world = self
            .simulation
            .planet
            .as_mut()
            .ok_or_else(|| invalid("Plant contact requires a surface player"))?;
        // Switching recipients while paused must preserve the current gait
        // and the wake, including for same-frame camera comparisons.
        if let Some(c) = &mut world.contact
            && c.settings.articulated == settings.articulated
            && (settings.articulated || settings.grass || settings.branches || settings.solid_wood)
        {
            c.configure(settings);
            return Ok(());
        }
        let size = self.scene.entities[0].transform.size;
        world.contact = crate::planet::contact::State::new(settings, size)?;
        Ok(())
    }
    /// Change precipitation on the current offline surface without resetting gameplay.
    pub fn control_planet_precipitation(
        &mut self,
        settings: Option<crate::weather::Control>,
    ) -> Result<()> {
        let world = self
            .simulation
            .planet
            .as_mut()
            .ok_or_else(|| invalid("Precipitation controls require an active planet"))?;
        world.control_precipitation(settings)?;
        self.view_revision += 1;
        Ok(())
    }
    /// Typed snapshot for gameplay and tools. None means there is no surface event.
    pub fn planet_precipitation(&self) -> Option<crate::weather::Reading> {
        self.simulation
            .planet
            .as_ref()?
            .precipitation_at(self.simulation.tick)
    }
    /// Preview a duration of the current rain or snow without advancing gameplay.
    pub fn prime_surface_wetness(&mut self, seconds: f32) -> Result<()> {
        self.simulation.planet.as_mut()
            .ok_or_else(|| invalid("Surface wetness requires an active planet"))?
            .prime_wetness(self.simulation.tick, seconds)?;
        self.view_revision += 1;
        Ok(())
    }
    /// Add an interval at the current precipitation rate, retaining the surface and game clock.
    pub fn accumulate_surface_precipitation(&mut self, seconds: f32) -> Result<()> {
        self.simulation.planet.as_mut()
            .ok_or_else(|| invalid("Surface precipitation requires an active planet"))?
            .accumulate_precipitation(self.simulation.tick, seconds)?;
        self.view_revision += 1;
        Ok(())
    }
    /// Sample a precipitation receiver at local metres relative to the current surface anchor.
    pub fn surface_wetness(&self, point: [f32; 3]) -> Option<crate::planet::SurfaceWetness> {
        self.simulation.planet.as_ref()?.surface_wetness(point)
    }
    /// Regional watershed in the source chart. The report is prepared once.
    pub fn planet_hydrography(&self) -> Option<&Value> {
        self.simulation.planet.as_ref()?.sampler.hydrography()
    }
    pub fn inspect_planet_runtime(&self) -> Value {
        if let Some(world) = &self.simulation.planet {
            let mut report = world.inspect();
            report["lake_waves"] = json!(world.swell.as_ref().map(|s|json!({"lake":s.lake,"config":s.config})));
            report["boat"] = json!(world.boat.as_ref().map(|b| b.inspect()));
            let mut obstacles = Vec::new();
            self.simulation.current_obstacles(&mut obstacles);
            report["local_current_obstacles"] = json!(obstacles.len());
            report["nearest_current_obstacle"] = json!(obstacles.iter()
                .min_by(|a,b| a.center.length_squared().total_cmp(&b.center.length_squared()))
                .map(|b|json!({"center":b.center.to_array(),"radius_m":b.radius,"velocity_m_s":b.velocity.to_array(),"current_m_s":b.current.to_array(),"head_scale_m":b.head*b.blockage,"blockage":b.blockage})));
            let actor = &world.config.actor;
            let emitter = self.simulation.contact_emitter(actor);
            report["plant_contact"] = world
                .contact
                .as_ref()
                .map_or(json!({"active":false}), |c| c.inspect(&world.meshes, emitter.collides()));
            let source = self.simulation.contact_force(actor);
            report["contact_force"] = json!({
                "entity": actor,
                "emitter": emitter,
                "collides": emitter.collides(),
                "sample": source.map(|s|json!({"position":s.position.to_array(),
                    "velocity":s.velocity.to_array(),"direction":s.direction().to_array(),"strength":s.strength})),
            });
            if let Some(grass) = &world.grass {
                report["grass"]["contact"] = json!({
                    "blade_count": crate::planet::grass::LEAVES,
                    "blades": grass.contact[..crate::planet::grass::LEAVES].iter()
                        .map(|v|json!({"gain":v[0],"fast":v[1]})).collect::<Vec<_>>(),
                    "stalk": {"gain":grass.contact[crate::planet::grass::LEAVES][0],
                              "fast":grass.contact[crate::planet::grass::LEAVES][1]},
                });
            }
            report["surface_wetness"] = json!(self.surface_wetness([0.;3]));
            report["precipitation"] = json!(self.planet_precipitation());
            report["tick"] = json!(self.simulation.tick);
            report["controller"] =
                json!(self.simulation.character_controllers[&world.config.actor]);
            report
        } else {
            json!({"active":false})
        }
    }
    pub(super) fn enable_planet_runtime(
        &mut self,
        config: crate::planet::runtime::Config,
    ) -> Result<()> {
        let e = self
            .scene
            .entities
            .iter()
            .find(|e| e.id == config.actor)
            .ok_or_else(|| invalid("Planet runtime player missing"))?;
        if self.recording()
            || self.playing
            || self.simulation.tick != 0
            || self.scene.entities.len() != 1
            || e.body != Some(BodyKind::Player)
            || e.character_controller.is_none()
            || !e.geometry.is_box()
            || e.vitality.is_some()
            || e.avatar.is_some()
            || e.footsteps.is_some()
            || e.trigger.is_some()
            || e.transform.size.iter().any(|v| *v > 10.)
            || !self.scene.meshes.is_empty()
            || !self.scene.npc_templates.is_empty()
            || !self.scene.npc_generators.is_empty()
            || !self.scene.passages.is_empty()
            || self.scene.navigation_generation.is_some()
            || !self.scene.interactions.is_empty()
            || !self.controls.state.bindings.is_empty()
            || self.input != Input::default()
            || !self.noises.is_empty()
            || !self.population_inputs.is_empty()
        {
            return Err(invalid(
                "First planet runtime requires paused tick0 continuous execution, one small unbound Player/KCC and no authored meshes/NPCs/gameplay components; other systems have not migrated to transported coordinates",
            ));
        }
        let gravity = config.document.surface_gravity_mps2;
        if (f64::from(e.character_controller.unwrap().gravity) - gravity).abs() > 1e-5 {
            return Err(invalid(
                "Player controller gravity must match planet surface gravity",
            ));
        }
        let actor = config.actor.clone();
        let eye = (e.transform.size[1] * 0.9).min(1.65);
        self.simulation.enable_planet(config, &self.scene.light)?;
        if self.player_view.is_none() {
            self.execute(
                Command::SetPlayerView {
                    view: Some(crate::player_view::Config {
                        actor,
                        yaw_degrees: 0.,
                        pitch_degrees: 0.,
                        eye_height: eye,
                        fov_degrees: 60.,
                        mode: Default::default(),
                        third_person: Default::default(),
                    }),
                }
                .into(),
            )?;
        }
        Ok(())
    }
}
