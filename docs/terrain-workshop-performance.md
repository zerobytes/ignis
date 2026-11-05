# Terrain workshop: static performance review

This is a code review checklist, not a profiling campaign or automated test report.

| Question | Answer |
|---|---|
| Does this run in a frame/tick? | No. Field processing, fracture meshing and material baking are explicit authoring operations. Rendering still has its normal mesh/material costs. |
| Is JSON used inside sampling? | No. Recipe JSON is bounded cold IO. Sampling consumes typed Rust scalars/arrays/prepared sources. |
| Are samples allocating? | No heap allocation inside warp, density, rock plate or material sampling. Eight material weights and nearby fracture candidates use stack storage. |
| What allocations remain? | Regional height/gradient/drainage/sediment arrays, sparse Hermite records, final geometry and material mip chains. Boolean hull vectors are cold, bounded per part. |
| Are there repeated full bakes? | `inspect`, `process`, `sample_surface` and `publish` are independent pure/candidate commands; they recompute. There is no hidden cross-command bake cache. An authoring client can avoid unnecessary preview queries. |
| What is cached within a bake? | Source sampler/programs, source gradients, lattice densities and crossing-edge Hermite data. Adjacent cells reuse intersections. Normals are evaluated only at crossings for general density extraction. |
| Are erosion passes order-dependent? | Thermal movement uses simultaneous deltas. Routed sediment uses a stable acyclic receiver order. Reproducibility is for the same numerical implementation; no cross-platform bit identity is claimed. |
| Is drainage quadratic? | No. The heap-based regional Priority-Flood is O(N log N); accumulation is linear over its receiver order. |
| How big are buffers? | DC lattice bookkeeping is24Nbytes plus48Ebytes for sparse crossings, before final geometry/capacity overhead. Material Sample is48bytes; the4M-sample total cap alone can represent192MB. |
| Does atlas baking increase geometry? | Yes. Geographic height maps preserve shared vertices; volumetric per-face atlases duplicate3vertices per face. Both costs are reported. |
| Are precision changes hidden? | No. Fields/QEF usef64; output usesf32. Degenerate-area checks use both representations before publication, and omissions are reported. Periodic material phase is reduced inf64 before sampling inf32. |
| Is the planar case unnecessarily voxelized? | It can use `planar_union`, avoiding the dense volume and voxel junction approximation for this supported class of solids. General terrain density still uses DC. |
| What stops runaway authoring? | Existing source/raster counts, processing-work bounds,512rock parts/2048candidates, Boolean pair-work/output limits, per-tile and total volume limits, material-sample totals and finite-coordinate checks. |
| Does a failure partially replace a scene? | No. Geometry/materials are compiled and validated before one normal scene transaction. Prefix replacement removes old pieces/bindings in that same candidate. |
| Do new pieces accumulate on re-bake? | An existing prefix requires explicit `replace_existing`. Its numeric-suffix namespace is replaced; external references refuse replacement. Other namespaces remain untouched. |
| Do the tools change renderer layouts or world physics? | No new GPU vertex/material ABI or physical solver. They publish the existing geometry/material/collision formats through existing adapters. |
| Is this a total-memory/FPS guarantee? | No. Atlas residency, collider memory, undo retention, GPU caches, uploads and the rest of the game have separate costs. No sustained-FPS claim follows from generation time or triangle counts. |
| Is planet-wide catchment streaming solved? | No. A catchment is processed regionally before mesh subdivision; its boundaries and halo are explicit. Continuous planet runtime remains separate. |

Native inspection evidence is in `artifacts/rock-controls/` and
`artifacts/terrain-workshop/`. These are current local authoring outputs, not
historical builds. No new automated cases, harnesses or verification scripts were
created; the existing natural-terrace fixture only gained `access_layout: None`
to remain source-compatible with the additive field. The current release binary
is `target/release/ignis`; unrelated active work/builds are preserved.

The existing renderer material cache was inspected: stable resource Arcs/list
reuse packed buffers, while a changed material list can repack/reupload the full
procedural sample buffer. Large geographic atlases therefore have an explicit
upload cost on material-list changes (including other material users); this
change does not introduce a new incremental GPU material allocator.

[Local implementation/inspection evidence](terrain-workshop-inspection.md).

## Edge wear review

- Work happens at authoring/bake time, not per gameplay tick. MCP consumes typed
  optional fields; no JSON parsing is added to the density loop.
- Disabled/absent wear skips pair/noise/chip work and retains the former field.
- Terrain planes use a fixed21-entry stack array (5 primary + at most16secondary).
  Standalone stone uses its already prepared normalized plane vectors. No per-sample
  heap allocation is introduced.
- Pair work is quadratic only in the bounded local plane count (up to210pairs
  per eligible terrain candidate). It is not a search across the world mesh.
  Distance lower bounds, pair angles and seeded incidence skip noise/chip work.
  Chip sampling visits three neighboring intervals, independently of world size.
- Terrain normals were already finite differences at Hermite crossings. Worn
  standalone stone also uses finite differences at crossings, since the old
  analytic normal would ignore variable cuts. This increases authoring cost.
- Existing sample/geometry/material budgets remain unchanged. Cut-only wear
  cannot extend the sampling domain, but can increase crossings/triangle counts.
  Uniform DC still cannot guarantee sub-grid detail or manifold output.
- This is static code review, not a profiling or FPS claim. No automated tests,
  cases, harnesses or verification scripts were added.

## Continuous terrain rock coverage

The opt-in continuous plate sampler visits the same3×3local candidates, with
at most21normalized planes in a fixed stack array. Support-distance rejection
runs before front planes/chipping; the plane loop stops when it cannot beat the
current solid. It has no per-sample heap allocation, no global mesh search or
frame-time processing. Absent/false keeps the old sampler path. This mode trades
some additional plane normalization at bake time for metric truncation and
front excursion independent of block dimensions. Existing sample/output/atlas
budgets and separate collision/rendering costs remain unchanged. This is a static
review; no new profiling campaign or automated tests were introduced.

The continuous terrain mode uses an affine geological chart
`u=(x+z)/sqrt(2)-joint_shear*y`, `v=y-bedding_slope*x`, shared across the
publication. It does not rebuild that coordinate from each interpolated wall
normal, which previously introduced rapid phase changes as the wall turned.
Legacy mode retains its previous coordinates. This keeps block frequency tied
to authored dimensions instead of changes of local wall direction.

## Rigid reference-wall integration

- The approved convex planes are prepared once per placement and reused for
  lattice samples and Hermite normals. Translation/yaw are rigid; no per-sample
  geometry construction. Candidate planes retain their short-circuit bounds.
- An8mspatial index selects nearby patches. The per-point CSG loop allocates no
  heap memory. The index/template preparation and material face grouping are cold.
- `layer_groups` uses per-face geographic selection and vertex remapping; it
  removes fixed atlas storage, but exposes the existing procedural shader cost.
  No performance gain/FPS is asserted. Sharp material boundaries are a separate
  visual tradeoff, with legacy baked blending retained as default.
- Tile windows reuse the full raster/field and the same global lattice. Bounds,
  halos and ownership are not reset per batch. Processing is bounded per command;
  source/patch preparation currently repeats across commands rather than adding
  a hidden cross-session cache. Multiple batches are not one atomic transaction.
- Same16Msample/1.2Mtriangle/4Mfixed-material-sample budgets per publication;
  larger scenes are explicit authoring batches, not raised caps or runtime
  streaming. Source/undo/collider/GPU memory still grows with the actual scene.
- Direct MCP authoring, captures and image comparison are manual inspection.
  No automated test cases, harnesses or regression scripts were created/run.

### Terrain envelope at rigid-wall joins

The whole-scene review exposed visible rectangular placement bounds. Integration
now retains an eroded source core and clips added rock by a metric source-surface
envelope, rather than deleting a whole placement box. Its source distance is f64
point-to-triangle distance on the unchanged height mesh, accelerated by a cold
binary grid BVH. Leaves contain at most16cells; query traversal uses a fixed
64-entry stack (source axes areu16, split depth<=32). Queries are truncated beyond
the largest envelope distance plus1m, and only run near candidate wall bounds.
No per-query heap allocation or f32 physics-query conversion is used. Worst-case
query work can still visit many BVH leaves; no constant-cost or FPS claim is made.
Top intersections use a source-backed ceiling; fracture coordinates remain rigid.
The BVH and placements currently rebuild per authoring batch. Runtime physics,
GPU layouts and the source simulation are unchanged.
