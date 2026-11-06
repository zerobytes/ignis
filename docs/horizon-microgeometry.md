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
