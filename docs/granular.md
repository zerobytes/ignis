# Granular stones

Many convex stones with gravity, contact, friction, rotation and stacking,
plus removal (digging), impulses and seeded generation. The engine owns the
mechanism; a game composes it with data and reacts to its events.

Code: `src/granular/document.rs` (data and validation), `src/granular/solver.rs`
(position-based contact solver), `src/granular/queries.rs` (parallel convex
contact queries), `src/physics/granular.rs` (simulation runtime, rendering,
events), `src/engine_granular.rs` (command).

## Data (scene format 141)

The scene's optional `granular` document holds:

- `templates`: convex shapes, `chamfered_box` or `hull`, with an optional
  `linear` 3×3 map and a `size` in meters. One geometry per template serves
  rendering, picking and contacts.
- `materials`: density (kg/m³), friction, color, roughness, metallic, `tags`,
  and which `events` the material reports (`removed`, `came_to_rest`,
  `impact`, with `impact_speed`). Events are opt-in so large piles do not flood
  the stream.
- `container`: floor at `min.y`, optional walls at the x/z limits. Stones more
  than 10 m outside are removed with cause `out_of_bounds`.
- `generators`: seeded jittered grids inside a region, with weighted
  materials. `on_start` generators run when the simulation starts.
- `solver`: iterations, substeps, steps per tick (0 = automatic from the
  largest template size), gravity, damping, query threads, rest thresholds.
- `capacity`: live stones admitted (up to 20,000).

## Command

`engine_command` → `granular` with `op`:

- `inspect` (optionally `stones`, `region`, `limit` ≤ 2000)
- `replace` (paused scene; validates everything, resets the runtime)
- `act`: `remove` (region sphere/box, material IDs or tags, limit nearest
  first, cause), `remove_ray` (first stone hit plus a radius), `impulse`,
  `spawn` (run a generator again, optionally above the pile). All actions are
  validated before any is queued; they apply on the next tick.
- `pick`: first stone hit by a ray, read-only.
- `events`: the granular part of the shared event stream.

Events go to the same stream as `mechanics`: subject `stone:<id>`, subject
tags = material tags plus `granular` and the material ID, `other` = removal
cause. `Service::on_mechanics_event` subscriptions receive them, so a game can
react, for example to `removed` stones tagged `ore`.

## Limits

- Stones collide with each other and the container only; not yet with Rapier
  bodies, characters, ropes or thrown bodies, nor with scene terrain.
- Not in checkpoints, portable saves, replays or multiplayer; those commands
  refuse while a granular document exists. Scene edits reset the runtime.
- Serial constraint solving on the CPU; no sleeping or islands yet. Live
  stones are rebuilt into mesh instances every frame.
- Impact detection uses the velocity change of a stone within one tick, an
  approximation of contact impulses.
- No editor panel yet (MCP first).

The `--stone-world` laboratory window still runs on this core, configured by a
built-in document. It moves out of the engine with the stone-world game.
