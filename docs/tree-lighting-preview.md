# Tree lighting comparison — EAF-233 / Horizon

Coordinate correction: the recorded glTF import maps native metres to Unreal
centimetres as `(100*x,100*z,100*y)`, verified by exported wood bounds at zero
actor rotation. The previous negative-Z assumption was incorrect. The active
recipe and explicit comparison command below are corrected; historical captures/timings below used
the previous camera/light orientation. See `docs/world-ambient.md` for current
optional ambient visibility.

The user's Unreal/native tree screenshots motivate a controlled lighting preview.
This unit adjusts existing lighting only. It does not implement sky visibility,
SSAO, Lumen, temporal antialiasing, HDR exposure or a new geometry optimizer.
Ambient/sky contribution is still unoccluded in the renderer. The preview makes
that limitation less dominant by reducing uniform fill and emphasizing existing
directional shadows; it is not a replacement for indirect-light visibility.

The authoring scene and complete7,798,753triangle specimen are unchanged.
`examples/tree-lighting-preview.json` is a normal Light configuration: sun
[-0.6275,-0.6428,0.4394], ambient0.04, direct1.15 with warm RGB[1,.96,.9],
environment0.16 and a2048 shadow centered[0,12,0]/extent35/bias0.0008.
Sun direction approximately follows the Unreal preview's authored rotation after
coordinate conversion; lux/exposure are not photometrically matched. The initial
bias0.00015 revealed floor shadow stripes and was replaced before delivery.

`open_plant_inspection.py --light-config` applies that configuration only to the
session through SetLight. It never saves over the authored scene. To open:

```
python3 scripts/open_plant_inspection.py --scene artifacts/moss-layer/current.scene.json --eye 34 24 -68 --target 0 12 0 --fov 36.4593506 --light-config examples/tree-lighting-preview.json
```

Compatible current default optimizations remain active: prepared anatomical
coordinates, fixed-map hardware texture sampling, lossless indexing/compact
streams, shared resources/instancing, frustum/object GPU occlusion and static
shadow cache. Captures actually report1,502,723prepared-anatomy triangles,
3,560,448minimal-stream triangles,15,189,513selected indices,7,798,753detailed
plant triangles, cache reuse and object occlusion active. Occlusion kept all
three plant components in this view; no invisible-leaf culling or geometric LOD
saving is claimed. Microgeometry remains inactive because the prototype package
belongs to a different source. Field-template instancing does not apply to this
ordinary mesh scene. Experimental regions/quad-color probe are disabled.

## Native observations

Current release on Apple M4 Pro/Metal,1600×900, same geometry/camera per A/B,
three captures per lighting mode, first discarded from warm interpretation.
Whole pose eye[65,36,105]/target[0,14,0], verticalFOV36.4593506. Close pose
[28,20,56]/target[0,12,0] uses the same FOV. This is a controlled native lighting
comparison, NOT a matched current Unreal-frame benchmark: the screenshot's free
camera differs. No automated tests/harnesses or new binary were created; no Rust
source changed. Existing release was reused.

Close final GPU named-pass sums17.72/23.25ms versus baseline15.45/35.69ms;
CPU draw preparation/submission about6.1ms, capture PNG wall129–135ms. These are
small variable samples, not gameplayFPS or a proven performance improvement.
The shadow base is rebuilt after changing light, then reused; copied depth cost
is outside the named pass sum. Source/model preparation is cold (~9.4s for GPU
geometry/charts), not a per-frame cost. Source loading/preparation also precedes
interactive window availability.

Evidence: artifacts/tree-lighting/{observations,close-observations}.json;
baseline/directional[-close].png. Image inspection found increased separation
between lit and shadowed foliage/trunk. White leaf microstructure, unoccluded
sky light, ordinary finite shadow map and lack of temporal reconstruction remain
visible limitations. Human acceptance and live FPS are pending. The native live
window opens the same single canonical Ignis app with mouse/WASD/vertical flight
and presentation FPS enabled; its actual viewport can differ from1600×900.

Live delivery: the native window was opened and raised through CUA, and the tree
was visibly confirmed with directional lighting and free-flight controls. Its
title reported roughly35–38FPS during inspection. This is a live observation
at that window's actual size, not a matched Unreal benchmark or all-view minimum.
The human visual/motion acceptance remains pending. No previous human session
was closed. Launch metadata is artifacts/plant-inspection/launch.json.
