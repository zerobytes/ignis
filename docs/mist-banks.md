# Low, wind-transported mist

The fog preset in the [wind panel](mist.md) creates a bank. Existing scenes keep their
authored envelopes. A scene 162 mist zone opts in with `"bank": {}` and can
use Add or Replace. Set `release` to false. Rising smoke and steam can still
use the independent trajectory-based plume mode. Tint, limits and exclusions
act in document order on the visible result. An exclusion after a bank can
hide the gas while letting it pass through. Use barriers to divert it.

Example fragment for the mist document in a scene or the SetMist command.

```json
{
  "zones": [{
    "id": "Pond",
    "size": [18, 3, 14],
    "center": [0, 1.5, 0],
    "density": 0.24,
    "variation": 0.9,
    "scale_m": 4,
    "wind": 0.35,
    "bank": {
      "refill_s": 5,
      "decay_s": 14,
      "margin_m": 24,
      "turbulence": 0.6,
      "cohesion": 0.7,
      "settling_mps": 0.12,
      "follow_ground": true
    }
  }],
  "barriers": [{
    "center": [10, 2, 0],
    "size": [4, 4, 5],
    "resistance": 1
  }]
}
```

- The horizontal footprint describes production. The extra margin on each
  side admits transported gas with a soft fade at the outer boundary.
  Increasing it also increases the cell size. Wind and drift use the same
  field and units as authored mist. Bringing in clear air faster than a source
  can replenish a patch opens a gap. Uniform incoming fog can fill it again.
- Refill and decay are exponential time constants in seconds. Smaller refill
  means faster recovery. Decay acts everywhere, including outside the emitter.
  Timing, fades and climate affect new emission. Disabling a bank clears it.
- Y is the centre above the local ground when following terrain, or the
  absolute wind-frame height otherwise. The vertical extent sets the approximate
  ceiling. Settling opposes rise. Cohesion couples the three levels, turbulence
  warps the source and flow, and variation sets the optical contrast.
- Barriers are axis-aligned boxes in absolute wind coordinates. Resistance
  ranges from zero to one. The surface cache samples static earthwork or the
  planet's terrain sampler and estimates drag from ecological tree placements
  or recognized local tree roots. Imported local tree IDs can be supplied in
  automatic.canopy_assets. Trunks have a solid core at ground level.
  Local fixed box bodies also contribute their footprints to the resistance
  atlas. Narrow obstacles can expand to a grid cell or fall between samples.
  The coarse resistance atlas affects gas transport. With interactions
  enabled, [shared wind tiles](wind.md#local-refinement-around-obstacles)
  supply fine velocity and displacement. The shader fades its coarse
  estimate of deflection where local currents resolve it. Solid masks
  continue to prevent gas transport through blocked cells.
  This approximation does not solve pressure, conserve mass exactly or
  modify gameplay, vegetation wind, collision or water.
- Up to six banks and 128 barriers per document. A fixed 128 × 128 atlas
  slice per bank stores three concentration levels and a height offset.
  Two RGBA16F histories and one four-float terrain record per cell use
  512 KiB per bank on the GPU. One batched compute pass advances all banks
  when the simulation crosses a six-tick boundary. Interpolation and fine
  detail run in the normal fog integration pass. No history pass is needed
  for static zones, paused redraws or disabled mist.
- History belongs to a renderer. Zoom, a viewport resize or a change of
  sampling tier can reuse both transport textures, their wind phases and
  sunlight history. A new renderer, an incompatible bank layout, changing
  the presence of the sunlight volume, a rewind or a gap over one second
  seeds the current source again. Short gaps use a
  single longer transport step. Captures at the same tick may differ after a
  seek and continuous playback. Optical history stays local to the renderer.
  [Dense currents and body contacts](fluid-contacts.md) have separate CPU
  state with checkpoint support. Terrain and tree proxies are baked on
  scene/environment changes. Live terrain edits between rebuilds are
  outside this model.

## Cloud detail and sunlight

Both sections are optional in the mist document. They can be enabled
independently in the wind panel and through the same SetMist edit. Omit both
to retain the appearance of existing banks.

```json
{
  "clouds": {
    "grouping": 0.52,
    "porosity": 0.82,
    "erosion": 0.58,
    "filaments": 0.55,
    "contrast": 0.94
  },
  "sunlight": {
    "shadows": 0.78,
    "self_shadow": 0.56,
    "indirect": 0.25,
    "forward": 0.28
  }
}
```

All nine values range from 0 to 1. Cloud structure applies to transported
banks. The zone's scale in metres determines the size of a cluster and its
variation determines the influence of the texture. Higher grouping favours
smaller cells. Porosity opens gaps, erosion roughens their edges, filaments
retain thin connections and contrast increases the density difference.
These controls affect the optical appearance. They leave the replenishment,
wind, obstacles and underlying three-level transport intact.

A single 64³ RGBA8 texture holds periodic gradient noise, two cellular
frequencies and the difference between the two closest feature distances.
Each bank samples it at three related scales using the wind phase. Its 1 MiB
allocation is shared across zones and survives viewport resizes. The
erosion pattern is shared between the camera and light and stays fixed
for the same parcel of gas at the same time. There is a one-time CPU bake when
enabling clouds in a renderer.

When cloud structure is active, the GPU builds seven levels of a 64³
periodic texture of optical density and edge shape. The density curve is
evaluated before averaging. Each integration sample uses its projected size
in metres to filter the moving pattern. Fine detail remains procedural up
close. The extra texture uses about 1.14 MiB across the whole view. The
levels are generated when the cache is created or the cloud controls
change. Moving the camera or walking does not rebuild them.

For shallow fog, a depth interval can intersect the bank well away from
its midpoint. The renderer reads concentration at the same crossing as
the cloud detail. When a view sample approaches the width of a transport
cell, four bilinear taps spread out smoothly over the surrounding area.
This limits aliasing without changing the transport grid or adding a
per-frame pass. The view grid still limits very small visible features,
including a distant body's wake.

Sunlight uses the same directional shadow projection as visible geometry.
Each integration interval projects to a segment in the shadow map. A segment
up to one texel long uses a single filtered comparison. Longer segments use
two comparisons, then four beyond two texels. The samples spread continuously
as the segment grows, reaching the midpoints of four equal parts at four
texels. Each comparison uses the depth at its own position along the ray.
This reduces repeated silhouettes from fine branches without jitter between
frames or extra density evaluations. Very fine details can still alias when
the projected interval is much wider than four texels. This also works for
ordinary fog and plumes. Shadows fade near the edge of the light map.
If the scene has no shadow, direct light is unobstructed by geometry.
The strength of forward scattering controls the glow looking toward the sun.

With transported banks and positive self-shadow strength, one extra
compute pass integrates optical depth through the combined media along
sunlight columns. It runs with transport at 10 Hz. Two 96 × 56 × 48 RGBA8
volumes retain transmission at two attenuation rates. They use 1.97 MiB
in total. The volume is centred on the combined bank bounds. Widely
separated banks can extend outside it. Between updates the camera samples both in world space and
interpolates. The more transmissive channel supplies approximate
indirect fill. This is a bounded local approximation. Shadow detail depends
on the scene shadow map, the light volume fades toward its boundary and
indirect light does not trace multiple bounces through geometry.
