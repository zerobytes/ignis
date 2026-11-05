# Cuihua reference inventory, before construction

Sources read05/11/2026: official Hoyoverse2021 wood guide
https://genshin.hoyoverse.com/ru/news/detail/12363 (image2021042716225173202.jpg,
1087×2939) and HoYoLAB KC23 screenshot https://www.hoyolab.com/article/7149064
(1920×1080). Local analysis-only images/crops: artifacts/cuihua/references.
These reference pixels are not redistributed in asset packages.

Whole-image reading: the official second tree is a broad, rounded green crown
with overlapping irregular lobes, a short bare dark stem and a visible upward
fork. The close view shows broad pointed leaves, thin twigs, brown longitudinal
bark streaks, olive shading near the base and hanging orange fruit. Background
terrain, other tree species, grass, player and HUD are context, excluded by the
asset-only request. The wood-item icon is not a trunk cross-section measurement.

Crops actually opened (original pixel coordinates, x/y/width/height): C1 official
(180,600,420,250) shows the whole rounded crown and short curved base; C2 close
(1000,0,330,470) shows a drooping fruit with a narrow neck, lobed broad bottom and
small terminal nub; C3 close(985,90,235,630) shows branching longitudinal brown
streaks, not transverse birch scars; C4 close(480,0,420,300) shows pointed broad
leaves facing different directions with irregular sky holes. Revisiting both
full images confirms a broad crown rather than a conifer-like cone. Hidden
branch counts, backside/root system and metric dimensions remain unknown.

## Consolidated construction list

All items are not built / not inspected at this pre-construction checkpoint.

| ID | Build / relationships | Evidence and status | Direct inspection criterion |
|---|---|---|---|
| CUI1 | Short tapering, slightly curved woody stem carrying the crown | C1/C3 observed axis; rear section hypothesis | Supported stem, visible below canopy; no birch stripes |
| CUI2 | Staggered ascending primary limbs and real forked twigs | C1 fork/C4 twigs observed; complete graph hypothesis | Connected multilevel structure in neutral front/side views |
| CUI3 | Broad rounded crown made of overlapping lobes, irregular edges and small gaps | C1 observed | Width comparable to crown height, no pointed spire or smooth solid shell |
| CUI4 | Broad pointed green blades in varied rolls, orientations and sizes | C4 observed family, count unknown | Leaf close view and volumetric distribution around twigs |
| CUI5 | Brown/olive bark with long irregular darker streaks | C3 observed appearance | Longitudinal pattern, rough nonmetal surface, no extracted texture |
| CUI6 | Few hanging fruits supported by branches | C1/C2 observed; three productive sites authored from user/game context | Visible fruit below foliage and attached to supporting limbs |
| CUI7 | Fruit gradient and stem/lobes/nub | C2 observed | Current native ellipsoid approximates body; exact Sunsettia lobes/neck/nub remain a declared limitation |
| CUI8 | Three different crowns: rounded, upright, broad leaning | User minimum3; unobserved alternatives authored | Different seeds/curves/proportions, not tint-only copies |
| CUI9 | Living growth, stable IDs and periodic fruit cohorts | User continuation requirement, not inferred from screenshot | Native grammar9 sources with schedule and original graph |

The current engine exposes closed botanical axes/blades, native material recipes,
grammar9 authored growth, and generic closed fruit cohorts. No new engine
operator or renderer feature is required for this asset increment. Exact fruit
sculpture, game shading and botanical calibration are not claimed. No automated
verification harness will be added or run; inspect native renders and use the
product's existing admission guards.

## Construction review

Native front/side images were opened for all variants. First-pass CUI3 had
isolated crown packets and long exposed primary segments. Reducing primary
reach to0.6 of its profile and adding three interior shoots connected the masses.
Dense grafts were resolved by6primaries, smaller radii and shifted interior
insertions, keeping the kernel's guards. The final crown remains more lobed/open
than C1 and individual leaves are coarser; no numerical similarity is asserted.
CUI1/2/4/5/6/8/9 are constructed and directly inspected. CUI7 is partial: the
released red apple-like fruit uses generic geometry, not the exact orange
Sunsettia neck/lobes/nub. Rear geometry and metric scale remain hypotheses.
