# Source-owned botanical appearance

Recipe20 optionally stores `settings.surface`. The botanical graph remains the
source; triangles, chart acceleration and fixed material samples are derived.
No AI service, external asset upload or new automated test is involved.

## Coordinates and chart evaluation

Legacy sources and planar/fiber materials retain their old paths. For the new
mode, wood `material_coordinates` stores plant-local rest positions, before
instance transforms and runtime deformation. Derived material domains contain
metric guide capsules from the exact fused-cable constructor, plus guides for
ordinary woody axes. Each retains its source organ address and local clocks.
A cached, deterministic spatial index selects up to three nearby distinct cable
regions. This is a bounded local blend, not a universal atlas or vascular solver.

Every guide has a transported local frame. Two independent axial projections
use `(dot(p-a,n), arc+dot(p-a,t))` and `(dot(p-a,b), arc+dot(p-a,t))` in metres.
Their **sampled PBR channels** are blended using radial projection weights. Signed longitudinal arcs are retained, including the reversed flow through root continuations; guide frames are orthogonalized in the same f32 coordinates consumed by the GPU.
Nearby cable regions likewise blend evaluated samples, weighted by signed
capsule distance. Incompatible angular coordinates are never averaged.
No atan2 singularity or collapsed shared UV is introduced by this path.
The minimum-distance guide can still change between curved segments; sampling,
projection crossfades and geometric facets remain visual-review concerns.

The shader queries a stackless BVH and reuses its candidates for finite-pixel
height gradients. CPU material sampling and displacement use the same domains;
no new CPU/GPU exact-pixel certification is claimed. Diagnostic mode displays a
25cm grid, evaluated separately in each projection. Crossfade/doubled grid lines
are possible; this is not an assertion of a distortion-free global unwrap.

## Clocks, radius and history

For a source organ with birth `b`, expansion duration `e`, snapshot age `A` and
local axial parameter `u`, the authored local formation date is `b+e*u`.
Organ-region age is `max(0,A-b-e*u)`. Living grammars1..4 and9 derive appearance birthdays from the existing production/formation schedules and convert days to365-day years; grammars5..8 are explicitly refused by this new appearance mode until their per-organ dates are integrated. A renewal record supplies a later formation
date for the **whole addressed organ**. Future records remain stored and inactive;
records for absent historical organs remain stored and inactive. It does not
renew descendants implicitly. This is an authoring approximation, not tissue
tracking of actual cambial cells or reconstruction of environmental history.

Surface maturity is `m=1-exp(-surface_age/maturity_years)`. Young/mature colors,
roughness offsets and height gains interpolate by `m`. A dimensionless radial
expansion proxy `max(0,log(radius/initial_radius_m))` contributes bounded height
gain. It is not mechanical stress, fracture energy or a measured growth strain.
Wetness is an explicit authoring scalar; it darkens the surface and modifies
roughness. It is not simulated rainfall, evaporation, ecology or moss growth.

Rest positions stay attached during deformation. Structural growth reconstructs
the metric guides/rest surface using the same organ identities and material seed.
This prevents world-space swimming and preserves records, but resamples metric
appearance as shape grows. It does **not** implement exact advection of every
old bark particle, layer shedding, perpetual cambium or physically born cracks.
Existing botanical chronology, pruning/scars and living grammar retain their own
contracts. Setting snapshot age is distinct from a continuous gameplay clock.

## Tools and persistence

### Fixed bark for repeated trees

`settings.bark_material` accepts an opaque triplanar or fiber material recipe and a
fixed resolution. The standard material baker produces mipmapped colour,
roughness, height and indirect occlusion. The compiler samples in plant-local
rest space. Fiber coordinates follow the longitudinal parameter and a circular
frame of each axis. Junctions blend those coordinates across their collars. The existing image and geometry LODs retain the wood material.
Choose this fixed bake where the tree does not require the tissue-age model
of `settings.surface`.

Species profile2 axis rules accept `wood_surface`. Generated organs receive
the same contour edit used by the botanical authoring tools. Provide contour
stations in source metres and use material height for smaller fibres. Omit
the field for rules that should use the default tapered tube. Rule controls
`junction_refinement` and `junction_flow` use the native graft solver.

An independent moss coat on generated wood inherits the wood's wind and
contact response. The renderer uses the authored bark and coat together
inside the plant bounds and paired generator levels farther away. Cluster
selection remains available on independent wood surfaces. The wood's wind
profile carries stem and limb bending. Leaf flutter and shoot eddies belong
to the foliage profile.

The Vegetation panel exposes “Superfície viva · casca e envelhecimento”:
local metre scales, blend distance, initial radius reference, surface maturation,
young/mature relief, radial response, authorial wetness, grid, preview/apply/cancel
and explicit renewal of the selected woody organ. The source material's editable
program supplies color/roughness/height/occlusion detail.

Native MCP operations:

- `Botany.SetSurface`: optional full source surface profile, `preview`, manual policy.
- `Botany.RenewSurface`: stable event ID, source organ address, event year.
- `Botany.InspectSurface`: up to256 finite plant-local points, sampled channels,
  contributing organ IDs, organ-region age and surface age, plus memory accounting.

The first opt-in replaces legacy coordinates with plant-local rest positions.
Preserve/Reject policies can compile a reference to recover or refuse existing
manual sculpt; explicit Discard follows a normal source rebuild. After initial
binding, surface-only edits/renewals retain geometry and addresses exactly,
updating the material and source in one scene transaction. Preview is an overlay.
Independent replacement of an owned material is guarded. Structural edits and
age changes use the normal botanical compiler. Derived LOD caches are invalidated
by surface-only publication, rather than serving stale clocks/materials.
Renewals cannot be removed/changed with SetSurface; undo or deliberate whole-source
authoring remains the route for replacing history. Save/load persist source
settings and records, not only a painted adult mesh.

The template can run procedurally or cache its periodic 2D samples. Fixed maps
are cached separately from geometry-specific guides/clocks. Changing geometry
or surface time does not require rebaking the same 2D field. The small process
cache retains at most two templates. Anatomy queries and sample blending still
run in the fragment shader: fixed maps do not eliminate that runtime cost.

## Compatibility and resource scope

Botany Recipe20 reads older recipes; Source remains9. An anatomical material or
source requires Scene124; replay becomes134. Procedural material format stays1. Anatomical material assets use library4
(`IGNISMAT4` when fixed), with at most32MiB of binary domain metadata and the existing
96MiB total envelope; library1/2/3 and their1MiB binary metadata admission remain
on their earlier paths. The optional domain is serialized explicitly. GPU vertex/material layouts
are unchanged; the previously unused fourth program-info component addresses
the derived chart table. Buffer accounting includes nodes and guide records.

The anatomical mode currently accepts bump relief and planar local fields;
parallax/fiber-wrapped fields are refused rather than silently interpreted in a
different space. At most131,072 guide segments, three contributing cable groups,
1,024 renewal records and existing source/material/mesh byte budgets apply.
The index is cached per immutable domain; pathological dense overlap can still
increase traversal cost. No scene FPS or population/LOD performance is promised.

## Reference authoring

`examples/ancestral-surface.recipe.json` references the existing darker bark
recipe as content. `scripts/author_ancestral_surface.py` creates one native
snapshot at `--age`, saves editable source/scene/material and renders the full
tree, wood closeups and diagnostic grid. `--label` names the review views; source
and scene outputs have one stable current path. The tool contains no regression
assertions, expected results or automated acceptance gates.

```sh
python3 scripts/author_ancestral_surface.py --age 180 --label adult
```

Current artifacts live in `artifacts/ancestral-surface`. Inspect actual images
and observations before claiming the texture matches the reference. Model
compilation, native observations and visual acceptance are distinct gates.

## Direct native observations for this increment

The local gallery is `artifacts/ancestral-surface/review.html`. The complete
180-year source retained49,288organs/46,848leaves and2,979,401vertices/
5,761,733triangles. The field has78,960guide segments and7,889,696bytes of
packed chart/index data, separate from67,108,848bytes of fixed material samples.
The native library4 file is53,262,952bytes; save, load onto the same tree and
native capture succeeded on build`f9f690ad5b4171d5`.

The corresponding80-year snapshot compiled at the same authored quality:
49,288organs,2,986,550vertices/5,776,042triangles; its radial scale is0.7374543
relative to the reference. The40-year attempt was atomically refused by the
existing sparse-lattice budget (cell0.075408275m, derivative bound3.2035584).
No quota was raised and no sampling quality was reduced. This ancestral source
therefore still does not cover its full young-to-adult range.

At the inspected right-arm point, organ-region age stayed177.27years while an
explicit renewal at year179 changed surface age to1year. Root/trunk times and
the descendant secondary's time remained unchanged. The profile was written to
`renewal-profile.json`, then reapplied after reloading the canonical scene;
the same local ages were observed. The native surface update reported no
geometry rebuild. A separate lightweight grammar4 individual using the same
bark program advanced from730 to1095days: the stem's observed age changed2→3
years and node0 changed1→2years with source-owned appearance retained. Its
editable source and scene are `living-control.ignis-botany`/`.scene.json`.

The grid/wood closeups show that the previous angular fan collapse is absent
in the reviewed bifurcation. Blended/doubled projection patterns, crossed fine
grain, geometric facets and nonphotographic bark detail remain visible. This
is a visual improvement, not artistic acceptance or texture quality equal to
the reference/Tripo. Snapshot extraction timings are authoring costs, not FPS.
