# Planetary landmarks and groundcover wind

`world/mundo.environment.json` is a project-owned companion shared by the native editor and Land of Survivors. `LoadPlanetEnvironment` admits it into a paused local planetary runtime, before groundcover publication. Opening `Mundo.scene.json` loads its environment automatically. Stop/reset retains the loaded resources.

Landmarks keep their own fixed radial frame. Transporting the player or resuming a location save only changes their render transform. `QueryPlanetPlacement` evaluates an offset on the same level/subdivision triangles used by resident rendering and physics. This avoids anchoring a tree beneath a coarse triangle when the analytic surface has finer valleys. Resource paths are project-relative, contained and bounded; native scene materials, rest coordinates and geometric moss edge weights are retained. Static props do not enter the planetary heightfield collision dispatcher. Their assets remain resident; finite-horizon instance omission is not streaming.

## Land of Survivors

The fixed landmark is the original clearing center, independent of `runtime.spawn` and all character saves. `prepare_world.py` links the current full native `artifacts/catalog-ancestral/ancestral-white/tree.scene.json` into the game's ignored `artifacts/props/` directory using one data inode. It preserves the complete wood, white crown and prepared geometric moss. No GLB/web-preview conversion, texture substitution, decimation or separate old build is used. The canonical catalogue resource remains immutable. Its prepared material domain is retained in the derived world placement; grounding does not recompute moss ecology.

The tree's local ground zero is placed on the resident terrain and its lower geometry conforms to the complete support surface. Groundcover uses an offline per-organ exclusion mask around wood and moss; the previous 16m circular clearing is disabled. New-character entry clears the crown's conservative horizontal envelope plus a 12m margin, rounded outward to 10m (currently 70m from the center). Editor and new-character cameras aim toward the tree; saved cameras keep their existing angles. `prepare_world.py` changes only the default runtime spawn/camera and project artifacts; character saves are neither read nor rewritten. The terrain document and its save compatibility hash remain unchanged.

`app.py --build` compiles the current engine/game, then prepares the landmark/default spawn and the existing grass representations. `--prepare` performs only resource preparation. The full prepared ancestral resource must already exist in the native catalogue.

## Broad-base ground fitting

A single center contact was insufficient: this clearing changes height by about 7.5m across the ancestral root span. The prepared tree has a flat local soil reference, so its roots floated on the downhill side. The original 22m entry also remained inside the approximately 73m wide crown.

An optional `props[].ground_fit` now evaluates the exact native level/subdivision triangles in a fixed landmark-local support square. It compiles the necessary tiles independently of the player's residence, including for distant saved locations. Lower wood, foliage and geometric moss receive the same continuous vertical map `y += (ground(x,z) - burial) * weight(y)`. The weight is one at/below the authored fade start and reaches zero smoothly at its end. The fade span expands to at least twice the maximum support displacement, keeping its vertical Jacobian at least 0.25. The upper crown remains unchanged above the effective fade end. All normals are recomputed after fitting; source material coordinates and moss edge weights remain intact.

The current support half-width is 56m, fade starts at 3m, minimum fade end is 12m, and the soil reference is buried 0.15m. The loader rejects incomplete support and requires one identity instance per native asset. Fitting runs once during environment loading, changes derived render geometry only, and adds no per-frame terrain queries, terrain edit or collider. InspectPlanetRuntime exposes `landmark_grounding`, including the terrain offset range, effective fade end and changed vertex count. This does not add a root/soil physics solver or solve the reported 2 FPS.

## Wind model and limits

Medium wind uses the existing native `wind::CompiledField`: mean `[4.2, 0, 1.8]` m/s (about 4.57m/s), a 7.5s gust and eight advected divergence-free turbulence modes (RMS 0.7m/s, wavelengths 10–45m), anchored at the fixed clearing. Time comes from simulation ticks. Play advances it; Pause freezes it. The same deterministic field is available in both editor and game.

The grass renderer samples that field on a grid at spatial block corners, bilinearly interpolates a bounded bend response and deforms the native meshes. Grid samples occupy the tail of existing camera/shadow command buffers: no new storage binding or per-vertex trigonometric field evaluation is needed. Roots stay fixed. Coincident stem/spadix/spathe vertices use the same position-based deformation, preserving their attachment. Bounds include the wind displacement envelope. Cached samples are refreshed when field, time or resident grid origin changes.

This is an authored visual bending response to the native velocity field, not a calibrated beam/tissue dynamics solver. It does not push the player or activate full-tree XPBD/leaf dynamics. The complete ancestral tree remains static. No FPS improvement or artistic acceptance is inferred from compilation/resource preparation; its full geometry is intentionally retained for the user's review.

## Prepared groundcover occupancy

`props[].groundcover_blockers` and `prepared_groundcover` link an authored exclusion publication. The mask is compiled by `PreparePlanetGroundcover` after native grass templates; game loading only admits matching prepared data. There are no runtime exclusion geometry queries or fallback bakes. See `docs/groundcover-exclusion.md` for the static authoring contract and conservative motion envelopes.
