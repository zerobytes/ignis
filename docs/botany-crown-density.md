# Ancestral crown density: reference-driven revision

## Reference and scope

User reference: `codex-clipboard-ac9b8136-5369-4b4b-aae8-6bb6d092c168.png`,
1962 × 1332 pixels, landscape, upright, full tree in an oblique front view.
SHA-256: `16ba2789ff00a9941f4d48d540f0339729d0edc6d9d381e4975fa560be0fdb05`.
The reference is a screenshot, not a calibrated camera or a botanical specimen.
No metric dimensions are inferred from its pixels. The associated older editable
source contains 46,848 blades and 2,506 axes; the previous wine individual has
10,839 blades and 364 axes. These are source counts, not visible-leaf counts.

Only crown architecture and foliage density are being revised. Existing root,
trunk, bark, moss and color mechanisms remain context to preserve, not claims of
an exact reconstruction. Every new geometry item below was **not constructed**
and its model validation **not executed** at this pre-authoring checkpoint.

## Whole-image inventory and relationships

- One complete tree stands on a flat ground plane with a directional shadow;
  navy background isolates the silhouette. No visible flowers, fruit, pots,
  buildings, people or additional plants are distinguishable.
- Root system: thick exposed radial forms, flattened contact and irregular tips;
  some roots occlude others. They support a broad fused lower trunk. Exact hidden
  root connectivity is unknown. These existing systems are preserved here.
- Trunk: bulky irregular interwoven wood ridges, recessed dark openings, uneven
  longitudinal bark grain, green moss patches and shaded faces. Surface color,
  relief and shadow cannot be fully separated from one image. Existing tools
  supply them; crown revision must not erase them.
- Main arms: thick, uneven, curved branches spread left and right as well as up.
  At least a low left arm, upper-left/central scaffold, middle-right arm and lower
  right scaffold can be distinguished. Foliage occludes their exact branching
  counts, rear connections and all endpoints; these are not four total branches.
- Foliage: overlapping irregular clumps occupy lower sides, center and upper
  boundary. There are dark windows between groups and a larger open arch below
  the low left branch. Fine twigs support clumps throughout the crown, rather
  than only at the end of a repeated terminal-fork hierarchy. Individual leaves
  are pale, narrow/oval, with small shape/orientation variations; count, thickness
  and back-face appearance cannot be determined from this screenshot alone.
- The crown covers much of the scaffold but leaves trunk/branch segments visible;
  it is an irregular three-dimensional canopy, not a solid ball or an opaque card.

## Opened crops and second reading

All boxes below use top-left origin, x right, y down, `(x,y,width,height)`.
Crops are exact subsets without resize; files and source hash are recorded in
`artifacts/species/crown-review/reference.json`. All four crop images were opened.

| Evidence | Box | Observation / refinement | Construction IDs |
| --- | --- | --- | --- |
| F1 crown | 118,67,1648,785 | Broad asymmetric outer silhouette; central and lateral clumps overlap; several small holes remain. Confirms density must be volumetric, not a higher leaf count at the same tips. | C1,C3,C4 |
| F2 lower-left | 137,426,766,426 | A low, curved structural arm supports a broad band of foliage and descending clumps; the large dark arch below it stays open. Adds a specific lower-crown requirement. | C1,C2,C4 |
| F3 center | 608,173,726,693 | Dense leaves cover much of several inner branches while large trunk ridges and pockets remain readable. Inner foliage needs fine support branches, not leaves placed directly on the main trunk. | C3,C4 |
| F4 upper-right | 1138,253,628,493 | Smaller irregular groups continue around branch ends; openings expose wood and background. Distribution cannot become one uniform hedge surface. | C3,C4,C5 |

Whole-image revisitation after these readings confirmed the connection between
low lateral groups and the upper crown. No extra hidden branch count is invented.
Further zoom would not resolve rear topology, so those properties stay unknown.

## Consolidated construction list (before authoring)

| ID / parent | Build | Evidence / occurrence | Relations and uncertainty | Check / initial state |
| --- | --- | --- | --- | --- |
| C / tree | Crown family grouping | F1–F4, one visible crown | Parent grouping only; rear mass is a 3D hypothesis | Group, not an executed item |
| C1 / C | Wider, more lateral primary/framework directions and curved supporting arms | F1,F2,F4, multiple visible scaffolds | Preserve root/trunk and continuous branch machinery; no exact arm count inferred | Front/side width versus height and root span; not constructed / not executed |
| C2 / C | Lower side foliage with some gently descending ends, while preserving the large arch below the low arm | F2 | Supported by secondary/fine shoots; do not bury branches or fill the arch with an opaque mass | Lower-left context and alternate side view; not constructed / not executed |
| C3 / C | Real fine lateral shoot populations along secondary/shoot axes, in addition to terminal forks | F2–F4; repeated family, hidden total unknown | Native graft collars must fit; no glued-shell fallback or loss of existing forks | Bare secondary view plus native admission; not constructed / not executed |
| C4 / C | Denser overlapping leaf groups at inner, middle and outer crown levels | F1–F4; leaf source counts are separate data | Keep real folded, rounded leaf meshes and existing hues; vary group size and angle | Crown occupancy and open pockets in isolated front/side images; not constructed / not executed |
| C5 / C | Preserve small irregular canopy windows and readable scaffold fragments | F1,F3,F4 | Density is not a mandate to fill every gap | Revisit whole view after density change; not constructed / not executed |
| V1 / C | Isolated wine views before/after at a recorded camera and light, plus a side view | User request and previous overlapping gallery | Remove background trees from this inspection scene only; retain five-tree authored gallery | No white-tree occlusion in diagnostic images; not constructed / not executed |

## Implementation mapping and known limits

C1/C2 map to editable species rule inclinations, source lengths, persistent rest
curves and insertion ranges. C3 maps to additional native `graft` populations and
a correction to collar reservation for analytic crowns. C4/C5 map to real leaf
populations on those supports, existing shape/envelope controls and the native
blade sampling budget. Source paths are generated from rules/seeds; no reference
axis path is copied. All tree organs remain three-dimensional.

The runtime MCP schema was read from the current executable and saved locally in
`artifacts/species/crown-review/schema.json`. It exposes species generation,
native source load/publish/capture and `compare_images`. Existing native graft and
fork junctions are used. The existing hybrid stem/crown interface remains an
overlapping interface, not a general watertight CSG union. No universal solid
claim is made for bark, moss and foliage as one body. No automated test/harness
is added; direct native authoring, captures and static compilation are used.

Camera comparison is manual. A before/after pair uses identical wine-camera
settings and light. The supplied reference has a different, unknown camera;
reference-versus-candidate visual/ROI comparisons are descriptive diagnostics,
not calibrated reprojection or a percentage of botanical fidelity. Color differs
intentionally. The comparator has no automatic foliage segmentation or alignment;
RGB differences must not be presented as a measurement of leaf density.

## Native revision and visual review

The initial longer-axis attempt increased leaves but kept long upright foliage bands. It was rejected visually. A more compact attempt was refused by native graft collar admission; no collars were replaced with glued shells. The retained profiles shorten subordinate axes, soften primary rest curves, narrow fine-axis proportions and widen the leaf outline. Both profiles use the same 13-rule language.

| Seed | Layout trial | Axes | Blades | Vertices | Triangles | Crown junctions |
| --- | --- | --- | --- | --- | --- | --- |
| 43 | 1 | 778 | 30,446 | 2,269,070 | 4,186,388 | 517 |
| 44 | 0 | 652 | 24,775 | 2,276,294 | 4,193,593 | 423 |
| 45 | 0 | 589 | 22,109 | 1,682,193 | 3,103,984 | 376 |

These are adult source/bake counts, not visible-leaf counts. Leaf density is 1
in the original associated source and the revised sources. The wine source now
has 24,775 blades versus 10,839 before (about 2.29 times as many). New profiles
retain the same requested seeds and palettes; changed morphology rules and
admission can change the accepted layout trial. Seed 43 uses trial 1, seeds 44
and 45 use trial 0. This is not a promise that profile edits retain old paths.
The two saved white baseline trees are retained in the gallery unchanged.

Native captures: `artifacts/species/ancestral-colors/wine-{front,side,back,upper}.png`
and `wine-neutral.png`. Before: `artifacts/species/crown-review/wine-before-*`.
The before/after neutral images use identical camera, light, plane and leaf tint.
Neutral tint is only a diagnostic; the saved wine individual remains wine.
All four final wine views, the neutral whole view, four candidate crops and the
bare pink scaffold were opened. The candidate crop boxes are recorded in
`candidate-crops.json`; they are manually selected object regions, not calibrated
correspondences with the differently framed original.

| Item | Native result and visual diagnostic | Acceptance boundary |
| --- | --- | --- |
| C1 | Broader curved scaffold implemented. Candidate crown crop shows a spread canopy, but many ascending stems still dominate instead of the original's thicker twisting lateral arms. | Partial; original silhouette not matched. |
| C2 | More foliage extends down the side branches; inspected lower-left crop and side view. The original's low long arm and arch are not reproduced by this seed. | Partial; specific low-arm morphology remains different. |
| C3 | Real lateral graft populations implemented and admitted with 517/423/376 native crown junctions. Bare pink view retains continuous forks and fine side shoots. | Constructed and inspected; not proof of global solid union. |
| C4 | Wine leaf count rose 2.29x. Candidate center is more filled than before, and larger leaves overlap; the original still has denser and rounder clump layering. | Improved, not artistically equivalent. |
| C5 | Irregular windows and readable branch sections remain in crown/center/right crops. Some candidate windows are still larger than in the reference. | Constructed and inspected; final balance pending user judgment. |
| V1 | Isolated wine with four views and neutral diagnostic; no white tree occupies the comparison crown. Full five-tree scene saved before diagnostic changes. | Captured and opened. |

The top/bottom/rear inspections check candidate coherence, not reconstruction of
unseen original surfaces. Camera and seed differences prohibit a pixel fidelity
claim against the supplied screenshot. The tree still reads more like an open
vase than the original broad layered tree; this is a material remaining artistic
difference, not an illumination explanation.

Native `compare_images` before/after report and grayscale difference map are in
`comparison.json` and `before-after-difference.png`. Global encoded RGB MAE is
0.042759 and luma SSIM 0.806904; the fixed crown ROI (400,130,1060,750) has MAE
0.128152 and SSIM 0.455286. The opened map places most change inside the canopy,
with unchanged inspection background. Those numbers measure image change, not
leaf density, biological realism or fidelity to the original. No segmentation,
IoU, camera fitting or automatic acceptance was performed.

No new automated tests, test cases, harnesses or verification scripts were added
or run. Native generation/captures, release compilation and Clippy are separate
from visual acceptance. These assets remain millions of triangles each; no FPS
claim or catalog publication is made. A separate window opens the five-tree scene
with mouse/WASD inspection flight; the existing original-tree session is preserved.

Final release build completed (3m15s); release Clippy library/binary completed
with five existing suggestions and no errors. Logs: `artifacts/material-runtime/
species-crown-{build,clippy}.log`. The canonical installed app continues to use
this checkout's current release target. No push or publication was performed.
