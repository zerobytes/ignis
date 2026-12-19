use super::*;
use crate::particles::{Frame, Operation as Op};

impl Engine {
    /// Preview uses authored placements at a fixed tick. Live presentation
    /// includes the active program cues on the simulation clock.
    #[inline]
    pub(super) fn update_particles(&self, frame: &mut Frame) {
        if self.planet_active() {
            frame.clear();
            return;
        }
        let (document, tick) = match self.particle_preview {
            Some(tick) => (&self.scene.particles, tick),
            None => (
                self.simulation
                    .cue_particles()
                    .unwrap_or(&self.scene.particles),
                self.simulation.tick,
            ),
        };
        frame.update(document, tick, self.wind_source().as_ref());
    }

    pub(crate) fn particles_command(&mut self, operation: &Op) -> Result<Value> {
        match operation {
            Op::Inspect => {
                let mut frame = Frame::default();
                self.update_particles(&mut frame);
                Ok(
                    json!({"document":self.scene.particles,"preview_tick":self.particle_preview,"planet_supported":false,"presentation":frame.inspect()}),
                )
            }
            Op::Preview { tick } => {
                if self.planet_active() {
                    return Err(invalid("Particle preview is unavailable in planetary mode"));
                }
                self.particle_preview = *tick;
                self.view_revision += 1;
                Ok(json!({"preview_tick":tick,"world_tick":self.simulation.tick}))
            }
            Op::Open { .. } | Op::SaveSource { .. } | Op::LoadSource { .. } => Err(invalid(
                "Particle panel/file operations require the editor service",
            )),
            _ => {
                if self.playing || self.planet_active() {
                    return Err(invalid(
                        "Pause the ordinary scene before authoring particles",
                    ));
                }
                let document = self.scene.particles.edit_candidate(operation)?;
                self.apply_edits(std::iter::once(SceneEdit::SetParticles { document }))?;
                Ok(
                    json!({"sources":self.scene.particles.sources.len(),"instances":self.scene.particles.instances.len(),"revision":self.revision}),
                )
            }
        }
    }
}
