# Leaf shading instability: depth precision diagnosis

The user recording from 2026-11-07 shows fine stripes and patches changing with
small camera rotations. Do not treat this as solved by filmic contrast, ambient
occlusion or a wider shadow filter.

The inspection launcher explicitly used a 0.05m near plane, with 30000m far and
ordinary floating-point forward depth. The ancestral blade source thickness is
0.00025m. Its two surfaces can become indistinguishable in the camera depth
buffer, selecting different surface normals/colors as the camera raster moves.

Native isolated captures in `artifacts/tree-lighting/shadow-motion` first compare
no shadow, constant bias and receiver-plane bias. The decisive depth comparison
keeps camera, light and 7,798,755 submitted triangles constant, varying only near
plane 0.05 ->0.5 ->5m. At0.5m the farther-leaf stripes/patches visibly decrease;
5m is a diagnostic control, not a proposed default. See depth-observations.json
and near-*.png. Source topology/material/light were not modified. This is visual
inspection through the actual native renderer, not a new automated test.

The launcher now uses the inspection engine's existing0.5m default and exposes
--near-clip0.01..10m with finite input validation. Existing human sessions retain
the old setting; no window was closed or silently replaced. This mitigates depth
competition; it does not establish zero flicker at every distance and angle.
Nearby objects can be clipped by a larger near plane, so it remains configurable.

The general solution remains a precise ordinary-camera depth path, likely
floating-point reversed-Z integrated with shadows, Hi-Z, transparency, outline,
AO and picking. Planetary reversed-Z currently has stricter guards and must not
be enabled for ordinary scenes by bypassing those contracts. Preserve real
shadows/contact and near-surface viewing; do not hide the issue with blur or
extra global shadow bias. Native motion acceptance remains pending.

Reference: https://developer.nvidia.com/blog/visualizing-depth-precision/
