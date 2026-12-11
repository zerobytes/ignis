#[path = "support/programs.rs"]
mod programs;
use ignis::{
    engine::{Command, Engine},
    model::{RoomRecipe, Scene},
    population::Outcome,
};
use serde_json::{Value, json};

fn scene() -> Scene {
    let mut s = RoomRecipe {
        obstacles: 0,
        width: 24.,
        depth: 20.,
        ..Default::default()
    }
    .generate()
    .unwrap();
    let p = s.entities.iter_mut().find(|e| e.id == "player").unwrap();
    p.transform.position = [-4., 0.8, 0.];
    p.footsteps = None;
    s.entities.push(serde_json::from_value(json!({"id":"target","name":"target","body":"npc","color":[0.7,0.2,0.8],"transform":{"position":[2,0.8,0],"size":[0.6,1.6,0.6]},"npc":{"target":"player","awareness":{"mode":"omniscient"},"surface":"floor","speed":3,"stop_distance":0.5,"enabled":true}})).unwrap());
    for id in ["player", "target"] {
        let e = s.entities.iter_mut().find(|e| e.id == id).unwrap();
        e.vitality =
            Some(serde_json::from_value(json!({"initial":900,"maximum":1000,"scale":1})).unwrap());
    }
    let mut template = s
        .entities
        .iter()
        .find(|e| e.id == "target")
        .unwrap()
        .clone();
    template.id = "guard".into();
    template.npc.as_mut().unwrap().enabled = true;
    template.npc.as_mut().unwrap().target = None;
    let mut healer = template.clone();
    healer.id = "healer".into();
    healer.color = [0.2, 0.8, 0.4];
    healer.vitality.as_mut().unwrap().initial = 500;
    s.npc_templates = vec![template, healer];
    s.entities
        .iter_mut()
        .find(|e| e.id == "target")
        .unwrap()
        .npc
        .as_mut()
        .unwrap()
        .enabled = false;
    programs::life(&mut s, json!([{"id":"energy","capacity":1000,"initial":1000}]));
    programs::bullet(&mut s);
    let cost = |units: i64| json!([{"bar":"energy","units":programs::literal(units)}]);
    let mut bolt = programs::shot("bolt", 12, json!([programs::influence(-10)]));
    bolt["costs"] = cost(5);
    let mut dot = programs::program("dot", "target", json!([{"kind":"status","status":"dot"}]));
    dot["costs"] = cost(5);
    let all: &[&str] = &["bolt", "dot", "power", "slow", "kill", "revive"];
    programs::programs(
        &mut s,
        json!([bolt, dot,
            programs::program("power", "caster", json!([{"kind":"status","status":"power"}])),
            {"id":"slow","range":1,"cooldown":{"ticks":30},"costs":cost(7),"activation":{"kind":"cast","ticks":10},
             "stages":[{"id":"s","when":{"kind":"release"},"select":{"kind":"caster"},"effects":[programs::influence(10)]}]},
            programs::kill(), programs::revive(100)]),
        json!([{"id":"dot","duration_ticks":15,"stacking":{"kind":"stack","max":8},
                "pulse":{"every_ticks":5,"components":[{"natures":["dano"],"polarity":"subtract","amount":programs::literal(10)}]}},
               {"id":"power","duration_ticks":120}]),
        &[("player", all), ("target", &all[..4]), ("guard", &all[..4]), ("healer", &["slow"])],
    );
    s
}
fn run(e: &mut Engine, c: Command) -> Value {
    e.execute(c.into()).unwrap()
}
fn remove(e: &mut Engine, id: &str) -> Value {
    run(e, Command::DespawnActor { actor: id.into() })
}
fn activate(e: &mut Engine, id: &str, program: &str, target: Option<&str>) {
    programs::command(
        e,
        programs::operation(json!({"op":"activate","actor":id,"program":program,"target":target})),
    )
    .unwrap();
}
fn statuses(e: &Engine, id: &str) -> usize {
    e.simulation.inspect_programs()["statuses"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|s| s["target"] == id)
        .count()
}
fn ready(e: &Engine, id: &str, program: &str) -> Option<u64> {
    e.simulation.inspect_programs()["cooldowns"][id]["programs"][program].as_u64()
}
fn slot(e: &Engine, id: &str) -> usize {
    e.simulation
        .actors
        .actors
        .iter()
        .position(|&i| e.simulation.definitions().entities[i as usize].id == id)
        .unwrap()
}
fn hp(e: &Engine, id: &str) -> i64 {
    e.simulation.vitality.state.actors[slot(e, id)]
        .unwrap()
        .units
}
fn token(e: &mut Engine, id: &str) -> String {
    run(e, Command::InspectInstances)["instances"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["authored_id"] == id)
        .unwrap()["reference"]
        .as_str()
        .unwrap()
        .into()
}

fn queue(e: &mut Engine, t: &str, p: [f32; 3]) {
    run(
        e,
        Command::SpawnActor {
            template: t.into(),
            position: p,
            target: None,
        },
    );
}
fn latest(e: &Engine) -> String {
    let r = e.simulation.population.receipts.back().unwrap();
    assert_eq!(r.outcome, Outcome::Spawned);
    e.simulation
        .actors
        .label(e.simulation.definitions(), r.instance.unwrap())
        .unwrap()
        .into()
}
fn birth(e: &mut Engine, t: &str, p: [f32; 3]) -> String {
    queue(e, t, p);
    e.advance(1).unwrap();
    latest(e)
}
fn replays(e: &Engine) {
    assert_eq!(Engine::verify_replay(&e.replay()).unwrap()["matched"], true);
}

#[test]
fn templates_are_data_not_individuals_and_birth_preserves_authoring_and_survivors() {
    let mut e = Engine::new(scene()).unwrap();
    let scene = e.scene.clone();
    let initial = e.simulation.positions();
    let survivor = token(&mut e, "player");
    assert!(!initial.contains_key("guard"));
    assert_eq!(e.simulation.npcs.len(), 1);
    queue(&mut e, "guard", [0., 0.8, 4.]);
    assert_eq!(e.simulation.positions(), initial);
    replays(&e);
    e.advance(1).unwrap();
    let id = latest(&e);
    let a = slot(&e, &id);
    assert_eq!(e.scene, scene);
    assert_eq!(token(&mut e, "player"), survivor);
    assert_eq!(hp(&e, &id), 900);
    assert_eq!(programs::level(&e, &id, "energy"), 1000);
    assert_eq!(e.simulation.vitality.state.lives[a], 0);
    assert_eq!(e.simulation.npcs.len(), 2);
    assert!(
        e.simulation
            .definitions()
            .entities
            .iter()
            .find(|x| x.id == id)
            .unwrap()
            .npc
            .as_ref()
            .unwrap()
            .enabled
    );
    for c in [
        Command::Inspect,
        Command::InspectTargeting,
        Command::InspectKnowledge,
        Command::InspectRelations,
        Command::InspectTerritory,
        Command::InspectObjectives,
        Command::InspectHearing,
        Command::InspectMobility,
        Command::InspectPassages,
    ] {
        run(&mut e, c);
    }
    run(
        &mut e,
        Command::SelectEntity {
            id: Some(id.clone()),
        },
    );
    assert_eq!(e.selected_id(), Some(id.as_str()));
    replays(&e);
}

#[test]
fn reuse_has_new_identity_fresh_health_resources_cooldowns_casts_and_buffs() {
    let mut e = Engine::new(scene()).unwrap();
    let first = birth(&mut e, "guard", [0., 0.8, 4.]);
    let a = slot(&e, &first);
    let old = e.simulation.actors.reference(a as u16);
    let old_token = token(&mut e, &first);
    activate(&mut e, &first, "power", None);
    e.advance(1).unwrap();
    assert_eq!(statuses(&e, &first), 1);
    activate(&mut e, &first, "slow", None);
    e.advance(11).unwrap();
    assert!(ready(&e, &first, "slow").unwrap() > e.simulation.tick);
    assert_eq!(programs::level(&e, &first, "energy"), 993);
    activate(&mut e, &first, "bolt", Some("player"));
    e.advance(1).unwrap();
    remove(&mut e, &first);
    queue(&mut e, "healer", [0., 0.8, 4.]);
    e.advance(1).unwrap();
    let next = latest(&e);
    assert_eq!(slot(&e, &next), a);
    let current = e.simulation.actors.reference(a as u16);
    assert_ne!(current, old);
    assert_ne!(current.instance, old.instance);
    assert_ne!(current.generation, old.generation);
    assert_eq!(hp(&e, &next), 500);
    assert_eq!(programs::level(&e, &next, "energy"), 1000);
    assert_eq!(ready(&e, &next, "slow"), None);
    assert!(!programs::running(&e, &next, "slow"));
    assert_eq!(e.simulation.vitality.state.lives[a], 0);
    assert_eq!(statuses(&e, &next), 0);
    assert!(e.simulation.npcs[&next].memory.is_none());
    assert!(
        programs::command(
            &mut e,
            programs::operation(json!({"op":"activate","actor":old_token,"program":"bolt"}))
        )
        .is_err()
    );
    assert!(
        programs::command(
            &mut e,
            programs::operation(json!({"op":"activate","actor":next,"program":"dot"}))
        )
        .is_err()
    );
    activate(&mut e, &next, "slow", None);
    e.advance(12).unwrap();
    assert_eq!(programs::level(&e, &next, "energy"), 993);
    replays(&e);
}

#[test]
fn stale_commands_and_target_bindings_never_retarget_recycled_slots() {
    let mut e = Engine::new(scene()).unwrap();
    let id = birth(&mut e, "guard", [0., 0.8, 4.]);
    let a = slot(&e, &id);
    let old = e.simulation.actors.reference(a as u16);
    activate(&mut e, &id, "slow", None);
    activate(&mut e, "player", "bolt", Some(&id));
    remove(&mut e, &id);
    queue(&mut e, "healer", [0., 0.8, 4.]);
    e.advance(1).unwrap();
    let next = latest(&e);
    assert_eq!(hp(&e, &next), 500);
    assert!(!programs::running(&e, &id, "slow"));
    assert!(!programs::running(&e, &next, "slow"));
    assert_ne!(e.simulation.actors.reference(a as u16), old);
    let old2 = e.simulation.actors.reference(a as u16);
    run(
        &mut e,
        Command::SpawnActor {
            template: "guard".into(),
            position: [4., 0.8, 4.],
            target: Some(next.clone()),
        },
    );
    remove(&mut e, &next); // birth before removal: binding freezes old individual
    e.advance(1).unwrap();
    let born = e
        .simulation
        .population
        .receipts
        .iter()
        .rev()
        .find(|r| r.outcome == Outcome::Spawned)
        .unwrap()
        .instance
        .unwrap();
    assert_ne!(born, old2);
    e.advance(1).unwrap();
    replays(&e);
}

#[test]
fn failed_positions_and_missing_target_are_atomic_without_identity_consumption() {
    let mut e = Engine::new(scene()).unwrap();
    let identities = e.simulation.actors.instance_snapshot();
    for p in [
        [2., 0.8, 0.],
        [0., -0.5, 4.],
        [100., 0.8, 100.],
        [0., 5., 4.],
    ] {
        queue(&mut e, "guard", p);
    }
    let before = e.snapshot();
    assert!(
        e.execute(
            Command::SpawnActor {
                template: "missing".into(),
                position: [0., 0.8, 4.],
                target: None
            }
            .into()
        )
        .is_err()
    );
    assert_eq!(e.snapshot(), before);
    assert!(
        e.execute(
            Command::SpawnActor {
                template: "guard".into(),
                position: [f32::NAN, 0., 0.],
                target: None
            }
            .into()
        )
        .is_err()
    );
    e.advance(1).unwrap();
    assert_eq!(e.simulation.actors.instance_snapshot(), identities);
    assert!(
        e.simulation
            .population
            .receipts
            .iter()
            .all(|r| matches!(r.outcome, Outcome::Occupied | Outcome::UnsupportedPosition))
    );
    run(
        &mut e,
        Command::DespawnActor {
            actor: "target".into(),
        },
    );
    run(
        &mut e,
        Command::SpawnActor {
            template: "guard".into(),
            position: [0., 0.8, 4.],
            target: Some("target".into()),
        },
    );
    e.advance(1).unwrap();
    assert_eq!(
        e.simulation.population.receipts.back().unwrap().outcome,
        Outcome::InstanceUnavailable
    );
    replays(&e);
}

#[test]
fn full_pool_respects_queue_order_and_same_template_instances_are_independent() {
    let mut e = Engine::new(scene()).unwrap();
    let mut ids = vec![];
    for i in 0..7 {
        ids.push(birth(&mut e, "guard", [-6. + i as f32 * 2., 0.8, 5.]));
    }
    assert_eq!(e.simulation.npcs.len(), 8);
    let old = e.simulation.actors.instance_snapshot();
    queue(&mut e, "healer", [0., 0.8, -5.]);
    remove(&mut e, &ids[0]);
    e.advance(1).unwrap();
    assert_eq!(
        e.simulation
            .population
            .receipts
            .iter()
            .rev()
            .nth(1)
            .unwrap()
            .outcome,
        Outcome::Capacity
    );
    assert_ne!(e.simulation.actors.instance_snapshot(), old);
    let new = birth(&mut e, "healer", [0., 0.8, -5.]);
    assert_eq!(hp(&e, &new), 500);
    assert_eq!(hp(&e, &ids[1]), 900);
    activate(&mut e, "player", "bolt", Some(&ids[2]));
    e.advance(60).unwrap();
    assert!(hp(&e, &ids[2]) < 900);
    assert_eq!(hp(&e, &ids[3]), 900);
    remove(&mut e, &new);
    queue(&mut e, "guard", [0., 0.8, -5.]);
    e.advance(1).unwrap();
    assert_eq!(
        e.simulation.population.receipts.back().unwrap().outcome,
        Outcome::Spawned
    );
    replays(&e);
}

#[test]
fn old_paid_effects_land_after_a_different_template_reuses_storage() {
    let mut s = scene();
    let n = s.npc_templates[0].npc.as_mut().unwrap();
    n.target = Some("player".into());
    n.stop_distance = 5.;
    let mut e = Engine::new(s).unwrap();
    let id = birth(&mut e, "guard", [0., 0.8, 2.]);
    activate(&mut e, &id, "power", None);
    e.advance(1).unwrap();
    activate(&mut e, &id, "dot", Some("player"));
    e.advance(1).unwrap();
    activate(&mut e, &id, "bolt", Some("player"));
    e.advance(1).unwrap();
    remove(&mut e, &id);
    queue(&mut e, "healer", [0., 0.8, -4.]);
    e.advance(1).unwrap();
    let new = latest(&e);
    e.advance(80).unwrap();
    assert_eq!(hp(&e, &new), 500);
    assert_eq!(hp(&e, "player"), 860);
    assert_eq!(programs::level(&e, &new, "energy"), 1000);
    replays(&e);
}

#[test]
fn repeated_reuse_keeps_live_maps_bounded_and_old_tokens_invalid() {
    let mut e = Engine::new(scene()).unwrap();
    let mut previous: Option<String> = None;
    for i in 0..300 {
        if let Some(id) = previous.take() {
            remove(&mut e, &id);
        }
        let id = birth(
            &mut e,
            if i % 2 == 0 { "guard" } else { "healer" },
            [0., 0.8, 4.],
        );
        assert_eq!(e.simulation.npcs.len(), 2);
        assert_eq!(e.simulation.navigation.len(), 2);
        assert!(e.simulation.mobility.states.len() <= 2);
        assert!(e.simulation.mobility.compiled.len() <= 2);
        assert!(e.simulation.patrols.len() <= 2);
        previous = Some(id);
    }
    assert_eq!(e.simulation.population.receipts.len(), 256);
    assert!(e.simulation.population.dropped_receipts > 0);
    replays(&e);
}

#[test]
fn template_edits_reset_and_undo_atomically_restore_authoring_not_spawned_state() {
    let mut e = Engine::new(scene()).unwrap();
    let id = birth(&mut e, "guard", [0., 0.8, 4.]);
    let old = token(&mut e, &id);
    let before = e.snapshot();
    let mut bad = e.scene.npc_templates.clone();
    bad[0].npc.as_mut().unwrap().speed = -1.;
    assert!(
        e.execute(Command::SetNpcTemplates { templates: bad }.into())
            .is_err()
    );
    assert_eq!(e.snapshot(), before);
    let mut templates = e.scene.npc_templates.clone();
    templates[0].vitality.as_mut().unwrap().initial = 321;
    run(&mut e, Command::SetNpcTemplates { templates });
    assert_eq!(e.simulation.tick, 0);
    assert!(e.simulation.position(&id).is_none());
    assert!(
        e.execute(Command::DespawnActor { actor: old }.into())
            .is_err()
    );
    let next = birth(&mut e, "guard", [0., 0.8, 4.]);
    assert_eq!(hp(&e, &next), 321);
    run(&mut e, Command::Undo);
    let next = birth(&mut e, "guard", [0., 0.8, 4.]);
    assert_eq!(hp(&e, &next), 900);
    replays(&e);
}

#[test]
fn resurrection_life_counter_does_not_survive_a_new_birth() {
    let s = scene();
    let mut e = Engine::new(s).unwrap();
    let id = birth(&mut e, "guard", [0., 0.8, 4.]);
    let a = slot(&e, &id);
    activate(&mut e, "player", "kill", Some(&id));
    e.advance(1).unwrap();
    assert_eq!(hp(&e, &id), 0);
    activate(&mut e, "player", "revive", Some(&id));
    e.advance(1).unwrap();
    assert_eq!(e.simulation.vitality.state.lives[a], 1);
    remove(&mut e, &id);
    queue(&mut e, "guard", [0., 0.8, 4.]);
    e.advance(1).unwrap();
    let new = latest(&e);
    assert_eq!(slot(&e, &new), a);
    assert_eq!(hp(&e, &new), 900);
    assert_eq!(e.simulation.vitality.state.lives[a], 0);
    replays(&e);
}

#[test]
fn airborne_birth_requires_capability_and_flight_state_is_new() {
    let mut s = scene();
    let n = s.npc_templates[0].npc.as_mut().unwrap();
    n.mobility = Some(serde_json::from_value(json!({"walk":false,"fly_speed":3})).unwrap());
    n.flight = Some(serde_json::from_value(json!({"mode":"straight"})).unwrap());
    n.local_connections =
        Some(serde_json::from_value(json!({"walk":false,"fly":true,"max_distance":8})).unwrap());
    let mut e = Engine::new(s).unwrap();
    let id = birth(&mut e, "guard", [0., 5., 4.]);
    assert!(e.simulation.mobility.states.contains_key(&id));
    e.advance(10).unwrap();
    let p = e.simulation.position(&id).unwrap();
    assert!((p[1] - 5.).abs() < 0.1);
    remove(&mut e, &id);
    queue(&mut e, "healer", [0., 0.8, 4.]);
    e.advance(1).unwrap();
    let new = latest(&e);
    assert!(!e.simulation.mobility.states.contains_key(&id));
    assert!(!e.simulation.mobility.states.contains_key(&new));
    assert!(!e.simulation.mobility.compiled.contains_key(&id));
    replays(&e);
}

#[test]
fn recycled_low_slot_does_not_execute_before_older_individual() {
    let mut s = scene();
    s.entities.iter_mut().find(|e| e.id == "target").unwrap().id = "aaa".into();
    let mut e = Engine::new(s).unwrap();
    remove(&mut e, "aaa");
    let born = birth(&mut e, "guard", [0., 0.8, 4.]);
    assert!(slot(&e, &born) < slot(&e, "player"));
    activate(&mut e, &born, "power", None);
    activate(&mut e, "player", "power", None);
    e.advance(1).unwrap();
    // The older individual (the player) acts first, though its slot is higher.
    let order: Vec<_> = programs::events(&mut e)
        .into_iter()
        .filter(|x| x["kind"] == "activated" && x["program"] == "power")
        .map(|x| x["actor"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(order, ["player".to_string(), born.clone()]);
    replays(&e);
}

#[test]
fn old_periodic_target_is_not_replaced_and_surviving_cast_keeps_deadline() {
    let mut e = Engine::new(scene()).unwrap();
    let id = birth(&mut e, "guard", [0., 0.8, 4.]);
    activate(&mut e, "player", "dot", Some(&id));
    e.advance(1).unwrap();
    activate(&mut e, "player", "slow", None);
    e.advance(1).unwrap();
    assert!(programs::running(&e, "player", "slow"));
    remove(&mut e, &id);
    queue(&mut e, "guard", [0., 0.8, 4.]);
    e.advance(1).unwrap();
    let fresh = latest(&e);
    assert!(programs::running(&e, "player", "slow"));
    e.advance(20).unwrap();
    assert_eq!(hp(&e, &fresh), 900);
    assert_eq!(programs::level(&e, "player", "energy"), 988);
    replays(&e);
}

#[test]
fn patrol_footsteps_and_navigation_start_fresh_after_reuse() {
    let mut s = scene();
    let t = &mut s.npc_templates[0];
    t.footsteps = Some(
        serde_json::from_value(json!({"surface":"floor","stride":0.4,"radius":5,"min_speed":0.1}))
            .unwrap(),
    );
    t.npc.as_mut().unwrap().patrol=Some(serde_json::from_value(json!({"route":{"kind":"points","points":[[4,4],[0,4]]},"traversal":"loop","wait_ticks":10,"travel_ticks":900,"retry_ticks":60,"arrival_distance":0.25})).unwrap());
    let mut e = Engine::new(s).unwrap();
    let id = birth(&mut e, "guard", [0., 0.8, 4.]);
    e.advance(70).unwrap();
    assert!(e.simulation.footsteps.states[&id].emitted > 0);
    remove(&mut e, &id);
    let new = birth(&mut e, "guard", [0., 0.8, 4.]);
    assert!(!e.simulation.footsteps.states.contains_key(&id));
    assert_eq!(e.simulation.footsteps.states[&new].emitted, 0);
    assert!(!e.simulation.patrols.contains_key(&id));
    assert!(!e.simulation.patrol_routes.contains_key(&id));
    assert_eq!(e.simulation.patrols.len(), 1);
    e.advance(70).unwrap();
    assert!(e.simulation.footsteps.states[&new].emitted > 0);
    replays(&e);
}

#[test]
fn passage_capacity_refusal_is_atomic_then_released_slot_accepts_birth() {
    let mut s: Scene =
        serde_json::from_str(include_str!("../examples/npc-passages.scene.json")).unwrap();
    s.normalize();
    let mut t = s.entities.iter().find(|e| e.id == "alpha").unwrap().clone();
    t.id = "walker".into();
    t.npc.as_mut().unwrap().enabled = false;
    s.npc_templates = vec![t];
    let mut e = Engine::new(s).unwrap();
    let prior = e.simulation.actors.instance_snapshot();
    queue(&mut e, "walker", [-6., 0.8, 3.]);
    e.advance(1).unwrap();
    assert_eq!(
        e.simulation.population.receipts.back().unwrap().outcome,
        Outcome::PassageCapacity
    );
    assert_eq!(e.simulation.actors.instance_snapshot(), prior);
    remove(&mut e, "alpha");
    let id = birth(&mut e, "walker", [-6., 0.8, 3.]);
    assert!(!e.simulation.passages.agents.contains_key("alpha"));
    assert!(e.simulation.passages.agents.contains_key(&id));
    replays(&e);
}

#[test]
fn queued_cancel_for_retired_source_cannot_cancel_newborn() {
    let mut e = Engine::new(scene()).unwrap();
    let id = birth(&mut e, "guard", [0., 0.8, 4.]);
    let a = slot(&e, &id);
    activate(&mut e, &id, "slow", None);
    e.advance(1).unwrap();
    assert!(programs::running(&e, &id, "slow"));
    programs::command(
        &mut e,
        programs::operation(json!({"op":"cancel","actor":id,"program":"slow"})),
    )
    .unwrap();
    remove(&mut e, &id);
    queue(&mut e, "healer", [0., 0.8, 4.]);
    e.advance(1).unwrap();
    let next = latest(&e);
    assert_eq!(slot(&e, &next), a);
    let ev = programs::events(&mut e);
    let ended = ev
        .iter()
        .filter(|x| x["actor"] == id.as_str() && x["kind"] == "cancelled")
        .count();
    assert!(ended <= 1);
    assert!(!ev.iter().any(|x| x["actor"] == next.as_str()));
    replays(&e);
}

#[test]
fn born_npc_acquires_its_own_evidence_and_replacement_does_not_inherit_it() {
    let mut s = scene();
    let n = s.npc_templates[0].npc.as_mut().unwrap();
    n.awareness=Some(serde_json::from_value(json!({"mode":"perceptive","vision_range":12,"fov_degrees":360,"initial_facing_degrees":0,"memory_ticks":300,"search_ticks":60,"search_turn_degrees_per_second":90})).unwrap());
    let mut e = Engine::new(s).unwrap();
    run(
        &mut e,
        Command::SpawnActor {
            template: "guard".into(),
            position: [-1., 0.8, 0.],
            target: Some("player".into()),
        },
    );
    e.advance(1).unwrap();
    let first = latest(&e);
    assert!(e.simulation.npcs[&first].observed_this_tick);
    assert!(e.simulation.npcs[&first].memory.is_some());
    e.advance(60).unwrap();
    assert!(e.simulation.position(&first).unwrap()[0] < -2.);
    remove(&mut e, &first);
    let next = birth(&mut e, "guard", [0., 0.8, 4.]);
    assert!(e.simulation.npcs[&next].memory.is_none());
    assert!(!e.simulation.npcs[&next].observed_this_tick);
    replays(&e);
}

#[test]
fn malformed_templates_are_rejected_without_reset_or_partial_edit() {
    let mut e = Engine::new(scene()).unwrap();
    birth(&mut e, "guard", [0., 0.8, 4.]);
    let original = e.scene.npc_templates.clone();
    let mut cases = vec![];
    let mut t = original[0].clone();
    t.id = "player".into();
    cases.push(vec![t]);
    let mut t = original[0].clone();
    t.id = "_ignis_bad".into();
    cases.push(vec![t]);
    let mut t = original[0].clone();
    t.body = Some(ignis::model::BodyKind::Fixed);
    cases.push(vec![t]);
    let mut t = original[0].clone();
    t.npc.as_mut().unwrap().target = Some("missing".into());
    cases.push(vec![t]);
    cases.push(
        (0..17)
            .map(|i| {
                let mut t = original[0].clone();
                t.id = format!("template{i}");
                t
            })
            .collect(),
    );
    for templates in cases {
        let before = e.snapshot();
        assert!(
            e.execute(Command::SetNpcTemplates { templates }.into())
                .is_err()
        );
        assert_eq!(e.snapshot(), before);
    }
    replays(&e);
}
