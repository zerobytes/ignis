# Regional hydrography

Author the valley first. The same regional pass accepts sampled Terrain Workshop
heights and a tangent patch of spherical relief. It runs before tile publication.
Choose a region large enough to include the catchments feeding the playable
valley. Each edge is an open drainage boundary. A cut across a lake lowers its
spill elevation. Separate tile-sized solves will lose upstream contributions.

## Generators

On a planet, use document version 3 and put this operation last in
`document.operations`. Existing version 1 and 2 documents still load. The chart
has zero reference altitude. Coordinates are metres right and back from the
origin, with forward along negative Z. This example spans 2048 m on each axis.

```json
{
  "kind": "watershed",
  "region": {
    "origin": {
      "direction": [0, 1, 0],
      "forward": [0, 0, -1],
      "altitude_meters": 0
    },
    "resolution": 257,
    "spacing_meters": 8,
    "bank_detail": 3,
    "settings": {
      "spring_area_m2": 100000,
      "recharge_mm_day": 2,
      "current_decay_m": 9,
      "meander": 0.85,
      "lake_bound": true,
      "bankfull_width_m": 12,
      "channel_form": {
        "width_variation": 0.32,
        "soil_depth_m": 2.0,
        "bedrock_erodibility": 0.08
      },
      "incision_m": 1.2,
      "min_lake_area_m2": 500,
      "min_lake_depth_m": 0.25
    }
  }
}
```

For a Terrain Workshop recipe, put just the contents of `settings` in the
optional `hydrography` field. This uses the recipe's own spacing and XZ origin,
after warp and erosion. Omit the field to leave the original surface alone.
An empty object uses the original discharge-only defaults. `process` and `publish` include the
carved bed. Standalone mesh publication bakes terrain only. The continuous
planet player provides the permanent water surface and Earthwork integration.

| Setting | Effect |
| --- | --- |
| `spring_area_m2` | Minimum upstream area for a perennial channel. Increasing this leaves fewer headwaters. |
| `min_inlet_length_m` | Optional minimum routed length from the farthest spring to a lake (0–10,000,000 metres). Short isolated drains keep their catchment contribution without opening a permanent channel. Spill connections between lakes remain eligible. |
| `recharge_mm_day` | Effective steady recharge over the contributing area. This controls the estimated discharge and current speed independently of the active rain event. |
| `current_decay_m` | Optional distance in metres (0.1–1000) over which excess kinetic energy falls to 37% on a flat reach with constant discharge. Omit for discharge-only currents. |
| `meander` | Lateral displacement in local channel widths, from 0 to 2. Omit or use zero for the original short corner smoothing. |
| `lake_bound` | Set to true to publish only perennial channels draining into lakes inside the chart. Defaults to false for open regional boundaries. |
| `bankfull_width_m` | Reference channel width at a spring. Width grows downstream up to 2.5 times this value. A minimum raster footprint keeps diagonal reaches connected. |
| `channel_form` | Optional curved bed with variable cross-sections. Omit to preserve previous recipes. |
| `incision_m` | Maximum vertical excavation or bank fill, including at confluences. |
| `min_lake_area_m2`, `min_lake_depth_m` | Keep depressions meeting both thresholds at their natural spill elevation. |

Priority-Flood supplies spill elevations and an acyclic order through flats.
Slopes use the steepest descending neighbour. Reverse accumulation counts each
upstream cell once. Headwater discharge in cubic metres per second is
`area_m2 * recharge_mm_day / 86400000`. Each reach bends toward its dominant
tributary and cuts a tapered cross-section. Adjacent reaches share the bed at
junctions. Channel dimensions are artistic controls. The springs approximate
long-term baseflow and the lakes start full. There is no evolving aquifer,
seasonal depletion or time-dependent river routing at regional scale.

## Bends and destinations

The drainage graph uses [Priority-Flood](https://arxiv.org/abs/1511.04463).
With `lake_bound`, the generator walks from receivers towards sources and
records the first qualifying lake for each upstream cell. A spillway can
feed another lake. Branches can join, and each cell has one downstream
receiver. A distributary delta would need a separate discharge split.
Flows reaching the chart edge without a lake still contribute to catchment
area but get no permanent channel. A chart with no qualifying lakes will
therefore have no perennial rivers in this mode. Include the receiving
basin when choosing the chart origin and span.

The inspection report names the outlet policy in `outlets`. It counts
omitted grid links in `excluded_boundary_reaches`. In lake-bound mode
`springs[].outlet_xz_m` points at the receiving shore. The lake's
`spill_xz_m` describes the drainage potential even when its outgoing
channel falls outside the published network. A wider minimum footprint
and a minimum wetted core keep the channel connected across diagonal and
steep sections. New springs gradually open over three reference widths.
The bed still respects the excavation limit. Water height
can follow local relief where that limit prevents a level cross-section.

For positive `meander`, the generator accumulates phase by distance along
the drainage graph. It uses a nominal wavelength of twelve local widths
with a secondary oscillation, displaces points across the valley, then
smooths the dominant path through shared junctions. Steeper grades, springs,
lake mouths and the chart edge limit displacement. Velocity follows the
new segments. The design draws on [Langbein and Leopold's work on
meanders](https://pubs.usgs.gov/publication/pp422H) and [measurements of
curvature and channel width](https://pubs.usgs.gov/publication/70185557).
The lateral offsets approximate curved channels on an existing heightfield.
They do not simulate bank migration or fit a particular surveyed river.

## Variable channel sections

Set `channel_form` to an object to enable the following controls.

| Field | Range | Default | Effect |
| --- | --- | --- | --- |
| `width_variation` | 0–0.65 | 0.32 | Fractional strength of two overlapping width cycles along the channel. |
| `bank_softness` | 0–1 | 0 | Broaden alluvial shoulders, favour shelves inside bends and merge tributary cuts smoothly. Try 0.8 for broad valleys with gravel shores. |
| `soil_depth_m` | 0–1000 | 2 | Reference thickness of removable soil above the resistant substrate in metres. |
| `bedrock_erodibility` | 0–1 | 0.08 | Fraction of the remaining cut into rock after soil removal. |

At least one layer must allow excavation. For example, a potential cut of
3 m with 2 m of soil and a rock factor of 0.08 removes 2.08 m. The water
depth also accounts for a bank above the waterline. The estimate is a
generated equilibrium profile. The base profile leaves the terrain material intact.

The generator joins nodes with cubic Hermite curves, divides each link into
three spans (up to eight on softened banks) and indexes them by chart cell. Positive planetary
`bank_detail` samples the sections directly inside each cell. Zero uses
the baked grid. The minimum bank width is 1.72 grid intervals, so reduce
sample spacing to resolve narrow streams. The 2.5× cap on catchment scaling
applies before width modulation. At a lake the bed extends through the
shoreline. The base flare of 38% fades over three reference widths.
Soft banks add a shorter flare near open water and vary bend spacing with
position. The rise of the proposed valley wall limits each bend. At a
confluence only distinct branches contribute to rounding the cut.

### Water level across a valley

With `channel_form`, the generator surveys the original ground along
the meandering axis and subtracts the designed freeboard. A downstream
pass propagates spillway ceilings. An upstream pass raises low stations
to at least the receiving level. Tributaries share the junction station.
Each lake retains its surveyed spill elevation above the reference sphere.

In the detailed planetary mesh, perpendicular projection onto the nearest
axis span determines the reference water level. Bank noise, outer-bend
scour and gravel bars affect the bed independently. The generator cuts
the high side and can build up the low bank, blending back into the
hillside over 0.45 local radii beyond the lip. The actual water depth is
the positive difference between level and bed elevation. A negative
difference locates the shoreline between mesh vertices. Inside a lake,
the inlet can carry momentum without raising its equilibrium level.

The coarse planetary mode interpolates wet grid elevations, so narrow
bends remain limited by the survey resolution. The grading limit can
leave an outcrop above water. This static construction does not simulate
bank failure, flood routing or centrifugal rise in bends. Local waves
and obstacle wakes are superimposed at render time.

With positive `bank_detail`, soft banks also compress relief near the lake
spill plane. A shallow shelf carries the same sand and gravel material
above and below water when geology is present. This local reconstruction
leaves the routing grid and the surveyed spill elevation intact. Wind adds
directional wavelets to reflections and refraction over slow permanent water.
Their strength follows the existing surface `waves.wind` control. They change
optical normals only and do not move the shoreline or add water volume.

The deeper channel shifts towards the outside of bends. A modulated
pool and riffle sequence uses six local widths as a starting interval,
informed by the [US Forest Service stream morphology guide](https://www.fs.usda.gov/biology/nsaec/fishxing/publications/PDFs/AOP_PDFs/AppendixA.pdf#page=21).
The discharge and slope model still estimates velocity independently.
The live surface panel and `hydrography.channel_form` report bank widths
and approximate soil and rock volumes measured on the routing grid.
Bank widths refer to the designed section including the exposed edges.
The actual wet width depends on lateral slope, bends and overlapping reaches.

## Channel geology

Add `geology` inside `channel_form` to shape a static bed. Omit the object
to keep the original cross-sections, mesh refinement and surface appearance.
Both the Terrain Workshop and planetary watershed accept the same settings.

```json
{
  "width_variation": 0.4,
  "soil_depth_m": 2.5,
  "bedrock_erodibility": 0.1,
  "geology": {
    "rock": "gneiss",
    "seed": 73,
    "soil_variation": 0.65,
    "outcrop_scale_m": 7,
    "deposit_m": 0.48,
    "stone_spacing_m": 3,
    "boulder_diameter_m": 2.4,
    "stone_detail": 1
  }
}
```

| Field | Default | Effect |
| --- | --- | --- |
| `rock` | `granite` | Choose `granite`, `basalt`, `gneiss` or `sandstone` for the whole watershed. Affects the shape of the resistant surface, colour and fragment selection. |
| `seed` | 13 | Unsigned 32-bit seed for the mantle, deposits and stones. |
| `soil_variation` | 0.65 | Fractional departure from reference soil thickness, 0–1. |
| `outcrop_scale_m` | 7 | Characteristic patch size in metres, 0.5–1000. |
| `deposit_m` | 0.48 | Maximum thickness of the mobile cover in metres, 0–100. Set zero to leave the cut uncovered. |
| `stone_spacing_m` | omitted | Optional spacing of candidate cells in metres, 0.75–1000. Omit for no individual stones. |
| `boulder_diameter_m` | 2.4 | Upper nominal block size in metres, 0.25–8. Coarse, exposed patches favour larger stones. This setting is independent of spacing. Blocks may overlap in piles. |
| `stone_detail` | 1 | [Rock generator](rocks.md) fixed subdivisions 0, 1, 2 give 20, 80, 320 triangles. Mode 3 allocates 80–1,280 triangles by nominal diameter and varies weathering and fracture planes. |
| `moss_cover` | 0 | Colonization potential, 0–1. Larger emergent blocks favour moss near the average splash zone. Fast flow, steep faces and dry tops reduce cover. |

The moss mask uses diameter as a proxy for [stone stability](https://www.journals.uchicago.edu/doi/10.2307/1467574).
It affects both procedural and mapped stone materials. It has no flood or
growth history. The permanent stage sets the reference height.

Set `populations[].species[].niche.riparian` to true in a planetary
environment to restrict a template to dry ground near a permanent channel
or lake. The search uses a 9 m pad on the regional wet-cell index, so its
extent depends on chart resolution. Exposed bed cover reduces establishment.
The existing slope, patch, habitat and competition controls still apply.
Without a watershed these templates produce no plants.

The generator estimates transport potential from local fall across a channel
width and any inherited velocity head. A higher value tends to thin the
mantle and reduce deposits. Sheltered sides of bends accumulate more sediment.
Cover is limited by the local excavation, leaving room for a central flow path.
These are authoring heuristics. They do not integrate sediment mass over time
or reconstruct a flood record.

Inspect `hydrography.channel_form` for gross excavated volumes, estimated
`sediment_m3` placed back in the cut, and `visible_rock_samples` where the
product of bed coverage and exposure reaches 0.5 on the coarse routing grid.
Exposure describes the substrate even underwater. In a channel, `water.bed`
reports local mantle thickness, retained deposit thickness and three 0–1
weights for exposure, gravel and bed coverage. A dry bank can have a bed.
Terrain Workshop reports the nearest grid sample. Planetary inspection uses
the same sampling mode as the terrain.

The planetary surface runtime blends exposed rock, gravel and sand on the
terrain and suppresses grass on exposed channel surfaces. An authored
`material.detail` texture takes precedence over this blend. Stones use fixed
watershed coordinates, sit partially buried in resident triangles and join the
collision mesh. They are added after water generation and excluded from grass
support. They create local surface wakes without rerouting hydraulic flow or changing height queries.
Terrain Workshop exports the shaped height field without the runtime stones
or shader. Recheck the spawn and camera after changing the recipe.

The individual stones use the [Rock2](rock-materials.md) mineral shader
with lithology palettes and per-block variation. Three planar projections
in fixed tile coordinates keep the grain visible on vertical faces. The
bed blends sand with two filtered sizes of partially embedded pebbles.
Their relief changes the lighting and has no collision of its own.

In mode 3 the tile reserves 42 vertices for every stone, then prioritizes
stones of at least 0.85 m for 162 vertices and blocks of at least 1.65 m
for 642 vertices. Ties use the placement seed. Each tile allows 4 million
candidate visits, 96,000 additional stone vertices in fixed modes or
165,000 in mode 3, and 300,000 vertices total. The global resident limit
still applies. Increase spacing or lower detail if the budget is exceeded.
Moving the camera does not change a stone's mesh. Changing the recipe can
alter its surface and collider, so check clearance around spawn points.
Monitor `resident_channel_stones`, `resident_channel_stone_triangles` and
`terrain_vertices` with `inspect_planet_runtime`.

## Downstream current

When `current_decay_m` is present, traverse the drainage network from sources
to outlets. At confluences the incoming excess squared speeds are weighted
by the contributing discharge. Additional local recharge enters at base
speed. A lake dissipates the incoming excess before the outlet.

For reach length `s`, downstream drop `dh` in the drainage potential and
decay distance `L`, the fraction retained is `a = exp(-s/L)`. The new excess
squared speed is `a * incoming + 2 * g * dh * L * (1 - a) / s`. The planet
supplies gravity. Terrain Workshop uses 9.81 m/s². Add this to the squared
base speed from discharge and cross-section, take the square root and cap
at 5 m/s. The cross-section slows the edges of the channel.

This is a steady estimate of current along the route. It leaves the authored
channel profile and the regional water budget intact. It does not enforce
dynamic continuity between discharge and wetted area. Rain still uses the
local time-stepped Earthwork fluxes. Short waves from contact drift with the
combined flow on the physics clock, without transferring extra water volume.
The shader advects small ripples in the local direction with two overlapping
phases to avoid stretching at bends.

### Current entering a basin

Each active channel ending in a lake supplies its terminal speed, direction,
half-width and discharge. A steady surface current spreads through wet face
neighbours of that basin. Its half-width grows by 0.25 m per metre downstream.
Squared speed decays exponentially over `current_decay_m` (two initial radii
when omitted) and in proportion to the initial width divided by the local
width. The current tapers to zero across the sides and before the shorter of
six decay lengths and twelve radii. Overlapping currents mix as vectors
weighted by local flow contributions. The bake allows 32 million cell visits
across all inlets.

Lake samples can therefore report nonzero `velocity_m_s` with zero
`discharge_m3_s`. The inlet does not add a second source of water, change the
spill elevation or pass its excess energy through to the lake outlet. The
current is a depth-averaged approximation, without vertical stratification
or return circulation.

Surface rolls travel with that current. Their height is limited by the wet
column. Fast, shallow entries can also entrain air. Local rainfall contributes
the drift of the excess layer. Earthwork sites use the velocity difference
between adjacent wet columns to drive the same rolls, including for liquid
mixtures that share a velocity field. The visual displacement does not change
the hydraulic inventory or the sampled water level.

## Bank geometry

The planetary `region.bank_detail` setting accepts integers 0–4. Zero or
omission preserves the triangular raster. Positive values use continuous
sections when configured and quadratic B-splines otherwise, with small irregularities
fixed in chart coordinates. The lake bed varies near the shore while the
lake level comes from the spill elevation. Sampling, collision, ground cover
and the water surface use the same regional source.

Each extra pass can halve the spacing at the waterline. A 6.08 m raster
targets 1.52 m at level 2, 76 cm at 3 and 38 cm at 4. These are targets.
The base tile density and the split budget also constrain the final spacing.
Deep interiors skip the fine passes. For continuous channels the mesh also
follows the dry crest. Along the bank the generator compares the signed cut
at the midpoint against linear interpolation. The threshold is 6% of the
target spacing on shallow submerged slopes and 25% on dry slopes. Grading
can change from cut to fill without creating a sharp crest. This guides
sampling within the pass budget and does not bound the final vertical error.
Shared edges use identical samples regardless of player position. When two
sides split, the shorter diagonal connects the remaining quadrilateral.
At level 4, one extra pass targets wet/dry edges in
continuous channels. A 6.08 m raster can reach 19 cm there. The final
water triangles use signed clearance where the channel provides a dry
bank elevation above the water. This lets the contour cross an edge
between vertices. Hydraulic depth stays nonnegative. Recheck the spawn
with `query_planet_placement` after changing the bed.

## Inspection and gameplay

Use `engine_command` with `op=query_planet`, `query.kind=inspect` and the full
`query.document`. Inspect `hydrography` before choosing a spawn. It includes
totals, the largest 32 lakes with spill points and deepest points, and up to 32
springs with outlet coordinates. Use `query.kind=sample` with `directions` to
read bed altitude and `water` at specific sites. The equivalent Terrain Workshop
operations are `inspect` and `sample_surface`. The latter reports the nearest
grid sample for hydrological attributes.

Each reported lake includes `inlet_count` and `diffuse_drains`. They count
direct dry-to-lake grid crossings that qualify for a channel, respectively
retained and suppressed by the length setting. Several upstream springs
can share one crossing. The live water panel lists the retained count
beside each lake's area and deepest point. A qualifying depression can
hold water with zero surface inlets. Its equilibrium volume alone cannot
identify a groundwater source.

The regional report includes `peak_channel_speed_m_s` before lateral taper
and `flat_reaches_with_inherited_current`. On a planet it also gives
`bank_target_m` and `bank_detail`. The storage estimate uses the regional
raster, before local bank reconstruction.

In play, `inspect_planet_runtime` includes the regional summary, the player's
`perennial_water`, `terrain_vertices` and the number of resident water triangles.
The window title and `chart_xyz_m` use chart X and Z in metres and the
player centre's radial altitude for Y. These values survive local origin
changes. The label describes the perennial column below the actor. **Rio**
has positive discharge, **Lago** has water with zero channel discharge and **Solo** has no
perennial surface. Rain can still produce a puddle on **Solo**.
Before upload the renderer checks groups of water triangles against the
current camera frustum, including any local rain rise. Rust callers can
use `Engine::planet_hydrography`, `planet::Sampler::sample` and
`Engine::surface_wetness`. The live surface panel shows the regional counts.
Use the existing water optics and short-wave settings for reflection, clarity,
shore depth and wave resolution.

The permanent surface follows the same refined terrain triangles as collision.
Perennial depth and current are available to the local Earthwork views, grass
and foot waves. With Earthwork enabled, rain above the equilibrium level is
mobile. The rain balance tracks only the mobile water and weather stores.
Regional storage stays in the watershed report. Moving the observer never adds
baseflow to the weather inventory. Surface water is visible without an active
storm. The orbital renderer does not draw the surface water pass.

## Cost and scope

The spherical source supports one watershed with an odd 17–513 samples per side,
spacing of 0.25–1000 metres, and a chart limited to 20% of the radius. Choose
a coarse spacing for broad rivers or low-detail games. For finer streams,
target at least two samples across their width. Near a cube face centre the
base terrain spacing is approximately diameter divided by
`2^level * subdivisions`. The surface mesh can halve that spacing up to three
times near wet cells before the optional bank passes. Keep the hydrology spacing at least as large as this
finest terrain spacing for visible narrow channels. The 2M resident vertex
limit and 300k vertices per refined tile still apply. Rasterization is limited to 32M channel neighbourhood
samples and reference widths of at most 32 intervals. A single cached map is
reused for identical documents. The existing rolling Earthwork grids determine
the size and cost of the active simulation.

## Local rock and gravel textures

A planet project can supply optional `channel_materials` in the scene's
`.runtime.json` companion. Load the project scene in the editor, in Play
or via the project API. Inspect `channel_materials` in `inspect_planet_runtime`
for the loaded resolution and widths. Omitting the block keeps the procedural
materials. The geometry, collision and channel settings are independent.

```json
{
  "channel_materials": {
    "rock": {
      "diffuse": "materials/rock.png",
      "arm": "materials/rock_arm.png",
      "displacement": "materials/rock_height.png",
      "width_m": 1.5, "relief_m": 0.05
    },
    "gravel": {
      "diffuse": "materials/bed.png",
      "arm": "materials/bed_arm.png",
      "displacement": "materials/bed_height.png",
      "width_m": 2.9, "relief_m": 0.1
    }
  }
}
```

Supply seamless square PNGs of one common power-of-two size from 64 to
2048. Paths are relative to the project. Diffuse is sRGB. The linear ARM
map supplies ambient occlusion in red and roughness in green. Metalness is
ignored. Height uses red or grayscale, white high, reduced to eight bits
on import. Width is the physical repeat size (0.1–100 m). Relief scales
the height range for lighting (0–0.5 m), without moving collision or
geometry. The four RGBA8 layers with mipmaps cost about 85 MiB on the GPU
at 2048, or 21 MiB at 1024. The native renderer shares the maps across
tiles. A project-supplied rock map overrides the procedural rock palette.

## Local current around obstacles

Perennial streams locally displace the rendered surface, its optical depth
and its normal. The splitting current carries ripples through the disturbed
area. There is no painted foam mask. This is a free-surface approximation
for rendering. The sampled hydraulic velocity, discharge, collision, KCC
forces and water inventory stay unchanged. No trail persists after removal.

- Each obstacle samples the incident current in the watershed frame. Rock
  placement caches this vector with the wetted footprint in tile space.
  Enabled non-sensor entity colliders sample it each frame. Rotation into
  the player frame applies equally to rock position and flow. Horizontal
  body speed relative to the stream modulates amplitude only. Turning an
  upright collider keeps its local width. The planet session currently
  admits a single Player/KCC.
- The velocity head `speed² / (2 g)` uses the planet's gravity. The model
  scales this by 0.82, caps it at 56% of radius, 46% of depth and 0.29 m, then
  applies motion, submergence and author strength. Smooth pressure lobes
  give an upstream rise, lateral shoulders and a longer downstream dip.
  The upstream peak sits 1.12 radii ahead of the obstacle centre. The
  downstream breakers start at one radius upstream, preserving that peak.
  Displacement is limited to 36 cm in either direction and depressions
  are limited to 55% of local depth. The profile and limits are artistic
  choices, not an empirical fit. A nearly still channel has no pressure wake.
  See [USGS, open-channel energy](https://pubs.usgs.gov/of/1988/0707/report.pdf#page=51)
  and [free-surface profiles around cylinders](https://pdfs.semanticscholar.org/ddfe/92e40ad5906badbc626d35690da1d13ae06c.pdf#page=12).
- A 32 by 32 index of 6 m cells limits the search to 24 influences per
  cell, prioritizing live bodies. Within 32 m, shared edges near obstacles
  can split up to four times, with the finest spacing reserved for breaking
  waves. Local faces outside the view including displacement are skipped.
  Child triangles share the wave evaluation at each parent corner and midpoint.
  Beyond 32 m the existing mesh carries the
  disturbance, fading over 60–94 m. Dry points retain their original
  elevation. Rock footprints use the permanent water level.
- The project field `channel_wake_strength` defaults to 1. Set 0 to skip
  or up to 2 to amplify. Inspect `resident_wet_stones`, `local_current_obstacles`,
  `nearest_current_obstacle` and `channel_wake_strength` with
  `inspect_planet_runtime`. The nearest record distinguishes body
  `velocity_m_s` from river `current_m_s`. Its `head_scale_m` is the scale
  before spatial attenuation, not a measurement at a vertex.

### Breaking water

The planet project link exposes three independent scales from 0 (off)
through 1 (default) to 2. Wave height follows the hydraulic wake.

- `channel_aeration_strength` models light scattered by suspended bubbles
  along the refracted ray in the top 34 cm. The bed grows less distinct
  with optical path length. The water still reflects the sky and objects.
- `channel_foam_strength` covers a fraction of the surface in the strongest
  streaks, reducing both reflection and transmission.
- `channel_spray_strength` controls the amount of airborne spray at breaking
  shoulders. Droplets use the same instanced particle stream as precipitation
  and can appear in dry weather.

Turning off obstacle wakes still permits whitewater on fast shallow reaches.
`inspect_planet_runtime` reports all three scales and the source estimates
`channel_aeration_potential` and `channel_foam_potential` at the actor
before local obstacles and shading.

The renderer estimates aeration from speed, depth, rock and gravel
exposure, and the Froude number `speed / sqrt(gravity * depth)`. The depth
term has a 5.5 cm floor. A speed ramp from 0.85 to 2.65 m/s and a Froude
ramp from 0.92 to 1.87 suppress slow films and deep quiet reaches.
Exposed rough bed raises the background potential quadratically, with
a ceiling of 0.255 before the project scales. The
second source is pressure relative to obstacle radius and incident speed,
concentrated along the shoulders and downstream shear layers. These
thresholds are visual tuning parameters. They do not predict air volume.
The shader blends two overlapping parcels travelling with the deflected
current. Each new parcel enters at zero weight with a distinct spatial
offset. The sequence wraps with the existing 600 second water clock.
Both components receive sun, shadow and ambient light. These are optical
approximations with no persistent inventory or transport after the source
disappears. The regional river does not add a dye to Earthwork liquid columns.

Within 32 m each shoulder forms a curved standing wave with a lip and a
trough. Pulses move along the lip. Two shorter wave trains meet downstream
and produce asymmetric transverse rolls. Height and analytical slopes use
the same phases in the flow frame. The pressure field controls the mesh
even when both whitewater controls are zero.

The obstacle contribution to surface foam follows the raised lips and
positive peaks of the rolls. Entrained air also leaves a weaker submerged
trail. Both fields share the background riffle potential. Local shear
controls surface roughness independently of the moving bubble density.

The base shading normal uses the downstream grade of the permanent surface.
The tile bake accumulates area vectors from fully wet triangles and projects
the slope along the current, capped at 1.25 m/m. Clipped shoreline triangles
do not contribute. Pressure and rain still displace the surface radially.
The shader adds ripple and wake gradients to the grade before reflection
and refraction.
The spray pass samples water on both sides of up to 32 nearby obstacles
within 26 m. It reconstructs up to 768 drops from the last half second of
simulation ticks. Their launch energy derives from the obstacle head.
Gravity acts relative to a local downhill tangent estimated over one metre.
Capture metadata reports the number of submitted droplets separately from
precipitation under `adapter.particles.channel_drops`. This is a frame
count before occlusion. A moving emitter uses its current velocity
to estimate the launch position. Drops have no secondary collision solver,
mass exchange or feedback into discharge.
