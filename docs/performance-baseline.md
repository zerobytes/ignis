# Performance baseline (editable world, step 1)

Step 1 of the [editable world roadmap](editable-world-roadmap.md): measure
before changing architecture. Measured on 10 December 2026, Apple M4 Pro,
release build, through MCP.

## How to measure

- `inspect_performance` (optional `"reset": true`): wall time per phase of the
  60 Hz simulation tick (last, mean, peak since the last reset), the viewport
  presentation sample and scene counts (meshes, collision triangles, live and
  sleeping granular stones, massifs). Phases: `setup`, `influence_programs`,
  `actors`, `rigid_bodies`, `mechanics`, `granular_scene`, `granular_solver`,
  `after_step`. Always on; one clock read per phase.
- `capture` with `"profile": true`: draws the view twice on a timed offscreen
  renderer and reports GPU pass timestamps of the second draw, CPU draw time,
  triangles, draw calls and instances.
- `granular` `inspect` `stats`: per solver step, `broadphase_ms`,
  `narrowphase_ms` (of which `scene_ms` against scene colliders) and
  `solve_ms` (constraint iterations).

Wall times include waiting inside a phase; they are not CPU time. The
offscreen GPU time is not presentation FPS.

## Results

| Case | Tick mean / peak | Where |
| --- | --- | --- |
| Rock massifs demo, idle (5 massifs, 1241 collision meshes, 2.16 M collision triangles) | 0.5 ms / 54 ms (first tick) | Rapier |
| Same, after one blast (1066 stones), first 2 s | 55 ms / 264 ms | granular solver |
| Same, seconds 2–6 | 72–75 ms / 172 ms | granular solver; at 4 s one solver step is 167 ms |
| stone-world (1942 stones, 22 scene colliders, 2 steps per tick) | 35 ms → 32 ms, falling as stones sleep | granular solver |
| 5000 stones on a flat floor (no scene colliders), settling | 86 ms / 245 ms; a settled step about 10 ms | granular solver |

Inside the solver after the blast (ms per solver step, at 1, 2, 3, 4 s):

| | 1 s | 2 s | 3 s | 4 s |
| --- | --- | --- | --- | --- |
| Candidate pairs | 24.8 k | 34.0 k | 48.6 k | 101.6 k |
| Broadphase | 4.9 | 8.3 | 8.4 | 15.2 |
| Stone–stone contacts | 7.4 | 14.5 | 14.7 | 30.9 |
| **Stone–scene contacts** | **16.2** | **35.3** | **51.4** | **113.4** |
| Constraint solve | 4.9 | 7.3 | 6.2 | 7.1 |
| Stones still moving | 1066 | 1053 | 1025 | 979 |

GPU, 1920×1080 offscreen:

| View | GPU | Triangles | Draw calls |
| --- | --- | --- | --- |
| Massif overview | 7.3 ms (scene pass 5.4) | 2.16 M | 289 |
| Blast close-up with 1066 stones | 5.4 ms | 2.21 M | 383 |
| stone-world | 2.1 ms | 0.97 M | 294 |

## Reading

1. **Rendering is not the bottleneck.** The GPU draws these scenes in 2–7 ms
   at 1080p. The earlier 37 FPS editor overview is editor and presentation
   cost, to be measured separately with the viewport sample.
2. **Granular stones against scene colliders are.** About 70–80% of the
   solver step is stones queried against massif tile meshes: each moving
   stone runs an exact hull–triangle-mesh query against every nearby collider,
   single-threaded, every substep and again whenever contacts drift.
3. **The rubble does not go to sleep.** Four seconds after the blast 92% of
   the stones still move, candidate pairs quadruple and the cost keeps
   growing. On a flat floor or in stone-world stones settle and the cost falls
   to about 10 ms per step.
4. Stone–stone contacts and the constraint solve are moderate: they already
   use four query workers.

## What this means for the roadmap

- Do not simulate rubble as rigid stones after it lands. Pieces that settle
  become loose material in the world (height or volume layer with an angle of
  repose), and only the active front stays as stones. This is step 3 of the
  roadmap, moved forward in importance.
- Scene queries need a cheaper path: contact against the world's own
  signed-distance field or height instead of mesh queries, cached per stone
  between substeps, and spread over the query workers.
- Sleeping needs to work in piles: islands of resting stones should sleep
  together.
- A per-system frame budget (roadmap step 5) can use these phase timings.

## NPC tick on worker threads (14 December 2026)

`npc-population-scale` (release, Apple M4 Pro, 14 cores, mean of 120 ticks
after 5, through MCP):

| | Tick | `influence_programs` | `actors` | Perception | Character movement |
| --- | --- | --- | --- | --- | --- |
| Before | 19.7 ms | 9.1 ms | 10.3 ms | 7.9 ms | 1.3 ms |
| After, 1 thread | 11.5 ms | 0.9 ms | 10.3 ms | 7.7 ms | 1.5 ms |
| After, 14 threads | 4.8 ms | 0.9 ms | 3.6 ms | 1.8 ms | 0.7 ms |

- **Perception and NPC decisions** run per NPC on worker threads. Each NPC
  reads the tick's shared snapshot and writes only its own state and
  navigation goal. Entity lookups by id became a map instead of a scan per
  NPC.
- **Character movement** splits into a parallel query (every character's
  sweep against the same pre-physics positions, as before) and an ordered
  write of the results, collision impulses and next positions.
- **Ability damage** was the hidden cost: every influence packet rebuilt the
  position of every holder, about 180 µs for each of the 50 hits per tick.
  A packet only reads its target's position, so it now looks up that one.

The tick gives the same state on any thread count. Results are applied in
id order, and nothing a worker computes depends on another worker. Replays
recorded with 14 threads match when run with 1 and the other way round
(40 scenes with NPCs). Replays recorded by the previous build match the new
one (43 scenes).

`ignis.threads` reads or sets the count: `0` is one per core and `1` turns
parallelism off. The editor's **Simulação** menu sets it, and
`IGNIS_SIM_THREADS` sets the starting count. `inspect_performance` reports
the count under `tick.threads`. It is a speed setting only, so replays and
saves do not record it.

## 1300 NPCs (14 December 2026)

The scene is `examples/npc-stress-1300.scene.json`:

- 25 camps, each with 26 hostile and 26 allied NPCs, 1300 in all;
- every NPC hits with a 0.5 s cooldown;
- simulation level of detail by distance to the player.

It needed the raised limits: 2048 NPCs, 4096 actors and holders, and 64 MiB documents. See
[entity scale](npc-population-scale.md#escala-de-entidades-14-de-dezembro-de-2026).

Mean tick in release, on 14 cores shared with other builds:

| | 1 thread | 14 threads |
| --- | --- | --- |
| Before, no LOD | — | 67 ms |
| Before, LOD | — | 23.7 ms |
| Now, no LOD | 14.9 ms | 8.4 ms |
| Now, LOD | 10.5 ms | 8.2 ms |

What changed:

- **Program offers** took 10.2 ms. Every grant lookup scanned one grant per NPC; an index by
  entity brings it to 1 ms.
- **Perception** was quadratic in actors. A 16 m grid built each tick gives each NPC only the
  actors its sight can reach, and sight lines read positions by entity index instead of by id.
- **Program execution** took 30 ms with 1300 attackers. Finished executions now leave in one
  pass, refusals are read once per tick, and influence finds actors by reference.

Replays recorded with a limits-only build on 1 thread match the optimized build on 14 threads in
all 87 NPC, program and combat example scenes, and in the 1300 scene with and without LOD.

About 6 ms of the 14-thread tick is still sequential, which is why LOD gains little there:

- navigation;
- program offers;
- NPC programs;
- mobility and the remaining per-actor passes.

## World boss raid (14 December 2026)

The scene is `examples/world-boss-raid.scene.json`, on one 64 × 64 m arena:

- a 4 × 6 m world boss that hits the nearest hostile every second;
- every 10 s, the boss calls four captains, eight at most, through a summon program;
- 600 players in the outer rings, 400 allied heroes around the boss and 200 minions between
  them, 1209 actors in all;
- everyone is inside everyone's sight.

The players are idle characters: the scene measures the simulation, not the network.
[Multiplayer scale](design/escala-multiplayer.md) covers the network side.

In a crowd this dense, almost every NPC sees almost every hostile. Each sight line walked the
combat tree of all 1209 actors, looking for vision blockers that are almost never actors. Sight
lines now walk a second tree that holds only the blockers. The answer is the same, because it
only asks whether any blocker cuts the line.

Mean tick in release:

| Threads | Before | After |
| --- | --- | --- |
| 1 | 29.4 ms | 17.9 ms |
| 4 | 12.3 ms | — |
| 14 | 8.0 ms | 7.1 ms |

The 1300 NPC scene keeps its numbers. Replays recorded on main with 1 thread match this build on
14 threads in this scene, in the 1300 scene with and without LOD, and in the 87 NPC, program and
combat example scenes.

## World boss raid in combat (15 December 2026)

`examples/world-boss-raid-combat.scene.json` (made by `scripts/make_raid_combat.py`) gives the raid
two weapons and three classes as program sources, class vitality, a regenerating mana bar, a
9 M boss with four programs and 150 k captains with two. The 600 players are `ignis loadtest
--fight` clients that pick programs from their HUD and the replicated actors.

NPCs pursuing a moving target in a crowd treated every character as an obstacle: each tick, the
line to the target failed against some of the 1200 characters and a grid search ran. Characters
with `pass_through_characters` now ignore characters when planning a route. The actor phase
with NPCs only went from 152 ms to 6.5 ms per tick.

Three minutes with 600 clients on loopback, release, 14 cores:

| Measure | Value |
| --- | --- |
| Ticks per second | 60.0 throughout |
| Simulation per tick | 8.3–11.4 ms |
| Snapshot per tick | 1.5–1.8 ms (encoding 600 links: 12.7 ms per frame on the network pool) |
| Host upload | 4.1–5.6 MB/s in combat |
| Per client | 10.0 KB/s mean, 13.9 KB/s max |
| Input latency | p50 52 ms, p99 101 ms |
| Program operations | 443 per second |

Replays of the scene match between 1 and 8 threads.

## Dirt Town (reference study)

Dirt Town (Skyturns, early access since 4 December 2026, Windows and Apple
silicon Macs) is the earthmoving sim the owner pointed to. From its store
page, patch notes and developer posts, not from its code:

- Its own C++ engine, judging by the small install, hard AVX2 requirement
  and DX12 SM 6.2 or Apple-silicon-only Macs; the engine is not named
  officially.
- Sites up to 1024 m a side (Workshop); a 10×10 km region is the stated long
  term goal. Terrain comes from real elevation data.
- One persistent material simulation for the whole site: layered materials,
  piles keep shape and volume in the save, ore tracked by mass and mixed into
  dirt (separated by a screener). Sand flows, clay holds: per-material angle
  of repose (fan-collected values: sand 34°, gravel 38°, topsoil 45°, clay
  50°), bearing and grip, with moisture changing them.
- Rock is drilled, blasted or broken, then crushed into gravel: rock is a
  material state, not thousands of rigid bodies.
- Machines (dozer, loaders, hauler, excavator with thumb and breaker,
  compactor) push and carry material; the bucket's load feeds back into the
  vehicle. Grading aids hold a target level.
- Flowing water: rain makes creeks and puddles, pipes carry water under
  roads; the pipe logic ran on the GPU (it crashed M1/M2 GPUs and was
  disabled there).
- Requirements: 6-core AVX2 CPU, RTX 3060 class GPU, 16 GB; M2 Pro minimum
  on Mac. Physics is multithreaded; 4-player co-op shares one simulation.

The lesson matches the measurements: the scale comes from treating soil and
broken rock as a material field (columns or coarse volume with repose and
flow) and keeping per-body physics for machines and the few pieces in
flight, with water as a grid on the GPU.
