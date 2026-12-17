# Shoulder and axillary surface study

Observed on `7eba42b4` using the native `anatomy.muscles` publication and
renderer. The outer mesh can pass through a muscle at rest and span empty
space beside the same muscle during motion. A continuous silhouette in
one view is insufficient evidence that the outer surface fits.

## Reproducing the view

Use the `bodybuilder` physique returned by `anatomy.templates` at 1.83 m.
In the studio scene publish the envelope, then publish its dissection
with a different ID at the same position and tick, using the same recipe
and settings and omitting `envelope` on the second call. Use the current
revision for each publication. Both surfaces are opaque. This lets the
depth buffer reveal where a muscle is visible beyond the covering. These
two generated assets are alternate presentations in normal use.

* Start with `curl: 0` and all other pose angles zero. In a posterior
  oblique view the dorsal and upper shoulder surfaces are already visible
  through the envelope. Camera position [1.76, 1.41, 2.1], target
  [0.16, 1.41, 0], vertical FOV 10.5°, capture 920 × 720.
* Repeat with `forward: 90`. The rear shoulder shows separate exposed
  patches of deltoid. A taut strip extends from the trunk towards the
  upper arm below the visible latissimus. This also occurs at 1.77 m in
  the standard male physique.
* With `forward: 0` and `raise: 9`, use position [−0.23, 1.333, −2.65],
  target [0.22, 1.333, 0], FOV 12°. A thin strip of muscle protrudes
  along the axillary silhouette. The front also shows intersections at
  the pectorals and abdominal wall.

For the last pose `inspect_mesh_topology` reports 227,472 vertices,
454,962 faces, zero boundary edges and 11 non-manifold edges. Their
endpoints in `inspect_mesh` are below 1.233 m in bind coordinates,
outside the observed axilla. The notch looks like a contour defect.
These counts alone cannot exclude self-intersections or tunnels.

## Posed sections

With the arm forward, intersect the triangles from `inspect_mesh`
using the world positions from `inspect_mesh_pose` at tick 0 with planes
of constant X on the left side. For each cut take the highest point
among the three deltoid heads and the top intersection with the
envelope at the same X and Z. Coordinates and differences are in mm,
rounded after taking the difference. The isolated heads use the same
pose, with the template's contact controls off.

| X | Z | Deltoid Y | Envelope Y | Above envelope |
|---:|---:|---:|---:|---:|
| 175 | −79.4 | 1585.3 | 1553.3 | 31.9 |
| 210 | −82.0 | 1598.7 | 1559.4 | 39.3 |
| 245 | −96.0 | 1600.7 | 1567.1 | 33.7 |
| 275 | −101.9 | 1593.3 | 1571.7 | 21.6 |

These are vertical differences in four sections. They do not measure
normal thickness, global maximum penetration or real human proportions.

## Where the discrepancy enters

1. [The compiler](../src/anatomy/muscle/bake.rs) produces sections both
   at rest and at each sampled pose. Contact adjusts posed sections.
   [The envelope](../src/anatomy/muscle/bake/envelope.rs) builds its
   field from the rest rings, padded ellipsoids and cavity shapes. Padding
   is an input to these shapes, without a final clearance constraint.
2. [Contouring](../src/anatomy/muscle/bake/envelope/contour.rs) blends
   profiles with the field, bounds the available travel and fades depth
   support near the lateral edge. Convex transverse supports bridge
   valleys. The axillary channel cuts the resulting field. Field and
   vertex smoothing can move the surface across its original supports.
   At this stature a grid interval is about 4.39 mm.
3. [Shoulder binding](../src/anatomy/muscle/bake/envelope/shoulder.rs)
   uses the highest support across the three deltoid heads for one
   bounded lift per side. Only the middle head has an additional direct
   belly driver. The latissimus and teres major inform the rest contour
   but their moving sections have no dedicated local surface drivers.
   Interpolating bone weights across the fold can stretch a broad patch
   without following the curved edge of the posed dorsal muscle.
4. Varying the controls confirms the limits of local adjustments.
   Minimum smoothing still includes field smoothing and five vertex
   passes. Disabling coupling and slide changes the crest but leaves
   the stretched strip. Contact 0.82, bone contact 1 and tendon glide
   0.85 still leave exposed muscles. Enabling `skin: {}` adds nominal
   padding and the dermal material, with intersections still visible.

## Proposed direction

Start with local support in the rest frame. Keep distinct surfaces for
the arm and rib cage near the axilla, with an explicit transition along
the fold. Retain the contributing muscle sections and local offsets for
each surface region. Reapply clearance after smoothing. If an internal
muscle is misplaced, correct the internal anatomy before fitting to it.

For motion, carry these associations through posed muscle sections,
including the three deltoid heads and the moving dorsal edge. Preserve
mesh connectivity while allowing tangential sliding and limiting stretch.
Review the remaining clearance and contour in the same paired views and
sections before extending the approach to other regions.
