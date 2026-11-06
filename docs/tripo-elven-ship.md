# Elven sailing ship — Tripo Canvas experiment

Date: 2026-11-06. This is an external asset-generation experiment, not an Ignis
runtime feature or an accepted game asset. The user requested a large, detailed
elven sailing ship, magnificent fabric sails, moving masts, and a furnished,
enterable interior. No Ignis code, live scene, build or automated tests are changed.

Canvas: <https://studio.tripo3d.ai/pt/canvas/projects/01a1b1cd-a8f7-7799-919c-14c485ce23d0>.
Related evaluation: EAF-118. Existing local-generator criteria remain separate.

## References and evidence

Both references were generated with the built-in image generation tool. They are
design proposals, not photographs or measurements. Local files are deliberately
kept in the ignored `artifacts/tripo-elven-ship/` directory:

| Reference | Resolution | SHA-256 | Role |
| --- | --- | --- | --- |
| `reference-exterior.png` | 1671 × 941 | `648e94de41d083e61a72755af15d9cad99bec3c60c3f2d90b4c32760a19b697e` | Appearance, silhouette and closed exterior |
| `reference-cutaway.png` | 1670 × 941 | `242ce476dccfc97dedbccea69d225fa26f7a1fce8bf456c081caaeb04fc4d6b1` | Proposed room program and furniture; not a second exterior view |

The first generated exterior clipped the main mast finial. A framing-only edit
produced the current exterior with the whole vessel inside the frame. The
cutaway was generated from that exterior, showing an explanatory open side and
partially furled sails. Its hull depth and room proportions differ from the
exterior; it must not be used as a geometrically consistent multiview input.
The final vessel must have a closed hull and genuine internal spaces.

The full prompt set is saved in `exterior-prompt.txt`, `framing-prompt.txt` and
`cutaway-prompt.txt` alongside the images.
`references.json` records file hashes. Local pixel crops were opened and reviewed;
coordinates below use the original image, top-left origin, X right, Y down,
`(x, y, width, height)`, without resampling.

| Evidence | Source / crop | Box | Findings and effect on the inventory |
| --- | --- | --- | --- |
| E0 | Full exterior | Entire image | One long hull, three masts and three principal sails; elevated aft pavilion; keel, finials and stern are visible. Reverse side and internal connectivity are unknown. |
| E1 | `exterior-bow.png` | (150,560,440,300) | Swan neck is a continuous sweeping bow feature, with a pointed beak and raised silver ribs; green infill and gold leaves sit between ribs. Separate structural curve, metal relief and infill, rather than a flat decal for all three. |
| E2 | `exterior-sails.png` | (400,180,820,490) | Fabric panel seams, reinforced edges and branching gold/green embroidery are visible. Ropes, ladder shrouds, blocks, mast collars and crow's nests are distinct. Cloth appearance does not establish simulation topology. |
| E3 | `exterior-access.png` | (790,470,710,350) | The central companionway has a real visible opening and descending stairs. The aft exterior staircase, cabin doorway, arched window frames and railings are separate elements. A dining table is visible through the cabin entrance. |
| C0 | Full cutaway | Entire image | Lower storage, two sleeping spaces, central stairs, galley and aft dining/lounge are arranged along a continuous visible floor. The far-side corridor is not demonstrated by this projection. |
| C1 | `cutaway-rooms.png` | (280,595,940,265) | Beds have distinct frames/bedding/headboards; nightstands, shelving, crates, barrels, sacks, kitchen hood, stove, cupboards, pots and preparation table are distinguishable. Wall openings and partitions need reconciliation with a real corridor. |
| C2 | `cutaway-aft.png` | (1040,300,570,510) | Upper study and curtained sleeping alcove sit over dining/lounge. Arched posts, windows, roof ribs, desk/chair/bookshelves, sofa/armchair/table, rugs, lanterns and flower pots must not collapse into an exterior texture. |

Revisiting both complete images after the crops confirmed the three-mast
silhouette and added small deck fittings, lanterns, rugs and pots to the list.
It also exposed the greater cutaway hull depth. Hidden joints, far-side fittings,
rope counts and corridor depth cannot be resolved from these pixels. No
super-resolution or invented measurements were used.

## Consolidated construction list before generation

All executable items below are **not constructed**; model validation is **not
performed** at this stage. O = observed in a reference, R = user requirement,
H = spatial or material hypothesis. Counts are visible minima or families, not
claims about hidden occurrences. IDs are design identifiers, not engine indices.

| ID / group | Construct / occurrence | Evidence / state | Relations and check |
| --- | --- | --- | --- |
| H01 / hull | Long tapered planked hull, curved keel and continuous sides; one | E0,E1,E3 / O | Compare bow/stern height, taper and cross-view volume; closed exterior must contain the proposed rooms. |
| H02 / hull | Swan bow: beak, head, long curved neck and sternum-like keel transition | E1 / O | Continuous silhouette attached to H01, with no floating neck or flat billboard. |
| H03 / hull | Raised silver structural ribs following bow and hull sweep; repeated family | E1,E3 / O | Preserve attachment and real relief where it changes contour; hidden side is H. |
| H04 / hull | Green inset bands and branching gold leaf relief; variable family | E1,E3 / O | Leaf midribs branch into pointed leaves; distinguish shallow surface detail from structural ribs. |
| H05 / deck | Main planked deck and raised fore/aft sections | E0,E3 / O | Solid floors with walking clearance; mast bases and stair openings remain distinct. |
| H06 / deck | Open perimeter railings: posts, curved rails and repeated pointed leaf loops | E1,E3 / O | Genuine gaps, consistent support and safe continuity around the deck. |
| H07 / deck | Central companionway: rim, open rectangular void, stairs and rail | E3,C1 / O,R | Must connect main deck to lower floor; a dark painted rectangle fails. |
| H08 / deck | Aft exterior curved staircase, treads, handrails and landing | E3,C2 / O | Connect main deck to upper aft pavilion; check headroom and unobstructed endpoints. |
| H09 / deck | Deck grilles/hatches and framed insets; visible repeated family | E0,E3 / O | Preserve openings versus solid grilles as separate design decisions. |
| H10 / deck | Chests, barrels, cleats, belaying fittings and small deck equipment | E2,E3 / O,H | Distinct props and rope attachment locations; exact hidden quantities unknown. |
| H11 / deck | Warm lanterns, brackets and stems; repeated family | E3,C1,C2 / O | Attach to posts/walls; emissive appearance is separate from game lights. |
| M01 / rig | Three tapering wooden masts with base collars and upper fittings | E0,E2 / O,R | Separate named objects and valid feet; mast motion/flexibility remains a runtime requirement. |
| M02 / rig | Three crow's nests: circular platforms, supports and railings | E0,E2 / O | Attached to corresponding mast; inspect ring depth and support from multiple views. |
| M03 / rig | Mast finials and three green/gold pennants | E0,E2 / O | Whole finials in frame; pennants are flexible surfaces, not fused solid ornaments. |
| M04 / rig | Spars/booms and their collars, ropes and attachment hardware | E2 / O,H | Hierarchy and pivots must permit requested movement; occluded joint construction is H. |
| M05 / rig | Rope ladders/shrouds, stays, working lines, pulley blocks and rings | E2,E3 / O | Preserve strands and attachment relations; do not infer a complete working nautical rig. |
| S01 / sails | Three principal curved sail membranes with pointed leaf-like outlines | E0,E2 / O,R | Separate surfaces with thin edges and no closure that makes them thick hull-like shells. |
| S02 / sails | Sewn panels, seams, hems and reinforced corners | E2 / O | Visible panel pattern and actual deformation-ready border layout are separate checks. |
| S03 / sails | Gold/green leaf-vein embroidery and translucent-looking ivory cloth | E2 / O,H | Preserve branch hierarchy and material response; image cannot determine physical weave parameters. |
| S04 / sails | Cloth simulation mesh, attachment masks and collision setup | R | Needs adequate deformation topology and fixed corners; waving texture alone fails. No simulation is evidenced yet. |
| M06 / rig | Wind-driven mast/boom movement, constrained pivots or flexible rig | R | Demonstrate actual motion and retained sail attachment. Generic humanoid auto-rig is not sufficient. |
| A01 / aft | Two-level aft pavilion, posts, pointed arches and coherent roof volume | E3,C2 / O | Fit within H01 and preserve external roof silhouette. |
| A02 / aft | Roof green infill, silver ribs, gold branching inlay and swept finials | E3,C2 / O | Separate outline-changing branches from painted surface detail. |
| A03 / aft | Arched window openings, frames, mullions, glass and visible room depth | E3,C2 / O | Thin glass and real aperture depth; opaque dark planes fail. Far-side arrangement is H. |
| A04 / aft | Lower cabin entrance: open doorway, arch, jamb and interior threshold | E3 / O,R | Connect aft room to deck; retain clear passage through the whole wall thickness. |
| I01 / lower | Thick hull inner shell, beams, longitudinal floor and transverse partitions | C0,C1 / O,H,R | Closed outer hull, no sealed lower rooms; reconcile cutaway depth with exterior. |
| I02 / lower | Lower corridor and clear door connections between rooms and stairs | C0,C1 / H,R | Reference does not prove connectivity. A traversable continuous route must be inspected at human scale. |
| I03 / storage | Forward storage shelves, timber crates, chests, barrel, sacks and net | C0,C1 / O | Separate prop families; retain walk space and no furniture-wall intersections. |
| I04 / cabins | Two crew sleeping spaces: curved bed frames, headboards and bedding | C1 / O | Real bed volume inside rooms; separate bedding surface and frame where editable. |
| I05 / cabins | Nightstands, wardrobe/cupboard, shelf and doors | C1 / O | Furniture on floor with opening clearance; exact far-side contents unknown. |
| I06 / galley | Stove/oven, hood, worktop, cupboards, shelves, pots and preparation table | C1 / O | Keep functional volumes and floor access distinct; fire, smoke and cooking mechanics not requested or implemented. |
| I07 / dining | Dining table, multiple chairs and central centerpiece | E3,C2 / O | Real legs, seats and usable spacing; occluded chair total unknown. |
| I08 / lounge | Sofa, armchair and low round table | C2 / O | Separate furniture with preserved passage and coherent relative scale. |
| I09 / captain | Desk, writing surface, chair and bookshelves | C2 / O | Upper aft room, solid floor and actual access; navigation gameplay not inferred. |
| I10 / captain | Bed alcove, bedding, headboard and curtains | C2 / O | Sleeping area under aft roof without wall/roof penetration. Curtain cloth behavior is additional, not proven. |
| I11 / interior | Rugs, runners, cushions, books, dishes and small shelf objects | C1,C2 / O | Identify repeat families; small objects unresolved below source resolution remain unspecified. |
| I12 / interior | Flower pots/vases, stems and light blossoms at aft/stair areas | E3,C2 / O | Distinct pot and plant silhouette; exact flower count unknown. |
| P01 / whole | Human-scale doors, stairs, rooms and collision surfaces | R,H | Working dimensions are authored assumptions; real walking and collision require a runtime demonstration. |
| P02 / whole | Modular named hull, deck, cabin, three mast groups, sails, rigging and furniture | R | Inspect exported object hierarchy; visual separation in a render does not prove separate meshes. |

## Spatial hypothesis

No physical dimensions can be measured from these generated images. A possible
starting design is a 55 m vessel with approximately 11 m beam, to be reconciled
against visible doorway and stair proportions. This is an authored scale, not a
measurement or an accepted hull design. Use local X toward the bow, Y upward and
Z toward starboard; the visible port side has outward normal -Z. Origin can be
the main mast foot at main-deck height. Neither image specifies the unseen side.

Along a normalized bow-to-stern coordinate u: storage near the bow, then the two
crew cabins, central companionway, galley and lower aft dining/lounge. The study
and captain's sleeping alcove occupy the raised aft pavilion. The corridor and
actual door hosting are unresolved behind the near-side rooms; do not mistake
the illustrative cutaway edge for a permanently open corridor. Every doorway
needs a named wall and depth before final assembly. The central stair must connect
H07 to the lower corridor, and H08 must connect the main deck to the upper aft
landing. Interior ceiling heights and floor thicknesses must fit the exterior;
shrinking doors below usable human scale is not an acceptable reconciliation.

## Execution boundary and acceptance

The Canvas request labels the two image roles, asks first for a plan, capability
limits and per-stage credit costs, and forbids generation before that plan.
Control mode remains selected. A plan or an attractive image does not establish
cloth, mast movement, real rooms, collision or engine support.

Before calling a candidate usable, inspect the exported object hierarchy and
multiple external/interior views; inspect a neutral-shaded model separately from
materials; inspect real openings and furniture clearance; and demonstrate cloth,
mast motion and entry in an appropriate runtime if implemented. These are future
direct-use acceptance activities, not new automated tests or verification scripts.
Do not claim an Ignis import or physics integration from a Tripo preview.

## Current result

Reference images and visual inventory are complete. Both images were submitted
to Canvas in Control mode. Its completed plan identifies the cutaway/exterior
volume mismatch and recommends separate hull/interior/mast/sail/furniture
modules and AI 3D Lab assembly. The agent explicitly does not promise simulated
cloth, actual mast flex, final object names/pivots, playable collision or validated
entry; these require further work and inspection.

It did not quote credits. A follow-up requested one high-precision exterior
candidate from the intact exterior only, GLB for Ignis, with no extra concept
images, multiview charges, interior modules or automatic refinements. After the
Canvas confirmation for this one candidate was continued, the agent created an
image-reference node and one HD Model node and started generation. It did not
present a numerical price before starting, despite the request. Do not treat the
chat agent's cost-control promises as an enforced credit cap. No top-up or
subscription purchase was requested or performed.

The exterior candidate completed and was exported as
`artifacts/tripo-elven-ship/elven-sailing-ship-hd.glb` with the current 4K texture
option. Studio balance changed from 1,020 to 970: **50 credits consumed**. The
separately authenticated API previously returned zero credits. No additional
images, multiview task, retexture or retopology was run for this candidate.

Direct GLB metadata: 60,855,996 bytes; SHA-256
`2951808e56241b5a1461e1eff5bbfcbc30471c43ea2afbb778d46d15bf28b336`;
one scene node, one mesh/primitive, 1,032,822 vertices, 1,922,197 triangles,
one material, one base-color image, zero skins and zero animations. The material
has metallic factor 0 and constant roughness approximately 0.9; there are no
normal, metallic or roughness texture maps in this export. The node editor showed
PBR and generation-by-parts disabled. Detailed metadata is saved in
`candidate-metadata.json`. This is direct asset inspection, not a topology or
runtime certification.

The raw GLB was imported into the existing Blender 5.0.1 session in the owned
`Tripo_ElvenShip_Review` collection. The existing default Cube/Camera/Light were
preserved, including selection. Only the imported object was translated away
from those defaults for inspection. A single current `review.blend` copy was
saved; no new Blender application window or automated verification script was
created. Material views were inspected from both sides, above and at an oblique
angle; solid views were inspected independently. Saved views:
`model-material.png` and `model-neutral-views.png`.

The candidate retains the long hull, three-mast silhouette, three curved sails,
crow's nests, flags, aft pavilion, external staircase and much of the branching
ornament. Close inspection shows softened/fused details, coarse rope fittings
and merged cabin surfaces. The central hatch has a visible depression; this is
not proof of a connected interior. No enterable furnished rooms or movement were
demonstrated. Imported dimensions are normalized, approximately 0.983 × 0.259 ×
0.467 Blender units, not an authored 55 m vessel. The raw GLB remains unchanged.

Following that inspection, one AI 3D Lab operation was requested on the existing
candidate: inspect genuine interior geometry and attempt semantic separation of
hull/decks/cabin, three masts, three sails and rigging while preserving UVs and
texture. The request forbids HD regeneration, retexturing, retopology or invented
rooms/animations as substitutes for this diagnosis, preserves the original and
asks for a separate modular GLB only if separation actually succeeds. This
operation completed. Astra did not validate semantic separation and produced no
modular GLB. Its reported analysis found 1,400 index-connected components caused
by UV seams, but one geometric component after accounting for coincident
positions and edges. This is an Astra diagnostic result, not a guarantee that
all possible semantic segmentation methods would fail.

Astra's sections and probes report a hatch depression with walls and a bottom,
approximately 0.023 normalized GLB units below the deck, with no passage into a
deep room. The inspected aft-cabin sections show an exterior envelope without
separate internal floors, partitions or furnished rooms. The diagnostic sheet
was downloaded and visually opened as `astra-diagnostic.png`; it explicitly
labels the sections as measurements rather than separate pieces. The original
and its texture were reported preserved by Astra. No regenerated model,
retopology, retexture, invented interior or animation was delivered by this Lab
operation.

The Lab displayed **103 credits** for its completed execution. Final Studio
balance was **867**, so the full experiment consumed **153 credits**: 50 for the
HD exterior and 103 for the Lab diagnosis. No top-up or subscription purchase
was performed. `comparison.png` places the generated exterior beside a real
Blender view of the exported GLB, explicitly noting different cameras/lighting.

The image-generation request and this first Canvas evaluation are delivered.
The requested functional, furnished ship is **not delivered**: cloth, mast
motion, modular objects, usable internal rooms and Ignis integration remain
open. Generation-by-parts and a separate interior authoring/assembly route were
not tested in this unit; this result does not establish that those routes fail.
Human artistic acceptance is pending. No further paid operations are running.

| Inventory coverage after the first candidate | Observed result / acceptance state |
| --- | --- |
| H01–H04 | Recognizable long hull, swan-like bow and raised ribs; leaf relief and profile fidelity remain partial, with softened details. Not accepted as an exact reconstruction. |
| H05–H11 | Deck, railings, grilles, visible companionway depression, exterior staircase and some fittings are present. Continuous passage, actual stair use and small-prop fidelity are not established. |
| M01–M05 | Three masts, crow's nests, flags, spars, ladder-like shrouds and ropes are visibly modeled, but belong to the same exported mesh. Fine joints/rope geometry are fused or simplified in places. |
| M06, S04 | No mast animation, cloth solver, attachment mask, constraints or collisions are present in the imported object. Requirements remain unimplemented. |
| S01–S03 | Three billowing sail forms and embroidered/seamed appearance are retained. Appearance is not deformability; surface topology suitability is unassessed. |
| A01–A04 | Aft pavilion, roof, arched window/door forms and staircase exist as exterior geometry. Interior depth and a usable doorway are unverified. |
| I01–I12 | The furnished cutaway is a generated reference only. Its rooms and furniture were not generated or assembled in this exterior candidate. No interior acceptance is claimed. |
| P01–P02 | Human-scale dimensions, walkable collisions, named components and hierarchy remain pending. The single imported mesh has no modifiers, skins or animation. |

These are qualitative direct views and file observations. No pixel-aligned
reference comparison, numerical fidelity score, topology certification or engine
performance result is claimed.
