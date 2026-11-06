# Source-owned moss colonies

The reference analysis and construction inventory are in `botany-moss-reference.md`.
The prior pigment ellipsoids did not reproduce the user's R2/R3 moss: those images
show dense shoots, overlapping pointed leaves, varying cushion volumes and fuzzy
margins. `Moss.tufts` adds optional real rest-shape geometry to the existing source
coating. It is not a neural texture-painting backend or a replacement of the tree.

## Authoring contract

`tufts` is optional. Its fields are density per square metre, shoot height, radial
spread, leaf length/width, shoots per colony, leaf pairs per shoot, pendant bias,
compact-cushion height fraction, and an optional source-local sphere `[x,y,z,radius]`. None requests the whole woody
surface. The sphere restricts anchors; leaf tips may extend outside it. It is an
authored region, not automatic camera LOD or streaming. A dense full-tree request
can exceed the existing combined 3M vertex / 6M triangle botanical envelope and is
refused atomically. The generator does not silently thin a requested population.

The same `set_moss` operation and Vegetation surface preview/apply/cancel controls
carry the configuration. The UI's geometry subsection exposes all these controls.
The default detail sphere is a starting authoring value, not a restriction on where
moss may grow. Density and dimensions are subject to finite-coordinate/precision
and resource admission, not a fixed artistic upper count of tufts.

### Whole-tree controls

In Vegetation → Living surface → Procedural moss, **Tufos na árvore inteira ·
início esparso** selects a reusable whole-tree starting profile. It changes only
the tuft configuration, preserving the authored patch mask and colors. The
positive **Distribuir por toda a árvore** checkbox switches between the whole
woody surface (`region: null`) and a local anchor sphere. This includes roots,
trunk and branches, not the tree's foliage blades. **Somente camada de superfície**
removes the additional tuft geometry while retaining the moss material/coating.
Use the existing Preview / Apply surface actions to generate the draft.

`examples/ancestral-moss-global.surface.json` starts at .2 candidate colonies per
square metre, two shoots and three leaf pairs per colony, with a .65 compact
cushion. It is deliberately sparse geometry distributed across the tree; it
does not reproduce the dense hero study everywhere. Every admitted colony costs
194 vertices / 328 triangles. The UI reports this exact per-colony cost and the
cost of 1,000 colonies using the same calculation as native mesh admission.
It does not present those 1,000 colonies as a prediction of actual population.

Coverage, patch size, fragmentation and seed control the noise mask. Geometric
density, shoots and leaf pairs independently control additional mesh cost. With
the same seed, increasing coverage expands the same mask; zero removes moss and
one covers all wood. Intermediate coverage is a density setting, not an exact
percentage of measured surface area. Tuft admission uses the mask cubed and is
therefore sparser at patch edges. Changing the seed creates another distribution.
These are deterministic source-local 3D patches, not UV tiles or a texture painted
onto one fixed mesh.

Surface-only mode adds no vertices or triangles, but shading and generation still
have a cost. Actual tufts add geometry; the existing whole-plant resource guard
refuses excessive requests. Neither the sparse preset nor those guards establish
runtime FPS. No automatic moss atlas, colony instancing or distance LOD is added
by these controls. Large-area dense hero detail still needs a cheaper visual
representation before population-scale use.

Native whole-tree authoring with that profile and coverage overridden to one
produced 1,345 colonies: 260,930 extra vertices / 441,160 extra triangles. The
complete tree contains 2,890,936 vertices / 5,504,331 triangles and the same 49,354
source organs. Release `e277e71f6cf2aa24` published the source in 34.37 s, saved
the scene/source/material and captured base, overview, knot and trunk views in
`artifacts/moss-global/`. Generation time is not runtime frame timing. The whole
wood surface becomes green at full coverage; the small, sparse colonies do not
read as the dense reference carpet in an overview. This is functional acceptance
of global distribution/resource accounting, not final visual or FPS acceptance.
The saved source contains coverage one; the reusable example keeps .45 as its
starting patch setting. No new automated tests or verification scripts were added.

## Construction

Surface anchors are sampled by triangle area with seeded stochastic rounding and
uniform barycentric positions. Independent random streams control rounding and
site placement. Growth probability follows the existing moss mask cubed, producing
a sparser fringe as the underlying coverage fades. Surface normals come from the
analytic wood skin where available, otherwise the original triangle winding.
Duplicate source-face identities are skipped, conflicting hashes refused.

A positive `cushion_fraction` builds a closed, irregular ellipsoidal cap under
the shoots (24 radial samples, four profile rings). At one it is a cushion only;
at zero it preserves the loose-shoot construction. Roots of short shoots follow
the cushion surface and its approximate outward normal. Each cushion distributes
curved shoots across its footprint; central shoots tend
to be taller, with variation in height, phase and inclination. A shoot carries
alternating radial pairs of narrow pointed blades, with a larger middle profile
and smaller ends. Each blade is a thin closed folded diamond, and each short stem
is capped. These are distinct leaves attached to a stem, not a claim of universal
solid union. Leaves and stems intentionally intersect at their attachment.

Vertices retain supporting organ/frame bindings and deterministic material-point
keys derived from supporting face identities, site, a layout signature and
generated vertex ordinal. Layout changes invalidate sculpted detail sites rather
than aliasing body vertices to old shoot vertices.
Ordinary source regeneration rebuilds the colonies. It preserves supported manual
keys or refuses lost edited sites using the existing source policy. New detail is
owned by the wood mesh and its material/instance. There is no additional draw call
or native vertex stream, but there are additional real vertices and triangles.

Geometry is generated after the base coating offset; material coordinates retain
the corresponding uncoated rest position plus local shoot/leaf offset. The base
moss field therefore follows the actual generated foliage. Its projected microleaf
pigment can be disabled independently (the dense reference example disables it).
Actual leaf normals, direct light and focused shadows provide detail/occlusion.
The coating-offset inspection is not a measurement of shoot height. Sampled mesh
area includes the additional generated surfaces when colonies are present.

## Persistence and scope

Tuft geometry requires Recipe25 / Scene129 / replay139. Source remains9. Prior
recipes omit this field and keep the previous geometry path. GPU moss metadata
stays at 80 bytes; the colony configuration is source/CPU geometry state, not new
per-fragment scatter. Changes to colony settings rebuild geometry; pure pigment
changes keep the existing appearance-only path.

Colonies are authored surface detail attached to woody organ frames. They are not
new independently growing botanical organs. Added moss biomass, independent stem
physics, colonization histories and climate/moisture placement are not modelled.
No population-scale performance, gameplay growth timing or automatic level of
detail is certified. In the full-tree example the material remains global while
high-density colony geometry is confined to the stated hero-detail sphere.

The implementation adds no automated tests, harnesses or verification scripts.
Direct native source authoring, compiler/static analysis, geometry inspection and
actual captures are recorded separately from user artistic acceptance. Diagnostic
isolation of a colony cannot replace checking attachment on the complete tree.

## Current native study

The global material remains on the full tree. A narrowly selected source-space
anchor produces one high-detail cushion: 6,000 short shoots and 36,000 generated
leaves. Leaf length/width are authored at 0.65/0.22 mm, cushion envelope 9 mm,
spread 13 mm, compact fraction .92. The tiny anchor sphere chooses an existing
seeded site; it does not clip the 3D cushion to that radius. Reusing the source and
seed repeats placement. This is a hero detail study, not a full-tree population
at this density. Multiple less-dense colonies and long pendant shoots use the same
parameters; `ancestral-moss-feather.surface.json` is the pendant variant.

Native release `58a4c2f1c2db24af`: full tree 2,918,104 vertices / 5,471,363 triangles,
49,354 logical source organs. Added detail is 288,098 vertices / 408,192 triangles;
the source botanical graph is unchanged. Cold source-preserving generation took
66.09 s; this is not frame timing. Color/roughness refinement returned
`geometry_rebuilt:false`. Save/reopen retained the source settings and coating
inspection. The scene is saved with the study close camera and focused native
shadow volume; the source still contains the complete tree.

A direct native topology inspection of the actual generated cushion plus its
first complete shoot reported 146 vertices / 260 faces / 390 edges, zero boundary
edges, zero nonmanifold edges and zero isolated vertices. Eight index-connected
components are intentional: one cushion, one stem and six thin closed blades.
This small inspection does not certify all generated components, global
self-intersection, union, biomass or physics. Front/oblique/side native captures
show the complete generated cushion attached to the full tree.

Release build and Clippy completed; the same five unrelated style warnings remain.
No new automated tests or harnesses were created. Visual differences remain:
lighting/color and the uniform underlay are less natural than R2/R3, while the
long feather profile is a separate approximation. There is no baked moss atlas,
automatic near/far detail representation or broad-area performance acceptance.

The pendant variant was also generated in native preview on the same complete
tree: 250 long bent shoots and 5,000 generated leaves at one selected site,
with 33,098 added vertices. `feather-front.png` / `feather-side.png` show the looser
profile. The preview was cancelled; the saved current scene remains the dense
cushion. Its reusable source was written from the validated preview inputs.
The profile does not yet reproduce R3's broad continuous carpet.
