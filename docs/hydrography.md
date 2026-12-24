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
    "settings": {
      "spring_area_m2": 100000,
      "recharge_mm_day": 2,
      "bankfull_width_m": 12,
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
An empty object selects the defaults above. `process` and `publish` include the
carved bed. Standalone mesh publication bakes terrain only. The continuous
planet player provides the permanent water surface and Earthwork integration.

| Setting | Effect |
| --- | --- |
| `spring_area_m2` | Minimum upstream area for a perennial channel. Increasing this leaves fewer headwaters. |
| `recharge_mm_day` | Effective steady recharge over the contributing area. This controls the estimated discharge and current speed independently of the active rain event. |
| `bankfull_width_m` | Reference channel width at a spring. Width grows downstream up to 2.5 times this value. A minimum raster footprint keeps diagonal reaches connected. |
| `incision_m` | Maximum vertical excavation, including at confluences. |
| `min_lake_area_m2`, `min_lake_depth_m` | Keep depressions meeting both thresholds at their natural spill elevation. |

Priority-Flood supplies spill elevations and an acyclic order through flats.
Slopes use the steepest descending neighbour. Reverse accumulation counts each
upstream cell once. Headwater discharge in cubic metres per second is
`area_m2 * recharge_mm_day / 86400000`. Each reach bends toward its dominant
tributary and cuts a tapered cross-section. Adjacent reaches share the bed at
junctions. Channel dimensions are artistic controls. The springs approximate
long-term baseflow and the lakes start full. There is no evolving aquifer,
seasonal depletion or time-dependent river routing at regional scale.

## Inspection and gameplay

Use `engine_command` with `op=query_planet`, `query.kind=inspect` and the full
`query.document`. Inspect `hydrography` before choosing a spawn. It includes
totals, the largest 32 lakes with spill points and deepest points, and up to 32
springs with outlet coordinates. Use `query.kind=sample` with `directions` to
read bed altitude and `water` at specific sites. The equivalent Terrain Workshop
operations are `inspect` and `sample_surface`. The latter reports the nearest
grid sample for hydrological attributes.

In play, `inspect_planet_runtime` includes the regional summary, the player's
`perennial_water` and the number of resident water triangles. Rust callers can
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
times near wet cells. Keep the hydrology spacing at least as large as this
finest terrain spacing for visible narrow channels. The 2M resident vertex
limit still applies. Rasterization is limited to 32M channel neighbourhood
samples and reference widths of at most 32 intervals. A single cached map is
reused for identical documents. The existing rolling Earthwork grids determine
the size and cost of the active simulation.
