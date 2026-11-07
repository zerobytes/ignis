# Aggressive groundcover retriangulation experiment

Opt-in: IGNIS_HORIZON_GRASS_RETRIANGULATE=1 at process startup. Quad color sharing
is a separate probe and must remain OFF when comparing geometry.

The regional grass configuration now also exposes persisted
`rendering.retriangulate` and `rendering.sampled_support` (default false).
Land of Survivors explicitly enables both and prepares their templates before
gameplay with `app.py --build`/`--prepare`; its editor and game use the same
loader. Legacy environment switches remain available for experiments. This
integration does not constitute visual or FPS acceptance of the approximations.

This first integration applies meshoptimizer vertex clustering/index reconnection
to native grass templates. It does not randomly drop triangles from the expanded
vertex stream. Original source is retained at level0. Other levels target source
triangle ratios1/4,1/16,1/64,1/128,1/256, with a two-triangle minimum target per
reduction group. Targets are not guarantees: a sloppy result above the target or empty also tries
the topology-aware simplifier with Permissive/Prune. The smaller nonempty result
is selected; original indices remain if both fail. A heavier
level reuses the preceding smaller representation, enforcing monotonic counts.

All experimental levels start with the same full botanical bake, replacing the
previous per-level recipe sample/density reductions. Geometry is prepared only
when templates are configured, not simplified every frame. The existing screen
projection selector chooses levels. This is a six-step integration experiment,
not an arbitrary per-frame A slider or a progressive-mesh implementation.

Each independent foliage organ uses its own compact local vertex/index domain.
Rigid stem/plume parts use their shared rigid domain. This prevents a simplifier
from choosing representatives outside the relevant motion/planting identity.
Indices map back to original vertices; roots, colors, normals and binding data
are retained. Triangles crossing independently bound foliage organs remain
unchanged. The first attempt without local vertex compaction was rejected by the
existing blade-root identity guard; no invalid field was published.

No equality-to-source appearance promise: silhouettes, volume, coverage and
shading can change. Human visual acceptance and native gameplay FPS remain
separate from triangle counts. The mechanism currently applies to this native
planetary groundcover backend, not arbitrary meshes or character animation.
Canonical sources, planting density, terrain, physics and shadow flags are not
edited by the experiment. Default behavior remains unchanged.

Direct native inputs are frozen in artifacts/horizon-visibility/retri-input.json
for comparison because another chat is updating the game's source recipes.
The actual Mundo scene/runtime is reused; camera is first-person player, paused,
800x600 capture. Fresh original path: templates19584/19584/12248/8112/6044/4364,
1156455424triangles,161536selectedsites from921600sites,6draws and zero shadows.
No new automated tests or harnesses are introduced. Existing native MCP is used
for scene configuration and captures. Release executable is replaced in place;
no app copies or new Editor/Play launchers are created.

## First native result

The final release and actual-source captures passed. Final template counts are
19584/4612/1059/1059/1059/1059; the requested extreme ratios were NOT achieved.
In the frozen800x600 first-person pose, source1156455424 submitted triangles
becomes205693440 (82.21% fewer;5.62x fewer), with the same6draws,631blocks and
161536selectedsites. Field GPU buffers decrease221595184→92716080bytes; this
is not total CPU/RAM/VRAM usage. Source and reduced PNG/JSON:
artifacts/horizon-visibility/retri-source-mundo and retriangulated-mundo.
The captured appearance is approximate and still requires human acceptance.

A native2200x1520 window was also inspected. One fresh reading was12.94FPS
with293957632grass triangles in a DIFFERENT pose; a later view had no grass
and about39.48FPS. An intervening sample had no active presentation data.
These are NOT a valid A/B and must not be reported as a speedup or30FPS result.
The window changed state and closed during inspection; no pre-existing human
session was closed by the agent. Source recipes/density are never reduced to
manufacture a performance comparison. The next bottleneck is the1059triangle
floor and dense near geometry, not demonstrated pixel-shading savings.

Build coordination: transient Procedural::new and editor tile-size borrow errors
in the parallel botanical/material work were reported, corrected by that front,
and followed by a successful release of the combined checkout. Horizon did not
edit or commit those files. Only grass.rs and this document belong to this unit.

For human walkthrough, run `python3 scripts/open_horizon_grass_retriangulation.py`.
It opens the single installed Ignis app using current game recipes, enables
continuous gameplay and the existing FPS display. It does not capture images,
compare results, run a benchmark or change source files. Close that experiment
window before reopening with `--source` for the previous template path. The
launcher does not kill existing sessions, copy executables or create app bundles.

## Sampled distant support (opt-in)

`IGNIS_HORIZON_GRASS_COARSE=1`, together with retriangulation, enables a more
aggressive approximation at levels3–5. Each reduction group samples endpoints
of a long chord and perpendicular support points from original vertices. Two
intersecting triangle fans, with both windings, replace the interior. Degenerate
groups keep the existing reducer. Levels0–2 are unchanged. This is deliberately
approximate: it does not certify volume, silhouette or coverage, and inherited
normals can alter shading. It is not yet a universal arbitrary-mesh reducer.

The successfully built release captured the same frozen Mundo pose/population:
19584/4612/1059/118/118/118 template triangles;66937344 submitted triangles,
compared with205693440 for the first retriangulation (67.46% fewer). Both select
161536sites from921600,631blocks,6draws and zero shadow triangles. Field GPU
buffers92716080→83966640bytes. Captures: artifacts/horizon-visibility/coarse-mundo
PNG/JSON. Direct visual inspection at800x600 shows similar distant coverage;
this does not establish stability while walking or native-resolution acceptance.

The user reported roughly5→15FPS for the PREVIOUS retriangulation window. That
is human feedback, not a controlled A/B or an FPS result for sampled support.
No new FPS claim is made for this increment; the30FPS target remains pending.
Open the candidate with `python3 scripts/open_horizon_grass_retriangulation.py --coarse`.
The launcher preserves existing windows; close your experiment window yourself
before switching modes. Both experimental flags remain off by default.

## GPU profiling of Mundo — 06 November 2026

Optional `IGNIS_HORIZON_PROFILE=1` enables the existing GPU pass queries in the
MCP capture renderer. The capture reply adds nullable `profiling`: GPU named-pass
milliseconds, capture draw CPU wall time, and total capture wall time. Ordinary
renderers request no new timestamp feature. Unsupported devices return null.
`capture_draw_cpu_ms` is draw preparation/submission wall time, not a CPU-cycle
measurement; driver stalls may be included. `capture_wall_ms` includes readback
and PNG encoding and MUST NOT be treated as frame time. Timestamp sum excludes
auxiliary compute/transfers/composition/outline/presentation; it is not FPS.

Direct native MCP observations on Apple M4 Pro/Metal, release current build,
frozen retri-input, identical paused first-person camera/FOV75, shadows0:

| Resolution | Previous reducer GPU scene | Sampled support GPU scene | Terrain without grass GPU scene | Previous / sampled candidate triangles |
| --- | --- | --- | --- | --- |
|800×600|62.42–67.66ms|22.37–23.81ms|0.20–0.28ms|205693440 / 66937344|
|1600×1200|71.54–76.30ms|43.98–50.76ms|0.36–0.45ms|271161344 / 143486464|
|2000×1500|79.05–80.80ms|60.98–62.49ms|1.76–1.78ms|275275008 / 178675712|

Two warm observations per row; first capture at each size excluded. This is a
small diagnostic sample, not a statistical benchmark or live gameplay A/B.
Raw records: artifacts/horizon-visibility/profile-results.json and
profile-previous-results.json. No existing interactive window was terminated;
its previously recorded PID was already absent before this collection.
Frozen population921600 unchanged. Resolution changes the projected-detail
selector AND pixel count, so these rows do not isolate pixel shading alone.
At2000×1500 the sampled path selects163072sites,637blocks,5draws; grass CPU
prepare0.035–0.055ms, total capture draw preparation/submission0.52–0.75ms.
Cold800 capture draw33.74ms includes initial resource creation; exclude it from
steady-state reasoning. Capture PNG wall time is much larger, up to260ms.

Conclusion: steady render submission is not the dominant measured cost; the
GPU scene with vegetation is. At2000×1500 sampled support saves about22.8% of
GPU scene time against the previous reducer, rather than the67.5% candidate
reduction quoted at800×600. The actual interactive size was not measured here.
Candidate counts include vertices later hidden by the shader. Code inspection
shows planting/terrain interpolation, hash/LOD selection and transforms repeated
per vertex, including eventual hidden geometry. This is a concrete next target:
prepare per-plant state once and compact selected plants before mesh expansion,
then inspect simpler near/intermediate representations. Fragment shading versus
vertex processing is NOT separately timed by these pass-boundary queries; a
further controlled shader diagnostic is needed before assigning exact shares.
No population/source/physics changes, automated tests, or new harnesses.
