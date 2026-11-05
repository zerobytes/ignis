# Fused cable anatomy

Recipe 14 adds optional `OrganEdit.wood_bundle`, shared by EditOrgan MCP and the native junction panel. It describes a rest-shape anatomy for selected trees: independently curved thick cables inside connective tissue, fused into a common surface. An omitted profile keeps the previous compiler path. This is not a new growth grammar or a simulation of individual vascular tissues.

A profile on an axis can propagate to descendants. A disabled explicit profile stops that inheritance. Controls include cable count, radial spread, cable/core radii as ratios of the age-dependent axis radius, intertwining, metric pitch, fusion width, minimum radius, curve samples, surface cell size, refinement and metric edge-root tolerance (default 2 mm). There is no artistic upper trunk diameter cap. Finite coordinates and mesh budgets remain mandatory.

Each cable is a tapered capsule chain with its own curve and radius. A spatial BVH accelerates the shared field. Segments of one cable first use a minimum; cables and connective cores then use a compact smooth minimum. Thus increasing curve samples does not accumulate thickness. Phase follows metric axis arc distance and inherited frame orientation. Fusion widths interpolate along segments. This is a sampled implicit envelope, not an exact signed-distance function or universal botanical anatomy.

## Surface construction

The macro skin is extracted directly from this field. Sparse octants prune homogeneous space, while all surface cells use one lattice resolution and a conforming tetrahedral decomposition. Adjacent cells share edge vertices. Edge roots refine to the metric tolerance; grain coordinates and source-organ addresses come from nearby cable guides. Historical wounds subtract inward ellipsoidal pockets before extraction. Raised scar collars and arbitrary relief sections are not composed into this macro field yet.

This replaces the old macro collar meshes completely. Both closest-point and radial deformation of those collars were rejected after native neutral renders showed serrated valleys, stretched triangles and persistent bands. More subdivision alone did not fix that parameterization.

Axes below the profile's minimum radius retain closed source-axis skins embedded in the macro body. The current increment therefore does **not** make a single Boolean boundary across every fine twig; those fine connections remain a separate refinement target. Existing section/relief data remains stored, but cable anatomy determines the external section of active macro axes. Disable the profile to return to section-based skinning. Noncircular buttress anatomy is not reconstructed by this cable model.

The source graph and organ identities remain authoritative. Grid-edge material addresses support manual offsets; edits that would lose existing addresses are refused by the ordinary preservation policy. The lattice is anchored in world coordinates, so changing bounding-box size alone does not renumber its sites. Material/preview/apply/cancel use the existing botanical transactions.

## Cost and limits

Field construction and extraction happen during compilation, not in the renderer. They add no rendering pass and imply no measured FPS gain. The field admits up to 262,144 curve segments; the sparse lattice visits at most 2M octants and emits at most 600k vertices/1.2M triangles. The complete plant still must fit the existing 3M-vertex/6M-triangle budget and ±10,000 m coordinate domain. Coarsen cell size when a candidate exceeds resources.

The method does not certify global watertightness after quantization/near-zero face removal, intersection-free geometry, universal C1 continuity, all root sections, tissue mechanics or empirical age calibration. Fine skins can overlap the macro volume. Physical response still uses the botanical skeleton rather than separate cable bodies.

The current study recipe is `examples/ancestral-study.recipe.json`; native sources and renders are local under `artifacts/ancestral-regeneration/`. It is an authorial 180-year snapshot. Artistic acceptance remains pending.
