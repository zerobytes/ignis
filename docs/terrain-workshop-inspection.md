# Terrain workshop: local implementation evidence

These are direct native/MCP authoring and visual inspection results, not automated
acceptance tests, global topology certificates or sustained-FPS measurements.

## Delivered tools

- MCP `terrain_workshop`: describe/inspect/process/sample_surface, independent
  access inspection, shared warped-volume sampling/publication, bounded atomic
  recipe IO and plane/sphere publication with collision and explicit replacement.
- `publish_fractured_rock` retains its old mode and adds independent occurrence,
  secondary-density, scale and depth controls, plus plane-preserving Boolean union.
- Terrain5 adds optional independently seeded per-level access layout; formats1..4
  remain readable. Existing natural-terrace Rust fixture only gains the absent
  optional value, without new assertions/cases. Other runtime formats unchanged.

## Native observations

| Specimen / operation | Observed result |
|---|---|
| Planar stone,24×12m,seed2718 |669vertices/1334triangles,105source parts; planar union removed the small grid-junction faceting visible in the previous DC specimen. Reported extraction0.0198s in this run, excluding other command/render/IO costs. |
| Valley,2048×2048m,8m analysis |66049samples, height30.70253..464.36401m,131072triangles,87381material-mip samples, collision enabled. |
| Valley thermal/fluvial passes | Maximum height change6.26410m; exported sediment854.73650m³, accounting residual approximately-9.63e-6m³; maximum catchment861632m². Regional edge-outlet model. |
| Terrace/cliff crop,96×96m |9409source samples, height0.97969..29.84821m,16volume pieces,1013075density samples at0.75m;48618triangles/145854atlas vertices,1398096material samples. |
| Terrace processing | Maximum source height change0.06339m with cliff protection; sediment residual approximately-2.82e-10m³. |
| General density precision |26numerically degenerate triangles omitted in the terrace volume. The builder checks bothf64area and the actualf32area used by normal mesh validation. This does not certify manifold topology. |
| Independent accesses | Three adjacent level pairs returned visibly different seeded locations; their guide data describes the source before outer warp/erosion. |
| Shared3Dwarp | Native warped-volume publication returned252vertices/405triangles from4913samples with `cpu_shared_domain_warp`; vertical warp was enabled. |
| Radial placement | Same valley processing published through the Earth-radius6371000m chart; height range/source counts unchanged and `radial_chart=true`. This is regional placement, not planet runtime integration. |
| Namespace replacement | Replaced an earlier36-piece namespace with the one-piece valley; inspection returned only `landscape_0` as collision binding, using full mesh geometry. |
| Source IO | Recipe loaded as `watershed_study`, `world_changed=false`; original source and generated Scene remain separate. |

Initial direct publication rejected a non-canonical example Position and later
an out-of-range interpolated PBR sample. The example was canonicalized, and
sample mixing now normalizes inf64and bounds channels to their existing domains;
validation was not relaxed. General fracture integration then exposedf32area
collapse; emission was fixed to use the actual storage precision and report it.

Visual inspection also found white filter lines from unused atlas texels/mips.
Face interiors now have a dilated texel border and coherent unused-area color.
Reinspection removed the bright lines in the captured crop without changing the
geometry counts. The generalized density crop remains an artistic prototype;
standalone planar union does not imply universal repair of arbitrary density fields.

Current local evidence:

- `artifacts/rock-controls/{neutral,close,overview,side}.png`, Scene and generation metadata.
- `artifacts/terrain-workshop/valley/`: Scene, editable source, report and overview.
- `artifacts/terrain-workshop/terraces/`: Scene, source, report, overview and close view.
- `artifacts/terrain-workshop/inspection-session.json`: native access/warp/radial/replacement observations.

## Completion boundary

Release build and Clippy lib/bin completed. Warnings were denied except the
pre-existing concurrent `suspicious_assignment_formatting` lint. New code was
formatted and authoring Python compiled. No automated suite, new test, harness,
regression script, parameter sweep or profiling campaign was run/created.
A concurrent botany inference error was unblocked with a localf64annotation;
its feature files are outside this terrain change and are not accepted by this evidence.

Only the current release executable is used. All generation/capture work was
headless; the user's active world/window was not replaced or foregrounded.
Artist approval, arbitrary-density manifold guarantees, final actor traversal,
full runtime shader blending/micro-normal mixing, global catchment streaming,
planet residency integration and sustained game FPS are separate contracts.
