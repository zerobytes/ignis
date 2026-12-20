# Gas currents and contact events

## Body samples

`Simulation::collect_body_samples(&mut Vec<fluids::BodySample>)` is the
source for consumers such as vegetation. Each sample has a current local
centre, velocity in m/s, half dimensions in metres, ID, actor instance where
available and player / walker flags. The feed includes active players (also
in first person), NPCs, creatures with actor bodies, dynamic scene bodies
and mechanics bodies. The extents are approximate. Plants can consume this
function without enabling fluids. `Simulation::fluid_bodies()` provides the
last cached slice when interactive media are running. On a planet, transform
local positions through the current wind frame before comparing samples
from different ticks. A change of instance breaks continuity.

With `mist.interactions` enabled, a moving body can displace a fraction
of a gas column. Its occupied thickness changes the local pressure while
preserving gas inventory. Gas response is one-way. This switch leaves
Earthwork water displacement and vegetation settings unchanged.

## Low heavy gas

Add a square, unrotated additive source with a bank. Authored sizes are
full dimensions. X and Z define the circular emitter's diameter. The bank
margin extends the flow domain on each side. The Y size caps visual depth.
The current rests on terrain when `follow_ground` is enabled and on the
reference plane otherwise. Use a separate plume for a waterfall of smoke.

```json
{
  "enabled": true,
  "interactions": true,
  "zones": [
    {
      "id": "vent", "kind": "smoke", "release": true,
      "center": [0, 2, 0], "size": [0.3, 0.3, 0.3],
      "rise_mps": -1.2, "cooling": 0.1, "wind": 0.02,
      "spread": 0.12, "lifetime_s": 4
    },
    {
      "id": "cold_layer", "tags": ["cold"], "kind": "custom",
      "center": [0, 0.6, 0], "size": [1.4, 1.2, 1.4],
      "density": 1.2, "wind": 0.07, "scale_m": 1.8,
      "bank": {"margin_m": 24, "decay_s": 120, "follow_ground": true},
      "dense": {
        "initial_m": 0.25, "rate_m3_s": 1.6, "relative_density": 1.55,
        "friction": 1.1, "diffusion": 0.05, "feed_from": "vent"
      }
    }
  ]
}
```

`density` controls optical attenuation in inverse metres. `relative_density`
above one controls reduced gravity. `initial_m` seeds the whole bank and
`rate_m3_s` sets the continuing supply. Without `feed_from` production occurs
at the emitter. With it the first plume sample to reach the layer supplies
the current, weighted by the plume's remaining strength. This is a source
model. The visual plume has no conserved particle inventory. `decay_s` is
an exponential lifetime. Momentum decays with friction. Increasing
diffusion spreads a gradient. Wind, terrain slope, lower-layer resistance
and moving bodies influence transport. Use `recovery_s` to restore a depleted background towards
`initial_m` across the active domain. The default of zero keeps the
emitter as the only continuing supply. The bank's ordinary source refill
and settling controls apply to the other bank model.

Overlapping dense gases following the same floor policy share pressure.
Each current looks up the other partial depths in the fixed wind frame
before any of them advance. Its share of the pressure force follows its
local fraction. Each keeps its own source, losses, wind response, optical
properties and contact tags. At a probe, divide each partial depth by the
sum of depths at that point to estimate the local volume fractions.
Different grid spacings can produce different sampling errors. Optical
extinction and scattering add along the view ray. A regular smoke plume
contributes to the image and contact events, with pressure transfer only
through its configured dense layer. There is no chemical reaction model.

* Each dense source runs on a world-fixed 128 × 128 CPU grid, 20 Hz, with
  up to six substeps and open edges. A column has one floor. Overhangs,
  stacked trays, changing terrain and arbitrary triangle collision are
  outside this approximation. Keep the region small for tabletop effects.
* The local wake follows the first player in the shared wind frame, or the
  first available body. Its 12 m square, 128 × 128 field accumulates swept
  paths, edge buildup and decay at 20 Hz. Each swept body pushes gas
  sideways. The field carries concentration, height and a horizontal
  displacement vector, with residual motion and wind drift. The shader
  follows the displacement back through the bank while the trail recovers.
  Body extents approximate contact. No bone animation or GPU readback is
  needed. The effect is optical and separate from simulated column volume.
  The [live preview](mist.md#live-preview) consumes this same field when
  available or builds one from the same body samples and simulation clock.
* Cloud shape and attenuation use the existing camera and sunlight passes.
  The density and velocity samples travel with the transport uploads.
  Gameplay reads the CPU field, independently of visibility and view quality.

### Reading wind and thin layers

`wind` scales the local wind field before transport. A value of 0.1
couples a plume to 10% of the air velocity. A dense bank uses that value
as a driving term. Its actual velocity also depends on friction, depth,
pressure and obstacles. Dense layers accumulate the central wind drift
over elapsed simulation ticks. At each 10 Hz transport step, the GPU
follows the local current upstream and carries the difference from that
drift in two existing history channels. The residual displacement relaxes
over time to limit stretching. Frames between updates interpolate the
displacement, so the whole bank never has to restart its motion together.

With clouds enabled, a broad pattern carried by that flow raises and
lowers the visible surface. Finer wisps lean downwind with height.
`variation` and cloud `contrast` control the relief. With sunlight enabled,
a sample towards the light estimates exposure on the slopes. Its strength
follows `self_shadow`. This is an optical approximation. Contact events
and fluid probes use the simulation depth before the visual modulation.

At long distances a single ray step can cross the entire layer. The camera
and light passes sample the floor at the ends of the step to estimate its
vertical span relative to the terrain. For under-resolved layers they
filter the optical thickness across neighbouring slices using the integral
of a cubic B-spline. Cloud detail is sampled near the estimated crossing.
This prevents the regular gaps from midpoint sampling while keeping the
same volume dimensions. The filter adds texture reads and softens very
thin boundaries. It has no effect on the CPU depths or gameplay contacts.

## Game events

The existing program reactions `entered_medium` and `left_medium` accept
medium tags. For example, use `{"kind":"entered_medium","tags":["cold"]}`
when configuring an automatic reaction. A tagged gas zone or a dense layer
enables contact tracking even without the local wake. A gas carries its ID, `gas` and
its authored tags. Use unique IDs for unambiguous filtering. Plain Earthwork
water keeps its own medium detection. With [liquid mixtures](earthwork.md#liquid-mixtures),
the carrier and each component emit contacts through this stream, even with
mist disabled. Each has its ID, `liquid` and its own tags. The body centre
selects a column. Its vertical extent determines contact with the surface
film and the bulk below it. A component must also reach its fraction threshold.

The MCP command below reads active contacts, the most recent body samples,
a bounded event history and the partial depths of each current at supplied wind-frame
points. Pass the last consumed event sequence as `after`. Pages contain at most
128 events. The stream keeps 512. The `first_available` field exposes gaps.
The `tick` field is the latest contact update. The `flow_tick` field is
the latest gas snapshot. For local gameplay, the contact event includes
the actor instance when there is one. Reused actor slots are distinguished
by generation. The last step timing covers CPU body collection, gas and
contacts. It excludes the separate water step and rendering.

```json
{"op":"wind","operation":{"op":"inspect_fluids","after":0,"points":[[0,0,0]]}}
```

The dense layer checks the body's vertical interval against the simulated
column at its centre. Ordinary tagged fog uses the authored envelope,
plumes use the trajectory and purely automatic climate has no discrete
event footprint. Visual variation and wind-cleared gaps of ordinary fog
can differ from those envelopes. The game defines the effects of exposure.

Local checkpoints and portable saves include dense depths, outgoing fluxes
and active contacts. Optical wakes and the event ring are transient.
Network clients receive the authored atmospheric sources. The dense solver
and wake fields are local to the simulation authority.
