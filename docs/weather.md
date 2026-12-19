# Rain, snow and meltwater

## Planetary surface views

Add an optional `visual_precipitation` object to a version 3 planet environment
that already places the scene's wind field. The field can be calm. Leave the
object out for a dry view. Existing grass packages remain valid.

```json
{
  "visual_precipitation": {
    "start_s": 0,
    "duration_s": 1800,
    "air_c": 13,
    "humidity": 0.94,
    "humidity_haze_1km": 0.30,
    "intensity_mm_h": 24,
    "particles": 6600
  }
}
```

The shared precipitation model chooses rain or snow from the air temperature
at the local anchor's elevation. `reference_y_m` is altitude above the
reference sphere. The surface adapter samples the scene wind at
`fall_height_m` above the anchor every six simulation ticks. It integrates
horizontal drift and accounts for actual player displacement as the local
origin moves. Pausing freezes this clock. The view samples the same bounded
distribution as a local site and uses scene depth to hide occluded drops.
Orbital views omit the sprites.

### Humidity and aerial perspective

Surface views use the current relative humidity even when rain and snow are
muted or outside their schedule. The atmospheric effect is uniform across
the local view. It uses the scene's air colour and preserves its dry density.
Without a surface weather record humidity adds no extinction.

`humidity_haze_1km` sets the extra fraction of contrast lost at 1 km in
saturated air. It defaults to 0.30, accepts 0–0.95 and can be set to zero
to keep the original atmosphere at every humidity. This is a visual control.
The loss at 1 km is `humidity_haze_1km × humidity³`. At distance `d` metres,
the renderer multiplies the original transmission by `(1 − loss)^(d/1000)`.
At 94% humidity the default adds approximately 0.3% loss at 10 m, 2.8% at
100 m and 24.9% at 1 km. The camera range and terrain coverage stay fixed.

This option controls presentation only. It has no water inventory, canopy
storage, soil response, mist forcing or physical contacts. Local water
accounting and the Earthwork document remain specific to the site below.

## Weather lighting

Surface and local Earthwork views estimate cloud cover from the scheduled
liquid-equivalent precipitation rate. The default is
`1 − exp(−intensity_mm_h / 24)`, about 63% cover at 24 mm/h. The rate
is zero outside the event or when the event is disabled. The particle
budget, wind speed and humidity do not set the cover. This estimate
affects illumination and haze colour without drawing cloud geometry.

The engine multiplies the scene's direct sunlight by
`sunlight_gain × (1 − cloud_cover × cloud_opacity)`. Cloud opacity defaults
to 0.8. The same cover and opacity blend the sky and horizon towards
`cloud_color`. Low sunlight can warm the horizon through partial cover.
The sky also tints outdoor diffuse lighting where the scene uses atmospheric
ambient light. Scenes with an environment map retain their map lighting.
Air and sky controls require an atmosphere.

Use `Engine::weather_lighting()` to read the settings and
`Engine::control_weather_lighting(Some(settings))` to replace them for the
session. The live panel and MCP share these controls. To author defaults
for a planet, put the settings object under `weather_lighting` in its
version 3 environment, alongside `visual_precipitation`. Either is optional.
Changing this lighting does not rebuild vegetation or change water budgets.

Each MCP call below is independent. Omitted settings take engine defaults.
Use the current `weather_lighting.settings` as the starting point to edit
one field. Pass `null` as the whole settings value to restore the environment.

```json
{"op":"inspect_weather_lighting"}
```

```json
{"op":"set_weather_lighting","settings":{
  "cloud_cover":0.75, "cloud_opacity":0.60, "extra_fade_1km":0.15
}}
```

```json
{"op":"set_weather_lighting","settings":null}
```

All fractions and linear RGB components use 0–1. A null `cloud_cover`
selects automatic cover. A value of zero holds clear lighting. The optional
`extra_fade_1km` accepts 0–0.999 and defaults to zero. It multiplies the
remaining contrast at 1 km by `1 − extra_fade_1km` after humidity, preserving
the scene's minimum haze for distant terrain. The readout reports
`density_per_km` as optical depth, so the total loss in uniform air is
`1 − exp(−density_per_km)`.

The readout also includes `source` (scene colours before overrides),
`effective` (colours after cloud blending), `cloud_cover` and
`direct_intensity`. Copy the six fields of `source` to `settings.colors`
to customise the palette. For example, a stylised world could use the
following settings with cloud blending turned off.

```json
{
  "cloud_opacity": 0,
  "colors": {
    "air": [0.72, 0.18, 0.03],
    "sky": [0.25, 0.06, 0.58],
    "sunlight": [1, 0.40, 0.06],
    "glow": [1, 0.65, 0.25],
    "rain": [0.56, 0.27, 0.96],
    "snow": [1, 0.77, 0.55]
  }
}
```

## Local sites

First local implementation of [the weather requirements](weather-requirements.pt-BR.md).
Scene 164 adds an optional `earthwork.weather` in the ordinary offline world.
An older site without this setting has no weather arrays or additional draw.
Use the native **Terreno escavável → Clima · chuva e neve** controls to
edit the draft, then **Aplicar (regenera)** to rebuild the site. As with
any document replacement, this resets the simulation. Use a portable save
to resume live weather. Baking a running weather event into initial terrain
is refused because it would repeat the event and discard the remaining snow.

## Play the valley

From the repository root, run `python3 scripts/build_river_valley.py --water weather`.
This authors a separate project in `../ignis-vale-clima` and leaves the original
[river and hydraulic lab](../examples/vale-dos-rios/README.md) intact.

- **Jogar.command** starts 90 seconds of heavy rain at 144 mm/h over a 96 × 96 m
  valley. Grass has 1.2 mm of storage and the trees have circular catchments.
  The river also has the lab's springs and outlet.
- **Neve e degelo.command** starts at −6 °C with 45 seconds of snowfall at
  180 mm/h water equivalent. Over the next ten seconds the air warms to
  10 °C. Meltwater enters the same soil and channel system. These speeds
  are deliberately exaggerated to show the sequence during a short visit.
- In Íris press **H** for channel and river discharge. They only measure
  two strips of one cross section. Open the project in the editor for the
  site inventory and the weather accounts in litres.

## Commands

Use the existing MCP `engine_command` tool. On a scene paused at tick zero,
this sets a 30-minute event on one site, leaving other Earthwork settings
intact. It is a scene edit with the ordinary undo semantics. Send
`"weather": null` to remove the event. Omitting the site selects the only site.

```json
{"op":"earthwork","operation":{"op":"set_weather","weather":{
  "site":"vale","air_c":8,"humidity":0.9,"intensity_mm_h":12,
  "start_s":0,"duration_s":1800,"particles":3500
}}}
```

Read the event accounting and the actual hydraulic inventory separately.
The second query samples a column. The last query reads flux in m³/s.

```json
{"op":"earthwork","operation":{"op":"inspect_weather"}}
{"op":"earthwork","operation":{"op":"sample","site":"vale","points":[[0,0],[10,4]]}}
{"op":"earthwork","operation":{"op":"discharge","site":"vale","axis":"z","face":163,"start":123,"end":160}}
```

## What runs

- A prescribed event spans `start_s` through `start_s + duration_s` in
  simulation seconds. Every six 60 Hz ticks, integrate the overlap of that
  interval with the last 0.1 s. A partial batch remains implicit in the
  clock until the next boundary. The hydraulic step stays at 60 Hz.
  Stopping the rain does not stop drip, seepage, melting or surface flow.
- `air_c` at `reference_y_m` falls by `cooling_c_per_km` with elevation.
  After the event it can transition to `after_c` over `transition_s`.
  `surface_offset_c` shifts the surface temperature relative to the air.
  The empirical mixed-phase band is 2 °C wide, centred at
  `2 × (1 − humidity)` °C. A positive surface temperature releases up to
  `melt_mm_h_per_c` per degree each hour. `snow_density_kg_m3` determines
  displayed depth from liquid equivalent. Snow is a surface coating and a
  water store. Collision height is unchanged.
- Without `bounds`, a uniform storm extends beyond the site. With
  `bounds: [min_x, min_z, max_x, max_z]`, horizontal wind shifts the rectangle
  from `fall_height_m` at nominal fall speeds of 8 m/s for rain and 1.5 m/s
  for snow. A batch samples the shared world field near the site centre.
  Only the fraction of each column under the translated footprint is counted.
  Totals measure precipitation reaching this site. They exclude drift beyond it.
- `canopies` accepts up to 256 stationary disks, sampled at cell centres.
  Each has `centre: [x,z]`, `radius_m`, `interception` from 0 to 1,
  `capacity_mm` and `drip_mm_h`. Last disk wins overlaps. Liquid drips
  into the underlying column. Snow falls through to the ground. This is
  a catchment proxy, independent of rendered branches and moving leaves.
- `soils` associates a top `material` ID with `capacity_mm`,
  `infiltration_mm_h` and `seepage_mm_h`. Retain incoming water until full
  on land with at most a 1 mm film. Seepage returns to the surface. Existing
  deeper water receives precipitation directly. The store remains in the
  column when excavated, releasing excess on the next batch if capacity falls.
  It is separate from loose-grain pore water and the legacy moisture indicator.
  Disable combined legacy evaporation/soaking when configuring this store.
- `drive_mist` optionally supplies humidity, temperature and lapse rate
  to local [atmospheric media](mist.md), including steam feeding a dense
  current. The existing zones and automatic settings
  still control formation. Vapour is not a physical water inventory.
- `visual_only` permits a dry or decorative site without changing inventories.
  `particles: 0` instead suppresses sprites while retaining simulation.
  The presentation uses the existing shared sprite pass. A world-anchored
  sample wraps around the current view and clips to site bounds and depth.
  The 20,000 sprite limit applies to this event only. The headless path
  computes no sprites. Roof intersections and volumetric gas transport are
  outside this local implementation.

## Reading the balance

`rain_m3 + snowfall_swe_m3` equals the sum of `snow_swe_m3`, `canopy_m3`,
`soil_m3`, `pending_m3`, `to_water_m3` and the signed `residual_m3`.
Melt and drip are internal transfers. Each cell carries the difference between
the available double-precision input and the actual depth accepted by the
single-precision water field. A submillimetre film alone does not wake all
the hydraulic neighbours unless the legacy evaporation path needs them.
The ground tint changes in discrete steps without rebuilding colliders.

`to_water_m3` is cumulative delivery, including melt and seepage. Water
may subsequently leave the site, evaporate, enter a tool or move downstream.
The independent hydraulic meter counts the accepted volume in `sources_m3`.
Use [Earthwork inventory](earthwork.md#accounting-for-material-and-water)
for the complete current stock, including `weather_m3`. A small event residual
does not establish the accuracy of the downstream solver.

State follows the Earthwork grid through checkpoints and portable saves.
The scene stores the recipe. The local weather presentation and reservoirs
are not replicated to remote clients. No global climate generator, orbital
coverage, thermal energy solver or physical ice is implied.

## Local observations • 17 December 2026

Direct MCP use on a closed horizontal 100 m² site with a 1 m initial water
depth gave 0.321865 L delivered and 0.011468 L pending after 60 s at 0.2 mm/h.
A separate accelerated 600 L event split into 360 L rain and 240 L snow
equivalent. After warming, 599.992275 L reached the water field and 0.007725 L
remained in the precision accumulator. The visual-only run held at 100 m³.

In the valley the first 30 seconds of rain accounted for 11,059.2 L, including
887.95 L in canopy disks, 5,049.68 L in soil, 5,121.54 L delivered to the
water field and 0.033 L pending. A portable save at tick 1806 restored these
stores at their tick-1806 values after stepping ahead. The snow scene stored
20,736 L equivalent at 45 s. By 100 s all had melted, with about 4,417 L
still in soil. A separate 10 m × 10 m mixed event with no sprites and no
wind offset delivered 600 L equivalent across partially covered boundary cells.

| Valley view | Headless mean tick, seconds 3–30 | Native FPS around 4 s | Native FPS around 64 s |
| --- | ---: | ---: | ---: |
| Weather removed | 0.51 ms | 67.9 | 66.7 |
| Rain | 0.79 ms | 64.9 | 62.1 |
| Snow | 0.58 ms | 65.5 | — |

Native Metal window at 1100 × 760, same authored camera, automatic no-vsync
requested, ordinary play via MCP. The late pair started with 3,600 explicit
steps. Each FPS number is a single short present-call cadence sample. Another
Ignis instance was active on the Mac. These samples do not establish sustained
performance or performance with machine controls, multiplayer or a larger
world. The 1280 × 720 offscreen stills used separate GPU profiling.
