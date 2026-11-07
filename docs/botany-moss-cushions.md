# Independent moss cushions

User request: keep the broad moss patches, add smaller rounded relief blobs at
roughly 10–20 cm spacing/size and increase maximum height to about 10 cm. No
micro leaves or disconnected clump objects are requested.

## Authoring contract

`settings.moss_layer.relief` is optional. Absence preserves the old constant-height
coating path and serialization. Enabling it supplies:

```json
{
  "thickness_m": 0.1,
  "relief": {"scale_m": 0.17, "strength": 0.8, "mesh_edge_m": 0.075,
             "size_variation": 0.35, "height_variation": 0.25, "fullness": 1.1}
}
```

Patch coverage, patch size/fragmentation, edge roll-off and independent material
stay separate. `thickness_m` becomes the peak interior offset. Strength 0.8 gives
a theoretical interior offset range of 2–10 cm. Rounded outer borders still fall
to the bark. Scale is a mean procedural wavelength, not a guaranteed diameter or
an exact distribution of separately segmented objects.

A source-local field of noise-warped, jittered Gaussian cushions modulates the
coating height. Sizes, centres, anisotropy and peak heights vary independently;
a power union blends their overlaps. Compact smooth support avoids cell-boundary
popping without the periodic rows of the first trigonometric prototype. It is continuous across organ and triangle boundaries and
uses the layer seed, not world placement or camera. The output is one connected
coating over each clipped patch; the relief does not cut new holes in it.

The existing patch mask is clipped first. Only that derived coating is refined
to the authored maximum substrate-edge length; the bark and uncovered areas are
not refined or displaced. Conforming edge splits retain shared edges, material
coordinates, intrinsic border weights and organ bindings. The field is evaluated
once in the native baker. The runtime receives ordinary mesh geometry, normals
and the existing independent material, without frame-by-frame relief generation.

Intrinsic edge darkening follows the large patch boundary, not the internal blob
valleys. Texture sampling remains in the substrate's rest coordinates. Growth or
editing rebakes the coating through the existing source-owned route; this is not
a new biological moss-growth or general physical collision model.

## Construction/check list before generation

- M1: optional source-owned relief settings and field, exposed in Vegetation and
  the typed Botany command. Not yet visually inspected.
- M2: conforming geometric refinement/displacement only on the clipped coating,
  preserving its underlying bark, rest texture coordinates and edge weights.
  Not yet inspected on the large native tree.
- M3: ancestral profiles retain broad 2.4 m patches, coverage 0.3, fragmentation
  0.45 and edge darkening 0.4, and request 0.15 m relief / 0.1 m peak height.
  The three current colored individuals will be regenerated and inspected from
  the existing fixed full and close cameras.

## Compatibility and resource bounds

Recipe32 / Scene136 / replay146 introduce the optional geometric relief. Source9
and protocol5 remain unchanged. A recipe containing relief refuses an older
recipe/scene envelope. Old recipes without relief remain readable and keep the
old derived geometry path. Existing cached sources are not silently converted.

Real 15 cm relief over thousands of square metres requires mesh samples. Native
base-bake and separate derived-coating allocation budgets are each extended to
6M vertices / 12M triangles (their combined published count can exceed one
allocation budget), while
source bounds stay 131,072 organs / 192 MiB. Admission still fails explicitly
when a requested density cannot fit; no hidden reduction in detail or fallback
back to a flat coat is used. Physics, network and replay payload budgets are
separate and are not increased. No universal FPS or physical-adoption guarantee
is made by these authoring budgets.

No new automated tests, cases, harness or verifier is introduced or run. Release
compilation, Clippy and direct native authoring/capture/inspection are used.

## User correction: remove the grid and make fuller blobs

The first three-wave prototype was rejected: the supplied close screenshot
`codex-clipboard-af87e7a6-5fc4-43bc-97d2-20979c841f3e.png` shows regular cushion
rows. M4 replaces this with jittered centres in a coherent 3D noise-warped domain,
variable radii/ellipticity/heights and overlapping rounded kernels. M5 exposes
size variation, height variation and fullness alongside the mean scale.
These are not visually checked at this pre-authoring checkpoint.

Current profile request is mean scale 0.17 m, size variation 0.35, height
variation 0.25, fullness 1.1 and maximum offset 0.1 m. Large-patch coverage and
texture remain independent. The coating mesh edge request changes from 0.05 to
0.075 m: the first setting generated over 10 million coating triangles per large
tree. This is an explicit editable authoring setting, not automatic loss of
requested detail. Final close captures must be inspected for angular/undersampled
blobs before retaining it. Kernel support ends smoothly at one field unit; all
nonzero neighbours are included by the fixed stencil even when its cell changes.

## Retained native result

M1–M5 are implemented and inspected in native captures. The periodic three-wave
prototype was replaced by compact, independently jittered Gaussian cushions in a
coherent noise-warped domain. The mean scale, radius variation, peak-height
variation, fullness and coating mesh resolution are editable in Vegetation and
the typed Botany API. Relief creation stays in the offline/native bake, not the
frame shader. Geometry/material ownership stays separate from bark.

| Seed | Coating vertices | Coating triangles | Combined tree triangles | Maximum offset |
| --- | --- | --- | --- | --- |
| 43 | 2,551,623 | 5,021,926 | 9,332,578 | 0.100000 m |
| 44 | 2,820,770 | 5,554,164 | 9,111,800 | 0.100001 m |
| 45 | 1,890,581 | 3,722,542 | 6,872,966 | 0.100001 m |

Measured full-interior offsets are approximately 0.02–0.10 m; border vertices
still taper down to bark. Measured covered fractions remain about 0.30. Wine
bark area is 9,178.480094489236 m², matching its pre-relief native inspection.
Intrinsic edge multiplier remains 0.6. Full results are in
`artifacts/species/crown-review/moss-cushions-results.json`. The new close
`wine-moss-detail.png` was framed by a native mesh hit on the coating, then moving
along that unobstructed viewing ray to 2.6 m. The hit, camera and close shadow
settings are recorded in `wine-views.json`; this is not manual sculpting.

The close and contextual `wine-moss.png` captures were opened. The retained close
has rounded merged cushions of differing widths/heights without the previous
regular rows. Coarse mesh facets can still be visible at extreme proximity; mesh
edge size is an explicit quality/cost control. The 0.075 m profile reduces total
blue-tree triangles from the 0.05 m prototype's 14,665,106 to 9,332,578 (about
36%). These remain heavy hero meshes. No runtime FPS, forest-scale performance,
full physical adoption or exact natural-specimen equivalence is inferred.

A direct native load/rebake of the earlier Recipe31 wine source without relief
retained its 2,365,878 vertices and 4,424,175 triangles. Its inspection and captures
are stored under `artifacts/species/crown-review/moss-before*`. This is a concrete
legacy-source observation, not a cross-platform pixel-equality proof. Existing
white baseline individuals remain unchanged in the five-tree scene.

Final release compilation completed in 3m06s; Clippy library/binary completed
with five existing suggestions and no errors. No automated tests, cases or
harness were created/run. The current release remains at the canonical target
used by `/Applications/Ignis.app`. Scene/source files replaced their current
paths. The final navigable preview replaces the earlier trigonometric preview;
no public push, upload or catalog publication was performed.
