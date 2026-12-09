# Rock massifs

`engine_command` → `rocks` → `massif {massif}` builds a mountain made of rock:
a signed volume (positive is solid) meshed by Dual Contouring, so walls can be
vertical, overhang and hold alcoves, which a height map cannot. It is a
procedural geometric model, not a simulation of geology or erosion. The same
recipe covers fracture-dominated rock (granite, limestone peaks: towers,
gullies, sharp ridges) and bedding-dominated rock (sandstone: ledges, terraced
cliffs, banded colour) by parameters only.

`rocks` → `remove_massif {id}` removes one. Both need a paused scene.

The scene stores the recipe (`massifs`, scene format 142), not the meshes:
saving writes only the recipe and opening a scene file rebuilds the meshes
(`massif-<id>-<n>` assets, `<id>-<n>` instances). Those meshes are derived;
edit the recipe rather than the instances. A 5-massif demo scene went from
32 MB to 1.6 MB and reopens in about 3 s.

## Recipe

| Field | Meaning |
| --- | --- |
| `id`, `position`, `yaw_degrees`, `seed` | Output names (`massif-<id>-<n>` assets, `<id>-<n>` instances), base centre, orientation, variation |
| `shape.form` | `peak`, `ridge` (crest along local X), `mesa` (flat top), `wall` (cliff facing local +Z), `spires` (pinnacles on a low base) |
| `shape.height`, `width`, `depth` | Size in metres |
| `shape.profile` | Side profile: 1 straight, below 1 concave horn, above 1 steep walls and rounded top |
| `shape.irregularity`, `summits` | Lobed footprint; several summits along the crest |
| `shape.taper`, `count` | Mesa/wall narrowing to the top; number of spires |
| `strata` | `thickness`, `jitter`, `dip_degrees`, `dip_azimuth_degrees`, `contrast` (hard vs soft), `recess` (soft layers set back, m), `terracing` (hard layers stand vertical with a ledge on top), `variation` (hardness, recess and ledges change around the massif so layers pinch out) |
| `joints[]` (≤ 3) | `azimuth_degrees`, `dip_degrees` (90 vertical), `spacing`, `jitter`, `depth` (how far cracks reach in; deep ones cut towers), `width`, `flare` (extra width at the surface: V gullies), `continuity` (lower: more cracks end), `length` (crack extent before it ends or steps aside, m; 0 = four spacings), `waviness` (set-wide, two scales), `bend` (each crack strays and curves on its own), `roughness` (broken crack walls, m), `major` (fraction of deeper, wider gullies; the rest vary smaller) |
| `weathering` | `rounding` (edges, m), `noise` and `noise_scale` (surface relief), `warp` (large-scale bend of strata and fractures, m) |
| `base_depth` | Solid kept below the base, so it sits in the ground |
| `resolution`, `tile` | Sampling interval and mesh tile edge (metres) |
| `palette` (≤ 6) | Colours; with strata each layer takes one |
| `collision`, `material` | Static mesh collision per tile; optional surface material |
| `lod` | `levels` (1..3 coarse levels, each twice as coarse) and `distance` (where the first starts, m; 0 = 600 × resolution). Horizon draws them by distance; see [generated LODs](horizon-generated-lods.md) |

The report gives pieces, tiles, vertices, triangles, density samples and time.
Running a massif again with the same `id` replaces it. Example recipes for the
five forms: `../rock-massifs/tools/recipes.py`.

## Construction

1. Form: footprint radius times a side profile `R(t)`, lobed by low-frequency
   noise, crest height varied by noise; the horizontal inset is divided by the
   side slope so the value approximates metres along the surface normal.
2. Strata (on the warped point): layer index along the bedding normal with jittered boundaries; each
   layer gets a hardness. Hard layers evaluate the profile at their base
   (vertical cliff) and ramp back at their top (ledge); soft layers are set
   back by `recess`. Hardness is blended across boundaries. `variation` makes
   hardness, recess and ledges change sideways.
3. Joints: the point is first warped by `warp`. Each set measures distance to
   its jittered planes, bent at two scales by `waviness`; each crack also
   strays on its own (`bend`), has rough walls (`roughness`), ends and resumes
   over `length` (`continuity`), and is either major (twice as deep and open)
   or a smaller one of random size. A crack removes rock where the distance is
   under half its width and the point is within its depth of the surface.
   Width varies along the crack and grows toward the surface by `flare`, more
   near the top. Crack edges are rounded with a smooth minimum.
4. Surface noise, then a flat base `base_depth` below the origin.
5. Pieces of rock cut loose by cracks that would float in the air are
   dropped (surface pieces that never reach the base; the report counts them).
6. Meshing: cube tiles on one lattice run in parallel; each emits only the
   quads it owns, so tiles join without overlap. Triangles are grouped by
   stratum colour into one mesh asset per tile and colour.

Performance (release, 14 workers): a 100 m fractured peak at 1 m resolution is
7.5 M samples and 360 k triangles in 0.35 s; spires at 0.5 m in 0.37 s.

## Breaking rock

`rocks.break_massif` (paused scene) breaks a region (sphere or box, world
centre; a box's yaw is in world degrees) out of a massif:

1. The region becomes a `cut` in the recipe (massif frame, rough edge
   `roughness`), so the hole is saved with the scene and rebuilt on load.
   Recipes take up to 256 cuts; the volume is `min(rock, cuts)`.
2. The rock that filled it is sampled at a quarter of `fragment_size` and
   split into Voronoi cells of about that size. Each cell keeps its outline in
   26 directions and its stratum colour.
3. The first break of a massif keeps `variants` (1..8) representative outlines
   as granular hull templates `massif-<id>-shard-<k>`; every fragment uses the
   one nearest its size. Materials default to one per palette colour
   (`massif-<id>-rock-<c>`, 2600 kg/m³) or take `material`.
4. Fragments become granular placements (group `massif-<id>-break`) where they
   broke; with `anchored` they stay until disturbed, otherwise they fall when
   the simulation runs. Capacity rises to fit them.

A 10 m sphere from a wall at 1 m resolution: 1065 stones, 3157 m³ of rock, in
1.8 s including the rebuild; they settle at the foot in about 6 s of simulation
(about 38 ms per tick for that pile).

## Limits

- Levels switch per massif as a whole, discretely (no crossfade); no streaming.
- Colour changes per triangle, so stratum edges are stepped at the resolution.
- Breaking runs on the paused scene; breaking while the game runs (live
  collider swap, saves and checkpoints) is not done yet. The whole massif is
  rebuilt, and rock left floating by a cut is dropped, not turned into stones.
  Fixed scattered rocks inside the region stay where they were.
- Stone shapes are a few representative outlines, not each fragment's own.
- Scree and boulders also come from `rocks.scatter`, which lands on the
  massif's collision and can select wall feet (`rise`) and ledges (`drop`) by
  their surroundings.
- No editor panel (MCP first).
