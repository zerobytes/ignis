# Horizon LOD: catalog birch review

On November 5, 2026, the user requested a visual review of Horizon-generated
LODs for a birch from the catalog. The selected asset was
`ignis.mesh.tree.birch-0` version1.0.0, Golden birch — Golden spire.
The existing full native scene is `artifacts/genshin-birch/birch_0.scene.json`.

Direct use of the current application through MCP returned an empty result from
`compile_mesh_lods`: `compiled.assets=[]`, `output_written=false`.
Enabling `set_mesh_lod_settings` did not select a reduced representation,
both in the authored camera and with the camera approximately101m from the
look-at point. The tree remains721,264triangles:218,992wood +502,272foliage.
The ground contributes2triangles, making the capture counter721,266.

Both native tree materials contain procedural programs. The IGL1 compiler
excludes these materials and each tree asset also exceeds its32,768-face budget.
The separate IGPRX1 mesh-proxy and IGOIM1 object-atlas prototypes likewise exclude
procedural materials in their eligibility functions. Their source eligibility
was inspected; only IGL1 was invoked here. This is a current support gap, not
visual acceptance or a demonstration of useful tree LODs. The existing reduced
catalog web preview is not a Horizon-generated LOD and was not substituted.

The requested side-by-side review is in
`artifacts/horizon-birch-lods/index.html`, with original, LOD-enabled and distant
native captures. `inspection.json` records the compilation result, capture
adapter/selection counters, cameras and binary/source-scene SHA256 provenance.
The catalog source, materials, existing scenes and other windows were preserved.
No renderer changes, new tests, automated suites, verification harnesses or
builds were made. The MCP application was closed after the captures; the visual
review is an independent browser page.

Future support needs to retain the original material domain and procedural
appearance while reducing geometry, and support the asset size or compile by
regions. Do not remove catalog materials or bypass eligibility silently in order
to label an image as a generated production LOD.

## Target clarified by the user

The native Ignis plant generator is developing authored/generated LODs in a
parallel effort. Horizon must consume those representations when available;
this review does not duplicate or modify that generator work. The catalog birch
remains the specimen for the generic mesh path, which must also serve objects
without botanical source semantics.

The requested distant target is at least100x fewer triangles than the complete
721,264-triangle tree: at most7,212triangles across wood and foliage combined.
More aggressive levels may be investigated beyond that (a1000x target would
mean at most721triangles), but these numbers are targets, not generated results.
The ground is excluded from the tree count. Camera and shadow representations
must be counted separately so retaining the expensive source for shadows does
not masquerade as an equivalent total-work reduction.

Near views retain resolved detail. Intermediate and distant choices must follow
physical pixel projection and visual contribution, not a universal fixed metre
cutoff or a forced100x reduction at every distance. The comparison must retain
silhouette, crown volume, visible gaps, material appearance and coherent changes
under camera/light motion. Triangle counts alone do not establish visual
acceptance or an FPS gain.

Keeping every original leaf as an independent mandatory component imposes a
geometric floor. The distant path therefore needs aggregate coverage/apparent
surface regions; adding more subdivisions of the same per-leaf reducer cannot
by itself deliver the requested reduction while preserving the whole canopy.
Compile reusable data before gameplay, retain source/editing/physics, and avoid
rules based on species, asset name or access to the botanical recipe. Both
native generator LODs and generic compiled LODs should feed the same runtime
selection contract. No100x level has been delivered by this clarification.

## First functional generic fallback (November 5)

**Acceptance update:** the subsequent dense-forest close-view trial was rejected
for appearance and a reported machine freeze. The counts below remain geometry
measurements, not a visual/performance pass. See `horizon-birch-world.md`,
"Dense-scene incident", before reusing the large fixture.

The earlier empty result above is retained as the baseline. The application now
supports additive **IGL2** packages through the existing `CompileMeshLods`,
`LoadMeshLods`, `SetMeshLodSettings` and `InspectMeshLods` workflow. The native
menu Exibir > LOD compilado uses the same operations. `PreviewMeshLod {level}`
adds explicit authoring previews (0,1,2; null returns to automatic selection).
A preview changes the session, not the scene, package, replay or physics.

The generic compiler consumes mesh geometry and materials, without botanical
organs, recipes, species or asset-name rules. Numerous small disconnected
components are grouped spatially and rasterized into three oriented cutout cards
per cluster. Deterministic varied orientations avoid the horizontal layers of
the first aligned-plane draft. Build-time sampling retains source material
coordinates, albedo, coverage, roughness, metalness, indirect occlusion, emission
and thin-surface transmission. It does not bake the sun or shadows. Large
connected surfaces use reduced source vertices, original material coordinates
and transported source normals. This is an **approximate appearance LOD**;
it does not inherit IGL1's surface/normal correspondence claim.

Native MCP compilation and the same-camera previews produced:

| Tree representation | Wood triangles | Crown triangles | Total | Reduction |
|---|---:|---:|---:|---:|
| Original |218,992|502,272|721,264|1x|
| Level1 |6,265|3,936|10,201|70.7x|
| Level2 |2,554|1,344|3,898|185.0x|
| Level3 |919|300|1,219|591.7x|

The crown has656/224/50clusters, respectively. At approximately101m in an800x880
capture, automatic physical-pixel selection chose Level2; another camera/light
pose also selected Level2. These are fixture results, not fixed global distance
cutoffs. Full-size authoring previews deliberately expose the lost fine detail:
Level2/3 must not be described as visually equivalent close to the tree.
The source silhouette and crown structure remain recognizable at the intended
small projected size; artistic acceptance and temporal transition quality remain
separate. There is currently a discrete tier switch, not a crossfade.

The first compilation took approximately782ms and wrote41,895,003bytes (about
40MiB). The binary has a typed CBOR metadata/geometry envelope, SHA256 seals and
packed12-byte material samples; no JSON or regeneration is performed per frame.
Original IGL1 packages remain readable and retain their encoding. Source hashes,
source triangle counts, conservative bounds, indices, finite attributes, normals,
material data and package lengths are checked before publication. Unsupported
sources retain their original geometry; failed preparation preserves the prior
session/file. Neither a checksum nor a valid package certifies image error.

Runtime caches the catalog and representations. In this one-object review,
subsequent selection preparation was approximately0.006–0.026ms; first preparation
was61.7ms, including source binding/catalog setup. These are not full-frame GPU
times or FPS. The current native fixed-material GPU representation expands the
packed samples: material buffers were about68MiB for Level1/2 and20MiB for Level3,
versus8MiB for the source. These are material-buffer figures, not total memory.
The maps and first-load/switch cost still need optimization before broad rollout.

### Ownership and supported boundaries

Existing IGL1/IGL2 representations loaded into the session are reused when
compiling missing fallbacks. Native generators/import adapters can explicitly
register source ownership with `mesh_lods::Document::register_external(&Asset)`
and remove it with `unregister_external(id)`. Registration uses source ID+hash;
these external assets are skipped by both the fallback compiler and selector.
The provider owns persistence/restoring its registration. The native plant package interface now exposes source ownership IDs read-only.
The shared Compile/LoadMeshLods service registers matching native packages
automatically, including packages deliberately disabled by their owner, and clears
stale native registrations. No botanical generation algorithm is changed. Other
import adapters can use the same registration hook. Already-selected runtime tiers also
retain priority because the generic packet cannot match/replace their altered
asset identity or geometry.

This first path is for compatible static, smooth meshes with constant or native
procedural/fixed materials. Rigs, clips, view-dependent parallax, unsupported
legacy detail/patterns, transparent blend/glass and incompatible deformation
retain source. Planetary, selected/edited, particle/animated-tail and wind frames
use conservative fallback. The original physics and source catalog remain
resident. Automatic detection of arbitrary external file-format LOD conventions,
streaming, alpha-to-coverage/TAA, certified visibility error and60FPS are not
implemented by this unit. Camera-selected LOD geometry is currently also used in
the shadow pass: shadow quality is approximate, not a separate guaranteed bound.

### Review

`artifacts/horizon-birch-lods/index.html` contains the native source, all enlarged
previews and actual-distance views; `appearance.json` records capture cameras,
selection counters and the executable/source-scene hashes. `compiled.json`
records the build-time result. The catalog source and original materials were
not reauthored. Reopen the native authoring view with:

```sh
python3 scripts/open_horizon_birch.py
# Optional: start at a chosen distance or in an explicit enlarged tier preview.
python3 scripts/open_horizon_birch.py --distance 160
python3 scripts/open_horizon_birch.py --preview 1
```

Compilation/static analysis and direct application/MCP inspection are used for
this increment. No new tests, suites, test cases or verification harnesses were
created or run. EAF-215 remains InProgress pending human visual acceptance,
transition/memory refinements and representative performance evidence.
