# Deformable materials

`materials.deform` is an opt-in, local MCP study. The caller supplies a block
and a short load history. Without `publish` the result is a measurement
only. Publishing creates ordinary animated meshes. Neither path registers a
gameplay update, adds a Rapier collider or changes an existing object.
Games that never request deformation construct no solids or contact pairs.

## An indentation study

Use the following arguments with `materials.deform`. Repeat with profile
`rubber` and leave everything else unchanged. Both probes start 4 mm below
the surface of the retracted sphere. Positive drive pushes down. A negative
drive pulls the press away. The final hold leaves the block free to recover.

```json
{
  "source":{
    "size_m":[0.16,0.08,0.12],
    "material":{"profile":"foam"},
    "mount":"base"
  },
  "gravity_m_s2":[0,0,0],
  "compression_gain":3,
  "press":{
    "start_m":[0,0.129,0],
    "stop_m":[0,0.082,0],
    "radius_m":0.045,
    "mass_kg":0.25,
    "drag_ns_m":35
  },
  "phases":[
    {"ticks":12},
    {"ticks":36,"drive_n":2},
    {"ticks":36,"drive_n":4},
    {"ticks":42,"drive_n":6},
    {"ticks":18,"drive_n":-6},
    {"ticks":66}
  ]
}
```

Use `reaction_trace:true` to record per-tick reactions and guided sphere
centres. For animation, add `"publish":{"id":"pad","expected_revision":0}`
with an unused id and the actual revision of a paused ordinary scene.
Set `include_press:true` to add the guided sphere in the same undoable
edit. An optional `position` places the assembly in the scene. Play or step
at 60 Hz. The clip is named `deformation`. Keep the input separately to
change a material or a load. Playback alone never runs the solver.

## Reading the result

The local origin is the centre of the base. X is width, Y is height and Z
is depth. Dimensions range from 0.01 to 1 m with largest to smallest ratio
at most 12. The 7 × 5 × 5 lattice has 175 points and 576 tetrahedra.
Each phase reports the following quantities.

- `shortening_mm` is the initial height minus the current 3D distance
  between the centre points of the top and bottom faces (`centre_span_mm`).
  It excludes rigid translation, rotation and the approach through air.
  Sliding can tilt the segment. Negative shortening means extension.
- `probe_delta_m` and `displacement_mm` measure a single point relative
  to its initial position. They include rigid motion.
- `press.travel_mm` includes the initial air gap. Compare
  `sphere_reaction.last_tick_n` with the drive along the axis after
  settling, away from the stops. Check `worst_residual_mm` for remaining
  overlap and `lowest_cell_ratio` for local collapse.
- `volume_ratio` is current volume divided by initial volume. Compression
  intentionally changes the volume of a compliant material.

## Mechanics and appearance

The profile selects illustrative elastic coefficients. They are authoring
values for this lattice, without empirical calibration. Underlying edge
stiffness is resolution dependent. Equal sizes and mounting make comparisons
easier to interpret.

| Profile | Density in kg/m³ | Edge stiffness in N/m | Bulk modulus in Pa | Velocity decay per second |
| --- | ---: | ---: | ---: | ---: |
| foam | 120 | 60 | 4,000 | 30 |
| rubber | 1,050 | 540 | 350,000 | 9 |
| custom | 10–10,000 | 1–100,000 | 100–10,000,000 | 16 |

A custom `source.material` takes `profile` set to `custom` and three required
numbers, `density_kg_m3`, `stiffness_n_m` and `bulk_pa`. Override `damping`
at the top level from 0 to 100 per second. The optional `compression_gain`
from 0 to 30 adds progressive resistance under compression. Zero is linear
at the edge level. Inside `source`, `top_reinforcement` multiplies stiffness
of edges lying in the top face by 1 to 20. An optional RGB `color` in 0–1
affects appearance only. The result includes the resolved material.

The default `base` mounting fixes the bottom face, with the probe at the
top centre. `free` removes all anchors. Add `backing_normal:[0,1,0]` for
a frictionless floor or use zero gravity for a free flight study. `end`
clamps the negative X face and moves the load probe to the centre of the
positive X face. For example, to bend a strip and then let it recoil, use

```json
{
  "source":{
    "material":{"profile":"custom","density_kg_m3":600,"stiffness_n_m":400,"bulk_pa":90000},
    "size_m":[0.16,0.05,0.06],
    "mount":"end"
  },
  "gravity_m_s2":[0,0,0],
  "phases":[{"ticks":60,"force_n":[0,-0.2,0]},{"ticks":120}]
}
```

## Optional plasticity

The following `materials.deform` request gives a foam block a persistent
dent. Repeat with `source.plasticity` omitted for the default elastic
response. Only the plasticity setting changes the mechanics in this pair.

```json
{
  "source":{
    "size_m":[0.16,0.08,0.12],
    "mount":"base",
    "material":{"profile":"foam"},
    "plasticity":{
      "yield_strain":0.035,
      "flow_per_s":6,
      "max_set":0.32,
      "compression_only":true
    }
  },
  "gravity_m_s2":[0,0,0],
  "compression_gain":3,
  "press":{"radius_m":0.045,"start_m":[0,0.141,0],"stop_m":[0,0.082,0],"mass_kg":0.25,"drag_ns_m":26},
  "phases":[
    {"ticks":10},
    {"ticks":48,"drive_n":2},
    {"ticks":48,"drive_n":5},
    {"ticks":24,"drive_n":-5},
    {"ticks":60},
    {"ticks":60}
  ]
}
```

- `yield_strain` (0.001–0.95) is the elastic deformation fraction at which
  an individual edge begins to yield. It is relative to its current natural
  length. A value of 0.035 means 3.5% strain in that edge. The applied force
  at onset depends on shape, mounting, the contact patch and other material
  parameters.
- `flow_per_s` (0.01–240) controls how quickly the natural length adapts
  beyond yield. A longer hold can produce a deeper dent.
- `max_set` (0.001–0.6) caps each change in natural length relative to that
  edge's **original** length, across the whole study. At the cap the spring
  can still deform elastically. The cap is independent of the existing
  cell collapse guard.
- `compression_only` defaults to false. When true, permanent changes only
  shorten edges. When false, sufficient tension can also lengthen them
  and reverse earlier shortening.

For each accepted substep of duration h, the solver measures edge length
d after contact and checks elastic strain d/L − 1 using current natural
length L. Within the yield interval ±y the target remains L. Outside it,
the target is d/(1−y) in compression or d/(1+y) in tension when enabled.
The update moves L towards the target by the fraction 1 − exp(−h ×
flow_per_s), then clamps L to the original length times 1 ± max_set.
The next substep uses this L for the elastic edge and compression law.

The original reference positions, mass, anchor positions and volume
constraints stay fixed. A change in natural lengths can leave residual
internal stress because the edge targets can be incompatible. The model
is a discrete approximation for authored effects. It has no plastic
volume law, fracture criterion or clinical calibration.

With plasticity enabled, each phase includes a `plasticity` report.

| Field | Interpretation at phase end |
| --- | --- |
| `edges_with_set` | Edges with absolute relative length change above 1e-9 |
| `edges_at_limit` | Edges within 1e-9 of either cap |
| `max_abs_set` | Largest absolute relative change of natural length |
| `last_max_set_rate_per_s` | Largest absolute change of set per second in the final substep |
| `last_max_speed_m_s` | Largest node speed in the final substep |

Measure residual deformation with `shortening_mm` after withdrawing the
press. Check that reaction, speed and set rate have settled, then compare
two unloaded holds. A short-lived elastic oscillation can also produce a
nonzero reading. Edge set and whole-block shortening are different quantities.

The updated lengths persist across phases in one call. A fresh command
starts from the original block. A saved clip retains the motion and final
shape for playback. It cannot resume a physical solve from that shape.

## Measurements in the local release

With the first recipe, both axial reactions reached 6.000 N at tick 126.
The two blocks used the same dimensions, anchors, press and gravity.
Several mechanical parameters vary together between profiles.

| Drive | Foam shortening | Rubber shortening |
| --- | ---: | ---: |
| 2 N | 10.80 mm | 1.25 mm |
| 4 N | 17.01 mm | 2.38 mm |
| 6 N | 22.29 mm | 3.37 mm |
| After withdrawal at tick 210 | <0.001 mm | <0.001 mm |

At 6 N the total volume ratios were 0.9613 and 0.9987. The lowest local
volume fractions were 0.672 and 0.954. The worst sampled residual overlap
stayed below 0.001 mm. A top reinforcement of 6 on the foam reduced
shortening to 21.30 mm. A separate sequence of 4, 8 and 12 N on the
unreinforced foam triggered the cell collapse guard before publication.
That refusal indicates a numerical limit of this model. It gives no
physical failure load.

The end-mounted strip moved 4.006 mm at the probe, then returned within
0.001 mm. With free mounting, zero gravity and a support acceleration of
1 m/s² along X for 12 ticks, the foam block moved 5.985 mm with zero
centre shortening. The original biceps at 0.2 N still measured 1.281 mm
relaxed and 0.213 mm activated. The paired wall example still recorded
169 opposing contact projections.

Local artifacts are under `artifacts/materials/`. The first part of
`materiais.mp4` uses offscreen captures of the reopened `blocks.scene.json`.
The second projects the centre layer of the recorded lattice onto XY.
It follows the original material points, including points moving out of
the plane. The numeric label uses the full 3D distance between endpoints.
Playback is slowed to 0.4× with holds at changes in drive.

### Indentation with and without plasticity

Both blocks in the plasticity example above use the same 80 mm starting
height, mass, stiffness, volume response, damping and guided press. The
table gives centre shortening at the end of each phase. Drive denotes
the applied force on the guided sphere. Motion and drag can make the
contact reaction slightly different.

| Tick | Drive or hold | Elastic | With plasticity |
| ---: | --- | ---: | ---: |
| 58 | 2 N | 10.804 mm | 12.681 mm |
| 106 | 5 N | 19.770 mm | 25.681 mm |
| 130 | Withdrawal complete | <0.001 mm | 7.102 mm |
| 190 | One second unloaded | <0.001 mm | 7.102 mm |
| 250 | Two seconds unloaded | <0.001 mm | 7.102 mm |

At tick 250, 116 edges retained a set and two reached the 32% limit.
Both unloaded holds ended with zero contact reaction, zero set rate and
maximum node speed below 1e-12 m/s on the plastic block. The minimum
local cell volume fraction across both studies was 0.687 and sampled
residual overlap stayed below 0.001 mm.

In a separate light-load study with the same block and no press, a
downward point force of 0.05 N for 60 ticks shortened the centre by
0.479 mm with plasticity both on and off. No edges yielded. After 120
unloaded ticks both returned within 0.001 mm of their original height.
The earlier elastic block and anatomical readings were preserved in the
local release.

Local files under `artifacts/materials/` include `plasticity-input.json`,
`plasticity.jsonl`, `plasticity.scene.json` and `plasticidade.mp4`. The
video pairs native captures from the reopened scene with a projection
of the centre layer drawn from the saved node tracks.

## Shared model and limits

`mechanics::deformable` takes a rest domain, elastic coefficients and
phase loads. [Anatomical studies](soft-tissue.md) supply their own
geometry, layer masks, opposing pairs, activation, pressure response and
measurements. Blocks have no distributed foundation. Both use the same
mass, volume, edge and contact solver, admission limits, reaction reports
and mesh publication. Discrete frictionless contact supports one prescribed
sphere or a force-driven guide. See the [compression controls](soft-tissue.md#compression-and-guided-contact)
for force limits, reaction interpretation and contact limitations.

This first object is an authored block. It does not convert arbitrary
meshes or separate a surface at rupture. Plasticity is exposed only for blocks.
A live gameplay integration would need explicit game and object switches,
bounded updates, collision coupling and resource release on disable.
It must preserve the ability to play ordinary clips independently.

## Cost review

1. Only explicit commands allocate the domain or advance mechanics.
2. Topology is built once. Positions, velocities and multipliers are reused.
   Full frames, press keys and per-tick reaction traces are optional.
   Only plastic blocks store a second f64 length per edge. No per-step
   allocation is needed for flow or measurement.
3. Mechanics uses f64 and indexed arrays. Mesh keys use f32.
4. Layer factors are resolved once per edge. Phase multipliers are
   resolved outside the solver sweeps. The plastic flow fraction is
   computed once for the fixed time step.
5. At most 32 phases and 480 ticks, four substeps and eight sweeps per tick.
   Sphere contact visits boundary triangles. Plane contact visits nodes.
   Absent contacts skip projection. No opposing pairs are built for blocks.
   Plasticity adds one edge pass per substep and one scan of edges and nodes
   per phase report. Disabled studies skip both passes.
6. No GPU, rendering or file access during the solve. Published clips incur
   normal scene storage and playback costs.
7. Synchronous calls can occupy the dispatcher until the study completes.
8. No persistent solver cache. The 256-node and 480-tick limits bound clips
   to 123,136 node keys including rest, within the mesh key budget.
   The optional set history is dropped with the solid.
9. Publication checks revision and identifiers, then applies validated
   assets and instances together. Existing save and replay formats apply.
10. The fixed grid keeps costs predictable. Sharp contacts and very soft
    or very stiff inputs can require finer resolution. A rejected load or
    unstable solution leaves the scene unchanged. No real-time rate is implied.
