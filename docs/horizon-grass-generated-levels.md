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

## Rendering

Sheets are seen from both sides: the planet grass pipeline draws without
culling and the fragment flips the normal of back faces (`fs_field_sheet`).
Closed skins from the other modes keep back-face culling.

## Measured (Mundo without the tree, M4 Pro, scene pass, median of five)

| View | Retriangulated | Generated |
|---|---:|---:|
| v0 1600×1000 | 32.3 ms, 48.0 M tris | 25.9 ms, 20.9 M tris |
| v0 2048×1280 | 37.1 ms, 68.6 M | 28.8 ms, 27.1 M |
| v90 1600×1000 | 29.6 ms, 50.4 M | 24.5 ms, 21.9 M |
| v200 1600×1000 | 31.4 ms, 51.2 M | 23.5 ms, 22.0 M |

Close blades look the same. Distant plumes lose the holes and grey speckles of
the simplified mesh. Below about 23 M triangles the time stops following the
triangle count: the next limit is per instance and per vertex, not geometry.

To use it in a project, set `rendering.generated_levels` in the grass
configuration and prepare the templates again (`prepare_planet_grass`).
