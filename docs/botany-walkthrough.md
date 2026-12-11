# Walkthrough: native procedural botany

A short, reproducible path from a fresh checkout to one published plant: build,
load an included source, inspect it, capture it and open it in the editor.

The deeper technical notes are still mostly in Portuguese. This page is the
English entry point; [botany-integration.md](botany-integration.md) is the
contract it follows.

## What you need

Follow the [quickstart requirements](quickstart.md#requirements). Capturing
pixels needs a working GPU backend, even without a window. No Python is needed
for this walkthrough.

## The example

`assets/botany/palmeirinha.ignis-botany` is a small clumping palm, the lightest
of the four original exemplars described in the integration notes. It is a
typed, versioned JSON recipe (about 2 MB) with 1,476 organs: 36 `axis` organs
(stems and frond midribs) and 1,440 `blade` organs (leaflets).

A source holds construction data, never triangles. Each organ has an `id`, a
`parent` and `insertion` along it, a control `path`, a material `normal` and a
`shape`. The recipe adds `settings` such as `age_years`, `sides`, `axis_samples`
and colors. The Rust compiler turns that graph into meshes when you publish.

## 1. Build

```sh
git clone https://github.com/zerobytes/ignis.git
cd ignis
cargo build --locked --release
```

## 2. Load, inspect, capture and save

The `--command` flag runs one command per process, so a sequence that must share
state uses the stdio MCP server. Write the requests to a file:

```sh
mkdir -p artifacts/botany-walkthrough
cat > artifacts/botany-walkthrough/requests.jsonl <<'EOF'
{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"botany-walkthrough","version":"1"}}}
{"jsonrpc":"2.0","method":"notifications/initialized"}
{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"engine_command","arguments":{"command":{"op":"botany","operation":{"kind":"load","path":"assets/botany/palmeirinha.ignis-botany","publish":true}}}}}
{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"engine_command","arguments":{"command":{"op":"set_camera","camera":{"position":[4.5,3.0,7.0],"target":[0,1.6,0],"fov_degrees":35}}}}}
{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"engine_command","arguments":{"command":{"op":"capture","path":"artifacts/botany-walkthrough/palmeirinha.png","width":1200,"height":1100}}}}
{"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":"engine_command","arguments":{"command":{"op":"save_scene","path":"artifacts/botany-walkthrough/palmeirinha.scene.json"}}}}
EOF
```

Then run the session headlessly:

```sh
./target/release/ignis --root "$PWD" --mcp \
  < artifacts/botany-walkthrough/requests.jsonl \
  > artifacts/botany-walkthrough/responses.jsonl
```

No window opens. Without `--scene`, the session starts from the default lab
scene, so the capture shows the palm standing among the lab's boxes.

`responses.jsonl` has one JSON-RPC response per request. The `load` response
(id 2) reports what the compiler produced. In the tested run:

| Field | Value |
| --- | --- |
| `compiled.organs` | 1476 |
| `compiled.vertices` / `compiled.triangles` | 178488 / 351072 |
| `compiled.junctions` | 0 |
| `compiled.development.age_years` | 30.0 |
| `compiled.bounds_min` … `bounds_max` | about 4.8 m wide, 3.1 m tall |
| `source_embedded` | true |
| `render_package.format` | `IGPLANT3` |

`source_embedded: true` means the scene keeps the editable recipe next to the
baked meshes, so the plant can be regenerated without the original file. The
capture response (id 4) carries the rendered PNG and renderer metadata; the same
image is written to `artifacts/botany-walkthrough/palmeirinha.png`.

## 3. Query the saved scene

The saved scene is an ordinary scene file. One-shot commands work against it:

```sh
./target/release/ignis --root "$PWD" \
  --scene artifacts/botany-walkthrough/palmeirinha.scene.json \
  --command '{"command":{"op":"botany","operation":{"kind":"inspect_representations","prefix":"palmeirinha"}}}'
```

This prints the prepared distance representations for the plant. Use
`{"kind":"inspect"}` instead to dump every published recipe with its embedded
source; for this palm that is roughly 3 MB of JSON, so redirect it to a file.

## 4. Open it in the editor

```sh
./target/release/ignis --root "$PWD" --editor \
  --scene artifacts/botany-walkthrough/palmeirinha.scene.json
```

Choose the **Vegetação** (Vegetation) tab in the top bar. The panel lists the
published plants, lets you adjust the recipe, preview/apply/cancel, select
organs by identifier, prune and export. It calls the same `botany` operations
as MCP. Editor labels are currently in Portuguese.

## Included and generated files

Included in the repository:

- `assets/botany/*.ignis-botany` — authored sources. The four original
  exemplars are `palmeirinha`, `platano`, `eucalipto` and `figueira`; later
  work added more sources and library folders.
- `scripts/botany_exemplars.py`, `scripts/demo_botany_native.py`,
  `scripts/verify_botany_native.py` — the maintainers' regeneration, gallery
  and verification scripts. They are not needed here.

Generated locally by this walkthrough, under the ignored `artifacts/` folder:

- `artifacts/botany-walkthrough/requests.jsonl` and `responses.jsonl`
- `artifacts/botany-walkthrough/palmeirinha.png`
- `artifacts/botany-walkthrough/palmeirinha.scene.json` (about 14 MB)
- `artifacts/botany-walkthrough/palmeirinha.scene.json.plant-render/` — the
  prepared render package saved next to the scene

The gallery, reports and logs that the integration notes cite under
`artifacts/botany-native/` are also generated locally by the maintainers'
scripts. They are not in the repository.

## Schema and contracts

- **Command schema:** after the MCP handshake, `tools/list` returns the
  generated JSON Schema for `engine_command`, including every `botany`
  operation. Unknown fields are rejected.
- **Types:** `Operation`, `Recipe`, `Settings` and `Source` in
  [`src/botany.rs`](../src/botany.rs) are the source of that schema.
- **Operations used here:** `load` (`path`, optional `publish`), `inspect`,
  `inspect_representations` (`prefix`). The original authoring set also has
  `open`, `save`, `preview`, `cancel_preview`, `publish`, `select_organ`,
  `edit_organ` and `physics`.
- **Technical contract (PT):** [botany-integration.md](botany-integration.md)
  covers the organ graph, curve frames, junctions, preservation of manual
  edits and the dynamics laboratory. Later notes extend it, for example
  [age](botany-age.md), [architecture](botany-architecture.md) and
  [roots](botany-roots.md).
- **General command contract (PT):** [commands.md](commands.md).

## Boundaries

Native authoring is not universal botany, calibrated growth or production
gameplay physics.

- Ages and growth are authored snapshots per profile, not empirical
  calibration of a species.
- The dynamics session (`physics`) is a local authoring laboratory. It is
  outside Scene/replay, portable saves and replication, and it is separate from
  gameplay collision.
- A closed mesh per organ does not certify that organs placed in the same
  space never intersect.
- A capture shows what the renderer drew. It is not an artistic acceptance or
  a performance measurement.

## Tested

| | |
| --- | --- |
| Revision | `4686b440` |
| Platform | macOS 26.7.3, Apple Silicon (arm64), Metal backend |
| Toolchain | rustc 1.97.1 |
| Build id | `aarch64-apple-darwin\|release\|rustc 1.97.1 (8bab26f4f 2026-07-14)\|fa5bf7754255441e` |

Steps 1 to 3 were run exactly as written. The step 2 session finished in about
one second on a warm run. Step 4 was checked through the offscreen
`capture_editor` command with the Vegetação panel open, not by operating the
native window by hand. Linux and Windows were not tested.
