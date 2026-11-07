# Intrinsic moss edge tint

`settings.moss_layer.edge_darkening` darkens the coating's border independently
of its reusable texture. The new native layer default is0.4. Older saved sources
which omit the field retain0, preserving their previous bake until explicitly
updated. The Vegetation panel exposes the strength as a percentage.

The compiler stores `Geometry.material_edge`, an optional scalar per vertex:
zero at every clipped patch boundary (including holes), one on the constant-height
interior, and the normalized rounded transition height between them. Sampling the
texture does not determine where the rim is. Bevel vertices use the same intrinsic
support value. Compaction preserves the channel; local dynamics retain it through
bending/pruning. Zero-coverage placeholders contribute no visible rim.

For a strength d, shading multiplies the sampled linear albedo by
`1 - d * (1 - material_edge)`:0.6 at the boundary and1 in the interior for d=0.4.
This is a linear pigment multiplier, not a guarantee of a40% display-brightness
change after lighting/color conversion. Roughness, height and the source texture
remain independent. Neutral untextured review stays neutral.

The scalar uses the existing GPU projection-weight attribute for this source-owned
coating, without changing vertex stride or adding texture/noise lookups. It adds
one source float per coating vertex. Legacy geometric constructors explicitly
initialize the optional channel to None; existing test fixtures only receive that
required struct initializer, with no added assertions/cases or new tests.

Geometry validates matching finite0..1 values. Assets with edge-shaded material
refuse missing edge data; legacy detail projection cannot interpret the channel
as projection normals. Topology tools that discard the channel therefore refuse
an active edge material rather than silently changing its appearance. Independent
coating edits remain governed by the existing source ownership policy.

Recipe29/Scene133/replay143 admit this optional data. Absent edge data and zero
material edge strength preserve the existing serialized representation. Changes
from zero to enabled generate the channel; subsequent strength edits update only
the material. Appearance-only updates cannot change the patch topology.

The packed triplanar bump header stores the negative edge strength in its otherwise
unused view-step word. Parallax is not valid in this mapping, so no parallax step
count is consumed. Shadow casting keeps the same geometry.

Native artifact:the current ancestral scene was regenerated at30% coverage with
1,492,322 coating vertices /2,735,582triangles. Its intrinsic edge channel has the
same1,492,322 entries, range0..1 and241,019 exact boundary vertices; the compiled
strength is0.4. Native close capture:`artifacts/moss-layer/edge-close.png`.
Save/reopen through the final native editor retained the weights/material/source.
Release build and Clippy lib/bin completed (five existing unrelated warnings).
