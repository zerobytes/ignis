use ignis::{
    engine::{Command, Engine},
    model::{BodyKind, RoomRecipe, Scene},
    physics::Input,
};
use serde_json::{Value, json};

/// A room with `players` player bodies sharing one influence profile (life,
/// energy and sixteen spare bars) and the programs given.
fn scene(players: usize, programs: Value) -> Scene {
    let mut scene = RoomRecipe {
        width: 32.,
        depth: 28.,
        obstacles: 0,
        ..Default::default()
    }
    .generate()
    .unwrap();
    scene.version = ignis::model::SCENE_VERSION;
    let player = scene
        .entities
        .iter_mut()
        .find(|e| e.body == Some(BodyKind::Player))
        .unwrap();
    player.transform.position = [-4., 0.8, 0.];
    player.footsteps = None;
    player.vitality =
        Some(serde_json::from_value(json!({"initial":100,"maximum":100,"scale":1})).unwrap());
    let original = player.clone();
    let mut ids = vec!["player".to_string()];
    for i in 1..players {
        let mut partner = original.clone();
        partner.id = format!("partner{i}");
        partner.name = partner.id.clone();
        partner.transform.position = [-4. + 3. * i as f32, 0.8, 0.];
        ids.push(partner.id.clone());
        scene.entities.push(partner);
    }
    let mut bars = vec![
        json!({"id":"vida","storage":{"kind":"vitality"}}),
        json!({"id":"energy","capacity":200,"initial":100}),
    ];
    bars.extend((0..16).map(|i| json!({"id":format!("r{i}"),"capacity":200,"initial":100})));
    let names: Vec<Value> = bars.iter().map(|b| b["id"].clone()).collect();
    scene.influence = serde_json::from_value(json!({"version":3,"natures":["dano","cura"],
        "bars":bars,
        "profiles":[{"id":"ser","bars":names,"default_bar":"vida"}],
        "holders":ids.iter().map(|id| json!({"subject":{"kind":"entity","id":id},"profile":"ser"})).collect::<Vec<_>>()}))
    .unwrap();
    let list: Vec<Value> = programs.as_array().unwrap().iter().map(|p| p["id"].clone()).collect();
    scene.programs = serde_json::from_value(json!({"version":16,"programs":programs,
        "statuses":[{"id":"boost","duration_ticks":60}],
        "grants":ids.iter().map(|id| json!({"entity":id,"programs":list})).collect::<Vec<_>>()}))
    .unwrap();
    scene
}
fn amount(polarity: &str, units: i64, bar: Option<&str>) -> Value {
    let mut c = json!({"natures":[if polarity == "add" {"cura"} else {"dano"}],"polarity":polarity,"amount":{"kind":"literal","value":units}});
    if let Some(b) = bar {
        c["bar"] = json!(b);
        c.as_object_mut().unwrap().remove("natures");
    }
    c
}
fn stage(id: &str, select: &str, effects: Value) -> Value {
    json!({"id":id,"select":{"kind":select},"effects":effects})
}
fn influence(components: Vec<Value>) -> Value {
    json!({"kind":"influence","components":components})
}
fn command(e: &mut Engine, v: Value) -> Value {
    e.execute(serde_json::from_value::<Command>(v).unwrap().into())
        .unwrap()
}
fn activate(e: &mut Engine, actor: &str, program: &str, target: &str) {
    command(
        e,
        json!({"op":"programs","operation":{"op":"activate","actor":actor,"program":program,"target":target}}),
    );
}
fn cast(e: &mut Engine, target: &str) {
    activate(e, "player", "mixed", target);
    e.advance(1).unwrap();
}
fn slot(e: &Engine, id: &str) -> usize {
    e.simulation
        .actors
        .actors
        .iter()
        .position(|&i| e.scene.entities[i as usize].id == id)
        .unwrap()
}
fn level(e: &Engine, id: &str, bar: &str) -> i64 {
    e.simulation.bar_level(id, bar).unwrap().0
}
fn events(e: &mut Engine) -> Vec<Value> {
    command(
        e,
        json!({"op":"programs","operation":{"op":"events","after":0}}),
    )["events"]
        .as_array()
        .unwrap()
        .clone()
}
fn influence_state(e: &Engine) -> Value {
    serde_json::to_value(&e.simulation.influence).unwrap()
}
fn verify(e: &Engine) {
    let replay = serde_json::from_str(&serde_json::to_string(&e.replay()).unwrap()).unwrap();
    assert_eq!(Engine::verify_replay(&replay).unwrap()["matched"], true);
    let mut prefix = Engine::replay_at(&replay, Some(e.simulation.tick - 1)).unwrap();
    prefix.advance(1).unwrap();
    assert_eq!(influence_state(&prefix), influence_state(e));
    assert_eq!(
        prefix.simulation.vitality.state,
        e.simulation.vitality.state
    );
}

#[test]
fn self_targeted_cost_and_repeated_effects_change_only_the_caster() {
    let mut e = Engine::new(scene(
        3,
        json!([{"id":"mixed","range":30,
            "costs":[{"bar":"energy","units":{"kind":"literal","value":7}}],
            "stages":[
                stage("a", "caster", json!([influence(vec![amount("add", 20, Some("energy"))])])),
                stage("b", "target", json!([influence(vec![amount("subtract", 11, Some("energy"))])])),
                stage("c", "caster", json!([influence(vec![amount("subtract", 40, None)])])),
                stage("d", "target", json!([influence(vec![amount("add", 10, None)])]))]}]),
    ))
    .unwrap();
    cast(&mut e, "player");
    assert_eq!(level(&e, "player", "energy"), 102);
    assert_eq!(
        e.simulation.vitality.state.actors[slot(&e, "player")]
            .unwrap()
            .units,
        70
    );
    for id in ["partner1", "partner2"] {
        assert_eq!(level(&e, id, "energy"), 100);
        assert_eq!(
            e.simulation.vitality.state.actors[slot(&e, id)]
                .unwrap()
                .units,
            100
        );
    }
    verify(&e);
}

#[test]
fn lethal_exchange_records_both_deaths_in_instance_order_and_leaves_bystander_cast_running() {
    let mut e = Engine::new(scene(
        3,
        json!([
            {"id":"mixed","range":30,"stages":[
                stage("t", "target", json!([influence(vec![amount("subtract", 100, None)])])),
                stage("c", "caster", json!([influence(vec![amount("subtract", 100, None)])]))]},
            {"id":"long","range":30,"activation":{"kind":"cast","ticks":100},"stages":[
                {"id":"s","when":{"kind":"release"},"select":{"kind":"target"},
                 "effects":[influence(vec![amount("add", 1, None)])]}]}]),
    ))
    .unwrap();
    for actor in ["partner1", "partner2"] {
        activate(&mut e, actor, "long", actor);
    }
    e.advance(1).unwrap();
    cast(&mut e, "partner1");
    let deaths = &e.simulation.vitality.state.deaths;
    assert_eq!(deaths.len(), 2);
    assert!(deaths[0].actor_instance.id() < deaths[1].actor_instance.id());
    let dead: Vec<_> = deaths.iter().map(|d| d.actor as usize).collect();
    assert!(dead.contains(&slot(&e, "partner1")) && dead.contains(&slot(&e, "player")));
    e.advance(1).unwrap();
    let ev = events(&mut e);
    let ended = |actor: &str| {
        ev.iter().any(|x| {
            x["actor"] == actor
                && x["program"] == "long"
                && matches!(x["kind"].as_str(), Some("cancelled" | "finished"))
        })
    };
    assert!(ended("partner1"));
    assert!(!ended("partner2"));
    verify(&e);
}

#[test]
fn unaffordable_cost_refuses_the_activation_without_any_write() {
    let mut e = Engine::new(scene(
        3,
        json!([{"id":"mixed","range":30,
            "costs":[{"bar":"energy","units":{"kind":"literal","value":500}}],
            "stages":[
                stage("t", "target", json!([influence(vec![amount("subtract", 100, None)]),
                    {"kind":"status","status":"boost"},
                    {"kind":"stimulus","sound":{"radius":4}}])),
                stage("c", "caster", json!([influence(vec![amount("subtract", 11, Some("energy"))])]))]}]),
    ))
    .unwrap();
    let before = influence_state(&e);
    cast(&mut e, "partner1");
    let ev = events(&mut e);
    assert!(
        ev.iter()
            .any(|x| x["kind"] == "rejected" && x["program"] == "mixed")
    );
    assert!(!ev.iter().any(|x| x["kind"] == "activated"));
    assert_eq!(level(&e, "player", "energy"), 100);
    assert_eq!(
        e.simulation.vitality.state.actors[slot(&e, "partner1")]
            .unwrap()
            .units,
        100
    );
    assert!(e.simulation.vitality.state.deaths.is_empty());
    assert_eq!(
        before["holders"], influence_state(&e)["holders"],
        "no bar changed"
    );
    verify(&e);
}

#[test]
fn eight_costs_and_eight_target_bars_each_apply_once() {
    let costs: Vec<Value> = (8..16)
        .map(|i| json!({"bar":format!("r{i}"),"units":{"kind":"literal","value":1}}))
        .collect();
    let writes: Vec<Value> = (0..8)
        .map(|i| amount("add", 1, Some(&format!("r{i}"))))
        .collect();
    let mut e = Engine::new(scene(
        3,
        json!([{"id":"mixed","range":30,"costs":costs,
            "stages":[stage("t", "target", json!([influence(writes)]))]}]),
    ))
    .unwrap();
    cast(&mut e, "partner1");
    for i in 0..16 {
        let bar = format!("r{i}");
        let (source, target) = if i < 8 { (100, 101) } else { (99, 100) };
        assert_eq!(level(&e, "player", &bar), source, "{bar}");
        assert_eq!(level(&e, "partner1", &bar), target, "{bar}");
        assert_eq!(level(&e, "partner2", &bar), 100, "{bar}");
    }
    verify(&e);
}

#[test]
fn offline_single_player_legacy_and_explicit_control_share_simulation_and_combat() {
    let s = scene(
        1,
        json!([{"id":"mixed","range":30,"stages":[
            stage("t", "target", json!([influence(vec![amount("subtract", 40, None)])])),
            stage("c", "caster", json!([influence(vec![amount("add", 3, Some("energy"))])]))]}]),
    );
    let mut local = Engine::new(s.clone()).unwrap();
    let mut controlled = Engine::new(s).unwrap();
    let binding = controlled
        .execute(
            Command::BindControl {
                actor: "player".into(),
            }
            .into(),
        )
        .unwrap();
    let input = Input {
        x: 1.,
        z: 0.,
        ..Default::default()
    };
    local.execute(Command::SetInput { input }.into()).unwrap();
    controlled
        .execute(
            Command::SetControlInput {
                control: binding["control"].as_str().unwrap().into(),
                input,
            }
            .into(),
        )
        .unwrap();
    local.advance(15).unwrap();
    controlled.advance(15).unwrap();
    cast(&mut local, "player");
    cast(&mut controlled, "player");
    assert_eq!(
        local.simulation.positions(),
        controlled.simulation.positions()
    );
    assert_eq!(influence_state(&local), influence_state(&controlled));
    assert_eq!(
        local.simulation.vitality.state,
        controlled.simulation.vitality.state
    );
    assert_eq!(level(&local, "player", "energy"), 103);
    verify(&local);
    verify(&controlled);
}
