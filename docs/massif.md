# Rock massifs

`engine_command` → `rocks` → `massif {massif}` builds a mountain made of rock:
a signed volume (positive is solid) meshed by Dual Contouring, so walls can be
vertical, overhang and hold alcoves, which a height map cannot. It is a
procedural geometric model, not a simulation of geology or erosion. The same
recipe covers fracture-dominated rock (granite, limestone peaks: towers,
gullies, sharp ridges) and bedding-dominated rock (sandstone: ledges, terraced
cliffs, banded colour) by parameters only.

`rocks` → `remove_massif {id}` removes one. Both need a paused scene.

The scene stores the recipe (`massifs`, scene format 144), not the meshes:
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
| `collision`, `material`, `shading` | Static mesh collision per tile, optional surface material, and `flat` or `smooth` vertex lighting |
| `bodies[]` (≤ 8) | Other rock inside: `id` (rock type, e.g. `marble`, `iron_ore`), `color`, `density` (kg/m³ of its stones), `tags`, `noise` (irregular edge, m) and `shape`: `vein` (sheet through `point`, `azimuth_degrees`, `dip_degrees` 0 bed..90 dyke, `thickness`, `waviness`, optional `extent` radius), `pocket` (`centre`, `radii`) or `nodules` (`count` pockets of about `radius` in a box). They change colour and what extracted stones are, not the shape |
| `cuts[]` (≤ 256) | Rock removed (written by `rocks.break_massif`): `centre` (massif frame), `shape` sphere or box, `roughness` |
| `lod` | `levels` (1..3), `distance` in metres, and optional `coarse_scale` for the spacing of the first coarse level relative to `resolution` (default 2). Later levels double their spacing and switching distance. A distance of 0 uses 300 times the first coarse spacing. With `distance_from_bounds`, Horizon measures to the oriented box enclosing the mesh. By default, Horizon measures to the centre. See [generated LODs](horizon-generated-lods.md). |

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

## Extracting rock

`rocks.break_massif` (paused scene) takes a region (sphere or box) out of a
massif. Place it with `centre` (world) or `aim` (a ray from the tool; the
region sits `depth` metres behind the first fixed surface it meets, and the
report gives the struck point and normal). A box's yaw is in world degrees.

1. The region becomes a cut in the recipe, so the hole is saved with the
   scene and rebuilt on load. Only the mesh tiles the cut reaches are
   extracted again (a recent build's tiles are kept per massif and step;
   colours and bodies reuse every tile).
2. The region and a margin around it are sampled. Rock in the region comes
   out; rock outside it that no longer connects to the margin's edge and
   touches the cut (a pinnacle cut at its foot, an overhang) comes loose too.
3. `tool` decides the pieces:
   - `break` (default): Voronoi cells of about `fragment_size`, rough
     `roughness` walls. The massif's first break keeps `variants` (1..8)
     outlines as hull templates `massif-<id>-shard-<k>`; each piece uses the
     largest that fits.
   - `saw` (box regions): blocks of `block` edge lengths on a grid aligned
     with the box, clean faces; whole blocks use one box template per size
     (`massif-<id>-block-<cm>x<cm>x<cm>`), partial ones (at the surface or the
     box edge) come out as irregular pieces.
4. Each piece's rock type is the majority at its centre and around it: a
   body (material `massif-<id>-<body>`, its colour, density and tags plus
   `rock`, `massif` and the body id) or the host rock (one material per
   palette colour, `massif-<id>-rock-<c>`, or `material`).
5. Pieces become granular placements (group `massif-<id>-break`); with
   `anchored` they stay until disturbed. Fixed rocks (`rocks.place`,
   `rocks.scatter`) on rock that went are removed; anchored stones there are
   freed. The report counts stones, whole blocks, loose pieces and volume per
   material.

Rebuilding a massif with a recipe whose cuts no longer extend the stored
ones, or removing it, removes its broken-out stones.

In the demo (`../rock-massifs`): a saw in a marble vein gives 184 marble and
67 host pieces (115 whole 2 × 1.6 × 2 m blocks); an 8 m blast gives 980
pieces, 41 of them iron ore; a cut through a spire's foot drops it as 180
loose pieces. Each takes 1.4–2.2 s, of which the rebuild is about 0.15 s.

## Limits

- Levels switch per massif as a whole, discretely (no crossfade); no streaming.
- Colour changes per triangle, so stratum edges are stepped at the resolution.
- Extraction runs on the paused scene; extracting while the game runs (live
  collider swap, saves and checkpoints) is not done yet.
- Irregular pieces share a few outlines, not each piece's own shape.
- Large piles are slow in the granular solver: about 1500 stones next to the
  massifs took 50–100 ms per tick.
- Scree and boulders also come from `rocks.scatter`, which lands on the
  massif's collision and can select wall feet (`rise`) and ledges (`drop`) by
  their surroundings.
- No editor panel (MCP first).
