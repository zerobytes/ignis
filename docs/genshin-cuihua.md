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
