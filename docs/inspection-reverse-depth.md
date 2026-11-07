# Experimental precise depth for ordinary mesh inspection

`IGNIS_INSPECTION_REVERSE_Z=1` enables finite floating-point reversed-Z in the
session-only inspection camera. The launcher exposes `--reverse-depth`; combine
with `--near-clip 0.05` to retain close viewing. Normal launch remains forward depth.
No Scene/replay/source format or physics change is introduced.

The camera projection swaps near/far before matrix construction; camera depth
clears to0 and opaque comparison uses Greater. This is not subtraction from an
already rounded forward-depth value. Directional shadow projection, comparison,
casting geometry and static shadow cache remain conventional and independent.
Prepared anatomical, fixed-material and minimal streams get matching reversed
camera pipelines. This is selected by representation, not species/name.

The experiment is explicitly restricted to opaque meshes, without boxes,
selection/guides, transparency/particles, depth-edge blur, regional grass, surface
fields, microgeometry, impostors or distant replacement packets. Unsupported
combinations are rejected, not silently rendered with the wrong depth comparison.
The existing planetary contract is unchanged. Screen-space obscurance and GPU
object occlusion are currently inactive with reversed depth; this is a visual
precision experiment, not a complete Horizon performance comparison or default
migration. Collective representation is inactive as in the prior reverse path.

Use actual native captures and camera movement for acceptance. No automated tests
or verification harnesses are added. Artifacts belong under
`artifacts/tree-lighting/reverse-depth`. Preserve the human session until an
explicitly requested replacement. Ordinary forward depth stays available as the
control. Remaining work includes the unsupported passes, startup shader cost,
performance and broad visual acceptance.

## Native result

Release compilation completed. Native forward and reverse captures used the same
ancestral scene, light, camera,1200x900 output and near0.05/far30000. A second pose
rotates yaw0.25degrees without translating the eye. All four captures reported
7,798,755 triangles. The reverse captures preserve1,502,723 prepared-anatomy
triangles and the conventional static shadow cache (first renders1/hits0, then
renders1/hits1). The farther foliage visibly loses much of its striped/patchy
appearance and resolves into individual surfaces. This is visual evidence, not a
zero-error certificate or a completed temporal/performance gate.

Artifacts: `artifacts/tree-lighting/reverse-depth/review.html`, four PNGs and
`observations.json` (the final reverse command responses). The forward control
images were captured before the explicit eligibility fixes: procedural opaque
materials must be classified by actual opacity rather than the stricter
opaque-occluder shortcut, and unique mesh geometry needs a reversed camera
pipeline too. Planetary eligibility remains unchanged. No automated tests added.

Human review launcher:

```sh
python3 scripts/open_plant_inspection.py --quality --reverse-depth --near-clip 0.05 --light-config examples/tree-lighting-preview.json
```

Existing human windows keep their loaded depth convention.
