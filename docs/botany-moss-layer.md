# Independent moss layer

The current authoring contract is a separate coating above intact bark, with
noise-shaped patches, a five-to-ten-millimetre interior thickness, rounded edges
and its own reusable PBR texture. This replaces the legacy bark-tint/offset path
for this workflow. Legacy pigment, granules and tuft tools remain readable and
available; activating the independent layer explicitly clears legacy source moss
from the bark profile. It does not remove roots, branching or the source organism.

## Native authoring

`settings.moss_layer` is optional on any botanical recipe; it does not require an
anatomical bark material. The basic layer requires Recipe27 / Scene131; stochastic material placement requires Recipe28 / Scene132; intrinsic edge tint requires Recipe29 / Scene133 / replay143. Source
remains9. The Vegetation panel exposes **Camada independente de musgo** with
coverage, interior thickness, patch seed/scale/fragmentation, border width, texture
toggle, material seed/scale/height and bake resolution. UI and MCP share the same
preview/apply/cancel operations and preservation policy.

```json
{"kind":"set_moss_layer","prefix":"ancestral_study","settings":{"coverage":0.4,"thickness_m":0.0075},"preview":true,"policy":"preserve"}
{"kind":"inspect_moss_layer","prefix":"ancestral_study"}
{"kind":"cancel_preview"}
```

The settings object is a complete configuration with defaults, not a merge patch.
`examples/moss-layer.recipe.json` is a reusable starting point. Zero coverage
uses an invisible ownership placeholder; one covers all woody substrate. Disabling
the layer removes its owned asset/instance, including in preview. Bark and leaf
parts keep their original identities. Appearance-only edits reuse coating geometry.

## Geometry and percentage

The compiler derives a source-rest three-dimensional coherent warped-noise field
over woody triangles. Area-weighted threshold calibration uses the exact covered
fraction of each triangle's linearly interpolated scalar field. Coverage controls
the fraction of the triangulated bark substrate, rather than merely darkening a
material or increasing scatter density. It is an approximation to the continuous
noise between source samples, not a biological colonization simulation.

Conforming midpoint refinement resolves substrate faces too large for the patch
scale. Triangle polygons are clipped at the calibrated threshold and at several
border bands. Offset is constant in the patch interior and rounds down to zero at
the edge to meet the bark. Directions use angle-weighted normals of the actual
bark. Offset border polygons use projected ear clipping rather than assuming
that an offset polygon remains convex. Where smooth extrusion folds, the local
polygon uses its substrate face normal and small rounded bevel strips join the
resulting split normals. This repair affects only the derived coating. Sub-precision fragments are
omitted and unused derived vertices compacted. The five-to-ten-millimetre constraint applies to the
interior; border transitions are necessarily thinner. The layer follows support
normals; underlying bark vertices and its material are not displaced or recolored.
The coating is an attached surface, not an independent watertight rigid solid.

The derived part is named `<prefix>_moss_layer`. Its material coordinates retain
the unoffset support positions and its compact numeric frame bindings follow the
authoring deformation session. Growth, source regeneration and pruning derive the
coating from the resulting wood. Moss biomass, climate history, soil interaction
and gameplay collision are not added. Incompatible manual edits of the derived
coating are refused; configure its source instead.

See [intrinsic edge tint](botany-moss-edges.md) for the default40% rim shading, and [scene cost](moss-scene-cost.md) for measured rendering limits.

## Independent texture

The material generator adds a **Musgo florestal** preset and the periodic `moss`
field: overlapping, jittered, rotated fernlike shoots and small blades represented
in image channels, not mesh foliage. Multiple scales, pigment variation, roughness,
height and indirect occlusion form the material. It can be generated separately
through the existing material preset/generate/bake/save operations. It is a native
procedural approximation of the supplied references, not an imported photoscan or
a claim of equal scan quality.

The default coating uses rest-space triplanar projection to avoid bark UV seams,
with a shared baked material and mip chain. New moss uses a1m source tile,1024px bake and configurable [stochastic tiling](material-stochastic-tiling.md) to break repeated placement. Existing saved materials retain their settings until explicitly updated. Bark grain does not determine moss
color or detail. Texture disabled shows a neutral coating for geometric review.
The fine height map changes shading normals; the macroscopic thickness is actual
coating geometry. CPU explicit-normal triplanar sampling and native shading use
the same projection weights; a normal-free sample_rest query uses equal weights.

## Resource review and limits

The existing three-million-vertex/six-million-triangle source budget is preserved.
The optional derived coating has its own envelope of the same size; enabling it
can therefore add substantial geometry, plus one owned draw/material part. Fine
shoots are texture features and add no vertices. Refinement and clipping refuse
excess allocation atomically, without silently reducing requested coverage.

Generation computes normals/noise once per support point, uses numeric bindings
instead of duplicating organ strings, and shares material generation by recipe and
resolution. The small bounded cache does not hold its lock while baking. Texture
sampling uses the existing fixed mip path instead of evaluating foliage synthesis
for every fragment. Runtime frame performance remains a separate measurement.

Current botanical LODs approximate the underlying wood independently. Compiling
them with an independent coating is refused, retaining the matching full source,
until a coating-aware approximation exists. This avoids a floating layer around
a differently shaped distant trunk; it does not establish population-scale FPS.
Surface offsets can be refused on unsupported locally folded geometry. Global
self-intersection, solid fusion and physical moss tissue are not certified.

No automated tests or verification harnesses are added. Native source authoring,
untextured/texture-only/combined captures, integrity inspection and compilation
are distinct from final human artistic and runtime performance acceptance.

## Current native specimen

The full ancestral source was published with 40% requested coverage: inspection
measured 0.3999999268 of its 6502.652 square metres of bark. The derived layer has
1,747,950 vertices / 3,224,097 triangles; maximum stored offset is 7.5037 mm for a
7.5 mm setting (float-coordinate rounding). This is substantial optional geometry,
not a claim that the coating is free or ready for dense forests.

A palm source without an anatomical bark material also admitted the layer. Native
0% and 100% authoring measured exactly 0 and 1; the palm's woody geometry SHA-256
stayed identical before coating, at both endpoints and after disabling it. Preview
disable/cancel retained the committed layer; applying disable removed its owned
part. Texture-only updates reported `geometry_rebuilt:false,bark_changed:false`.
The full ancestral scene was saved and reopened with its separate configuration
and material retained.

Current local captures and inspection records are under `artifacts/moss-layer/`:
`clay-base.png`, `clay-edge.png`, `texture-plane.png`, `textured-edge.png`,
`textured-tree.png`, `observations.json`, `secondary-observations.json` and the one
current `current.scene.json` / `current.ignis-botany`. They are native renderer
captures. Final human appearance acceptance, coating-aware LOD and population FPS
remain pending; the synthesized material is not equal to the reference photoscan.
