//! Surface adapter for the shared precipitation sample. The simulation moves
//! the local frame every tick. Rendering, including paused redraws, is read-only.
use super::{residency::Anchor, runtime::World};
use crate::{particles, weather, wind::CompiledField};
use glam::DVec3;

impl World {
    pub(crate) fn advance_precipitation(
        &mut self,
        previous: Anchor,
        tick: u64,
        field: &CompiledField,
    ) {
        let Some(motion) = &mut self.precipitation else {
            return;
        };
        let Some(env) = &self.environment else { return };
        let Some(event) = &env.config.visual_precipitation else {
            return;
        };
        let time = tick as f64 / 60.;
        if time >= event.start_s + event.duration_s {
            return;
        }
        // The player axes are parallel transported. Subtract only the actual
        // horizontal displacement, never camera rotation or intended motion.
        let delta = self.anchor.origin_in(previous);
        motion.drift[0] -= delta.x;
        motion.drift[1] -= delta.z;
        if tick.is_multiple_of(weather::STRIDE) {
            let Some(air) = env.wind_frame(self.anchor) else {
                return;
            };
            let point = air.origin + air.rotation * (DVec3::Y * event.fall_height_m);
            motion.wind =
                air.rotation.inverse() * field.sample(point, time - weather::BATCH_SECONDS * 0.5);
            weather::advect(&mut motion.drift, motion.wind);
        }
    }

    pub(crate) fn draw_precipitation(
        &self,
        tick: u64,
        eye: [f32; 3],
        frame: &mut particles::Frame,
    ) {
        let Some(mut motion) = self.precipitation else {
            return;
        };
        let Some(event) = self
            .environment
            .as_ref()
            .and_then(|env| env.config.visual_precipitation)
        else {
            return;
        };
        motion.altitude = self.anchor.pose.altitude_meters;
        let fraction = event.solid(event.air(motion.altitude));
        // The existing sprite depth test clips against the visible planetary
        // terrain and trees. No per-drop terrain queries or physical deposition.
        weather::draw(&event, motion, tick, eye, frame, |_, _, p| {
            Some((p < fraction, None))
        });
    }
}
