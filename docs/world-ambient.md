# Experimental world-space diffuse ambient visibility

Opt in with `IGNIS_WORLD_AMBIENT=1` or inspection launcher `--world-ambient`.
This is a bounded, approximate static geometry visibility field, not Lumen/GI,
triangle ray tracing, atmospheric scattering or a final-color darkening filter.
It works with the inspection reversed-Z path because it does not read screen depth.

Opaque eligible static meshes, including unique/shared/procedural meshes, are
rasterized into an object-region voxel grid. Conservative triangle-box overlap
and projected area density preserve holes at the grid resolution and avoid
making density proportional to triangle subdivision count. Flat receivers
contribute within the region but do not enlarge its bounds; a flat-only scene
uses its own bounds. The region encloses nonflat mesh geometry plus a margin.
26 fixed world directions propagate approximate optical visibility to the grid
boundary; six cosine-hemisphere responses are prepared and trilinearly sampled.
The finite resolution and six-lobe angular reconstruction can blur cavities,
leak light and over-occlude dense thin geometry. Geometry outside the bounded
field, dynamic/alpha occluders and radiance/color transport are not solved.

The preparation is cached by retained geometry identity and world transform,
independent of camera and sun. It happens on the first eligible frame and when
geometry changes; this is not yet an offline cooked asset pipeline or disk cache.
Changing transforms can cause a synchronous rebuild/hitch. Unsupported primitive,
rigged/deforming/alpha/planet/grass/actor geometry disables this experimental
field, with a reason in `adapter.world_ambient`; it is not silently baked as solid.
Disabling the field releases its full volumes and retained geometry cache, keeping
only the two neutral one-texel bindings (8 logical texture bytes).

Runtime samples two RGB9E5 three-dimensional textures. Each32-bit texel encodes
three directional visibility values at1/256 steps (no stored unused alpha channel).
At128 cubed the two volumes consume16MiB; CPU temporary construction memory and
pipeline allocations are separate. Geometry remains resident as before.
`IGNIS_WORLD_AMBIENT_RESOLUTION` controls the grid (default128,32..192 subject to
device limits). `IGNIS_WORLD_AMBIENT_STRENGTH` controls the diffuse modulation
(default0.9,0..1). This is a quality/resource budget, not an asset count limit.

Constant ambient and diffuse environment light are attenuated. Direct sunlight,
directional shadow maps, environment specular and emissive light are preserved.
Material-local AO remains multiplicative with the new diffuse visibility. No
screen-space noise or camera-dependent bake is introduced. Source/save/replay,
physics and Globals buffer layout are unchanged; four resource bindings are added.
Default-off shaders compile away the field lookup; small neutral bindings remain.
No automated tests or verification harnesses are introduced. Validate visually
and measure preparation, warm cost, memory and camera movement separately.

## Reference coordinate correction

The effective recorded glTF import mapping is Unreal centimetres=(100*x,100*z,
100*y) for native metres. Wood bounds verify it at zero actor rotation: native
center[0.701736,14.8625733,2.7126565] ->UE[70.173706,271.265625,1486.25733]. The
prior preview assumed an extra negativeZ and therefore viewed/lit another side.
The comparison light now uses[-0.6275,-0.6428,+0.4394], matching recorded Unreal
pitch-40/yaw145. Comparison cameras use negative nativeZ explicitly; the generic
inspection launcher's existing default camera is preserved. This does not assert
the current live Unreal session has not been edited or establish photometric
lux/exposure/material parity. The authored scene and Unreal project are untouched.

## Native review

Release compilation and native captures completed at1200x900 with reversed-Z,
near0.05m and7,798,755 submitted triangles. `aligned-observations.json` and paired
*-aligned.png in `artifacts/tree-lighting/world-ambient` compare the same camera,
light and geometry with the field off/on. Cavity, yaw+0.25degrees and whole-tree
views were captured. The cavity is visibly darker while sunlit surfaces remain
bright; canopy interiors gain depth. The approximation is not visual parity with
Unreal or universal flicker-free acceptance.

Prepared volume:128 cubed,0.5882m cells,16,777,216 logical GPU texture bytes.
CPU preparation/upload submission was487.34ms in the aligned run and the same
cached result was retained across the three camera views. It is not repeated per
frame. Extra GPU/CPU transient allocations are not included in that texture size.
Warm named scene GPU timestamps: cavity-turned off20.56/on18.20ms and whole
 off21.09/on24.75ms. These variable small samples do not support a universal
performance claim; the named pass sum excludes the final HDR display pass.
Cold material/pipeline setup also precedes these frames. Frame/presentation FPS
and human motion acceptance remain separate and pending.

The shared scene.wgsl keeps a neutral visibility stub. Only the primary native
scene module injects world_ambient.wgsl when requested. Other native GPU consumers
and the web/catalog shader retain the neutral stub and existing resource contract;
this experiment is disabled for unsupported adapters. No web publication occurred.

Human review command (session only):

```sh
IGNIS_WORLD_AMBIENT_STRENGTH=1 python3 scripts/open_plant_inspection.py --quality --reverse-depth --near-clip 0.05 --world-ambient --light-config examples/tree-lighting-preview.json --eye 34 24 -68 --target 0 12 0 --fov 36.45935
```
