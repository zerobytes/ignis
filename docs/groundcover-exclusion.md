# Offline groundcover exclusion

Groundcover exclusion is a scene compilation step. The renderer consumes immutable per-organ bits; gameplay does not build blocker BVHs, voxelize meshes, query plant/mesh intersections or regenerate a missing mask.

## Authoring

The project environment companion accepts `props[].groundcover_blockers`. Each rule selects original native asset IDs (an empty selection means all assets of that prop), a surface/solid interpretation and a clearance margin in metres. Solid classification requires a closed, consistently oriented source; open/decorative skins can use surface intersection only. These rules are independent of gameplay colliders.

Land of Survivors marks ancestral wood as solid and geometric moss as a surface blocker, with a 0.025m margin. Its old 16m circular clearing is disabled. Only volumes intersecting the actual groundcover envelope exclude plants: gaps between roots stay eligible, high branches do not remove groundcover, and an arch can admit short leaves while rejecting a taller flower.

Prepare the native botanical templates first, then call MCP `PreparePlanetGroundcover` with project-relative `runtime_path`, `environment_path`, `grass_config_path`, `grass_sources_path` and output `path`. This is a paused, local authoring operation. The game's `prepare_grass.py` runs both steps; `app.py --build` / `--prepare` include that publication automatically. Output is written atomically to the stable `artifacts/grass/exclusion.ignis-groundcover` path. The generated package is a current build resource, not source control history.

## Compilation

The compiler loads the same terrain-fitted native landmark geometry used by the scene. It builds temporary static BVHs only in the authoring process. It reproduces the seeded planting identities, offsets, rotations, heights and terrain-height interpolation of the grass renderer. Every leaf is admitted independently; the stem/spadix/spathe group shares one decision, preserving its attachment. All six native template representations contribute to the envelope, so changing LOD cannot reintroduce excluded organs.

Admission uses a conservative oriented bounding box of the complete organ, including curved shape and the configured wind envelope, rather than only its soil point or a top-down projection of the tree. The wind envelope is the renderer's saturated bend limit (`GRASS_BEND_LIMIT`, 0.45 m per metre of blade height) whenever `grass_response` is positive: the world wind lives in the scene and may change after preparation, so the mask must not depend on today's field. Bounds can reject an otherwise geometrically possible placement near an obstacle, in exchange for avoiding intersections throughout the supported motion. The current native grass contract is 24 independently scattered foliage organs plus one shared floral group, with stable unit-stride identities.

Terrain support is compiled in local patches independently of the player's position. Sample heights use the same planting-grid interpolation as the displayed blades. Masks cover only affected prop regions, with a 96MiB package budget, rather than allocating a planet-sized image. Original tree assets, triangle counts, terrain document and character saves remain unchanged.

## Loading and use

`IGVGMS1` contains a source key, payload checksum, bounded patch table and one u32 per planting cell. Bits address individual foliage organs and the floral group. The source key includes terrain geometry resolution, terrain document, prop transforms/fitting/blocking rules, actual fitted blocker positions/triangles, native grass templates/configuration and the environment's wind placement and response (not the scene's field). Missing, corrupt or stale data is rejected with a preparation error. There is no automatic exclusion bake in scene loading, Play or movement.

The package shares the existing planting-mask GPU storage binding. Resident height/density updates overwrite only its live prefix; the prepared exclusion tail remains unchanged. Drawing performs integer lookups of the saved bits. `Baked::blocked` exposes the same prepared rule to grid-based native manual authoring tools; this change does not add a new brush UI. InspectPlanetRuntime reports the loaded package key, coverage, blocked organ entries and GPU bytes.

Changes to blockers, terrain or grass require preparing the publication again before opening the edited scene. The existing landmark grounding/normal loader remains separate from this exclusion compiler. Exclusion does not add dynamic actor interaction, grass-on-mesh planting, a tissue solver or a claim of improved FPS.
