//! Shared setup for suites that need a few programs: life and bars through
//! influence, programs granted to actors, activation and events.
#![allow(dead_code)]
use ignis::{
    engine::{Command, Engine},
    model::Scene,
};
use serde_json::{Value, json};

/// Influence for every entity and template with vitality: the `vida` bar
/// (vitality) plus `bars` (`[{id, capacity, initial}]`), one profile.
pub fn life(s: &mut Scene, bars: Value) {
    s.version = s.version.max(ignis::model::SCENE_VERSION);
    let mut all = vec![json!({"id":"vida","storage":{"kind":"vitality"}})];
    all.extend(bars.as_array().cloned().unwrap_or_default());
    let names: Vec<Value> = all.iter().map(|b| b["id"].clone()).collect();
    let mut holders: Vec<Value> = s
        .entities
        .iter()
        .filter(|e| e.vitality.is_some())
        .map(|e| json!({"subject":{"kind":"entity","id":e.id},"profile":"ser"}))
        .collect();
    holders.extend(
        s.npc_templates
            .iter()
            .filter(|t| t.vitality.is_some())
            .map(|t| json!({"subject":{"kind":"template","id":t.id},"profile":"ser"})),
    );
    s.influence = serde_json::from_value(json!({"version":3,"natures":["dano","cura"],
        "bars":all,"profiles":[{"id":"ser","bars":names,"default_bar":"vida"}],"holders":holders}))
    .unwrap();
}

/// A programs document (version 16) with these programs, statuses and grants
/// (`[(entity or template, [program])]`).
pub fn programs(s: &mut Scene, programs: Value, statuses: Value, grants: &[(&str, &[&str])]) {
    s.version = s.version.max(ignis::model::SCENE_VERSION);
    s.programs =
        serde_json::from_value(json!({"version":16,"programs":programs,"statuses":statuses,
        "grants":grants.iter().map(|(e, p)| json!({"entity":e,"programs":p})).collect::<Vec<_>>()}))
        .unwrap();
}

pub fn literal(v: i64) -> Value {
    json!({"kind":"literal","value":v})
}
/// Influence on the selection: damage (negative) or healing (positive).
pub fn influence(units: i64) -> Value {
    let (nature, polarity) = if units < 0 {
        ("dano", "subtract")
    } else {
        ("cura", "add")
    };
    json!({"kind":"influence","components":[{"natures":[nature],"polarity":polarity,"amount":literal(units.abs())}]})
}
/// A one-stage program on its target (or the caster with `select` "caster").
pub fn program(id: &str, select: &str, effects: Value) -> Value {
    json!({"id":id,"range":100,"stages":[{"id":"s","select":{"kind":select},"effects":effects}]})
}
pub fn kill() -> Value {
    program("kill", "target", json!([influence(-1_000_000_000)]))
}
pub fn revive(units: i64) -> Value {
    program(
        "revive",
        "target",
        json!([{"kind":"revive","units":literal(units)}]),
    )
}

pub fn command(e: &mut Engine, v: Value) -> ignis::model::Result<Value> {
    e.execute(serde_json::from_value::<Command>(v).unwrap().into())
}
pub fn operation(op: Value) -> Value {
    json!({"op":"programs","operation":op})
}
pub fn activate(e: &mut Engine, actor: &str, program: &str, target: Option<&str>) -> Value {
    command(
        e,
        operation(json!({"op":"activate","actor":actor,"program":program,"target":target})),
    )
    .unwrap()
}
pub fn events(e: &mut Engine) -> Vec<Value> {
    command(e, operation(json!({"op":"events","after":0}))).unwrap()["events"]
        .as_array()
        .unwrap()
        .clone()
}
/// Events of one kind for a program.
pub fn count(e: &mut Engine, program: &str, kind: &str) -> usize {
    events(e)
        .iter()
        .filter(|x| x["program"] == program && x["kind"] == kind)
        .count()
}
pub fn level(e: &Engine, id: &str, bar: &str) -> i64 {
    e.simulation.bar_level(id, bar).unwrap().0
}
/// The deterministic part of the programs runtime (no timing profile).
pub fn state(e: &Engine) -> Value {
    let v = e.simulation.inspect_programs();
    json!({"executions": v["executions"], "runs": v["runs"], "cooldowns": v["cooldowns"],
        "statuses": v["statuses"], "last_event": v["last_event"], "requests": v["requests_total"],
        "influence": serde_json::to_value(&e.simulation.influence).unwrap()})
}
pub fn activate_at(e: &mut Engine, actor: &str, program: &str, point: [f32; 3]) -> Value {
    command(
        e,
        operation(json!({"op":"activate","actor":actor,"program":program,"point":point})),
    )
    .unwrap()
}
/// A mechanics document with one small fast body for shots.
pub fn bullet(s: &mut Scene) {
    s.mechanics = std::sync::Arc::new(
        serde_json::from_value(json!({"version":2,"body_templates":[{"id":"bala",
        "representation":"point","shape":{"kind":"sphere","radius":0.05},"mass_kg":0.05,
        "gravity_scale":0.0,"remove_on_impact":true,"lifetime_ticks":120}]}))
        .unwrap(),
    );
}
/// Shoots a `bala` body along the aim; what it hits takes `effects`.
pub fn shot(id: &str, speed: i64, effects: Value) -> Value {
    json!({"id":id,"range":100,"stages":[
        {"id":"voo","select":{"kind":"direction"},"carrier":{"kind":"body","template":"bala","speed":literal(speed)},"effects":[],"next":["acerto"]},
        {"id":"acerto","when":{"kind":"impact","hit":"actor"},"select":{"kind":"inherit"},"effects":effects}]})
}
/// Whether the actor has a live (not finished) execution of the program.
pub fn running(e: &Engine, actor: &str, program: &str) -> bool {
    e.simulation.inspect_programs()["executions"]
        .as_array()
        .unwrap()
        .iter()
        .any(|x| x["actor"] == actor && x["program"] == program && x["mode"]["kind"] != "done")
}
