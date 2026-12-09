# Extension model — options for decision

Status: **direction confirmed (2026-12-08): option (a), with the three-layer
model of the [vision](vision.md).** Open questions remain at the end. This
document prepares the decision required by
[vision principle 3](vision.md): developers must be able to create and modify
effects, components and systems through Rust plugins, data, or both, without
editing the engine.

## Where the code stands

The abstraction today lives in data, while the code is closed. A scene can combine
existing pieces with parameters, but nothing outside `src/` can add a new piece.

| Extension point | Today | Consequence |
| --- | --- | --- |
| Ability effects | Closed `enum Effect` with 9 variants (`src/abilities.rs:113`) | A pull/tether effect for a fishing hook needs an engine edit. |
| Deliveries | Closed `enum Delivery { Direct, Projectile }` (`src/projectiles.rs:15`); projectile is a straight sweep limited to 0.1–100 m/s and 100 m | A grenade arc, a bounce or a 850 m/s rifle round cannot be expressed. |
| Entity components | Fixed `struct Entity` with hard-coded `Option<…>` fields (`src/model.rs:44`) | A game cannot attach its own component (fuel, ball possession, lap state). |
| Commands | One `enum Command` with 272 variants and one `execute` dispatcher (`src/engine.rs:133`, `src/engine.rs:3279`) | Every system's commands live in one file; a plugin cannot add commands or MCP tools. |
| Systems | `Simulation::step_with_inspection` calls each system in a hand-written order (`src/physics.rs:1182`) | A game cannot insert its own system or reorder one. |
| Formats | One global `SCENE_VERSION` (139, `src/model.rs:6`) gating every feature | Plugin data would need its own versioning instead of bumping the engine's. |
| Traits | One public trait in the whole crate (`SourceItem`, `src/source_pool.rs:5`) | There is no seam where external code can be called. |
| Influence (damage, healing, any bar) | **Registry in place (2026-12-08):** stages, reception operations, contact factors and emitter kinds are traits registered by name (`src/influence/registry.rs`); built-ins use the same calls. [Contract](influence.md) | The first registry of option (a). `damage`, `heal`, `damage_components` and `resource` effects resolve through it; the `Effect` enum stays closed. |
| Ability programs | **Registry in place (2026-12-08):** query shapes, carriers and program effects are traits registered by name (`src/programs/registry.rs`), with `custom {name, params}` in the document. [Contract](programs.md) | Flat abilities run unchanged and adapt to one-stage programs through the `legacy` carrier. The `assembly` carrier launches mechanics assemblies. Program state is saved in checkpoints, portable saves and replays; a registered carrier whose volume pulses persists rebuilds its shape through `CarrierOp::pulse_shape`, so a plugin carrier must implement it to be saved. Sources, parameter sets, talent patches (JSON Pointer operations), statuses and forms are data in the programs document (version 2); new effects `status`, `dispel` and `displace` are registered like the others. |
| Showing results | A window can only be requested at process start (`--window`/`--editor`, `src/main.rs:223`); a headless `--mcp` session cannot open one | Principle 6 (the AI shows the human what it built) needs a command for this. |

## Requirements any option must keep

These are existing contracts of Ignis, not new wishes:

- **Determinism and replay.** Plugin state takes part in snapshots, replay and
  portable saves, with its own version number.
- **Validate before mutating.** Plugin data is validated before any state changes,
  with the same atomicity as built-in data.
- **MCP and editor parity.** A plugin's parameters appear in the MCP schema
  (today generated with `schemars::schema_for!(Request)`, `src/mcp.rs:81`) and in
  the editor without extra UI code per plugin.
- **Offline first.** Nothing in the extension path needs a network or a server.
- **Built-ins are plugins too.** Fireball, projectile and damage should be
  registered through the same mechanism a game uses; otherwise the public API
  stays second-class.

## Options

### (a) Rust trait registries

A plugin is a Rust crate. At startup it registers implementations by name:
`registry.effect::<HookPull>("fishing.hook_pull")`. Each type implements a small
trait (`validate`, `apply`, optional per-tick `update`) and derives
`Serialize`/`Deserialize`/`JsonSchema`. Scene data refers to the kind by name;
the registry deserializes its parameters into the plugin's type. The MCP schema is
assembled from the registered schemas.

- **For:** native speed, full type checking, one language, small change to the
  current architecture, works for effects, deliveries, components and commands.
- **Against:** a new plugin needs a rebuild of the game binary; no hot reload of
  logic; plugins run with full trust.

### (b) Adopt an ECS

Replace the fixed `Entity` with an entity-component-system (for example
`bevy_ecs`, or a purpose-built one). Components and systems become the unit of
extension, with a scheduler ordering them.

- **For:** open components and systems by construction; a well-understood model
  for "any game"; a scheduler can parallelize systems.
- **Against:** a large migration of the runtime (identity, slots, pools,
  transactions, replay were all built around fixed storage); snapshots and replay
  of arbitrary components still need a registry of serializable types, i.e. the
  same work as (a). Choosing an external ECS also makes its API part of Ignis's
  public contract.

### (c) Scripting or WebAssembly for gameplay

Gameplay logic runs in a sandboxed runtime (for example WASM through `wasmtime`,
or an embedded scripting language) behind a host API.

- **For:** hot reload, isolation of untrusted mods, possibly other languages.
- **Against:** a second toolchain and a boundary to cross every call; state still
  needs a typed, versioned host-side representation; debugging spans two worlds.
  Native Rust dynamic libraries are not an alternative here: Rust has no stable
  ABI, so `dylib` plugins break across compiler versions.

## Comparison

| | (a) Registries | (b) ECS | (c) Scripting/WASM |
| --- | --- | --- | --- |
| New effect/delivery/component without engine edit | Yes | Yes | Yes |
| Migration cost now | Low–medium | High | Medium |
| Runtime cost | Native | Native | Boundary per call |
| Hot reload | No | No | Yes |
| Replay/snapshot work | Registry of types | Registry of types | Registry of types + host API |
| Blocks the others later | No | No | No |

## Recommendation

Start with **(a)**. Every option needs a registry of named, serializable,
schema-carrying types, so (a) is work that (b) and (c) would reuse rather than
throw away. It also addresses the concrete gaps above with the smallest change.

Following the [vision's three layers](vision.md#what-the-engine-provides-and-what-the-game-provides),
the registry has two jobs, in this order of importance:

1. **Ignis builds its own systems on it.** Rope, thrown body, volume and
   ability are separate modules that combine through data, with no
   use-case-specific code such as a "fishing rod".
2. **Games attach their purpose.** A game mainly subscribes to engine events
   and keeps its own state ("fish hooked"). Adding a new mechanism from a game
   remains possible, but is the exception for what Ignis does not provide yet.

Gaps for the first proof, beyond the closed enums: there are no ropes or
gameplay joints (Rapier's `ImpulseJointSet` exists in `Simulation` but is never
populated, `src/physics.rs:93`); an elastic rod solver exists only inside botany
(`src/botany/dynamics.rs`); abilities cannot throw physical bodies; and volume
enter/exit events (`src/trigger.rs:43`) cannot be subscribed to by game code.

Proposed proof: rope and thrown-body mechanisms in the engine, abilities that
use them, and subscribable events. It is accepted when a fishing rod and a
harpoon are assembled from data plus a few event listeners, and a slow
fireball, a grenade and a 7.62 mm round come from the same thrown-body
delivery with different parameters, all inspected and shown through MCP.

## Open questions

First design under this model: [ropes, launched bodies, volumes and events](design/rope-and-launched-bodies.md).


1. Is a rebuild per plugin acceptable for now (no hot reload of logic)?
2. Should mods from untrusted authors be supported eventually? That would favour
   adding (c) later for that audience only.
3. Should the component storage (fixed struct today) be opened in the same step,
   or after the ability proof?
