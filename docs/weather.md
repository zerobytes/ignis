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
The loss at 1 km is `humidity_haze_1km × humidity^humidity_exponent`.
The exponent defaults to 3 and accepts 0.1–16. At distance `d` metres,
the renderer multiplies the original transmission by `(1 − loss)^(d/1000)`.
At 94% humidity the default adds approximately 0.3% loss at 10 m, 2.8% at
100 m and 24.9% at 1 km. The camera range and terrain coverage stay fixed.

Humidity alone never deposits liquid. Local water accounting and the
Earthwork document remain specific to the site below.

## Precipitation receivers

Surface projects use `visual_precipitation.surfaces`. The gameplay equivalent
is `settings.event.surfaces` in `set_planet_precipitation`. Read the current
event first and preserve unrelated fields. Defaults apply when absent.

```json
{
  "enabled": true,
  "pre_rain_s": 300,
  "puddles": true,
  "puddle_model": "earthwork",
  "soil_storage": {"capacity_mm": 60, "infiltration_mm_h": 12, "seepage_mm_h": 0.2},
  "canopy_storage_mm": 1.5,
  "canopy_drip_mm_h": 3,
  "evaporation_mm_h": 4,
  "puddle_capacity_mm": 3,
  "drain_seconds": 720,
  "interception": 0.76,
  "impacts": 1,
  "profiles": {
    "leaf": {
      "capacity_mm": 0.08,
      "dry_seconds": 140,
      "capture": 0.82,
      "darkening": 0.25,
      "roughness": 0.29,
      "sheen": 0.72
    }
  }
}
```

The material's optional `rain` field selects a profile. The plant compiler
assigns `bark` and `leaf`. Legacy packages use the crown or wind parameters
and sheet transmission. Blade rendering selects `grass`. Planet terrain
defaults to `soil` and procedural rock and marble use `stone`. Set `rain`
to `off` to opt out on a mesh. Unclassified materials receive no change.

| Profile | Capacity (mm) | Reference drying (s) | Capture | Darkening | Wet roughness | Sky sheen |
|---|---:|---:|---:|---:|---:|---:|
| soil | 0.52 | 1150 | 1.00 | 0.45 | 0.86 | 0.07 |
| bark | 0.35 | 850 | 0.42 | 0.48 | 0.47 | 0.06 |
| leaf | 0.08 | 140 | 0.82 | 0.25 | 0.29 | 0.72 |
| grass | 0.14 | 250 | 0.70 | 0.32 | 0.43 | 0.36 |
| stone | 0.19 | 460 | 0.94 | 0.38 | 0.26 | 0.28 |

Wet leaf and grass surfaces reflect the sky independently of their pigment.
The dielectric highlight broadens with roughness and unresolved normal
variation. The sky term increases at grazing angles. Use `sheen` for its
strength, `roughness` for highlight spread and `darkening` for diffuse colour.

The surface adapter samples precipitation every six ticks. It uses local air
temperature, humidity and wind for drying. A running event starting at zero
includes `pre_rain_s` at first integration so that a scene can open already
wet or snow-covered. Set this to zero to start dry. Turning off precipitation leaves the film
to dry. Disabling the surface feature hides it and suspends integration.
Only the configuration persists. Planetary wetness and snow are session state.

The planet tracks a moving 32 × 32 grid at 0.75 m spacing. It samples
terrain triangles and projects crown coverage from generated plant data.
Overlapping cells retain their film as the grid moves. Newly visited cells
estimate exposure from the open-air history. Beyond the patch, materials
use open-air wetness. The profiles describe how much of each material's
capacity is filled at a place. Surface orientation and crown position
modulate the rendered result. The dry materials remain shared and unchanged.

Material films describe appearance. Rain impacts sample local grass, ground,
canopy and pool height. Individual leaves, roofs and overhangs are not traced.

### Puddle models

- `earthwork` (default) sends rain and meltwater through the shared Earthwork
  soil and shallow-water code. Rain can fill the local crown reservoir up to
  `canopy_storage_mm` times projected interception. Water drips at
  `canopy_drip_mm_h`. Melt bypasses the crown. Material film capture and
  drying never subtract from the physical inventory.
- `visual` uses slope and concavity to retain local film overflow.
  `puddle_capacity_mm` and `drain_seconds` apply only here. Switching out
  of Earthwork discards regional history. Clear before comparing models.

`soil_storage` sets one planetary topsoil profile. Standing water and
throughfall share the same infiltration rate and remaining pore capacity.
A zero capacity seals the surface. Seepage returns to the surface.
Wind, humidity and temperature scale a single `evaporation_mm_h` budget.
Surface water evaporates first, then stored soil water. The first millimetre
resists lateral flow but can infiltrate or evaporate. A player's foot
displaces local water. This coupling is one-way.

Five nested hydraulic grids have independent storage and display windows.
The closest two keep extra columns on every side. The surface material
patch still spans 24 m. Moving this patch by 3 m changes which columns
it reads while the nearest hydraulic domain advances in 12 m increments.

| Spacing | Hydraulic columns | Hydraulic width | Display samples |
| --- | --- | --- | --- |
| 0.75 m | 96 × 96 | 72 m | 32 × 32 |
| 3 m | 64 × 64 | 192 m | 32 × 32 |
| 12 m | 32 × 32 | 384 m | 32 × 32 |
| 48 m | 32 × 32 | 1536 m | 32 × 32 |
| 192 m | 32 × 32 | 6144 m | 32 × 32 |

New fine columns sample the collision triangles where available. Resident
columns keep their bed elevation. Elsewhere the planetary sampler supplies
the bed. Crown interception and snowmelt use local samples inside the
material patch and the open-air reference beyond it.

A shared edge transfers cubic metres in both directions. Covered parent
cells retain their terrain elevations. The ownership mask excludes them
from precipitation and blocks local flow on both sides of each covered
face, leaving transfers to the shared edge. When ownership changes, groups of
16 columns merge by area. Refinement fills the lowest children first.
The solver sums signed discharge along the four child faces that form each
parent face. Refinement interpolates between opposite face discharges and
splits them by width. Unchanged local pipes keep their history. Pressure
corrections at shared faces are limited separately from existing current.
Velocity readings and the render atlas include those shared faces.

Different terrain samples can put the same volume at different elevations.
After a resolution change, flooded columns move towards their previous
surface elevation. Only transferred columns connected across submerged
faces share a volume correction. Resident columns keep their original
depth through the transfer. The adjustment is bounded by
the available mobile depth and cell size. A shallow bank can therefore
retain some height error. Dry faces and the stationary film do not supply
compensation. This preserves liquid inventory, not exact kinetic energy.
Soil, canopy storage and liquid survive changes in resolution. The regional
boundary is closed and spans 6144 m per side. Outside it, previously visited
coarse cells retain their session inventory and exchange water vertically.
Unvisited columns start from open-air history. Lateral flow there is suspended.
This tangent grid is a regional approximation without global watershed routing,
erosion, groundwater layers or save-file persistence.

### Player waves and water lighting

Use **Clima → Superfícies e poças → Fluidos · Earthwork → Ondas e luz na água**.
In a planet environment, edit `visual_precipitation.surfaces.waves`. In gameplay,
read `Engine::planet_precipitation()`, edit `settings.event.surfaces.waves`
and apply the retained settings with `Engine::control_planet_precipitation`.
MCP uses the same event in `set_planet_precipitation`. An omitted `waves`
object uses the following defaults.

```json
{
  "resolution": 481,
  "cell_m": 0.01875,
  "contact": 1.0,
  "damping_per_s": 1.8,
  "wind": 1.0,
  "caustics": 0.6
}
```

| Field | Range | Effect |
|---|---|---|
| `resolution` | 0 or 8–481 | Samples per side in the moving window. Zero disables the local solver. |
| `cell_m` | 0.01875–1 | Sample spacing in metres. The span is `(resolution - 1) × cell_m`. |
| `contact` | 0–2 | Scales the player's displaced head and short waves. Zero disables both. |
| `damping_per_s` | 0.1–12 | Larger values dissipate the local wave sooner. |
| `wind` | 0–2 | Strength of visible wind waves. Zero leaves flow, rain and contact independent. |
| `caustics` | 0–2 | Light focusing on submerged terrain. Zero disables it. |

The default span is 9 m. A coarser 91 × 91 grid at 0.1 m covers the same
area. Changing sample count or spacing clears local ripples, retaining the
hydraulic grid, canopy, snow and runoff.

The [Wobble FX pond](https://github.com/dxu/wobble-fx/tree/d5b1d662859a0cbd421bcb8e885ae4158655eb4d/realistic-water)
contact algorithm runs on the CPU. Each 60 Hz tick adds pressure at 20 points
on the submerged footprint and advances the nine-point wave stencil twice at
1.48 m/s. Downward entries excite a cavity, a lobed crest and two recovery
impulses. Entrained air retains 93.4% per tick. Current transports the two
wave states and air together in the moving grid. The circular outer band
absorbs outgoing waves. The field sleeps when the last waves and drops decay.

The render texture holds height, two derivatives and air. Vertex sampling
displaces existing wet geometry. Smaller ripples survive in the normal.
Contact droplets follow the spray trail, drag and return impulse from the
pond. These effects add no water to the hydraulic inventory. The moving
body requires contact emission. River obstacle pressure and spray remain
separate. This port does not include the pond's tearing sheet meshes.

Open lakes extend the pond's sinusoidal waves with 48 components spanning
wavelengths of about 0.21 to 2 metres. Directions advance by the golden angle
in the basin frame. Wind weights the components travelling downwind while
their phase stays independent of the camera and gust direction. This avoids
the diamond pattern from two dominant crossing fronts. Heights and slopes
share the same phases, with whole cycles over the 600-second weather clock.
The projected pixel footprint filters short waves as the view recedes.
Regional wind ripples, current, rain and contact add slopes independently. Bed
lighting approximates focusing from wind and contact slopes, projected along
refracted sunlight and attenuated by depth, distance and shadows. The ground
receiver suppresses its own wet reflection under standing water.

The live panel's **Aparência da água** section and `surfaces.water_optics`
control the same regional material. Changes preserve stored water and waves.

| Field | Range | Default | Effect |
| --- | --- | --- | --- |
| `color` | Linear RGB in 0–1 | [0.032, 0.135, 0.128] | Deep water under white illumination. |
| `clarity_m` | 0.05–100 m | 1.65 | Larger values let the bottom show through deeper water. |
| `shore_depth_m` | 0–2 m | 0.35 | Depth where the full grazing reflection returns. Zero disables this taper. |
| `refraction` | 0–2 | 1 | Scales distortion of the visible bed. Zero skips the displaced sample. |
| `reflection_steps` | 0–24 | 10 | Ray steps for bank reflections. Zero keeps sky and environment reflections only. |
| `mixing_strength` | 0–1 | 1 | Scales the height, slope and crest contribution of mixing rolls. Zero skips the roll kernel while preserving current, wind and contact waves. |

The water shader reads opaque colour and depth during the transparency pass.
It projects the distance to the visible bed onto the local surface normal
and converts it to vertical depth. At grazing angles it limits foreshortening
to 8:1 so that a horizontal view across a slope cannot erase the water. The
regional water column bounds this estimate. The refracted direction then
determines the optical path. Submerged objects can shorten that path.
Transmission decays per channel according to the chosen water colour and
clarity. A neutral colour gives equal attenuation in all three channels.

Fresnel weighting increases reflection at grazing angles. **Transição da
margem** softens that increase in shallow water while retaining the weak
normal-incidence reflection. Its value is a depth, so the transition
extends farther across gentle slopes. Lower **Clareza** for turbid water.
This shortens the distance at which the bed disappears without moving the
bank or changing the simulation. Refraction rejects foreground
samples. Reflections refine a detected depth crossing with three bisections.
Where an object in front of the water hides the bank, the shader can shift
the remaining ray sideways using up to six pairs of depth samples. It
checks the shifted ray for an intersection before taking colour from the scene.
Unresolved rays and screen edges use the environment. This
screen-space approximation cannot recover hidden or off-screen objects or
reflect other transparent layers. Lowering the step budget reduces GPU work
without changing the hydraulic grid.
The capture field `adapter.transparency.spatial_refraction` describes the
generic transparency compositor. For the water shader, inspect
`precipitation.settings.event.surfaces.water_optics` in
`inspect_planet_runtime`.

The water surface samples the directional shadow map with a compact
four-tap filter and fades at the boundary of the light projection.
Direct highlights and sunlight scattered in the water
respond to occlusion. Sky and bank reflections still show their incoming
radiance. Within the Earthwork depth atlas, submerged ground estimates the
sunlight entry point by refraction through a locally horizontal interface.
The bed and its caustics use that visibility, blending from ordinary terrain
shadows between 2.5 and 16 cm of depth. Elsewhere, ordinary opaque shadows
remain visible through transmission. Shadow coverage depends on the
directional light volume, caster settings and map resolution. The articulated
planet player casts into this map even when hidden by the first-person view.

Inspect `hydraulics.waves` with `inspect_surface_wetness`. It reports
`active`, `resolution`, `cell_m`, peak absolute displacement in `peak_m`,
nearest signed sample in `height_m` (null outside the active window) and
`step_us` for the last local solve. This excludes surface packing, GPU
shading and frame presentation. The renderer reserves 18 KiB for packed
slopes plus two vec4 uniforms even when the field sleeps.

### Regional water readings

During normal play the solver runs every 0.1 s. Ground, water and grass
sample the flow atlas through a radial overlap centred on the player.
Each coarser display window includes the entire footprint of the finer
one. It averages depth and soil by area, and surface height and current by
mobile water volume. These samples never feed back into the solver.

The terrain shader classifies shallow rain pools before filtering adjoining
cells or blending resolutions. The first byte of each runoff texel stores
seven bits of wetness and one bit for mobile water above 1 mm on ground
without perennial water. Depth and velocity remain available for lighting
and immersion. A dry cell beside a river therefore contributes no pool
reflection, even when the coarser grid also covers the river.

On level ground the rain-pool response builds between 1 and 4.5 mm, then
fades between 18 and 36 mm as the free surface takes over. The ground
reflection fades between 1.5 and 4 degrees of geometric slope. These are
material settings in the shader. They leave wet soil, hydraulic storage,
and reflections on the actual river or lake surface independent of this
shallow-pool effect.

At each of the first two detail transitions the renderer subdivides the
actual parent triangles. Vertex height, normal, depth and coverage approach
the parent interpolation from 6 to 11 cell widths, before the edge of the
moving window. Each area draws once. The third sheet fades into the wet
ground. At every spacing, coverage rises from zero at 18 mm of water to
full coverage at 36 mm. The last wet surface extends into neighbouring dry
cells with zero coverage at their dry corners. Opaque terrain cuts the
visible shoreline and shallow intersections fade with depth. Disconnected
surfaces fade separately across high banks. Manual doses use a limited
settle time.

Read `inspect_planet_runtime.surface_wetness` or call
`Engine::surface_wetness(point)` in metres relative to the active anchor.
Points outside active coverage return null. Film and snow beyond the material
patch use open-air estimates. Pool count, deepest point and `hydraulics.volume_l`
refer to the 24 m material patch. `hydraulics.cell_m`, `soil_mm`, `soil_saturation`,
`intercepted_mm`, `velocity_m_s` and `puddle_mm` describe the sampled column.
The regional `hydraulics.balance` reports the most recent batch in m³,
including each interface's inward and outward volumes, ordered finest first.
The residual covers the active area after remapping. Two cumulative
counters distinguish display window shifts (`view_shifts`) from hydraulic
ownership changes (`remaps`). They reset with the hydraulic state.
`last_remap_residual_m3` measures inventory drift at the latest resolution
change, accounting for arrivals and departures. Parked storage is
reported separately. `step_ms` excludes grid construction and rendering.
Capture metadata reports rebounding samples in `adapter.particles.rain_impacts`.

```json
{"op":"inspect_surface_wetness","point":[0,0,0]}
```

**Clima → Superfícies e poças → Acumular precipitação** and
`Engine::accumulate_surface_precipitation(seconds)` add an interval to the
existing stores. Enable surface reception and use an active event with
positive intensity. Each call applies up to 86,400 seconds at the current
conditions without advancing the game clock. The total can exceed 24 hours.
Calling this command twice adds 20 hours to whatever was already present.

```json
{"op":"accumulate_surface_precipitation","seconds":36000}
```

`added_precipitation_s` counts manually added time only. Changing temperature
or intensity affects the next interval. The existing film, puddles, snow and
canopy continue from their current state. Saturation, thaw and drying still
apply. Earthwork settles flow for up to four seconds per interval, so the
result approximates long rainfall. The button leaves `pre_rain_s` unchanged.

For a paused comparison, `Engine::prime_surface_wetness(seconds)` replaces
the water and snow stores using 0–86,400 seconds at the current conditions.
Gameplay time stays fixed. Replacing the stores resets the manual total.
Zero clears both stores.

```json
{"op":"prime_surface_wetness","seconds":300}
```

## Weather lighting

Surface and local Earthwork views estimate cloud cover from the scheduled
liquid-equivalent precipitation rate. The default is
`1 − exp(−intensity_mm_h / 24)`, about 63% cover at 24 mm/h. The rate
is zero outside the event or when the event is disabled. The particle
budget, wind speed and humidity do not set the default cover. This estimate
affects illumination and haze colour without drawing cloud geometry.

The engine multiplies the scene's direct sunlight by
`sunlight_gain × (1 − cloud_cover × cloud_opacity)`. Cloud opacity rises
from 0.80 to 0.87 in humid rain. The same cover and opacity blend the sky and horizon towards
`cloud_color`. Low sunlight can warm the horizon through partial cover.
The sky also tints outdoor diffuse lighting where the scene uses atmospheric
ambient light. Scenes with an environment map retain their map lighting.
Air and sky controls require an atmosphere.

### Weather relationships

Each automatic rule multiplies smooth ramps between two input values.
At the first endpoint the factor is zero. At the second it is one.
Descending endpoints reverse the effect. A rule may combine `rain_mm_h`,
`snow_mm_h`, `humidity` (0–1), `wind_m_s` (horizontal mean during the
current wind transition) and `air_c`. Omitted or null inputs have factor
one. An empty rule therefore stays at full strength. Rain and snow rates
use the temperature split at the surface anchor or a site's reference height.
Individual gusts move particles without abruptly changing the sky.

| Automatic output | Default response |
|---|---|
| Cloud cover | Exponential with `cover_scale_mm_h` of 24. Set `cover_rule` to replace this curve. |
| Wet cloud colour and opacity | Rain 1–24 mm/h and humidity 70–94% blend `base_color` and `base_opacity` toward `wet_color` (sRGB #664BC0) and `wet_opacity` (87%). |
| Extra storm fade at 1 km | Rain 24–32 mm/h, humidity 85–94% and mean wind 12–24 m/s scale `storm_fade_1km` from zero to 60%. |

At 24 mm/h of rain and 94% humidity, cover is 63.2%, the wet colour
is fully applied and humidity removes 24.9% of the remaining contrast
at 1 km. At 32 mm/h and 24 m/s the storm removes another 60% of what
remains. The two losses combine multiplicatively. A storm already active
at tick zero starts at full rate. Scheduled starts and ends ease over
`transition_s` (3 seconds by default, at most half the event duration).
Direct control edits take effect immediately.

### Rain depth

Rain shares one particle budget with snow. At 24 mm/h a cap of 6,600
produces 5,716 candidates before clipping. Each rain candidate belongs
to one of two overlapping world-aligned volumes ahead of the camera.
By default 66% go to the denser volume with its nearest face at least
22% of the 9 m focus distance away. The wider volume also supplies
the foreground and extends the visible range to 30 m. The copies fade
at wrapping boundaries. Camera rotation selects copies without rotating
the drops or changing their velocity. The number visible depends on
the view, terrain, opacity and clipping.

The five relative opacities default to 10%, 40%, 85%, 100% and 40% at
1, 3, 6, 12 and 20 m. The first four distances scale with focus and
the fifth is two thirds of range. Opacity falls to zero at the range
limit. The shader spreads nearby streaks with a Gaussian profile and
reduces their peak intensity. Rain and snow have separate focus controls,
independent of scene depth of field and camera autofocus.

### Falling snow

Use the shared `weather_lighting.snowflakes` settings to tune the appearance
of airborne snow. In the Guide, look up `weather.snow`. For a live change,
copy `weather_lighting.settings` from `inspect_weather_lighting`, edit the following member and
send the complete settings back with `set_weather_lighting`.

```json
{
  "snowflakes": {
    "diameter_mm": [11, 39],
    "size_bias": 2,
    "terminal_m_s": [0.55, 1.65],
    "wind_response": 0.76,
    "flutter_m": 0.18,
    "tumble_turns_s": 0.65,
    "orientation_spread": 1,
    "focus_m": 7,
    "near_blur": 0.85,
    "opacity": 0.91
  }
}
```

Diameters (1–80 mm) and fall speeds (0.05–6 m/s) are ordered pairs. A
uniform rank mapped through `size_bias` (0.25–5) controls apparent size.
Values above 1 favour small flakes. Larger flakes fall faster and drift
less. `wind_response` scales horizontal wind transport from 0 to 1.
`flutter_m` sets the maximum lateral oscillation (0–1 m). Initial orientation
spread (0–1) and maximum spin (0–4 turns/s) control tumbling.

The camera selects periodic copies in two world-aligned volumes. About 67%
of candidates occupy the denser volume. `focus_m` (3–20 m) scales both.
Motion uses integrated wind travel separately from the planet's moving
origin. The shader filters an irregular cluster into soft specks at a
distance and limits motion stretch under high winds. `near_blur` and
`opacity` range from 0 to 1. The two phases share the particle cap and
draw pass. A change to focus or flight parameters may reposition samples.

Flakes below sampled ground or intercepted by projected crowns are clipped.
The particle budget, focus and camera have no effect on the amount deposited.

### Snow on planetary surfaces

In **Clima → Superfícies e poças → Neve acumulada e degelo**, adjust the
same `settings.event.surfaces.snow` fields used by gameplay and MCP.
The following defaults also apply to older projects.

```json
{
  "density_kg_m3": 100,
  "melt_mm_h_per_c": 1,
  "surface_offset_c": 0,
  "canopy_capacity_mm": 3,
  "branch_relief_mm": 60,
  "full_cover_mm": 20
}
```

The rolling 24 × 24 m patch and local Earthwork sites use the same conversion
between liquid equivalent and thickness and the same temperature-driven melt
calculation. Each receiver owns its stores. At 24 mm/h with fully solid
precipitation, 300 s supplies 2 mm of water equivalent or 20 mm of snow at
100 kg/m³. Changing density (20–917 kg/m³) preserves the mass.
`full_cover_mm` (1–1000) controls the visible coverage of a level surface.
Ground storage has no thickness cap. Only liquid precipitation and thaw
enter the film. Stopping the storm in freezing conditions leaves the snow
in place. The event schedule still limits the duration of new snowfall.
Snow uses the weather palette, the receiving material's existing rain
classification, surface orientation and crown exposure. Use the soil or
stone profile for other exposed objects. Grass and stones sample the ground
layer. Leaves and branches sample the canopy layer. Materials set to
`off` remain unchanged.

Projected crowns intercept the configured fraction of incoming snow up to
`canopy_capacity_mm` (0–100 mm of water equivalent per unit effective
cover). Excess falls to the ground. Surface temperature equals local air
temperature plus `surface_offset_c` (−100 to 100 °C). Each degree above
zero melts up to `melt_mm_h_per_c` (0–100) per hour even after precipitation
stops. Both stores share that budget. Melt bypasses crown interception and reaches the selected surface model once.
Disabling the surface feature suspends the stores. Disabling precipitation
alone lets existing snow thaw.

Use `inspect_surface_wetness` at a local point to read `snow_swe_mm` on the
ground, `canopy_swe_mm` above it and ground `snow_depth_m`. The reading
`canopy_snow_depth_m` spreads retained snow over the covered fraction of
that cell and returns zero in an opening. For example, a full crown at
76% interception, 3 mm capacity and 100 kg/m³ holds up to 22.8 mm of snow.
`snow_balance` reports litres of water equivalent for the last step over
valid cells. The residual equals initial plus snowfall minus final ground,
canopy and melt. The balance ends at transfer to the film. Recentring
precedes that step. The overlap retains both stores and new cells estimate
them from the precipitation history and projected cover.
`prime_surface_wetness` replaces both snow and water history with an
exposure at current conditions. Zero seconds clears both.

### Boot tracks and crystal highlights

The [Wobble FX snow algorithms](https://github.com/dxu/wobble-fx/tree/d5b1d662859a0cbd421bcb8e885ae4158655eb4d/snow/docs/snow)
run on deposited ground snow. A grounded planetary character with contact
enabled leaves alternating prints every 61 cm after the layer exceeds 2 mm.
Each sole presses the tread and pushes up an irregular rim. Three passes
per tick move loose snow between eight neighbours for 1.1 seconds.
Compacted areas can support a steeper face. Fresh snowfall fades the prints
over 85 mm. A thaw below 2 mm of open cover or a new local anchor clears them.

Each of the 24 latest steps owns a 96 × 96 tile at 14/2048 m spacing.
Tiles store relief, gradients and compaction. Only changed layers upload.
Overlapping marks use the most recent nonzero sample. The material traces
sunlight through the local height profile and attenuates it by the length
of snow crossed. Five candidate crystal faces per site scatter highlights
at two adjacent scales. Shadow visibility and compaction temper the result.

These are transient surface details. The terrain silhouette, collision,
water inventory and saved project are unchanged. The snow uses existing
planetary deposits and lighting. It does not simulate wind redistribution
of a full drift field or a ball sweeping out a trench.

### Shadows on weather surfaces

With planetary surface reception and directional shadows enabled, soil
and grass estimate diffuse sky cover from the projected foliage used for
interception. The 32 × 32 samples span 48 m, share the rolling patch centre
and fade to open sky at its edges. They are rebuilt with the patch and cost
1 KiB in the scene uniform. This approximates overhead foliage only. Objects
such as roofs can still cast direct shadows.

Wind continues to move direct shadows. The light raster follows the patch
in whole texels as the local planet frame moves. Soil integrates a five-texel
footprint with nine filtered comparisons and corrects depth for the ground
slope. The light's extent, resolution and authored bias remain in effect.
These lighting changes also apply during thaw and on dry weather surfaces.
They leave precipitation, interception and snow depth unchanged.

### Snow on branches

Generated wood uses the same canopy history as foliage. In the current
uniform weather field, interception, capacity and thaw scale with projected
cover. Dividing by that area gives the same depth as the full crown column.
The renderer sends that depth and local up once per frame. Detailed branch
vertices raise the upper surface after wind and contact, with less relief
on steep sides and inside the crown. The shadow uses the same displacement.
Set `settings.canopy_snow` in the botanical recipe to choose how the
generator prepares the crown. With `true` the plant render package stores
the indexed snow surfaces, their branch bindings and covered shoot lists.
With `false` the leaves keep only material coverage. Omitting the field
preserves existing recipes and packages, which prepare the surfaces when
uploading foliage. Changing this option changes the recipe hash.

Shoots contribute from above to a single upper envelope on each primary
branch. Without a branch binding, height bands separate different tiers.
A column needs at least three shoots, sufficient weighted support and
neighbouring columns. The lower skin dips into the supporting needles.
Three passes move excess relief to supported neighbours. This bounded
approximation borrows the settling principle from Earthwork. The weather
column remains the sole inventory of snow.

Both camera and shadow passes use a single 20 cm support grid. Within
12 m of the tree origin, the mesh subdivides edges where the loaded surface
turns by more than about 24 degrees. The generator uses the Loop edge
stencil to round the lips and relaxes the resulting mesh once. The coarser mesh skips subdivision and the interior
fans of the cells. Both levels share the original boundary anchors.
Accumulation reveals a growing subset of a fixed threshold field in the
plant's horizontal rest coordinates. The weather controls relief separately.
The generator records per-shoot minimum depth and coverage. For each
vertex, vertical intersections with both meshes bound the relief needed
to maintain 8 mm clearance from the upper and lower skins. Coverage is
bounded by the maximum noise lattice value over the shoot footprint.
Thresholds round up to millimetres and 32nds of coverage. The GPU skips
enclosed shoots before selecting cards or geometry in both passes and
restores them as snow melts. Both snow meshes must fit the buffer budget.
Legacy data without thresholds requires full coverage and 30 mm relief.
These are rest-pose estimates and can differ after deformation. Shared
geometry remains resident for exposed copies and thaw.

With precomputed snow enabled, the generator also projects the loaded
surface into the tree's cropped octahedral frames. An RG8 layer retains
coverage and depth at each mip. The image uses the tree's existing frame
blend and geometry transition for both camera and shadow. It approximates
the full relief at distance, with live coverage and no separate distance
fade. Recipes without baked surfaces retain material coverage on distant
images. Geometry remains subject to the shared buffer budget.
Capture statistics under `plant_foliage` report `snow_ready_templates`,
`deposit_triangles` and `buried_shoots` across templates. These are source
counts, independent of how many placements are visible this frame.
`snow_culled_copies` counts camera copies meeting the current thresholds
before frustum rejection, using template prefix sums without GPU readback.
It does not measure how many copies would have been visible.

Use **Relevo máximo nos galhos** (`branch_relief_mm`, 0–100 mm) to limit
the silhouette change. Zero keeps colour coverage. Changing this limit
preserves the water balance. To change actual retention, edit interception
and `canopy_capacity_mm`. The deposit shares the projected crown inventory
across branches. It adds no separate collision shape or mechanical load.

### Grass emerging through snow

Colour coverage and burial are separate. The grass renderer samples snow
thickness in metres at each planted root, using the same rolling patch and
open-air estimate as the ground. A 20 mm layer may cover the soil in white
while most of a tall blade still projects above it. The surface stays at
the original terrain elevation. The shader treats the point where a blade
emerges from the snow as its support. Wind, gusts and contact bend only
the exposed length. For height `y` above the planted root and local depth
`d`, the free height is `h = max(y − d, 0)`. Lateral bending scales with
`h²`, so both displacement and slope reach zero at the support. Contact
probes shorten with the exposed blade and body exclusion uses the final
rendered height. As snow melts the free length grows again, preserving
the original planting identities. The grass height used for rain impacts
also decreases with burial.

The renderer compares depth with the generated height of each blade or
stalk including tuft gain and template peaks. GPU compaction can drop
covered organs before drawing. Shadows and direct drawing use the same
height bound. When the shallowest depth exceeds the tallest possible
organ, the renderer retains its buffers and skips block selection, grass
drawing and grass shadows. Capture metadata exposes
`adapter.planet_grass.buried_by_snow`, `draws` and `shadow_blocks`.

Use **Acumular precipitação** for an accelerated preview. At
24 mm/h of solid precipitation and 100 kg/m³, each ten-hour interval
adds 2.4 m of snow in the open below freezing. To observe thaw
instead, disable precipitation and raise the surface temperature.

There are no new collision shapes, individual branch loads, footprints,
roof occlusion or global snow saves.
Outside the patch the renderer uses reference ground and crown coverage.
Local Earthwork sites retain their own checkpointed inventory described below.

### Authoring and runtime controls

Use `Engine::weather_lighting()` to read the settings and
`Engine::control_weather_lighting(Some(settings))` to replace them for the
session. The live panel and MCP share these controls. To author defaults
for a planet, put the settings object under `weather_lighting` in its
version 3 environment, alongside `visual_precipitation`. Either is optional.
Changing this lighting does not rebuild vegetation or change water budgets.

Each MCP call below is independent. Omitted settings take engine defaults.
Use the current `weather_lighting.settings` as the starting point to edit
one field. Pass `null` as the whole settings value to restore the environment.
The individual fields `cloud_cover`, `cloud_color`, `cloud_opacity` and
`extra_fade_1km` are each automatic when null. Explicit values, including
zero, override the corresponding rule. Inspect the resolved values beside
`conditions`, `wet_weight` and `storm_weight` in the response.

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

For example, this changes the storm to follow only humidity and rain,
keeps the default wet lighting and specifies all rain depth controls.
Each supplied rule replaces that rule in full.

```json
{"op":"set_weather_lighting","settings":{
  "response":{
    "storm":{"rain_mm_h":[15,35],"humidity":[0.75,0.98]},
    "storm_fade_1km":0.65
  },
  "rain_depth":{
    "focus_m":9,"range_m":30,"focus_share":0.66,"near_clearance":0.22,
    "near_blur":0.8,"opacity":0.38,"opacity_curve":[0.1,0.4,0.85,1,0.4]
  }
}}
```

Focus accepts 2–30 m. Range must be at least 2.25 times focus and at
most 100 m. The rest of the rain depth controls take fractions in 0–1.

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
