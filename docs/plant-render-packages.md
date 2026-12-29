# Automatic botanical render packages

EAF-237. Botany builds plant-specific representations; Horizon selects them by
projected screen diameter. The source, living organ graph and collision geometry
remain authoritative. No image generation service or lit photograph is used.

## Automatic authoring and delivery

Every native botanical publication prepares or reuses an `IGPLANT3` package:

- Full source, then the native semantic geometric LOD (wood and leaves).
- Canopy cards derived from leaf/parent-organ ownership and spatial groups.
- 24 unlit PBR captures: eight azimuths at three elevations, with reconstructed
  depth meshes (128 triangles per view) and source-derived vertex normals.
- Camera-facing billboards (two triangles), using the matching captured view.

Captures retain base color, roughness, opacity, metalness, emission, transmission
and occlusion through the native fixed-surface material path. They are shaded by
current scene lighting. Impostor depth and normals are approximate: this is not
per-pixel depth ray marching or a certified image-equivalent simplifier.

Cards and whole-object images each share one atlas across all instances. Card
atlases are bounded to 512 pixels per side by merging spatial cells; whole-object
views share a 512-pixel atlas with 64-pixel captures and gutters. Surface colors
are extended through transparent capture pixels without expanding their alpha;
whole-object mip colors are filtered by alpha coverage. Masked mip coverage and
view switching remain approximations and require artistic review per plant.

Stable authoring cache: `artifacts/plant-render/PREFIX.ignis-plant-render`.
Botany Save writes `SOURCE.ignis-botany.ignis-plant-render`. Scene Save writes
`SCENE.scene.json.plant-render/PREFIX.ignis-plant-render`; carry that folder with
the scene. Scene/project/tab loading restores valid companions without rebuilding
representations. Missing/stale companions retain source rendering. CBOR metadata
and native PNG-packed material payloads have a checksum and a bounded byte size.

`export_web_meshes` generates the package automatically. Catalog ZIP packaging
includes the source companion and scene companion folder. Browser preview and
GLB consumers do not execute the Ignis representation selector.

For an embedded game that constructs `Engine` directly, read the packaged bytes
and call `Engine::install_plant_render_package(&bytes)` after loading its meshes.
The engine validates identity and materials before installing the package. This
avoids coupling a renderer to filesystem paths or a particular species.

## Horizon selection

The selector uses the on-axis angular diameter of a bounding sphere at the
eye's radial distance. Vertical FOV, physical viewport height and atmospheric
contrast affect the result. Panning in place does not promote a tree at the edge
of the screen. The view cone can skip geometry outside the picture when the
image already covers its entire shadow.

For complete trees with instanced foliage, clustered wood and a compatible
image atlas, both representations share a continuous transition. The upper end
is twice the baked frame resolution through 1080 px of viewport height.
Between 1080 and 1440 px the band keeps its angular size at constant FOV.
Above 1440 px magnification stays capped at 8/3. A separate limit near the
crown keeps the eye out of the image. The lower end is 66% of that diameter.
A cubic smoothstep assigns the geometry share between these limits. A 256 px
frame normally blends over 338–512 effective pixels at 1080p and 451–683 at
1440p. Walking back through the band follows the
same curve. No extra levels are baked. A fixed mask assigns each pixel to one
side of the transition. Each two-by-two pixel block has one sample per coverage
quartile, in an independently scrambled order. This breaks up repeated diagonal
bands while keeping locally balanced coverage at every transition weight.
Gaps where the silhouettes differ can still show stippling. The shadow pass
uses the same principle in light space and transitions to the image between
two and three and a half bounding radii, or earlier when camera geometry is
already fading.

The discrete selector retains a ten-percent hysteresis band. Forced previews,
partial plants and packages missing the required GPU paths stay discrete.
Plant parts retain their grouping across planet rebases when every group is
complete and the identities, draw mapping and joint placement still agree.
The selector reads current transforms every frame.

The continuous path shares the stem and limb frequencies. An image derives
its branch reach from the RMS horizontal distance of leaf placements from the
stem, independent of card padding or depth bias. Wind changes the amplitude
of fine motion without rescaling elapsed time. Individual flutter fades from
18 to 65 metres, branch ripples from 30 to 115 metres. Coherent sway remains.

Source geometry/material hashes and recipe hashes invalidate changed growth,
pruning and materials. Authoring publication rebuilds the package. Manual mesh
or material edits fall back until republished/prepared. Source instance tints and
partial plants prevent whole-object image substitution; semantic geometry/cards
remain eligible. Selection in the editor shows full geometry.

Static plants can be selected alongside unrelated animated actors, particles,
wind-deformed geometry and avatars. Deformed plant parts keep their original draw
path. There is no baked wind animation in the impostor. Legacy material patterns,
transparent/unique-per-instance materials, rigs or mixed cast/receive policies
currently retain semantic representations instead of a whole-object atlas, with
an explicit warning in package inspection.

## Controls and evidence

The Vegetation panel exposes the automatic package, five preview modes, pixel
thresholds and preparation. The matching `Botany` MCP operations are
`inspect_representations`, `prepare_representations`, `preview_representation`
and `set_representation_policy`. A null preview level restores automatic choice.
Renderer inspection exposes `plant_representations` counts, source/selected
triangle totals and selector CPU time, plus existing texture/instancing counters.

No new automated tests, cases, harnesses or regression scripts were introduced.
Validation uses release compilation and direct native MCP authoring/captures.
Native evidence is kept at `artifacts/plant-render-review/`.

## Scope of performance claims

Packages are prepared outside the render loop. Repeated instances share geometry
and atlases, catalogs are cached and warm instance storage is reused. The full
CPU source remains resident for editing/living behavior/physics; this increment
is not disk streaming, eviction, or an automatic physics simulation LOD. The
resident render catalog can include full and derived geometry. Scene JSON still
contains the full mesh. Cold source loading is not magically eliminated.

In the renderer report, `transitioning` is a subset of `near`. The
`shadow_only` count tracks geometry submissions skipped outside the view.
Atlas submissions may include both overlapping trees and shadow-only images.
For depth-writing plant images, the camera draws nearby geometry and surface
fields first, then the images in broad distance bands, nearest first. This
preserves authoring order within a band. Equal-depth fragments in different
bands or draw groups can resolve in a different order. Blended surfaces keep
their own order.

The plant image and field sheet fragment shaders use the default diffuse
material with optional transmission. They share the ordinary lighting path
and skip unused material features. If either path gains additional material
properties, update its shader specialization too. Each lit blade reuses
the filtered sun visibility for both diffuse light and transmission.

Native window presentation includes simulation and scheduling. Repeated
offscreen captures measure a fixed view with GPU completion waits.

## Native inspection, 8 November 2026

The existing pingo-de-ouro shrub compiled from 148,356 source triangles to
38,198 semantic triangles, 5,516 card-stage triangles, 128 depth-mesh triangles
and two billboard triangles. Its 24 views and card atlas used 33,554,400 bytes
of CPU material samples and 11,184,816 bytes of native GPU textures shared across
1,000 plants. The assembled field selected 65 semantic plants, 503 card plants
and 432 impostors: 5,312,714 candidate triangles versus 148,356,000 source
triangles, before camera/occlusion culling. This measures representations, not
final visible triangle count or gameplay FPS.

The existing Birch source compiled 721,264 triangles to 147,128 semantic,
4,190 card-stage, 128 impostor and two billboard triangles, with 24 views.
Loading its original wood/leaf materials invalidated the earlier white package;
inspection returned `ready:false`/`full_source`, and preparation rebuilt the
colored package without warnings. This is cache-invalidation evidence, not a
new artistic approval of the tree.

The field's saved companion reopened with `plant_packages:1`. Source Save/Load
carried the companion as well. Captures at different projected sizes exercised
the automatic semantic/card/impostor path; forced previews inspect all levels.
Cold profiled GPU frames varied substantially during concurrent builds and
pipeline warm-up, so their timestamp totals must not be quoted as an FPS gain.
See the native reports for individual captures and the final warmed comparison.

Final native inspection also kept all 1,000 plants optimized beside an unrelated
skinned/animated mesh at ticks 0 and 60; the red marker visibly moved upward in
the captures. Automatic selection at 600 m chose the two-triangle billboard.
The last full-source GPU timestamp total was 65.547 ms; the last two automatic
frames were 34.359 and 34.613 ms. Selector CPU time settled around 0.71 ms.
These are sparse offscreen samples, with no statistical performance certificate
or gameplay-FPS conversion. Full-source cold/warm-up frames were 217 and 272 ms.

A new checkout-wide shader revision triggered long Metal pipeline compilation:
the first capture transport hit its 120-second limit. A process sample showed
`newRenderPipelineStateWithDescriptor` waiting on the Metal compiler. The next
interactive request allowed the driver to finish, after which the native
captures above completed. Pipeline cold-start cost is separate from package
loading and steady rendering; this change does not solve shader prewarming.
