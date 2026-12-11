# Earthwork

Ground that players and agents can dig, dump, push, level and blast while the
game runs. An earthwork site is a grid of material columns: each column stores
up to eight layers (material, thickness) over a fixed floor. Digging removes
layers from the top, dumping adds them, and loose material slides to its angle
of repose. Meshes and colliders are rebuilt per chunk, only where the ground
changed. Direction and the steps around it are in the
[editable world roadmap](editable-world-roadmap.md); this is steps 2 and 3 for
height-field ground (overhangs and tunnels stay with massifs and volumetric
terrain).

## Document

`Scene.earthwork` (scene version 145), replaced as a whole with
`earthwork.replace` on the paused scene.

| Field | Meaning |
| --- | --- |
| `materials[]` | `id`, `color` (linear), `density` kg/m³, `repose_degrees` (≥ 89.9: never slides), `hardness` 0..1 (a dig with lower `strength` stops at it), `broken` (material a fracture turns it into), `swell` (volume factor when broken), `roughness` |
| `sites[]` | `id`, `origin` (corner and floor height), `cell_size` 0.1..4 m, `cells` [x, z] 2..512, `layers[]` bottom first (`material`, `thickness`, optional `noise` amplitude, wavelength, seed, octaves), `walls` (draw strata on the site edges), `chunks` (edited chunks, written by the engine) |
| `settle_budget` | Columns relaxed per tick over all sites (1000..2,000,000, default 40,000) |
| `chunk_budget` | Chunks remeshed and recollided per tick (default 24) |
| `absorb[]` | Granular stones that become ground: `stones` (granular material IDs or tags), `material` (earthwork material), `rest_seconds` |
| `absorb_budget` | Stones absorbed per tick at most (default 256) |
| `max_moving_stones` | Moving stones over sites allowed before the slowest near the ground become ground |

Limits: 4 sites, 32 materials, 8 layers per column, 512×512 cells per site,
64 actions per call, 250,000 columns per action.

## Operations

`{"op": "earthwork", "operation": {...}}` over MCP and the dispatcher.

| Operation | Effect |
| --- | --- |
| `inspect` | Sites, chunk counts, volumes per material, last tick's settle and rebuild counts, absorbed stones, the document |
| `replace` | New document (paused). Generated ground comes from the layer recipes; edited chunks from `chunks` |
| `act` | Up to 64 actions, all validated before any is applied |
| `sample` | Up to 1024 `[x, z]` points: height, top material, slope |
| `bake` | While playing, stores the runtime ground into the scene document |

Actions, each with an optional `site` (default: the site under the shape):

| Action | Fields | Effect |
| --- | --- | --- |
| `dig` | `shape`, `strength` | Removes material inside the shape from the top down; stops at layers harder than `strength`. The shape must reach the surface |
| `dump` | `centre`, `radius`, `load[]` (material, volume m³) | Drops a cone of material; settling spreads it |
| `fill` | `shape`, `material` | Fills the shape up to its top with one material |
| `push` | `centre`, `half_extents` [x, z], `yaw_degrees`, `height`, `strength` | A blade: cuts above `height` and deposits the cut ahead of the blade |
| `level` | same as push | Cuts above and fills below `height` |
| `fracture` | `shape`, `strength` | Turns material inside into its `broken` material times `swell` (blasting) |

Shapes: `sphere` (centre, radius), `box` (centre, half_extents, yaw_degrees),
`cylinder` (centre, radius, half_height).

The reply reports removed, added and spilled volume, columns touched and mass
moved. Paused, an action settles fully and is stored in the scene (undo works);
playing, it changes the runtime ground only, and settling runs within the
tick's budget until `bake`.

## Runtime

- **Settling.** Changed columns join an active queue. Each relaxed column
  moves half its largest excess over `tan(repose) × distance` to the lowest of
  its eight neighbours, top layer first; neighbours wake in turn.
- **Colliders.** One Rapier heightfield per chunk (32×32 columns), replaced
  when the chunk changes; characters, bodies and granular stones collide with
  it.
- **Drawing.** Its own path in the renderer: one vertex buffer per chunk,
  uploaded only when the chunk changed. Four detail levels (every 1st, 2nd, 4th,
  8th column) are built the first time a view needs them; skirts hide cracks
  between levels. Slopes show the strata they cut through, blended between
  vertices.
- **Stones to ground.** With `absorb` rules, granular stones resting over a site
  for `rest_seconds` become a dump of the rule's material with the stone's
  volume times the material's swell; `max_moving_stones` turns the slowest
  moving stones near the ground into ground too. Absorbed stones do not wake
  their neighbours.

## Measured

Release build, Apple M-series, `inspect_performance` and profiled `capture`
(see [performance baseline](performance-baseline.md)).

| Case | Result |
| --- | --- |
| 512×512 site (256×256 m at 0.5 m), digging and dumping continuously while playing | 495 bites in 10 s, tick 0.14 ms mean, earthwork phase 0.06 ms (peak 0.78) |
| Frame build after a bite | 0.1–0.25 ms; ~4 chunks uploaded |
| Drawing the 512×512 site, 1920×1080 | 253,000 vertices drawn (levels 12/20/72/152 chunks), 16 MB resident, scene pass ~8 ms GPU |
| 1000 granular stones falling on a site | granular 17.6 ms peak tick; with `absorb` the tick falls to 7 ms by 8 s; with `max_moving_stones: 300` the peak is 5 ms and 0.24 ms by 8 s |

## Limits and next

- Height field only: no overhangs or tunnels (massifs and volumetric terrain
  keep those). Massif cuts and terrain do not yet write into sites.
- Not in checkpoints, portable saves, replays or multiplayer: those commands are
  refused while a scene has an earthwork document, and remote clients cannot
  edit it.
- No editor panel yet: MCP and the dispatcher only.
- Drawing uses the scene's box material path; per-material textures and a
  cheaper far shading are next. Shallow water on the ground is roadmap step 4.
