# Approved stone field integrated into terrain

## Analysis before construction

Reference: user attachment `codex-clipboard-9956e536-5dc9-418d-8852-fd63a3799fa9.png`,
1600×1000px, upright, oblique front view. It is the approved isolated wall render,
not a photograph from which metric dimensions are inferred. Canonical source is
`examples/terrain-workshop/large-block-cover.recipe.json` (known authoring units).

Inspected actual pixel crops in `artifacts/reference-wall-integration/`:
`junction.png` source box(x900,y380,w430,h470), and `edge.png`
source box(x350,y280,w550,h240). Origin top-left, no resampling/rotation.
The first shows narrow irregular truncation faces alongside a broad face and a
winding joint; the second confirms stacked overlap and small broken wedges
concentrated along the shared edge. Neither supports distributing equal-size
triangular bumps over every face. Revisited whole supplied image: a long upper
layer, broad middle/lower faces, central inclined break and right winding break
belong to one wall; tiny triangles are edge details, not the primary masses.
Back/interior are not visible and are not inferred from those crops.

Initial construction list (before new geometry):

| ID | Construct / evidence | Relation / uncertainty | Check | State |
|---|---|---|---|---|
| R1 | Broad relatively planar rock faces across center/lower wall; whole image and junction crop | Several visible, partial overlaps prevent exact block count; use shared procedural planes | Main areas stay planar, not uniformly triangulated relief | Not built / not evaluated |
| R2 | Long upper band overlapping middle faces; edge crop | Shared bedding direction, varying extent/thickness; backside unknown | Oblique/front views retain overlap and direction | Not built / not evaluated |
| R3 | Inclined central joint and winding right joint; junction crop + whole context | Connect adjacent blocks; not detached decorative dark lines | Changes of physical depth with coherent neighborhoods | Not built / not evaluated |
| R4 | Irregular narrow chamfer strips, chipped triangular corners and small facets along edges; both crops | Detail follows R1/R3 boundaries, width varies; no exact hidden chip count inferred | Geometry/silhouette and neutral close view, independent of shading | Not built / not evaluated |
| R5 | Same rock construction integrated into plateau walls | User requirement; curved placement/ground closure not demonstrated by reference | One terrain solid, top/side/oblique views; no detached skin | Not built / not evaluated |
| R6 | Neutral grey stone preview; grass only on upward terrain in final scene | Appearance staged after form; reference grid/background are inspection context, not terrain requirements | Neutral and material views kept distinct | Not built / not evaluated |

The initial list concerns transferring the approved geometric grammar, not copying
the rectangular boundary into the world or claiming an exact number of hidden
blocks. Software/physical checks and artistic acceptance remain separate. Under
the user's current zero-new-tests rule, no automated auditor/test harness is
created or run; native authoring queries and visual inspection are used.

## Shared implementation and creator contract

`rock_wall::prepare` now produces the same prepared convex-plane field for both
`publish_fractured_rock` and `rocks.reference_walls`. Terrain placements transform
points by translation and yaw only, replacing the bounded source wall volume and
unioning the prepared rock into the same field. The height field is not used to
warp the rock's third coordinate. It still supplies surrounding ground/topology.

`terrain_workshop.derive_reference_walls` takes recipe, template, span_meters,
probe_meters and minimum_drop_meters. It returns editable `reference_walls` and
does not change the scene. Derivation chooses steep source candidates, probes
both sides for a vertical span and emits rigid placements. These are drafts,
not a final-route/physical acceptance certificate. Manual placements use the
same source: origin[x,bottom,z] in the publication-local frame, yaw_degrees,
width_meters, height_meters and seed. Template controls layers, relief, bedding,
fractures and edge wear. In this mode legacy shape controls in `rocks` are not
authoritative; sampling/tile controls remain there.

`materials.mode="layer_groups"` chooses a dominant geographic layer per face,
then uses its procedural material. It avoids a padded material-atlas allocation
per triangle. This is a discrete transition, not the previous baked blend, and
it has normal shader costs at rendering time. Default `baked` is unchanged.

`publication.tile_window` selects min-inclusive/max-exclusive tile indices from
the unchanged full source/grid. It does not crop the source or reset geology,
warp/erosion coordinates. Disjoint windows can be published under separate
prefixes; owner/halo rules remain common. Per-publication sample/mesh budgets
are not increased. Each publication is atomic; a multi-batch authoring session is
not a new atomic streaming-world transaction. The author creates an isolated
headless scene and saves the final result only after its batches succeed.

`scripts/author_reference_terrain.py` is an authoring CLI using those MCP calls,
not a test/verification harness. Default rock-scale2 uniformly scales the approved
recipe's lengths (including wear lengths), preserving their relative geometry.
The native wall-placement result is saved for inspection/editing. No Python
triangulation, generated mesh coordinates or image-derived mesh substitution is
used. `scripts/author_terrain_workshop.py --batch-tiles 3` is also reusable with
explicitly authored source recipes. Windows do not implement runtime streaming.

## First integrated wall: native visual comparison

Source: `examples/terrain-workshop/reference-wall-plateau.ignis-landscape`.
A manually authored sampled plateau supports a12×8m wall using the approved
recipe, one rigid placement and0.14m extraction. Surrounding ground and rear
plateau come from the terrain source. Result:4volume tiles,923956density samples,
32573triangles,11material groups,18203vertices and0baked material samples.
5numerically degenerate triangles were omitted; no universal manifold or
finite-boundary watertightness claim follows. It is a regional terrain surface,
not a certified closed finite world.

MCP schema from the running build exposed reference_walls, derive_reference_walls
and layer_groups. Neutral front/side views are under
`artifacts/reference-wall-integration/plateau/`. R1/R2 large faces and upper band,
R3 joint paths and R4 edge chips are built and visually compared. R5 ground/back
integration is present in the shared field and side view, with physics traversal
not evaluated. Finite terrain-domain boundaries remain open as in the source.
R6 neutral appearance was held fixed for the front comparison. Human acceptance
of the integrated result is still pending.

An intermediate capture comparison (before the final front-envelope correction) used the original approved capture versus the integrated neutral
capture,1600×1000, same camera/light, no alignment/resize/mask. Fixed regions:
upper edge(350,280,550,240), junction(900,380,430,470), broad face(800,500,180,150).
RGB MAE normalized0..1 was0.002662/0.003335/0.004644 respectively; luma SSIM
0.963976/0.953824/0.923560. These are appearance diagnostics, not fidelity
percentages or geometry certificates. Whole-image MAE0.036523 is dominated in
part by changed ground/background support. Source/template are shared, but the
extraction lattice origin differs; small extra edge triangles/serrations remain.
Historical matched crops are `candidate-edge.png`, `candidate-junction.png` alongside
reference crops; full diagnostic in `comparison.json`/`difference.png`.


## Full terrain candidate

The current 160×128m candidate is saved in
`artifacts/terrain-workshop/reference-highlands/world.scene.json`; its editable
source is `examples/terrain-workshop/reference-highlands.ignis-landscape`.
Nine disjoint authoring batches share the same full source and lattice:
708949 vertices, 1034345 triangles, 252 material groups, no fixed atlas samples.
This is an authoring result, not an FPS or runtime-streaming benchmark.

`stone-preview.png` and `stone-overview.png` neutralize only rock materials for
form inspection while retaining green ground. The catalog-material scene is
not overwritten by this diagnostic. Broad faces and chipped joints now come
from the actual approved prepared plane field. Source-wall side/back caps are
excluded from terrain insertion; underlying terrain supplies the interior.
Some straight transitions, small triangulated junction fragments and grass
slivers remain visible. Human artistic approval and physical traversal remain
pending; this candidate does not establish seamless joins or manifold closure.

Validation: release build and Clippy succeeded; two unrelated concurrent style
lints were allowed in that Clippy invocation. No new automated tests or test
harnesses were created or run. Captures and generation used headless MCP.
