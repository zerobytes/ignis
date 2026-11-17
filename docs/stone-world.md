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
  the shared stone's bounding diameter; a bounding-sphere filter then excludes
  distant pairs. Each iteration rebuilds cell membership. Candidate pairs are
  emitted once by index and traversed in alternating directions. Corrections
  that create another contact are reconsidered by the next iteration/substep;
  this is not continuous collision detection.
- The default tick is 1/60 second, with three substeps and six iterations. All
  stones participate, including settled ones. Sleeping, GPU compute and parallel
  solving have deliberately not been added to this first slice.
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

The final release additionally prevents egui's `RedrawRequested` response from
immediately requesting another redraw while paused. The running inspection
window was already being used by the user (five removals and a changed camera),
so it was preserved rather than restarted. That last idle-only correction is
compiled and will load on reopening; it was not visually rechecked in the user's
active session. The inspected physics and BGRA capture code are unchanged by it.
