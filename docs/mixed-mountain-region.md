# Mixed 2 km terrain region (EAF-221)

User approved overlapping plateaus and requests an approximately2km x2km scene
mixing them with ordinary mountains. Unusual plateau formations must be mountains
rooted in the terrain, not floating islands. Preserve approved source scenes.

Before-code inventory: R1 native2000x2000m region; R2 ordinary broad ridges/folds/
valleys; R3 approved seeded plateau formation integrated into a foreland slope;
R4 whole basal volume buried below the published terrain over its entire footprint;
R5 broad/near/reverse native captures; R6 terrain collision and grounded player;
R7 exact placement certificate and scene-save/load checks. No vegetation or new
water/erosion/streaming system implied; any sea backdrop is only a visual plane.

Static pre-review: native Terrain2 Ridge/region sampler,500x500cells/4m spacing,
251001vertices/500000triangles, fully resident. One terrain collider/BVH and existing
plateau geometry; no frame generator, renderer changes or new builds. Native
inspect_region on grid-aligned footprint+cell halo supplies conservative min/max
without transferring the whole terrain mesh over MCP. All placement/material work
precedes publishing the large collider where possible to avoid repeated cold BVH
rebuilds. Large scene disk persistence and replay/network envelopes remain separate.
No FPS/RAM guarantee from triangle counts. All modeling/queries through MCP.
