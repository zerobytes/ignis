# Planetary landmarks and groundcover wind

`world/mundo.environment.json` is a project-owned companion shared by the native editor and Land of Survivors. `LoadPlanetEnvironment` admits it into a paused local planetary runtime, before groundcover publication. Opening `Mundo.scene.json` loads its environment automatically. Stop/reset retains the loaded resources.

Landmarks keep their own fixed radial frame. Transporting the player or resuming a location save only changes their render transform. `QueryPlanetPlacement` evaluates an offset on the same level/subdivision triangles used by resident rendering and physics. This avoids anchoring a tree beneath a coarse triangle when the analytic surface has finer valleys. Resource paths are project-relative, contained and bounded; native scene materials, rest coordinates and geometric moss edge weights are retained. Static props do not enter the planetary heightfield collision dispatcher. Their assets remain resident; finite-horizon instance omission is not streaming.

## Land of Survivors

The fixed landmark is the original clearing center, independent of `runtime.spawn` and all character saves. `prepare_world.py` links the current full native `artifacts/catalog-ancestral/ancestral-white/tree.scene.json` into the game's ignored `artifacts/props/` directory using one data inode. It preserves the complete wood, white crown and prepared geometric moss. No GLB/web-preview conversion, texture substitution, decimation or separate old build is used. The local prepared moss placement is transported rigidly with the tree; this does not recompute moss habitat on arbitrary new placements.

The tree's local ground zero is placed on the resident terrain. A 16m radius clearing fades into the seeded grass over 2m. New-character entry is authored 22m beside the original center, looking toward the tree. `prepare_world.py` changes only the default runtime spawn/camera and project artifacts; character saves are neither read nor rewritten. The terrain document and its save compatibility hash remain unchanged.

`app.py --build` compiles the current engine/game, then prepares the landmark/default spawn and the existing grass representations. `--prepare` performs only resource preparation. The full prepared ancestral resource must already exist in the native catalogue.

## Wind model and limits

Medium wind uses the existing native `wind::CompiledField`: mean `[4.2, 0, 1.8]` m/s (about 4.57m/s), a 7.5s gust and eight advected divergence-free turbulence modes (RMS 0.7m/s, wavelengths 10–45m), anchored at the fixed clearing. Time comes from simulation ticks. Play advances it; Pause freezes it. The same deterministic field is available in both editor and game.

The grass renderer samples that field on a grid at spatial block corners, bilinearly interpolates a bounded bend response and deforms the native meshes. Grid samples occupy the tail of existing camera/shadow command buffers: no new storage binding or per-vertex trigonometric field evaluation is needed. Roots stay fixed. Coincident stem/spadix/spathe vertices use the same position-based deformation, preserving their attachment. Bounds include the wind displacement envelope. Cached samples are refreshed when field, time or resident grid origin changes.

This is an authored visual bending response to the native velocity field, not a calibrated beam/tissue dynamics solver. It does not push the player or activate full-tree XPBD/leaf dynamics. The complete ancestral tree remains static. No FPS improvement or artistic acceptance is inferred from compilation/resource preparation; its full geometry is intentionally retained for the user's review.
