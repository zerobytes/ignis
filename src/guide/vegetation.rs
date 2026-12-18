//! Inspect resident scene data without baking geometry or advancing simulation.
use super::capability::find;
use super::catalog;
use crate::{
    engine::Engine,
    model::{Result, invalid},
};
use serde::Serialize;
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};

fn context(e: &Engine) -> Value {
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
        && !id
            .strip_prefix("tool.")
            .is_some_and(|name| crate::extensions::registry().get(name).is_ok())
    {
        return Err(invalid("Unknown Guide id. Use guide.discover first."));
    }
    Ok(result)
}

#[derive(Default, Serialize)]
struct Totals {
    assets: usize,
    instances: u64,
    source_triangles: u64,
}

impl Totals {
    fn add(&mut self, n: u64, triangles: u64) {
        self.assets += 1;
        self.instances += n;
        self.source_triangles += triangles;
    }
}

pub fn analyze(e: &Engine, recommend: bool) -> Value {
    let planet = e.simulation.planet.as_ref();
    let doc = planet.map_or(&e.scene.meshes, |p| &p.meshes);
    let grass = planet.and_then(|p| p.grass.as_ref());
    let lods = &e.mesh_lods;
    let mut copies = HashMap::new();
    for i in &doc.instances {
        *copies.entry(i.asset.as_str()).or_insert(0u64) += 1;
    }
    let mut prepared = HashSet::new();
    for p in &lods.generated {
        if p.matches(doc) {
            prepared.extend(p.source.iter().map(|(id, _)| id.as_str()));
        }
    }
    for p in &lods.botanical {
        if p.matches(doc) {
            prepared.extend(p.source.iter().map(|s| s.id.as_str()));
        }
    }
    for p in &e.botany_lods.packs {
        if p.matches(doc) {
            prepared.extend(p.source_asset_ids());
        }
    }
    if let Some(p) = &lods.generic {
        prepared.extend(p.entries.iter().map(|a| a.source.as_str()));
    }
    let mut total = Totals::default();
    let mut repeated = Totals::default();
    let mut top = Vec::new();
    let threshold = crate::horizon_lod::clusters::MIN_TRIANGLES;
    let indexed: HashMap<_, _> = lods.packs.iter().map(|p| (p.asset.as_str(), p)).collect();
    for a in &doc.assets {
        let Some(&n) = copies.get(a.id.as_str()) else {
            continue;
        };
        let size = a.geometry.triangles.len();
        let triangles = n * size as u64;
        total.add(n, triangles);
        if n > 1
            && size < threshold
            && a.rig.is_none()
            && a.clips.is_empty()
            && !prepared.contains(a.id.as_str())
            && !indexed.get(a.id.as_str()).is_some_and(|p| p.matches(a))
        {
            repeated.add(n, triangles);
            top.push((triangles, &a.id, n, size));
        }
    }
    top.sort_unstable_by(|a, b| b.cmp(a));
    let examples=top.into_iter().take(5).map(|(tris,id,n,size)|{
        json!({"asset":id,"instances":n,"triangles_each":size,"source_triangles":tris})
    }).collect::<Vec<_>>();
    let mut findings = Vec::new();
    let mut next = Vec::new();
    if repeated.source_triangles >= threshold as u64 {
        findings.push(json!({"code":"repeated_small_meshes","category":"optimization_opportunity",
            "evidence":"repeated_below_cluster_threshold_without_known_pack",
            "reason":"Automatic clustering uses triangles per asset, not the sum over copies. Instances may still share geometry and be culled. Confirm these assets are vegetation before applying botanical workflows."}));
        next.push("vegetation.groundcover");
    }
    if !e.scene.botany.is_empty() && lods.botanical.is_empty() {
        findings.push(json!({"code":"botanical_sources_without_render_packages","category":"optimization_opportunity","recipes":e.scene.botany.len()}));
        next.push("vegetation.trees");
    }
    if grass.is_some() || (planet.is_some() && repeated.source_triangles >= threshold as u64) {
        next.push("vegetation.grass");
    }
    next.push("performance.viewport");
    let mut out = json!({"context":context(e),"mesh_source":if planet.is_some(){"planet_resident"}else{"authored"},
        "placed_meshes":total,"repeated_below_cluster_threshold_without_known_pack":repeated,
        "cluster_threshold_triangles":threshold,"largest_repeated_examples":examples,
        "loaded_packages":{"botanical":lods.botanical.len(),"generated_including_clusters":lods.generated.len()},
        "planet_grass":grass.map(|g|json!({"prepared_templates":g.prepared_templates,"sources":g.sources.len(),
            "rendering":g.config.rendering,"fade_m":g.config.fade(),"shadow_m":g.config.shadow_reach(),
            "resident_sites":g.pack.heights.len(),"levels":g.templates.levels.len()})),
        "findings":findings,"limits":"Static mesh inventory before culling or LOD. Excludes separate field geometry. Loaded packages may be inactive. No GPU, bottleneck, visual quality or FPS measurement."});
    if recommend {
        out["recommendations"] = json!(next.into_iter().filter_map(find).collect::<Vec<_>>());
        out["grass_compatibility"] = compatibility(e, "vegetation.grass").expect("built-in id");
    }
    out
}
