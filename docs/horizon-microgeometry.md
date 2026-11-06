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
