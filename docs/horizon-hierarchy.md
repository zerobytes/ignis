# Horizon generic visibility hierarchy

Work in progress, 2026-11-08. User scope: all scene geometry, imported or native;
no species/name-specific visibility decisions. This document tracks implementation
coverage instead of treating one successful field/vegetation fixture as universal
renderer integration. No automated tests or harnesses are added.

## Source-order hierarchy and early emission

IGL2 RegionSource now optionally stores `ordered`, a preorder forest of32-byte
bounds. Leaves enclose at most64 consecutive source triangles; internal nodes
store an escape offset. Roots cover up to256 leaves to permit parallel GPU
traversal. Exact source positions determine bounds during compilation, without
materials, botanical metadata or LOD approximation. Source identity and cold
validation protect against stale geometry, omitted intervals and invalid escapes.
Older sidecars remain readable and prepare this hierarchy once from the source.

This deliberately preserves source primitive order. A spatially tighter ordering
could cull better but must not silently reorder coplanar/overlapping primitives.
No hierarchy node acts as opaque coverage. Existing depth seeds use real current
geometry with the main material coverage rules.

The new regional path:

1. Traverse one independent root per GPU workgroup, fail open on ambiguous
   depth/projection and suppress all child bound loads/queries below hidden parents.
   Cold preparation converts the stored preorder into breadth-first subtrees;
   lanes cooperate across levels instead of serially walking hundreds of nodes.
2. Emit only surviving leaf interval jobs. No hidden source-face IDs or ranks
   are read or written.
3. Prefix surviving root counts, retaining original instance/triangle order;
   write camera indexed-draw arguments and scatter dispatch arguments on GPU.
4. Indirectly dispatch only surviving leaf jobs and copy their original indices.
5. Draw survivors with original source vertices/material shaders. Shadow geometry
   remains authoritative and separate from camera visibility.

This removes the old full face-membership scan and full rank allocation. It does
not eliminate traversal of visible nodes or index emission for visible leaves.
A single lane per subtree emits stable leaf interval jobs after parallel
classification (at most256 integer entries); a binary lookup over root
prefixes maps scatter jobs to source intervals. Uniform fixed barrier schedules
cover all subtree sizes. Device
binding/dispatch/storage limits keep the existing rendering path as fallback;
they do not truncate authored scene populations.

The scatter dispatcher uses a two-dimensional indirect grid, bounded by actual
device limits rather than a one-dimensional65,535-leaf cutoff. Small sources
that cannot enter regional selection do not upload unused regional resources.
High/low planetary vertex adapters retain their original path until their bounds
are expressed in the same projection contract.

## Integration gates

The regional backend is still diagnostic/experimental until native image and
whole-workload performance measurements justify promotion. Existing object
frustum/occlusion, LOD selection and continuous-field compaction remain distinct
paths. Static shared/unique-resident meshes, expanded or indexed with16/32-bit
source indices, are the first integration target. Missing sidecars prepare regions
once at resource creation; an explicit LOD compilation is no longer required.
Eligibility is checked per draw so unrelated animated actors do not disable static
objects. Multipage, deforming, attached, continuous-field and planetary geometry
must still be accounted for explicitly. Transparency and shadow visibility cannot use
camera occlusion unconditionally. This document does not claim those remaining adapters, temporal two-pass recovery,
or universal activation.

## Conservative depth hierarchy and cost evidence

The current-frame reciprocal-depth seed now feeds a complete reduction from16px
tiles to one cell. Each level uses minima including uncovered/padded samples;
odd extents round up. Levels share an R32Float array allocation with explicit
active extents, so no filtered averages or invented coverage enter rejection.
Small and large bounds use a hierarchy level with small query footprints.
Uncovered coarse cells deliberately retain source rather than spend hundreds of
raw-depth queries on a64-face leaf. Existing
instance occlusion keeps its previous base-tile view. Upper levels execute only
when regional traversal is active, and their allocated memory is reported.

Opt-in native timestamps now include seed depth, reductions, hierarchical
traversal, root prefix, survivor emission and ordinary scene passes. This avoids
reporting cheaper shaded draws while hiding selection work. These remain GPU
pass timings; native capture includes other CPU/readback/PNG costs and is not
interactive presentation FPS.

Regional classification reuses the ordinary depth seed set when available. It
only searches for extra seeds when there are no existing occluders, and no longer
raises the seed budget to a quarter of all scene triangles. This avoids drawing
expensive hidden objects as seeds and then forcing their main draws to survive.
Prepared anatomical material coordinates keep source positions and participate
in static hierarchy selection. Deformation remains excluded per draw.

## Investigation checkpoints

Direct native captures of the existing8-instance birch scene at1000x760:

- The serial prototype eliminated about2.91M/5.77M triangles but spent98.5–99ms
  traversing the tree (166.9ms after a camera translation). It was rejected.
- Cooperative classification reduced that stage to about3ms. An unstable shared
  leaf-prefix implementation changed pixels between static frames; it was removed.
  Sequential interval emission per subtree restored byte-identical fixed/repeated
  and translated-camera PNGs. Hidden faces still are not scanned.
- A policy retaining all full depth seeds reduced queries but increased surviving
  geometry and total cost. It was removed, including its fixed-size policy mask.
- Camera translation, changed light direction and resize to800x600 were captured
  with the corrected ordering; source/reference PNG hashes match. This is native
  fixture evidence, not a universal visual proof or gameplay FPS acceptance.

The composed backend preserved all seven reference PNGs in direct native use:
three identical frames, camera translation, changed light, viewport resize and a
moved obstacle. Evidence: `composed-0.json` / `composed-1.json` and their captures.
Compiled regional metadata is970,396 bytes, separate from69,241,344 bytes of
reserved output indices and1,448,320 bytes of queue/argument scratch. Source
geometry remains resident. The hierarchy retained3,567,584 of5,770,112 source
triangles in the fixed view; this reduction includes work already rejected by
object occlusion and must not be presented as wholly incremental savings.

Total pass timings remain variable and do not establish a stable gain. An old
experimental work/4 seed-budget branch was found in this capture and removed;
the final backend uses the same ordinary seed budget as its reference. The
first capture attempt exceeded120s while Metal compiled a fragment pipeline.
After the final release build, direct native `budget-0/1.json` captures completed:
all six fixed-view PNGs match, both seed budgets are262,144 triangles, and the
last repeated pass sums were17.345ms reference versus41.652ms regional. Earlier
captures in the same sequence varied widely (up to340.676ms); these are not stable
interactive FPS measurements and do not justify promotion. Experimental activation
remains OFF. Two-dimensional diagnostic dispatch counts include padded
workgroups and are explicitly named `dispatched_leaf_workgroups`, not exact
visible-leaf counts.
Evidence directory: `artifacts/horizon-visibility/`; intermediate`hiz-*`,
`parallel-*`, `stable-*`, `final-*` files describe the above investigation stages,
not interchangeable benchmarks. No automated tests or verification scripts were
created or run.

## Composition with current-frame object visibility

Regional traversal consumes the ordinary object compactor's survivor buffer and
indirect arguments, after object classification in the same GPU command sequence.
A small dispatch-preparation pass schedules subtrees only for surviving instances.
Fully rejected objects dispatch no regional work, independent of source triangle
complexity. Inactive candidate draw slots are zeroed without reading stale root
counts. Both original and regional paths use the same stable compacted instance
order and current transforms. No CPU readback or previous-frame assumption is used.

Full256-leaf subtrees have deterministic heap/leaf offsets; root metadata is
computed from the subtree ordinal and final partial count instead of uploading a
second root dictionary. This frees the existing binding for object arguments
while retaining indexed16/32-bit source support within eight storage bindings.
Object rejection and regional rejection counters overlap and must not be added.

Cold preparation also selects at most256 spatial seed regions per expanded
source and uploads only their exact triangle indices. This bounds fallback seed
projection/sorting work independently of source triangle count. It is an occluder
work policy, never an authored object/triangle limit; missing seed coverage keeps
more geometry. Indexed sources retain whole-source depth seed support. Runtime
seed bounds/indices no longer retain/upload every spatial region or source index.

## Delivery coverage

| Plan area | Current coverage |
|---|---|
| Common visibility inputs | Current object survivor stream and arguments consumed by static mesh hierarchies; eligibility per draw |
| Compiled geometry hierarchy | Build-time IGL2 metadata, legacy/cold fallback, immutable resource caching |
| Current depth hierarchy | Real opaque coverage, conservative reduction to the top level, existing seed reuse |
| GPU traversal before faces | Dispatch only surviving objects, cooperative subtree classification, source-order leaf intervals |
| GPU survivor draws | Indirect root/emission dispatch and indexed draws, expanded/u16/u32 source support |
| Full engine promotion | Pending representative cost selection and adapters for continuous fields, deforming and planetary geometry; experimental default remains OFF |

Per-region adaptive LOD/approximation is not added by this exact-visibility
increment; the existing per-asset representation selector remains separate.

No frame-rate target or complete Nanite-equivalent engine is inferred from the
static mesh delivery. Existing automatic Horizon paths remain active in normal
engine use; this experimental path is not silently enabled when its total cost
has not earned promotion.

Direct native editing also placed nine unchanged foliage instances at the same
transform (70,632 source leaf intervals, exceeding a65,535-workgroup one-dimensional
dispatch). Reference and hierarchical PNG hashes matched; all4,520,448 triangles
remained when coverage could not reject them. Evidence: `grid-0/1.json/png`.
This exercises dispatch coverage, not a gameplay performance claim.

The final local release build of `ignis` and `land_of_survivors_app` completed
successfully. `/Applications/Ignis.app` continues to link to these current canonical
outputs; no duplicate app bundle or historical binary was generated. Human GUI
sessions were not closed or replaced.
