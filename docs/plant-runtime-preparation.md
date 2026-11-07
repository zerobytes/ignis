# Prepared plant presentation (EAF-233)

The botanical recipe, organ identities, chronological state and editable rest
geometry remain the source. Rendering a stable plant consumes cached mesh and
material resources. Moving a camera or an instance does not regenerate a plant.
An explicit age/source/edit operation prepares the changed snapshot; this work
is distinct from drawing its successive frames. Mechanical simulation remains
a separate, optional activity.

## Shared fixed PBR images

Native renderer consumers use the same `render::shader_source` and scene/depth
bindings. Fixed procedural maps are uploaded as linear RGBA16Float image arrays
with hardware bilinear/trilinear filtering. Color/roughness, response
(metal/height/opacity/occlusion) and variable emission/transmission retain their
channels. Constant emission/transmission stays in material metadata instead of
allocating or sampling an image. Float32 samples and editable recipes are not
modified or removed from the CPU source.

Three size classes (up to 64, 256 and 1024) avoid padding every small tile to the
largest image in a scene. Within a class, smaller tiles repeat periodically in
their slice; scaled coordinates and the authored mip chain retain their native
sample frequency. No mip generation or field evaluation occurs per frame.
Recipes/domains sharing the same fixed sample Arc share image layers. Changing
age, mapping scale or tint without changing that payload does not upload it again.
Device array-layer overflow falls back to the existing float32 storage path.
Byte-identical loaded/regenerated tiles can rekey their CPU identity while
retaining the GPU images. The CPU fixed-field baker also shares immutable sample
payloads by recipe/resolution through weak references; changing only anatomical
clocks does not require repeating the same 2D field calculation. Dead cache
entries do not retain pixel buffers.

This is a GPU representation change, including half-float quantization and
hardware interpolation rounding, not an exact-pixel guarantee. Existing portable
browser packets keep their float32 buffer representation and binding contract.
Explicit live recipes and legacy 3D pattern materials retain their authored
evaluation semantics; they are not silently replaced by an arbitrary-resolution
image. The plant geometry generator is not run to shade those materials.

## Prepared anatomical coordinates

Static shared opaque anatomical surfaces prepare coherent guide selections at
each face and evaluate their independent metric coordinates, blending weights,
surface maturity and growth response at its corners. Up to three guides, with
two projections each, are retained. Guide slots are sorted for stable indexing.
The fragment shader interpolates these attributes and samples the PBR images;
it no longer traverses the anatomical guide BVH or reconstructs its local frames.
Different UV charts are sampled independently and their results are blended.
Lighting, tile scale, image detail and normal-filter controls remain independent
of mesh density. Both normal-filter modes remain available.

The derived GPU cache key includes geometry, normals, shading/representation and
anatomical-domain identity. Immutable Arc ownership prevents pointer reuse from
aliasing old data. Domain edits retire obsolete prepared entries, including a
material-only change with unchanged positions. Rest-coordinate edits and growth
replace geometry; evolution/clock changes replace the domain. Tile-size changes
reuse metric charts. Source IDs, geometry topology, collision and source files
are not rewritten. Multiple instances reuse the same prepared geometry.

This interpolation approximates the original per-fragment chart selection;
large/coarse triangles or rapidly varying fields can differ. Diagnostic anatomy,
legacy embedded moss, masked/transparent surfaces, nonshared deforming streams,
and actively playing botanical mechanical overlays (including rigless shared
uploads) retain the original material lookup. The session marks only its own
assets dynamic, so they never rebuild static charts at each mechanical step.
Planet clipping and selected LOD representations also retain the original path. A
separate moss mesh with triplanar material uses the shared image preparation.
Existing wind/physics/editing functionality is preserved through that fallback;
this increment does not claim the same cost for actively deforming plants.

Static neutral/constant-material assets also use lossless indexing when it saves
bytes, even for one instance. This applies to leaves, grasses and shrubs by
material eligibility, without species-specific rules or reduced geometry.
Anatomical prepared streams include all attributes in indexing identity, so
seams, normals and source triangle order survive. Shadow and occlusion pipelines
consume the matching vertex strides.

The shared renderer specializes constant, fixed-map and prepared anatomical
programs. Constant streams do not carry the procedural sampling branch; fixed
programs exclude live field evaluation and incompatible legacy pattern code.
Anatomical prepared programs exclude the legacy pattern branch as well. Opaque
surfaces without horizon clipping use a fragment entry with no discard, allowing
normal hardware early-depth rejection. Masks, transparency, horizon clipping,
planet/reverse-depth paths and explicit live materials keep their relevant
semantics. These choices follow material capabilities, not plant names.

## Unchanged shadow inputs

Ordinary raster shadows have a retained shared-mesh base and a dynamic layer.
The base key includes light projection/resolution, shared geometry/instance/batch
revisions and material resources. It is restored to the live shadow target by a
GPU depth copy before drawing current primitives and legacy/deforming streams.
A moving character therefore does not force static vegetation to be redrawn.
Camera movement alone need not redraw a world-fixed directional shadow. Age,
placements, shared poses, cutouts, casting flags or light changes invalidate the
base. Dynamic casters always use their current vertices. The cache is published
after submission, and replacement targets invalidate it. Revisions are
conservative; unrelated material edits can also refresh the base.

View-dependent distant selection, GPU surface fields/planet grass, microgeometry,
object impostors, planet optics and reverse depth retain their existing shadow
draw path. Their implicit GPU changes are not assumed static. Dynamic CPU poses
refresh through their vertex/instance inputs. `adapter.shadow_cache` separates
base renders, reuse hits, dynamic passes and additional depth texture bytes.
The base needs 4 bytes per shadow texel (16MiB at 2048), and a GPU copy on reuse;
it is not a claim of zero shadow work. `IGNIS_SHADOW_CACHE=0` forces the original
drawing policy.

## Inspection and diagnostics

`adapter.procedural_materials` reports storage bytes, texture bytes/uploads and
material uploads separately. `adapter.instancing` reports prepared anatomical
triangles, geometry uploads and indexed memory. Stable warm frames must reuse
these resources. `IGNIS_FIXED_TEXTURES=0` retains float-buffer images;
`IGNIS_PREPARED_ANATOMY=0` retains per-fragment anatomical lookup. These are
diagnostic process controls, not persisted plant settings.

GPU pass timestamps from native captures measure GPU work. Capture wall time
also includes preparation, readback and PNG encoding; neither its reciprocal nor
GPU timestamp reciprocals are a gameplay FPS measurement. Cold shader compilation
and source preparation must be distinguished from warm frame costs.

## Delivery evidence

Measurements and visual captures use the current stable
`artifacts/material-runtime/` directory, Apple M4 Pro/Metal/release. The complete
ancestral source retains 7,798,753 plant triangles (+2 ground), without geometric
LOD substitutions. Short native offscreen observations:

| Item | Historical/current-source baseline | Prepared presentation |
|---|---:|---:|
| Close main pass,2048x1474 |332ms (Screen normal filter)|30.53–47.18ms warm samples|
| Whole main pass,1600x900 |not a matched historical sample|19.77–24.56ms|
| Shared static shadow |12–17ms repeatedly|one base render, then reuse|
| Dynamic shadow pass after base restore |included above|about0.66–0.83ms in these views|
| PBR storage + image resources |139,117,328bytes|49,638,880bytes|
| Allocated shared geometry |about866.7MB|733.3MB|

The shadow base adds 16,777,216 bytes at 2048 plus a GPU depth copy per frame. The
copy is outside the named pass timestamps, so the pass sum is not total frame
time. These are short diagnostic samples with visible timing variation, not a
statistical benchmark or a claim of Unreal FPS parity. The whole-view vertical
FOV is converted from 60.7 degrees horizontal at16:9; initial exploratory captures
with 60.7 vertical are not used as a matched-view comparison.

`final-close.json`, `final-whole.json`, `motion.json`, `final-light.json` and
`final-age.json` record the final native runs. Moving/removing a visible primitive
caster retained static render count 1 while dynamic passes continued; changing
the sun refreshed the base (counts 2/3), and age180→181 refreshed it again (count 4).
Age changed shared geometry uploads 3→6 while fixed image uploads stayed 1. The
large age operation still takes roughly a minute, plus about 9.6 seconds for the
changed GPU geometry/charts: preparation is synchronous and is not suitable for
regenerating this hero tree every frame. Source/IDs/chronological controls remain
available; background/incremental growth preparation is not implemented here.

The cached and forced-full shadow close captures have identical PNG bytes
(SHA256 `065282c9e7253ab0b99d0046fcd1a4476cc583de917ccbfafdb4f13e7eadf43a`).
Native captures of Birch, the three lawn variants and colored shrubs were also
opened and inspected (`families.json`). This does not certify every material,
active deformation path, camera or population size.

An additional native mechanical-session inspection (`dynamics.json`) used a
small anatomical plant: prepared triangles changed from 2,080 while static to
zero while playing and after a physical step, then back to 2,080 on pause.
The active editor overlay was captured too. The dynamic-asset marker is shared
by game and editor presentation; unrelated static assets retain their charts.

The initial native window was prepared while macOS was locked. Its observations
contain null FPS/no presents, not a zero-FPS performance result. A later unlocked
inspection through the navigable launcher below visibly presented the tree;
native window titles showed about 40–42 FPS while WASD movement was exercised.
This short UI observation is not a matched-resolution Unreal benchmark or human
visual acceptance. Initial Metal pipeline compilation delayed that window's
first response by several minutes; this is separate from warm frame cost.

Interactive plant reviews should open with mouse look and WASD flight already
enabled: `python3 scripts/open_plant_inspection.py`. Its default is this tree;
`--scene`, `--eye`, `--target`, `--fov`, `--speed` and `--fast-speed` support other
plant reviews. Click the viewport to capture the mouse; WASD moves, Space/C moves
up/down, Shift accelerates, Ctrl slows down, and Esc releases the mouse. The
launcher adds a hidden first-person inspection controller only to the session,
enables offline continuous execution and noclip flight, and never saves changes
to the authored scene. Launch metadata is in `artifacts/plant-inspection/launch.json`.

Release build and library/binary Clippy completed; Clippy retains five existing
warnings outside these changes. No new automated test or harness was added, and
no test suite was run. Inspection used native MCP/CLI operations and images.
Authored scene/source files were not overwritten.
