# Dual Contouring rock experiment

Scope: a local 24 × 12 metre cliff specimen, independent of the approved terrain.
It evaluates planar rock geometry at inspection distance. It does not change terrace heights or planet streaming. The requested independent
seeded choice of access location per adjacent level remains a separate next step.

## Native authoring contract

MCP `engine_command` → `publish_fractured_rock`, with `publication` containing
`settings`, asset/instance IDs, position, color, material and optional collision.
The publication shares the normal scene edit transaction and undo path. It
requires paused execution. The resulting static mesh is saved in the Scene;
the editable source parameters live in `examples/dual-rock.recipe.json`.
No new Scene or volume source version; existing generators remain unchanged.
There is no dedicated visual control yet (MCP first).

`python3 scripts/author_dual_rock.py` authors the specimen, saves its Scene and
captures three views through MCP. Python supplies parameters/material/cameras;
the density field, Hermite data, QEF and mesh are entirely Rust. This is an
authoring entry point, with no automated acceptance checks or test scenarios.

## Field and extraction

Positive means solid. Union of convex oblique strata overlaps a common solid
core; clipping gives a finite specimen. Shared bedding and cross-joint shear
set the dominant direction; seed changes layer thickness, widths, exposure,
face angles and chipped margins. Each convex uses normalized plane distances:
`f_i(p) = min_j(d_j - n_j · p)`. Union uses maximum; clipping uses minimum.
This is a procedural geometric model, not tectonic or physical erosion simulation.

The prototype follows the uniform-grid Dual Contouring construction in Ju,
Losasso, Schaefer and Warren, *Dual Contouring of Hermite Data* (SIGGRAPH 2002):
https://people.eecs.berkeley.edu/~jrs/meshpapers/JuLosassoSchaeferWarren.pdf

Each sign-changing lattice edge supplies a surface point (28 bisections) and
analytic outward plane normal. One vertex per active cell minimizes
`sum((n_i · (x - p_i))²)`, with tiny mass-point regularization. A 27-state active
set solves box constraints rather than clipping an unconstrained answer.
Coordinates are relative to the cell for numerical stability. Four incident
cells form each dual quad; a shorter-diagonal triangulation supplies the renderer.

This is not the paper's octree/simplification extension. One vertex per cell
cannot represent arbitrarily many disconnected surface branches. Features below
the grid interval may disappear; ambiguous cells, self intersections and manifold
certification remain unresolved. Degenerate triangles are omitted and reported;
this must not be presented as universal watertight geometry or production terrain.
A padded domain rejects surfaces touching the outer lattice boundary.

## Static performance review

- Generation/solving occurs only during authoring; no per-frame procedural work.
- Lattice samples and Hermite edges are cached; adjacent cells reuse edge data.
- Cell scratch reuses a 12-entry buffer; no per-sample heap allocation.
- Cold work is O(samples × fracture planes + crossing edges × 28 × planes +
  active cells × 27 small solves). This is deliberately a CPU quality experiment.
- Temporary memory is O(lattice volume): f64 samples, three u32 edge
  indices and one u32 cell index per lattice point (24 bytes total per point),
  plus sparse 48-byte Hermite records only at crossing edges. This is not sparse/streaming.
- Existing 2.2M-sample/600k-vertex/1.2M-triangle budgets apply; source fracture
  count has a separate 512-cell guard. Finite metric inputs are checked before
  allocating the lattice; over-budget publication fails before scene mutation.
- Plane evaluation short-circuits once a convex candidate cannot beat the union.
- Local normals are analytic, no finite-difference noise sampling per edge.
- Runtime reuses the published mesh and ordinary material/collision machinery.

Validation for this work is compilation/static analysis and direct MCP render
inspection, following the current no-new-automated-tests instruction. Artistic
acceptance, physical traversal, FPS, global geology and production integration
are separate decisions.

## Local visual inspection

The authored specimen uses seed2718, width24m, height12m, depth3m, relief2m,
nominal layer2.2m/block3.8m and spacing0.14m. Native MCP returned105fracture
cells,1352988lattice samples,58640Hermite crossings,58598vertices and117280
triangles; no triangles omitted as degenerate. Reported generation time was
0.567s in this local run, not a benchmark or frame-rate measurement.

Direct inspection of `artifacts/dual-rock/{overview,close,side,neutral}.png`
found planar projections, recesses and bevels, with the later specimen breaking
the first attempt's regular brick rows. Small triangular facets remain around
some multi-plane junctions. They are visible without the material and remain an
open limitation, not artistic acceptance. The original terrain scene is untouched.
Material is the existing catalog fractured rock, mapped in metres. Directional
shadowing is enabled for this close-range study; it is not a terrain optimization.

The Scene is `artifacts/dual-rock/world.scene.json`; generation metadata is
`artifacts/dual-rock/generation.json`. These current local outputs are overwritten
by authoring again; no binary snapshots or alternative build folders were added.
No new automated tests or verification scripts were created or executed.

## Controlled patterns and plane-preserving extraction

Optional `settings.pattern` now separates coverage, secondary-fracture density,
main plate scale and relief intensity. Absence preserves the earlier model.
`settings.extraction` defaults to the original `dual_contouring`; `planar_union`
uses convex half-space hulls and native Boolean union to preserve fracture planes
without voxel corner artifacts. It does not silently switch backends on failure.
The generalized density workflow remains separate from this planar-model repair.
See [creator guide](terrain-creator-guide.md) and the explicit controlled recipe
in `examples/terrain-workshop/rock-controls.recipe.json`. Human appearance review
of the newer mode is separate from approval of the earlier specimen.

## Metric irregular edge wear

Optional `settings.edge_wear` (also `rocks.edge_wear` in terrain workshop) cuts
convex plane intersections. It takes seed, width_meters, irregularity0..1,
period_meters, incidence0..1, chip_frequency0..1, chip_size_meters and
chip_depth_meters. Spatially varying wear requires `dual_contouring`; active wear
with `planar_union` is explicitly refused. Absent/disabled wear retains the old
field path. No renderer/normal smoothing substitution is used.

For normalized outward planes, let positive interior distances be `a` and `b`.
The additional chamfer is `(a+b)/|n_a+n_b| - width(s) - chip(s)`, intersected
with the original solid; s is the coordinate along the edge. Width uses coherent
seeded noise; chips use compact triangular cuts with seeded positions/radii.
All eligible pairs are intersected rather than switching the nearest pair, so
pair changes do not introduce discontinuous density seams. Parallel/almost-opposed
pairs are excluded. Each plate is worn before the original union, retaining its
supporting core; hidden cuts can therefore be occluded by neighboring plates.
This models convex chipped edges, not full weathering or concave junction repair.

The width is perpendicular to the truncation plane, not a guaranteed distance
along either face. Maximum combined depth is width*(1+irregularity)+chip_depth,
and must remain finite. Large cuts may remove entire plates, revealing the
supporting core; no artistic size ratio is imposed. Finer features need a
finer lattice, and output precision/manifold limitations remain unchanged.

## Large blocks with continuous front coverage

Optional `settings.continuous_cover=true` requires `pattern.coverage=1`.
It enlarges the overlapping bedding supports and bounds each fracture plane's
front excursion in units of `relief_meters`, independently of lateral block size.
This prevents large inclined plates from simply retreating behind the flat core.
Use `layer_meters`/`block_meters` to reduce block count, while retaining full
incidence; masking coverage is a different operation.

This mode keeps the same geological transform, seed and extraction options.
Edge chipping is supplied by `edge_wear`; the legacy constant bevel planes are
not added in this placement mode. Absent/false retains the prior placement and
bevel path. Large user-selected cuts may still remove complete plates, and no
universal manifold or arbitrary-cut coverage certificate is inferred.
The terrain fracture field now also accepts `rocks.continuous_cover=true`
with coverage1. Its local nine-candidate slab field uses overlapping supports
and bounded front-plane excursion with the same edge-wear operator. Legacy
terrain fields remain unchanged when the option is absent/false. Example:
`examples/terrain-workshop/large-block-cover.recipe.json`.

Static performance review: the adjustment is cold per-slab O(planes) preparation,
not per-density-sample or per-frame work; it allocates no new sampling buffers.
Existing candidate, grid, geometry and material budgets remain unchanged. No
profiling/FPS inference and no new automated test or harness accompanies it.

Native authoring observation for the large-block recipe:12×8m wall,
layer4.978m/block8.598m (1.6× the previous large-block preview), relief2m,
coverage1 and unchanged edge-wear settings. MCP publication/capture returned
31prepared cells (including off-crop supports),19317vertices/38660triangles,
791154density samples and zero numerically degenerate triangles omitted.
`artifacts/rock-edge-wear-larger-blocks/covered.png` uses the same close camera,
neutral material and light as the preceding comparisons. Inspection shows larger
connected rock faces in place of the former broad exposed core bands. This is
visual inspection of one source/seed, not universal coverage/manifold or artistic
acceptance. Collision uses final geometry; no physical traversal was performed.
Release build and Clippy lib/bin completed (same pre-existing formatting-lint
allowance); no automated tests/cases/harnesses were created or run. One current
executable reused; unrelated work and game windows preserved.

Continuous terrain coverage uses a publication-local affine geological chart
(u=(x+z)/sqrt(2)-shear*y, v=y-bedding*x). Rebuilding u from each wall's local
normal caused phase changes that resembled many extra fractures; the continuous
mode no longer does so. It still shares the original terrain's processed height
field, wall-angle transition and physical publication. The coordinate chart is
local to the publication, not a new global streaming/planetary geology service.
