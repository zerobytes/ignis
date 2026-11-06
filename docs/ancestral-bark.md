# Procedural ancestral bark study

The editable content is `examples/ancestral-bark.recipe.json`, referenced by
`examples/ancestral-study.recipe.json`. It uses the native periodic material
generator, not a photograph, painted texture or species preset in Rust.
Eight layers describe dark brown weathering, longitudinal grain, irregular
elongated fissures, finer surface variation and sparse green patches. The
channels include linear color multipliers, roughness, normalized height and
indirect occlusion. The palette is calibrated to the study's wood tint `[0.37;3]`.

The darker-brown revision lowers and warms all wood colors while preserving
the green mask. Material height increases from0.022 to0.085m. The main fissure
field changes from32x7 to18x5 with a wider mask and a lower height target;
the secondary fissures also widen. These are surface-material controls, not
an increase in the geometric cable or cavity dimensions. Inspection rejected
the trial parallax setting because it exaggerated artifacts in distorted charts;
the delivered revision retains bump relief.

The newer [source-owned surface tools](botany-surface-evolution.md) replace mixed
angular coordinates with independently evaluated metric charts and bind
appearance to organ/surface clocks. Use that workflow for growth and renewal.
The commands below describe the earlier static material study.

## Reapply without remeshing

With the existing complete study scene available, run:

```sh
python3 scripts/regenerate_ancestral_study.py --bark-only \
  --scene artifacts/ancestral-regeneration/ramified-current.scene.json
```

This authoring operation loads the scene, generates a fixed 1024 material with
its mip chain, saves the reusable native `.ignis-material` and the complete
scene, and renders full-tree/closeup views. It does not rebuild the botanical
geometry or invoke the older generator's integrity/regression path. The planar
swatch is an independent 3m square display of the same periodic field; it is
created after the tree scene is saved and is not included in that scene.

Current local outputs in `artifacts/ancestral-regeneration`:

- `ancestral-bark.ignis-material`: recipe plus baked native samples.
- `bark-current.scene.json`: full tree with the material and leaves in place.
- `bark-hero.png`, `bark-base.png`: native presentation views.
- `bark-knot.png`, `bark-trunk.png`: native wood closeups, leaves hidden for inspection.
- `bark-swatch.png`: independent planar material display.
- `bark-observations.json`: actual native generation result and build identity.
- `bark-review.html`: local reference and render comparison.

Open the delivered tree with the existing launcher:

```sh
python3 scripts/regenerate_ancestral_study.py --open \
  --scene artifacts/ancestral-regeneration/bark-current.scene.json
```

## Circular source mapping

Wood bundles can supply rest coordinates `(r sin(theta), s, r cos(theta))`,
where `s` is longitudinal distance. Reading their X/Y components as a plane
made strong texture features depend on radius and fold around the surface.
The optional generic recipe mapping now supports:

```json
"mapping": {"kind": "fiber", "repeats": 4}
```

The evaluator reconstructs `u = repeats * (atan2(x,z)/(2*pi) + 0.5)` and
`v = s/tile_size[1]`. Integer repeats preserve periodicity across the angular
wrap. Shader derivatives use `(z*dx-x*dz)/(2*pi*(x*x+z*z))` instead of
subtracting wrapped angles. Parallax distance fading uses the geometric world
pixel size for this mapping; existing planar arithmetic stays on its old path.
The material editor exposes the toggle, angular repeats and longitudinal size.
This mode requires suitable source coordinates; it does not infer anatomy on
an arbitrary imported mesh.

Each generic layer also accepts optional `warp_frequency: [u16;2]` in1..64,
defaulting to the existing `[2,2]`. This controls the noise scale of coordinate
distortion independently of the sampled field. The fissure layers use smaller
distortion features to break up straight cell borders. CPU generation and WGSL
evaluation consume the same frequency and derivative-footprint bound. The
frequency pair fits the existing unused packed layer slot; GPU layouts do not
grow. Nondefault warp frequency also requires Scene123.

Mapping is optional and defaults to planar. Fiber recipes require Scene123;
the replay schema becomes133. Existing recipe/library format versions and GPU
vertex/material buffer layouts remain unchanged. There is no new automatic
image-parity or performance certification for this change.

## Limits and visual acceptance

This is a first surface study, **not a match to the reference**. Closeups still
show stretched/contour-like areas where the existing source blends charts from
several fused cables. Angular reconstruction removes the planar interpretation
of circular coordinates; it does not solve those chart degeneracies. Some
plate boundaries are too regular and the material still lacks the reference's
distinct broken flake edges, deep occlusion and differentiated cavity interiors.
Those issues remain visible in the gallery and need further authoring/mapping work.

Green patches are a periodic material mask, not moisture-, height- or
exposure-driven moss. The delivered bump height is0.085m and changes shading,
not silhouettes, cavities or geometry. Large braided volumes and holes remain
the botanical source's responsibility. The fixed native sample chain occupies
67,108,848bytes before other scene/render resources; this is a hero study, not
a population budget or FPS result. The recipe can also be evaluated using the
existing runtime material mode, whose cost was not measured here.

Release compilation and direct native generation/rendering succeeded. No new
automated tests, cases or verification scripts were created. Artistic acceptance,
runtime population optimization and installation in the game remain pending.
