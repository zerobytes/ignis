# Editable world roadmap

Goal: games where players dig, fill, cut and break rock, build, drive heavy
machines (bulldozers, graders, excavators) and reshape water (rivers, lakes,
dams), with everything editable and within frame budget. This is the reason
for granular stones, massifs and extraction; performance is the constraint
that decides the architecture.

## Where we are (December 2026)

- Terrain, landforms, volumetric terrain and massifs are separate generated
  objects. A massif stores its recipe and a list of cuts; each rebuild
  re-evaluates every cut per sample, and only the tiles a new cut reaches are
  re-extracted ([massif](massif.md)).
- Extraction (`rocks.break_massif`) runs on the paused scene: break or saw,
  rock types from bodies, hanging rock comes loose, pieces become granular
  stones ([granular](granular.md)).
- Measured: the massif demo draws at about 37 FPS in the editor overview with
  1223 meshes; about 1500 granular stones next to massifs cost 50–100 ms per
  tick (budget 16 ms). Horizon draws massifs far away from coarse levels.

## Direction

1. **One editable world in chunks.** The world becomes a sparse volume of
   chunks (about 32 m) holding density and material (soil, rock, marble, ore,
   sand). Generators (terrain, massifs, bodies) fill a chunk once; after that
   edits live in the chunk, not in a growing list. Every edit is a brush (dig,
   fill, box cut, smooth, blast) that touches only its chunks; their mesh and
   collider are rebuilt off the frame. One mesh per chunk with material per
   vertex; Horizon owns distant chunk levels. Volumetric terrain and massif
   tiles are the starting pieces.
2. **Simulation by level of detail.** Loose material (soil, sand, gravel) is a
   height layer over the solid that slides to its angle of repose: a cheap
   cellular step, GPU-friendly, with no object per grain. Rigid stones and
   blocks (granular) only for large pieces near the player, capped; once at
   rest they rejoin the world (loose layer or fixed). Volume is conserved:
   a bucket carries cubic metres and puts them back when it dumps.
3. **Water.** Shallow water on a grid over the ground (2.5D, GPU): rivers,
   lakes, dams and floods follow the edited ground at a fixed cost per active
   area. Full 3D fluid only where indispensable.
4. **Machines.** Wheeled and tracked vehicles on the existing rigid bodies;
   blades, buckets and drills are brushes applied to the loose layer and the
   solid.
5. **Building.** Placed pieces (sawn blocks, bricks, timber) with simple
   structural support, sharing items and construction with the programs work.
6. **Budgets.** Each system has a time budget per frame or tick; the editor and
   MCP report costs, so an agent building a scene can tell whether it fits.

## Order

| Step | Content | Done when |
| --- | --- | --- |
| 1 | Performance measurement: one MCP profile command (frame split by render CPU, GPU, physics, granular, vegetation, Horizon; draw calls, triangles) run on the demos | A map of the top bottlenecks with numbers: done, see [performance baseline](performance-baseline.md) |
| 2 | Editable chunk world: chunk format with material, brushes, off-frame meshing and colliders, generators writing chunks, saves storing chunk edits; massif cuts become chunk edits | Dig and fill at play time within budget on a massif and terrain: earthwork sites do this for height-field ground ([earthwork](earthwork.md)); massifs and terrain do not write into them yet |
| 3 | Loose material layer: repose relaxation, dig and dump conserving volume; granular capped and settling back | A bucket moves soil around without frame drops: done for earthwork sites, with stones becoming ground ([earthwork](earthwork.md)) |
| 4 | Shallow water on the GPU, coupled to the ground | A dug channel fills and a dam holds a lake: done on earthwork sites on the CPU ([earthwork](earthwork.md)) |
| 5 | Machines and building on top | A bulldozer, an excavator and a small stone house |

Each step ships usable and measured. Step 2 changes how terrain and massifs
exist in the engine; recipes and tools stay and write into the world.
