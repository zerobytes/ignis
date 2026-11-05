# Cuihua-inspired fruit trees for the catalog

Three original seeded sources follow the reference inventory in
`genshin-cuihua-analysis.md`: rounded crown, more upright crown and wider leaning
crown. The current deliverable is assets/catalog content, with no new engine or
renderer feature and no new interactive demo window.

Author with `python3 scripts/genshin_cuihua.py`. The configuration is
`examples/genshin-cuihua.recipe.json`; native files and generated bark/foliage
materials are in `assets/botany/genshin-cuihua`. These are complete native living
grammar9 sources, retaining an adult graph and independently adjustable growth
timing. The packaged current state is day7420 (about20.33 authorial years).
Three production sites repeat flowers, developing fruit and ripe fruit each365
simulation days; pruning/harvest use the existing native system. Browser preview
and GLB are static snapshots, not executions of this growth model.

## Direct visual review

Native front and side captures are in `artifacts/cuihua`. CUI1/2: real curved
stem, staggered limbs, forks and twigs, with a short bare lower trunk. CUI3/4:
first captures exposed large holes between isolated terminal groups; shorter
primary reach plus three interior ascending shoots per limb connected the leaf
mass. Smaller blades and more leaves made the edge less coarse. The result
still has more distinct lobes/openings than the official reference, and hidden
branching/backside remain authored hypotheses. It is not an exact replica.
CUI5: native brown/olive longitudinal material replaces Birch's pale transverse
marks. CUI6: three real native reproductive supports carry red fruit; some fruit
is hidden by leaves in particular views. CUI7: current fruit uses the existing
closed generic ellipsoid, visually an apple-like fruit. Sunsettia's pear neck,
lobes and terminal nub are not reconstructed. CUI8: seeds/proportions change the
actual hierarchy curves. CUI9: development/cohorts use native grammar9, not a
Python runtime growth evaluator.

No automated tests, cases, regression harnesses or verification scripts were
created or run. Existing compiler admission/integrity guards stayed active;
dense primary collars and an early interior graft were initially refused and
resolved through spacing/radius changes in these asset recipes. Original Birch,
other scenes and parallel engine/game work were preserved.

## Distribution

`examples/catalog-cuihua.json` lists the three package inputs. Each catalog entry
contains a complete editable source, native scene/materials, portable full GLB,
license/attribution and a separately identified reduced-tessellation WebGPU
preview. Large ZIP/preview payloads live in versioned catalog Releases; compact
manifests and thumbnails live in the independent `ignis-catalog` repository.


## Dense-crown correction, 1.1.0 candidate

The user explicitly rejected the1.0.0 silhouette. The supplied screenshot is now
the primary reference (U1..U7 in the analysis). A seeded point distribution fills
an irregular ellipsoidal crown. Recursive spatial partitions produce a connected
fork graph; foliage-bearing sprays occupy the entire body instead of separate
packets at six widely spaced limbs. Trunk height to first fork is30% of the
working height, with a thicker section. Four sprays per terminal cell and small
pointed blades produce overlapping layers. Three dedicated low productive axes
place the living cohort supports below low canopy terminals. No image pixels or
reference mesh are used to generate geometry. Metric size/backside remain
hypotheses, and the existing fruit body/color are still a generic approximation.

The upper crown taper is explicit recipe data (`taper_start`, `upper_taper`),
acting continuously on all centerlines. It narrows the upper mass while retaining
the large overlapping middle crown. Productive branches are primary axes because
that is the existing authored-growth contract; their curved ends descend below
the foliage. Thin foliage sprays use the existing separate sheath connection;
structural forks retain native continuous junctions.

## Broad-crown correction, 1.2.0

The user rejected1.1.0. Native front and side images of all three new variants
were directly opened before packaging (artifacts/cuihua/cuihua_0..2*.png).
R1: lateral reach increases about26–27%; upper taper0.58→0.20 retains a broad
upper body. R2: trunk radius increases about39–43%, with heavier primary forks.
R3: first fork0.30→0.255 is15% lower. R4: five sprays with40 leaves each yield
51,200 leaves per variant, versus28,672; darker green replaces the yellowish
palette. R5: all three sources retain grammar9 growth and periodic reproduction.
The side views confirm canopy volume rather than a frontal silhouette only.

Remaining differences include the generic red ellipsoid fruit, concealed lower
scaffold, leaf shading and the reference game's lighting. Backside/metres are
authored hypotheses; no exact match or human acceptance is claimed. An auxiliary
cuihua_0-lit.png uses native shadows; baseline comparison scenes keep their
original lighting. No renderer changes or automated tests were made.

Optional native LOD sidecars are exported with --botanical-lods in the existing
catalog packager. Load the sidecar explicitly after its source/scene; it preserves
the full source and physical geometry. WebGPU/GLB previews remain static and do
not automatically switch these native levels.
