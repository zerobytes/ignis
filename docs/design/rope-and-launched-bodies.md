# Design — ropes, launched bodies, volumes and events

Status: **first proof implemented (2026-12-08)**; see
[What was built](#what-was-built) for where the code differs from this proposal.
It applies the [extension model](../extension-model.md): each piece is an
engine module registered through the same registry a game uses.

Guiding use cases (guides for parameters, never special cases): fishing rod
with hook and float, harpoon, grappling hook, tow line, slow fireball, grenade,
7.62 mm round.

## Where the code stands

- Simulation runs at a fixed 60 Hz tick (`src/physics.rs:1861`) on Rapier
  0.30.1. `Simulation` owns an `ImpulseJointSet` and `MultibodyJointSet`
  (`src/physics.rs:93`) that are never populated: there are no gameplay joints.
- Dynamic actor bodies already use Rapier CCD with rotations locked
  (`src/physics.rs:292`).
- An XPBD solver with compliant distance/attachment constraints exists, but only
  for botany: f64 lattice bound to compiled plant data, a ground plane and proxy
  contacts (`src/botany/dynamics.rs:1`, `step` at `:682`).
- Projectiles are straight sweeps, 0.1–100 m/s, ≤ 100 m (`src/projectiles.rs:15`).
- Triggers list up to 32 explicit target IDs and emit `Enter`/`Exit`
  (`src/trigger.rs:14`, `:43`); there are no volume tags, no buoyancy and no way
  for game code to subscribe.
- A window can only be requested at process start (`src/main.rs:223`).

## 1. Rope mechanism

### Approach options

| | Rapier joints | Chain of rigid bodies + joints | XPBD particle rope (recommended) |
| --- | --- | --- | --- |
| Sag, wrap and shape along the length | No (`RopeJoint` is only a max distance between two bodies) | Yes | Yes |
| Attachments anywhere along the length | No | At segment boundaries | At any arc-length position |
| Elasticity | Spring joint, one segment | Per joint | Compliance per segment, exact XPBD meaning |
| Large mass ratios (hook vs. fish vs. player) | Stable | Often unstable | Stable with enough iterations |
| Reel in/out | Change max length | Add/remove bodies (costly) | Change rest length at the reel node, add/remove particles |
| Cost | Lowest | High (one Rapier body per segment) | Moderate, independent of Rapier islands |

Recommendation: an **XPBD particle rope** in a new engine module, coupled two
ways with Rapier bodies. Extract the compliant distance/attachment constraint
core from botany into a shared XPBD kernel so plants and ropes use the same
math; botany keeps its lattice and growth logic on top.

Coupling: rope particles collide with Rapier colliders through shape casts
(capsule per segment); an attachment to a Rapier body applies the constraint
impulse to that body each substep. The rope steps inside the physics tick, after
character controllers and before triggers, so volume events see final positions.

### Parameters

- `length_m`, `segment_length_m` (resolution), `linear_density_kg_per_m`
- `stretch_compliance` (elasticity; 0 = inextensible), `bend_compliance`
- `damping`, `drag_coefficient` (air and water separately)
- `break_tension_n` (optional), `collision_radius_m`, `collides_with` (layers/tags)
- `iterations`, `substeps`
- `reel`: `anchor` (body or point), `speed_m_per_s`, `min_length_m`, `max_length_m`, `max_force_n`
- `attachments[]`: `{ at: arc_length_m | "end" | "start", body: entity/instance,
  local_offset, slide: bool, friction }` — any number, anywhere; `slide` lets a
  float or bead move along the rope.

## 2. Launched bodies (ability delivery)

A new delivery `thrown_body` replaces nothing: `direct` and `projectile` stay.

- `representation`: `rigid_body` (full Rapier body: bounces, rolls, can be
  roped) or `point` (analytic ballistic sweep, no Rapier body; for large numbers
  of fast rounds).
- `speed_m_per_s` up to ~1500; `inherit_velocity` (fraction of the thrower's)
- `mass_kg`, `shape` (sphere/capsule/box/mesh ref), `restitution`, `friction`
- `gravity_scale`, `drag_coefficient`, `drag_area_m2` (quadratic drag)
- `ccd: true` for fast bodies; at 850 m/s a body moves ~14 m per tick, so CCD
  (rigid) or a swept ray (point) is mandatory
- `lifetime_ticks`, `fuse_ticks` (grenade), `on_rest_ticks` (settle detection)
- `attach_rope`: rope template + which end the body occupies
- `effects_on`: `impact` | `fuse` | `enter_volume` | `rest` → existing ability
  effects (damage, area, buff…) keep working.

Use-case mapping: slow fireball = point, 8 m/s, gravity 0; grenade = rigid,
15 m/s, restitution 0.3, fuse 180 ticks, area effect; 7.62 round = point,
850 m/s, drag on, impact damage; harpoon = rigid, 40 m/s, rope 25 m, attach on
impact; fishing hook = rigid, light, rope 30 m with reel at the rod tip, float
attached with `slide` at 1 m.

## 3. Volume tags and buoyancy

- Triggers gain `tags` (e.g. `water`) and select targets by query (tags, layers)
  instead of only listing IDs.
- A `medium` on a volume: `density_kg_per_m3`, `linear_drag`, `angular_drag`,
  optional flow velocity. Bodies and rope particles inside get buoyancy
  (submerged volume approximated per shape) and drag. Ignis water rendering
  stays separate.

## 4. Subscribable events

One engine event stream per tick, deterministic order, recorded in replay:

- `entered_volume { body, volume, tags }`, `left_volume { … }`
- `impact { body, other, point, normal, relative_speed }`
- `attached { rope, body, at }`, `detached { … }`
- `rope_tension { rope, segment, tension_n }` (only when crossing a threshold the
  subscriber registered), `rope_broke { rope, at }`
- `thrown_body_expired`, `fuse_fired`, `came_to_rest`

Subscription:

- **Game code (Rust):** `registry.on::<EnteredVolume>(filter, handler)`;
  handlers run at a fixed point after physics, receive a read-only world view
  and return commands through the same dispatcher (so undo, validation and
  replay still hold).
- **Data:** an ability or entity can map an event to effects without code
  (`"on": {"entered_volume": {"tags": ["water"]}, "effects": [...]}`).
- **MCP:** `subscribe_events`/`poll_events` with the same filters, so the AI
  can observe what happened and report it.

Example game listener (the only game code in the demo): on
`entered_volume { tags: water }` for a body tagged `hook`, start a "waiting for
a bite" timer stored in the game's own component.

## 5. Demo

All built from data in one scene, using only engine tools:

1. Fishing rod: rod body, rope 30 m with reel at the tip, float with `slide` at
   1 m, hook at the end; cast via an ability, reel in/out, the listener above.
2. Harpoon: thrown rigid body with rope, attaches on impact, pulls the target.
3. Grenade: arc, bounces, explodes on fuse with an area effect.
4. 7.62 round: point body at 850 m/s with drop and drag, hits a target 300 m away.
5. Slow fireball: point, 8 m/s, no gravity, impact damage.

## 6. Showing it to the human

Principle 6 requires the AI to show results. Proposal:

- New command `open_window { mode: play | editor }` that opens the native window
  on the same session from a headless `--mcp` process (today impossible), and
  `close_window`.
- `focus_view { entity | position, distance }` and the existing capture command
  so the AI can frame and screenshot each demo item.
- Macro-level: `play_for { ticks }` with live window, so the human watches.

## Decisions needed

1. XPBD particle rope (recommended) vs. Rapier joints.
2. Ballistic `point` representation for fast rounds alongside `rigid_body`, or
   rigid bodies only.
3. Game handlers return commands through the dispatcher (recommended: keeps
   replay and validation) vs. direct mutable access (faster, loses guarantees).
4. Order of work: events + volume tags first (small, unlocks game logic), then
   thrown bodies, then ropes; or ropes first.

## What was built

The first proof follows this design with the decisions recommended above (XPBD
rope, `point` alongside rigid bodies, handlers return commands, all four pieces
together). Code: `src/mechanics.rs` (data, validation, events),
`src/physics/mechanics.rs` (runtime), `src/engine_mechanics.rs` (command),
`src/service/listeners.rs` (game subscriptions). Scene format 140 adds an
optional `mechanics` document; scenes without it are unchanged.

- **One MCP command, `mechanics`,** with operations `inspect`, `replace`
  (paused), `act` (all-or-nothing batch of `throw`, `reel`, `release`,
  `remove`, `impulse`) and `events { after, filter }`.
- **Media:** axis-aligned volumes with tags, density, drag and flow. Rigid
  bodies and rope particles get buoyancy and drag; rope buoyancy uses the
  rope's `material_density`. Enter/leave uses a 0.1 m hysteresis.
- **Thrown bodies:** `rigid` (Rapier, CCD) or `point` (swept ray). Template
  parameters include mass, shape, restitution, drag, gravity scale, rest
  speed, lifetime, fuse, explosion, `stick_on_impact` and `remove_on_*`.
  Companions place extra bodies (a float) at throw time.
- **Ropes:** XPBD, 16 substeps × 2 iterations, stretch only, fixed particle
  count per rope. Ends and attachments bind to points, entities or bodies;
  bodies are solved as rope particles and receive the change as an impulse at
  the attachment point. Free-spool payout up to `length`, `reel` with an
  optional `reel_force` stall, `break_tension`, `tension_event`.
- **Events:** `entered_medium`, `left_medium`, `impact`, `stuck`, `fuse`,
  `expired`, `came_to_rest`, `rope_tension`, `rope_broke`, `removed`, with
  subject/other tags; filters by kind, subject and tags.
- **Game listeners:** `Service::on_mechanics_event(filter, handler)`; the
  handler returns requests that run through the shared dispatcher after each
  advance.
- **Showing it:** `open_window { editor }` opens the native window from a
  headless `--mcp` process (one per process, winit limit); `capture` takes an
  optional `camera` for that capture only, so an agent can frame a running
  simulation without a scene edit (which would reset the runtime).

Deviations and gaps, to address next:

- Throwing is a mechanics action, not yet an ability delivery; abilities and
  effects (damage, area) do not consume mechanics events yet, and explosions
  only apply impulses.
- Mechanics state is not in checkpoints, portable saves, replays or multiplayer
  yet; those commands refuse while mechanics are active instead of losing it.
- Ropes have no bending stiffness, sliding attachments or variable resolution;
  a reeled rope keeps its particle count. Rope impulses on bodies with locked
  rotation do not turn them.
- Any scene edit (including `set_camera`) resets the mechanics runtime, like
  the rest of the simulation.
- No editor panel yet (MCP first); scene entities have no per-entity mass
  (a 1 m box weighs 1 kg).

The demo lives outside this repository, as games do:
`../ignis-tools-demo` holds the scene (fishing rod with float and hook,
harpoon with winch, grenade, 7.62 mm round at 300 m, slow fireball) and a
single game listener that makes a fish bite once the hook settles in water.
