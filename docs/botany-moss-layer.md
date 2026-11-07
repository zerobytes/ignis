# Independent moss layer

The current authoring contract is a separate coating above intact bark, with
noise-shaped patches, configurable interior thickness, rounded edges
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
omitted and unused derived vertices compacted. The default interior thickness is
7.5 mm; numeric authoring now also accepts thicker cushions, such as 35 mm. The
minimum remains 5 mm, and the finite scale envelope is 10,000 m, matching other
source scales rather than imposing a 10 mm artistic ceiling. Existing saved
values and the serialized data shape are unchanged. Border transitions are
necessarily thinner. The layer follows support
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

## Larger cushions comparison (EAF-234)

`python3 scripts/author_moss_comparison.py` retains the original ancestral tree
and authors a second individual 85 m beside it. The ancestral grammar uses seed
58392, retaining the 20 major scaffold curves and regenerating 49,250 fine branch
and leaf curves. Age remains 180 years; radius, root configuration, bark and leaf
materials retain the mature source settings. The cable-network seed also varies.
The authored input files in `artifacts/moss-layer/` are never overwritten.

| Parameter | Original | Companion |
|---|---:|---:|
| Interior thickness |7.5 mm|35 mm|
| Requested coverage |30%|30%|
| Patch scale |0.8 m|2.4 m|
| Fragmentation |0.8|0.45|
| Rounded edge width |25 mm|87.5 mm|
| Edge darkening |40%|40%|

Native authoring measured coverage 0.29999995 / 0.29999987 and maximum offsets
7.5034 / 35.0028 mm (float-coordinate rounding). Coating geometry changes from
1,492,322 vertices / 2,735,582 triangles to 453,562 vertices / 855,523 triangles:
larger, less fragmented patches require fewer border fragments in this source.
That geometry reduction is not a measured FPS guarantee for two complete trees.
Fine moss detail remains the same independent, fixed PBR texture; no miniature
leaf geometry or additional live shader noise is introduced.

The stable scene, native source, settings, observations and captures are in
`artifacts/moss-comparison/`. The neutral ground and directional shadow coverage
expand to present both trees; light/material values otherwise remain unchanged.
Open the navigable comparison with:

```sh
python3 scripts/open_plant_inspection.py --scene artifacts/moss-comparison/current.scene.json --eye 42.5 45 155 --target 42.5 14 0 --fov 50
```

The wider thickness control is numeric in Vegetation and uses the same backend
validation as MCP. Existing source values and geometry remain unchanged until an
explicit source operation is requested. Release compilation, native authoring and
captured appearance are separate from human acceptance of this companion.
The two-tree native window was opened with flight/WASD active and visually
inspected. Its title showed roughly 14–16 FPS in the wide view, rather than the
roughly 40 FPS the user reported for one tree. This is a brief UI observation,
not a controlled comparison of identical views or a claim of population readiness.
