# Horizon: generator-owned levels of detail

A procedural generator knows its own structure and can build coarser versions
of what it made far more cheaply and faithfully than a generic simplifier.
Horizon consumes those levels through one generator-neutral path,
`horizon_lod::generated`. Rock massifs are the first producer.

## Contract

A `generated::Pack` describes one generated object:

- `owner`: generator and object, for inspection (`massif:<id>`).
- `source`: the object's source assets with their exact geometry identity.
  A pack applies only while those geometries are in the scene; any edit makes
  it stale and the full source is drawn.
- `center`: in the source frame. Distances account for the instance scale.
  With `half_extents`, they are measured to the oriented box around the
  centre. Otherwise they are measured to the centre itself.
- `levels` (1..4): each with the distance where it starts and its own assets
  (and colours) in the source frame. Levels need not map part for part to the
  source: a coarse level may be tiled differently.
- `hysteresis`: widening of each switching distance against the previous
  choice, so a camera at a boundary does not flicker.

Packs live in the session's `mesh_lods` document, beside botanical packs. They
are derived data: never in the scene, its files, replays or saves. Collision
and every source mesh stay as authored.

## Selection

Every group of instances that places all source assets of a pack with one
shared pose is one object; copies choose independently. An incomplete group,
or one with an attached, animated, wind-moved or live-material part, stays at
full detail. The whole group switches together, so parts of different levels
never meet and no cracks open between them. For a level above 0 the members
are hidden and the level's assets are placed at the group's pose in a
substituted render frame, like the botanical path; members drawn from the
unique vertex stream are collapsed there so none is drawn by position.

Renderer `info().generated_lods` reports objects, replaced objects, per-level
counts, source and selected triangles and CPU time. Selection is disabled while
something is selected in the editor, in planetary frames and for planet air.

## Relation to other paths

- IGL1/IGL2 (`compile_mesh_lods`) remain the generic fallback for meshes
  without a generator; they are explicit, opt-in and per asset.
- Botanical packs keep their plant-specific selector (organs, cards,
  impostors). They could adopt this contract for their geometric tiers later;
  that is left to the plant work.
- Generated and botanical selection chain: plants first, then generated
  levels, then the generic path.

## Massif producer

`massif.lod {levels 1..3, distance}` asks for coarse levels; each doubles the
sampling interval and tile edge of the previous. The default first distance is
600 × resolution, where a coarse cell spans about three pixels of a
1000-pixel-high 60° view; each next level starts at twice the previous. The
pack is rebuilt only when the massif's meshes change (build, load, undo).

Demo (five massifs, 1600×1000): at 330 m all full detail; at about 1.4 km four
massifs at level 2, 707 k source triangles drawn as 32 k; at about 2.7 km all
five, 984 k as 44 k. Building both coarse levels of a 100 m peak takes about
0.2 s on top of the 1 s full build.
