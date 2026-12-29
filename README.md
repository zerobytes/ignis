<div align="center">
  <img src="website/dist/assets/lockup.webp" alt="Ignis Engine" width="460">
  <h3>A 3D engine humans and AI agents can build in together.</h3>
  <p>Build → run → inspect → capture → refine. One command API. One world.</p>
  <p>
    <a href="https://github.com/zerobytes/ignis/actions/workflows/ci.yml"><img src="https://github.com/zerobytes/ignis/actions/workflows/ci.yml/badge.svg" alt="CI"></a>
    <a href="LICENSE"><img src="https://img.shields.io/badge/license-Ignis_Commercial-orange" alt="Ignis commercial source license"></a>
    <img src="https://img.shields.io/badge/status-early_development-8b949e" alt="Early development">
  </p>
  <p><a href="docs/vision.md">Vision</a> · <a href="docs/features.md">Feature guide</a> · <a href="https://ignis.web.app/">Website</a> · <a href="docs/quickstart.md">Quickstart</a> · <a href="docs/status.md">What works today</a> · <a href="https://github.com/zerobytes/ignis/discussions">Discussions</a> · <a href="README.pt-BR.md">Português</a></p>
</div>

![Snow among the pines in Aurora, with grass emerging on the hillside](https://github.com/zerobytes/ignis/releases/download/v0.3.0/03-Snow.jpg)
**Aurora dos Pinheiros** · One hillside in three kinds of weather. Ignis rendered all three images from the same camera position.

Ignis is a source-available **Rust 3D engine with Model Context Protocol (MCP)
authoring and a native visual editor**. A human can edit a scene while an agent
uses typed commands to inspect it, change it, step the simulation and request
real rendered captures. Both operate through the same dispatcher.

The core runs **offline**. No cloud account, API key or LLM is required to run
the engine. Connect your own MCP client when you want agent assistance.

<table>
  <tr>
    <td width="50%"><img src="https://github.com/zerobytes/ignis/releases/download/v0.3.0/01-Sun.jpg" alt="Sunlight and a breeze on the hillside"></td>
    <td width="50%"><img src="https://github.com/zerobytes/ignis/releases/download/v0.3.0/02-Rain.jpg" alt="Rain and strong wind among the pines"></td>
  </tr>
  <tr><td>Sunlight and a breeze on the hillside</td><td>Rain and strong wind among the pines</td></tr>
</table>

## Ignis 0.3.0

[Snow](docs/weather.md#snow-on-planetary-surfaces) collects on the ground
and in tree crowns. Branches gain visible depth and cast matching shadows.
Only the grass above the snow line bends in the wind or under contact.
As the surface warms, meltwater reaches the ground film.

Open [live controls](docs/live-controls.md) with **F6** to tune flake motion,
snow density and thaw. In [Ignis Guide](docs/guide.md), use `weather.snow`
for airborne flakes and `surface.snow` for deposits. Try `guide.discover`
with `{"query":"snow buried grass"}`.

This release also improves [player contact with branches](docs/plant-contact.md)
and adds controls for [arm guides](docs/anatomy-muscles.md) and
[hip contours](docs/anatomy-tissues.md) in anatomical studies.

[Release notes](docs/releases/0.3.0.md) · [Image provenance](docs/media/README.md)

## Why Ignis?

- **A shared, inspectable world.** MCP and the native editor share the command
  API, validation and state. Agents receive structured results and real pixels.
- **Procedural content you can edit.** Terrain, botanical structures, meshes
  and character parameters have native authoring data, rather than only a
  flattened image or opaque generated asset.
- **Gameplay beyond rendering.** Physics, character controllers, NPC perception,
  memory, navigation, abilities and offline simulation are integrated.
- **Reproducible experiments.** Explicit state inspection, bounded operations,
  undo, persistence and build-scoped replay make failures easier to investigate.

**Early development:** this is a working research engine, with breaking changes
and substantial unfinished work. It is not a production-ready replacement for
established engines. Current desktop validation is centered on macOS Apple
Silicon; other platforms need independent validation. See [status and limits](docs/status.md).

## What does a guard know?

A guard hears a footstep behind a wall. The sound gives them a place to
investigate. If the player doubles back, the clue stays where the step
happened. If a guard later sees the player, an ally can receive a radio report,
with the original observation time intact.

In [perceptive mode](docs/commands.md#audição-e-ruídos-pontuais), guards
act on the evidence they have. Give two guards the same priorities and
vary their [nine personality traits](docs/npc-mind.md). One may approach
while the other retreats. Use `inspect_npc_mind` to compare their scores,
the reason for each choice and when they will think again. This runs offline.

## What can you build?

Create editable landscapes and plant libraries, shape characters and meshes,
prototype NPC-driven gameplay, or automate authoring and verification through
an agent. The public source includes the systems below.

| Area | Available capabilities |
| --- | --- |
| **[Ignis Horizon rendering](docs/features.md#ignis-horizon-rendering)** | Native lighting and shadows, shared geometry, GPU visibility/occlusion, residency and atmosphere-aware distant representations. |
| **[Materials and surface detail](docs/features.md#materials-and-surface-detail)** | Procedural color, roughness, bump and triplanar detail; dielectric/metal response; cutout, translucency, additive surfaces and thin glass. |
| **[Particles and VFX](docs/features.md#particles-and-vfx)** | Reusable seeded effects, analytic motion and life curves, GPU instanced translucent/additive sprites, parametric fire families, shared MCP/editor authoring and preview. |
| **[Fog, steam and smoke](docs/mist.md)** | Shape wind-driven fog banks, light them through clouds and shadows, and route falling smoke into ground currents with body wakes and contact events. |
| **[Spatial wind and free meshes](docs/wind.md)** | Seeded currents, gusts and curl vortices; rigid thin-surface aerodynamics, torque and convex contacts in ordinary offline scenes. |
| **[Worlds, terrain and planets](docs/features.md#worlds-terrain-and-planets)** | Editable terrain and ridges, landforms and cavities, terrain collision, global coordinates, plus experimental planetary walking and surface-to-globe tile LOD. |
| **[Continuous overworlds](docs/procedural-overworld.md)** | Blend biomes by temperature and moisture. Terrain and collision share a height field as the local player crosses tile boundaries. |
| **[Regional hydrography](docs/hydrography.md)** | Trace catchments, carve stream beds and determine lake spill elevations across a region before publishing tiles. |
| **[Earthwork](docs/earthwork.md)** | Dig, dump and level layered ground during play. Loose material slides, shallow water flows and changed chunks update their colliders. |
| **[Weather and ground cover](docs/weather.md)** | Rain wets surfaces, snow accumulates on branches and the ground, and meltwater feeds surface water. The exposed part of each grass blade responds to wind and contact. |
| **[Procedural botany](docs/botany-species.md)** | Grow distinct trees and plants from a species profile with seeded branching, leaf placement and root rules. Explore age, pruning and deformation in the [botany tools](docs/features.md#procedural-botany). |
| **[Parametric characters](docs/features.md#parametric-characters)** | Body proportions, posture, local face/ear/lip/nose controls, symmetric 3D handles and source-preserving regeneration. |
| **[Modeling and sculpting](docs/features.md#modeling-and-sculpting)** | Vertex/edge/face editing, extrusion/inset/bevel, sculpt brushes and local refinement, sweeps, organic junctions and composite objects. |
| **[Physics and player control](docs/features.md#physics-and-player-control)** | Fixed-step or continuous simulation, collision and character controllers, slopes/steps, triggers, first- and third-person exploration. |
| **[NPC perception and personality](docs/features.md#npc-perception-and-personality)** | Vision, hearing, footsteps, memory, search, relationships, communication, intelligence, independent traits and inspectable decisions. |
| **[Navigation, tactics and interaction](docs/features.md#navigation-tactics-and-interaction)** | Generated routes, ground/air circulation, walk/jump/glide/fly, cover/flanking, orders/formations, schedules, needs, objects and structured dialogue. |
| **[Abilities and combat](docs/features.md#abilities-and-combat)** | Ability programs as stage graphs: costs and cooldowns, charge/channel/recast, bodies, volumes, auras and chains, statuses and forms, damage/healing through the influence pipeline, death and revival. |
| **[NPC combat and support](docs/programs.md)** | Track threat from damage and healing, reserve wounded allies for treatment, respond to disguises and investigate visible bodies. |
| **[Populations and spawning](docs/features.md#populations-and-spawning)** | Spawn individuals with persistent identities in seeded regions and waves using weighted templates. [Simulation LOD](docs/simulation-lod.md) adjusts decision frequency by distance and lets distant regions sleep. |
| **[Ignis Director](docs/director.md)** | Film a paused scene with multiple cameras, animated paths, lighting and cuts. Export PNG frames or silent H.264 video through the editor or MCP. |
| **[Animation and audio](docs/features.md#animation-and-audio)** | Rigs/clips, retarget mappings, visual IK and optional root motion; spatial PCM mixing, presentation events and optional device output. |
| **[Multiplayer and actor runtime](docs/features.md#multiplayer-and-actor-runtime)** | Host [rooms](docs/multiplayer-rooms.md) or run an authoritative QUIC/TLS server. A dedicated host can [save a world and its characters together](docs/multiplayer-persistence.md). Single-player works offline. See [character persistence](docs/multiplayer-characters.md) and the [1,000-player local and loopback experiments](docs/features.md#multiplayer-and-actor-runtime). |
| **[Game UI tooling](docs/game-ui.md)** | Versioned components/layouts/themes, consumer bindings/events, native authoring workbench and shared MCP/CLI save/load/undo operations. Initial slice; richer authoring and animation remain open. |
| **[Editor, MCP and persistence](docs/features.md#editor-mcp-and-persistence)** | Projects, workspaces, file browsing, typed commands, undo/redo, real captures, image comparison, replay, checkpoints and portable saves. |

**[Read the full feature guide →](docs/features.md)** for concrete capabilities,
technical contracts and the scope of each experimental or laboratory system.
The [current status](docs/status.md) separates integrated features from research
and future work.

## Try it

Install [Rust](https://www.rust-lang.org/tools/install) (1.88 or newer) and your
platform's native development tools. A compatible GPU is required for windows
and rendered captures; inspection and simulation can run headlessly.

```sh
git clone https://github.com/zerobytes/ignis.git
cd ignis
cargo build --locked --release

# Open the editor in the built-in room
./target/release/ignis --root "$PWD" --editor
```

To play the built-in room, use `--window` instead of `--editor`. **P** starts or pauses,
**WASD** moves, and **R** resets. [Setup, platform notes and troubleshooting →](docs/quickstart.md)

No GPU or MCP client is needed for this first inspection:

```sh
./target/release/ignis --root "$PWD" \
  --command '{"command":{"op":"inspect"}}'
```

## Connect an agent

Point any compatible **local stdio MCP client** at your build and project folder:

```json
{
  "mcpServers": {
    "ignis": {
      "command": "/absolute/path/to/ignis/target/release/ignis",
      "args": ["--root", "/absolute/path/to/ignis", "--mcp"]
    }
  }
}
```

Add `--editor` to those arguments to share the same process with the visual
editor. Without it, MCP runs headlessly. The client discovers the
`engine_command` tool and its generated schema through `tools/list`.
[Ignis Guide](docs/guide.md) adds six read-only tools. Start with
`guide.discover` and `{"query":"forest grass wind"}`, then use
`guide.describe` for a workflow or a single command schema. Before editing,
check session requirements with `guide.compatibility`. A result of `unknown`
means you still need to inspect the prerequisites. For an existing project,
launch `./target/release/ignis --project /absolute/path/to/game --play --live-controls`.
Use the project manifest to select the entry scene.

Try this prompt in your client:

> Inspect the scene first. Generate a small seeded room, run 120 simulation
> steps, capture the result and explain what changed. Ask before discarding
> existing edits.

An `engine_command` argument looks like this:

```json
{"command":{"op":"capture","path":"artifacts/view.png","width":1280,"height":900}}
```

Captures return actual engine PNG pixels and metadata. The engine is the tool;
the language model and its provider are your choice. [MCP walkthrough →](docs/quickstart.md#mcp-walkthrough)

## Explore the engine

Browse the **[full feature guide](docs/features.md)** for the capability map,
the [English architecture overview](docs/overview.md) for how the systems fit
together, and the [Ignis Guide manual](docs/guide.md) for task-based discovery. The [command contract](docs/commands.md) and MCP schema describe the
actual control interface. Detailed technical contracts are mostly in Portuguese.

Technical documents include historical milestones and their validation
boundaries, mostly in Portuguese. Generated test artifacts and private
reference inputs are not bundled. [Image provenance](docs/media/README.md).

## Help shape Ignis

The most useful first contribution is **trying the quickstart and reporting
exactly where it succeeds or fails**. Build fixes, clearer examples, docs and
MCP client interoperability reports are welcome.

Read [CONTRIBUTING](CONTRIBUTING.md), open a
[reproducible bug report](https://github.com/zerobytes/ignis/issues/new?template=bug_report.yml),
or share an experiment in [Discussions](https://github.com/zerobytes/ignis/discussions).
If you want to follow the work, star the repository or watch releases.

## License and credit

Created by **Guilherme Oliveira ([zerobytes](https://github.com/zerobytes))**.
This distribution uses the [Ignis Engine Commercial Source License 1.0](LICENSE).
It is **source-available, not OSI-approved open source**.

**Free to start. After a Game exceeds USD 1 million in lifetime revenue,
royalties are 1% of eligible profit, after eligible costs and unrecovered losses.**
The first million is exempt; there is no retroactive charge on exempt profit.
No eligible profit means no royalty. Proprietary games are permitted. Retain
[NOTICE](NOTICE) and the applicable license/attribution notices.

Read the [calculation examples and full policy](docs/licensing.md) and
[private reporting guide](docs/royalty-reporting.md). Third-party components
retain [their own licenses](THIRD_PARTY_NOTICES.md). Earlier Apache-2.0 grants
for previously published copies are not revoked by this repository replacement.

Terrain authoring: [creator guide](docs/terrain-creator-guide.md) · [Português](docs/terrain-creator-guide.pt-BR.md).
