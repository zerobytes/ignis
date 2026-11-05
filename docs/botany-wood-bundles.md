# Fused cable anatomy

Recipe 14 adds optional `OrganEdit.wood_bundle`, shared by EditOrgan MCP and the native junction panel. It describes a rest-shape anatomy for selected trees: independently curved thick cables inside connective tissue, fused into a common surface. An omitted profile keeps the previous compiler path. This is not a new growth grammar or a simulation of individual vascular tissues.

A profile on an axis can propagate to descendants. A disabled explicit profile stops that inheritance. Controls include cable count, radial spread, cable/core radii as ratios of the age-dependent axis radius, intertwining, metric pitch, fusion width, minimum radius, curve samples, surface cell size, refinement and metric edge-root tolerance (default 2 mm). There is no artistic upper trunk diameter cap. Finite coordinates and mesh budgets remain mandatory.

Each cable is a tapered capsule chain with its own curve and radius. A spatial BVH accelerates the shared field. Segments of one cable first use a minimum; cables and connective cores then use a compact smooth minimum. Thus increasing curve samples does not accumulate thickness. Phase follows metric axis arc distance and inherited frame orientation. Fusion widths interpolate along segments. This is a sampled implicit envelope, not an exact signed-distance function or universal botanical anatomy.

## Surface construction

The macro skin is extracted directly from this field. Sparse octants prune homogeneous space, while all surface cells use one lattice resolution and a conforming tetrahedral decomposition. Adjacent cells share edge vertices. Edge roots refine to the metric tolerance; grain coordinates and source-organ addresses come from nearby cable guides. Historical wounds subtract inward ellipsoidal pockets before extraction. Recipe 14 does not compose raised scar collars or arbitrary relief sections into this macro field; Recipe 15 adds the wound relief described below.

This replaces the old macro collar meshes completely. Both closest-point and radial deformation of those collars were rejected after native neutral renders showed serrated valleys, stretched triangles and persistent bands. More subdivision alone did not fix that parameterization.

Axes below the profile's minimum radius retain closed source-axis skins embedded in the macro body. The current increment therefore does **not** make a single Boolean boundary across every fine twig; those fine connections remain a separate refinement target. Existing section/relief data remains stored, but cable anatomy determines the external section of active macro axes. Disable the profile to return to section-based skinning. Noncircular buttress anatomy is not reconstructed by this cable model.

The source graph and organ identities remain authoritative. Grid-edge material addresses support manual offsets; edits that would lose existing addresses are refused by the ordinary preservation policy. The lattice is anchored in world coordinates, so changing bounding-box size alone does not renumber its sites. Material/preview/apply/cancel use the existing botanical transactions.

## Cost and limits

Field construction and extraction happen during compilation, not in the renderer. They add no rendering pass and imply no measured FPS gain. The field admits up to 262,144 curve segments; the sparse lattice visits at most 2M octants and emits at most 600k vertices/1.2M triangles. The complete plant still must fit the existing 3M-vertex/6M-triangle budget and ±10,000 m coordinate domain. Coarsen cell size when a candidate exceeds resources.

The method does not certify global watertightness after quantization/near-zero face removal, intersection-free geometry, universal C1 continuity, all root sections, tissue mechanics or empirical age calibration. Fine skins can overlap the macro volume. Physical response still uses the botanical skeleton rather than separate cable bodies.

The current study recipe is `examples/ancestral-study.recipe.json`; native sources and renders are local under `artifacts/ancestral-regeneration/`. It is an authorial 180-year snapshot. Artistic acceptance remains pending.

## Recipe 15: basal cable continuation and wound identity

Two optional fields on `wood_bundle` opt into Recipe 15; omitted fields preserve the Recipe 14 field. `root_flow` assigns each active basal root to a distinct stem cable by spatial proximity. The lower part of that cable and the independent root bundle are replaced by a routed continuation sharing the same implicit component ID. A Hermite curve matches the stem and root tangents; radius interpolation matches endpoint slopes. Rise and reach ratios follow the available metric arc length with smooth saturation. The connective core remains, but the root neck is no longer an independent capped bundle meeting its side. There must be at least one stem cable per active primary root. Descendant root axes use single cable volumes rather than restarting independent multi-cable bundles. The source skeleton and root organ IDs are retained; mechanical tissue routing is outside this rest-shape operation.

`knot_surface` gives each visible wound a stable phase from its ID, plant seed, history seed and configured knot seed. A distorted healing rim, irregular peripheral fibres and a spiral relief on the cavity wall modify the shared scalar field. Existing scar width/depth/raised height and healing still influence the result. Relief ratio maps through a bounded depth-relative function; no external texture is needed. Coils, relief, rim, irregularity and local refinement are exposed in the same authoring panel.

Wound neighborhoods use cell-local bounds on the rim and wall displacements during homogeneous-space pruning. Shared-edge local refinement adds resolution only near the wounds, projects new sites onto the detailed field, and respects the existing macro and combined plant budgets. This does not raise the global whole-tree resolution. New local addresses have their own `bundle-knot-v1` domain. Legacy manual sites continue to use the normal preservation/refusal policy.

This increment targets primary-root continuity and geometric wound identity. It is not general vascular routing through every fork, a constitutive cambium/healing model or a global C1/watertightness certification. Native neutral and complete-tree renders are the visual acceptance artifacts; no new automated tests or verification harnesses are introduced.
