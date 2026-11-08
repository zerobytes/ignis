# Early stable selection of continuous surface occurrences

Horizon automatically compacts eligible continuous, indexed, shared-template
fields before their camera geometry is processed. This uses the existing surface
contract (organ identities, planting masks, LOD probabilities, exclusions and
distance fade), not a species/model/game lookup. Authoring sources, materials,
density, thresholds, silhouettes, wind and physics are unchanged.

## Ordering and visibility

The first unit rejects an occurrence/tier only when every organ referenced by its
template would be hidden by the existing vertex shader. It does not reorder
organ batches or replace partially visible geometry. An inclusive scan within
16x16 blocks, a per-tier block prefix, and a scatter preserve the original
block/root/template ordering, including depth ties. Camera draws use six indexed
indirect commands with zero first-instance; no optional indirect-first-instance
feature is required. Shadows retain the original geometry/draw path.

The compute shader reuses the field header's hashing, terrain interpolation and
exclusion helpers. It conservatively retains occurrences around floating-point
and random-threshold boundaries. Retained geometry still runs the authoritative
original vertex shader. This deliberately allows false positives instead of
introducing missing pixels. A cached visibility bit also skips heavy vertex work for hidden organs of a
retained occurrence. This is allowed only when no indexed triangle connects
that organ to another organ identity; mixed triangles retain the original
interpolants and shader. This is not complete per-organ/microtriangle index
compaction or terrain/mesh occlusion for grass.

## Data and cost

Template organ identities are derived once at GPU resource creation from the
existing prepared metadata. Runtime performs no source mesh recompilation.
Temporary local root IDs use8 bits, packed four per32-bit word. The final list
uses aligned32-bit occurrence IDs. Per-block counts, prefixes and wide vertex counters use four32-bit words.
Indirect records have32-byte stride, starting with the native20-byte indexed-draw
ABI. Dense organ dictionaries and one-bit visibility masks enable early vertex
returns; sparse identities or device storage constraints disable this cache. All stored channels
are used. Prepared source formats and scene/save/replay formats are unchanged.

Eight compute storage bindings,256 invocations per workgroup and actual device
buffer/dispatch limits are checked. Unsupported layouts/devices retain the old
path. Views below1M candidate triangles, or with insufficient template vertex
work to amortize organ classification, also keep the original draws. These are
backend cost guards, not limits on authored population. Buffers/pipelines remain
cached with the field; their extra memory is reported even in inactive views.

`IGNIS_HORIZON_FIELD_COMPACT=0` is a diagnostic reference override; games do not
need a flag to enable the compatible path. Normal gameplay has no GPU readback.
Explicit native captures read only the six indirect commands and publish actual
selected occurrences/triangles under `planet_grass.compaction.last_capture`.
The existing top-level triangle count remains the pre-compaction candidate
workload, like the ordinary mesh path's pre-occlusion counters. Candidate
occurrences by tier and estimated vertex/classification work are also exposed.

Native profiling includes all three added compute passes (`surface_select`,
`surface_prefix`, `surface_scatter`) as well as scene GPU time. The named sum
is not a gameplay FPS measurement or the cost of every untimed engine pass.
No automated tests or new verification harnesses are introduced. Acceptance requires native counterfactual captures, motion/light checks, memory
accounting and measured selection-plus-render cost rather than triangle counts
alone. Selection currently runs each frame; no unchanged-frame reuse is claimed.

## Native Mundo observation (2026-11-07)

Release build and direct native MCP captures,1200x900, unchanged authored world.
Diagnostic reference disables only this new compaction. Fixed and yaw+0.25 degree
captures produce byte-identical PNGs against that reference. This establishes
these two poses, not universal visibility correctness or human gameplay acceptance.

At the fixed pose,171,543,808 candidate triangles become129,327,809 submitted
triangles (-24.6%);109,056 candidate occurrences become72,277. Of62,854,994
selected template vertices,41,000,843 avoid heavy original vertex work, leaving
21,854,151. These are indexed-template workload estimates, not hardware vertex
invocation counters. No density, resolution, authored LOD threshold or material
changes account for this reduction.

Compaction reserves50,211,944 GPU bytes (47.89MiB) for this field; total field GPU
bytes are56,230,916. Source CPU memory remains resident. Three compute stages
cost about2.85ms in the final warm fixed capture. Measured named GPU sums were
824.82/638.22ms in two warm reference captures and853.97/312.13ms with this path;
after the turn,446.50ms reference versus575.15ms optimized. This variability and
the turned-view regression prevent claiming a stable FPS improvement. The unit
implements early selection, stable indirect submission and cached hidden-organ
classification; it does not resolve the reported2FPS or meet30FPS acceptance.
Further profiling must distinguish retained triangle setup/raster cost from
remaining vertex work, and evaluate reuse and regional occlusion before declaring
the workload solved. Light variation was not accepted by the runtime authoring
API in this session, so that gate remains pending.

Evidence: `games/land-of-survivors/artifacts/horizon-compaction/` contains current
reference/active JSON, logs and fixed/turned PNGs. No gameplay window was closed.
