# Ignis Guide

Guide helps an MCP agent choose an approach before building a scene and
inspect its choices afterwards. It runs offline in the engine process.
The six tools are read-only. They do not start a renderer, advance a tick,
write assets or change the scene.

## Start from a task

For a forest in a first-person game, call these MCP tools with the arguments
below. Each call works independently.

| Tool | Arguments | What to look for |
| --- | --- | --- |
| `guide.discover` | `{"query":"floresta grama vento"}` | Workflows, native operations and registered tools |
| `guide.describe` | `{"id":"vegetation.forest"}` | Runtime choice, related workflows and operation ids |
| `guide.compatibility` | `{"id":"vegetation.grass"}` | The actual session gate for `set_planet_grass` |
| `guide.analyze` | `{}` | Repeated meshes, source triangles, packages, grass and last viewport sample |
| `guide.recommend` | `{}` | Evidence and applicable next investigations |
| `guide.coverage` | `{}` | Build inventory, workflow links, missing targets and scope |

Search is keyword based with English ids and selected Portuguese aliases.
Use `prefix` for an exact family such as `botany.`, `limit` (1–50) and
`offset` from `next_offset` to browse. A workflow is advice. Its operation
ids lead to actual APIs. Registered tools use a `tool.` prefix in Guide
results only. Call the returned MCP tool name directly.

To examine a local scene, ask `guide.describe` for
`botany.prepare_source_levels`. The returned selector identifies
`engine_command` arguments with `command.op = botany` and
`command.operation.kind = prepare_source_levels`. Fill in required fields
from the scoped schema before invoking the operation. For a native reference
`#/$defs/X`, call `guide.describe` again with the same id and
`"definition":"X"`. Definition names are local to a build. Inspect the
current revision and guard edits with `expected_revision`.

The CLI and embedded service can use the existing extension command too.

```sh
target/release/ignis --command '{"command":{"op":"extension","name":"guide.discover","params":{"query":"forest"}}}'
```

## Choose a workflow

Use these ids with `guide.describe`. The Guide can explain a workflow before
the corresponding runtime is loaded.

| Goal | Workflow ids |
| --- | --- |
| Inspect a live project, camera or frame time | `player.live`, `performance.viewport` |
| Prepare plants and terrain coverage | `vegetation.forest`, `vegetation.trees`, `vegetation.groundcover`, `vegetation.grass` |
| Adjust wind, player pressure or solid wood | `vegetation.wind`, `vegetation.contact` |
| Change rain, snow, haze, light or puddles on a planet | `weather.precipitation`, `weather.snow`, `weather.lighting`, `weather.wetness` |
| Inspect depth, thaw, branch relief and buried grass on a planet | `surface.snow` |
| Measure snow, runoff or discharge at a local site | `weather.earthwork` |
| Work on gas sources or particle placements | `effects.mist`, `effects.particles` |
| Preview edits to a mesh or a generated plant | `modeling.meshes` |
| Study layers, muscle motion or a compressed block | `anatomy.layers`, `anatomy.dynamics`, `materials.deformation` |
| Choose an account and character provider | `multiplayer.characters` |

For example, search for `chuva poças`. Check
`guide.compatibility` with `{"id":"weather.precipitation"}`.
On a compatible planet read `inspect_planet_runtime`, copy the complete
`precipitation.settings` and inspect the schema for `set_planet_precipitation`
before editing. Omitted event members revert to defaults. Use
`inspect_surface_wetness` for a read-only sample. Priming a surface changes
its water and snow history. For a local Earthwork site use `earthwork.inspect_weather`.

To investigate grass hidden by snow, search for `neve acumulada na grama`.
Read `surface.snow` for deposits and `weather.snow` for flake appearance.
Compare `surface_wetness.snow_depth_m` at the relevant point with the
exposed blade height. A capture reports `adapter.planet_grass.buried_by_snow`.
Avoid changing plant density until you have checked burial.

For a material study describe `tool.materials.deform` and call
`materials.deform` directly. For a character directory the MCP client
process must have `IGNIS_CHARACTER_SERVER` configured before startup.
Then `tool.multiplayer_characters` appears in the Guide and
`multiplayer_characters` appears in MCP. Discovery makes no remote request.
Listing uses the configured account, and retirement is irreversible.
See [character management](multiplayer-characters.md).

## Interpreting evidence

- On an existing local scene with Earthwork or authored meshes, preserve
  that world. For repeated botanical assets, check for matching original
  `.ignis-botany` sources before trying source levels. An arbitrary mesh or
  generation recipe does not establish a matching source. Inspect each
  returned fallback. For native trees inspect their render packages.
- For a new planetary forest, plan a compatible player and runtime first.
  Load the environment with prepared plant packages before setting grass.
  Inspect template sharing, generated levels and fade distances. Preparing
  templates alone leaves the active runtime unchanged.
- Compatibility checks cover the session gates for `load_planet_environment`,
  `set_planet_grass` and `set_planet_precipitation`. `session_ready` still requires valid inputs and
  resources. `unknown` means the operation has no automated check here.
- The mesh inventory counts source triangles times placements, before
  culling and level selection. Planet grass is a separate field. Repeated
  small static assets without known packs get a finding once their combined
  source count reaches the automatic per-asset clustering threshold. This
  is a prioritization heuristic. It cannot establish botanical identity,
  lack of instancing, a GPU bottleneck or a visual match.
- The service includes the last published viewport sample when available.
  Check its age. Use `inspect_viewport_performance` for Play cadence, then
  profile individual passes with `capture` if needed. A fixed-view redraw
  omits simulation. Compare matching cameras, physical resolution, build
  and presentation settings, then inspect the images.

## Maintaining coverage

Check `engine_version`, `unresolved_operation_ids` and `unresolved_tool_ids`
in `guide.coverage`. The conditional MCP tool list depends on process
configuration. Native coverage counts exclude extension tools. The analysis
and recommendation tools focus on vegetation and viewport evidence.

The native index comes from the same Schemars `Request` contract served by
MCP. It expands the first level of tagged dispatch parameters named
`operation`, `edit`, `query`, `action` or `order`. Deeper types are available
through schema references. Registered tools are read from the live registry.
The index is built lazily and reused. Use
`guide.discover` with `{"without_workflow":true}` to page through native ids
without curated links. `guide.coverage` also reports the editor workspace
panel ids, independently of the operation counts. GUI-only gestures, deeper
actions and end-to-end usability still require separate review.

For example, search with `{"prefix":"edit_editor."}` to see the workspace
actions declared by `editor::Action`. A split or rename reaches that API.
The hierarchy search box and the transient messages list live in
`editor_ui::UiState` outside that enum. The inventory cannot prove access
to those controls by counting the panels. Check whether an agent can
achieve the equivalent task through inspection before declaring a missing
authoring operation.

For new workflows, add domain guidance and operation ids in
`src/guide/capability.rs`. Leave signatures, parameter types and defaults in
their Rust owners. Share preconditions with the executing operation and
return `unknown` for unevaluated requirements. Registered commands default
to conservative MCP annotations. Only opt into `CommandKind::read_only`
for pure queries that can skip service refresh and listener dispatch.
