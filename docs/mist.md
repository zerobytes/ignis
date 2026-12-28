# Wind-driven fog, steam and smoke

## Live preview

For temporary changes during play or pause, open [F6 → Neblina](live-controls.md).
The preview works in local scenes and on planetary surfaces with an environment
wind frame. It leaves the simulation clock, authored sources and body contacts
intact. Adjusting colour, density or sunlight with the same transport layout
keeps the bank in motion. Resizing the view or changing the adaptive quality
tier retains compatible bank history. Changing the footprint can reinitialise
transport. The adaptive FPS target is a quality preference.

Use `Engine::live_mist`, `add_live_mist` and `control_live_mist` from gameplay.
The same operations are available through MCP `engine_command`. For example,
to add a bank near the player, inspect its settings and restore the authored
document, send these requests separately.

```jsonl
{"command":{"op":"add_live_mist","preset":"morning_mist"}}
{"command":{"op":"inspect_live_mist"}}
{"command":{"op":"set_live_mist","document":null}}
```

To edit a value, send the entire returned `document` with `set_live_mist`.
The other fog presets are `dense_fog`, `forest_mist` and `water_mist`.
An explicit `origin` is an XYZ point in wind-frame metres. The response
reports the default origin and whether a session override is active.
In the preview, `document.interactions` controls visual displacement by
nearby bodies. `wake_active` reports whether the engine has a wake field.
Adding a first live bank enables this response, even in a scene without
authored gas. Editing physical gravity currents, their layer order or
gameplay contacts requires the scene editor. A reset or reload clears
the preview.

## Authoring

In a local scene, pause and open **Vento → Neblina, vapor e fumaça**. Choose
**+ Região no alvo da câmera** to place a bank or emitter. Edit it and use
**Aplicar atmosfera**. Applying commits the whole draft in one undoable
transaction and resets the simulation. Save the scene to keep the sources.
The wind preset and its separate `.ignis-wind` file only own airflow and rigid
bodies. Changing a preset keeps the atmospheric sources.

To visit the example, run these commands at the repository root and press P
to let the wind carry the chimney smoke and steam across the lake.

```sh
python3 scripts/morning_mist.py
target/release/ignis --root . --scene artifacts/mist/morning.scene.json --editor
```

The lake uses live earthwork water, reusable tree assets and a small pier.
The area near the camera excludes fog. The scene is independent of any
installed game project. Re-running the authoring command replaces the
generated example, so save variations under another name.

## Editable presets

Use **+ Modelo de gás no alvo** in the same panel, or send an
`engine_command` while paused. This appends ordinary editable regions.
For example, a descending plume can feed a terrain-following gas current.

```json
{"command":{"op":"wind","operation":{"op":"add_mist_preset","preset":"falling_smoke","origin":[0,2,0]}}}
```

| Preset | Placement and behaviour |
|---|---|
| `morning_mist`, `dense_fog` | XZ centres the ground-following bank. Its height is relative to the sampled floor. |
| `forest_mist` | A canopy-scale bank with automatic formation enabled. |
| `water_mist` | An environmental bank above the supplied surface Y. |
| `heavy_gas` | A replenished source with an initial 0.8 m layer over the bank. |
| `falling_smoke` | Emission at XYZ. The first part of the plume to reach the floor inside the bank feeds an initially empty current. |
| `steam`, `smoke`, `dust` | Rising releases at XYZ. |

Bank presets enable cloud detail and directional lighting if absent, preserving
existing settings. The two dense presets also enable body interactions. These
switches apply to the whole document. Inspect the result with `wind.inspect`
and tune the expanded sources with `wind.set_mist`. See [bank transport and
light](mist-banks.md) and [gas contacts and probes](fluid-contacts.md).

## MCP authoring

Read `wind` with `operation: {"op":"inspect"}` and retain `mist.document`
when changing one setting. Both `wind.set_mist` and the `set_mist` edit
inside `edit_scene` replace the entire atmospheric document. Use an expected
revision when applying a read-modify-write. A minimal command is

```json
{
  "op": "wind",
  "operation": {
    "op": "set_mist",
    "document": {
      "distance_m": 60,
      "quality": "balanced",
      "target_fps": 60,
      "automatic": {
        "enabled": true,
        "humidity": 0.9,
        "water": 1.0,
        "rivers": 0.85,
        "forest": 0.7,
        "canopy_assets": ["pine_trunk"]
      },
      "zones": [
        {"id":"bank", "center":[0,1,0], "size":[20,3,10], "color":[0.64,0.74,0.91], "density":0.11},
        {"id":"spring", "kind":"steam", "release":true, "center":[-3,0,0], "size":[1,1,1], "rise_mps":2, "lifetime_s":4, "density":1.2},
        {"id":"door", "mode":"exclude", "shape":"box", "center":[3,1,0], "size":[4,5,6]}
      ]
    }
  }
}
```

Set `enabled` to false to keep the document and bypass rendering. An empty
document clears the settings. A scene without an authored document is clear
by default. The global distance atmosphere is independent. Dynamic fog does
not change any visibility or distant-geometry certificate.

## Manual sources

- The automatic layer comes first. Up to 24 ordered zones follow. Choose
  `add`, `replace`, `multiply`, `limit`, `tint` or `exclude`. Put exclusions
  last to keep a space clear. Later additions may refill a previous cutout.
  Stack rotated boxes and ellipsoids to approximate irregular areas.
- `center` and full `size` use local XYZ metres. `yaw_degrees` rotates around Y.
  `softness` controls the fractional border. Color is linear RGB. Density is
  extinction per metre for emission or a cap, and a scalar factor for
  multiplication. `scattering` controls how much extinguished light returns.
- `wind` is a response multiplier. Set it to zero for shelter. `drift` adds
  a velocity in m/s. `scale_m` and `variation` control the structure inside
  the envelope. `start_s`, `duration_s`, `period_s` and `fade_s` use the
  simulation clock. Zero duration is continuous and zero period plays once.
- A fixed envelope transports its internal pattern. A released emitter
  reconstructs 13 points on a continuous plume from distinct birth times
  using midpoint samples of the same analytic wind as physics. Up to six
  zones can release. The vertical component starts at `rise_mps` and decays
  with `cooling` in inverse seconds. `spread` expands the radius in m/s.
  Density fades over `lifetime_s` after emission. Very short pulses, thin
  distant layers and tight high-speed curves can be undersampled.
- The editor supplies starting values for fog, smoke, steam, dust and custom
  media. For raw JSON specify the optical and motion parameters explicitly.
  Released steam becomes visible gradually with age, humidity and cooling.
  Forest, water and wetland volumes use local climate modulation and require
  automatic formation. Manual fog and smoke work even with automatic off.

## Natural sources

The environment samples a 96 × 96 world-aligned map, refreshed every 12
simulation ticks or on moving to another map tile. A separate 25 × 25
velocity lattice follows the field just above this map. Still and flowing
water blend based on live flow speed. Fast water can add spray. Moisture in
soil, trees on landscape aprons, native woody assets and imported meshes
listed in `canopy_assets` contribute humidity. Use rooted placements for
imported trees. A spatial index groups nearby roots and bounds the area
visited. A generic visual water mesh has no depth or velocity field. A
climate-driven water zone can represent it explicitly.

The climate estimates saturation from relative humidity, temperature,
altitude, cooling and solar drying. Wind dispersal reduces opacity. This is
a visual approximation. It does not remove liquid mass, simulate pressure,
produce precipitation or divert wind around obstacles. The existing
evaporation and infiltration setting remains independent. The sun follows
scene lighting. With [local weather](weather.md) and `drive_mist`, the weather event
supplies air temperature, humidity and lapse rate. The visual and simulation
paths use the same conditions for steam condensation. Inspect the active
override in `wind.inspect` under `mist.weather`.

## Rendering and limits

Fog banks, plumes and manual zones have world coordinates. The renderer
projects their bounds, including the wind margin and the sampled ground,
onto the integration axis. It spends the existing depth samples between the
nearest and farthest projected extents. For steep views the slices tilt
toward horizontal to resolve thin banks. Composition uses the same mapping
at the opaque surface, so objects in front of a distant bank stay clear.

**Alcance ambiental** (`distance_m`) controls the coverage of the automatic
moisture map and the size of the shared sunlight cache. It no longer clips
authored banks at that distance from the camera. The moisture map pages
over a fixed world lattice near the visible ground. Automatic humidity
outside that finite area is omitted. A very wide spread of visible sources
shares the same depth budget, so fine structure can still lose detail.
The scene's own geometry, shadow and camera limits still apply.

Transport and self-shadowing can run at 10 Hz for [moving banks](mist-banks.md).
One compute dispatch integrates ambient and directional single scattering
along each view ray. A second pass samples accumulated light and opacity at
the opaque surface depth with forward or reversed local depth. It blends
over the transparent composition before sharp diagnostic overlays. Transparent
layers including water therefore share the opaque depth behind them. The
renderer does not shadow each droplet or attenuate each transparency layer
individually. The world-space field is independent of the view grid.

| Tier | Maximum longer side | Depth samples | Minimum pixels per column |
|---|---:|---:|---:|
| low | 96 | 32 | 14 |
| balanced | 160 | 48 | 9 |
| high | 256 | 80 | 6 |

Native presentation targets 60 FPS by default. Set `target_fps` to 15–240
or zero for fixed quality. Sustained intervals over 110% of the target
frame time lower the tier. Six half-second windows within 102% allow a
step back up. The signal includes application, GPU wait and display cadence.
It cannot guarantee a frame rate. Offscreen captures use the authored tier.
With `capture` and `profile: true`, inspect `renderer.mist`,
`profiling.gpu.passes` and `frame_build_ms`. GPU timing covers the warmed
draw. CPU source preparation and wall-clock presentation are distinct.

The base atmospheric document requires scene 162 or later. Existing
scenes without mist stay clear. On a planet, author before enabling runtime.
The local surface uses the planet environment's fixed wind frame, in metres.
Moving the player does not move the sources. Orbital views and planet
environments without a wind frame omit local gas volumes.

The optical transport history is renderer-local. Network content includes
authored sources and clients sample the replicated wind. Their available
terrain and canopy inputs can differ. Use the simulation's contact events
for gameplay. Camera-dependent optical detail never triggers these events.
