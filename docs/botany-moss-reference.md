# Moss reference study and construction list

User reference2 (1212×909) and reference3 (640×480) take priority over reference1.
Full images were inspected, then actual unresized crops opened: R2 box
(620,390,520,380), R3 (210,120,300,260), origin top-left, X right/Y down.
Hashes and file identities: `artifacts/moss-reference/references.json`.

R2: oblique close view of several rounded, irregular, densely vegetated cushions
on a grey substrate. Many pointed microleaves form star-like shoot tips; shaded
interiors separate them. Pale crusty patches are distinct adjacent material,
not evidence that moss should be white. R3: oblique trunk view; green mats and
longer, partly downward shoots follow brown bark folds, leaving exposed cracks.
Loose tan needles/twigs cross the vegetation; background plants are contextual.
R1 corroborates surface-following cover with both fine carpet and larger shoots.

## Consolidated inventory before construction

| ID | Parent / construction | Evidence and occurrence | Relationships, uncertainty | Visual criterion | Initial state |
|---|---|---|---|---|---|
| M01 | Colony / rounded cushions, unequal height and lateral spread | R2 crop, several adjoining mounds | Covers substrate, overlaps neighbours; metric sizes unknown | Actual volume in front/oblique/side views, uneven canopy | Not built / not compared |
| M02 | Cushion / repeated curved short shoots bearing pointed, narrow leaves at several heights | R2 crop, dense repeated tips across all mounds | Leaves attach to shoot and overlap; hidden stem topology is hypothesis, exact counts unresolved | Small sharp silhouettes and overlapping leaves rather than isolated round pigment spots | Not built / not compared |
| M03 | Shoot / alternating radial leaves, wider middle, taper at both ends, slight fold and bend | R2 sharp central and lower patches | Botanical species and leaf cross-section unknown; closed thin blade is an authoring hypothesis | Visible narrow pointed blades, differing angles/lengths | Not built / not compared |
| M04 | Colony / longer outward/downward bent shoots following surface | R3 crop, green strips around exposed central bark | Attachment follows support; exact internodes not resolved at 640px | Tuft flow and irregular hanging tips, not a flat uniform blanket | Not built / not compared |
| M05 | Colony / fuzzy uneven margins with protruding shoots | R2 lower-left and central mound outlines, R3 mat boundaries | Gaps between tips expose support/background | Geometry changes outline; material alone cannot certify this | Not built / not compared |
| M06 | Appearance / dark recesses, varied green blades and brighter tips | R2 and R3 crops | Prior request dark base retained; brightness also depends on light, not all albedo | Interior shading and green variation across leaves without painted circular dots | Not built / not compared |
| M07 | Attachment / follows bark and preserves exposed channels | R3 central brown channel and surrounding cover | Substrate depth is unknown; source surface provides anchor | Growth anchors on actual mesh, not detached camera-facing cards | Not built / not compared |
| M08 | Representation / fine carpet under dense shoots | R1/R3 compact green regions, R2 shaded lower layer | Occluded microstructure not countable | Underlay continues between tufts; detail geometry is an explicit authoring choice | Existing smooth underlay / divergent |

Local inspection refined the initial reading: R2 is made of pointed leaf clusters,
not a granular/ellipsoid pigment field. R3 requires orientation and pendant
curvature, not only a darker color. Reopening full images confirms the different
support and scale; no real centimetre dimensions are inferred from these photos.
Pale crust (possibly lichen, unconfirmed), rock, bark replacement, fallen needles and background are contextual and
outside this moss-tool increment; existing bark seams remain a separate defect.

## Construction hypothesis and capacity

Use source-space surface sampling, seeded cushion centres, curved shoots and
closed thin lanceolate blades. Sizes in metres are authored hypotheses, not photo
measurements. Same source-owned moss mask controls scatter acceptance. Attach new
vertices to the supporting woody organ/frame. Preserve source and use the shared
preview/apply/cancel transaction; finite-coordinate and combined mesh quotas
remain admission guards, never silent thinning. Optional local sphere selects a
hero detail region; absence requests the whole source and may exceed quotas.
This is authored detail, not camera LOD, automatic ecology or independent growth
organs. The base field covers the remainder of the tree. No automatic performance
claim follows from this representation.

Compare actual native close and oblique/side captures to R2/R3 crops. Camera/light
are authored diagnostics, not solved reference cameras. No aligned RGB/SSIM claim
is appropriate across these different supports. Inspect generated counts/bounds,
attachment rules and persistence separately from artistic acceptance. Existing
source budgets and user prohibition of new automated tests remain in force.

## Native construction review

All growth is generated by `src/botany/bake/moss_growth.rs` from the typed moss
profile, then appended to the source-owned wood mesh. The complete tree remains
in `artifacts/moss-reference/current.scene.json`; a tiny local anchor-selection
sphere selects one existing seeded site for the high-detail cushion. It does not
clip the resulting cushion. Its 6,000 shoots / 36,000 generated blades demonstrate
fine anatomy, not a full-tree population at that density.

| ID | Construction / native evidence | Result and remaining difference |
|---|---|---|
| M01 | `cushion_fraction`, irregular cap and root normal; `oblique.png`, `side.png` | Actual rounded volume present in multiple views; one authored cushion rather than the photo's entire arrangement |
| M02/M03 | Seeded shoots, closed folded pointed blades; `front.png` | Dense overlapping fine blades visible. Generic blade grammar; species and hidden shoot anatomy remain hypotheses |
| M04 | Long-shoot pendant profile in `ancestral-moss-feather.surface.json`; separate preview captures | Longer bent shoots supported; resemblance to the R3 feather mat needs user review |
| M05 | Real shoot/leaf tips in `side.png` | Uneven leafy silhouette visible; no painted circular fringe |
| M06 | Native material + directional lighting/focused shadows | Leaf normals produce shading variation; color/light remain less natural than reference photography |
| M07 | Source-space triangle anchors / woody frame bindings; all three complete-tree captures | Attached to actual existing support. Local tangent/cushion approximation does not certify every intersection or biological attachment |
| M08 | Original 3D coating field between detailed colonies | Still divergent: uniform/contour-like underlay remains. No baked foliage atlas or automatic distance representation implemented |

First attempt: 218 loose colonies, 2,180 shoots / 30,520 blades, 2,839,286 total
vertices. Actual native capture `shoot-only.png` showed dispersed miniature
branches on a smooth layer; M01/M02 failed the dense-cushion reading. Adding a cap
but keeping large sparse leaves still left bare cushions. The current concentrated
study reduces blade size and increases overlap; it uses 2,918,104 total vertices /
5,471,363 triangles, within the existing source envelope. The host and shader
underlay were not replaced to imitate the reference's rock/lichen background.

A native structural probe of the actual cap and first complete shoot has 146v /
260 faces, zero boundary/nonmanifold edges and eight intentional connected parts.
This is a scoped probe, not certification of all leaves or universal solid union.
The three full-tree captures supply the separate attachment/volume evidence.
Camera positions, current build, source settings and inspection values are in
`observations.json`. Full images and cropped reference details were revisited;
no photo metric scale, solved camera, pixel-aligned SSIM or fidelity percentage is
claimed. Native image inspection and user artistic acceptance are separate.
