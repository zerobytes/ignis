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
- Compatibility checks cover the session gates for `load_planet_environment`
  and `set_planet_grass`. `session_ready` still requires valid inputs and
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
