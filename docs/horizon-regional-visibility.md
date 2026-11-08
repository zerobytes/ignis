# Horizon: current-frame object and regional visibility

Current implementation update (08/11): [generic source-order hierarchy](horizon-hierarchy.md)
replaces the full source-face scan described below with parallel subtree
classification and indirect surviving-interval emission. The older measurements
and limitations below are historical; the new path still requires a cost gate
before default promotion.

EAF-215, 2026-11-05. This increment addresses hidden geometry in the rejected
dense birch scene. The 30,000-tree scene remains closed. Native inspection uses
eight overlapping copies of the same catalogue birch, its original materials,
environment and shadows, and an optional opaque wall.

## Two distinct paths

Object visibility previously disabled GPU occlusion whenever an explicit camera
clip was supplied, including inspection flight. Ordinary forward perspective
clipping now supplies its actual near/far coefficients to both the reciprocal
depth seed pass and the main-depth tie guard. Reverse-Z and planetary optics
retain the previous conservative fallback. Large projected object bounds can
inspect up to 65 by 65 coarse tiles; the first uncovered or ambiguous tile
immediately keeps the object. Bounds never become opaque coverage.

Regional visibility is a separate, experimental backend, enabled only by
`IGNIS_HORIZON_REGIONS=1` when starting the native executable. It is disabled by
default pending a performance gate. `IGNIS_HORIZON_OCCLUSION=0` disables GPU
occlusion for direct reference inspection. These are developer process options,
not new persisted scene or gameplay settings.

## Compiled data and GPU work

`CompileMeshLods` also writes source identity, spatial regions and triangle
membership into the binary IGL2 sidecar. Original and generated static assets
are eligible without consulting species, names or botanical recipes. Source
triangles are partitioned by dominant normal direction and median spatial
splits into groups of at most 64. Their exact vertex bounds are retained.

The identity covers position/triangle counts and little-endian geometry bytes.
Loading validates identity, bounds, one-to-one triangle membership and complete
coverage. Earlier IGL2 packages without regional metadata remain readable;
they keep their previous rendering behavior. Scene/replay/network formats do
not change. Geometry editing invalidates the corresponding compiled data.

At runtime, exact current geometry seeds a depth image. Coverage shaders use
the same material mask and cutoff as the main pass, including holes. The
experimental backend may spend up to a quarter of candidate triangle work on
seeds; this is additional work, not a saving. Spatial seed sampling is a fallback
when no whole close source fits that budget.

The GPU then classifies regional bounds and performs stable prefix scans and
index scattering. Main draws retain original triangle order, vertices, normals,
material coordinates and shaders. There is one indexed draw per participating
instance, not a draw per leaf or region. Camera/light movement does not rebuild
regions. Visibility decisions use the current frame without CPU readback.
Shadows continue to use the complete original source.

The first backend supports static, shared, single-page, nonindexed native
streams. Animated/deformed/attached sources, planetary coordinates, transparent
surfaces, unsupported layouts, small sources and exceeded device/scratch budgets
retain their existing path. This is not a universal meshlet renderer. Scratch
is bounded against each geometry's resident allocation; object count is not
artistically capped. Compiled GPU data is uploaded only for the experimental
backend, and replacing/removing a sidecar refreshes it without reuploading the
original vertices.

## Diagnostics and acceptance

`adapter.occlusion.last_capture` reports GPU instance commands after explicit
capture. `adapter.regional_visibility.last_capture` reports the regional draw
commands. The latter bypasses object-compacted streams for its participating
batches: the two rejection counters must not be added together. Capture-only
readbacks are diagnostic; normal frames do not wait for them.

Compiled regional buffer bytes, dynamic output index bytes and scratch bytes
are reported separately. They are additional GPU allocations, not source RAM
savings. Capture duration includes image readback and PNG encoding, so it is
not GPU render time or presentation FPS. Existing pass timestamps also exclude
auxiliary compute and cannot establish total regional speedup.

Direct native captures use 1000 by 760 physical pixels, near 1 m/far 30 km,
eight full-detail trees (5,770,112 tree triangles), FOV 45 degrees and the same
lighting in all paths. The optional wall and camera are authored in
`artifacts/horizon-visibility/world.scene.json`. No new automated tests,
verification scripts or regression harnesses are part of this increment.

The derivative fixture reuses the two source meshes from
`artifacts/genshin-birch/birch_0.scene.json`, their original transforms/materials
and ground, and detaches only the duplicated botanical authoring binding. Tree
XZ translations are (-3,0), (0,0), (3,0), (-3,-3), (0,-3), (3,-3), (0,-6),
(3,-6), all at Y=0. Camera position is (0,6,20), target (0,3.8,-2). The opaque
two-triangle wall spans X=-9..0.1, Y=0..11 at Z=4. Environment/projected shadows
are retained, with shadow center (0,4,-2) and extent 18. The canonical catalogue
source and the large landscape are not edited by this fixture.

Preliminary direct inspection: the object path rejects four component instances
behind the wall, corresponding to 1,442,528 main-pass triangles. Its captured
RGBA8 image is identical to the source reference. Spatial compaction also
preserves the two reference images; the initial sparse depth seeds barely
helped inside the canopies, motivating the separately charged complete-source
depth seeds.

## Observed result and decision

Final explicit-clip captures compare against the full original source. Maximum
RGBA8 channel difference is zero for both the wall and canopy views. Object-only
captures also match, including an additional pair using native default clipping.

| Main camera path, 1000 × 760 | Rejected tree triangles | Additional seed triangles |
|---|---:|---:|
| Objects, wall present | 1,442,528 (25%) | 4 including ground/wall |
| Regions, wall present | 2,770,617 (48.0%) | 1,223,540 |
| Regions, canopy only | 898,935 (15.6%) | 1,223,538 |

The source has 5,770,112 tree triangles in each case. Regional rejection is
main-pass work avoided, not a net triangle saving: seed work and original
shadow draws are additional costs. Regional source buffers occupy 12,113,664
bytes, output indices 69,241,344 bytes, and scratch 23,834,208 bytes in this
fixture: about 100.3 MiB additional, before depth images/command buffers. The
sidecar occupies 48,505,148 bytes on disk. Source CPU geometry stays resident.

Direct presentation inspection uses a single native paused window, unchanged
camera/lighting/source and 2200 × 1520 physical pixels, requested AutoNoVsync.
No approximate LOD is selected in either regional phase. Readings are separate
one-second windows after warming; these few manual readings are not statistical
confidence bounds or gameplay acceptance. Source/reference and regional phases
do not run simultaneously.

| Scene | Previous path, FPS | Candidate path, FPS |
|---|---:|---:|
| Wall present, GPU object occlusion off → on | 17.58; 17.54 | 20.83; 21.51 |
| Canopy only, object path → object + regional path | 16.42; 17.36 | 15.00; 16.71 |

The wall comparison shows about 20% higher presentation cadence in this small
fixture. The regional comparison does not pass the gain gate; it stays OFF by
default. Neither result establishes performance or artistic acceptance for the
30,000-tree forest. Captured triangle diagnostics use 1000 × 760, whereas FPS
uses the actual window above; do not attribute the capture's exact rejection
counts to the larger window.

Evidence is under `artifacts/horizon-visibility/`: `source-*`, `objects-*`,
`regions-*`, `fps-wall-*`, `fps-object-*`, `fps-regions-*`, `compiled.json`,
`clippy-current.log` and `build-current.log`. Both Clippy lib/bin with warnings
denied and the release build pass. No automated test suite was run or added.
The inspection window is closed after measurement; the large forest was never
opened during this increment. The final planetary exclusion is a conservative
guard, not an extension of regional coverage to planetary renderers.

The next cost problem is identifiable: each regional frame still scans the
native face stream and writes surviving indices, while substantial depth seeds
are drawn in addition to the shaded source. A future backend must reduce this
traffic and amortize or reuse depth preparation before increasing world scale.
Fewer submitted triangles alone must not enable it.

## Parent rejection increment — 2026-11-06

The experimental regional classifier now uploads conservative parent bounds for
blocks of 64 spatial leaves during cold GPU preparation. One lane classifies the
parent and shares the result with the workgroup; an occluded parent bypasses all
64 child projections/depth queries. Source triangle order and the existing
material/depth guards are retained. Parent data adds 32 bytes per block.

This is a first hierarchy level, not a completed GPU traversal: the downstream
face scan/scatter still runs. Large or ambiguous parents fail open, so there is
no promised gain. Parent bounds currently derive once when preparing resident
GPU geometry, not from a new persisted build-time hierarchy. The backend stays
experimental and OFF. Grass shadow defaults belong to the parallel plant work;
this increment does not change any material's shadow participation.

Release compilation and direct native capture of the parent classifier passed.
The wall view retains 2,999,495 triangles and rejects 2,770,617, identical to the
previous regional result; maximum RGBA8 difference versus the full source is zero.
Evidence: parents-wall.png/json and parents.log. This confirms this view only;
no new FPS gain or completed face-scan elimination is claimed. The existing
human Ignis session was preserved and no additional app bundle was created.
