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
