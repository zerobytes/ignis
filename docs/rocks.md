# Procedural rocks

One seeded recipe describes a rock of any kind, from a pebble to an outcrop.
The same recipe gives a render mesh and convex collision parts, and serves
both loose stones (granular templates) and fixed scenery (scene meshes).

Code: `src/rocks.rs` (recipes and generation), `src/engine_granular.rs`
(`rocks` command), `src/granular/solver.rs` (`rock` template shape).

## Recipe

`kind` is required; every other field falls back to the kind's preset, so
`{"kind":"boulder","seed":3}` is complete.

| Kind | Preset |
| --- | --- |
| `pebble` | 6 cm, round, worn smooth |
| `gravel` | 3 cm, angular, few facets |
| `boulder` | 1.4 m, rounded mass with a few broken faces |
| `slab` | 1.2 × 0.18 m plate, planar faces, edge breaks |
| `scree` | 35 cm, sharp fresh fractures |
| `river_stone` | 30 cm, very round and flat |
| `basalt_column` | cluster of 7 polygonal prisms, tilted tops |
| `crystal` | cluster of 5 pointed prisms radiating from a base |
| `outcrop` | 8 m bedded mass with ledges and fractures |

Parameters:

- `seed`; `size` (x, y up, z, metres).
- `roundness` 0..1: boxy to ellipsoidal silhouette.
- `fractures` 0..32 and `fracture_depth` 0..0.6: planar breaks projected into
  the mass, giving flat broken faces.
- `erosion` 0..1: smoothing passes that round broken edges.
- `noise` 0..0.3 and `noise_scale` 0.5..16: surface displacement.
- `layers` 0..0.4 and `strata` 1..32: bedding, each stratum inset by its own
  amount (ledges).
- `sides` 3..12 and `parts` 1..24: polygon and count for columns and crystals.
- `detail` 0..5: mesh resolution, the level of detail (an icosphere of 12 to
  about 10,000 vertices for masses). Distant scenery can also use the
  automatic LOD compiler (`compile_mesh_lods`).

Generation is deterministic for a recipe. Worn rocks (round, few fractures)
render with smooth normals; broken ones keep flat facets.

## Use

- `engine_command` → `rocks` → `generate {recipe}`: read-only; resolved
  parameters, vertex and triangle counts, extents and part count.
- `rocks` → `place {id, recipe, position, yaw_degrees, scale, color,
  collision, material}`: a fixed rock in the paused scene, as mesh asset
  `rock-<id>` plus instance `<id>`, with static mesh collision. Granular stones
  and bodies rest on it.
- Loose rocks: a granular template with `"shape": {"kind": "rock", "recipe":
  {...}}`. The render mesh keeps the recipe's detail (at most 3 for loose
  stones); contacts use its convex hull, and `size` rescales the largest
  extent. Clusters (columns, crystals) collide as the hull of the cluster.

## Limits

- Masses are star-shaped from their centre: no overhangs or through-holes.
- Fixed rocks collide as a triangle mesh; loose rocks as one convex hull.
- No editor panel yet (MCP first).
