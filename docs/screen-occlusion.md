# Experimental screen-space occlusion

The renderer can optionally derive local obscurance and short directional contact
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
no invented blocker. Projected sample radius is capped96pixels. A second loop
marches at most12short world-space steps toward the sun, using a finite0.2m
screen-depth thickness window and normal offset to reduce self-intersections.
These rays supplement ordinary shadows locally; offscreen blockers are unknown.

This is a deliberately approximate **opaque-color composition**. It modulates
the already shaded opaque RGB, so direct/emissive/specular terms are also
attenuated; it does not yet separate diffuse indirect energy or implement GI.
Do not call it a physical skylight visibility solution, Lumen parity, baked AO,
or complete directional shadowing. Screen-space depth sees the nearest layer,
so thin foliage, silhouettes, hidden geometry and camera changes can reveal
limitations. A second pass reconstructs the mask using four bilinear neighbors weighted by
world-space depth proximity. Missing support keeps the original color.
The source color is never spatially filtered. There is no temporal accumulation
or new anti-aliasing; thin foliage can still shimmer during movement. Unsupported planetary/reverse-depth paths fall
back; transparent surfaces are composed afterward, unaffected by this effect.
Guides and selection outline follow the effect, retaining their own presentation.

## Opt-in and diagnostics

`IGNIS_SCREEN_OCCLUSION=1` enables the experimental path. Absence/zero allocates
no source target and adds no pass. `IGNIS_SCREEN_OCCLUSION_RADIUS` defaults1.5m,
clamped0.02..10; `IGNIS_SCREEN_OCCLUSION_STRENGTH` defaults2, clamped0..4.
Invalid/nonfinite numbers use defaults. Strength controls local obscurance. `IGNIS_SCREEN_CONTACT_STRENGTH` independently
controls the directional contact component, default1, clamped0..1; zero disables
that loop. Both zero retain the input color.
These are developer experiment options, not persisted scene/editor settings.
The human inspection launcher accepts `--screen-occlusion` and records the request.

`adapter.screen_occlusion` reports requested/active, allocated source-color bytes,
24occlusion samples,12contact steps and effective radius/AO/contact strengths. GPU profiled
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

## Delivery observations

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

Because the cost/temporal acceptance gate is pending, the feature remains opt-in.
The previous human window retains its old executable and is not silently updated.
The current canonical app binary includes this feature for subsequent launches;
use the inspection launcher's --screen-occlusion option to request it. No source
geometry/physics/save migration, extra app bundle, new tests/harnesses or push.
