# Highlands with fewer, larger rock blocks

User request: recreate the highlands composition with the approved larger-block
rock configuration rather than masking out patches of stone.

Editable source: `examples/terrain-workshop/highlands-large-rocks.ignis-landscape`.
The160×128m terrain source/seed/terraces/accesses/erosion are retained from
`highlands.ignis-landscape`. Rock layer/block lengths increase by sqrt(2)*1.6
(to18.102m and22.627m), coverage1, continuous_cover=true, relief2m/intensity1.
The isolated approved edge-wear object is retained (width0.3m, irregularity0.5,
chip depth0.2m, seed81477); count is reduced through block size, not masking.

Terrain MCP now accepts optional `rocks.continuous_cover`. Absent/false uses the
old density sampler. The opt-in sampler uses9local overlapping slab candidates,
metric normalized planes with bounded front excursion, shared chipping and a
fixed affine geological chart. It does not copy detached meshes onto the wall.
A wall-normal-dependent chart was initially observed to introduce rapid phase
changes as the wall turned; continuous mode uses the fixed chart instead.
This is not a global planet geological coordinate/streaming implementation.

## Native authoring result and limits

Published/captured headlessly via MCP to
`artifacts/terrain-workshop/highlands-large-rocks/`:
`source.ignis-landscape`, `world.scene.json`, `publication.json`, `inspection.json`,
`overview.png`, `wall-close.png` and logs. Original highlands sources are preserved.

- Same raster height range1.988596..43.926551m;20769source samples.
-12volume pieces,680295density samples at1.5m,40651triangles/121953atlas vertices.
-2555900material samples;23numerically degenerate triangles omitted.
- Collision uses the final full mesh; no actor traversal/FPS acceptance inferred.
- Finer1m/1.25m authoring attempts hit the existing4Mmaterial-sample quota.
  Limits were not increased; the final recipe retains the original scene's1.5m
  volume interval. The original failed outputs were replaced by this current scene.
- The0.3mcut and0.55mchip radius are below two sampling intervals. The API warns
  that cuts can disappear/alias. Overall composition can be reviewed, but the full
  scene close-up does not reproduce the isolated stone's fine finish. Do not
  present this as artistic acceptance or exact visual parity with that specimen.
- Remaining work for closer appearance is finer local geometry with an appropriate
  regional atlas/material publication strategy; changing only block count does
  not solve the material budget or general DC junction limitations.

Release build and Clippy lib/bin completed (existing
`suspicious_assignment_formatting` allowance only); scoped formatting/whitespace
checks passed. The static review is in `terrain-workshop-performance.md`.
No automated tests/cases/harnesses were created or run. One current executable,
parallel botany files and user windows were preserved. Publication is regional,
not integration with the continuous planet runtime.
