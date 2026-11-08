# Canadian conical conifers

## Reference and construction inventory — before geometry

User: a beautiful classic cone-shaped Canadian-style pine. The working visual
reference is the Ontario Ministry of Natural Resources white-spruce photograph:
https://www.ontario.ca/files/2025-04/mnr-srb-whitespruce-tree-inatnocreditrequired-860x1200-2025-04-28.jpg
Species context: https://www.ontario.ca/page/white-spruce (page fetch denied403;
photograph successfully retrieved and directly opened). This is an original
conifer interpretation, not reference mesh/image sampling or a calibrated species.

Whole image861×1200 inspected, then real crops at original pixels: leader/upper
(280,35,330,370) and lower tiers(90,640,570,480), under
artifacts/canadian-conifers/references/. Upper crown shows open branching around
a single pointed leader; bottom shows denser irregular layered lateral sprays,
small sky gaps and occasional branch exposure. Revisiting the whole image
confirms a cone envelope with ragged edges, not a perfect solid triangle.
No cone count or exact needle geometry can be resolved at this distance. Ground,
background deciduous trees and a small foreground seedling are excluded.

| ID | Evidence/status | Construction and visual criterion |
|---|---|---|
| C1 | User cone; observed tall triangular crown | One trunk/leader, decreasing radial envelope, pointed top; front and side |
| C2 | Upper crop: staggered sideways branches, upward tips | Layered real axes with independent heights, rotations, reach and mild sag/upturn |
| C3 | Lower crop: dense green branch sprays with tiny gaps | Lateral twig hierarchy and many narrow folded needle blades, not green opaque cones |
| C4 | Both crops: uneven edges and overlapping tiers | Seeded per-branch variation, asymmetry and gaps; avoid identical stacked discs |
| C5 | Whole: short exposed gray-brown lower trunk | Tapered slightly irregular trunk, low canopy and rough brown-gray procedural bark |
| C6 | Lower: green shaded interiors / lighter ends | Deep green base, brighter fresh tips, native directional shadows/environment |
| C7 | User varieties/history requirement | Three seeds/proportions: classic, slender, broad; native living growth and optional LODs |
| C8 | Hidden/backside unknown | Radial 3D construction is an authored hypothesis; inspect auxiliary views |

Metres, age and back-side branching are authored. Needle blades represent reduced
foliar detail rather than a biological count of every real needle. Seasonal
broadleaf flowers/red fruit must not appear on these conifers: the existing generic
reproduction calendar is configured with zero display durations; botanical cone
morphology is outside this asset increment. No engine/renderer changes, arbitrary
new quotas, new automated tests or regression harnesses.

Static cost review: deterministic graph generation runs in authoring; native
compiler owns mesh creation, materials, growth and LODs. Share fixed material maps;
no procedural Python or per-needle runtime evaluator is required by the game.
Retain normal admission guards; no triangle count implies FPS or mass-forest cost.

## First native review and correction

The initial front/side captures were directly opened: C1 has a pointed leader but
C3/C4 fail the desired dense silhouette. Thin blades vanish at tree scale and
nearly horizontal sprays leave exposed, widely spaced tiers. Before extending to
three variants, increase blade width/length as a reduced needle-cluster
representation, add vertical twig variation and stagger secondary arm heights.
This is authored foliar representation, not literal2cm needle scale. Preserve
native junction admission; initial30/18 thick-stem recipes were refused because
parent collar windows overlapped. A slimmer0.10m radius stem with18 structural
sites was admitted; each carries four additional secondary arms. No guards changed.

The second capture is fuller but still leaves large axial gaps, especially in
the upper half. Increase independent branch levels18→30 and reduced needle-cluster
coverage. Dense primary attachments use the native separate closed sheath
connection (mechanical parentage retained), rather than requesting overlapping
continuous collars. This asset does not claim a unified watertight wood union.
This is an explicit representation choice, not a change to kernel guards.

## Delivered local sources and native review

Configuration: examples/canadian-conifers.recipe.json. Authoring tool:
scripts/canadian_conifers.py; native staging tool: scripts/demo_canadian_conifers.py.
Full editable living sources are stored losslessly as .ignis-botany.gz in
assets/botany/canadian-conifers. `--restore` decodes the native working JSON and
checks its source-manifest digest. All three were restored successfully. Sources
are curves/organ graphs and grammar9 living data, not triangle snapshots. Native
format follows the current editor; the inspected executable schema/build was
e1982eba6d5c681b and supports this increment without Rust changes. Raw JSON files
are scoped ignored working copies (about127MiB each); archives are about29MiB each.
Fixed native materials retain editable generating recipes. Generated LOD caches
and scene meshes are regenerable artifacts, not duplicated into source control.

| Variant | Authored height / main reach | Full triangles | LOD1 / LOD2 / LOD3 triangles |
|---|---|---|---|
| canadian_spruce_0 | 8.8m / 2.45m | 7,304,371 | 569,185 / 27,939 / 4,951 |
| canadian_spruce_1 | 10.0m / 2.1m | 7,304,371 | 532,391 / 20,485 / 3,517 |
| canadian_spruce_2 | 8.1m / 2.8m | 7,304,371 | 604,655 / 35,785 / 7,287 |

Each has108,391 native organs:2,551 woody axes and105,840 reduced needle-cluster
blades. The full representation is deliberately detailed; triangle reduction is
not a measured frame-rate gain. Distance tiers are author-adjustable; cached
levels approximate the canopy envelope, not exact needle silhouettes.

C1/C2/C4: final front/side images of all three sources were directly opened.
The crown has a pointed leader, a fuller lower cone, overlapping sprays, variable
reach/phase and real radial depth. The upper crown retains visible tier gaps and
a noticeable spiral rhythm; it is not an exact reconstruction of the photograph.
C3/C5/C6: reduced needle-cluster geometry remains visible in the full renders;
procedural green/brown materials, natural surface variation and native shadows
are present. The lower trunk is largely obscured by foliage. Needle-cluster size
is intentionally exaggerated relative to real needles; no botanical calibration
or hidden-backside fidelity is claimed. The slender side camera was moved back
when direct review found the tip clipped; the complete tree was then recaptured.

C7: all three use the existing native authored growth grammar at day14,600
(40 authorial years), with zero-duration generic reproductive display. LODs were
compiled and saved. C8: the native three-tree overview uses derived LOD1 geometry
and is labeled `overview-lod1-hero`; it is a visual staging scene, not three living
sources. Its faceted clusters are visibly coarser than the full mesh and should
not be presented as the full-detail result. The hero `canadian_spruce_0-hero.png`
is the full native representation. Native single-tree scenes retain the actual
living source. These are distinct outputs with explicit purposes.

Latest native captures/scenes are in artifacts/canadian-conifers. The current
comparison paths overwrite earlier candidates; failed-shape history is recorded
above. No reference photo/crop is shipped as generated asset content. No new
engine code, tests, test cases, automated harnesses or regression suites; direct
MCP authoring, native admission and visual review only. Parallel Horizon changes
were preserved, the release executable was not rebuilt/replaced, and no app/window
was launched or closed. Local delivery; no public publication or human artistic
acceptance is inferred.
