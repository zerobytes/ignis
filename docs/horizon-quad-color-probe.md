# Distance-based quad color probe

Experimental visual probe, not VRS and not a shading-performance optimization.
Set IGNIS_HORIZON_QUAD_PROBE=1 only in the child process environment. Renderer
requests SUBGROUP only if supported; unsupported devices retain the original
shader. Ordinary runs do not request this additional feature.

Continuous native groundcover shares lane0 color using quadBroadcast. The minimum
of four quad distances drives a smooth transition from20 to40meters; close quads
retain original color. Coverage, positions, depth, template selection and shadows
are unchanged. Quad helpers are primitive-local: this is not an arbitrary2D
screen-space depth/rate map or a portable coarse rasterization extension.
All lanes still shade before broadcasting, deliberately providing a visual
feasibility baseline. Do not advertise reduced shader invocations or a FPS gain.

Release compilation and direct native Metal capture succeeded on2026-11-06.
Sources: actual Land of Survivors Mundo scene/runtime and the three botanical
recipes referenced by world/mundo.grass-sources.json; no source density edits.
Separate paused processes captured800x600 images with the flag on/off. The first
shader attempt failed because shared is a reserved WGSL identifier; the corrected
shader compiled and both processes exited normally. Human app sessions remained
untouched. No new automated tests or harnesses were introduced.

Both paths report sixdraws,631visibleblocks,161536selectedsites from921600sites,
575893504submittedtriangles,zero shadowtriangles and101308976GPUbytes. Capture
metadata is under artifacts/horizon-visibility/quad[-source]-mundo.json and PNGs;
logs quad-probe.log and quad-source.log. MaxRGBA8 difference120, mean absolute
channel difference0.4918 across the full image,73271changedchannels. These figures
are observed approximation, not visual acceptance or a guaranteed error bound.
No timing/FPS comparison was performed. Capture duration is not a render metric.

The next unresolved step is reducing actual color evaluations with valid
coverage/depth reconstruction. This probe does not implement that step, and
cannot fix the575.9million triangles that remain selected. Keep the extension
proposal in docs/design/wgpu-variable-rasterization.md separate from this probe.
Only /Applications/Ignis.app remains the installation target; its existing link
uses the newly compiled target/release/ignis when reopened.
