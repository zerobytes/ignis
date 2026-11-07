# HDR display and spatial antialiasing

The optional `IGNIS_RENDER_QUALITY=1` path renders scene lighting and existing
Horizon representations into linear RGBA16Float, before one final display pass.
The public/native surface and PNG captures remain sRGB. Geometry, source assets,
LOD selection and physics are unchanged.

The quality path also uses a weighted nine-tap directional shadow comparison filter with wider spacing,
retaining receiver-plane bias handling. The ordinary path retains its original 3x3 filter.
This softens shadow transitions but does not add virtual shadow maps or contact
visibility beyond the existing shadow depth map.

The final pass applies exposure (`IGNIS_RENDER_EXPOSURE_EV`, finite -16..16,
default 0), a compact fitted filmic curve, then edge-directed spatial smoothing.
The fitted curve is not the full ACES pipeline and does not reproduce Unreal's
color management exactly. `IGNIS_RENDER_AA=0` disables spatial smoothing while
retaining HDR and the display transform. This is not temporal reconstruction;
there is no motion history or rejection of disoccluded pixels yet.

Launch with `python3 scripts/open_plant_inspection.py --quality --light-config
examples/tree-lighting-preview.json`. The launcher preserves an existing human
inspection window and asks that it be closed before replacement. Existing
windows keep their loaded executable and settings.

This path is opt-in while visual and performance acceptance are pending. It
adds a full-resolution 8-byte-per-pixel color attachment and one fullscreen pass
(up to five HDR texel reads per output pixel). At 1600x900 the attachment is
10.99 MiB. Other optional effects allocate their own resources separately.
It is not presented as a performance improvement.

The existing experimental screen obscurance remains separate and off by default.
It still multiplies final opaque color; indirect-only occlusion, temporal antialiasing and scene-space sky visibility remain work.
Editor diagnostic overlays currently share the scene display transform; egui is
composited by the editor afterward.

## Native review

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
