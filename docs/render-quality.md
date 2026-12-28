# HDR display and antialiasing

The default quality path renders scene lighting and existing
Horizon representations into linear RGBA16Float, before one final display pass.
The public/native surface and PNG captures remain sRGB. Geometry, source assets,
LOD selection and physics are unchanged.

The quality path also uses a weighted nine-tap directional shadow comparison filter with wider spacing,
retaining receiver-plane bias handling. The ordinary path retains its original 3x3 filter.
This softens shadow transitions but does not add virtual shadow maps or contact
visibility beyond the existing shadow depth map.

The final pass applies exposure (`IGNIS_RENDER_EXPOSURE_EV`, finite -16..16,
default 0) and a compact fitted filmic curve. Forward-depth views that support
temporal antialiasing accumulate subpixel camera samples using reprojected color
and depth history. The reprojector composes the transform between this frame's
and the previous frame's clip spaces in double precision on the CPU.
Edge-directed spatial smoothing is the fallback. Use `IGNIS_RENDER_TAA=0`
to select that fallback and `IGNIS_RENDER_AA=0` to bypass its filter.

Launch with `python3 scripts/open_plant_inspection.py --quality --light-config
examples/tree-lighting-preview.json`. The launcher preserves an existing human
inspection window and asks that it be closed before replacement. Existing
windows keep their loaded executable and settings.

Set `IGNIS_RENDER_QUALITY=0` to bypass the quality path. The resolve uses a
full-resolution 8-byte-per-pixel input and two history attachments. At
1600x900 each attachment is 10.99 MiB. Other effects allocate resources separately.

Screen obscurance runs separately on eligible forward-depth views and can be
disabled with `IGNIS_SCREEN_OCCLUSION=0`. Its depth reconstruction works in
coordinates relative to the camera so it can measure short distances reliably
in views far from the world origin.
Editor diagnostic overlays currently share the scene display transform; egui is
composited by the editor afterward.

## Initial spatial resolve review

Release compilation and native GPU captures completed at 1600x900, using the same
complete ancestral-tree scene, camera and light recipe. The comparison is in
`artifacts/tree-lighting/quality-review.html`, with command responses in
`quality-observations.json` and `quality-filtered-observations.json`. The final
capture returned an image and `isError: false`; no automated tests were added.

The spatial/filmic change is incremental and does not match the Unreal reference.
Canopy cavities still need scene-aware indirect visibility and temporal stability.
Two shadow-filter capture attempts exceeded the ordinary 120s command budget.
The final nine-tap path completed with an extended 240s capture budget; a Metal
compiler service was observed consuming a CPU core during the wait. Cold pipeline
preparation remains a material limitation. These captures do not establish FPS
or steady-state GPU overhead. Keep this mode opt-in pending that work and human
visual acceptance. Existing human windows were preserved.
