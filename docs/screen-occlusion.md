# Screen-space occlusion

The renderer derives local obscurance and short directional contact
shadows from current opaque depth. It uses geometry visible in the current frame,
not species rules, global darkening settings, a preauthored cavity mask or object
names. Existing shadow-map rendering and material preparation remain active.
It does not change geometry, collision, authoring sources, density or LODs.

## Method and bounds

One full-resolution source color target retains opaque shaded color; a separate
half-resolution R8 target stores only the occlusion mask. The scene
stores its existing depth attachment with sampling usage. The first fullscreen pass
reconstructs world positions from inverse view-projection and derives a facing
normal from the less-discontinuous pair of neighboring depth gradients. A fixed
24-point disk estimates nearby above-surface occlusion with metric radius,
angular bias and distance falloff. Missing depth/sky/offscreen samples contribute
no invented blocker. The projected sample radius is capped at 96 pixels.

The contact pass traces toward the sun from a biased receiver. Six samples
are spaced at 2, 4, 7, 11, 16 and 22 receiver pixel footprints, with the
whole ray capped at twice the configured radius. The footprint comes from
eye distance and the focal length in pixels. This keeps the first step
close to the surface even when looking down at blades from walking height.
The earlier fixed half-metre step could project a distant blade onto bare ground.

Two consecutive samples must support a blocker. A sky sample or a gap
outside the thickness window breaks the pair. The shader takes the strongest
pair and softens its contribution with depth, grazing angle and ray distance.
The window is at most 12 strides or 0.2 m, whichever is smaller. When the
depth buffer cannot resolve a gap reliably, contact fades. The normal bias
also tracks depth precision. Ordinary shadow maps remain active.

This is a deliberately approximate **opaque-color composition**. It modulates
the already shaded opaque RGB, so direct/emissive/specular terms are also
attenuated; it does not yet separate diffuse indirect energy or implement GI.
Do not call it a physical skylight visibility solution, Lumen parity, baked AO,
or complete directional shadowing. Screen-space depth sees the nearest layer,
so thin foliage, silhouettes, hidden geometry and camera changes can reveal
limitations. A second pass reconstructs the mask using four bilinear neighbors weighted by
world-space depth proximity. Missing support keeps the original color.
When all four mask samples are fully visible, the compositor returns the
source color immediately and skips the four neighbor depth reconstructions.
The source color is never spatially filtered. There is no temporal accumulation
or new anti-aliasing; thin foliage can still shimmer during movement. Unsupported planetary/reverse-depth paths fall
back; transparent surfaces are composed afterward, unaffected by this effect.
Guides and selection outline follow the effect, retaining their own presentation.

## Controls and diagnostics

Eligible views enable the effect by default. `IGNIS_SCREEN_OCCLUSION=0` skips
both passes and their targets. `IGNIS_SCREEN_OCCLUSION_RADIUS` defaults to
1.5 m and accepts 0.02–10 m. `IGNIS_SCREEN_OCCLUSION_STRENGTH` controls local
obscurance and defaults to 2 in the range 0–4. `IGNIS_SCREEN_CONTACT_STRENGTH`
controls directional contact independently and defaults to 1 in the range 0–1.
Values are clamped and nonfinite values use defaults. Zero contact strength
skips just the ray. Both strengths at zero retain the input color.
These are developer experiment options, not persisted scene/editor settings.
The human inspection launcher accepts `--screen-occlusion` and records the request.

`adapter.screen_occlusion` reports requested/active, allocated source-color bytes,
24 occlusion samples, six contact steps and effective radius/AO/contact strengths. GPU profiled
captures label the extra passes `occlusion_mask` and `occlusion_composite`; timing query capacity grows to
16named passes without changing ordinary unprofiled windows. Named-pass sums still
exclude transfers/presentation and are not gameplayFPS. Source/mask target memory is
width×height×color-format-byte-size + ceil(width/2)×ceil(height/2)
(RGBA8+R8:5.84MiB at1600×900); normal/depth are not
new separate images. Depth-store and sampling traffic remain real costs.

Typical human launch after saving/closing an old inspection window:

```
python3 scripts/open_plant_inspection.py --scene artifacts/moss-layer/current.scene.json --eye 34 24 68 --target 0 12 0 --fov 36.4593506 --light-config examples/tree-lighting-preview.json --screen-occlusion
```

The canonical installed app loads the current release on reopen. A previously
opened process keeps its old executable. No existing human process is terminated
by this experiment. No automated tests/harnesses are introduced; native capture,
image inspection, static analysis and release compilation are separate gates.

## Historical observations from the original implementation

Release compilation and native GPU validation completed. The initial shared
checkout build was blocked by the concurrent species/individual botanical unit;
that owner completed its contracts, after which the combined release compiled.
The final build log is artifacts/tree-lighting/build.log. No foreign botanical
files were changed or included in this unit.

Same complete tree7,798,753triangles(+2ground), light, camera and1600×900 resolution
were captured off/on. Eye[22.789,21.125,42.413],target[17.97,19.578,33.79],vertical
FOV36.4593506 approximately follow the user's Unreal debug-camera values after
coordinate conversion. This does not photometrically match Unreal materials/GI.
Final evidence: artifacts/tree-lighting/occlusion-half-observations.json and
occlusion-half-{off,on}.png. Actual adoption reports2passes,800×450mask and
6,120,000extra image bytes (5.84MiB),radius1.5/AO2/contact1. Off reports0bytes,
0passes/inactive. Main geometry count remains7,798,755. Existing prepared
materials, indexing, object visibility and shadow caching remain available.

Visual inspection found darker cavities/root contacts and separation of foliage
layers. The first full-resolution raw mask accentuated foliage grain; filtering
and then half-resolution depth-guided reconstruction reduced work and avoided
blurring source colors. Foliage noise/halos, view-dependent missing blockers and
motion stability still require human review. This is not Unreal visual parity.

The final warm three timestamp observations for mask+composition were1.28,
44.66and57.29ms; ordinary scene/shadow times also varied substantially. Earlier
full-resolution and paused-inspection samples are retained separately as
occlusion[-filtered,-idle]-observations.json and must not be mixed with final
half-resolution data. These observations do NOT establish a reliable overhead
or FPS promise. Existing human inspection was temporarily paused for a second
collection and its PLAY/FPS state restored without moving camera or closing it.
Native FPS attempts produced null presentation samples; the warm attempt also
ended nonzero in the OFF control's shutdown. No failure is attributed to the new
shader from that control. Those attempts are invalid performance results, retained
as occlusion-live[-warm]-observations.json, not converted to FPS estimates.

The original experiment required an explicit opt-in. The current default
and the switches for isolating the two effects are described above.
