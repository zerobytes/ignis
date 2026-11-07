# Moss material swatch

**Accepted default — 7 November 2026.** The user approved the darker material
applied to the complete trees (implementation `bed0fec`). It is the official
`Musgo florestal` preset and the material used by the ancestral species profiles.
The current world-moss gallery and its owning botanical source were saved with
the replacement; both prepared coatings retained their geometry and passed native
world readiness. Artistic acceptance for this material is complete. Earlier
candidate observations below record the development history and their former
pending states; they do not supersede this acceptance. No new performance or
photographic-equivalence claim is implied.

The independent coating keeps its approved geometric cushions. Its material is
now authored at three scales: broad olive/dark-green variation, centimetre shoot
clusters and smaller overlapping fibres. Curved shoots have independently varied
leaf placement, direction, width and length. The image-field leaf cross-section
is rounded instead of a uniformly raised stamp. No shoot is added to the mesh.

The CPU baker and runtime WGSL implement the same revised `moss` field. Newly
generated material recipes use this field; previously saved fixed maps retain
their sampled appearance. Regenerating an older procedural recipe can change its
texture because the field itself has improved. Botanical root, trunk, branch,
coating-mask and cushion generation are unchanged.

The `Moss` material preset is the starting point for newly authored coatings.
Existing explicit species/material recipes are not silently replaced. The
editable triplanar candidate is `assets/materials/moss/forest.recipe.json`.
The material remains independent of the bark and can be baked through the
ordinary material library API.

## Native authoring

```
python3 scripts/author_moss_material.py
```

`--recipe PATH` accepts a modified recipe without another engine rebuild.
`--baseline-material PATH` accepts an existing baked baseline, including its
original sampled moss field. Without that file the before view instead bakes the
old species recipe with the current generator, which is a recipe comparison and
not a historical-render oracle.

The script authors a curved substrate, applies fixed 1024 maps, captures close
and medium views with identical geometry/cameras/light, and saves the current
native material and scene under `artifacts/moss-material/`. `authoring.json`
records the actual recipe, build, camera, light and map sizes. This is a visual
asset-authoring workflow, not an automated test or acceptance harness.

The material carries linear color, roughness, height and occlusion in the
existing fixed-map format. Shading derives the normal response from that height;
this increment does not add separate imported normal-map files. The added
procedural detail is evaluated during baking when fixed execution is selected.
Runtime procedural execution is still available and is more expensive than
sampling the baked maps; no runtime FPS improvement is claimed here.

The close view is approximately 0.67 m from the substrate target and the medium
view approximately 2.81 m. The swatch isolates material appearance; it does not
replace a full-tree visual review or establish equivalence to the scanned
reference.

## Current candidate observations

The native release build and captures completed. Both compared materials use
fixed 1024 maps with 67,108,848 bytes of CPU samples, including mips; this is not
a GPU-memory or FPS measurement. The substrate has 9,409 vertices and 18,432
triangles in both views. The forest recipe layers five shoot frequencies with
broad color variation and a fine noise underlayer. Its bump scale is 4 mm;
this is independent of the approved 10 cm geometric cushions on the trees.

Visual review: the candidate has broader dark/light variation and discernible
shoot structure instead of uniform fine speckles. It still looks more stylized
and smoother than the scanned reference. Full-tree application and artistic
acceptance remain pending. The original five-tree scene was not overwritten.

A long cold Metal pipeline compilation was observed while expanding the runtime
field. Seeded variable shoot/leaf counts reduced constant nested-loop expansion,
but the revised shader still took a noticeable first preparation period. Later
captures reused the pipeline cache. This is an outstanding startup-cost concern,
not evidence that fixed-map frame rendering became slower or faster. The native
material authoring command uses fixed execution for the delivered candidate.

### Leaflet-depth adjustment

The current swatch raises the height carrier from 0.85 to 4 mm. The normalized
shoot peak is 0.92, broad background 0.18 and dark-pocket floor 0.08, giving the
leaflets more separation from their substrate. Color, texture frequencies,
roughness, camera/light and substrate geometry are unchanged in this adjustment.
The before captures use the previous fixed forest material, saved over the
stable baseline path before authoring the replacement. Native captures completed
with fixed 1024 maps. This is stronger bump-normal shading, not geometric leaflet
displacement or parallax occlusion; the geometric moss cushions remain separate.


### Dark cavities and dense tips (7 November 2026)

The photographic reference shows a dense yellow-green carpet with very dark
recesses between fine shoots. The earlier forest swatch still looked uniformly
olive even with 4 mm bump. The current editable forest recipe therefore carries
that separation in its base color as well as its height and indirect occlusion:
near-black green substrate, olive/yellow-green tips and seven overlapping shoot
frequencies (5, 8, 11, 15, 19, 23, 31) in a 24 cm tile. The smaller tile gives
individual leaflets more texels in the existing 1024 map. Stochastic blending
uses power 8 to reduce washing out of tips at tile overlaps. These controls
remain ordinary editable recipe fields; the preset and existing tree sources
are not silently replaced.

The base linear RGB is (0.0015, 0.004, 0.0004), with height 0.04 and indirect
occlusion 0.2; shoot targets have height 0.95 and occlusion 1. All layers use
roughness 0.97 or higher and no emission. The bump carrier remains 4 mm. Dark
pigment is deliberately used to suggest recesses even under direct lighting;
it is an artistic approximation, not directional shadows baked from the photo.

The stable `artifacts/moss-material/` folder contains the current fixed native
material, recipe, curved scene and before/after close and medium captures. The
baseline is the preceding fixed forest material, not a regenerated approximation.
Both views use the same lighting, cameras and substrate. Direct native inspection
shows distinct light shoots over dark gaps, substantially more contrast than
the baseline. Shoots still look more fernlike and flatter than the reference;
full-tree application and human artistic acceptance remain pending.

Authoring now requests fixed execution immediately and bakes the final triplanar
mapping once, avoiding a discarded runtime material and duplicate fixed bake.
The recipe uses the existing eight-layer budget. Fixed sample storage is unchanged
(67,108,848 CPU bytes including mips); additional shoot evaluation is offline.
No new runtime algorithm, allocation/cache format, I/O path, lock or geometry was
introduced. No frame-rate claim follows from this material change.


### Approved direction and darker replacement

The user approved the dense, high-contrast candidate and requested darker
recesses followed by replacement of the current moss. Substrate and underlayer
RGB are now multiplied by 0.2: base (0.0003, 0.0008, 0.00008), underlayer
(0.0024, 0.0052, 0.0005). Shoot colors, height, occlusion and coverage stay the
same. The baseline swatch now represents the approved candidate before this
additional darkening.

`Musgo florestal` now reads the canonical forest recipe embedded in the binary,
parsed once during authoring and cloned for callers. Both ancestral species
profiles use that recipe, and the world gallery authoring command applies it
explicitly when creating a new gallery. This is an authorized default replacement;
existing saved scenes still need an explicit source-owned material update.

`python3 scripts/apply_moss_material.py` updates the current prepared world
scene through `set_moss_layer` and `prepare_world_moss`, then saves the scene and
owning botanical sources. Its default scene is
`artifacts/world-moss-gallery/current.scene.json`. Prepared geometry is eligible
for reuse because material is separate from the geometry key. Native readiness
checks remain active; the command records actual cache decisions and produces
base/detail captures. No shade/lighting change or new runtime rendering work is
required. Reopen an already-running editor to load the updated preset and scene.
