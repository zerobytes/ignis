# Ancestral-tree authoring study

This evolving study addresses the user's feedback about pasted branches,
straight-looking transitions, missing large cords/sockets and pointed leaves.
It remains a review study for EAF-227/LOS-21, not an accepted ancestral-tree
asset or a completed botanical-plausibility system.

## Initial construction (Recipe 13)

`examples/ancestral-study.recipe.json` is the editable seeded authoring input;
`graph()` in `scripts/regenerate_ancestral_study.py` emits the native source.
Rust owns meshing, joints, shaped wood, root morphology, sockets, materials and
rendering. The concept image is never applied to the mesh or bark.

The major scaffold now consists of connected forks. The four auxiliary arms
that overlapped the trunk were removed. Eight attraction clouds,48 sites each,
feed recursive branch partitions;768 terminal shoots carry30,720 individually
closed rounded white leaves. The source's gentler primary axes avoid tight
zigzags inside very thick wood. The nominal trunk radius3.7m is an artistic
choice, not an upper bound imposed on the engine.

Recipe13 native junction flow is enabled on the central three junctions, with
local refinement3. It uses actual swept transition cuffs, implicit volume
fitting and interpolated bark coordinates. Distal branches retain the existing
connected shaped-junction constructor. Large cords and valleys have seeded
irregular spacing/width/height; the material follows their angular drift.
Three historical inward sockets use the existing editable wood-history tools.
The rounded-root system remains the existing native basal construction.
See [junction flow](botany-junction-flow.md) for the mathematical scope, UI/API,
compatibility, local fold guard and resource costs.

Leaf tip exponent0.5 and eight longitudinal samples replace the earlier
pointed contour. Recipe13 redistributes those samples near the endpoints;
no extra leaf vertices are created by the redistribution itself. Increasing the
study's explicit sample budget from4 to8 does increase this full-resolution
specimen's cost.

The source age180years is an authorial mature snapshot. It is not empirical
species calibration, historical simulation or a new persistent living grammar.

## Review files and native editing

The initial Recipe 13 outputs in `artifacts/ancestral-regeneration` include:

- `review.html`: concept reference, six paired neutral/full native views and
  closeups of bark, a socket and the rounded leaves.
- `hero.png`: native presentation,2048x1365.
- `ancestral-study.ignis-botany`: complete editable native source.
- `structure.ignis-botany`, `full.ignis-botany`: neutral inspection sources.
- `bark.recipe.json`, `bark.ignis-material`: procedural recipe/native material.
- `current.scene.json`: complete scene with embedded geometry/material.
- `organic-study.json`: current build, native compiler counts, settings and
  direct observation notes; this is not an automated test report.

Open the saved scene in the native editor with:

```sh
python3 scripts/regenerate_ancestral_study.py --open
```

Vegetation exposes the source, organs, shape fields, junction flow and history.
Load/save use the existing native tools. The Python recipe is a reusable
numerical authoring input; the delivered native source is editable without it.
The older generator entry retains its pre-existing verification code. That code
was neither expanded nor executed as a regression battery during this increment,
in accordance with the user's zero-new-tests instruction. Files named
`*-verification.json` from the previous study are historical, not evidence for
these revised images.

The initial Recipe 13 full specimen has32,273organs,2,628,558vertices and
5,134,232triangles; its native source is21,741,480bytes. It is a full-resolution
review asset; population and LOD budgets are not tuned, and no FPS is claimed.

## Observations and remaining work

The revised scaffold no longer has the four pasted auxiliary branch ends, and
rounded leaf tips and a recessed branch socket are visible in the native closeups.
There are still visible collar bands and broad/artificial regions. The central
mass and roots remain much simpler than the reference's deeply braided wood;
material-coordinate interpolation is not a global vascular-fibre solution.
Bump material does not replace geometric silhouette cords, tunnels or deep
structural recesses. The existing socket model makes blind radial cavities,
not arbitrary through-holes or internal rot networks.

Native face/sweep admission protects local geometry; it does not prove global
nonintersection or guarantee that every artistic configuration can exist in
nature. Additional central-volume/collar design and artistic review remain
necessary. Compilation and direct native inspection are distinct from acceptance.
No new automated tests, cases, verification harnesses or CI changes were made.

The game scene, other tree experiments and independent catalog are preserved;
this study is not installed into gameplay or published. One existing release
output is updated in place; no additional executable/build history is created.

## Recipe 14: fused cable anatomy

The Recipe 14 study opts into `wood_bundle` on the trunk, inherited by descendants. Major wood now uses a directly extracted implicit macro surface rather than deformed collar patches. The 0.12 m lattice captures the broad intertwined volumes; fine axes remain embedded source skins. Native comparisons and complete source/material/scene are in `artifacts/ancestral-regeneration/bundle-review.html`. See `docs/botany-wood-bundles.md` for the contract and limits.

The Recipe 14 full render has 2,949,340 vertices/5,769,645 triangles and 30,720 leaves. Detailed source loading took about 43 s in the observed headless authoring session; this is not a per-frame growth or FPS measurement. Broad branching shoulders, regularity of the cords, fine-branch fusion and reference matching remain open. No artistic acceptance, global C1/intersection-free/watertight certification, runtime growth throughput or game installation is implied.

## Recipe 15: continuing roots and sculpted knots

The current recipe routes basal roots from existing stem cables with shared component identity, matched curve tangents/radius slopes and continuous fusion width. Root descendants use individual cable volumes. Seeded wound relief and local subdivision add node identity. The right-arm knot uses a per-organ override for two local refinement levels. The root/knot iteration comparison, source, material and scene are in `artifacts/ancestral-regeneration/continuity-review.html`. The source graph and all 30,720 leaves remain present. This is rest-shape authoring, not a new mechanical or calibrated live-growth model.

## Current proportions: wider trunk and seven primary branches

Following the user's approval of root continuity and wound relief, the editable
recipe doubles the nominal trunk diameter from 7.4 m to 14.8 m (radius 3.7 m to
7.4 m). This changes the source anatomy and all its trunk sections, rather than
scaling the baked tree. Diameter remains an artistic parameter without a new cap.
The visible fused cable envelope is irregular; its measured width varies with
height and viewing direction and is not a constant 14.8 m cylinder.

Five new source axes are direct children of the trunk, bringing non-root primary
branches from two to seven. They have separate curved paths, asymmetric insertion
heights and front/back directions. The five lateral attachments use `graft`;
the original pair retain their terminal `fork`. Four existing secondary axes and
three crown supports are reattached to distribute the existing eight foliage
clouds across all seven primaries. Their organ IDs and the full 30,720 rounded
leaves remain. The rear central primary tapers to its existing crown support's
0.4 m radius, avoiding an abrupt thick-to-thin shoulder.

Root spread, depth, radius ratio and neck height are halved to compensate for the
doubled source radius. Root-flow rise/reach ratios are halved as well. Their
metric dimensions and the crown's basal lift therefore stay at the previous
settings. Existing native root curves are carried into this local source; using
SetRoots with the revised settings remains the native regeneration path. This
preserves the footprint while the larger stem cables flow into those roots.

The macro extraction cell is now explicitly 0.16 m instead of 0.12 m to fit the
larger woody surface in the existing resource budget. Rounded leaves retain eight
samples; the right-arm knot retains two levels of local refinement. No foliage
was removed and no global compiler quota was raised. This coarser absolute macro
sampling can still show facets in closeups; it is not an unchanged-detail claim.

The current proportion study uses the `stature-` prefix in
`artifacts/ancestral-regeneration`: `stature-review.html`,
`stature-ancestral-study.ignis-botany`, `stature-structure.ignis-botany`,
`stature-current.scene.json`, `stature-structure.scene.json`,
`stature-bark.ignis-material` and `stature-observations.json`.
These are local editable study artifacts, not a game installation or catalog
publication. Renders are inspected directly in the native renderer, with the
complete tree and neutral wood views. No automated tests, test cases or new
verification scripts are part of this asset-authoring increment.

The final native session used build `4db4dda390943d36` for both sources. The full
specimen has 32,278 organs, 2,870,982 vertices and 5,612,871 triangles. Isolated
structure/full source loads took about 110/79 seconds in that session; these are
authoring compilation times, not runtime FPS or live-growth throughput. The
complete and neutral front/base/back/side captures were inspected directly.
No engine code or executable was changed by this increment.
