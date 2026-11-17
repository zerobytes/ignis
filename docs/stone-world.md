# Stone-world laboratory — EAF-240

The first slice of a new game concept: removable low-poly stones form a volume,
fall under gravity and accumulate through contact. This is a native interactive
laboratory, with its own session state. It does not replace existing Ignis scenes
or route stones through the actor/NPC population.

```sh
cargo build --locked --release --bin ignis
open -n /Applications/Ignis.app --args --stone-world
# Direct bundle entry, also usable if Launch Services stalls before dyld loads:
/Applications/Ignis.app/Contents/MacOS/ignis --stone-world
# Or launch the same current executable directly:
target/release/ignis --stone-world --stones 768
```

The laboratory starts paused. **Iniciar / Space** drops the stones. **Um passo / N**
advances one fixed simulation tick while paused. **Reiniciar / R** prepares a new
pile with the selected count. Right drag orbits, middle drag pans, and the wheel
zooms. **Enquadrar pilha** frames its current vertical extent.

**Retirar** and a left click remove the pointed stone; a nonzero radius also
removes neighboring stone centers within that radius. **Impulso** gives nearby
stones an outward/upward velocity. An impulse can be queued while paused.
**Soltar mais 64 pedras** adds stones above the current pile and resumes.
Each live stone has a stable session ID; removal never silently reassigns that
ID. A reset starts a fresh session. The finite laboratory permits 4,096 live
stones, independently of any future world capacity.

## Representation and contacts

- One convex stone template: broad flat faces, narrow edge chamfers and an affine
  shear. It is a starting shape, not an accepted geological/artistic asset.
  Every stone has a seeded random orientation. The template is centered on its
  calculated center of mass.
- The exact same convex volume supplies render geometry, ray picking and stone
  collision queries. Parry, already available through Rapier, computes convex
  contacts and mass properties. There are **no Rapier rigid bodies or Rapier
  simulation pipeline** in this laboratory.
- A custom CPU position-based rigid contact solver corrects translation and
  rotation using inverse mass and the world-space inverse inertia tensor.
  Contact-point displacement is limited with a Coulomb-style friction bound.
  Linear/angular velocity is reconstructed after each substep, with small
  explicit damping and zero restitution. This is PBD, not a compliant XPBD
  implementation or a claim of an energy-conserving engineering solver.
- A uniform spatial hash grid searches 27 neighboring cells. Cell width exceeds
  the shared stone's bounding diameter plus the contact margin. Bounding-sphere
  and transformed convex-vertex AABB distance filters exclude distant pairs
  before narrow-phase queries (the AABB margin includes a 0.00001m rounding
  allowance). Candidate pairs are emitted once by index.
  Local contact anchors and a separating normal are prepared once per substep
  (including witnesses up to 0.08m apart), then reused through the constraint
  iterations. Translational displacement plus a rotational surface-displacement
  bound invalidates the batch if either body's bound exceeds half that margin.
  Invalidated batches rebuild both the spatial grid and convex queries before
  the next iteration. This bounded approximation is not continuous collision
  detection or a full contact manifold. Traversal alternates direction to avoid
  consistently favoring the same ID.
- The default tick is 1/60 second, with three substeps and six iterations. All
  stones participate, including settled ones. Independent convex queries use a
  persistent pool of up to four CPU threads (bounded by available parallelism),
  with a serial path for fewer than 512 candidates. Pose and result buffers are
  reused. Results are concatenated in candidate order regardless of worker
  completion order; position/friction constraints are still solved serially.
  Inertial gradients are reused between effective-mass evaluation and correction.
  Sleeping, GPU compute and parallel constraint solving are not implemented.
- A static floor at y=0 and four vertical containment planes at x/z=±7.5m bound
  the sandbox. The floor slab is visible; the lateral planes are an explicit
  laboratory boundary, not authored terrain/caves. Stone/floor uses the convex
  vertices. Stone/stone currently uses one contact witness per pair/query;
  contact manifolds and more stable deep stacks remain future work.
- Three demonstration material categories have different tint, roughness,
  metallic response and relative density. They share the same source geometry
  through `Arc`; each material asset uses the renderer's existing instancing.
  The renderer may retain a separate GPU geometry stream per material asset.
  The copper-like band is a seeded placement rule, not a geology/mining system.

## Cost and direct observation

The sidebar reports the last fixed tick's CPU physics wall time, candidate-pair
evaluations and contact corrections **summed across all iterations/substeps**.
These are not distinct pair/contact counts. The moving counter uses linear and
angular velocity thresholds; no body is deactivated by that counter.

Render CPU submission and presentation intervals are displayed separately. They
are not GPU timestamps, nor an independent performance benchmark. If simulation
cannot keep up, the UI reports it: a bounded catch-up budget drops excess
wall-clock backlog while retaining the fixed physical timestep. Simulation time
therefore advances slower than wall time under load. No FPS/scale guarantee
follows from a small pile.

Gravity is 9.81m/s². The sidebar separately reports the recent **physical pace**:
simulated seconds divided by active wall-clock seconds over approximately one
second. Pauses/occlusion are excluded. A 60ms tick advancing only 16.7ms of
simulation can resemble reduced gravity despite the correct acceleration. The
pace display exposes that slowdown; increasing gravity would not correct the
clock. Captures retain recent pace, active simulated/wall seconds and contact
batch rebuild counts, query-worker counts and broad/narrow-phase CPU wall times.
The simulation controls allow serial/parallel query comparisons without changing
substeps or constraint iterations. The fixed timestep/backlog safety policy
remains in place for populations whose CPU cost still exceeds real-time capacity.

**Salvar captura** replaces `artifacts/stone-world/current.png` and
`current.json`. The JSON records the current stone poses, IDs, materials,
settings and last-step counters. It is a manual session snapshot, not a replay,
portable save, regression report or automated acceptance test. The image uses
the same snapshot and native renderer/device, without the hover outline.

The user explicitly selected an interactive prototype first on November 17,
2026. No new automated tests/harnesses are introduced. Validate this slice by
compilation/static analysis and direct use of the application. Human acceptance
of appearance and gameplay is separate from that inspection.

## Boundaries of this slice

No cohesion or breakable support bonds; no persistent excavation, chunk streaming,
grass, roots, trees, player collision, inventory, multiplayer or save migration.
Fast impulses can tunnel without continuous collision detection. A single
contact witness and finite PBD iterations can leave penetration/jitter in dense
stacks. These are visible research questions for the next slice, not a reason to
substitute a height-field surface for the proposed volumetric world.

Design references: [Unified Particle Physics for Real-Time Applications](https://mmacklin.com/uppfrta_preprint.pdf)
and Thomas Jakobsen's [Advanced Character Physics](https://web.mat.upc.edu/toni.susin/files/AdvancedCharacterPhysics.pdf).
They motivate local constraints and compact physical representations; this slice
does not reproduce their complete solvers or inherit their performance results.

## Initial direct inspection — November 17, 2026

Native application inspection observed 768 falling stones form a pile, an
individual removal (768 → 767), a radius removal of another 28 stones (739
remaining), and an impulse without a population change. That session reached
31.42 simulated seconds without a reported numerical-domain failure. Residual
motion remained in some settled stones; this is not a no-jitter certification.

A subsequent manual native BGRA capture contained 768 poses at 7.53 simulated
seconds. Its last tick reported 62.377 ms, 66,387 candidate-pair evaluations and
35,795 contact corrections. These are individual observations under uncontrolled
machine load, not a benchmark or a performance comparison. The CPU solver still
needs optimization for real-time gameplay at that population.

Release compilation succeeded. Strict Clippy reported 25 pre-existing diagnostics
in botany/rendering sources, with none in the new granular module, entry points or
custom-scene capture helper. Existing unrelated sources were preserved. The
native capture path was extended to accept BGRA sRGB and convert BGRA readback
to PNG RGBA; the captured colors were visually inspected against the window.
No automated tests were created or run.

While paused, egui's `RedrawRequested` response does not immediately request
another redraw. This avoids a continuous idle redraw loop.

## Physical-pace correction and native comparison — November 17, 2026

The reported lunar-looking fall was traced to wall-clock slowdown: the original
approximately 60ms CPU tick advanced 16.7ms of simulation, while dropping excess
backlog. Its acceleration was already terrestrial. Contact-witness reuse,
bounded drift invalidation, conservative AABB filtering, persistent query workers
and inertial-gradient reuse reduce repeated work without changing gravity,
the three substeps or six constraint iterations.

After the user authorized restarting the demonstration, direct native inspection
observed the following with 768 stones (individual samples, uncontrolled machine
load and evolving pile states, not a controlled benchmark):

- Witness reuse alone: 17.93ms/tick and 91% physical pace at 37.60 simulated seconds.
- The subsequent AABB-only build still sampled 23.88–25.31ms/tick and 64–67% pace;
  filtering alone did not establish a wall-time improvement.
- The final build with four query workers: 10.65ms/tick and 99% pace at 68.17
  simulated seconds. Switching its live control to one worker sampled 17.76ms
  total / 9.79ms convex queries, then restoring four sampled 10.81ms total /
  3.14ms convex queries and 101% recent pace. Windowed pace can briefly exceed
  100% through bounded clock catch-up.

A fresh four-worker run then formed a pile at approximately real-time speed.
Individual removal changed 768 → 767; a 0.91m radius removal left 763 stones;
an impulse disturbed the pile without changing that count. The final native
capture in `artifacts/stone-world/current.{png,json}` records 763 live poses at
29.4667 simulated seconds / 29.4803 active wall seconds (99.95% cumulative pace),
99.67% recent pace, 10.076ms/tick, 1.558ms broad phase, 2.999ms convex queries,
10,857 pair evaluations, 38,060 contact corrections and three contact batches.
The demonstration was left open and paused after 29.82 simulated seconds.

Release compilation succeeded. Strict Clippy still reports 25 pre-existing
errors and none in the granular module. No automated tests were created or run.
The current canonical release executable is loaded through `/Applications/Ignis.app`;
no extra app bundle or versioned build copy was produced.

Sleeping is still absent: settled stones remain in the solver, and visible
residual motion remains. These observations establish the correction for this
local demonstration, not equal trajectories to earlier solvers, acceptance of
stack stability/art, CPU-utilization savings or real-time performance at larger
populations. Resting-body deactivation and contact manifolds remain future work.
