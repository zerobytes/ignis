# Legacy source-owned procedural moss

For the current separate coating above intact bark with its own material and
area coverage control, use [Independent moss layer](botany-moss-layer.md).
The tools below remain available for existing sources.

Optional rounded pigment/height detail and its independent controls are documented
in [botany-moss-granules.md](botany-moss-granules.md). This preserves the coating
and optional real tuft geometry described below and in `botany-moss-tufts.md`.

Moss is a separate optional coating in `botany::surface::Profile.moss`. The bark
recipe remains the substrate. One seeded, warped 3D field in plant rest space
controls the coating mask, geometric relief, color, roughness and microrelief.
It does not depend on bark UV islands or paint moss into a repeated bark tile.
The generator knows source positions and surface normals; no AI texture-painting
backend is used by this feature.

## Control and meaning

- `coverage` is a monotonic 0..1 density control. Zero contributes no moss; one
  covers the entire woody surface. Intermediate values are not exact area
  percentages. The same patches expand as density increases with the seed fixed.
- `patch_size_m`, `fragmentation`, `edge_softness` and `seed` control patch scale,
  irregular boundaries and placement.
- `thickness_m` controls geometric noise relief. `relief_scale_m` controls its
  tuft scale. This is generated vertex geometry and affects silhouette/shadows,
  subject to source resolution and integrity admission.
- `micro_scale_m` and `micro_height_m` control fine material relief, filtered at
  subpixel scales. `leaflet_contrast` optionally adds pigmented microleaf motifs
  at the same scale; zero preserves the original pigment field. `dark`, `light` and `roughness` control the moss surface.
  RGB values are linear multipliers using the existing wood instance tint.

The patch field uses coherent 3D value noise with a domain warp. A smooth score
is compared with a threshold moving from above its maximum at zero coverage to
below its minimum at full coverage. Explicit endpoints bypass patch sampling.
The geometric offset is

`mask(p) * thickness_m * (0.3 + 0.7 * tuft_noise(p))`.

The same mask mixes moss pigment/roughness and replaces the covered bark's bump,
metal/emission response and authored indirect occlusion. Fine moss height is
combined in metres, then normalized using a derived carrier depth. The original
bark height stays in the source recipe; an otherwise smooth bark material can
still receive moss microrelief.

## Native editing

The Vegetation surface section contains **Musgo procedural**. Enable the coating,
choose coverage in percent and edit its seed/scales/relief/colors. Existing surface
preview/apply/cancel buttons publish the same configuration as MCP. Source-owned
bark appearance must be configured first; this increment does not silently
replace an unrelated legacy material or add an imported-mesh adapter.

```json
{"kind":"set_moss","prefix":"ancestral_study","settings":{"coverage":0.45,"thickness_m":0.0025},"preview":true,"policy":"preserve"}
{"kind":"inspect_moss","prefix":"ancestral_study"}
{"kind":"cancel_preview"}
```

`set_moss` forwards to the shared `set_surface` transaction. The settings object
is a complete configuration with defaults for omitted fields, not a merge patch.
Inspection reads an active preview when present. It reports sampled rest-area
coverage and actual rest-to-vertex offset, not merely the requested slider value.

Coverage, placement and geometric-relief changes rebuild source geometry using
normal source-preservation rules. Pigment, roughness and microrelief-only changes
use the existing material-only path. Independent material edits are guarded before
geometry regeneration too. Removing the layer regenerates the uncoated source.

## Geometry and integrity

Wood vertices move along common outward directions for coincident rest positions.
Where the generator has an implicit wood skin, its analytic field normals take
priority over triangle averages: tiny extraction slivers can otherwise turn a
smooth normal offset into a folded face. Other woody surfaces use mesh normals.
No automatic tessellation is introduced and geometry budgets are unchanged.

Every candidate checks finite bounds and triangle orientation/collapse before
publication. Unsupported relief is refused, not silently reduced. A prior 25 mm
attempt on the ancestral source was refused for local inversions. The source
contains delicate junctions; nominal layer height is not a universal promise
that every mesh can support that offset. Fine shaded relief is separate from
resolved geometric detail. Local admission does not certify absence of global
self-intersection or a physically accurate moss tissue.

The uncoated rest coordinates stay attached to the displaced vertices, so the
native material evaluates the same field as the geometry. Organ/vertex addresses
are retained and compiled local rest positions reflect the new geometry. New
coating mass, constitutive mechanics, soil/contact ecology and biological
colonization histories are not implemented.

## Persistence, resources and presentation

Base moss requires Recipe23 / Scene127. Optional microleaf pigment requires
Recipe24 / Scene128 (current replay138); Source remains9. Omission preserves
the previous path. The derived anatomical domain carries the moss configuration
and five additional vec4 words (80 bytes). No new vertex stride, draw call or
external dependency is required by the native renderer. The fixed 2D bark field
and its mip chain remain shared; moss itself is evaluated in 3D at shading time.

Geometry work is cold source regeneration: bounded normal/position buffers, a
coincident-position map and source-normal queries. Nothing is displaced or baked
inside the UI draw callback. Shading adds bounded noise work, including neighboring
height samples; this is not a runtime-FPS or population-budget certification.
Inspection intentionally traverses wood vertices/triangles only when requested.

Generic material displacement refuses an active source-owned moss layer, avoiding
a second bake of the coating through the wrong source path. Save/load uses the
normal botanical and material formats with the new admission versions.

`examples/ancestral-moss.surface.json` uses clean grey bark without embedded green
paint. `scripts/author_ancestral_surface.py` accepts `--moss-coverage 0..1` and saves
the source, scene and reusable derived material. The render bridge exports actual
native geometry and native moss fields at vertices. Cycles interpolates those
fields, while Ignis evaluates them per pixel; presentation is an approximation,
not a cross-renderer pixel-parity claim. The separate tiled PNG maps describe the
bark substrate; they do not flatten this 3D moss field into a global UV texture.

No new automated tests, cases or verification harnesses were added. Compilation,
direct MCP authoring and image inspection are separate from human artistic
acceptance. Distribution is currently authored noise, not inferred humidity,
sun exposure or autonomous moss growth. Future environmental inputs can drive
these parameters without replacing the coating representation.

## Current authored example and observations

`artifacts/moss-coating/review.html` compares native captures with the same camera
and seed, using `examples/ancestral-moss.surface.json` and a bark substrate without
embedded green paint. The 180-year authored ancestral tree keeps its 2,630,006
vertices / 5,063,171 triangles; 756,086 vertices belong to wood. No geometry was
added to increase the measured detail.

Direct MCP inspection on build `85894044aaa2daf1` reported:

| Requested density | Sampled coated rest-area fraction | Maximum vertex offset |
| --- | --- | --- |
| 0 | 0 | 0 m |
| 0.45 | 0.4177369610 | 0.0024585759 m |
| 1 | 1 | 0.0024585759 m |

All states use a nominal 2.5 mm coating. Both endpoints were accepted by the
geometry guard. The sampled woody rest area is 6502.65198 m². Save/reopen retained
the partial settings and inspection values. A microrelief-only change returned
`geometry_rebuilt: false` and took 0.271 s in this authoring session. Shape-changing
none/full previews took 63.55 / 65.96 s including source-preservation work; these
are cold authoring operations, not frame timings or a gameplay growth budget.
A loaded fixed bark field is reused when the coating changes.

Release compilation succeeded. Clippy completed with five existing style warnings
in radius-profile validation/UI, planetary grass and surface-field bounds;
`-D warnings` therefore remains blocked by those unrelated warnings. No new tests
or verification harnesses were created. Native 0/partial/full images were inspected.
The native export and Blender 5.0.1 build/preview path also completed with the same
geometry and interpolated coating attributes. No cross-renderer parity or new
high-quality offline render is claimed by that preview.

Visual acceptance remains pending. Large chart transitions and contour-like bark
patterns are still visible in the substrate; the independent 3D moss layer does
not fix them. Humidity, surface exposure, aging/colonization history and added
moss mass remain future work rather than hidden assumptions of this coating.

## Dark moss and microleaf pigment

The current example uses dark/light linear multipliers `[.018,.045,.009]` and
`[.11,.23,.035]`, a 3 mm detail cell and `leaflet_contrast=.9`. The palette is
substantially darker than the initial olive-green study. Within each 3D cell,
a seeded ellipsoid has a random orientation and pigment value. Its smooth
boundary stays inside the cell, fading to the background without a cell-edge
cut. Projected cross-sections suggest small elongated leaflets; they are a
pigment texture, not individual botanical organs or added polygons. Fine detail
fades with pixel footprint to reduce aliasing. Existing microrelief remains
separate from the pigment motifs.

CPU and WGSL share the construction. The contrast uses a previously reserved
component of the existing moss GPU block, so its 80-byte size is unchanged.
The panel exposes contrast next to the existing fine-detail scale. This edit
uses the material-only transaction and preserves source geometry, placement,
coverage and physical thickness. Prior explicit moss settings without this
field retain their original pigment pattern (`leaflet_contrast=0`).

The current fine height is 0.2 mm, keeping the small grain subtle rather than
forming swollen islands. The prior 1.5 mm grain remains represented only in the
initial comparison images. Geometry thickness stays 2.5 mm. The current gallery
separates the latest dark pigment/detail captures from that earlier coverage
study. Native close-ups are authoritative for microdetail: the presentation
bridge interpolates vertex samples and cannot resolve millimetre pigment motifs
on this mesh at the native per-pixel detail level.

Current direct authoring on release `f87116a5287c3d65` returned
`geometry_rebuilt:false` (0.263 s). Save/reopen retained the new pigment controls,
41.7736961% sampled coverage and 2.4585759 mm maximum vertex offset. Native
close/overview images were inspected. Release build and Clippy completed; the
same five unrelated style warnings remain. No tests or harnesses were added.

## Reference-driven colony geometry

The user's later reference2/reference3 rejected the material-only appearance.
Optional source-owned cushions, shoots and blades are now documented in
[botany-moss-tufts.md](botany-moss-tufts.md), with the reference inventory in
[botany-moss-reference.md](botany-moss-reference.md). Those additions require
Recipe25 / Scene129 / replay139. Earlier captures and measurements above describe
the earlier material study; they are not evidence of final reference fidelity.
