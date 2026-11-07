# Moss material swatch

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
