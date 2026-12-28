# Planet grass: generator-owned levels

`rendering.generated_levels` (default false; `IGNIS_HORIZON_GRASS_GENERATED=1`
for experiments) bakes every grass level with the botanical generator itself,
instead of simplifying the full mesh afterwards
([retriangulation](horizon-grass-retriangulation.md)). It takes precedence over
`retriangulate` and `sampled_support`.

## How a level is baked

`botany::bake::compile_with(recipe, Some(Detail { tolerance }))` bakes the same
recipe and curves with a geometric tolerance in metres:

- **Laminae (strip outlines).** The generator evaluates the authored grid of
  rows and columns and keeps, greedily, only the rows and columns whose removal
  keeps every skipped point within the tolerance of the kept surface. A strip
  always keeps one row with width. A lamina thinner than the tolerance becomes
  one sheet on its mid-surface, with no back skin and no edge strips.
  Palmate outlines keep their authored sampling.
- **Plain round axes** (no wood surface, no shaped section, no junctions): as
  many sides as the polygon needs to stay within the tolerance (at least
  three), and only the rings needed for the centre line and radius to stay
  within it.

With no detail the bake is unchanged. Every kept point is an authored grid
point, so a tolerance near zero returns the source.

## Tolerances and transitions

A level's tolerance is 0.4 pixel where it is first drawn. Generated levels use
transition centres of 0.003, 0.01, 0.022, 0.05 and 0.12 metres per camera
pixel (the first about 2.6 m away in a 1000-pixel-high 60° view), against
0.01…0.3 for the other modes; level 0 is held to 0.4 pixel at 0.0005 m/pixel.

## Fewer leaves far away

Coarser levels keep a share of the foliage organs (1, 1, 0.7, 0.45, 0.3, 0.2;
`IGNIS_HORIZON_GRASS_DENSITY` overrides it for measurements) and the field
widens each kept leaf by the ratio of foliage organs, so coverage holds. The
choice uses a well-mixed hash of the organ id and is nested across levels. The
recipe's own `leaf_density` cannot do this: its FNV hash gives nearly the same
value for ids that differ in their last digits (all 24 grass leaves hash to
0.152), so it keeps all of them or none. That is a generator bug left as it
is, because fixing it would change authored plants.

## Rendering

Sheets are seen from both sides: the planet grass pipeline draws without
culling and the fragment flips the normal of back faces (`fs_field_sheet`).
Closed skins from the other modes keep back-face culling.

## Batched organ draws

Each instance of a per-organ draw places 8 occurrences
(`IGNIS_HORIZON_FIELD_BATCH`, 1..64): the organ's index run is repeated once
per copy, the vertex index carries the level in its top 8 bits and the copy as
a multiple of the level's vertex count, and copies past the slot's count are
dropped. Images are identical to one occurrence per instance; at 400×250 the
grass went from 18 to 14 ms.

## What limits it now

With every vertex returning at once, the grass still costs about 1 ms per
million triangles drawn (10 ms at 400×250 for 7 M, 22 ms at 1600×1000 for
21 M). Removing terrain sampling, wind, exclusion or the horizon test changes
nothing measurable, and a flat fragment saves little. On this GPU the cost is
assembling triangles, so the next gains come from drawing fewer of them.

## Measured (Mundo without the tree, M4 Pro, scene pass, median of five)

| View | Retriangulated | Generated |
|---|---:|---:|
| v0 1600×1000 | 32.3 ms, 48.0 M tris | 25.9 ms, 20.9 M tris |
| v0 2048×1280 | 37.1 ms, 68.6 M | 28.8 ms, 27.1 M |
| v90 1600×1000 | 29.6 ms, 50.4 M | 24.5 ms, 21.9 M |
| v200 1600×1000 | 31.4 ms, 51.2 M | 23.5 ms, 22.0 M |

With fewer leaves far away the generated levels draw 12–13 M triangles in the
same views (from 21–22 M). GPU times on this desktop varied by up to 2× from
frame to frame while other applications used the GPU, so the triangle count is
the reliable measure; the medians were 20–27 ms.

Close blades look the same. Distant plumes lose the holes and grey speckles of
the simplified mesh. Below about 23 M triangles the time stops following the
triangle count: the next limit is per instance and per vertex, not geometry.

To use it in a project, set `rendering.generated_levels` in the grass
configuration and prepare the templates again (`prepare_planet_grass`).

## Grass in moving water

Planet grass reads the active Earthwork puddle grids in the same local
coordinates as the water surface. Each frame with mobile water carries
five 32 × 32 layers, with depth in millimetres and the existing two flow
velocity bytes per cell. Linear depth retains the distinction between a
shallow puddle and a flooded blade even when film shading has saturated.
Inner cells are averaged into the next layer for filtering at grid seams.
The capture field `planet_grass.hydraulic_bend` indicates that a water
field is available. Individual roots can still be dry.

Planet grass uses one rotation per rooted blade or flowering stalk. The
stem and the entire panicle share a planting identity. Their wind, gust
flutter and hydraulic load use the same exposed organ height throughout.
The rotation uses the horizontal lean as twice the tangent of its half
angle. It rotates normals and positions together around the root or snow
support, preserving pairwise distances on the exposed geometry before
the final contact projection. This approximates bending as a pivot with
the authored curvature preserved. Buried vertices remain fixed.

Wind contribution scales with the square of the above-water fraction
of the exposed organ. Current supplies the remaining weight. Full immersion suppresses gusts,
flutter and their highlight. Standing water alone adds no movement.
The current is projected into the grass frame and combined with the
downhill slope of local contact waves as a visual impulse. Water bend
saturates at 0.42 within the normal wind envelope. Body contact still
applies afterwards. Camera and shadow geometry share this deformation.

The response is one-way. Grass does not change the hydraulic inventory
or obstruct flow. It samples a water column at the root and does not
simulate buoyancy, individual stem inertia or underwater turbulence.

## Distant meadow

The terrain evaluates grass in the grass anchor's coordinates. Its base
coverage uses the recipe's blade area per square metre. The surface grain
uses the same root cell pitch, seed and hash as the generated field, plus
a finer rotated octave. Pixel footprint filters both toward their mean.
Authored dry patches and wind crests continue across the geometry fade.

This is a statistical surface approximation. It does not reproduce each
blade, its parallax or the silhouette above a ridge. It requires no second
root lattice, camera-facing cards or additional draw call.
