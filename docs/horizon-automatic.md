# Automatic Horizon integration

The normal engine frame selects compatible optimizations. Games do not need to
set inspection environment variables. Authoring data, collision geometry,
vegetation density and source materials remain authoritative.

Existing automatic paths retain frustum culling, static geometry indexing and
sharing, compact/minimal vertex streams, prepared fixed/anatomical material
caches, profitable current-frame GPU object occlusion, and static shadow caching.
Each path keeps its eligibility and cost guards; an enabled capability does not
mean every asset or frame uses it.

## Local planetary horizons

Opaque local horizon frames now select finite reversed float depth automatically.
The same near/far distances are retained; no geometry is hidden by increasing the
near plane. Opaque primitives, unique/shared meshes, prepared material streams,
regional grass and sky agree on the depth convention. Shadow maps stay forward.
The object occlusion pass still uses reciprocal eye distance; its main-depth tie
check now handles both conventions rather than turning occlusion off.

Unsupported selections, debug guides, transparency, particles, active edge blur,
orbital coordinates and experimental distant/microgeometry representations keep
their previous depth adapter. Eligibility is based on frame capabilities, not a
game/asset/species name. `adapter.camera_depth` reports the actual mode and clip.
`IGNIS_HORIZON_DEPTH=forward` remains a diagnostic reference override; games do not
need it to enable optimization.

## Exact surface template sharing

Continuous, indexed, multi-site packs with unit strides share one copy of their
geometry templates automatically. This does not thin the population, alter LOD
thresholds, replace authored materials or lower image resolution. Legacy packs
retain their supported path. The old authored `shared_templates` field remains
readable for compatibility but is no longer required for exact sharing.
`IGNIS_HORIZON_FIELD_SHARED=0` is an inspection oracle, not a gameplay requirement.

Mundo already supplies prepared binary grass tiers and enables retriangulation
and sampled support. Those visual approximations remain author choices; this
integration does not silently change them or the grass fade distances. Neither
terrain resolution nor forest/grass density is reduced to manufacture a gain.

## Quality features are separate

HDR/filmic output, screen-space obscurance, world ambient visibility, edge blur
and quad-color probes are not cost-free geometry optimizations. Experimental
world ambient visibility does not support the planetary/grass adapter. The quad
probe still shades every lane and is not real VRS. They are not silently enabled
by this integration. Planetary directional shadows and ambient visibility still
need their own supported lighting integration; no absence of these is reported
as an optimization success.

No new automated tests or harnesses are introduced. Release compilation and
native use/captures of the existing Mundo scene are the validation gates; visual
acceptance, warm GPU time, first-use shader preparation and presentation FPS are
separate observations.

## Native Mundo observations

At1200x900 with the unchanged project scene, the ordinary launch selected local
reversed depth automatically (near0.05/far20000), with indexed/shared grass and
GPU object occlusion active. The automatic image matched the control without
GPU object occlusion byte for byte: SHA256
`642aa8790fced3b51d7200ef17be3a4c67ca611bfa0d320279dbdc2521213827`.
Selecting the player restored forward depth automatically. Native captures and
JSON are in `games/land-of-survivors/artifacts/horizon-integration/review.html`.

Grass retained166,239,488 submitted triangles,96,768 selected sites,5draws and
5,722,188 GPU bytes. This is still a major geometry workload. The integration
does not imply it has reached the desired gameplay FPS. Warm named scene GPU
samples were845.52ms for the previous path and835.82/493.10ms for automatic
depth. These variable offscreen samples are not a controlled FPS benchmark or
a universal speedup claim. Cold shader setup took minutes. Frame CPU submission
remained approximately11ms in these samples. No authored game files were changed.

The final release built both `ignis` and `land_of_survivors_app`. `final.json`
confirms both camera and grass reversed depth, automatic shared templates and
active object occlusion without enabling flags. A yaw change of0.25degrees
rendered successfully. The final fixed-camera PNG retained the exact control
hash above; the moved-camera warm scene sample was850.26ms, not a matched FPS
comparison. One initialize attempt exceeded the client's120s deadline; retry
with a600s startup allowance succeeded. Its cause was not assigned to rendering.
Implementation commit:7492b95 (local). Existing human windows were preserved.
