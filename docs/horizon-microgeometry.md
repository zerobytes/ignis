# Horizon microgeometry dictionary: initial census

EAF-215, 2026-11-06. Independent investigation alongside grass retriangulation.
This increment does not change the renderer, source assets, scene, or current
executable. No new automated test, harness, or verification script was added.

## Question and source

Can small geometric blocks share previously compiled data regardless of their
owning object? The initial census reads the existing catalogue birch snapshot
`artifacts/genshin-birch/birch_0.scene.json`, SHA-256
`a766a9509e2b2d704eadea4be91a297bf1708899dca4710eb8a2bb729fb02118`.
It contains 218,992 wood triangles and 502,272 leaf triangles. Ground is excluded.
Repeated scene instances are deliberately not counted as new geometry: instancing
already handles that repetition. Numerical observations are in the local artifact
`artifacts/horizon-microgeometry/census.json`.

The census partitions consecutive source triangles into blocks of 8, 32, or 64.
It assigns local vertex indices in first-use order and compares full keys, not
hashes alone. This is an order-dependent initial partition, not a general spatial
or semantic recognition algorithm. No mesh connectivity or vertex position is
modified. Positions are first interpreted as f32, matching their intended GPU
representation.

## Results

For 64-triangle blocks, leaves have 7,848 blocks but **one local index pattern**.
Wood has 3,422 blocks and 477 local index patterns. No translated-position block
is repeated in either component at this block size. The leaf block has 34 local
vertices: in this source the partition naturally aligns with individual leaves.

| Block triangles | Source indexed positions + u32 indices | Independent blocks, local u16 indices | Shared topology + positions + references |
| --- | ---: | ---: | ---: |
| 8 | 13,171,128 B | 15,001,368 B | 11,406,976 B |
| 32 | 13,171,128 B | 11,164,236 B | 7,149,476 B |
| 64 | 13,171,128 B | 9,313,164 B | 5,263,020 B |

The last column is a **packing model**, not measured resident memory or a newly
implemented binary format. It counts 12 B per local position, duplicates boundary
vertices between blocks, stores each unique u16 index pattern once with an 8 B
entry header, and charges 8 B per occurrence for pattern ID and vertex-base offset.
The source comparison charges 12 B per source position and 12 B per triangle.
Normals, UVs, colors, material/deformation bindings, GPU alignment, page metadata,
dictionary lookup and submission buffers are excluded from all comparisons.

At 64 triangles the modeled saving is 60.04% against original indexed position
and u32 topology bytes. Against the more relevant independently packed u16 blocks,
sharing topology saves 43.49%. Neither percentage describes whole-asset RAM,
VRAM, frame time, or a saving in vertex/fragment shader invocations.

An additional exploratory candidate key removes rigid orientation and uniform
scale using the first triangle's frame, then rounds normalized coordinates at
step 0.0001. It finds only 65 repeated leaf candidates among 62,784 eight-triangle
blocks and one repeated wood candidate. At 32 and 64 triangles it finds none.
This key is approximate, order-dependent and sensitive to bucket boundaries; it
is not a complete similarity search or a lossless representation. Thus this
partition does not establish useful repeated *shapes*, and does not disprove
other partitions or parameterized templates. Attributes were not matched.

## Interpretation and next implementation boundary

The promising first reusable unit here is **connectivity**, rather than an exact
microshape with reusable transformed positions. Cache local index patterns and
their derived topology work at content compilation time. Keep positions and
appearance/deformation data separate. Do not count existing whole-mesh instancing
again as a new saving, or replace this result with a claim of cached pixel colors.

An ordinary indexed draw cannot simply switch its index pattern and vertex base
arbitrarily inside the draw. One draw per block would risk a serious submission
regression. A future opt-in GPU consumer must compare a packed vertex-pulling or
grouped-indirect representation with the existing indexed path, counting lookup,
extra references, locality, visibility and total submission cost. Expanding all
patterns back into permanent GPU indices may save disk/build work, but forfeits
the modeled resident topology saving.

No runtime representation is promoted by this census. Before integration, compare
actual binary bytes and full GPU allocations, preserve all relevant vertex
attributes and seams, inspect the native image, and measure total frame cost.
Exact transformed shapes need a richer partition/matching study before claiming
that their geometry calculations can be replaced by reads. Retrieving cached
topology alone does not remove per-occurrence transforms or visibility decisions.

## Second experiment: approximate reusable shapes

The user authorized approximate reuse after the exact census. On the **same
source hash**, this experiment isolates the leaf component and its 7,848
64-triangle/34-vertex blocks. The matching algorithm uses topology and positions,
not organ IDs or species rules; however, only this component has been measured.
Cross-asset reuse, imported topology and wood are not demonstrated here.

The important change from the first candidate search is independent scaling
along three local axes, plus explicit geometric distance checks instead of exact
rounded-coordinate buckets. A block origin is its first vertex. The longest
origin-relative vector supplies X; the largest cross product with X supplies Z;
Y is Z cross X. Projected coordinates are divided by the maximum absolute
coordinate on each axis. A corresponding affine transform retains those three
scales, orientation and original position. No identity requirement is imposed on
the owning object.

Build-time grouping scans representatives of the same topology in source order
and accepts the first whose **maximum corresponding-vertex displacement** fits
the configured fraction of the original block's world AABB diagonal. Otherwise
the block creates a new representative. This is greedy clustering, not an optimal
dictionary or a complete geometric equivalence recognizer. A representative has
the original number of vertices and triangles; this does not simplify topology.

### Serialized results

Actual experimental little-endian binary payloads, not JSON runtime data, are in
`artifacts/horizon-microgeometry/similarity-*.bin`. Observations and hashes are in
`similarity.json` beside them.

| Allowed displacement / block diagonal | Models | Binary bytes | Maximum decoded displacement, source units | Maximum face-normal angle |
| --- | ---: | ---: | ---: | ---: |
| 0.5% | 33 | 528,968 | 0.00190119 | 5.49 degrees |
| 1% | 11 | 511,192 | 0.00375160 | 10.02 degrees |
| 2% | 5 | 506,344 | 0.00727745 | 17.88 degrees |
| 5% | 2 | 503,920 | 0.01538669 | 17.88 degrees |

A 10% allowance produces the same two-model payload as 5%. In all cases measured,
no reconstructed face normal points into the opposite hemisphere from its
corresponding original face normal. This is a numerical observation, not a
manifold, intersection, shading or animation certificate.

The leaf source has 9,229,248 B of f32 positions and u32 indices. At 0.5%, the
experimental payload is 94.27% smaller than that baseline, or 83.80% smaller than
the previous 3,265,160 B topology-sharing model for this component. These compare
**position/topology data only**, not total asset size or resident RAM/VRAM. The
0.5% option already captures most of the byte saving while producing smaller
geometric and face-normal changes than the more permissive options.

### Experimental data layout

`HZMICRO1` is an offline experiment, not a supported Ignis import format or a GPU
ABI. It has a 32 B header: magic[8], version u32=1, template_count u32,
occurrence_count u32, nominal_block_triangles u32=64,
nominal_block_vertices u32=34, reserved u32=0. Each template has a 16 B header
(vertex_count, index_count, two reserved u32), followed by local f32 XYZ vertices
and u16 indices. Each occurrence is 64 B: affine matrix as three f32 rows of
four values, template ID u32 and three reserved u32. It reconstructs a position
as `row.xyz dot local_position + row.w`.

At 0.5%, occurrence records account for 502,272 B of the 528,968 B payload.
Further reducing the number of models thus saves little compared with reducing
the reference layout. Any quantized reference experiment must charge its own
reconstruction error before being accepted.

The serialized f32 representatives and matrices were read back for CPU numerical
reconstruction. Reported maximum displacements include their rounding, but do
not emulate native GPU floating-point evaluation. No new automated test,
verification script or regression harness was created. This was an offline
numerical authoring experiment; the renderer and executable remain unchanged.

Geometry-only wire overlays of the worst relative-error block from three
orthographic views are in `similarity-0050.svg` (and analogous files for other
tolerances). Cyan is original and orange is reconstructed. They are not native
engine renders or visual acceptance of the complete tree. At 0.5%, mean geometric
face-normal deviation is 0.53 degrees; even small positional error can alter
lighting, so a close wire overlay alone is insufficient evidence of final quality.

### What this establishes, and what remains

The same source that had no exactly repeated 64-triangle shapes under translation
does admit a compact approximate dictionary under local anisotropic transforms.
This establishes reusable **local shape data**, not cached final pixels or saved
per-occurrence visibility/lighting calculations. Every original triangle remains
represented: consuming this payload alone does not reduce triangle count.

The next GPU experiment should start with the 0.5%/33-model option, keep the
original source available, and consume shared models in grouped draws. It must
preserve or explicitly budget normals, material coordinates, cutout masks and
deformation data. Transforming normals under nonuniform scale needs the correct
inverse-transpose treatment, whose data/arithmetic must also be counted.
Per-occurrence affine lookup and evaluation may add GPU cost relative to baked
positions. There is **no FPS or GPU-memory gain measured yet**, and no reason to
promote the representation before a native image and total-frame comparison.
An eventual distance policy needs a projected-error bound including perspective
and depth; a percentage of the block diagonal is not automatically a pixel bound.

## Native visual comparison of the reconstructed tree

At the user's request, the 0.5%/33-model binary was decoded into a derived static
scene, retaining original vertex identity, triangle connectivity, smooth shading,
materials, instance transforms, wood, ground and lighting. A second derived scene
contains the original geometry. Botanical authoring bindings were removed from
both comparison scenes to isolate the existing baked meshes; the source scene
and catalogue assets remain untouched. Derived scene headers use the current
scene version; these files are review artifacts, not source migrations.

The current release executable rendered both scenes through direct MCP capture.
The full-tree pair uses 1200 by 1200 physical pixels and the source camera;
the foliage pair uses 1200 by 1000 and camera position (2.4,4,4.5), target
(0.9,3.9,0), FOV 35 degrees. `renders.json` stores the capture responses;
`render.log` stores the native process output. `original-{tree,foliage}.png`
and `reconstructed-{tree,foliage}.png` are the native images.
`comparison-{tree,foliage}.png` juxtaposes these images with labels and no image
enhancement. Inspection shows closely aligned foliage silhouettes and lighting
in these two views, with small local differences. Human acceptance remains separate.

This is explicitly **CPU reconstruction followed by normal mesh rendering**,
not a shader reading the dictionary and not a demonstration of compact GPU
residency or faster frames. Normals are prepared by the existing renderer from
the reconstructed mesh. The previous binary byte savings therefore do not describe
the memory used by these expanded comparison scenes. No performance inference is
made from capture latency. No executable/source changes, rebuild, new test or
verification harness were needed, and no existing human window was manipulated.

## Opt-in native GPU consumer and model LOD compiler

The user authorized direct GPU consumption and reusable model LODs. New modules
`src/microgeometry.rs`, `src/render_microgeometry.rs` and
`src/microgeometry.wgsl` implement an experimental static path, off by default.
The ordinary scene/replay formats, physics and authoring geometry are unchanged.
This is not yet the production-wide Horizon representation.

Compile the first census seed into an experimental `HZMICR02` binary:

```sh
cargo run --release --example compile_microgeometry -- \
  artifacts/genshin-birch/birch_0.scene.json birch_0_leaves \
  artifacts/horizon-microgeometry/similarity-0050.bin \
  artifacts/horizon-microgeometry/birch.hzm
```

The offline compiler reads the authoring scene, validates the seed's corresponding
source topology, computes model smooth normals and per-occurrence inverse-transpose
normal transforms, and compiles meshopt index levels. There is no meshopt call or
retriangulation in the frame loop. On this source all 33 models have 64/32/16/8
triangle levels. Each level reuses the model's full vertex/normal array.
The file is 1,182,172 B: it now includes normals, LOD indices, per-occurrence
bounds, displacement budgets and source identity, so it is not the earlier
528,968 B position/topology-only experiment.

Start the native executable with `IGNIS_HORIZON_MICROGEOMETRY=path/to/pack.hzm`.
`IGNIS_HORIZON_MICRO_LEVEL=0` forces the full model level to isolate direct reading;
absence selects LODs automatically. Other numeric levels are forced inspection
overrides and bypass projected-error selection. These are developer experiment
options, not persisted gameplay controls or a completed editor/MCP configuration
feature. The existing native capture command exposes counters under
`adapter.instancing.microgeometry`.

### Actual GPU data and shading

Models are uploaded once as indexed 24 B position/normal vertices, sharing the
same vertices across levels. An immutable 96 B record per source block stores
affine and inverse-transpose rows. An 80 B object record retains world transform,
tint and material ID; 8 B references select the object and block. References are
grouped by model/level across owners, not one draw per block or one model group
per tree. Shadow references always select level zero. Normals and the material's
existing fragment/shadow shaders remain active; lighting is not baked or cached.

The vertex shader reads the block/object records and evaluates the local affine
transform; positions are **not expanded on the CPU into a resident per-occurrence
vertex stream**. It still performs per-occurrence transforms. Material rest
coordinates use the reconstructed local position. Projection weights approximate
the unsigned area-based source weights with squared reconstructed normals.
Consequently matching geometry alone is not a guarantee of identical material
pixels, and CPU-reconstruction captures from the previous section are not the
visual oracle for this new shader.

The baseline author's CPU geometry and expanded frame source remain available
for physics/fallback. The dictionary therefore does not establish reduced total
CPU RAM. GPU model/block/reference counters are actual allocated buffer sizes;
they exclude material textures, shadow/depth images, pipelines and unrelated
geometry. On this one-tree scene the model vertex/index buffers total 50,688 B,
block transforms 753,408 B and camera plus shadow references 125,568 B. The object
record adds 80 B: 929,744 B of participating buffers. These figures differ from
both offline binary sizes above.

Immutable source identity is SHA-256 over counts and little-endian geometry bytes,
independent of asset name/material/owner. Device limits are checked before upload;
invalid/truncated packages fall back. Verified source Arcs are retained only while
live, preventing pointer reuse and avoiding a content hash on every frame.
Frame compatibility is checked once per prepare, rather than scanning the scene
for each object. Unchanged camera/object/mask inputs reuse reference groups and
GPU buffers. Camera movement rebuilds groups on the CPU; large-population CPU
cost and reference traffic remain to be measured.

### LOD geometric budget and integration boundary

For each reduced model the compiler bounds **both directions** of surface
distance. It subdivides source/coarse triangles twice; distance from each child
centroid to the other mesh plus the child's radius bounds the full child by the
1-Lipschitz property of distance. Numerical margins inflate the bound. This is
more conservative than reporting sampled vertex error as a surface certificate.
Runtime scales this bound by the occurrence's Frobenius stretch bound and object
scale, adds dictionary reconstruction error, and bounds perspective screen
displacement across the block's sphere. Only levels meeting a 0.5-pixel component
bound are selected. Near-plane ambiguity keeps full detail. This does not bound
normal/material/shadow appearance, or certify exact GPU raster equality.

Source frustum/shadow masks are retained. The module declines planetary/reverse-Z,
deformed/wind/avatar/legacy-unique frames, authoring selection, rigged/animated or
attached draws, explicit material coordinates, overridden normals and unsupported
surface coverage/glass/transparency. Invalid or mismatched geometry retains the
ordinary path. Existing atmospheric/geometric selections take precedence.

**Participating experimental draws do not yet enter the existing GPU object or
regional occlusion compactor.** Other draws retain their path. Grouping changes
opaque primitive order, including across owners; depth ties may differ. These are
explicit integration limits, not a replacement or improvement of point-three
visibility work. Native measurements here use one tree, where object GPU
occlusion is inactive in all modes. Do not infer a dense-world speedup or enable
the flag for a shipping forest before that compatibility and cost gate.

### Native GPU observations

Direct MCP capture on Apple M4 Pro/Metal, current release, 1200 by 1200 physical
pixels, original birch materials, light and shadows. Three camera poses keep FOV
36 degrees and target (0.144445,4.17674,-0.2808746): source near camera above,
middle (6,12,80), far (24,35,280). Two runs reverse the mode order; each pose/mode
excludes two captures for warming and retains three observations per run.
`gpu-comparison.json` contains raw replies and first-pose-refresh captures;
`gpu-summary.json` contains medians/ranges. No automated test or benchmark harness
was added; these were direct operations on the native app through its existing
MCP client. Source assets and human sessions were preserved.

| Pose | Previous GPU passes median | Direct models, full topology | Models + automatic LOD |
| --- | ---: | ---: | ---: |
| Near | 22.862 ms | 15.603 ms | 17.803 ms |
| Middle | 9.112 ms | 9.324 ms | 8.523 ms |
| Far | 5.554 ms | 4.102 ms | 4.264 ms |

These are summed shadow/scene GPU pass timestamps, **not gameplay FPS or total
frame time**. Six warm observations per cell are a small diagnostic sample, not
statistical confidence. Variance is substantial: far automatic spans
3.282–14.299 ms, direct 3.500–6.048 ms. Near/middle automatic and direct actually
select identical topology, so their timing differences illustrate that variance.
The observed near direct median is 31.75% below the previous path; this does not
establish a universal gain. Middle direct has no demonstrated speed benefit.

Near/middle keep all 502,272 leaf triangles. Far automatic selects 209,912
(-58.21%), with block levels [1552,810,5097,389]; unchanged wood/ground bring total
main geometry to 428,906 versus 721,266 (-40.53%). Shadow leaf geometry stays
502,272. Direct mode has 33 camera model groups; mixed far LODs have 81. The LOD
implementation therefore demonstrates triangle reduction but **no consistent
additional GPU-time improvement over direct reading**. Further cost selection
must charge group/draw overhead and unchanged shadow/material work, not reward
triangle count alone.

Actual resident instanced geometry counters for wood plus leaves fall from
103,862,016 B to 32,338,944 B, excluding per-instance/reference buffers, textures
and images. Including participating leaf model/transform/reference/object buffers,
the leaf part itself is 929,744 B versus 72,327,168 B of the previous expanded
48 B vertex stream. This is different from the 12 B indexed-position storage
baseline of the first census. Do not call these figures total app VRAM or RAM.

The first native implementation accidentally invalidated verified source hashes
on frame generation changes and spent about 17 ms in capture preparation.
Owning/retaining unchanged geometry Arcs and hashing contiguous LE geometry on
cold admission fixed that regression. Final warm draw preparation medians are
0.90–1.00 ms, versus 0.93–0.95 ms in the previous path. After camera changes,
noninitial preparation costs about 1.23–1.40 ms versus 0.90–0.97 ms; grouping is
not free. These CPU wall times include submission/driver work. Raw initial
observations are explicitly retained as `gpu-before-identity-cache.json` rather
than confused with final results.

`gpu-comparison-{near,far}.png` juxtaposes native previous/new captures. In these
views inspection shows closely matching appearance with local changes; the new
GPU shader is approximate and human acceptance remains pending. A second native
scene with two owners, one rotated and scaled, reports 15,696 blocks and
1,004,544 leaf triangles but still only 33 camera and 33 shadow groups, with the
same 50,688 B model buffers. See `two-owners.png/json`.

References currently scale with visible owner/block pairs: with camera and shadow
both present they cost 125,568 B per full source occurrence, versus only 80 B per
owner for conventional whole-mesh instancing. Around 570 simultaneously admitted
copies of this same asset, that reference growth alone can erase the leaf-buffer
saving compared with the previous shared asset. This is an important **remaining
scaling limit of the prototype**, not an artistic object cap. Factoring shared
block lists and owner lists, reducing grouping work during motion, and compatibility
with existing GPU occlusion are prerequisites for dense-world promotion.

Release bin/compiler build succeeded; Clippy lib/compiler completed with five
existing warnings in botany/editor/grass/surface-field files, none in the new
modules. No test cases, test scripts, regression harness or test suite was created
or run. The canonical Ignis launcher still links to this checkout's current
release binary; existing human windows were left untouched. The feature remains
off by default.

## Continuation: conservative camera block rejection

`IGNIS_HORIZON_MICRO_FRUSTUM=1` optionally rejects dictionary occurrence spheres
wholly outside one of the six homogeneous camera clip half-spaces before LOD
selection/reference upload. Boundary spheres remain. The compiled radius contains
source and reconstructed vertices; model LODs index those same vertices. Current
owners use rotation/uniform scale; the maximum world-axis length scales radius.
Numerical support margins retain ambiguous boundaries. Shadow selection remains
unchanged: off-camera blocks can still cast shadows. No depth occlusion, hierarchy,
planetary grass support or factoring of per-owner reference lists is claimed.
The feature remains off by default inside the already opt-in dictionary path.
Counters add camera_rejected_blocks and prepare_wall_ms (cached and cold paths).

Current release/direct native MCP, birch source and full dictionary topology
forced with MICRO_LEVEL=0,1200×1200, same light/shadows. Full pose is unchanged;
partial pose eye(1.5,6.2,8),target(2.5,6.2,0),FOV36. Each mode/pose used three
captures, first excluded for GPU timing. No new tests or harnesses were added.
Raw observations: artifacts/horizon-microgeometry/frustum-observations.json;
frustum-{previous,frustum}-{full,crop}.png are native captures.

Partial view: camera leaf triangles502272→200448 (60.09% fewer),4716/7848blocks
rejected; camera groups33→31,shadow502272triangles unchanged. Rebuild preparation
0.313ms versus0.333ms before; total warm draw CPU0.97–1.01ms versus0.95–1.00ms.
Allocated reference buffer remains125568B because previous larger capacity is
retained; fewer active references does not imply freed allocation.
GPU shadow+scene13.22–15.31ms versus16.12–16.17ms, but full view with identical
502272triangles also varied14.03–14.47 versus16.24–19.47ms. Therefore these small
sequential samples do NOT isolate a reliable GPU speedup. Visual inspection of
the cropped captures shows similar leaf coverage; no pixel equality, temporal
acceptance or forest FPS claim. Release built successfully. Population/source,
physics and existing human sessions preserved. Do not enable by default yet.

This continuation confirms the prototype can reject before expansion, but still
visits each owner/block on camera changes. Next scaling work remains shared
block/owner lists, cost-aware LOD grouping and occlusion compatibility. Mundo's
planetary grass is a different backend and receives none of these savings yet.
