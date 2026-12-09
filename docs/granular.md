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
  `impact` with `impact_speed`, `released`, `anchored`), and `release_speed`
  (see fixed stones). Events are opt-in so large piles do not flood
  the stream.
- `container` (optional): floor at `min.y`, optional walls at the x/z limits,
  for a self-contained box. Without one, stones rest on the scene itself.
  Stones more than 10 m outside the container, or below `solver.kill_below`
  without one, are removed with cause `out_of_bounds`.
- `generators`: seeded jittered grids inside a region, with weighted
  materials. `on_start` generators run when the simulation starts;
  `anchored` generators make fixed stones (below).
- `solver`: iterations, substeps, steps per tick (0 = automatic from the
  largest template size), gravity, damping, query threads, rest thresholds,
  `sleep_seconds` (0 disables sleeping), `collide_scene`, `kill_below`,
  `anchor_on_rest`, `cascade_limit`, `separation_speed` (most speed overlap
  resolution may add per substep, so wedged stones are pushed out, not shot).
- `capacity`: live stones admitted (up to 20,000).

## Scene coupling

With `solver.collide_scene` (default on), every tick the runtime queries the
Rapier colliders overlapping the stones' bounds (sensors excluded): fixed
entities, terrain and mesh colliders, character controllers, dynamic entities
and `mechanics` bodies. Each stone near a collider gets a contact plane from
the exact convex query, resolved with friction like the container planes.
Stones push dynamic bodies back: the reaction impulse is applied at the mean
contact point, capped by the stone's momentum shared by mass, so penetration
recovery does not launch bodies. Stones also hold bodies up: the support stops
a body's approach and carries its weight for the tick, without bounce.

`mechanics` media (water) give stones buoyancy and a linear drag toward
the flow. `mechanics` explosions push stones outward with the same linear
fall-off as for bodies, and wake sleeping ones.

Resting stones fall asleep after `sleep_seconds` at rest: they stop
integrating and act as fixed support for awake neighbours, and sleeping pairs
skip contact queries. A stone wakes when an awake neighbour, a moving
collider or a plane pushes into it, when a nearby stone is removed, or when an
impulse or explosion reaches it.

## Fixed and loose stones

A stone is loose (simulated, sleeping when at rest) or fixed (anchored: held
in place like scenery, costing nothing until disturbed). The same stone moves
between the two:

- Stones of an `anchored` generator settle under gravity and become fixed the
  first time they fall asleep, and again whenever they come to rest after
  being freed. `solver.anchor_on_rest` does the same for every stone.
- A fixed stone comes loose when:
  - a stone it rests on is removed (digging), with the removal's cause;
  - an explosion or impulse would change its speed by at least its material's
    `release_speed` (cause `explosion` or `impulse`);
  - a loose stone hits it at that speed (cause `impact`);
  - a `release` action covers it (with the action's cause);
  - a freed stone it rests on moves away before settling (cause `support`),
    up to `solver.cascade_limit` per tick. A freed stone that stays in place
    keeps holding the stones above it.
- `anchor` fixes every stone in a region where it is.
- `placements` (scene data, usually written by `rocks.scatter`) put single
  stones at exact positions and rotations, each `anchored` or loose, in a
  named `group`. They are created before generators run.

Materials that list them report `released` (cause in `other`, speed change in
`value`) and `anchored` events. Fixed stones also hold up bodies: a grenade
lands on a fixed slope instead of sinking into it.

## Command

`engine_command` → `granular` with `op`:

- `inspect` (live, sleeping, anchored and scene-collider counts; optionally `stones`, `region`, `limit` ≤ 2000)
- `replace` (paused scene; validates everything, resets the runtime)
- `act`: `remove` (region sphere/box, material IDs or tags, limit nearest
  first, cause), `remove_ray` (first stone hit plus a radius), `impulse`,
  `spawn` (run a generator again, optionally above the pile), `release`
  (region, cause) and `anchor` (region). All actions are
  validated before any is queued; they apply on the next tick.
- `pick`: first stone hit by a ray, read-only.
- `events`: the granular part of the shared event stream.

Events go to the same stream as `mechanics`: subject `stone:<id>`, subject
tags = material tags plus `granular` and the material ID, `other` = removal
cause. `Service::on_mechanics_event` subscriptions receive them, so a game can
react, for example to `removed` stones tagged `ore`.

## Performance (release, Apple Silicon, 22 cm stones, 3 steps per tick)

| Stones | Falling together | Settling | At rest |
| --- | --- | --- | --- |
| 700 | 11 ms/tick | 14 ms/tick | 3.5 ms/tick |
| 5,000 (6.4 m wide, 4 m deep) | 170 ms/tick | 157 ms/tick | 28 ms/tick |
| 20,000 (12 m wide, 2.6 m deep) | 1.3 s/tick | 0.6 s/tick | 12 ms/tick |

Resting piles are cheap because sleeping stones skip integration and pair
queries; a mass collapse of thousands of stones runs below real time. Rest is
judged over a window (position near an anchor), so jittering piles still fall
asleep.

## Limits

- Scene colliders are seen as one plane per stone and collider each tick, so
  a stone straddling a sharp concave corner can rest slightly inside it.
  Ropes do not yet collide with stones, and stones do not cast `point`
  projectile hits.
- Not in checkpoints, portable saves, replays or multiplayer; those commands
  refuse while a granular document exists. Scene edits reset the runtime.
- Serial constraint solving on the CPU; sleeping instead of islands. Live
  stones are rebuilt into mesh instances every frame.
- Impact detection uses the velocity change of a stone within one tick, an
  approximation of contact impulses.
- No editor panel yet (MCP first).

The `--stone-world` laboratory window still runs on this core, configured by a
built-in document. It moves out of the engine with the stone-world game.
