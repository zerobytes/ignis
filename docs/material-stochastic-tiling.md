# Stochastic surface tiling

`Recipe.anti_tiling` enables source-rest stochastic sampling for opaque planar or
triplanar bump materials. The editor calls it **Texture bombing · quebrar
repetição**. It stores `seed`, `rotate` and `blend_power` (2..8) and uses the same
material recipe in native UI, MCP, fixed assets and runtime shading. Absence
preserves ordinary sampling. Existing persisted materials are not silently changed.

A triangular lattice supplies three deterministic placements. Each lattice vertex
owns a translated source-tile sample, optionally rotated by a quarter turn.
Normalized powered barycentric weights, biased by sampled height, blend all PBR
channels together. Common placements and vanishing edge weights join adjacent
regions without a hard tile border. This is stochastic tiling/blending, related to
texture bombing; it is not histogram-preserving synthesis or a claim that every
recognizable source feature becomes unique.

CPU queries and WGSL use matching integer hashes, lattice geometry, transforms and
weights. The baked source tile remains periodic; random placement is evaluated
at sampling time in unwrapped source-rest coordinates. Filtering uses the original
footprint, unaffected by random translation/quarter-turn rotation, so an offset
boundary does not select an unrelated mip. Height derivatives sample the resulting
field, making its bump detail follow the same placement as pigment and roughness.

No coating geometry changes. The material pack retains its six-word header and
stores an optional 16-byte parameter record after the existing payload, addressed
by a transient relative offset. Material validation limits the operator to opaque
bump materials without anatomical/fiber charts; those paths need their own chart
transport and coverage contracts. Scene132/replay142 admit this optional field;
stochastic botanical coatings require Recipe28. Material/source format numbers
remain unchanged, with old features still readable.

The forest-moss preset now uses a 1-metre source tile and stochastic placement.
The coating's default fixed bake is 1024 pixels; its finer fields retain small
shoots rather than stretching the old 25-centimetre image across a metre. The
Moss field accepts frequencies up to256; other field/warp limits are preserved.
An existing coating can use **Usar musgo florestal sem repetição** in Vegetation,
then preview/apply. Scale, placement seed, rotation and blend controls are reusable
in the material editor too.

This trades texture reads for reduced repetition, not free detail: three samples
per projected plane, nine for triplanar color, with additional height derivative
queries. A 1024 RGBA-PBR floating-point mip chain occupies about64 MiB in the
current 48-byte-per-texel representation, shared for matching live recipes. That
is separate from coating geometry cost and is not a dense-forest FPS guarantee.
The material remains synthesized, not a photoscan or a unique unlimited image.

Reference for the broader family of real-time techniques:
[Practical Real-Time Hex-Tiling, Mikkelsen, JCGT11(3),2022](https://jcgt.org/published/0011/03/05/).
The implementation here uses normalized height-aware blending, not the paper's
complete contrast/histogram treatment.

## Overworld ground cover

An overworld surface in `appearance.ground_cover` or
`appearance.ground_cover_layers` can opt in with the same `anti_tiling` settings.
`width_meters` sets the source image scale. The renderer samples color, roughness,
occlusion and height with shared placements. Staggered rows align with the
terrain tile grid. Integer world tile coordinates anchor the placement hash,
and tile-local UVs keep sampling precise across world-origin shifts. A layer
without `anti_tiling` retains its two-orientation patch sampling.

## Native authoring evidence

`artifacts/moss-layer/tiling-before.png` and `tiling-after.png` show the same
1-metre source material on a3x3m plane, with identical camera/light/geometry and
only the optional stochastic sampler disabled/enabled. The repeated blocks in
the ordinary sampler are visually broken up in the stochastic capture. These
are native renderer images, not an offline image edit.

The existing ancestral coating was updated through `set_moss_layer`, which
reported `geometry_rebuilt:false,bark_changed:false`. The same1747950 vertices,
3224097 triangles and39.99999268% measured area were retained. The current source
and scene were replaced, saved and reopened; material preview/cancel still works.
`textured-edge-before.png` / `textured-edge-stochastic.png` show the same close
view; `textured-tree-stochastic.png` shows the existing tree with its new material.
Native records are `stochastic-observations.json` and `tiling-observations.json`.

Release compilation and Clippy lib/bin completed; the latter reported the same
five existing warnings outside this change. No automated cases, harnesses or test
batteries were created/executed. Human artistic acceptance and runtime population
performance remain separate pending checks.
