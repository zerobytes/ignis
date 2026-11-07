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

Recipe30 / Scene134 / replay144 admit the optional individual provenance;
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

Direct native gallery authoring produced these current examples:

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
python3 scripts/author_species_gallery.py --profile examples/species/ancestral-wide-crown.ignis-species --palette examples/species/ancestral-palettes.json --keep-scene artifacts/species/ancestral/current.scene.json --age 180 --spacing 115 --row-z 160 --output artifacts/species/ancestral-colors --open
```

The current sources, scene and native capture are in
`artifacts/species/ancestral-colors/`. New-individual organ counts are
19,983 / 14,510 / 13,966, with 5,083,488 / 4,239,558 / 3,359,808 triangles,
respectively. These are high-detail authoring assets, not a frame-rate claim.
The scene opens with native mouse/WASD inspection flight.
