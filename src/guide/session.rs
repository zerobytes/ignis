//! Read-only session gates for Guide workflows.
use super::{capability::find, catalog};
use crate::{
    engine::Engine,
    model::{Result, invalid},
};
use serde_json::{Value, json};

pub(super) fn context(e: &Engine) -> Value {
    json!({"revision":e.revision,"view_revision":e.view_revision,"tick":e.simulation.tick,
        "playing":e.playing,"execution":e.execution_mode(),"planet_runtime":e.planet_active(),
        "orbital_view":e.planet_view_active(),"earthwork":!e.scene.earthwork.is_empty(),
        "authored_meshes":!e.scene.meshes.is_empty()})
}

pub fn compatibility(e: &Engine, id: &str) -> Result<Value> {
    let mut result = json!({"id":id,"context":context(e),"status":"unknown","scope":"No automatic preflight for this id. Consult guide.describe."});
    let check = match id {
        "vegetation.grass" | "set_planet_grass" => {
            Some(("set_planet_grass", e.check_planet_grass_session()))
        }
        "vegetation.forest" | "load_planet_environment" => Some((
            "load_planet_environment",
            e.check_planet_environment_session(),
        )),
        "weather.precipitation" | "set_planet_precipitation" => Some((
            "set_planet_precipitation",
            e.simulation
                .planet
                .as_ref()
                .ok_or_else(|| invalid("Precipitation controls require an active planet"))
                .and_then(|world| world.precipitation_environment().map(|_| ())),
        )),
        _ => None,
    };
    if let Some((operation, check)) = check {
        let error = check.err();
        result["operation"] = json!(operation);
        result["status"] = json!(if error.is_some() {
            "blocked"
        } else {
            "session_ready"
        });
        result["reason"] = json!(error.map(|e| e.message));
        if operation == "set_planet_precipitation" {
            result["scope"] = json!(
                "Requires an active planet and an environment wind frame. Event settings still require validation. Orbital views omit precipitation sprites."
            );
            if !e.planet_active() && !e.scene.earthwork.is_empty() {
                result["alternative"] = json!("weather.earthwork");
            }
            return Ok(result);
        }
        result["scope"] = json!(
            "Session gate for the named operation only. Requires continuous execution, pause and a local planetary surface. Load environment before grass. Inputs and resources still require validation."
        );
        if !e.planet_active() {
            result["alternative"] = json!(if operation == "set_planet_grass" {
                "vegetation.groundcover"
            } else {
                "vegetation.trees"
            });
            if !e.scene.earthwork.is_empty() || !e.scene.meshes.is_empty() {
                result["warning"] = json!(
                    "The current scene cannot directly enable a first planet runtime with authored meshes or Earthwork. Preserve the project."
                );
            }
        }
    } else if find(id).is_none()
        && !catalog::native().ops.contains_key(id)
        && !id.strip_prefix("tool.").is_some_and(|name| {
            crate::extensions::registry().get(name).is_ok()
                || (name == crate::mcp::CHARACTER_TOOL && crate::mcp::character_tool().is_some())
        })
    {
        return Err(invalid("Unknown Guide id. Use guide.discover first."));
    }
    Ok(result)
}
