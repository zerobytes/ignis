# Environment-guided moss placement

`settings.moss_layer.habitat` is an optional, persistent authoring profile for
any procedural plant with an independent moss coating. It affects the coating's
placement field; bark geometry/material, source organs, fine moss material and
geometric cushion settings remain independent. Vegetation exposes the profile
under **Camada independente de musgo → Distribuição por ambiente acumulado**.
The same typed settings are accepted by `Botany.SetMossLayer` through MCP.

## Placement and coverage

Each refined bark-support vertex receives a priority combining:

- Source-local height relative to an authored ground plane. Basal moisture
  decays exponentially with height. Buried surfaces lose suitability smoothly
  across the retention scale; they are not treated as ideal damp shade.
- Authored humidity, average rain and dry-wind exposure.
- Surface orientation towards an authored representative sun direction and up.
- Optional ray queries against the plant's actual wood and foliage meshes.
  A sun probe estimates direct exposure; an upward probe estimates sky access.
  Wood blocks the probe, while a foliage hit applies `foliage_opacity` once.
- Positive concavity estimated from neighbouring bark positions and normals.
  Metric curvature increases the local retention contribution.
- Configurable moisture and shade preferences, available diffuse light and
  minimum-light response. Darkness is not equated with favourable shade.
- The existing seeded, warped patch noise for local irregularity.

Habitat strength blends the legacy noise with the environmental priority. A tiny
seeded tie-break avoids constant-score degeneracy in uniform habitats. The
existing area-weighted threshold search then selects the requested percentage
of bark surface. The percentage is a coverage target, not a biological forecast.
At high targets less favourable surfaces can be selected; 100% deliberately
covers everything. No habitat queries are needed for the 0%/100% endpoints.

The scalar field is interpolated over the bark support before patch clipping.
The previous rounded-border/cushion generation and bindings remain in use.
`InspectMossLayer` reports actual covered area and optional area-weighted basal,
sun-facing and upward-facing bins. These bins use triangle centroids/normals;
"sun-facing" is an orientation category, not an occlusion measurement.

## Persistent profile, not the frame's light

All directions and heights are in source-local coordinates, independent of the
plant instance's translation. `sun_direction` points **towards** the average sun;
it is not the renderer's light-travel vector. `up` defines the vertical and ground
plane. There is no hard-coded north/south preference.

Humidity, rain, exposure and light availability are authored long-term inputs.
They are not measured weather history. Moving the rendering light, camera or
live wind does not update this profile or redistribute the coating. Applying new
habitat settings or rebaking the plant at another growth state recalculates it.

This is an interpretable authoring approximation, not a calibrated ecosystem,
water-flow solver or full hemispherical radiance calculation. The ground is a
plane, and ray queries include this plant only. Nearby scene objects, terrain
heightfields and weather/time systems are not queried automatically. Their
influence can be approximated through the profile inputs for now.

## Execution, compatibility and controls

Habitat work runs only in the botanical bake. Temporary triangle acceleration
structures are dropped after scoring. Runtime keeps the ordinary baked coating
mesh/material; there are no new habitat shaders, runtime rays or per-frame moss
regeneration. Cold bake CPU/memory cost increases when self-shading is enabled;
there is no new FPS claim. Disable `self_shading` for authored directional
exposure without mesh ray queries.

Missing habitat preserves the previous noise-only path, and zero strength uses
that same score without ray structures. Existing saved sources are not silently
upgraded. The two ancestral example species profiles explicitly opt into the
new habitat profile for future individual generation. The optional field is omitted when absent. Habitat-bearing sources
require botanical Recipe33 / Scene137 / replay147; Source9 and protocol5 remain
unchanged. Habitat changes invalidate the derived geometry, while material-only
changes retain the existing fast material update. Input validation rejects
non-finite values, zero orientation vectors and invalid metric scales.

The complete editable example is `examples/moss-habitat.json`. Unit controls are
0–1; `ground_height_m`, `base_falloff_m` and `retention_scale_m` are metres.

## Native authoring example

```
python3 scripts/author_moss_habitat.py
```

The authoring script creates a compact scaffold/root specimen from the native
RS fig source, with thinner axes to satisfy current sweep-integrity guards. It
is a distribution study, not a replacement for the approved ancestral tree.
Both instances have the same organs, geometry recipe, seed, material, cushion
settings and requested 35% coverage. Only habitat strength changes from 0 to 0.9.

The stable output folder `artifacts/moss-habitat/` contains native sources,
`current.scene.json`, two base views, a gallery and `authoring.json` with native
inspection results. `--coverage`, `--habitat` and `--source` permit further asset
authoring. This is not an automated test or acceptance harness. Existing large
tree galleries and human windows are preserved. Visual acceptance, full-tree
application and performance measurements remain separate from build success.

## Observed native comparison

The 35% comparison completed with identical bark area, 126.07941537776716 m².
Measured covered fractions were 0.3499999929 (noise) and 0.3500000005 (habitat).
The environmental specimen moved coverage away from buried surfaces and changed
its orientation distribution: upward-facing covered area was approximately
13.43 m² versus 11.61 m² in the noise-only specimen. These are observed metrics
for this compact specimen, not universal ecological or performance guarantees.
The images show coating continuing along exposed roots and a side of the trunk.
Neither image is a new full ancestral tree or a realism/lighting benchmark.
