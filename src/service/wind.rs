use super::*;
use crate::wind::Operation as Op;
impl Service {
    pub(super) fn wind_command(&mut self, operation: &Op) -> Result<Value> {
        // A host runs gameplay wind (protocol 18) and
        // can inspect it; authoring the field stays offline.
        if self.remote_client()
            || (self.network_host.is_some()
                && !operation.is_runtime()
                && !matches!(operation, Op::Open { .. }))
        {
            return Err(invalid(
                "Wind authoring requires the offline local world; only the authority can control gameplay wind",
            ));
        }
        match operation {
            Op::Control {
                target,
                duration_seconds,
            } => {
                let points = self
                    .botany
                    .physics
                    .as_ref()
                    .filter(|_| self.botany.revision == Some(self.engine.revision))
                    .map_or(0, |session| session.wind_points());
                self.engine
                    .control_wind_with_botany(target.clone(), *duration_seconds, points)?;
                Ok(self.engine.inspect_world_wind())
            }
            Op::Open { open } => {
                self.wind_panel_open = *open;
                if *open {
                    self.botany.open = false;
                    self.character_editor.open = false;
                    self.particle_panel_open = false;
                }
                Ok(json!({"open":open}))
            }
            Op::Save { path } => {
                if !path.ends_with(".ignis-wind") {
                    return Err(invalid("Wind source requires .ignis-wind suffix"));
                }
                let bytes = document_bytes(&self.engine.scene.wind)?;
                Ok(json!({"path":self.write(path,&bytes)?,"bytes":bytes.len()}))
            }
            Op::Load { path } => {
                if !path.ends_with(".ignis-wind") {
                    return Err(invalid("Wind source requires .ignis-wind suffix"));
                }
                let document = self.read::<crate::wind::Document>(path)?;
                self.engine.wind_command(&Op::Replace {
                    document: std::sync::Arc::new(document),
                })
            }
            _ => self.engine.wind_command(operation),
        }
    }
}
