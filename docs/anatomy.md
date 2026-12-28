# Procedural anatomy

See [humanoid muscle authoring](anatomy-muscles.md) for the additional `anatomy.muscles` tool.

The core generator builds articulated **skeletal studies**. It covers a
humanoid and a digitigrade canid, optional paired wings, an optional vertebral
tail and a short walk. Dimensions and templates are authored artistic choices.
They are unsuitable for medical or population inference.

## Use from an agent

Run `target/release/ignis --mcp` from the checkout. The engine includes the
recipes. For captures, use a paused scene with a clear area around the
origin and a floor at Y = 0. All three tools appear directly in `tools/list`.
They are also available as `engine_command` with
`{"command":{"op":"extension","name":"anatomy.templates","params":{}}}`.

1. Call `anatomy.templates` with `{}`. Keep the revision and copy a recipe.
   Start with `human_female`, `human_female_long_leg`, `human_male`,
   `human_male_compact`, `canid` or `winged_canid`.
2. Call `anatomy.compile` with the edited recipe. Omit `publish` for a
   read-only evaluation. Set `detailed` to request the parent index and
   asset-space bind position in metres of every pivot. Indices refer to
   this compilation only. Use names to find parts across configurations.
3. To add the result to a paused ordinary scene, include
   `"publish":{"id":"study","expected_revision":N}` at the top level,
   replacing N with the current scene revision. Use a fresh identifier.
   Asset and instance enter the scene together as one undoable edit. This
   resets the simulation. Keep the returned recipe with the project.
4. Inspect with the regular `capture`, `step`, `inspect_mesh` and
   `save_scene` commands. A saved scene contains a standard rigged mesh and
   any baked clip. Regeneration currently uses the separate JSON recipe.
   To revise an experiment, undo its publication and compile the new
   recipe with the updated revision or publish under a fresh name.

Example arguments for `anatomy.compile`:

```json
{
  "recipe": {
    "version": 1,
    "plan": "humanoid",
    "scale_m": 1.67,
    "hip_ratio": 0.527,
    "shoulder_ratio": 0.205,
    "pelvis_ratio": 0.119,
    "thigh_share": 0.51,
    "bone_girth": 0.95,
    "skull_scale": 1.0,
    "wings": {"span_m": 3.5, "rays": 5},
    "tail": {"segments": 24, "length_m": 1.12, "curl_degrees": 75}
  },
  "position": [0, 0, 0],
  "detailed": true,
  "walk": "plane"
}
```

Use `null` for either appendage to remove its entire branch. Omit `walk`
for a bind-pose study. World Y is up, forward is negative Z and the origin
is at floor level. The scale is a reference stature or withers height.
An altered skull or a raised wing can extend beyond that reference.
Shoulder and pelvis ratios specify full pivot separation divided by scale.
The hip ratio locates the hip above the floor. The thigh share divides
vertical reach between thigh and shin. Girth scales selected bone radii.
Templates are editable starting points. There is no sex switch or inferred
ancestry, and any parameter can be changed independently of template name.

Humanoid `shoulder_slope` (0…1, default 0) sets the resting slope of the
shoulder girdle independently of joint separation (`shoulder_ratio`).
At 1, both sockets and scapulae sit 1.4% of the reference height lower.
The elbow and wrist follow the socket, preserving segment lengths.
The medial clavicle stays at the sternum while the lateral end approaches
the acromion. Zero keeps the original construction. The muscle atlas
uses the same landmarks for the [neck and shoulder](anatomy-muscles.md#body-types).

For humanoids, `hand_scale` (0.90…1.45, default 1) scales palm, joints,
digits and their supporting anatomy about the wrist. `arm_clearance`
(0…0.045, default 0) moves the elbow and wrist laterally by a fraction
of reference height, changing upper arm length and resting direction.
For wrist motion, opposition and individual finger controls, see
[hand motion](anatomy-muscles.md#hand-motion).
Quadrupeds use the defaults. For complete body recipes see
[body types](anatomy-muscles.md#body-types).

## Humanoid bind proportions

Use the recipes under `anatomy.templates.physiques` for these examples.
The table gives distances in millimetres from `anatomy.compile` with
`detailed: true`, before muscle pose or tissue generation. Spans use both
sides. Segment lengths use the left side and all three coordinates.

| Physique | Shoulder span | Hip span | Upper arm | Forearm | Thigh | Lower leg |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| male_standard | 378.8 | 185.8 | 327.8 | 278.1 | 422.9 | 425.8 |
| female_standard | 290.5 | 192.6 | 307.5 | 260.8 | 405.4 | 395.5 |
| bodybuilder | 450.2 | 205.0 | 354.5 | 287.5 | 431.8 | 434.8 |
| bodybuilder with arm_clearance set to zero | 450.2 | 205.0 | 339.0 | 287.5 | 431.8 | 434.8 |

The arm chain uses `humerus`, `forearm`, and `wrist`. The leg chain uses
`femur`, `shin`, and `ankle`. Append `_left` or `_right` to each name.
The spans measure joint centers. Surface widths also depend on the bony
landmarks outside the joints and the overlying tissues.

Version 1 couples several dimensions when editing a physique:

- Upper-arm length depends on stature and lateral clearance. Forearm length
  is a fixed fraction of stature. To isolate muscular development, keep the
  recipe and pose fixed and vary the muscle settings.
- Rib lateral reach scales with the product of shoulder ratio and rib width.
  Keeping this product fixed preserves the lateral rib stations at a given
  stature and flare, subject to recipe limits.
- Raising the hip changes lumbar spacing below the fixed thoracic base at
  65.8% of stature. It also increases hip-to-ankle reach. The ankle stays
  at 4.5% of stature. Knee offset in depth makes the thigh fraction of 3D
  segment length differ from the vertical fraction.

## Humanoid shape

The controls below are optional for a version 1 humanoid. A value of one
is neutral except for projection, which defaults to zero. The global
`skull_scale` acts on the whole head. The smaller shape controls are
relative to that scaled head. Shoulder and hip ratios refer to the
distance between joint pivots, independent of the outer contour.

| Recipe field | Range | Effect |
| --- | --- | --- |
| `rib_width` | 0.82–1.18 | Width of the rib arcs relative to shoulder span |
| `costal_flare` | 0.80–1.20 | Lateral spread concentrated on the lower ribs |
| `iliac_flare` | 0.85–1.18 | Spread of the iliac crests and associated muscle origins |
| `head.width` | 0.84–1.18 | Skull breadth |
| `head.height` | 0.84–1.16 | Vault height above the neck pivot |
| `head.depth` | 0.84–1.18 | Anterior and posterior skull depth |
| `head.jaw_width` | 0.78–1.30 | Lower face width relative to skull width |
| `head.jaw_height` | 0.80–1.25 | Lower face length |
| `head.cheek_width` | 0.90–1.16 | Local cheekbone breadth |
| `head.projection` | −0.006–0.012 | Forward displacement in stature units before skull scaling |

For a complete example use `anatomy.templates` and select
`physiques.female_athletic`. Its `recipe` also goes directly into the
`recipe` field of `anatomy.compile`. The preset is one authored body.
All proportions and region multipliers remain independent.

## Ownership

The new generator lives in `src/anatomy.rs` and `src/anatomy/`. It consumes
numbers and plan choices only. It has no imported human geometry, morph
targets, motion library, naming dependency on an existing rig, or calls to
the character, avatar or creature subsystems. The old systems remain intact.
A useful technique from an earlier implementation can be reimplemented here
under this data model. Removing those systems later must leave anatomy
source and recipes usable.

- `axial` lays out the sacrum, spine, ribs, sternum, pelvic and cranial
  landmarks. Axial pivots progress from lumbar to cervical.
- `limbs` builds paired articulated chains and digits. Each wing has a
  second girdle, arm, forearm, wrist and independent three-link rays.
  Tail segments follow an integrated tangent with signed horizontal turn.
- `shape` sweeps elliptical cross sections in a transported frame. Closed
  pieces share a rig. A vertex belongs rigidly to its owning pivot. Pieces
  can overlap or have spaces at joints. This is a skeletal illustration.
  No continuous outer skin, anatomical collision, clinical joint constraints
  or full bone inventory is implied.
- `motion` works in body units with a supplied ground function. It has
  no dependency on engine actor state. General physics supplies the fixed
  collider probe.
- `muscle` compiles humanoid paths, profiles and section changes around
  the humanoid pivots. Its `bake` module and the shared `adapter` convert
  the studies to native mesh, rig, track and instance data. No new scene
  format or external package is needed.

## Motion scope

An optional walk bakes two 60-tick cycles along negative Z. Stance occupies
62 percent of a cycle. Human feet alternate and the canid offsets forelimbs
by a quarter cycle. The solver derives a bounding box from the distal
subtree, holds each stance target in world space and eases the swing toward
the next anchor. A shared vertical adjustment follows the loaded supports and keeps
the endpoints within reach. Two-link inverse kinematics preserves segment lengths, with reversed
forelimb bend and counter-rotation at the ankle or wrist. The humanoid
adds a phase-driven counter-swing of each arm.

- `plane` uses a virtual level surface at the supplied origin.
- `fixed_scene` samples the current physics scene. Five vertical rays
  per footprint cover the centre and two offsets on each horizontal axis.
  The query spans 0.24 body units above and below the origin and excludes
  sensors and non-fixed bodies. Missing ground, steep normals, discontinuous
  stance samples over 0.035 body units and unreachable targets cause a
  refusal before publication. Use a clear path on supported terrain.

This finite clip ends after 120 ticks. It moves the visible skeleton only.
Recompile after changing terrain. Foot pitch follows the longitudinal slope. Lateral roll is pending. Sparse sampling
cannot guarantee clearance between probes. Continuous replanning, turning,
balance, weight transfer, toe roll, secondary appendage motion
and physical actor control remain open.

## Direction

| Capability | Available to agents | Remaining work |
| --- | --- | --- |
| Skeleton | Humanoid and canid, optional wings and tail, short walks on sampled ground | Continuous terrain response and secondary motion |
| Muscles | Human atlas, hand poses, contact and tendon controls, short clips | Facial and neck refinement, canid muscles, wing and tail attachments |
| [Tissues](anatomy-tissues.md) | Posed interstitial fill, fascia, regional adipose volume and optional adult pelvic support | Contact through joint motion, consistent volume and vertex correspondence across poses |
| Outer surface | Separate rigged envelope with procedural skin controls | Fit skin to the layered tissues, refine face and eyes, add hair, fur, feathers and scales |

Review the silhouette and contact of the posed tissues before fitting
the skin. Compare poses at fixed proportions, composition, light and camera.
Rebuilding a static surface for each pose cannot establish continuity during
animation. Keep each new control available through the typed tools.

## Example inclined stage

For an inclined walk in the studio, add a fixed wedge before compiling.
Pass this object to `engine_command` in the studio session:

```json
{
  "command": {
    "op": "edit_scene",
    "edits": [{
      "op": "upsert",
      "entity": {
        "id": "ramp",
        "name": "Incline",
        "transform": {"position": [0, 0.065, -0.85], "size": [1.2, 0.13, 2.6]},
        "geometry": {"kind": "wedge", "rise": "negative_z"},
        "color": [0.12, 0.26, 0.29],
        "body": "fixed"
      }
    }]
  }
}
```

Read the new revision from `anatomy.templates`. Compile the
`human_female` recipe at the origin with `"walk":"fixed_scene"` and a
fresh publish id. The floor rises 5 cm per metre of forward travel.
Inspect the `walk.root_m` samples, which give root displacement in metres
every 15 ticks relative to the bind pose, then step through the clip.

## Humanoid recipe v2

Start with `physiques.orc_v2` or `physiques.ape_humanoid` from
`anatomy.templates`. Edit a copy, pass its `recipe` to `anatomy.compile`
or the whole entry to `anatomy.muscles`. Both are editable proportions
on the same upright rig. No species lookup occurs during generation.
Keep v1 for existing characters and quadrupeds.

Use `version: 2`, `plan: "humanoid"`, omit `arm_clearance` or set it to zero,
and supply all six fields in `proportions`. For example, at 2 m this gives
a 48 cm upper arm and a 40 cm forearm on each side.

```json
{
  "upper_arm_ratio": 0.24, "forearm_ratio": 0.20,
  "upper_arm_out_deg": 12, "forearm_out_deg": 8,
  "upper_arm_forward_deg": -5, "forearm_forward_deg": 14
}
```

Each length is 0.07–0.42 times reference stature. Each direction is
absolute in bind space. Out (0–70°) measures from down toward the side,
then forward (−55–55°) tilts toward −Z. Changing the angles preserves
segment lengths. Hand size is independent of forearm length.

| Recipe field | V2 range | Meaning |
| --- | --- | --- |
| hip_ratio | 0.29–0.60 | Hip height / stature |
| thigh_share | 0.30–0.70 | Hip-to-knee share of vertical hip-to-ankle span |
| shoulder_ratio | 0.12–0.44 | Shoulder separation / stature |
| pelvis_ratio | 0.06–0.24 | Hip separation / stature |
| rib_width | 0.55–1.95 | Thorax span factor relative to 0.214 of stature |
| bone_girth | 0.55–2 | Bone thickness multiplier |
| skull_scale | 0.65–1.4 | Head scale |
| hand_scale | 0.65–2 | Hand scale |

To retain the v1 rib cage width when migrating, set the new rib_width to
old shoulder_ratio × old rib_width / 0.214. Inspect muscle attachments and
clearance after editing. The ranges guard individual inputs, and combined
extremes can still intersect. Thoracic height, hand orientation, soft
tissue landmarks and the walk cycle retain upright human assumptions.
Knuckle walking and species-specific skeletal topology are outside v2.
