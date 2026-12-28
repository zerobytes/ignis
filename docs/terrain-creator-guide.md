# Terrain creator guide

See [Regional hydrography](hydrography.md) for spring catchments, stream beds, spill elevations and water queries.

[Português: início rápido e controles](terrain-creator-guide.pt-BR.md).

Use `terrain_workshop` through MCP `engine_command`. `operation.kind="describe"`
returns stages, units, operations, guardrails and this guide. All controls exist
in MCP first; there is not yet a dedicated graphical workflow panel.

The editable source is a `.ignis-landscape` recipe. The Scene is its generated
result, not the only surviving copy of the terrain. Sources can be manual sampled
heights or existing seeded Terrain operations/programs. The same tools serve both.

## Start with an actual scale

1. Choose area, metre spacing and the intended player scale. Set the broad
   mountain/valley structure with oriented ridges, authored channels and masks.
2. Add low-amplitude octaves for secondary variation. Noise is not a substitute
   for choosing where a mountain chain, plain or watershed belongs.
3. Use domain warp sparingly to bend the composition. Its scale is independent
   from the raster resolution and geological layer thickness.
4. Inspect drainage and processing. Apply small erosion rates first. Lock a rim,
   process a catchment plus halo, and only then subdivide its generated mesh.
5. Add volumetric fractures to selected steepness ranges. Determine rock plate
   size before selecting a voxel interval fine enough to resolve it.
6. Define geographic materials with feathered masks. Inspect their weights
   before increasing texture resolution.
7. Publish once with an explicit anchor/frame/domain and collision policy.
   Keep the recipe. Inspect at player height, not only from the overview camera.

Starting recipes, not artistic restrictions:

- `examples/terrain-workshop/valley.ignis-landscape`: 2048×2048m, 8m analysis grid,
  two directed chains, small warp, thermal/fluvial processing and biome materials.
- `examples/terrain-workshop/terraces.ignis-landscape`: a 96×96m local cliff study,
  cumulative3–15m levels, independently seeded access locations, protected cliffs,
  volumetric rock relief and geographic materials. This is a close study, not
  the full extent of a planet or a world limit.
- `examples/terrain-workshop/rock-controls.recipe.json`: the earlier24×12m wall,
  now with explicit coverage/density/scale/intensity and plane-preserving union.

Author them headlessly, without foregrounding a game window:

```sh
python3 scripts/author_terrain_workshop.py --recipe examples/terrain-workshop/valley.ignis-landscape --output artifacts/terrain-workshop/valley
python3 scripts/author_terrain_workshop.py --recipe examples/terrain-workshop/terraces.ignis-landscape --output artifacts/terrain-workshop/terraces
python3 scripts/author_dual_rock.py --recipe examples/terrain-workshop/rock-controls.recipe.json --output artifacts/rock-controls
```

`--inspect` on the workshop entry point computes metadata and saves the source
without publishing a mesh. These are authoring commands, not automated test suites.
They use the normal executable/MCP. There are no mesh algorithms in Python.

## Coordinates and scale

`source.datum` and `patch.origin` describe the source chart, using the engine's
large-coordinate Position type. The patch uses metres relative to that origin. Positions use1024m cells and
canonical offsets in `[0,1024)`: x=-72m is cell=-1/offset=952, not a negative
offset in cell0. JSON cell integers are decimal strings.
Global warp/noise reference is the source datum; adjacent regions must share it.
Do not reset the seed or warp origin at each tile.

Publication's `anchor` positions the local generated chart in world space;
`frame_origin` is its explicit projection origin. They do not rebase gameplay.
`domain.kind` can be `plane` or `sphere`; sphere uses the existing radial chart
(center, radius in metres and tangent forward). Generation/processing/material
rules are the same before placement. A regional spherical chart is not an
integration with continuous planet residency, orbital LOD or global hydrology.
The chart must fit inside a hemisphere; author other regions for a larger world.

The existing finite coordinate, sample, geometry, precision and memory envelopes
still apply. If a bake exceeds them, choose a larger sampling interval, smaller
region, fewer iterations or less microdetail. This is not a maximum world area.

## Field controls

| Control | Unit and use |
|---|---|
| `source.operations` | Existing raise/level/ridge/channel/noise/surface tools; describe geography before fine noise. Ridge width is longitudinal length along its azimuth; depth is the transverse span. |
| `warp.seed` | Stable coordinate deformation. Does not change source ownership or datum. |
| `warp.amplitude_meters` | Maximum normalized displacement per enabled axis. Start around2–8% of the period. |
| `warp.period_meters` | Scale of bends; normally larger than a rock plate and smaller than the whole chain. |
| `warp.octaves`, `persistence` | Add smaller bends. High octave counts are not free detail. |
| `warp.axes` | `[1,0,1]` for a height surface. Volume adapters also permit vertical deformation. |

The shared Rust coordinate kernel is used by the height workflow and
`sample_warped_volume`/`publish_warped_volume`. Legacy source formats and their
old warp implementations are preserved; there is no silent recipe conversion.
The volume adapter uses CPU density and existing Marching Cubes extraction;
it does not claim the GPU backend implements the new shared wrapper.

## Relative levels and natural accesses

Terrain source5 adds optional `NaturalTerraces.settings.access_layout`:

```json
{"seed":991,"scatter_degrees":180}
```

The key includes level pair and connection index. Each pair can ascend at a
separate location. Similar or overlapping locations are allowed; no rule forces
all accesses to differ. Without this option the older continuous winding regions
remain unchanged. Source1..4 remain readable; source4 cannot declare this option.

`scatter_degrees=0` retains the base direction;180allows the full circle. Each
existing connection keeps its width and meander controls. These are broad,
irregular transitions in the same terrain, not road/ramp primitives.

`inspect_accesses` returns separate paths for `first_level` and `levels` (1..64
per query, not a total layer cap). Traverse a tread to reach its next ascent.
The old `query_terrain.terrace_connections` now explicitly reports whether it
represents a continuous corridor. Neither query proves NPC navigability.

`tread_meters` is the radial distance available for a rise, while connection
`width_meters` is its lateral breadth. For an isolated smoothstep15m rise over40m,
the maximum longitudinal incline is approximately29.4°. Warp, other source
operations and boundaries can make the actual surface steeper. Use
`sample_surface` and inspect the collision-backed result with the intended actor.
Do not infer traversability from this estimate alone.

## Drainage and erosion

Drainage uses a Priority-Flood receiver forest with stable ordering through flats.
Each sample has a downstream receiver, contributing area in m², outlet ID and
path length. Depression filling computes routing potential/water storage; it
**does not silently fill the authored rock with soil**. Region edges are outlets.
A closed whole planet cannot be processed as independent edge-draining chunks.

| Setting | Meaning |
|---|---|
| `thermal_iterations`, `thermal_rate` | Simultaneous downhill transport where the talus angle is exceeded. |
| `talus_degrees` | Approximate stability angle for loose material, not a hardness classification. |
| `fluvial_iterations` | Routed erosion/deposition passes; not simulated years. |
| `rainfall_meters` | Per-pass runoff driver; not a real-time water simulation. |
| `erodibility`, `sediment_capacity` | Removal rate and carrying capacity of the simplified routed model. |
| `deposition_rate` | Fraction of over-capacity sediment deposited. |
| `maximum_cut_per_iteration_meters` | Bound removal so one pass cannot destroy the composition. |
| `minimum_channel_area_m2` | Restrict incision to sufficiently large contributing catchments. |
| `boundary_lock_cells` | Keep a source rim fixed. A locked rim does not replace an authored halo. |
| `cliff_protection_degrees` | Freeze steep source samples against erosion/transport to retain terraces. |

Thermal transport conserves regional material; fluvial sediment can leave at an
outlet. Inspection reports exported m³ and the volume-accounting residual.
The protected set is computed from the source before processing. It is not a
continuously changing erosion mask. Recompute the whole catchment after source
edits; adjacent independent bakes need shared boundary conditions/halo.
This is a cold terrain-authoring approximation, not Navier–Stokes, multi-layer
bedrock geology, calibrated erosion or a dynamic river/water rendering system.

Priority-Flood reference: Barnes, Lehman and Mulla,
[2014 paper](https://rbarnes.org/sci/2014_depressions.pdf).
Talus transport is a simplified geomorphological authoring model; see the context
in [Unerosion, 2024](https://diglib.eg.org/bitstream/handle/10.1111/cgf15182/v43i8_cgf15182.pdf).

## Rock patterns and their junctions

`pattern` is shared in meaning between standalone stone and terrain rock detail:

| Setting | Meaning |
|---|---|
| `coverage` |0..1: occurrence/coverage driver.0leaves the underlying solid intact. |
| `density` | Multiplier for secondary fractures, distinct from main plate size;0disables secondary cuts. |
| `scale` | Multiplier for main layer/plate dimensions. |
| `intensity` | Relief-depth multiplier;0suppresses relief. |
| `layer_meters`, `block_meters` | Nominal physical dimensions before scale. |
| `bedding_slope`, `joint_shear` | Shared structural directions with seeded irregularity. |

Coverage is seed-driven, not a promise of an exact surface-area percentage after
occlusion/union. Increase density for more secondary cuts; enlarge scale for
larger main plates. A fine grid cannot invent a missing fracture in the field.

Standalone planar rock has two explicit extraction choices:

- `dual_contouring`: the preserved experiment, Hermite/QEF extraction on a grid.
- `planar_union`: native convex half-space hulls and Boolean union. It preserves
  the actual fracture planes and removes the voxel junction artifacts of this
  particular planar model. It can refuse ambiguous numerical intersections;
  there is no silent fallback to a different visual result.

The second choice trades a general density extractor for exact planar input.
It does not claim to solve all topology problems of arbitrary density fields.
The result is one unioned solid, not an assembly of overlapping render meshes.

Workflow `rocks` applies a continuous3D fracture-density field to steep parts of
its processed terrain. `wall_start_degrees`/`wall_full_degrees` feather the effect;
flat ground retains the original height field. The whole published region uses
this same surface, so there is no detached rock skin over a contradictory collider.
The collider and renderer use the final geometry, including actual overhangs
where the field/resolution produces them.

`resolution_meters` determines the smallest resolvable feature. Start with
several samples across the thinnest intended layer/secondary break. The tool
rejects obviously undersampled controls instead of pretending that more material
contrast creates geometric detail. `tile_cells` subdivides the *bake*, with a
shared lattice, halo cells and unique ownership of emitted edge faces. These
are authoring pieces, not an asynchronous world streamer. Volume output retains
the uniform DC limitations for complicated/subgrid junctions; the standalone
plane-union fix must not be advertised as universal density topology repair.

## Geographic materials and biomes

`climate` controls a seeded humidity field, sea-level temperature and altitude
cooling in °C/km. Drainage accumulation and depression depth contribute to
moisture. These fields are authoring controls, not measured climate prediction.

Up to8named layers have independent feathered windows for altitude (m), slope
(degrees), moisture (0..1) and temperature (°C), plus strength. Their products
form splat weights. Overlapping weights normalize; fallback fills uncovered
areas. Engine code does not know that a layer is grass, snow or another biome.
`sample_surface` exposes the individual weights and environmental values. Its
heights/gradients refer to the processed raster before volumetric detail, not
collision normals. `query_ground_traversal` inspects final actor traversal.

Each layer supplies an existing procedural material Recipe. It is evaluated
triplanarly in metric source coordinates before baking, avoiding stretched cliff
UVs. Color, roughness and the existing PBR sample channels blend gradually.
For a plain height surface, one padded geographic map retains shared geometry
and smooth normals. Volumetric rock uses a per-face atlas with polygonal normals.

This is a **baked material workflow**. It does not blend arbitrary runtime shader
graphs or provide blended micro-normal maps; relief height is disabled on the
atlas material. Fine geometry remains in the mesh. Texture resolution limits
material detail independently of terrain/volume resolution. Volumetric atlases
sample three corners per face; use smaller physical faces if color variation
within a large rock plane needs more detail. The atlas is not a replacement
for the existing live catalog materials when their full microdetail is needed.

## MCP operations

All examples below go inside `engine_command.command`:

```json
{"op":"terrain_workshop","operation":{"kind":"describe"}}
```

- `inspect {recipe}`: computed heights, drainage, sediment accounting and warnings.
- `process {recipe}`: same report plus a standard sampled Terrain document,
  reusable by existing save/query/publish terrain tools.
- `sample_surface {recipe,points:[[x,z],...]}`: heights, normals, slopes, moisture,
  temperature, layer weights, catchment area, outlet and downstream distance.
- `inspect_accesses {document,operation,first_level,levels}`: independent level paths.
- `sample_warped_volume {document,warp,points}`: inspect the shared coordinate field.
- `publish_warped_volume {publication,warp}`: existing volume Publication plus warp.
- `save_recipe {path,recipe}` / `load_recipe {path}`: bounded atomic recipe files.
- `publish {publication}`: compile first, then one ordinary scene transaction.

Publication needs `recipe`, `prefix`, `anchor`, `frame_origin`, optional radial
`domain`, `collision`, and `replace_existing`. Prefix plus numeric suffix is an
owned namespace. Choose a new prefix initially; explicitly set
`replace_existing=true` to replace it. Old pieces/collision bindings are removed
in the same transaction, avoiding accumulation after a smaller re-bake. References
from outside that namespace refuse replacement. Undo uses normal scene history.

## Performance and limits

Everything above runs during authoring, not per frame. Runtime consumes static
meshes/material resources. Recipe JSON is cold authoring data; it is not a
per-frame terrain interchange format. No new automated tests or harnesses are
part of these authoring tools.

| Cost | Bound / behavior |
|---|---|
| Source/processing raster | Existing Patch limit66,049samples; source and processing work checked. |
| Thermal processing |O(iterations×samples), conservative simultaneous scratch. |
| Routed processing |O(iterations×samples log samples); fixed-size-neighborhood forest. |
| Warp | At most6octaves; prevalidated, stack scalars, zero-amplitude fast path. |
| Volume extraction | At most2.2Msamples/tile,16M/publication,256tiles and1.2Mtriangles total. |
| Hermite preparation | Sparse crossing records; density lattice does not evaluate normals. |
| Material baking | At most4Mcomplete-mip samples/publication; each existing Sample is48bytes, so this is a potentially substantial cold resident cost. |
| Sampling | No JSON, heap allocation or dynamic callbacks inside density/material sample evaluation; reusable arrays/cache. |
| Publication | Compile/validate candidate first; atomic scene edits, source kept separately. |

Dense material atlases duplicate per-face vertices and can use substantial RAM,
GPU memory and Scene storage. Start with modest resolutions and inspect the
reported `texture_samples`, vertices and triangles. This is not a promise of
planet-scale resident detail, streaming, production FPS, or final artistic quality.

[Static performance checklist](terrain-workshop-performance.md) records the code
tradeoffs. Runtime-only material controls such as per-instance variation are not
applied by this shared geographic bake; use explicit layer seeds. Large baked
resources also remain subject to separate replay/network transfer envelopes;
this workflow does not raise those limits.

[Implementation and direct inspection notes](terrain-workshop-inspection.md)
separate observed results from artistic acceptance and remaining runtime contracts.
