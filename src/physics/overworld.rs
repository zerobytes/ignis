use super::*;
use crate::model::Result;
use crate::world_space::Coordinates;

impl Simulation {
    pub(crate) fn install_overworld(&mut self, mut world: crate::overworld::World) -> Result<()> {
        let surfaces = world.move_to(world.center)?;
        let spawn = world.spawn_local(0.8)?;
        world.refresh_vegetation(spawn)?;
        self.place_overworld_player(spawn);
        self.sync_surfaces(Some(&surfaces));
        self.publish_surface_aabbs();
        self.overworld = Some(Box::new(world));
        Ok(())
    }

    pub(crate) fn prepare_overworld_step(&mut self) -> Result<()> {
        let Some(world) = self.overworld.as_mut() else {
            return Ok(());
        };
        let local: [f32; 3] = (*self.bodies[self.handles["player"]].translation()).into();
        let extent = crate::world_space::CELL_METERS as f32;
        if (0. ..extent).contains(&local[0]) && (0. ..extent).contains(&local[2]) {
            return world.refresh_vegetation(local);
        }
        let point: Coordinates = world.point(local)?.into();
        let center = [point.cell[0], point.cell[2]];
        if center == world.center {
            return Ok(());
        }
        let surfaces = world.move_to(center)?;
        let position = [point.offset[0] as f32, local[1], point.offset[2] as f32];
        world.refresh_vegetation(position)?;
        self.place_overworld_player(position);
        self.sync_surfaces(Some(&surfaces));
        self.publish_surface_aabbs();
        Ok(())
    }

    fn place_overworld_player(&mut self, position: [f32; 3]) {
        let body = &mut self.bodies[self.handles["player"]];
        let mut pose = *body.position();
        pose.translation = Translation::from(position);
        body.set_position(pose, true);
        body.set_next_kinematic_position(pose);
        self.bodies
            .propagate_modified_body_positions_to_colliders(&mut self.colliders);
    }
}
