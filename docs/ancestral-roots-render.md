# Ancestral tree: extended root system and offline lighting

`examples/ancestral-roots.recipe.json` is an editable asset recipe layered on the
current source-owned surface study. It configures the native radial root
operator, not an arrangement of separate mesh tubes. Twelve primary roots use
distinct continuing stem cables; the earlier seven-cable profiles are retained
on the crown. Two binary descendant orders create84root axes, compared with18
in the previous six-primary/one-order source.

The larger study uses a0.20m extraction cell instead of0.16m, with the same
0.002m authored field tolerance and fixed material resolution. All46,848leaves
and their contour parameters remain, with7longitudinal samples instead of8
per blade to fit the total mesh budget after the additional roots.
This is an explicit tessellation tradeoff within the existing budgets, not a
claim of identical geometric sampling. The initial0.16m attempts were refused
by the existing sparse-lattice budget; quotas were not increased.

Spread, taper, exposure, depth, seed and ramification remain native source
parameters. Roots are authored near a plane; this is not a soil-growth or terrain
avoidance simulation. The recipe's length target is roughly the crown's reach,
and the visible extent must be judged in the captures rather than inferred from
the nominal spread parameter alone.

Each root also receives the existing native rest-deformation field: seeded
binormal curvature changes sign from base to tip, giving broad S-curves while
keeping joins attached. Depth and exposure bury distal ends gradually instead
of displaying every terminal as an exposed spike. These controls are authored
in the botanical source, not applied to the exported mesh in Blender.

```sh
cargo run --release --example author_ancestral_roots
/Applications/Blender.app/Contents/MacOS/Blender --background --factory-startup \
  --python-exit-code 1 --python scripts/render_ancestral_roots.py -- --stage build
/Applications/Blender.app/Contents/MacOS/Blender --background --factory-startup \
  --python-exit-code 1 --python scripts/render_ancestral_roots.py -- --stage final
```

The current source, native scene, native capture, bridge data and single Blender
scene live in `artifacts/ancestral-roots`. Re-running replaces the current
outputs. `--export` on the Rust example exports the already saved native scene
without extracting the botanical surface again.

The bridge imports unchanged native positions/triangles with a rigid Y-up to
Z-up rotation. The native fixed bark field is exported as linear float texels;
six metric projections use face-local guide frames and corner weights. This is
a render approximation of the mature anatomical material, not a complete port
of the native pixel shader, dynamic clocks, filtering or interaction. Leaf
translucency, subtle color variation, ground and lights are Cycles look
development. Source identity, growth and native material stay in the native
botanical asset.

The offline presentation uses Cycles/Metal, AgX, a warm sun, broad sky fill,
indirect light, denoising and a4096×2730PNG plus a linear32-bit EXR. The smaller
preview is reviewed before the final. These images demonstrate an offline
presentation, not Ignis runtime lighting parity, frame rate or population cost.
No new automated tests or acceptance harnesses are part of this authoring tool.

The new source also exposed a stalled knot-detail projection. The native
projector retains its original normal-based iteration when that succeeds, then
tries central differences of the actual scalar field with bounded steps and
backtracking. If derivatives stall at a medial ridge, a bounded neighborhood
search brackets a sign change and bisects the actual field. The surface
tolerance and final refusal remain; an exhausted
iteration does not silently publish an unprojected point. The additional work
occurs during authoring/extraction, not on each rendered frame.

## Current native observation

The final180-year source has49,354organs, including84root axes and46,848leaves.
Its tree meshes contain2,728,705vertices/5,260,290triangles. Among wood vertices
owned by root organs at or above the authored ground plane, the maximum radial
reach is37.4579m; non-root wood reaches31.7477m. Some roots therefore extend
beyond the branch projection; the source is not trimmed to an exact crown
outline. The native scene was loaded and captured at2048×1365on release
`49d5560891219fde`; the scene includes two additional ground triangles.

The offline camera and distant Mist-pass perspective are presentation choices.
Mist starts160m from the camera and blends the distant background over240m;
this is compositing, not simulated volumetric scattering. The final setting is
up to512adaptive samples with a0.008noise threshold and denoising. Native
captures, source measurements and offline renders are kept separate in the
local gallery. Artistic acceptance remains the user's decision.

Every headless render process explicitly reselects Metal devices, because
factory-startup preferences are not stored in the scene file. The authoring
tool refuses an unavailable Metal device instead of silently falling back to
CPU for the final image.
