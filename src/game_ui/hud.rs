//! HUD bindings: the simulation's `hud` read turned into game UI data, so an
//! authored document can draw bars, slots with cooldowns and charges, statuses
//! and the inventory.
use super::{Value, key};
use serde_json::Value as Json;

/// Seconds per simulation tick.
const TICK: f32 = 1. / 60.;

/// Bindings from a `hud` read:
/// - `hud.bar.<bar>`: fill 0..1; `hud.bar.<bar>.text`: "level / capacity";
/// - `hud.slot.<n>`: program in control slot n; `hud.slot.<n>.ready`: 0..1
///   of its cooldown done; `hud.slot.<n>.text`: name, time left, charges, block;
/// - `hud.statuses`: the statuses with stacks and seconds left;
/// - `hud.inventory`: carried items.
///
/// Ids that are not UI keys are skipped.
pub fn bindings(hud: &Json) -> Vec<(String, Value)> {
    let mut out = Vec::new();
    let mut push = |k: String, v: Value| {
        if key(&k).is_ok() {
            out.push((k, v));
        }
    };
    for b in hud["bars"].as_array().into_iter().flatten() {
        let id = b["bar"].as_str().unwrap_or_default();
        let level = b["level"].as_f64().unwrap_or(0.);
        let capacity = b["capacity"].as_f64().unwrap_or(0.);
        let fill = if capacity > 0. {
            (level / capacity).clamp(0., 1.)
        } else {
            0.
        };
        push(format!("hud.bar.{id}"), Value::Number(fill as f32));
        push(
            format!("hud.bar.{id}.text"),
            Value::Text(format!("{id} {} / {}", level.round(), capacity.round())),
        );
    }
    for p in hud["programs"].as_array().into_iter().flatten() {
        let Some(slot) = p["slot"].as_u64() else {
            continue;
        };
        let id = p["program"].as_str().unwrap_or_default();
        let left = p["cooldown_left"].as_u64().unwrap_or(0) as f32;
        let total = p["cooldown"].as_u64().unwrap_or(0) as f32;
        let ready = if left <= 0. || total <= 0. {
            1.
        } else {
            (1. - left / total).clamp(0., 1.)
        };
        let mut text = format!("{slot} · {id}");
        if left > 0. {
            text += &format!(" · {:.1} s", left * TICK);
        }
        if let Some(n) = p["charges"].as_u64() {
            text += &format!(" · {n} cargas");
        }
        if let Some(b) = p["blocked"].as_str() {
            text += &format!(" · {b}");
        }
        push(format!("hud.slot.{slot}"), Value::Text(id.to_string()));
        push(format!("hud.slot.{slot}.ready"), Value::Number(ready));
        push(format!("hud.slot.{slot}.text"), Value::Text(text));
    }
    let statuses: Vec<String> = hud["statuses"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|s| {
            format!(
                "{} ×{} ({:.1} s)",
                s["status"].as_str().unwrap_or("?"),
                s["stacks"].as_u64().unwrap_or(1),
                s["left"].as_u64().unwrap_or(0) as f32 * TICK
            )
        })
        .collect();
    push(
        "hud.statuses".into(),
        Value::Text(if statuses.is_empty() {
            "—".into()
        } else {
            statuses.join(", ")
        }),
    );
    let items: Vec<String> = hud["inventory"]["stacks"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|s| format!("{} ×{}", s["item"].as_str().unwrap_or("?"), s["count"]))
        .collect();
    push(
        "hud.inventory".into(),
        Value::Text(if items.is_empty() {
            "—".into()
        } else {
            items.join(", ")
        }),
    );
    out.truncate(128);
    out
}
