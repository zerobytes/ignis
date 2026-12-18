# Local soft tissue dynamics

## Optional simulation and cost

Every game must be able to disable soft tissue simulation entirely.
Static anatomy, ordinary skeletal animation and baked clips must remain
usable independently. Today only an explicit `anatomy.soft_tissue` call
constructs and advances a sample. Its solver state ends with the call.
Published meshes and clips retain their usual storage and playback costs.

The following requirements apply when live gameplay support is added.

- Default to off. A game-wide off setting takes precedence over local
  requests. With simulation enabled, allow selection by character and
  region so that one active muscle does not activate the entire cast.
- Allow elastic motion without object contact, self-contact, plasticity,
  rupture or cutting. Enable expensive features explicitly and expose
  their dependencies and effective state through MCP.
- When off, skip construction of simulation meshes, constraints, contact
  structures and dynamic GPU buffers. Leave no tissue jobs, per-character
  scans or simulation uploads running. Disabling live simulation must
  release its transient resources and preserve authored assets.
- Before accepting gameplay integration, compare the same scene with
  simulation absent, disabled and enabled. Report solver work, allocations,
  CPU time and GPU uploads separately from ordinary animation costs.

## Running a local study

`anatomy.soft_tissue` simulates one sample on request, offline. Start with a
paused scene and call the tool directly over MCP. For example, to measure
transverse deflection and recovery at a fixed pose, use

```json
{
  "source": {"kind":"muscle","bundle":"biceps_long_left"},
  "gravity_m_s2":[0,0,0],
  "phases":[
    {"ticks":60,"force_n":[0,0,0.2],"activation":0},
    {"ticks":120,"activation":0}
  ]
}
```

Repeat from rest with both activation values set to 1. Each call starts fresh.
Holding activation through unloading isolates elastic recovery. To keep the
result, add `"publish":{"id":"study","expected_revision":N}` with the current
revision and an unused name. An optional `position` translates playback only.
The ordinary mesh, instance and non-looping clip enter the scene as one undoable
edit. Step at 60 Hz, inspect or save as for any rigged mesh. Save the input
separately to regenerate the motion. Gameplay does not rerun the solver.

## Sample and frame

* Muscle uses the native humanoid recipe (default `human_male`), build,
  pose and selected bundle. Discover names via `anatomy.muscles`. The same
  atlas path and posed 17 elliptical sections supply the undeformed solid.
  The first and last rings follow the fixed supports. The probe lies along
  the first semiaxis of the largest interior section. The isolated sample
  omits neighbouring muscles and bone contacts. A tight bend can make a
  section unsuitable for tetrahedralization.
* `{"kind":"regional","region":"thigh"}` also accepts `gluteal`, `breast`,
  `submental` and `ear`. The four adipose samples have a fixed deep surface,
  a reinforced internal fascia sheet and a superficial probe. The ear is a
  thin curved cartilage plate with a fixed medial margin. Each region is a
  local material patch with authored dimensions. These patches are independent
  of the static body composition bake.
* Explicit `{"kind":"adult_pelvis","target":"vaginal"}` and `"anal"` select
  the loaded inner wall of a two-channel sample. The vaginal centreline
  starts at the origin and the anal one at Z +34 mm. Both run along +Y.
  Each has separate interior and exterior vertices, open ends, a fixed outer
  rim at both ends and its own wall compliance. `ap_mm` measures distances
  between paired material points on the anterior and posterior walls at
  seven stations. These spans can include tangential motion. They do not
  measure minimum clearance. `"erectile"` selects a separate pressure-sensitive
  solid supported at its base along -Y. Optional `scale` multiplies local
  dimensions by 0.75 to 1.25. These local domains have no skin attachment
  or implicit connection to an existing character.

The sample frame uses metres, +Y up, +Z posterior. Each phase specifies a
duration in ticks, optional probe load `force_n` and support acceleration
`support_m_s2`. Free nodes see gravity (default [0,-9.81,0]) minus support
acceleration. Exponential velocity decay defaults to 16 per second. An implicit distributed spring approximates support by neighbouring tissues
in the pose frame. The base stiffness per mass is 1600 per second squared
for muscle, 800 for pelvic samples and 400 for regional patches. Its
multiplier is 1 + 5 times activation + 0.2 times pressure in kPa. This
resists whole-belly drift between the two narrow tendon attachments. The
reported displacement is relative to the initial pose. Settle under gravity
first and subtract the reported vector baseline when isolating an extra load.

## Mechanics and limits

Each tick uses four equal substeps and eight sequential XPBD sweeps per
substep. A conforming prism split supplies signed tetrahedral volumes, edge
lengths, lumped mass and outward boundary triangles. The bulk energy uses
350 kPa times squared volume change divided by twice the reference volume.
Volume preservation is approximate. The solver rejects folded rest meshes,
collapsed cells and excessive motion. Inspect both whole volume ratio and
the smallest cell ratio at phase end.

Muscle activation from 0 to 1 increases edge stiffness up to tenfold at fixed
rest length. This models isometric stiffening only. In adult samples the
prescribed `pressure_kpa` from 0 to 20 multiplies the base stiffness by
1 + 0.4 times that value. This is an authored material law. There is no fluid
or circulation solver. All dimensions and coefficients are for prototyping.
No clinical interpretation or educational validation is implied.

A phase can move one kinematic sphere in local metres. Supply `sphere` with
`from_m`, `to_m` and `radius_m`. Start clear of material and keep successive
paths continuous. Omitting the sphere removes it. The object has no feedback
to a rigid-body world. Surface contact uses the nearest point on each
triangle with barycentric inverse-mass weighting. Opposing inner walls use
a 1.5 mm vertex-to-triangle separation within nearby axial stations.
Only the normal component is projected. There are no persistent cross-wall
attachments. Counts are solver projections, including repeated corrections.
`worst_residual_mm` reports remaining sampled overlap after sweeps. Discrete
contact can miss fast crossings, edge intersections or remote folds.

## Cost review

1. Only an explicit command runs the solver. Published clips use normal playback.
2. Scratch, velocities, edges and multipliers are reused. Only publication
   retains sampled frames.
3. Local f64 mechanics uses dense indices. Clip translation keys are f32.
4. Rest masses, edges, boundary and opposing candidates are built once per call.
5. At most 32 phases, 480 ticks total, 256 nodes and one sphere per phase.
   Opposing-wall pairs are restricted by topology. Contact work remains linear
   in candidate count per sweep.
6. No solver GPU work, filesystem access or readback. Publishing adds a rig.
7. Synchronous command execution can occupy the dispatcher for long studies.
8. No mutable cache survives a call. Scene mesh and animation budgets apply.
9. Validation and simulation precede publication. Existing edit guards and
   undo apply. No new scene, replay or network format.
10. One translation track per node trades key count for direct reproduction
    of simulated motion at tick boundaries. No runtime throughput claim.

## Trying contact and recovery

One way to reproduce the paired channel study is to move a sphere along +Y,
reverse the path and allow the walls to settle. The paths are expressed in
the local sample frame. Scene placement does not change them.

```json
{
  "source":{"kind":"adult_pelvis","target":"vaginal"},
  "gravity_m_s2":[0,0,0],
  "phases":[
    {"ticks":30,"sphere":{"radius_m":0.004,"from_m":[0,-0.009,0],"to_m":[0,0.042,0]}},
    {"ticks":30,"sphere":{"radius_m":0.004,"from_m":[0,0.042,0],"to_m":[0,-0.009,0]}},
    {"ticks":60}
  ]
}
```

For the anal channel use target `anal`, radius 0.005 and both endpoints at
Z 0.034. The deepest Y is 0.021. For transverse compression of the vaginal
walls, use the first source and replace the phases with

```json
[
  {"ticks":60,"sphere":{"radius_m":0.007,"from_m":[0,0.042,0.016],"to_m":[0,0.042,0.006]}},
  {"ticks":90}
]
```

This removes the object for the second phase. A nonzero `wall_projections`
value indicates a correction between opposing portions of the same wall.
The sphere is a mechanical input. Only the tissue boundary is baked into
the scene. `peak_volume_error` is the largest absolute fractional volume
error over substeps in a phase. `lowest_cell_ratio` is its minimum local
volume fraction, including transient deformation.

## Observations from direct MCP use

Local Metal release, default left long biceps, 153 nodes, 60 ticks loaded
then 120 unloaded. The initial end-only attachment model collapsed under
gravity. The distributed support above addresses that failure. The revised
results are specific to the stated resolution and coefficients.

| Force, gravity off | Relaxed at 60 | Activated at 60 | Both at 180 |
| --- | ---: | ---: | ---: |
| +Z 0.2 N | 1.281 mm | 0.213 mm | below 0.001 mm |
| +X 1.5 N | 5.509 mm | 0.865 mm | below 0.001 mm |

The second pair was published in a paused scene and captured on Metal at
ticks 0, 60 and 180. Across those two clips the peak absolute error in total
volume stayed below 0.014%. With default gravity, 60 settling ticks and
the first load, additional Z displacement was 1.285 and 0.211 mm respectively.
The worst local cell reached 69.2% of rest volume under gravity. Total
volume alone hides substantial local strain.

For the five regional samples the support accelerated at +4 m/s² along X
for 15 ticks between two 60-tick holds under gravity. Changes along X from
the first hold were -0.289 mm (thigh), -0.460 (gluteal), -1.083 (breast),
-0.091 (submental) and -0.189 (ear). Each probe returned within 0.001 mm
of its first X reading.

In the sphere studies the central spans went from 6 to 8.152 mm and
8 to 11.283 mm respectively, returning to 6 and 8 mm. Maximum sampled
residual overlap was below 0.045 mm. External compression triggered 169
wall projections and reduced the central span to 1.813 mm. The minimum
local cell ratio during the anal study reached 0.587. On the separate
pressure-sensitive sample, +X 0.05 N for 60 ticks without gravity moved
the probe 2.748 mm at 0 kPa and 1.156 mm at 10 kPa.

Local captures and numeric output are under `artifacts/soft-tissue/`.

## Watching the biceps oscillate

The short pulse below makes recoil easier to see than a sustained load.
Use `anatomy.soft_tissue` with the same left long biceps and fixed pose in
each take. Add a fresh publish id and the current revision to retain each clip.

```json
{
  "source": {"kind": "muscle", "bundle": "biceps_long_left"},
  "gravity_m_s2": [0, 0, 0],
  "damping": 2,
  "phases": [
    {"ticks": 4, "force_n": [0, 0, 3], "activation": 0},
    {"ticks": 86, "activation": 0}
  ]
}
```

The force acts for 4/60 s, giving a 0.2 N·s impulse. Keep activation fixed
during release. For the stiffness comparison change both activation values
to 1 and leave damping at 2 per second. For the damping comparison start
from the relaxed input and change only damping to 26 per second.

| Activation | Damping per second | Peak probe excursion | Distance along Z at tick 9 |
| --- | ---: | ---: | ---: |
| 0% | 2 | 26.8 mm | 14 mm |
| 100% | 2 | 4.2 mm | under 1 mm |
| 0% | 26 | 21.0 mm | 4 mm |

Peak excursion is the 3D distance from rest across solver substeps.
The last column is the absolute displacement from rest
along local Z, 83 ms after release. Both stiffness and distributed support
vary with activation. These experimental values illustrate the model.

The local video `artifacts/soft-tissue/biceps.mp4` uses the native clip
tracks in `swing.scene.json`. The external presentation renderer interpolates
between 60 Hz positions and fits a smooth surface through the eight
peripheral nodes of each ring. Fibre shading is illustrative. Both lanes
use the same scale. The slow replay pauses briefly at the end of loading.
