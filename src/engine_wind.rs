use super::*;
use crate::wind::Operation as Op;
impl Engine {
    /// The world wind as render frames see it: the simulation's field and
    /// clock, placed in the render frame. A planet places the field through
    /// its environment's wind frame; without one, its grass stays still.
    pub(crate) fn wind_source(&self) -> Option<crate::wind::grid::Source> {
        let field = &self.simulation.wind.field;
        if field.is_calm() {
            return None;
        }
        let time = self.simulation.tick as f64 * f64::from(FIXED_DT);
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
    fn inspect_world_wind(&self) -> Value {
        let mut report = self.simulation.inspect_wind();
        let source = self.wind_source();
        report["clock_seconds"] = json!(self.simulation.tick as f64 * f64::from(FIXED_DT));
        report["gpu_grid"] = json!({
            "active": source.is_some(),
            "shape": crate::wind::grid::describe(self.simulation.wind.field.sample_work()),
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
