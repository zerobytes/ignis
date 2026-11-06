# Finite planetary horizon

The transported offline player view can opt into an explicit finite landscape
distance with `SetPlanetHorizon`. This is independent of the older atmospheric
omission certificate and does not change the planet's source, seed, physical
samples, collision resolution or saved location.

```json
{
  "op": "set_planet_horizon",
  "horizon": {
    "distance_meters": 20000,
    "detail_start_meters": 2500,
    "detail_end_meters": 16000,
    "contrast_at_limit": 0.3,
    "mountain_color": [0.10, 0.16, 0.22],
    "sky_color": [0.48, 0.60, 0.72]
  }
}
```

Pause the active planetary session before changing this profile. Passing `null`
restores its original atmospheric coverage. `InspectPlanetRuntime` exposes the
profile, coverage mode, radius and resident tile counts. A reset retains the
profile. It is session state, outside Scene/replay/save/network formats. The
orbital atlas remains a separate presentation and does not consume this profile.

Surface shading blends smoothly to a constant mountain color between the two
detail distances. Beyond `detail_end_meters`, normal/material/lighting variation
does not contribute to the displayed color; the terrain's sampled geometry and
depth still preserve its contour and occlude more distant terrain normally.
Extinction is derived as `-ln(contrast_at_limit) / distance_meters`. Contrast is
therefore still positive at the final distance; it is not a percentage of pixels
guaranteed visible through other mountains. This is artistic aerial perspective,
not physical scattering or a geometric LOD reduction.

The radius is Euclidean camera-to-surface distance. Main opaque, transparent,
distant and auxiliary visibility depth passes use the same radial cutoff, plus
a matching finite projection. Beyond the final radius the background is shown.
A mountain crossing that boundary is clipped there; whole objects beyond the
radius are not brought into view. A visibly contrasted final boundary can appear
or disappear as the camera moves: it is an explicit view distance, not a hidden
claim that the omitted surface has become indistinguishable from air.

Residency covers the complete radius plus the existing 512 m movement/camera
margin, independent of look direction. Geometry is installed atomically before
the new profile becomes visible. The existing 4096-tile and 2M-vertex limits stay
in force; an oversized request fails and retains the previous coverage/profile.
Physical tiles are synchronized without resetting the actor. Clear-air/global
streaming, asynchronous preparation and a universal performance guarantee are
not introduced by this profile. The current local projection bounds the profile
to 27 km; the orbital path has its own contract.

Land of Survivors loads `world/mundo.horizon.json` before starting offline play.
The initial radius covers 1008 visual tiles (1,097,712 source vertices at 32
subdivisions) and four physical tiles at the original spawn. Counts may change
with location. The editable world source and location hash are unchanged.

Direct native use on the saved valley position loaded 1006 visual tiles and
three physical tiles; cold preparation of the larger coverage took about seven
seconds on this Mac. This is preparation time, not frame time. The released
engine and game compiled, native capture `artifacts/mundo/horizon.png` was
inspected, and the updated game was opened with its existing review character.
The surrounding slopes now appear in the actual game viewport. No automated
test, harness or suite was created or run. Visual acceptance and performance
remain separate; source sampling can still produce visible facets and seams.
