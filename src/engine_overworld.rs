use super::*;

impl Engine {
    pub fn new_overworld(config: crate::overworld::Config) -> Result<Self> {
        if config.vegetation.is_some()
            || config
                .appearance
                .as_ref()
                .is_some_and(|appearance| {
                    appearance.ground_cover.is_some() || !appearance.ground_cover_layers.is_empty()
                })
        {
            return Err(invalid(
                "Open the overworld through its file loader to resolve project assets",
            ));
        }
        Self::new_overworld_prepared(config, None, None)
    }

    pub(crate) fn new_overworld_prepared(
        config: crate::overworld::Config,
        vegetation: Option<std::sync::Arc<crate::overworld::vegetation::Prepared>>,
        ground_cover: Option<crate::overworld::ground_cover::Prepared>,
    ) -> Result<Self> {
        let mut scene = crate::project::initial_scene(&config.name)?;
        scene.entities.retain(|entity| entity.id == "player");
        let player = &mut scene.entities[0];
        player.transform.size = [0.7, 1.6, 0.7];
        player.character_controller = Some(Default::default());
        scene.light = config.light.clone();
        if let Some(plants) = &vegetation {
            scene.wind = std::sync::Arc::new(plants.wind.clone());
        }
        let world =
            crate::overworld::World::new(std::sync::Arc::new(config), vegetation, ground_cover)?;
        let [x, y, z] = world.spawn_local(0.8)?;
        scene.camera.position = [x, y + 3., z + 8.];
        scene.camera.target = [x, y + 0.5, z - 16.];
        let mut engine = Self::new_with_mode(scene, ExecutionMode::Continuous)?;
        engine.simulation.install_overworld(world)?;
        engine.execute(
            Command::SetPlayerView {
                view: Some(crate::player_view::Config {
                    actor: "player".into(),
                    yaw_degrees: 0.,
                    pitch_degrees: 0.,
                    eye_height: 1.45,
                    fov_degrees: 65.,
                    mode: crate::player_view::Mode::ThirdPerson,
                    third_person: Default::default(),
                }),
            }
            .into(),
        )?;
        Ok(engine)
    }

    pub fn overworld_active(&self) -> bool {
        self.simulation.overworld.is_some()
    }

    pub fn overworld_biomes(&self) -> &[crate::overworld::Biome] {
        self.simulation.overworld.as_ref().map_or(&[], |world| &world.config.biomes)
    }

    pub fn inspect_overworld(&self) -> Result<Value> {
        let Some(world) = self.simulation.overworld.as_ref() else {
            return Ok(json!({"active": false}));
        };
        let local = self
            .simulation
            .position("player")
            .ok_or_else(|| invalid("Overworld player is missing"))?;
        let resident: Vec<_> = world
            .keys()
            .map(|key| key.map(|cell| cell.to_string()))
            .collect();
        let (light, weather) = self.resolve_weather_light();
        Ok(json!({
            "active": true, "name": world.config.name, "position": world.point(local)?,
            "resident_tiles": resident, "tile_meters": crate::world_space::CELL_METERS,
            "mesh_instances": world.meshes.instances.len(),
            "controller": self.simulation.character_controllers.get("player"), "tick": self.simulation.tick,
            "uses_scene_file": false, "vegetation": world.vegetation_info(),
            "water": world.water_info(),
            "massifs": world.massif_info()?,
            "lighting": {"shadow": light.shadow, "cloud_cover": weather.cloud_cover,
                "profiles": world.config.biomes.iter().map(|b| (&b.id,b.lighting)).collect::<std::collections::BTreeMap<_,_>>(),
                "field_step_m": world.lighting.as_ref().map(|field| field.step_m)},
            "camera_clip": world.camera_clip(),
        }))
    }
}
