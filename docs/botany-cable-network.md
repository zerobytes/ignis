# Continuous structural cord networks

`Settings.cable_network` is an optional native anatomy generator. It replaces
independent organ bundles with a directed structural multigraph over the existing
growth/pruning poses. Root routes continue into stem cords, split around space,
rejoin, and converge into crown supports. Crown cords can branch at the existing
source's lateral and terminal branching sites. The source-organ hierarchy remains
the growth/identity backbone; this new graph is not a physiological flow solver.

Recipe21/Scene125/replay135 admit the mode; Source remains9. Omission preserves
the earlier bundle/root-flow/wound paths. No existing plant is enabled globally.
The current generator requires a source stem, basal roots and first-level crown
supports, with at least one source root per support. It chooses routes from their
reference directions and allocates support counts by crown radius demand.

## Geometry and topology

### Branch collars on an analytic crown

With `settings.cable_network.analytic_crown` enabled, `branch_flare` controls
the extra radius at each first-level branch entry, from 0 to 1. Zero keeps
the legacy sweep and graph. The same setting is available in the network
editor and in species and MCP network settings. Older readers need an
upgrade to load a nonzero value.

The stem cords converge at the branch entry. Four curved intervals carry
the combined flow along the branch, following its own taper. The extra
radius falls quadratically. With the default `continuous_collars: false`,
the field retreats inside the branch after three to six local radii and
the closed sweep overlaps the field. Each mode caps reach at 28% of length.

Enable `continuous_collars` with positive flare to sew the full-detail
surface. Allow five to eight local radii for the transition. The compiler
finds an isolated ring on each primary branch, clips the field triangles
there, and joins the resulting contour to the first open sweep ring. The
connecting strip shares indices on both sides for smooth normals. The
volume approaches the actual branch section before the cut. Fiber mapping
continues the longitudinal phase into the branch, easing it back before
the terminal fork. Changing this setting changes vertex addresses, so
preserve the original source when editing a sculpted tree.

An unresolved, open or multiply connected rim can prevent publication.
Refine the grid or increase branch spacing. Derived levels below the
sampling threshold keep the inset sweep. This does not guarantee tangent
continuity for arbitrary sections, sculpted vertices or other materials.
Secondary forks and sheath attachments retain their own construction.

Each node has one shared position, tangent, frame and radius scale. Edges have
stable source-based names, a positive allocation weight, a material group and
an owning source-organ interval. Hermite curves meet at the shared node frame.
Dependencies are acyclic from roots to crown, while undirected cycles represent
split/rejoin paths. Several root routes can converge into one crown support.

The reference radius allocation is

`r_edge(node) = current_stem_radius * cord_radius * node_scale * sqrt(edge_flow)`.

Incoming/outgoing weights at internal nodes must balance within floating-point
tolerance. This gives equal calibre across ordinary one-in/one-out transitions
and a divided equivalent area at forks/merges. Root and stem calibre therefore
share a rule rather than being tuned independently by organ. This is a pipe-area
proxy; fluted profiles are not a certified constitutive tissue/area model.

There is no compulsory central cylinder. All covered volumes come from the cord
edges and their local positive smooth unions. `swelling=0` adds no intentional
axial belly; positive values explicitly opt into it. Stem spread and cord radius
control the occupied envelope separately. The original source envelope can taper
without making a single inflated blob.

Old `wood_details` wound cutters and swelling shoulders are skipped on covered
organs. Openings come from routes leaving space. A graph cycle alone does not
prove an opening: a short loop can be filled by its own end caps or by neighboring
cords. The generator admits up to `split_events` using physical axial length,
cord diameter and clearance, rather than carving a cavity. `InspectCableNetwork`
reports both logical reconnections and signed-field samples at candidate gaps.
A positive sample is local empty space, not a certificate of a visible through
hole or of complete mesh topology.

Roots use the same cord radius rule and receive coherent metric meanders,
flattened reciprocal elliptical axes, and angular lobes whose phase varies along
the cord. Tangents and section frames interpolate across samples; radial angular
variation fades at the medial axis instead of introducing an angular singularity.
Sections are actual geometry. Root settlement is an authored displacement, not
collision/growth against a terrain or a soil simulation.

## Editing, time and persistence

The Vegetation panel's **Rede contínua de cordões** controls the same operations
as MCP `botany`:

- `set_cable_network {prefix, settings, preview, policy}`
- `inspect_cable_network {prefix, include_graph}`

Preview/apply/cancel use the existing atomic source/mesh transactions and undo.
Source parameters, reference curves and seeds are saved in `.ignis-botany` and
the native scene. The derived graph can be inspected without extracting triangles.
It is not an independently hand-edited persistent graph format.

Positions and calibre consume the current poses, so source age, dimensions and
pruning affect the same generator. Metric authoring resolution, error and
wavelength use the recipe scale, independently of radial age: a younger tree
does not automatically request a denser extraction lattice. A missing crown branch leaves the assigned
stem route capped instead of reassigning another root to a new branch. Fitted
split counts and derived guides can change with growth state; this increment
does not implement continuous material-in-time advection or biological history
of anastomosis. The existing backbone mechanics are not replaced with an
independent cord/vascular/soil simulation.

Network extraction uses a distinct sculpt-address namespace including the config
fingerprint. Incompatible topology changes cannot silently recover old sculpture;
preserve refuses loss and explicit discard remains available. The previous
source-owned material template is retained while its anatomical guide domain is
rebuilt from the new cords. Its circular proximity guides remain an appearance
approximation of the new noncircular cross sections.

## Resource review

The graph and source lookup tables are constructed per extraction, not per
rendered vertex/frame. Sampling reuses the existing field BVH and common lattice.
Noncircular section records exist only on network capsules; legacy capsules carry
an empty shared pointer. Conservative cross-section envelopes enter spatial bounds.
No negative-volume wound pass runs on covered organs. Explicit inspection can
construct the graph/field without meshing and without changing the scene.

Budgets are 8192 nodes / 16384 edges, combined 262144 capsules and the existing sparse
lattice/macro-surface/whole-plant limits. Wavelength must be compatible with the
extraction cell. Small terminal features still depend on spatial resolution.
No quotas were raised; no scene FPS, global manifold guarantee or complete
biological plausibility is inferred.

## Local authoring

```sh
cargo run --release --example author_cable_network -- --structure --graph
cargo run --release --example author_cable_network -- --structure
cargo run --release --example author_cable_network
```

The editable recipe is `examples/cable-network.recipe.json`; input is the earlier
local ancestral source. Artifacts are `artifacts/cable-network`, with a separate
structural study under `structure`. Structural captures omit material/foliage to
expose geometry; they do not substitute for reviewing the complete tree.

The shared bridge `examples/support/botany_render_bridge.rs` exports unchanged
native triangles and fixed-field chart data. `render_ancestral_roots.py
--directory artifacts/cable-network` can present that asset in Cycles. It does
not alter the source geometry and does not demonstrate Ignis lighting parity.
No new automated test, expected-result script or acceptance harness was added.

## Current local result

The 180-year ancestral source retained all 49,354 organs, including 46,848 leaves
and 84 root axes. The full generated tree contains 2,630,006 vertices and 5,063,171
triangles. The separate 117-organ structural study contains 378,627 vertices and
757,356 triangles. It is only a geometry inspection asset, not a replacement
for the complete source.

The derived graph has 812 nodes, 812 edges, 21 split nodes and 48 merge nodes,
with seven independent reconnections and seven logical route components. Positive
skin unions can join contacts beyond those explicit graph connections. Four
candidate centers sampled positive signed-field space; this remains a local
observation, not proof of seven visible holes or global manifold topology.

Native MCP authoring on the structural study completed inspect, preview, cancel,
apply, scene/source save, and reopening. An 80-year preview initially exceeded the
sparse-lattice budget because its cell size incorrectly followed radial age
(0.1991 m). After separating metric authoring scale from age, that preview and
cancellation completed, and the saved 180-year source reopened. These operations
used explicit discard on a study with no manual sculpt points. Preservation of
an actual hand-sculpted network across edits is not visually verified.

Release compilation and targeted Clippy passed (the existing let-and-return and
collapsible-if lint exceptions were retained). No automated test battery ran.
The current executable is `target/release/ignis`; the existing human app session
was not replaced or closed. The matching build recorded by MCP is
`34d1d4e395bf143a`.

`artifacts/cable-network/review.html` contains the complete tree, neutral native
views, an 80-year structural view, and the previous render for comparison.
The Cycles/Metal presentation uses unchanged native triangles, 512 adaptive
samples, 4096×2730 for the whole tree and 3000×2000 for the roots. Offline render
times were approximately 96 and 83 seconds on the M4 Pro GPU. No runtime lighting
parity or scene performance was measured. Regular routing and visible faceting
remain artistic refinement points; human visual acceptance is pending.
