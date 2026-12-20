# Species and individual generation

`botany::species` is the common native generator for tree and plant species. It
does not dispatch on species names. A `.ignis-species` profile contains organ
population rules, dimensions, branching, curvature, phyllotaxis, root rules,
development and presentation settings. It contains no authored axis paths.
Existing `.ignis-botany` files remain editable individual sources.

The contract is **profile + individual seed → complete potential organ graph**,
then **graph + age/history/edits → baked presentation**. Seeds change main trunks,
major branches, roots and fine organs. The profile specifies distributions and
relations rather than fixed skeleton coordinates. Changing age does not execute
the species generator or draw another random skeleton. Native chronological
expansion and emergence operate on the same organ identities; pruning, sculpture,
materials, anatomical transport, moss and mechanical authoring use the existing
toolchain. Preparation remains outside the renderer's per-frame work.

## Profile language

Rules have stable IDs and reference preceding parent rules. Each eligible parent
receives a seeded population within the configured count range. A rule specifies:

- Insertion interval, insertion jitter, angular step/jitter and inclination.
- Length and dimensional distributions; woody radius may follow the actual
  tapered parent radius, coupling parent and child proportions.
- Optional parent-radius eligibility intervals: thin adult terminals can stop
  emitting woody children while retaining leaf or petiole populations.
- Curvature, torsion and signed vertical tropism; positive bends upward and
  negative bends downward. These integrate curved axes in the plant's local
  upright coordinate system.
- Native axis/blade shape, material density and mechanical moduli.
- Birth delay after the parent and expansion duration, separate from dimensions.
- Independent length/width envelopes by insertion on the immediate parent, for
  compound leaflets and other nonuniform populations.

For tiered branches, `whorl` sets the number of siblings per tier.
With five siblings the spacing is 72°. A constant 137.5° step between
tiers is equivalent to a drift of −6.5° relative to the preceding tier,
which can create conspicuous diagonal rows.

Profile 2 allows two optional controls on whorled rules. Both default to
zero. `whorl_step_jitter` gives the full width in radians of the seeded
variation added to each step, shared by all siblings and accumulated
along the parent. `whorl_spread` staggers individual insertions within
a fraction of one tier interval, capped at `1 - insertion_jitter` to
keep adjacent tiers ordered. The existing `azimuth_jitter` still varies
individual headings. For example, set the step to half a sector
(`π / whorl`) and vary it by a full width of 0.6 sectors to alternate
which side of the previous branches the new tier occupies. This affects
generation only. Regenerate individuals to change existing geometry.

Whole-individual stature and diameter distributions produce correlated size
variation. Native radial/tap/fibrous roots are configured on generated stem
populations, with independent seed mixing. Structural cord-network settings
remain optional and reuse the generated root/trunk/branch architecture. Named
species, colors, presets and example rules are content, not Rust species switches.

Random draws are keyed by individual seed, semantic rule/parent/slot and channel.
Age, placement and mesh tessellation do not enter those keys. Rule order may be
changed if parent dependencies remain topological. The contract is reproducible
in the same numerical environment; this is not a cross-platform bitwise promise.

Lateral grafts reserve metric parent collar windows. Deterministic insertion
search stays inside the configured interval and retains counts and radii. An
incompatible population fails explicitly instead of silently thinning branches
or changing a continuous graft to overlapping shells. Terminal fork rules require
exactly two woody children at the end of a parent. Final native source and mesh
admission remain authoritative; these checks do not certify botanical realism or
absence of every possible global self-intersection.

Native preparation admits up to eight deterministic candidate layouts. The
decision is always evaluated at the species reference age, independently of the
requested snapshot age. The selected `layout_trial` is stored with the seed.
Changing age therefore cannot choose another skeleton. A successful mature bake
is reused for publication rather than meshed again; other requested ages bake the
accepted graph through the normal chronological path. An inadmissible young
snapshot is refused without silently substituting a different adult individual.

## Native operations

The existing Botany command exposes these operations to MCP and the editor:

```json
{"kind":"load_species","path":"examples/species/broadleaf.ignis-species","prefix":"oak_a","seed":41,"age_years":50,"position":[0,0,0]}
{"kind":"new_individual","source_prefix":"oak_a","prefix":"oak_b","seed":42,"age_years":50,"position":[20,0,0]}
{"kind":"describe_species","prefix":"oak_a"}
{"kind":"save_species","prefix":"oak_a","path":"assets/botany/broadleaf.ignis-species"}
{"kind":"set_age","prefix":"oak_a","age_years":15}
```

`generate_individual` accepts a complete inline `profile` with the same identity,
age and placement arguments. `preview:true` uses the existing transactional
preview/cancel path. New-individual operations require an unused prefix and
preserve existing plants. An individual's source embeds the profile and seed;
normal source/scene save/load and undo retain this provenance. Per-individual
manual edits are not silently promoted back into the species.

Vegetation exposes loading a species without an existing exemplar, extracting a
profile from a selected source, editing rule distributions, seed/age/placement,
previewing and generating. The complete JSON profile editor also exposes shape,
envelope, root and appearance parameters through the same typed validation.

## Existing sources and future presets

`describe_species` and `save_species` can extract a statistical starting profile
from any existing native source. Organs are classified by parent population,
axis/blade type, chronology role and connection. Counts, dimensions, proportions
and inclinations become ranges. Legacy paths are not retained. Root-system and
material settings carry over; individual scars, renewal history and sculpture do
not become species configuration. Extracted profiles need artistic review: one
authored specimen is not a calibrated description of an entire species, and some
combinations can exceed collar or mesh budgets until their rules are adjusted.

New procedural tree presets should ship a `.ignis-species` profile and use this
generator, rather than shipping fixed curves and calling a leaf-only seed change
a new individual. Loading an old authored exemplar remains a distinct operation;
existing catalog files are not silently regenerated or republished.

Examples in `examples/species/` demonstrate broadleaf branching, pinnate palm
fronds/leaflet envelopes, and an ancestral cord-network species. They are authored
profiles for reviewing this language, not scientific species calibrations.
`scripts/author_species_gallery.py` authors native galleries from one profile and
multiple seeds. It is an asset authoring workflow, not an automated test runner.

## Compatibility and scope

Species provenance was introduced in Recipe30 / Scene134 / replay144;
Source9 remains unchanged. Legacy recipes with no individual field retain their
data and authoring paths. The renderer sees prepared geometry/materials as before.
No automated test or harness is introduced. Release compilation, direct native
authoring, captured appearance and human acceptance are separate gates.

This increment supplies generative morphology and the existing chronological
snapshot path. Periodic reproductive simulation and autonomous gameplay growth
remain the separate living-plant system, with its current adoption restrictions;
they are not newly generalized to every arbitrary species rule graph here.

## Current native authoring evidence

Release compilation and release Clippy (library and `ignis` binary) completed;
Clippy reports five existing suggestions outside the new species implementation.
No automated test suite was run or expanded.

The first native gallery revision produced these examples (the saved white
ancestral baseline predates the branch correction below):

| Profile | Seeds | Organs per individual | Triangles per individual |
| --- | --- | --- | --- |
| Broadleaf | 41 / 42 / 43 | 2,487 / 2,514 / 2,450 | 168,484 / 169,976 / 166,500 |
| Pinnate palm | 41 / 42 / 43 | 1,335 / 1,241 / 453 | 77,740 / 72,436 / 26,468 |
| Ancestral cables | 41 / 42 | 20,090 / 17,600 | 4,282,842 / 4,086,969 |

Current sources, scenes and captures are under `artifacts/species/` in the
corresponding profile directories. The ancestral examples retain the existing
cord-network, bark and moss presentation settings, while their source paths and
branch populations come from the species rules. These captures demonstrate
independent generated morphology; they do not certify a final artistic match or
runtime frame rate.

In direct native use, broadleaf seed 41 at age 50, a newly generated copy of seed
41 at another position, and the same source after `set_age` to 20 had identical
serialized source-graph SHA-256:
`0c1ed678187a8dab8a1c9b749f0adf57b3b8d0d0f47d029ffcadedfc9132ff68`.
Seeds 42 and 43 had different source graphs. Scene loading and native source saves
were used for this inspection, without modifying the original gallery. Profiles
were also extracted from the four legacy exemplars (palm, plane, eucalyptus and
fig) without changing their source files; the extracted palm generated individuals
with seeds 7 and 8 through the same common generator.

The ancestral gallery was subsequently regenerated at approximately twice its
previous above-ground height: seed 41 from 26.35 m to 52.07 m, and seed 42 from
20.31 m to 41.16 m. The profile uses scale 2 with crown-width/radius/leaf-width
compensation at 0.5, retaining horizontal proportions. Its cord-network split
limit is one event per route: the longer axial envelope would otherwise admit
additional split windows and reject the original layouts. Both seeds now retain
trial 0 and their original source graphs, rather than accepting replacement
layouts. The same native authoring path rebuilds the surface, moss and foliage.


## Wider crown and colored individuals

`ancestral-wide-crown.ignis-species` keeps the ancestral family and height
settings, lengthens the primary/secondary branch populations and opens the
primary inclinations. It is an editable wide-crown profile, not a claim that every
seed enforces a measured 1:1 root/crown-width constraint.

`ancestral-palettes.json` supplies three new seeds and leaf appearances: blue with
lilac (43), wine (44), and pink (45). Leaf palettes are independent of the bark and
moss, and are embedded in each generated individual's profile. Their color noise
uses one octave, no bump and no extra geometry; this legacy color pattern is
sampled in the material shader and is not a newly baked texture atlas.

The gallery author supports `--palette`, `--keep-scene` and `--row-z`. This command
preserves the two earlier individuals and adds a second row of three new trees:

```sh
python3 scripts/author_species_gallery.py --profile examples/species/ancestral-wide-crown.ignis-species --palette examples/species/ancestral-palettes.json --keep-scene artifacts/species/ancestral/current.scene.json --age 180 --spacing 115 --row-z 160 --output artifacts/species/ancestral-colors --branches-of pink_45 --open
```

The first corrected scaffold sources contained 14,801 / 11,203 / 9,893 organs,
with 4,782,022 / 4,031,319 / 2,874,959 triangles. The subsequent canopy revision
below replaces those colored outputs in `artifacts/species/ancestral-colors/`.
These are high-detail authoring assets, not a frame-rate claim.
The scene opens with native mouse/WASD inspection flight.


## Persistent branch curves and recursive scaffold forks

Species profile 2 adds an optional `rest_curve` to any organ population. Its
`field` reuses the native material-frame deformation controls: signed base/tip
curvature in radians/metre, twist, sag, tropism, irregularity and frequency. A
`strength` range supplies deterministic per-organ variation. The field is
integrated in the source construction step, resampled into the existing maximum
of 33 control points, and only then used to place descendants. It is not vertex
noise applied to a finished mesh and adds no renderer-time growth evaluation.

```json
"rest_curve": {
  "field": {
    "base": [0.015, 0.10], "tip": [-0.025, 0.07],
    "twist": 0.008, "sag": 0, "tropism": 0.02,
    "irregularity": 0.012, "frequency": 1.1
  },
  "strength": {"min": 0.8, "max": 1.2},
  "mirror_binormal": true
}
```

This addresses the cancellation in the original short-period oscillatory
curvature, which could leave a long axis visually almost straight. Profile 1
remains readable, and absence of `rest_curve` preserves its source construction
path. New curve controls require profile 2. Source9 remains unchanged. Curvature profiles have their own version gate;
the analytic-crown setting below requires Recipe31 / Scene135 / replay145.
The editor's complete species JSON configuration exposes the field.

Both ancestral example profiles divide the scaffold into curved primary
arms and four successive populations of real paired
terminal forks, with foliage on both inner axes and terminal twigs. Main arms
retain substantial thickness at their fork rather than continuing as a long
cone. The source retains parent-coupled radii through the branch hierarchy. Root/stem
cords retain the network field; the crown uses the analytic mode below. Axis sampling is 24; persistent curves
use seed-specific strength and low-frequency irregularity.

The blue/lilac, wine and pink individuals are regenerated with seeds 43–45 and
the same leaf palettes. The two earlier white trees remain an untouched saved
baseline. Shape admission, compilation and captures do not substitute for human
acceptance of the branch silhouette.


Profile 2 also supports `upright_inclination_radians`: a seeded distribution of
initial angles around the plant's upright axis. Parent-relative orientation
continues to determine horizontal heading. With this guide present, the initial
material normal points toward upright, giving persistent normal/binormal fields
a stable vertical/sideways meaning. The ancestral framework uses predominantly lateral initial directions and
gentle curvature, with broader directional distributions on its finer shoots. This is an authored growth-direction control, not a
terrain collision or global obstacle-avoidance guarantee. `mirror_binormal`
varies bend/twist handedness per organ, avoiding a mandatory common spiral.

Blue and lilac are now mixed into one blue-violet base color; all three palettes
use only a gentle neutral brightness noise (0.9–1.08), with no two-hue patches.
`--branches-of pink_45` additionally captures a second view with foliage omitted
through the native leaf-density setting. Its temporary source is deleted and
the saved scene/individuals retain their full foliage.


### Resolution-safe analytic crown

`settings.cable_network.analytic_crown: true` keeps the interwoven volumetric
root/stem network and its primary-arm outlet stubs, while crown axes use native
curve lofts and shared-boundary fork junctions. Uniform voxel extraction could
otherwise turn sub-cell twigs into disconnected fragments. Raising global voxel
resolution for every tiny twig would also spend the lattice budget on the entire
trunk/root volume. The new mode keeps fine crown geometry independent of that
grid. Parent/child collars inside the crown share their boundary vertices; crown
outlets enter the existing stem cord volume. This hybrid interface is overlapping
geometry at the stem outlet, not a general watertight CSG union.

The setting defaults to false and is omitted from old network serialization,
preserving legacy field-address hashes and extraction behavior. It requires
Recipe31 and Scene135; current replay is145. Existing sources/scenes remain
readable. A profile-2 `azimuth_phase` range controls fork planes; the ancestral
forks use phases around pi/2, avoiding near-parallel children when upright
inclination is also specified. No straight twig is replaced by a missing voxel
fragment in this mode. Native source admission and collar failures remain
explicit instead of silently replacing fork junctions with glued shells.


The initial analytic-crown gallery had 180 / 135 / 120 native continuous crown
junctions for seeds 43 / 44 / 45. Both the full-color gallery and the bare second
view (`branches.png`) were inspected; intermediate all-volume crowns showed
fragmentation and were replaced. A direct native load/rebake of the earlier
white seed-41 source retained its 20,090 organs, 2,301,847 vertices, 4,282,842
triangles and bounds. This is one legacy-source compatibility observation, not
pixel equality or a general performance certification. Release compilation and
Clippy completed with the five existing suggestions; no automated tests or
verification harnesses were introduced.


## Dense, layered ancestral canopy

The screenshot-driven revision is documented in [botany-crown-density.md](botany-crown-density.md).
Both ancestral profiles retain the common generator and seeded organ identities,
but revise major-arm spread/curvature and subordinate branch lengths. Additional
`lateral_secondary` and `lateral_shoot` graft populations support foliage along
the middle of the crown as well as terminal forks. Wider rounded leaves use four
longitudinal samples and two columns; the source retains native fold/cup and leaf
shape controls. This reallocates the existing mesh budget toward real leaf organs
without increasing engine quotas or substituting opaque canopy shells.

Graft reservation now also applies to the analytic portion of hybrid cable
species. The field-covered stem keeps its existing route; subsequent analytic
axes reserve physical collar spans at their incoming junctions, other grafts and
terminal forks. Their conservative conversion accounts for anisotropic crown
scale. Counts and radii are not silently reduced when collars cannot fit.

`author_species_gallery.py --isolated-prefix wine_44 --inspection-views
examples/species/ancestral-crown-views.json` additionally captures four recorded
views and a separately labeled neutral-leaf diagnostic. Temporary removal of
background individuals, neutral tint and the inspection plane affect only the
inspection session after the full gallery has been saved. The stored individuals
and five-tree scene retain their palettes and complete geometry.

The retained canopy revision produces 31,224 / 25,427 / 22,698 organs and
4,186,388 / 4,193,593 / 3,103,984 triangles for seeds 43 / 44 / 45.
Wine foliage increased from 10,839 to 24,775 blades. Native isolated multi-view
review shows denser foliage but still more ascending scaffold and larger gaps
than the supplied original. This remains an artistic mismatch; see the item-by-item
review and image-comparison limitations in the linked canopy document.


A following user correction extends the ancestral primary/framework reach and
raises blade population ranges 40%, while restoring broad moss patches from the
approved companion recipe. Current colored sources contain 43,398 / 35,337 /
31,533 organs and 2,663,957 / 2,288,870 / 1,952,525 triangles. Fewer fragmented
coating boundaries offset the additional foliage geometry in these examples;
this is not a universal complexity or FPS guarantee. Moss now uses 2.4 m patch
scale, fragmentation 0.45, 3.5 cm thickness, 8.75 cm rounded transition width,
30% coverage and 40% intrinsic edge tint. These are settings of the ancestral
profiles, not changed global defaults for every plant species. Captures include
`wine-moss.png` and isolated full-crown views. See the canopy document for the
retained native counts and remaining artistic differences.


The following density revision adds native paired forks to twig and both lateral
shoot populations. Current leafy support-axis counts are 1,716 / 1,404 / 1,248
for seeds 43 / 44 / 45, exactly 2.6x their preceding counts; blades are 78,378 /
64,359 / 57,238. The resulting 80,212 / 65,875 / 58,595 organs are admitted
under a 131,072-organ / 192 MiB source envelope. Mesh budgets remain 3M vertices
and 6M triangles. Existing smaller sources keep their data/layout; old binaries
can refuse new larger sources under their old resource limits. Per-parent
statistical extraction and primary-site chronology retain checked u16 limits
instead of truncating large populations. No source-format field/version or
replay/network/dynamics budget is changed. Moss and major-arm settings remain
those of the broad-canopy revision. Native front/side and bare-scaffold views
were inspected; counts/build validity are separate from artistic acceptance.
