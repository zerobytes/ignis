# Grey ancestral bark with moss

The reusable content is `examples/ancestral-bark-moss.recipe.json`, with its
source-owned surface configuration in `examples/ancestral-bark-moss.surface.json`.
It uses the existing native periodic field generator. No photo projection,
AI-generated texture or hand-painted correction is part of this material.

The recipe separates broad weathering, elongated ridges, irregular fissures,
finer grain and a mottled moss mask and fine weathering. Color, roughness, normalized height
and authored indirect occlusion are generated together. The grey-brown palette
assumes the current ancestral source's bark tint. The tile is 2×5 metres;
normalized height has a 0.11 m shading range. Large cords, cavities and bark
silhouettes still come from geometry. Bump does not produce those silhouettes.

Moss is an authored, repeated surface mask with graded green tones and height.
It does not yet infer moisture, sun exposure, terrain contact, species or elapsed
colonization time. The existing surface-age/radial-growth evolution applies to
the combined field. This is not a separate biological moss-growth simulation.

## Continuous orientation

Planar inspection exposed the material separately from guide transitions on the
curved tree. The optional `continuous_frames` flag derives a shared endpoint
orientation for incident guide segments of the same cord group. Tangent and
normal contributions are averaged, orthonormalized and converted to normalized
quaternions. A hemisphere-corrected normalized interpolation supplies the local
normal/binormal/tangent along each segment. Longitudinal coordinates are anchored
to the projected centerline and its endpoint metric arc, with a tangent residual.
The CPU sampler, WGSL shader and render bridge use this same coordinate rule.
The nearest-guide query retains one chart per cord group and at most three
groups, preserving the existing distinct-cord sampling budget.
A compact cubic window fades the farthest retained sample to zero, so replacing
the third candidate does not remove a fully weighted chart. Coincident-distance
degeneracies keep normalized exponential weights. This remains a bounded local
blend rather than an unbounded chart search.

The field is still evaluated independently in each projection, then samples are
blended. UV coordinates of unrelated cords are not interpolated together. Shared
orientation reduces the piecewise-frame jumps; it is not a global UV atlas or a
proof of continuity at every nearest-guide switch, fork or fused contact.
Endpoints are matched by group and exact serialized float positions. Separate
nearby endpoints are not welded implicitly, and different groups remain separate.

The Vegetation panel exposes **Orientação contínua dos veios** in the source
surface section. It uses the existing `set_surface` MCP operation, with the same
preview/apply/cancel path. Missing/false retains the previous frame path. True
requires botanical Recipe22 and Scene126; replay136 records the new contract.
Source remains9 and the 2D material recipe/library versions remain unchanged.
Readers which do not know the opt-in field must reject it instead of silently
losing the authored mode.

## Cost review

Endpoint aggregation is bounded by the existing 131072-guide limit. A temporary
ordered map and a cached pair of quaternions per segment are built once with the
existing lazy spatial index. GPU packing adds two vec4 words (32 bytes) per guide
only for the opt-in mode; source geometry and per-instance vertex formats stay
the same. Each selected chart interpolates and rotates its frame during material
sampling. The existing BVH, three-sample budget, filtering, storage
admission and fixed mip chain remain in use. There are no new dependencies,
threads or per-frame file I/O. Runtime FPS was not measured.

The fixed 1024 material uses 67108848 bytes of native sample data, plus anatomical
guides, headers and other renderer resources. This remains a hero material budget,
not a population-memory claim. The source recipe can use live fields instead of
fixed samples; that trades storage for fragment computation and is not measured
here.

## Authoring and presentation

```sh
cargo build --release --bin ignis --example author_cable_network
python3 scripts/author_ancestral_surface.py \
  --source artifacts/cable-network/current.ignis-botany \
  --scene artifacts/cable-network/current.scene.json \
  --config examples/ancestral-bark-moss.surface.json \
  --output artifacts/bark-moss --skip-grid
target/release/examples/author_cable_network --export \
  --directory artifacts/bark-moss
/Applications/Blender.app/Contents/MacOS/Blender -b --factory-startup \
  --python-exit-code 1 -P scripts/render_ancestral_roots.py -- \
  --directory artifacts/bark-moss --stage all
```

This regenerates native source appearance, saves the source/scene/material and
captures native whole-tree/close views. The source author retains newer recipe
versions instead of downgrading a cord-network plant to Recipe20. Additional
diagnostic extraction is optional via `--skip-grid`.

The bridge exports unchanged native geometry and fixed field samples. It now
exports per-texel roughness as well as color and height. The Blender presentation
uses those samples with face-local chart coordinates; it remains an approximation
of the mature anatomical material, not an Ignis/Cycles pixel-parity claim. The
native surface clocks remain authoritative for other ages.

Presentation export also writes 16-bit PNG base color (sRGB, including the source
bark tint), normalized linear height, linear roughness and authored occlusion.
`maps.json` records the physical tile and height scale. The native `.ignis-material`
contains the current tree's derived guides; to reuse on another procedural tree,
apply the source surface configuration so its guides are rebuilt for that tree.
Do not reuse the old tree's anatomical domain on an unrelated mesh.

The current local outputs are under `artifacts/bark-moss`. No automated tests,
new cases or verification harnesses are part of this increment. Native visual
inspection, offline presentation and human artistic acceptance are distinct.

## Native observations

The complete 180-year source retains its 49,354 organs and 46,848 leaves. Native
`set_surface` preview/cancel/apply reported `geometry_rebuilt:false`; the scene
and reusable material were saved and reopened. The derived anatomy contains
36,788 segments and 4,899,424 storage bytes, independent of the 67,108,848-byte
fixed field and geometry resources. Current MCP build: `12241644d32d7f0a`.

Release compilation and focused Clippy passed with the two existing
let-and-return/collapsible-if exceptions. Python authoring/render scripts parse.
No automated test battery ran, and the open human app was preserved. The one
current release remains at the canonical executable used by `/Applications/Ignis.app`.

Native closeups show reduced small frame bands but still expose larger chart
transitions in tightly fused areas. These have not been solved universally and
are included in the review gallery. Broken bark flakes and fine moss structure
also remain reference-matching refinements. This increment does not establish
photorealistic equivalence, all-age visual acceptance or a population runtime
performance result. Human artistic acceptance remains pending.
