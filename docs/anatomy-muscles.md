# Upper-body muscle authoring

[Procedural anatomy](anatomy.md) now exposes an independent upper-body
study through the native MCP tool `anatomy.muscles`. It takes a version 1
humanoid recipe, including optional wings and tail. The atlas covers the
neck, upper torso, shoulder, arm and forearm. The appendages and lower body stay
skeletal. All inputs are local numbers and named controls.

## Agent workflow

1. Open `target/release/ignis --mcp --scene examples/anatomy-studio.scene.json`.
   Use `anatomy.templates` for a starting humanoid recipe and scene revision.
2. Send the contents of [the example](../examples/anatomy-arm.json) as
   arguments to `anatomy.muscles`. Without `publish` the operation only
   returns a report. Its `bundles` field lists the available names for the
   chosen side. Set `detailed` to true for attachments and physical dimensions.
3. Keep the JSON as the editable source. To materialize the study, add
   `"publish":{"id":"upper","expected_revision":N}` to the top level with
   the current revision. Reserve the identifier and its `_m00`, `_m01`, …
   suffixes. All mesh assets, parent and child instances enter together
   as a single undoable edit in a paused ordinary scene.
4. A pose stays still. With `settings.animate_to`, the clip moves from
   `pose` to the target at tick 60 and returns at tick 120. Use the
   ordinary `step` and `capture` operations. Saving the scene retains the
   compiled studies and motion. Changing the recipe requires recompiling.
   A fresh id or undo followed by a fresh revision keeps edits explicit.

The same tool is available via the general command dispatcher as
`{"command":{"op":"extension","name":"anatomy.muscles","params":{...}}}`.
The standalone tool schema is the source for accepted field names.

## Controls

Every setting below is optional. Angles are in degrees. A positive
`raise` lifts the arm laterally, `forward` moves it forward, `twist` turns
the humerus about its long axis, `curl` adds to the bind elbow bend and
`roll` rotates the hand around the forearm. The two sides mirror each other.
The shoulder girdle contributes to elevation and forward rotation.
These bounded artistic controls are independent of the walking solver.

| Field under settings | Values |
| --- | --- |
| side | left, right or both (default) |
| build | reduced, lean, standard (default), athletic, powerful, bodybuilder |
| volume | Global volume multiplier from 0.5 to 1.75 |
| regions | Per-region multipliers from 0.5 to 1.75 keyed by thorax (includes the neck), shoulder, arm and forearm |
| only | List of bundle names to isolate, empty includes all selected bundles |
| edits | Per-bundle controls keyed by name including the side suffix |
| pose, animate_to | raise 0…105, forward −20…90, twist −60…60, curl −15…110 and roll −80…80 |

For example, to compare left and right with a more developed left biceps,
use this `settings` object with a humanoid recipe:

```json
{
  "build": "athletic",
  "regions": {"forearm": 0.93},
  "edits": {
    "biceps_long_left": {
      "volume": 1.35, "aspect": 1.12, "peak": 0.53,
      "tendons": [0.14, 0.17], "contraction": 0.18,
      "elasticity": 1, "fibre_degrees": 7
    }
  },
  "animate_to": {"curl": 70, "raise": 12}
}
```

The four regional controls affect all included bundles in those regions.
Use `only` for a dissection. For example, `["biceps_long_left",
"biceps_short_left", "brachialis_left", "triceps_long_left",
"triceps_lateral_left", "triceps_medial_left"]` retains the elbow study
and the complete skeleton. Excluded bundle names in `edits` are rejected.

Volume multipliers compose. The six builds scale the reference volume by
0.55, 0.78, 1, 1.24, 1.52 and 1.89 in the order shown above. These are
artistic presets. Per-bundle volume accepts 0.35 to 2.5. Aspect (0.65 to 1.55) trades width against depth while
preserving area. Peak (0.25 to 0.75) shifts the belly along the path. Tendons set the
length fractions (0.02 to 0.32 each) of the two tapered ends and their material transitions.
Contraction (0 to 1) redistributes the belly and elasticity (0 to 1) sets the fraction of
sectional volume compensation. Fibre direction (−35° to 35°) changes the surface grain.
`origin_m` and `insertion_m` offset the end points in bind axes in metres,
with a maximum magnitude of 30 mm on each axis. The report gives resolved
bind and local anchor coordinates after those edits.

## Geometry and motion

The atlas identifies individual heads, subdivisions and grouped compartments
separately. Each side has 38 bundles including three portions of the
pectoralis major, three portions of the deltoid, four rotator cuff muscles,
two heads of the biceps and three heads of the triceps. Bundle counts are not counts of distinct anatomical muscles.
Each path has an origin, two routing controls and an insertion in bone
space. A cubic curve interpolates the two attachments. Arc length is
estimated along 64 intervals. Seventeen stations carry elliptical sections
whose width and depth vary with the chosen longitudinal profile. The
frame is transported along the path. Some flexors receive additional
anterior bow under load. Colour and relief follow an intrinsic fibre chart
made with the general material generator. A fixed tile carries the tendon
gradient at both ends and filtered mip levels.

For each bundle the report gives path length in mm, maximum sampled
cross section in cm² and the trapezoidal integral of section areas along
the path in cm³. Full elasticity rescales both transverse axes by the
square root of the ratio between bind and posed integrals. This preserves
the estimated volume at authored samples. Intersecting or overlapping
bundles are measured independently. The integral is an approximation,
not a physical measurement of a body.

Each ring gets three control points enclosing its ellipse. Barycentric
weights express any ring vertex using those points. Their translations
reproduce section rotation, motion and expansion at the sampled keys using
ordinary Ignis skinning. The bake groups at most five bundles per rig
(255 controls). Controls are distinct from anatomical joints. Skeleton
keys follow each tick. Muscle keys are sampled every four ticks and
interpolated between samples. The result is editable scene geometry with
one synchronized clip per asset. Keep these clips in phase. Editing a
skeleton track after publication does not regenerate muscle keys.

This is an authoring study. The new shoulder and elbow landmarks are
specific to this tool. The original skeleton and walk remain available
through `anatomy.compile`. Current limits include approximate insertions,
possible interpenetration and exposed bone, simplified shoulder motion,
no tendon contact solver, no physical force feedback, and no animation
retargeting of arbitrary gameplay poses. This representation has a high
key and mesh cost. Production character LOD and live deformation need
separate work.
