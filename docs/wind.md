# Spatial wind and free aerodynamic meshes

Implementation contract for EAF-213, authorized on 2026-11-03. Wind is a
velocity field, in meters/second, evaluated at a position and simulation time.
Free meshes carry their own momentum and orientation; no prescribed flight
paths, random per-frame pushes or sinusoidal replacement of rigid motion.

## Trees in strong wind

[Generated wood](plant-contact.md#bending-from-the-graft-to-the-tip) reads
the same field as grass and other receivers. A nearby surface tree integrates
distributed wind and local contact along its tapered axes. Distant plants
use the material’s reduced bending powers. Both paths ease the load as the
crown aligns with strong wind and allow more lean than in a breeze. Use
the live **Vento** controls or the gameplay `wind` command to vary the field.

The wind system supplies velocity over time. The plant stores the resulting
load, so it can distinguish a short lull from prolonged calm without a gust
flag. A constant flow holds the lean. The response time for rising pressure
is 0.18–0.55 s, depending on the bending mode. Unloading takes 1.5–2.7 s
per exponential time constant. After one second of calm the slow mode
retains about 69% of its load and the fast mode about 51%. These are
pressure fractions. The resulting bend also depends on the wood and taper.

Nearby rods sample the field at their roots. Reduced geometry samples a
16 × 16 grid at 24 m spacing. Beyond that grid the field snapshot supplies
the uniform flow, including temporal gusts and transitions. Local vortices
and turbulence remain spatial effects within the grid. The renderer caps
the **slope** of the trunk's deflection and integrates it over height.
Branch reach affects only the additional limb bend. A tapering crown
therefore cannot lower the cap on the upper trunk. The same curve drives
distant cards. On a seek backwards or a gap longer than eight seconds,
the grid starts from the current pressure.

## One world wind

The scene's `wind` document (`Scene::wind`, `Wind1`) supplies the original
field. Gameplay can change the world field and add local emitters. Consumers
share the resulting velocity field and simulation clock (`tick / 60` seconds).

- **Simulation**: free aerodynamic bodies and the botanical XPBD opt-in sample
  `Simulation::wind.field` (an immutable `Arc<CompiledField>`).
- **Planet**: the planet environment no longer carries a field. Since
  environment version 3, `environment.wind` holds only `origin` (the tangent
  frame whose local coordinates the world field uses on that planet) and
  `grass_response`. A version 1 or 2 file with `wind.field` is refused with a
  migration message; `scripts/migrate_planet_wind.py ENV SCENE` moves the
  field into the scene and bumps both versions. Groundcover masks are keyed on
  the environment, so run `PreparePlanetGroundcover` again after migrating.
  The groundcover bend envelope no longer depends on the field: it uses the
  response's saturation (`wind::grid::GRASS_BEND_LIMIT`, 0.45 m per metre of
  blade height), so later wind edits never stale a prepared mask. A planet
  without `environment.wind` has no frame for the field: its grass stays
  still and `inspect` says so.
- **Network**: the original field travels with visual content (since content
  version 19). Protocol 18 carries gameplay changes. Clients evaluate the
  field on the replicated tick. Free aerodynamic bodies run on the host only; since protocol 13
  each replicated frame carries their rigid poses (mesh instance index,
  millimetre position, quaternion in 1/32767 steps; a delta sends only bodies
  that moved since the client's baseline), and clients draw the content's
  instances at those poses (`meshes::Frame::update_posed`, the same path the
  local view uses). With relevance on, a client gets the bodies within its
  radius; moved poses cost a row of the byte budget, the nearest first, and
  one that does not fit keeps the pose the client has. A body that leaves the
  radius stays where the client last saw it. Clients draw the bodies on the
  same delay as other replicated actors (`interpolation::DELAY_TICKS`, 7
  ticks): position linear and rotation slerped between the two frames
  around the drawn host tick, held at a jump over 8 m. Clients do not collide
  with the bodies. `scripts/verify_wind_network.py` hosts wind-leaves (release
  host at 60 Hz, debug client) and checks that a client sees the leaves move
  and that the drawn pose changes between snapshots.
- **Rendering**: the world wind GPU grid below.
- **[Fog, steam and smoke](mist.md)** use local wind samples for atmospheric transport.
- **Particles**: an emitter that lists the `wind` module (below).
- **Hair**: a groom with `wind_response` > 0 (below).

The wind is data that every world has; nothing moves with it unless it opts
in. Grass opts in through `environment.wind.grass_response`, a particle
emitter through its `wind` module, a groom through `wind_response`, a mesh through a free aerodynamic body or
the botanical opt-in. An emitter without the module, or a mesh without a body,
ignores the same wind.

### Particles

A source of version 2 may add `{"kind":"wind","response":r,"steps":n}` to an
emitter (`response` per second in `[0,64]`, `steps` in `1..=16`, default 4).
On top of its authored motion the particle picks up a velocity `u` that starts
at zero and relaxes toward the air at the particle, `du/dt = r (w - u)`. Its
life is cut into `n` spans; each holds the air sampled once at the span's
midpoint (predicted position, the field at the particle's birth time plus its
age) and is integrated exactly. The result stays a pure function of the tick:
seeking, preview and captures are exact, and clients evaluate the same field.
Particles sample the field directly (CPU, analytic backend), not the GPU grid,
so effects far from the camera feel the same wind. `particles inspect` counts
`wind_samples` per frame. `scripts/demo_wind_smoke.py` builds
`examples/wind-smoke.scene.json`: two smoke plumes in one breeze, only one
with the module.

### Hair

`Groom.wind_response` (per second, `0..=120`, default 0; scene 154) opts a
groom's swinging strands into the world wind. Each drawn frame the field is
sampled on a 3 x 3 x 3 lattice over the hair's box at `tick / 60` and
interpolated per simulated point; the point's velocity is dragged toward the
air relative to its own motion, implicitly, `v' = (v + c w dt) / (1 + c)` with
`c = response dt`, so no response can blow up. The existing pull toward the
groomed shape and the rule that keeps strands out of the body still apply.
The swing is presentation only, as before: simulation, checkpoints and
replays are unchanged, the wind input is a function of the tick, and the
swing state steps once per drawn frame. `creature report` lists each hair
attachment's mean tip and `hair_wind_samples`. The editor Vento panel has a
Cabelo section that regrows a groom with a new response through
`creature groom`. `scripts/demo_wind_hair.py` publishes the female base,
binds a standing creature, grows long hair and checks the tips under a gale.

### Gameplay control

In an authoritative Rust game, read the current destination, edit any field
parameters and submit one new target. The duration is in simulation seconds.
The following calls illustrate separate gameplay events.

```rust
use ignis::wind::{Preset, Target};

engine.control_wind(Target::Preset {
    preset: Preset::Breeze, heading_degrees: 90.0,
}, 2.0)?;

let mut field = engine.wind_target().clone();
field.mean = [6.0, 0.0, -2.0];
engine.control_wind(Target::Field { field }, 1.0)?;

let (wind, now) = engine.world_wind();
let air = wind.sample(glam::DVec3::new(2.0, 1.0, 0.0), now);
engine.control_wind(Target::Scene, 3.0)?;
```

`world_wind()` returns an immutable evaluator and its current time. Keep it for
repeatable queries at explicit seconds or acquire it again after a command
or a tick to include new changes and live emitter poses. `mean_at(seconds)`
gives the blended mean before gusts and spatial terms. `at_time(seconds)`
prepares a batch for many positions. `sample_field` on that batch excludes
local emitters. `sample` includes them once.

Use `Command::Wind` with `Operation::Control` through the service in an editor
or network session. The MCP tool `engine_command` accepts the same request.

```json
{"command":{"op":"wind","operation":{
  "op":"control","duration_seconds":2.0,
  "target":{"kind":"preset","preset":"gale","heading_degrees":90}
}}}
```

A field destination replaces the complete field. Omitted channels use calm
defaults. To adjust just one channel, copy `runtime.target` from `wind inspect`
and edit that field. The vector length is speed in m/s, with positive Y up.
For a horizontal heading θ from +X toward +Z, use `[speed cos θ, 0, speed sin θ]`.

```json
{"command":{"op":"wind","operation":{
  "op":"control","duration_seconds":1.5,
  "target":{"kind":"field","field":{
    "mean":[4,0,0],
    "gusts":[{"amplitude":[2,0,0],"period_seconds":6,"phase_radians":0}],
    "turbulence":{"seed":7,"modes":8,"rms_speed":0.5,
      "min_wavelength":4,"max_wavelength":30,"advection":[4,0,0]},
    "jets":[{"origin":[0,1,0],"direction":[1,0,0],"transverse":[0,0,1],
      "speed":3,"width":2}],
    "vortices":[{"center":[5,0,0],"axis":[0,1,0],"velocity":[0,0,0],
      "radius":4,"half_height":6,"peak_swirl_speed":5,"updraft_speed":1,
      "start_seconds":0,"fade_seconds":1}]
  }}
}}}
```

Return to the original scene field with the same operation.

```json
{"command":{"op":"wind","operation":{"op":"control","target":{"kind":"scene"},"duration_seconds":2}}}
```

- The Vento panel selects gameplay controls during Play. In pause, use
  **Controlar durante o jogo** to choose between runtime and authoring.
  A nonzero duration starts one transition when a drag ends. The advanced
  document editor remains authoring-only. Scene files, undo history, density,
  substeps, body poses and local emitters are independent of `control`.
- `wind inspect` keeps the original `document` and reports `playing`,
  `clock_seconds`, `runtime.mean_mps`, destination, transition weight, start
  tick, remaining time and retained history. Use `wind sample` with
  `positions` and `time_seconds` for actual velocities at a particular time.
  Presets are `calm`, `breeze`, `gale`, `storm` and `whirlwind`.
- Zero or omitted duration takes effect immediately. Positive durations up
  to 1e9 seconds use `u²(3−2u)` for clamped elapsed fraction u. Each complete
  velocity field evolves at the queried world time, including seeded modes,
  gust phases and absolute vortex start times. The spatially uniform weights
  preserve the divergence-free world field and its speed bound. Opposing
  means can pass through zero. Interrupting a ramp fixes its weights at the
  command tick and blends that mixture toward the next target. Velocity is
  continuous at a smooth retarget. Its time derivative may change.
- The simulation retains up to 32 changes for recent lookback, including
  particle motion. When full it can compact through a completed transition.
  Earlier samples may then differ. If all changes are still needed, finish
  the transition or make an instant switch. Replay from an earlier tick for
  older history. Queries use the current local emitter set and resolved
  anchors. They do not reconstruct removed emitters or earlier anchor poses.
- Every field must pass ordinary validation. Aerodynamic admission reserves
  the sum of participating field terms during a fade against the 4M budget.
  Local emitters keep their own quota. The editor checks the active opt-in
  botanical point budget including emitters. Rendering costs grow with the
  number of overlapping fields. Grid resolution, frame-dependent hair and
  plant springs remain presentation approximations.
- Recorded execution stores each admitted command in tick order and includes
  the change history in the runtime digest. Checkpoint 10 and portable save 7
  carry optional `wind_history`. Absence means the original scene wind.
  Replay 152 retains its existing command envelope. Older binaries cannot
  consume the new commands or populated history. Reset discards the changes.
  Ordinary pause, size and planet persistence restrictions still apply.
- Protocol 18 requires matching peers. Only the host changes world wind.
  Full frames carry the history, deltas reuse the acknowledged prefix and
  transmit the changed suffix separately from local emitters. The 1 MiB
  replica frame limit still applies. `inspect_multiplayer_client.world_wind`
  reports the replicated mean, time and changes. The visual content retains
  its original field even when the scene started calm.

#### Direct gameplay demonstration

On macOS arm64 release `7b189f275c5a9549`, MCP opened
`examples/wind-leaves.scene.json` with its 64 aerodynamic bodies. While
playing, a local jet named `fan` and a mean of [4, 1.5, 0] m/s started at
tick 0. A 30-second transition toward `gale` at 90° began at tick 392.
At tick 612 the return to the scene started with a 15-second duration.

| Tick | Mean velocity (m/s) | Observation |
|---:|---|---|
| 612 | [3.835347, 1.438255, 0.493959] | Same before and after the interruption, Play active, scene revision 1 |
| 875 | [3.044216, 1.450991, 0.392068] | Paused for persistence. Both save formats restored the same 20.6274% weight and jet |
| 1512 | [0, 1.5, 0] | Original mean, no pending transition, jet still live |

The recorded replay reported `matched`, `wind_matched` and `runtime_matched`
at tick 1512. The first body's position and load also matched after resuming
the native checkpoint and stepping 637 ticks. The local replay and saves
are under `artifacts/wind/control/`.

A separate loopback host with relevance enabled started calm. The client
could not submit a change. It received a gale, a full field with all channels,
and the local jet. At replica tick 1303 the client's probe and the host's
sample at [0, 0, −2] m both gave [3.683319, −0.161396, −5.205995] m/s.
Restoring calm left the jet's [0, 0, −5.76] m/s at that point. This exercise
covered the typed commands and replication. Visual and artistic acceptance
of the editor and vegetation remains separate.

### Authoring tools

- `wind preset {preset, heading_degrees}` writes a named field (`calm`,
  `breeze`, `gale`, `storm`, `whirlwind`) with its mean toward the heading
  (degrees from +X toward +Z); `wind set_field {field}` replaces only the
  field. Both keep the free bodies, need a paused world and validate first.
- The editor Vento panel shows the presets, per-component controls (mean,
  gusts, turbulence, currents, vortices) that send `set_field`, the JSON
  document as an advanced mode, and save/load of `.ignis-wind` sources.
- `set_debug_view {wind: true}` (also in the panel and the View menu) draws
  arrows of the world wind on a 17 x 17 lattice around the camera's target,
  one metre above it, spaced by the view distance; length and colour (blue to
  red) scale with the fastest arrow. `scripts/verify_wind_tools.py` checks the
  tools over MCP.

`Wind replace` works in the planet runtime too (paused); the reset re-enables
the planet with the new world wind. Botanical LODs stay on while free bodies
fly: aerodynamic overlays find their draws by instance id, and free bodies
cannot be botanical parts.

### Emitters (gameplay wind)

Emitters are local air sources that live in the simulation, not in the
authored field. They are added to the world field everywhere it is sampled,
so free bodies, particles (`wind` module), hair, the GPU grid and the debug
arrows react to them with no change in the consumers. Each consumer still
opts into the wind as before.

- **Shapes** (`src/wind/emitters.rs`):
  - `jet` blows from a nozzle along the anchor direction, from a cylinder
    (`spread_degrees` 0) to a cone. It takes `speed`, `nozzle_radius`, `range`,
    a radial profile `(1 - (r/R)^2)^radial_falloff` and an axial profile
    `(1 - (a/range)^2)^axial_falloff`. A cone also slows as it widens, by the
    factor `nozzle / radius`. Negative speed draws air in.
  - A jet with `ground {reach, thickness}` spreads over the first fixed or
    kinematic surface its axis meets within `range`, found by a ray each
    tick. Above the surface the free jet fades out over `thickness`. Along
    the surface the air flows outward as a wall jet: it grows from the
    impact out to the jet radius, falls as `radius / r`, thickens with
    distance and ends at `reach`. This is the downwash of a landing craft.
  - `pulse` is a front that leaves the anchor at `front_speed`. Its shell is
    `thickness` wide and pushes air outward at `peak_speed`, which falls to
    nothing at `reach`; the emitter ends there. With `form: sphere` it is an
    explosion; with `form: ring` it expands in the plane across the anchor
    direction. Negative speed pulls air in.
  - `ring` is a smoke ring: a toroidal vortex of `ring_radius` whose core
    (`core_radius`, at most 0.9 of the ring radius) swirls at `peak_speed`. It
    travels along the anchor direction at `travel_speed`, and air flows
    forward through its hole. Its velocity is the curl of `psi e_phi`, with
    `psi = C (rho/R) w(q)` and `q` the distance to the core circle, so it is
    divergence-free. Inside the core `w` is smooth; outside it falls like
    `ln(L/q)`, so speed falls like `1/q` as around a thin vortex; a taper takes
    it to zero at `L = 2R`, which covers the hole.
  - `wake` drags air behind a moving anchor (`drag`, a fraction of the anchor
    speed) and pushes it out of the path (`push`), within `radius` and
    `length`; nothing moves while the anchor stands still. The anchor speed
    is the pose change over the last tick, clamped to 100 m/s.
- **Divergence.** Only the ring is divergence-free. Jets, ground spreads,
  pulses and wakes push air with no return flow. Consumers read velocities
  only, so the missing return flow does not show. `wind sample` measures
  it.
- **Anchors.**
  - `point {position, direction}` is fixed in scene coordinates.
  - `entity {entity, socket?, offset, direction}` follows an entity's pose
    every tick: NPCs turn with their facing, bodies with their rotation,
    forward is -Z, and a mechanics socket adds its offset.
  - Jets and wakes follow their anchor. Pulses and rings start from it and
    travel freely.
  - When an anchor entity dies or leaves the world, its emitter fades out
    where it was.
- **Life.** `duration_seconds` (absent means until stopped) and
  `fade_seconds` give a smooth onset, end and stop.
- **Budget.** A world holds at most 32 emitters, each one term of
  `sample_work`, and speeds stay within 200 m/s.
- **Commands.**
  - `wind emit {emitter}` starts an emitter, or replaces the live one with the
    same ID. `wind stop {id?}` fades out one emitter, or all of them.
  - Both work while playing, are recorded for replays
    (`RuntimeCommand::Wind`) and refuse invalid input before changing
    anything.
  - `wind inspect` lists the live emitters with their resolved pose, anchor
    velocity and ground hit.
- **State.** Live emitters are simulation state: native checkpoints
  (version 10) and portable saves (version 7) carry them, and a replay
  re-admits each recorded emit and stop at its tick.
- **Programs.** Programs version 23 add the `wind` effect: `{kind: wind,
  shape, attach, offset, direction, duration_seconds, fade_seconds}`, with
  `attach` one of:
  - `point`: at the delivery point, along the delivery direction;
  - `caster`: on the caster, following it;
  - `targets`: on each target, up to 8, following them.

  The emitter ID is `program.stage.execution` (plus the target), so a stage
  that fires again restarts its emitter. A shock-wave ability is a pulse at
  the point; a blower held as a channel is a jet on the caster.
- **GPU.** The 6 m grid is too coarse for a one-metre jet. `render_wind`
  therefore uploads the active emitters nearest the camera, up to 16, as
  rows in the render frame. `wind_at` in `render_wind.wgsl` evaluates them
  for every sample, adding them to the grid, and the grid leaves those
  emitters out. Any shader that calls `wind_at` sees them; planet grass
  (`field_bend`) does with no change of its own. Emitters past the 16
  nearest stay in the grid at its resolution. `gpu_grid` stats report
  `shader_emitters`.
- **Planets.** Emitter poses are kept in field coordinates. On a planet the
  simulation frame is mapped through the environment's wind frame, so
  anchors and ground probes resolve locally and sample correctly.
- **Network.** Protocol 16 sends the live emitters in each frame, as CBOR,
  whenever they differ from the baseline; a delta sends one byte when they
  have not changed. Clients add them to the content's field for particles,
  hair and the GPU grid. A host can run `wind emit`, `wind stop`, `wind control`
  and `wind inspect`. Scene edits stay offline.
  `inspect_multiplayer_client` lists the emitter IDs and probes the
  client's composed field two metres along the first emitter.
- **Editor.** The Vento panel's "Fontes de vento (gameplay)" section emits
  sample emitters on the selected entity: blower, downwash, wake, pulse and
  smoke ring. It lists the live emitters and stops them, through the same
  commands.
- **Demo.** `scripts/demo_wind_emitters.py` checks:
  - a downwash finds the floor and spreads the leaves outward along it
    (capture with arrows);
  - a wake on a walking player moves the leaves beside its path, compared
    with the same walk without it;
  - a blower anchored to an entity clears the settled leaves of wind-leaves
    in its cone and no others;
  - an exact checkpoint continuation, a portable save and a replay;
  - a program pulse pushes leaves outward;
  - a smoke ring has no divergence, blows through its hole and moves only the
    plume that opted into the wind.

### Local refinement around obstacles

Use **F6 → Vento → Interferência no vento** or the gameplay methods
`Engine::wind_refinement` and `Engine::set_wind_refinement`. The session
override takes precedence over `wind.adaptive` in a scene or a saved
`.ignis-wind` document. With neither setting present, an interactive mist
bank enables local wind automatically. Explicitly enabling it keeps it
available independently of mist. Disabling the layer clears its history.
Use the existing paused wind document replacement for persistent edits.

Examples for the `wind` operation of `engine_command` follow. Each settings
object replaces the whole override. Omitted fields take their defaults.
Use `inspect` to read the effective settings before changing one property.

```jsonl
{"command":{"op":"wind","operation":{"op":"set_refinement","settings":{"enabled":true,"budget":12288,"hz":20,"reach_m":32,"persistence_s":1,"player":{"spacing_m":0.1,"radius_m":2,"priority":8},"objects":{"cart":{"spacing_m":0.5,"radius_m":3,"resistance":0.8}}}}}
{"command":{"op":"wind","operation":{"op":"inspect"}}}
{"command":{"op":"wind","operation":{"op":"set_refinement","settings":null}}}
```

The four profiles are `player`, `dynamic`, `fixed` and `tree`. Entries in
`objects` take precedence by body or local tree instance ID. Each entry is
a complete profile. `interfere` controls air deflection and `refine` requests
extra samples. An obstacle can divert air at the coarsest spacing or
request finer samples without adding a force. Turn both off to opt out.
Wind reception remains a property of each consumer. `resistance` ranges
from 0 to 1 and `priority` from 0 to 255, highest first.

* Tiles cover 2 × 2 m in the world's wind frame. Requested spacing rounds
  up to 10, 20, 50 or 100 cm. Overlapping requests share the finest
  requested spacing. Each tile contains its own border nodes. Velocity
  corrections are horizontal with a smooth height envelope per column.
  Vertically stacked obstacles share the strongest envelope. This is a
  near-ground approximation without a pressure solve or lift model.
* Profiles request 0.5–8 m around the obstacle. The first player, first
  available body or world origin determines the active neighbourhood
  (4–96 m). The camera and render LOD never move it. Fixed local bodies
  use axis-aligned extents, tree roots use trunk proxies. Ecological
  trees use a shared profile. Arbitrary triangle meshes need a body.
* The field keeps up to 128 nearby contributors, 12 per tile, 256 tiles
  and 512–16384 nodes. Priority, distance and tile coordinates determine
  allocation. Under load the engine coarsens or drops tiles. Vacated
  tiles retain decaying motion where budget allows. Persistence ranges
  from 0.1 to 6 s. Updates run at 5, 10, 15, 20 or 30 Hz on simulation time.
  `inspect.refinement.stats` reports node count, limited tiles, update time
  and peak time including static indexing. Timings are diagnostic only.
* `Engine::world_wind()` returns the current immutable snapshot. Use
  `sample` at the current `clock_seconds` for probes including local motion.
  Other MCP sample times use the background wind. With active tiles,
  **Exibir vetores de vento** displays a 4 m patch around the primary
  body. Grass, presentation consumers of the snapshot and interactive
  fog sample shared corrections. The fog uses the integrated displacement
  for fine detail between its coarse transport samples.
* The near field is local transient state. The rigid solver, authoritative
  volume inventory, network packets and gameplay contact events keep
  their existing inputs. Session overrides and residual motion are not
  serialized into checkpoints. Authored settings persist with the scene.

### GPU wind grid

When a surface field or planetary grass needs it, the renderer samples the world wind on a fixed grid around the
camera (`src/wind/grid.rs`) and uploads it as a shared resource
(`src/render_wind.rs`, `src/render_wind.wgsl`):

- 64 x 4 x 64 cells, 6 m apart horizontally (378 m across, past the farthest
  grass) and 8 m vertically, layers centred on the camera height; the corner
  snaps to whole cells so a moving camera keeps sampling the same points.
- Velocities in the render frame (simulation local coordinates; the current
  anchor on a planet), `vec4<f32>` each: 256 KiB for the broad field plus a 128 B uniform. The shared buffer
  reserves another 528 KiB for the refinement directory and nodes.
- Rows are sampled in parallel on the CPU, deterministically; a frame with the
  same field, time, placement and corner reuses the upload. A calm world
  (default field) uploads an inactive grid and samples nothing.

Consumers add `render_wind::layout` as bind group 2 (`render_wind::GROUP`),
prepend `render_wind::SOURCE` to their shader and call `wind_at(position)`
(trilinear, clamped to the grid edge, zero without wind). The layout is fixed
and every consumer declares its pipelines in its own warmup, so no pipeline is
compiled in play. Planet grass is the first consumer: `field_bend` reads the
grid at the blade root, rotates it into the grass frame and applies the
saturated response `s r / (1 + s^2 r / 0.45)` per horizontal unit vector.

`wind inspect` reports `clock_seconds` and `gpu_grid` (shape, spacing,
extent, sample count, GPU bytes, field terms per frame and whether the grid is
active and where it is placed). Renderer diagnostics (`capture` with
`profile`) report `world_wind`: corner, refreshes, reuses, field terms and the
last sampling time in milliseconds.

## Model and alternatives (before implementation)

A global Navier–Stokes discretization would require a spatial resolution,
pressure boundary conditions and persistent fluid state for the whole active
domain. That is a different feature from a bounded procedural wind field.
Here we choose an analytic, divergence-free external field and one-way coupling
to dilute rigid surfaces. Their displacement of air is neglected. Currents do
not spontaneously collide, shed wakes or generate weather. A future local
fluid solver can implement the same velocity sampling boundary.

The field combines a mean flow, smooth temporal gusts, transverse Fourier modes
with seeded phases, shear currents and compact vortices/updrafts. The Fourier
polarization is perpendicular to its wavevector. Local events are constructed
as curls of compact vector potentials: localization is applied to the potential,
not multiplied onto the resulting velocity. Therefore the analytic field has
zero divergence, including its return flows and event boundaries. The spectrum
is a finite authored approximation, not a resolved turbulent energy cascade.
Compact events use `f(s)=exp(-s/(1-s))` for ellipsoidal squared radius `s<1`,
and zero outside. This potential is C-infinity at the support boundary. Swirl
normalization uses its analytic speed maximum at `s=1/sqrt(3)` in the central
plane. Updraft is the curl of `.5 U×r f`, including the necessary return flow.
Finite lifetimes use `exp(4-1/(q(1-q)))`, `0<q<1`; persistent onset uses the
normalized exponential smooth step. Their endpoint derivatives also vanish.
Time-only phases, event centers and envelopes are prepared once per
substep/query batch. A single field fits inline. A blend allocates temporary
storage per batch, shared by all spatial samples. Reproducibility is
validated within the same build/platform; transcendental evaluation is not a
bitwise cross-architecture contract.

The free-body model uses explicitly authored triangular aerodynamic midsurfaces,
separate from the visible mesh. This avoids double-counting the two sides of a
closed leaf. Uniform areal mass integrates triangle area, center of mass and the
full inertia tensor analytically. The convex hull of the extruded aerodynamic
panels is the collision envelope; concave objects need separate convex pieces
in a future extension. Visible geometry can be more detailed than this physical
profile. These approximations must remain visible in inspection/docs.

At three barycentric quadrature points per panel, relative airflow includes
linear and angular body velocity. A passive anisotropic pressure/friction law
acts along the surface normal and its two material tangent axes:

`F_i = (rho A C_i / 2) |u_i| u_i d_i`.

For a point at offset `r`, apply the same impulse to linear momentum and angular
momentum (`r × impulse`). Each scalar drag update is solved implicitly in closed
form using its full translational/rotational effective inverse mass. This avoids
force caps and explicit drag instability on light leaves. Directional operators
are split in a palindromic order; backward Euler remains first order, and step
refinement must demonstrate convergence. Gravity, rigid rotation, CCD and real
contacts use the existing Rapier backend. Aerodynamic evaluation is f64; backend
state/contact arithmetic remains f32. This is a quasi-steady thin-surface model,
not resolved boundary layers, calibrated flutter, cloth or a general CFD solver.
Inertia must be positive definite with condition number at most 1,000,000 for
this backend; numerically unrepresentable extruded collision hulls are rejected.

## Performance preflight

- Compile modes, triangle quadrature, mass/inertia and convex shapes at scene
  admission. Share mesh geometry; never rebuild it during a physics tick.
- Bound bodies, panels, modes, events and the product of samples/substeps/modes.
  No mesh-world raycast or unbounded obstacle search per aerodynamic sample.
- Reuse compiled arrays and body handles. Sampling allocates nothing and takes
  no locks, I/O, network or GPU readback. Report actual admitted work counts.
- Existing scenes without this component retain the original one-step physics
  path. Active aerodynamics substeps the shared contact world deliberately;
  this cost is explicit and must be measured, not advertised as free.
- Aerodynamic geometry is resident even for a unique static mesh. Rendering
  overrides only the bound rigid poses, keeping authored instances, geometry
  generations and unrelated static object bounds intact. No whole-scene
  projection/copy or per-frame retessellation is introduced by moving leaves.
  Contact cost still scales with active bodies; no forest-scale physics claim.
- Persist authoring in a versioned scene component, reset it through ordinary
  edits/undo, replay from initial primaries, and preserve live body primaries in
  native/portable saves. The network authority simulates free bodies.
- All controls leave through the shared typed dispatcher/MCP, including the
  editor. Automated numerical/integration evidence and human acceptance differ.

References: [Curl-Noise for Procedural Fluid Flow](https://www.cs.ubc.ca/~rbridson/docs/bridson-siggraph2007-curlnoise.pdf),
[OmniAD](https://visualcomputing.ist.ac.at/publications/2015/OmniAD/).
The implementation does not reproduce OmniAD's fitted coefficient database.

## Equations and numerical contract

For each triangular panel with vertices `a,b,c`, area `A` and constant areal
density `mu`, the first moment is `mu A (a+b+c)/3`. Its raw second moment is
`mu A ((a+b+c)(a+b+c)^T + aa^T + bb^T + cc^T)/12`. Sum all panels and optional
point ballast, accumulating about a nearby reference to avoid cancellation;
subtract `m cc^T` about the combined center. Inertia is
`trace(S) I - S`, with the exact through-thickness contribution of each panel's
uniform extrusion. Body scale scales lengths and inertia, while sheet and
ballast masses remain the explicitly authored masses.

The pressure model's normal axis comes from the panel winding; the first edge
defines its longitudinal material tangent. The remaining tangent is their
cross product. Normal pressure and the two directional friction coefficients
are nonnegative and act on their respective relative-velocity components.
Thus each operator is passive. This is an anisotropic surface model, not a
fitted airfoil polar; do not interpret its coefficients as universally
calibrated leaf aerodynamics. Curved/folded profiles do not currently shadow
one another aerodynamically.

With `u = d·(v_air - v_body - omega×r)`, effective inverse mass is
`k = 1/m + (r×d)^T I_world^-1 (r×d)`. For `c = rho A C/2`, timestep `h`, solve
`u_next + h k c |u_next| u_next = u` through the rationalized positive root:

`u_next = 2u / (1 + sqrt(1 + 4 h k c |u|))`.

The impulse is `h c |u_next| u_next d`; its torque impulse is exactly the cross
product with `r`. Every scalar operator reduces relative slip and, in still
air, cannot increase kinetic energy. Splitting, rotating geometry, field
variation and contacts introduce integration error; timestep refinement is
still required. The method has no force cap or assigned terminal velocity.
Normals and inertia rotate with the actual body; Rapier gyroscopic forces are
enabled. Three barycentric points integrate degree-two functions exactly, but
nonlinear airflow loads are still quadrature approximations.

`Scene116`, `replay126`, `Wind1`; native checkpoint3 and portable PSV1 retain
their outer envelopes with the new scene contract. Field coordinates are the
ordinary scene's local coordinates, or the planet environment's wind frame
in the planet runtime (see "One world wind"). The diagnostic `sample` command admits finite positions
within +/-1,000,000 meters and a finite simulation time. A conservative global
speed envelope must fit 300 m/s; invalid fields are rejected, never clipped.
This numerical domain does not establish a compressible/transonic model.

Admission budgets: 256 bodies, 256 panels/body, 4096 total panels, 64 turbulence
modes, 16 gusts, 16 shear currents, 32 compact events, 1..16 substeps. The product
`3 * panels * substeps * (1 + modes + gusts + currents + events)` must not exceed
4,000,000. It counts field work, not the cost of the contact solver. All active
bodies are simulated, regardless of camera visibility.

## Shared controls and demonstration

The native **Vento** panel and MCP use `Command::Wind` with `Operation`:
`inspect`, `sample`, `replace`, `open`, `save`, `load`. Full replacement and
ordinary `SceneEdit::SetWind` are validated with the whole scene before commit;
undo/redo use the existing scene transaction. Source files use `.ignis-wind`.
Body `instance` names must resolve to independent, static visual instances.
Remove static collision, attachments, animation, object grouping, plant
connections or botany ownership before binding the instance as a free body.

Botanical XPBD sessions can opt into `settings.use_scene_wind=true` at start.
The session samples the simulation's live field (world wind plus gameplay
emitters) at each material point. The field is handed over before every step,
so emitters that start, move or stop reach a running session. (Editing the
scene wind changes the scene revision, which still ends the session.) The admission budget is 4M point-field work.
`scripts/demo_wind_botany.py` bends a session's plant with a leaf blower.
Existing constant-vector sessions
retain their legacy behavior. The botanical session retains its existing
effective area/mass drag proxy; it does not acquire the free-body surface model.
This does not enable whole-forest gameplay
deformation or automatically detach leaves from a botanical source.

```sh
python3 scripts/demo_wind.py
target/release/ignis --root . --scene examples/wind-leaves.scene.json --continuous
# Press P to run; R resets. Or open the same scene with --editor.
python3 scripts/verify_wind.py
cargo test --locked --release --test wind
```

The demonstration has 64 independent leaf meshes sharing one visible asset,
each with two aerodynamic triangles, a small stem ballast and its own rigid
state. It combines spatial shear currents, advected turbulence, an eight-second
vertical gust and horizontal components that turn over sixteen seconds, plus
a weaker ascending vortex with a smooth onset. Three thin posts are two-meter
world references. The camera includes the lifting region, and the floor is
wide enough for the measured dispersion. Leaves rise, translate, change course
and settle during weaker phases; subsequent gusts can lift them again. They
can disperse beyond the fixed camera over a long session; R starts the example
again. This is an authored example, not an identified species or an emergent
meteorological simulation.

### Correction after native visual review

The initial recipe in `b1798f9` lost its airborne population quickly: 45 of 64
bodies were near the floor at three seconds, and 62 at ten seconds, with mean
body speed 0.0444 m/s at ten seconds. The remaining visible rocking did not
adequately demonstrate the requested transport. A short nonzero-displacement
check had missed this presentation failure.

Only the demo field, framing and floor/reference geometry changed. Surface
mass, inertia, aerodynamic coefficients, contact solver and body integration
remain the same. No trajectories, teleports or angular animation were added.
The focused verifier now checks late transport and opposite horizontal motion:

| Window (s) | Bodies travelling >1 m | Airborne at end | Mean displacement (m) | Mean X displacement (m) |
|---:|---:|---:|---:|---:|
| 8–12 | 61 | 59 | 7.774 | -3.013 |
| 16–20 | 59 | 55 | 7.141 | 2.207 |
| 24–28 | 60 | 57 | 7.294 | -2.891 |
| 56–60 | 56 | 55 | 6.651 | -2.548 |

Nine MCP groups passed on build `d8dec4c557b67a8c`, including the existing
save/replay/contact checks; portable continuation's sampled maximum error was
0.001696 m. Weighted field work is now 35,328 per tick for 64 bodies. The new
native window was also observed after P: PLAY with advancing ticks, airborne
leaves above the reference posts, and spatial displacement. Artistic acceptance
still belongs to the user. Raw diagnosis and parameter-study results are under
`artifacts/wind/{motion-diagnosis,transport-study,transport-refinement}.json`;
the current verifier report is `artifacts/wind/verification.json`.

## Whirlwind scene

```sh
python3 scripts/demo_wind.py --vortex
python3 scripts/open_wind.py
python3 scripts/verify_wind_vortex.py
```

On macOS, the single **Ignis** app points to the current release executable.
P starts the simulation.

This separate recipe uses a stationary vertical curl vortex, with 40 m support
radius, 30 m half-height and 12 m/s peak tangential speed. A mean upward flow
and the eight-second vertical gust lift sheets back into the circulation.
Horizontal gusts and shear jets are absent; transverse turbulence is reduced
to 0.1 m/s RMS so the orbital motion stays legible. The fixed blue eight-meter
line marks the axis and has no collider. Surface profiles, masses, inertia,
drag coefficients and the solver are inherited unchanged from the leaf demo.
Leaf positions and orientations are still integrated from forces and contacts.

The verifier samples a horizontal ring for signed velocity circulation and
integrates each body's world-space azimuth, independently of its orientation.
The measured mean signed sweep is 125.68 degrees after 12 s, 206.66 after 20 s
and 396.54 after 40 s. At 40 s, 52 of 64 bodies have travelled over 180 degrees
in the vortex direction, 53 are airborne, mean radius is 6.50 m and airborne
mean tangential speed is 1.92 m/s. The replay matches. These are observations
of this authored profile, not a guarantee of trapping every sheet forever;
bodies can settle or disperse. P runs/pauses; R resets.

Sources: `examples/wind-vortex.scene.json`, `assets/wind/vortex.ignis-wind`.
Current measurements and captures: `artifacts/wind/vortex/verification.json`
and `tick-240.png`, `tick-720.png`, `tick-1200.png`, `tick-2400.png`.

## Initial validation evidence (2026-11-03, recipe b1798f9)

macOS arm64/Metal, Apple M4 Pro; tested release build `3b1639bd281e9ed2`.
Evidence is local under `artifacts/wind/`; source and the reproducible scripts
are committed. Eight wind MCP groups exercise real translation/rotation,
shared botanical opt-in, convex floor contacts, atomic authoring, source
save/load, undo, editor capture, native/portable primaries and replay. Replay
captures and native continuation are exact in the tested build. Portable
restoration preserves the same primary bits; rebuilding contact history led
to a maximum 0.021201 m position difference after 60 further ticks among the
64 leaves tested. Portable continuation is not a bitwise guarantee.

The maximum sampled central-difference divergence was `1.518355e-7 /s`
with `h=1e-4 m`; the underlying continuous construction is solenoidal.
Botanical external impulse was zero with opt-out and 0.106662 kg m/s with
opt-in in the gravity-free fixture. Existing laboratory and retained-render
MCP checks also pass headlessly. A separate real-executable KCC probe moved
2.000045 m horizontally both without aerodynamics and with 1, 4 or 16
substeps; the full displacement vectors matched exactly in that sample. Numerical tests cover exact lamina moments,
positive/passive drag and impulse torque, scalar timestep convergence, motion,
contacts, authoring/replay/save integrity and unchanged resident geometry.

The timing table below used the original recipe in `b1798f9`; the revised
demonstration above has a different field and does not inherit these timings.
`examples/wind_cost.rs` measures the complete authoritative CPU tick, including
contacts, with two panels/body, four substeps, 16 modes and the demo field.
Each case warms 120 ticks, then measures twelve windows of 60 ticks. The p95
column is the empirical nearest-rank result of those twelve window means.
Other development processes were active; this is a local workload measurement.

| Bodies | Median CPU ms/tick | p95 CPU ms/tick | Weighted field work/tick |
|---:|---:|---:|---:|
| 1 | 0.013 | 0.015 | 504 |
| 64 | 0.791 | 0.874 | 32256 |
| 256 | 3.476 | 3.570 | 129024 |

Prepared field sampling alone took 156.668 ns/query in a 100,000-query batch.
These timings exclude rendering and do not establish a universal body limit,
frame rate or total GPU/memory cost. Larger authored panel counts or contact
loads can cost more within the same admission envelope.

Commands and raw evidence: `artifacts/wind/{verification,cost,rust-summary}.json`,
`build-final.log`, `clippy-release.log`, `fmt.log`, and the regression subfolder.
The verification scripts were executed directly: the general verification
runner's pre-existing discovery/registration mismatch is a separate gap; no
complete MCP-suite claim is made. During that initial automated gate, no native window was opened or replaced;
the existing editor was preserved. The later requested native demonstration
and visual correction are recorded above. The one current application executable is
`target/release/ignis`; no archived/copied app build was created. Human artistic
and native-input acceptance remain separate.
