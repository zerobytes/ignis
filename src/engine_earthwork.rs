use super::*;
use crate::earthwork::{self as e, Operation as Op};

/// Column visits allowed to settle an edit made while paused.
const PAUSED_SETTLE: usize = 4_000_000;

impl Engine {
    pub(crate) fn earthwork_command(&mut self, operation: &Op) -> Result<Value> {
        match operation {
            Op::Inspect => Ok(self.inspect_earthwork()),
            Op::InspectWeather => {
                let r = &self.simulation.earthwork;
                Ok(
                    json!({"tick": self.simulation.tick, "weather": r.document.weather,
                    "sites": r.grids.iter().zip(&r.document.sites).filter_map(|(g,site)|
                        g.weather.as_ref().map(|w| json!({"site":site.id, "balance":w.inspect(g.cell),
                            "surface_m3":e::water::volume(g), "step_ms":g.water.step_ms}))).collect::<Vec<_>>()}),
                )
            }
            Op::SetWeather { weather } => {
                if self.playing || self.planet_active() || self.simulation.tick != 0 {
                    return Err(invalid(
                        "Edit weather in an offline scene paused at tick zero",
                    ));
                }
                let mut document = (*self.scene.earthwork).clone();
                document.weather = weather.clone();
                document.validate(self.scene.version.max(document.scene_version()))?;
                self.apply_edits(std::iter::once(SceneEdit::SetEarthwork {
                    document: std::sync::Arc::new(document),
                }))?;
                self.earthwork_command(&Op::InspectWeather)
            }
            Op::Replace { document } => {
                if self.playing || self.planet_active() {
                    return Err(invalid(
                        "Pause the ordinary scene before authoring earthwork",
                    ));
                }
                document.validate(self.scene.version.max(document.scene_version()))?;
                self.apply_edits(std::iter::once(SceneEdit::SetEarthwork {
                    document: document.clone(),
                }))?;
                Ok(self.inspect_earthwork())
            }
            Op::Discharge {
                site,
                axis,
                face,
                start,
                end,
            } => {
                let r = &self.simulation.earthwork;
                let grid = r
                    .document
                    .site(site)
                    .and_then(|s| r.grids.get(s))
                    .ok_or_else(|| invalid("Unknown earthwork site"))?;
                e::water::discharge(grid, *axis, *face, *start, *end)
            }
            Op::Sample { points, site } => {
                if points.is_empty() || points.len() > e::MAX_SAMPLES {
                    return Err(invalid("Earthwork sample takes 1..1024 points"));
                }
                if !points.iter().all(|p| p.iter().all(|v| v.is_finite())) {
                    return Err(invalid("Earthwork sample points must be finite"));
                }
                self.simulation.sample_earthwork(points, site.as_deref())
            }
            Op::Act { actions } => {
                if self.planet_active() || !self.simulation.earthwork.is_active() {
                    return Err(invalid(
                        "Earthwork actions require an ordinary scene with an earthwork site",
                    ));
                }
                if let Some(error) = &self.simulation.earthwork.halted {
                    return Err(invalid(format!(
                        "Earthwork halted ({error}); reset the scene"
                    )));
                }
                if actions.is_empty() || actions.len() > e::MAX_ACTIONS {
                    return Err(invalid("Earthwork act requires 1..64 actions"));
                }
                let started = std::time::Instant::now();
                let outcomes = self.simulation.act_earthwork(actions)?;
                let mut out = json!({"outcomes": outcomes});
                // Authoring happens on the scene before it runs; once it has
                // run (even paused, stepping by hand) the ground is runtime
                // state, and storing it would rebuild the world from the scene.
                if self.playing || self.simulation.tick > 0 {
                    // Runtime ground: settles over the next ticks.
                    out["stored"] = json!(false);
                } else {
                    // Authoring: settle now and keep the ground in the scene.
                    let settled = self.simulation.settle_earthwork_fully(PAUSED_SETTLE);
                    out["settled_columns"] = json!(settled);
                    self.store_earthwork()?;
                    out["stored"] = json!(true);
                }
                out["seconds"] = json!(started.elapsed().as_secs_f64());
                Ok(out)
            }
            Op::Bake => {
                if self.scene.earthwork.weather.is_some() && self.simulation.tick > 0 {
                    return Err(invalid(
                        "Use a portable save to keep running weather and its inventory",
                    ));
                }
                if self.playing || self.planet_active() {
                    return Err(invalid("Pause the ordinary scene before baking earthwork"));
                }
                if !self.simulation.earthwork.is_active() {
                    return Err(invalid("The scene has no earthwork site"));
                }
                self.simulation.settle_earthwork_fully(PAUSED_SETTLE);
                self.store_earthwork()?;
                Ok(self.inspect_earthwork())
            }
        }
    }

    /// Writes every changed chunk into the scene as one undoable edit.
    fn store_earthwork(&mut self) -> Result<()> {
        let document = e::baked(
            &self.simulation.earthwork.document,
            &self.simulation.earthwork.grids,
        );
        self.apply_edits(std::iter::once(SceneEdit::SetEarthwork {
            document: std::sync::Arc::new(document),
        }))?;
        Ok(())
    }

    fn inspect_earthwork(&self) -> Value {
        let mut out = self.simulation.inspect_earthwork();
        if !self.scene.earthwork.is_empty() {
            out["document"] = json!(self.scene.earthwork);
        }
        out
    }
}
