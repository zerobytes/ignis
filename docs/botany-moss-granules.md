# Granular moss pigment and shaded height

`Moss.granules` is an optional appearance layer added to the existing source-owned
3D moss field. It does not remove or replace the coating offset, tuft population,
source organs, root structure or branch geometry. Omission keeps the prior moss
appearance. The new global example enables the layer independently of its tufts.

```json
"granules": {
  "scale_m": 0.008,
  "height_m": 0.0008,
  "color_variation": 0.35,
  "dark_fraction": 0.05,
  "dark_strength": 0.92
}
```

The native Vegetation / Living surface / Procedural moss panel exposes these
parameters under **Grânulos · cor e height map**. Preview and Apply use the same
`set_moss`/`set_surface` transactions as other moss edits. Height zero selects the
pigment-only variant. Zero dark frequency removes the rare dark accents without
removing the gentler color variation or height field.

## Field and shading

Rest-space 3D cells are warped by low-frequency coherent noise. Each cell carries
a rounded mound with independently jittered centre, random radius and seeded tint.
The mound stays inside its cell and the random color contribution fades
smoothly at cell boundaries, keeping a continuous field instead of UV seams or
hard square tiles. A separate seeded hash selects rare dark cells; five percent
is their configured frequency, not a guarantee of five percent of raster pixels
or measured moss area. Dark strength moves the pigment toward the existing dark
green endpoint. Ordinary cells receive a softer light/dark variation correlated
with the mound profile.

The same mound produces a height field in metres, combined with the pre-existing
moss microheight. The shader derives the shading normal from this field. This is
a procedural bump height map, not additional triangles or geometry displacement.
It does not change silhouettes or the geometry shadow map. CPU surface sampling
and WGSL use matching formulas. Fine pigment and height fade with pixel footprint
to suppress distant aliasing; coarse patch placement remains independent.

## Persistence and resources

This optional field requires Recipe26 / Scene130 / replay140; Source remains9.
Older sources omit it and remain readable. Material-only updates preserve the
existing geometry and source point addresses and invalidate derived visual LODs
through the existing path. The height carrier includes both microheight and the
granular height span, even with a flat bark substrate.

GPU moss metadata now uses six vec4 words (96 bytes instead of 80). There is no
new vertex stream, draw call, tuft instance or texture image allocation. Evaluating
the additional field costs shader work; unchanged triangle count is not evidence
of unchanged frame time or population-scale runtime performance.

No new automated tests, cases or verification harnesses are part of this change.
Native authoring/captures and release compilation are distinct from visual and
runtime performance acceptance.
