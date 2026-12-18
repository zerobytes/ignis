# Plant habitat on a planet

Planetary populations and regional grass can use a shared, optional habitat
region in a version 3 environment. Placement happens when the environment is
loaded. A grass window that moves with the player samples the same frozen
fields. No simulation water is spent and existing individuals do not grow,
die or migrate as weather changes.

## Authoring

In the environment JSON, add a top-level `habitat` object. This example
covers 256 × 256 metres. Its climate uses the Terrain Workshop schema. Both
`climate` and `grass` are optional.

```json
{
  "center": {"direction": [0, 1, 0], "forward": [0, 0, -1], "altitude_meters": 0},
  "cells": [64, 64],
  "spacing_meters": 4,
  "climate": {
    "seed": 88, "humidity": 0.18, "humidity_variation": 0.12,
    "climate_period_meters": 30, "sea_level_meters": 0,
    "sea_temperature_celsius": 19, "cooling_celsius_per_km": 6.5
  },
  "grass": {
    "materials": {"stone": 0},
    "light": [0.2, 0.8, 1, 1],
    "moisture": [0, 0, 0.4, 0.95]
  }
}
```

Set `populations[].species[].niche.habitat` independently on each species.
For example, the following profile prefers moist ground with partial light,
a sufficiently thick surface layer and little standing water.

```json
{
  "light": [0.1, 0.3, 0.65, 0.95],
  "moisture": [0.1, 0.55, 1, 1],
  "temperature_celsius": [0, 15, 25, 40],
  "water_depth_meters": [0, 0, 0.01, 0.08],
  "top_layer_meters": [0, 0.12, 500, 500],
  "materials": {"stone": 0, "sand": 0.35, "loam": 1}
}
```

Grass and species accept the same fields. The numbers are authoring examples.
Each ordered band `[a,b,c,d]` has weight zero outside the interval, smooth
ramps on a–b and c–d, and full weight from b through c. Equal endpoints
make a hard edge. Light and moisture range from 0 to 1. Material IDs come
from the exported site, with a 0–1 weight per listed ID.

Weights multiply. Missing channels, unlisted materials, absent profiles and
points outside the region contribute a factor of one. Without a region the
original placement rules apply. A specified but missing or malformed resource
fails the load, so a typo cannot silently repopulate the world.

The habitat factor scales existing occupancy before the seeded species draw.
The usual competition, patch variation, scale response and one-plant-per-cell
limit still apply. For grass it scales the probability of admitting a root
alongside the region, altitude, slope, clearing and procedural canopy rules.
The separate `grass_shade` rule still uses potential cover. Neither that rule
nor the light estimate traces actual crowns.

## Using simulated ground

Earthwork and planetary physics use different frames. In an ordinary paused
offline scene, export one site's current columns through `engine_command`.
The saved values include transient reservoirs that a recipe cannot reproduce
without advancing time.

```json
{"command":{"op":"export_plant_habitat","site":"meadow","path":"world/meadow.ignis-habitat"}}
```

Make the resulting file available under the planetary project root and set
`habitat.earthwork_snapshot` to its project-relative path. The snapshot uses
version 1 JSON, up to 512 × 512 columns and 64 MiB. It records the source site
ID and simulation tick. The author explicitly aligns the site centre to
`habitat.center`, with site +X to the right and +Z opposite the forward
direction. Spacing stays in metres. The site keeps its original cell size.
Each point reads a single column within the intersection of the two regions.
This transfers attributes only. The planet retains its height source, physics
and collision. Choose matching regions when terrain correspondence matters.

Load the environment before publishing grass, using the project's environment
link or `load_planet_environment`. Repeat export and reload to refresh the
snapshot. Projects with prepared blocker masks should rerun their existing
groundcover preparation after editing environment JSON. The blocker bits are
independent of the sampled suitability.

## Data sources and limits

| Channel | How the value is obtained |
| --- | --- |
| Material and top layer | Exposed Earthwork layer ID and thickness. An empty column has zero thickness. This gives no nutrient or root penetration model. |
| Water depth | Simulated free water in the column, in metres. Visual-only water is ignored. |
| Moisture | Stored soil water divided by the exposed material's configured capacity, clamped to 0–1. If unavailable, use the loose-ground wetness indicator when enabled, then the optional regional estimate. A measured zero takes precedence. |
| Temperature | Local Earthwork weather air temperature at the column surface, otherwise the optional climate lapse estimate. Visual-only weather contributes no data. |
| Regional estimate | Sample the actual planet height function. Terrain Workshop priority-flood drainage supplies catchment area and depression fill potential. The shared climate function combines these with authored humidity and seeded variation. This is a resolution- and boundary-dependent wetness index. It supplies no free water. |
| Light | Estimate at load from scene ambient, direct intensity, linear colour luminance and cosine of incidence on terrain normals. Excludes occlusion, actual canopy transmission and daily or seasonal integration. |

The region has 2–512 cells per axis with 0.05–1,000 m spacing, subject to the
planet's existing source work budget. Terrain and light use a fixed tangent
grid with bilinear interpolation. Its projection excludes the opposite
hemisphere. Use a local region and allow margin for drainage at its edges.

`inspect_planet_runtime` reports `habitat.at_actor`, moisture and temperature
sources, Earthwork provenance and habitat multipliers in population/species
order. The multipliers apply at the actor's direction. Population counts cover
the entire planted population. Grass `planted_sites` counts admitted roots
in the resident window before organ exclusions and rendering.

The terrain shader still tints the ground using its distance, altitude and
slope rules, even in gaps in the planted geometry. Use the root count and
nearby geometry to inspect planting. A matching distant colour field, canopy
occlusion and time-dependent establishment would be separate extensions.
