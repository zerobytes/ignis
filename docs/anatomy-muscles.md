# Humanoid muscle authoring

[Procedural anatomy](anatomy.md) now exposes an independent muscle
study through the native MCP tool `anatomy.muscles`. It takes a version 1
humanoid recipe, including optional wings and tail. The default atlas covers the
neck, upper torso, shoulder, arm and forearm. An optional [full humanoid
atlas](#full-humanoid-atlas) extends through the head, trunk, lower body,
hands and feet. Wings and tail stay skeletal. All inputs are local numbers and named controls.

## Agent workflow

1. Start `target/release/ignis --mcp`. Call `anatomy.templates` with
   `{}` for a starting humanoid recipe and scene revision.
2. For an arm study, pass `templates.human_male` as `recipe` and the
   following object as `settings` to `anatomy.muscles`.

   ```json
   {
     "side": "left", "build": "athletic",
     "pose": {"curl": -12},
     "animate_to": {"raise": 22, "forward": 15, "curl": 88, "twist": -12, "roll": 32}
   }
   ```

   Without `publish` the operation only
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

For a static study of the posed dissection with connective fill, fascia
and two adipose layers, see [Posed tissue studies](anatomy-tissues.md).

## Body types

The `physiques` map in `anatomy.templates` contains complete,
editable [muscle inputs](../src/anatomy/physiques.json).
Pass one entry directly to `anatomy.muscles`. Change any field before
passing the result back. No physique name enters the compiler.
The original `templates` map still contains skeleton recipes.

| Entry | Design |
| --- | --- |
| `female_standard` | 1.66 m adult, modest muscle volume, low definition and more padding over hips and thighs |
| `male_standard` | 1.77 m adult, unit mass multipliers, moderate padding and low definition |
| `high_elf` | 1.75 m adult, light arms, relatively full thighs and hips, tapered pinnae and a separate bust volume |
| `warrior` | 1.90 m adult, broad rib cage, strong shoulder girdle, thicker neck and substantial limb mass |
| `female_athletic` | 1.68 m adult, narrower shoulder span, wider hip spacing, long femora and independently adjustable regional mass |
| `gaunt` | Narrow skeleton, low muscle volume and very little subcutaneous padding |
| `bodybuilder` | Heavy arms and thighs, broad shoulders, low padding and strong definition |
| `orc` | Broad and deep torso, low hips, heavy forearms, large hands and a forward stance |
| `elf` | Long legs, a light frame and a smaller skull |

These are authored proportions, sharing the same humanoid skeleton and
muscle atlas. The optional tissue volumes can change the surface topology.
The reference heights are design choices. The recipes contain no images,
clothes, grooming or identity-specific face assets. The original `elf`
remains a separate long-limbed physique.

For the two lighter adult frames, `settings.belly_reach` places the free
guides of each muscle relative to its limb axis. For example,
`{"shoulder":0.8,"arm":0.91,"forearm":0.59}` brings the forearm guides
in more than the upper-arm guides. Each entry accepts 0.5–1.25 and
defaults to 1. The shoulder key applies only to deltoid guides carried
by the humerus. Scapular guides, attachment points, longitudinal stations
and carpal routing stay fixed. The compiler applies these factors in
the rest pose before posing or generating sections. Adjust
`settings.regions` separately for muscle volume. A reach of 0.59 does
not specify a 41% reduction in the width of the resulting limb.

Omit `envelope` to inspect the underlying compartments with the skeleton.
For just the muscle and tendon geometry, also set `muscles_only` to `true`
at the top level. It is independent of the `settings.only` list, which
selects individual bundles. With `muscles_only`, all joints still participate
in pose evaluation and bone contact. The first muscle rig takes the requested
asset id and becomes the placement root. Subsequent batches start at
`_m01`. A simultaneous request for an envelope is rejected.
The recipes start
without a contact pass. Add the contact controls explicitly to study
interaction at a given pose. Extreme combinations can intersect, especially
with low arm clearance or very narrow hip spacing.

Choose proportions in `recipe` first. Use `settings.build`, `volume`,
`regions` and `edits` for mass distribution. Adjust fat, smoothing and
`envelope.definition` (0…1, default 0.43) separately. Definition changes
the surface relief of the chest, abdomen, clavicles, arms and thighs. It leaves the muscle
volume estimates unchanged. In the full atlas `regions.neck` now includes
the upper trapezius, splenius capitis, levator scapulae and sternocleidomastoid.
In the upper-only atlas those groups retain the thorax control.

The `female_standard` and `high_elf` physiques set `recipe.shoulder_slope`
to 0.94 and 1 respectively. This parameter changes the rest paths and
widths of the trapezius sheets, the scapular attachments of the cuff,
the deltoid origin and the deep connective bed below the neck. The
thoracic spine and skull stay in place. Keep `settings.pose.raise` fixed
when comparing these shapes. Use `settings.regions.neck` for additional
muscle development and the tissue preset for adipose coverage.

Below unit effective volume the three pectoral sheets reduce their
forward bow along with section thickness. Their attachment points stay
fixed. This applies to regional and individual volume edits, including
studies with no mammary support.

In tissue studies the clavipectoral support spans the posed clavicular
arch and the medial half of the clavicular pectoral bundle. This follows
the moving shoulder while staying clear of the free arm. It is a geometric
approximation shared by all complete tissue studies. It does not simulate
fascial sliding or change the skin envelope.

Start with either standard entry to design a body with little visible
muscle separation. Both use the same continuous response as the athletic
entries. The names identify examples only. For a study at a fixed pose,
set `contraction` to 1 on both sides of `rectus_femoris`,
`vastus_intermedius`, `vastus_medialis` and `vastus_lateralis`. Increasing
activation alone keeps the chosen physique. To change development while
holding the skeleton and tissue constant, vary `settings.regions.thigh`.
Increase `envelope.definition` separately for more distinct boundaries.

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
| waist | Relative lateral abdominal span, 0.85 to 1.25 (default 1). Requires full_body |
| flank_taper | Inward sweep above the iliac crest, 0 to 1 (default 0.8). Requires full_body |
| rectus_asymmetry | Signed left/right variation in rectus spans and depth, −1 to 1 (default 0.6). Requires full_body |
| full_body | Include the extended humanoid atlas (default false) |
| bone_contact | Response to posed skeleton surfaces from 0 (default) to 1 |
| tendon_glide | Free tendon routing from 0 (default) to 1 |
| contact | Neighbour contact strength from 0 (default) to 1 |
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
and, by default, the complete skeleton. Excluded bundle names in `edits` are rejected.

Volume multipliers compose. The six builds request volume factors of
0.55, 0.78, 1, 1.24, 1.52 and 1.89 in the order shown above. These are
artistic presets. Per-bundle volume accepts 0.35 to 2.5. Aspect (0.65 to 1.55) trades width against depth while
preserving the nominal area before anatomical constraints. Peak (0.25 to 0.75) shifts the belly along the path. Tendons set the
length fractions of the two ends and their material transitions. Both
fractions accept 0.02 to 0.32. The distal fraction can reach 0.50
on the seven guided ankle paths, including the Achilles, and on
the forearm runs approaching the wrist.
Contraction (0 to 1) redistributes the belly and elasticity (0 to 1) sets the fraction of
sectional volume compensation. Fibre direction (−35° to 35°) changes the surface grain.
`origin_m` and `insertion_m` offset the end points in bind axes in metres,
with a maximum magnitude of 30 mm on each axis. The report gives resolved
bind and local anchor coordinates after those edits.

## Geometry and motion

The atlas identifies individual heads, subdivisions and grouped compartments
separately. The upper atlas on each side has 38 bundles including three portions of the
pectoralis major, three portions of the deltoid, four rotator cuff muscles,
two heads of the biceps and three heads of the triceps. Bundle counts are not counts of distinct anatomical muscles.
Most paths have an origin, two routing controls and an insertion in bone
space. The compiler samples the initial curve over 64 intervals.
[Digital tendons](#hand-motion) have additional guides. For the biceps
heads and brachialis, the proximal route follows the upper arm and blends
into the forearm-driven insertion. A transported frame orients 17 elliptical
sections. Colour and relief follow a material chart made with the general
material generator. A fixed tile carries the tendon gradient at both ends
and filtered mip levels.

### Broad muscles of the trunk and pelvis

The large dorsal, pectoral and abdominal sheets, parts of the shoulder
girdle, lumbar columns and gluteal groups use individual width profiles.
Five material stations define a monotone cubic interpolation on each
interval. The anatomical frame scales selected spans with torso length,
pelvic width and shoulder width. The latissimus routes from the lumbar
spine over the thorax to the moving humerus. Width grows more slowly
than depth. Depth gain tapers at high loads. The combined volume setting
is an authoring input, and the realised volume is in the `detailed` report.

The bilateral constraint uses the full transverse reach of the section,
`hypot(u.x, v.x)`, in body space. For a centre on its assigned side it
limits reach to 97% of the distance to the midline (91% for the rectus
to leave room for the central sheath), including after pose
compensation and optional contact. This leaves a narrow medial gap and
does not move the authored attachments. The constraint can reduce the
achieved area. Moving an anchor across the axis or moving a joint across
the body can take a centre outside this model. It assumes the current
spinal flexion about X. Adjacent muscles on the same side can intersect,
and pressure relaxation remains optional.

For an asymmetric study, take `physiques.bodybuilder`, omit `envelope`,
set `muscles_only` to true and use the following `settings.edits` object.

```json
{
  "latissimus_left": {"volume": 0.35},
  "latissimus_right": {"volume": 2.5}
}
```

Use `section_bundles` to inspect individual ellipses and `detailed` for
their aggregate dimensions. Both views use the same sections as the
visible dissection. None of the sheet controls requires the outer surface.

### Isolating the elbow

In the example, replace the entire `settings.animate_to` object with
`{"curl":88}` to keep the shoulder, scapula and hand roll fixed. The original
example also elevates and rotates the shoulder. In that version an attachment
on the scapula moves with the scapula. With `detailed` enabled, the `bind`,
`start` and `peak` records include `origin_m`, `insertion_m` and
`max_section_center_m` in asset coordinates, before instance placement.
These are absolute sample positions in metres. The similarly named fields
in `edits` are offsets. The largest sampled section can change stations.
Its centre and the visible border between overlapping meshes are both
distinct from the bone attachment.

Automatic activation follows the fractional shortening of each bundle's
own routed path, scaled by its atlas response. An unchanged path receives
no automatic activation. Voluntary contraction adds to that response.
The authored peak stays at its material coordinate. Material stations
follow a smooth distribution of length change over the free belly, with
a cap at high compression to preserve station order. On the elbow flexors
the first 25 percent of the path is protected from belly expansion, and
the middle can bow forward. This is a geometric approximation of support.
Neighbour contact is an optional second stage.

The report gives length along the final section centres in mm, maximum
sampled area in cm² and the trapezoidal integral of the areas in cm³.
The volume correction distributes area changes over the free sections
with zero weight at the tendon ends. Full elasticity targets the bind
integral. The reported volume is integrated again after compensation.
Excessive strain or folded paths can cause a refusal. Overlapping bundles
are measured separately and the estimates describe authored geometry.

### Neighbour contact

Use the [isolated elbow](#isolating-the-elbow) with `settings.contact`
set to 0.85. To compare the same pose without contact, change this value to
zero. Omission keeps the original deformation. Existing scene clips
retain the settings they were compiled with.

All included bundles participate together before the mesh is partitioned
into rigs. The `only` filter therefore changes the contact environment.
For an individual bundle set `settings.edits.<id>.mobility` in the range
0 to 1 (default 1). Zero allows the bundle to follow its ordinary pose
while its neighbours respond to it. To inspect a subset without removing
any neighbours, pass a list of IDs as top-level `section_bundles`.
The response field `sections` maps each requested ID to `start` and
`peak` arrays. Each contains 17 rings in asset metres. A point on a ring
is `center + u cos(angle) + v sin(angle)`. These two transverse vectors
can be nonorthogonal after contact. The mesh uses 24 samples per ring.

At each interior key, six simultaneous relaxation passes estimate pressure
between elliptical sections. For each pair of centres with separation
direction n, each section contributes its projected support radius
`sqrt((n·u)² + (n·v)²)`. The positive excess of the two radii over centre
distance is weighted toward transverse contacts. Nearly coincident centres
are attenuated because their separation direction is unstable. Pressure is
smoothed along each path. Responding sections translate in their original
planes and flatten along the load, expanding across it. The initial planar
deformation preserves area. A second correction redistributes the change
in integrated volume due to path bending, targeting the independent pose's
volume even with partial elasticity. The arm and forearm use joint axes
to limit inward centre movement. Tendon runs, including both attachment
rings, and the supported quarter of the elbow flexors are pinned.

`contact_scores.start` and, for clips, `contact_scores.peak` contain
`before_mm`, `after_mm` and `pairs`. Each pair score is the square root of
the sum of weighted squared excesses across its station pairs divided by
17. The total uses all unordered bundle pairs and divides the squared sum
by 17 times the bundle count before taking the square root. Compare scores
for the same pose and bundle set. These are directional overlap estimates.
They do not measure mesh intersection depth or displaced tissue volume.
Some pair scores may rise as pressure transfers to adjacent bundles.

### Scene representation

Each ring gets three control points enclosing its ellipse. Barycentric
weights express any ring vertex using those points. Their translations
reproduce section rotation, motion and expansion at the sampled keys using
ordinary Ignis skinning. The upper atlas groups at most five bundles per rig
(255 controls). Controls are distinct from anatomical joints. In upper-body mode, skeleton
and attachment keys follow every tick. Interior sections use five-tick
spacing with independent paths. Contact uses six-tick spacing to keep a
bilateral study within the scene key budget even when neighbours begin
moving. Both cadences include the target at tick 60. Constant tracks store one key.
Interpolated sections between keys can differ from the sampled volume. The result is editable scene geometry with
one synchronized clip per asset. Keep these clips in phase. Editing a
skeleton track after publication does not regenerate muscle keys.

This is an authoring study. The new shoulder and elbow landmarks are
specific to this tool. The original skeleton and walk remain available
through `anatomy.compile`. Current limits include approximate insertions,
possible interpenetration and exposed bone, simplified shoulder motion,
no continuous collision guarantee, no physical force feedback, and no animation
retargeting of arbitrary gameplay poses. This representation has a high
key and mesh cost. Production character LOD and live deformation need
separate work.

### Bone support and tendon routing

The same elbow study accepts two independent settings
from 0 (default) to 1. `bone_contact` lets the muscle belly yield to bone.
`tendon_glide` allows transverse motion along the tendon runs and their
transition into the belly. Both respect bundle mobility. The first and
last rings follow their attachments. Pure tendon sections keep their
cross-sectional area. This is a geometric path adjustment, with no model
of friction or tensile force.

At each sampled pose the solver slices the posed triangles of each closed
bone piece in each station plane. That plane stays fixed during relaxation.
In coordinates where the ellipse is a unit circle, the nearest contour
segment and an odd/even crossing count give the direction and sign of
contact. This also handles centres inside a piece. A dual basis maps
the pressure back to the pose. Six bounded relaxation passes follow
neighbour contact. Bones are rigid. Belly strain and volume adjustment
use the compliant part of the profile.

Read `contact_scores.start.bone` and `contact_scores.peak.bone`. The
reported before/after values are RMS estimates of the largest directional
deficit per mobile station in millimetres, including zeros. The baseline
already includes any neighbour relaxation. Keep the set of active
stations fixed when comparing. Pair scores reflect the final pose and may
increase as bone displaces tissue. Pinned ends, narrow features between
sections, competing contacts and the shift limit can leave intersections.

### Full humanoid atlas

Start with `physiques.male_standard` from `anatomy.templates`, remove
`envelope` and keep `settings.full_body` enabled.
The default upper atlas and its original names stay
available. Use `detailed` to discover regions for volume control and named
bundles for isolation. New regions are abdomen, lumbar, pelvis, thigh, leg,
foot, hand, neck and face. In the extended atlas the upper trapezius, splenius, levator scapulae
and sternocleidomastoid use the neck region. In the upper atlas they retain
their thorax region. The atlas includes grouped structures and tendon bands. Its counts
describe geometry, with no claim of an exhaustive anatomical inventory.

| Added pose control | Range in degrees |
| --- | --- |
| spine | −12…20 lumbar flexion |
| hip | −15…65 |
| knee | 0…100 |
| ankle | −30…25 dorsiflexion |
| toes | −10…35 extension |
| grip | 0…48 coupled finger flexion |
| nod | −15…20 neck flexion |
| jaw | 0…20 opening |

These controls are shared by the selected sides. Spine, neck and jaw are
axial. Use a single side to inspect a limb independently. The sacrum stays
fixed, so a knee bend can lift the feet. Poses do not solve ground contact,
balance, or skeletal self-collision. Extreme combined poses may be rejected.
Use `anatomy.compile` for the separate terrain-aware skeleton walk.

The compiler packs the largest bundles first and shares joint carriers
within each rig. Auxiliary strips draw alternate rings (9 of 17,
including both attachments). Contact, tissue compilation and the section
report use all 17. This leaves the 256 bone limit per rig and 64 clip
limit per scene unchanged. Joint carriers transmit
the rigid motion, and the three section controls store residual motion in
their local frame. Submicrometre numerical noise may collapse to one key.
Full-body clips keep the start, peak and return controls. The report shows
the total `animation_keys` and applied `control_tolerance_mm`. Linear
track reduction starts at 0.12 mm for attachment controls and 0.38 mm for
interior controls. If necessary, both limits rise together to at most
six times these values. Each candidate uses the original samples. These bounds apply
to the sampled keys only. Broad compound motion can still exceed the
scene's key limit. Isolate a side or request a smaller motion in that case.

### Hand motion

For a pinch, use the full atlas and set `settings.pose.hand` to
`{"pinch":1,"finger_curl":[0,0.22,0.34,0.45]}`. For a clip from an open
hand, move the object to `settings.animate_to.hand` instead.
The same values mirror across the selected sides. The compiler resolves
missing controls at each endpoint before interpolating the pose.

| Field | Range | Effect |
| --- | --- | --- |
| `grip` outside `hand` | 0…48 | Shared closure, 48 gives a fist |
| `hand.finger_curl` | Four values 0…1 | Index, middle, ring, little. Overrides `grip / 48` for these digits |
| `hand.spread` | −3…18° | Fan around the middle ray, diminishing with flexion |
| `hand.opposition` | 0…1 | Move the thumb across the palm. Defaults to `grip / 48` |
| `hand.pinch` | 0…1 | Blend the index into a pinch and target its pad with the thumb |
| `hand.wrist_flex` | −55…55° | Extension to palmar flexion |
| `hand.deviation` | −25…15° | Little finger side to thumb side |

The [carpal bones](https://www.ncbi.nlm.nih.gov/sites/books/NBK538240/?report=classic)
move in two rows. The wrist and midcarpal pivots share the wrist angles.
The five `fore_<side>_digit_<ray>_1` pivots locate the metacarpal bases,
numbered from thumb to little finger. Following pivots carry the proximal,
middle and distal phalanges, with no middle phalanx on the thumb. The
ulnar metacarpals cup as the fingers close. The thumb uses a three-link
arc fitted to its bind lengths. Pinch uses the posed index tip plus an
estimated pad offset scaled with the hand. All joint angles, the timing
of distal flexion and the pad offset are authored approximations.

Each hand has 19 intrinsic muscle bundles including the two heads of
the adductor, four dorsal and three palmar interossei and four lumbricals.
The names `thenar` and `hypothenar` now refer to the abductor in each
group. See [intrinsic compartments](https://www.ncbi.nlm.nih.gov/books/NBK539810/).
Another 26 paths represent [digital tendons and their branches](https://www.ncbi.nlm.nih.gov/books/NBK570159/).
The superficial flexor divides around the deep flexor. The dorsal expansion
uses a central slip and two lateral bands. Branches share portions of
their routes. The forearm ends are grouped by function. Five additional
runs carry the wrist tendons and proximal palmar fascia into the hand.

The skeletal and muscular views share the same radius, ulna and eight
carpal bones. The [brachioradialis](https://www.ncbi.nlm.nih.gov/books/NBK526110/)
narrows to its attachment on the distal radius. Each forearm run uses
its own tendon fraction for both shape and material. The
[palmaris longus](https://pmc.ncbi.nlm.nih.gov/articles/PMC6704193/)
transitions around mid-forearm, earlier than the ulnar flexor.
The other distal paths approach their wrist landmarks along the forearm
axis, then the hand routes diverge on either side of the carpus.
The long thumb extensor crosses the radial extensors on the dorsal side,
and the palmaris continuation widens into a thin fan. These are grouped
[compartments](https://pmc.ncbi.nlm.nih.gov/articles/PMC8678645/).
The retinacula are approximated by path constraints.

At the [front of the elbow](https://www.ncbi.nlm.nih.gov/books/NBK551674/),
the two biceps heads taper into the radial attachment between the
pronator and the brachioradialis. The brachialis follows a separate
deeper path to the ulna. Their tapers use the individual distal tendon
fractions. Only the free belly takes up changes in volume.

The distal tendon calibre follows `hand_scale` while the muscle belly
responds to build and regional volume. Explicit volume and aspect
overrides can still shape individual hand tendons. The
[thenar bellies](https://www.ncbi.nlm.nih.gov/books/NBK580533/) lie
against the first metacarpal and narrow towards the thumb base. Skin
coverage and the shape of the web are controlled separately.

Each [pulley](https://pmc.ncbi.nlm.nih.gov/articles/PMC11558498/) is
approximated by guides attached to successive bones. A quadratic spline
rounds the bends. Guided paths keep their cross sections as the exposed
length changes, so the bake needs one rigid frame per ring. These frames
share the wrist transform. Clip reduction includes both the translation
error and the rotation error at the outer radius of the ring. The guides
take precedence over transverse contact, mobility, contraction and volume
compensation on those paths. These are kinematic gestures. The solver
does not simulate tendon forces, individual carpal sliding, pad contact
or a grasp constrained by a held object.

### Rectus abdominis and regional layers

On each side, the rectus follows a single continuous path. Three tendinous
intersections delimit four contractile spans, from the pubis upwards.
Each span has its own material interval, a pair of shoulders and a crest.
The upper intersections slope towards the lateral margin. The posterior
bridge and the underlying sheath remain in place between spans. This is
an authored four-span variant. The natural number and extent of the
intersections [can vary](https://pmc.ncbi.nlm.nih.gov/articles/PMC6173272/).

For example, use these entries in `settings.edits` to shift the tendons
and adjust belly depth independently on each side.

```json
{
  "rectus_abdominis_left": {
    "intersections": [0.38, 0.59, 0.81],
    "bellies": [0.8, 1.25, 0.85, 0.9]
  },
  "rectus_abdominis_right": {
    "intersections": [0.495, 0.651, 0.813],
    "bellies": [0.84, 1.0, 1.0, 0.88]
  }
}
```

Intersections are fractions of the material path, with each interval
including the end spans in 0.12–0.52. Depth multipliers are in 0.5–1.5.
The right side above shows the symmetric base. Full-body recipes accept
`settings.rectus_asymmetry` from -1 to 1, default 0.6. A value of zero
uses the symmetric base. Changing the sign exchanges the sides. Each
side's explicit `intersections` or `bellies` replaces the corresponding
automatic array independently. These differences follow the material
through a pose and are deterministic across bakes. Use `volume` to
scale the whole bundle. The fibre chart follows the same stations as the
geometry. Contact and volume compensation still act on the full chain.

The full atlas also exposes `rectus_sheath`, `oblique_costal_07`,
`oblique_costal_09`, `inguinal_band`, `thoracolumbar_fascia`,
`triceps_aponeurosis`, `palmaris_longus`, `extensor_pollicis`,
`flexor_pollicis`, `patellar_ligament`, `biceps_femoris_short`,
`fibularis_brevis` and `extensor_hallucis` with the usual side suffixes.
These include grouped paths and connective tissues. Recompiling an older
recipe will update its attachment routes and may change the geometry,
weights and asset membership.

### Thigh, knee, lower leg and foot

In the full atlas the quadriceps, sartorius, adductors, long hamstrings,
patellar ligament, calf, Achilles and long shin muscles have independent
width and depth profiles. Each axis interpolates five material stations
with a monotone cubic per interval. The centre station follows the
bundle's editable `peak` between 0.25 and 0.75. The same stations
drive the dissection, contact supports, volume estimates and envelope
inputs. The envelope can soften the resulting relief.

The optional `settings.edits.<id>.taper` pair controls how quickly each
profile narrows away from its peak, towards the origin first and the
insertion second. Each factor ranges from 0.5 to 2 with 1 as the default.
For normalized distance d from the peak to the corresponding end and
factor r, the profile is sampled at r d / (1 + (r − 1) d). Increasing r
brings the narrower sections closer to the peak. This keeps the authored
peak and attachment radii fixed. It changes bind volume, so use
`detailed` to see the resulting measures. The parameter is accepted
on the profiled leg and foot bundles only.

The rectus femoris retains a broad middle section. Both vasti widen
towards the knee. Their default peaks are at 0.55 (lateral) and 0.735
(medial) along their respective paths, measured from the origin.
The lateral sweep ends higher and the medial belly extends closer to
the patella. The lateral belly rounds off before the long, thin run
to the patellar rim. Positive activation increases its distal taper
by a factor of `1 + (0.12 + 0.38 * development) * drive` before volume
compensation. Development follows a smoothstep from 0.85 to 1.8 times
unit volume, including the individual bundle multiplier. The remap
preserves the authored peak coordinate and both attachments. The
widest measured section can shift after volume compensation. To
isolate this effect, set `settings.edits.vastus_lateralis_left.contraction` to 1
and leave the right side relaxed with both knees extended.

The two vasti follow different paths. Compare their physical heights
with `measurements[].start.max_section_center_m` in a detailed report.
The quadriceps approach the
[patellar borders](https://www.ncbi.nlm.nih.gov/books/NBK519534/)
using the skeleton's `bone_girth`. A pair of femoral condyles and a
tibial plateau provide support around the joint independently of
muscle gain. The envelope takes the patella and medial relief from
the underlying anatomy. The patella still moves with the shin. The flat sartorius
turns inward along the edge of the rectus femoris over the adductor
longus. Its clearance depends on build, global volume and the thigh
multiplier. The quadriceps, lateral band and sartorius share a regional
reach factor from 0.85 to 1 on their intermediate guides. This brings the
paths closer at low mass without moving the insertions. Profiled thigh and
lower leg muscles also trade depth for up to 13% extra transverse width in
the free belly at low development. The reciprocal factors preserve each
section's area. The posterior thigh and calf paths
narrow their spacing on lighter builds based on the regional volume
before individual edits. The two gastrocnemius heads differ in
sweep, length and location of maximum section. The medial belly
extends lower in this default design, one of the forms described in
[this study of calf variation](https://pubmed.ncbi.nlm.nih.gov/17708559/). The two heads keep distinct origins on
the femur and overlap the proximal fan of the Achilles tendon. This
approximates a shared insertion with separate editable meshes.

Six long shin tendons and the Achilles follow paired shin and foot
guides. The Achilles approaches the tibia above the ankle. Its final
guide rotates with the calcaneus, carrying the insertion tangent with
the foot. The two cubic portions share position and tangent before
arc sampling.
The 17 stations for these routes use `s = t + 0.68 t (1 - t)`,
where `t` is the normalized ring index. This gives the ankle bend more
samples within the same rig budget. Fibre colour, contact and radius
profiles share that coordinate.

The extensor paths meet the toe tendons on the dorsum. Editing
`extensor_digitorum_longus_left.insertion_m` also moves the four
origins of `toe_extensor_2_left` through `toe_extensor_5_left`.
The hallux follows `extensor_hallucis_left`. The same holds on the
right. An individual ray's `origin_m` is relative to this junction.
The attachment centres coincide by default. The meshes remain
separately editable, with no automatic area matching after radius edits.

The humanoid skeleton uses a talus and a grouped midfoot shell carried
by the ankle. Short toe bones use rounded ends scaled to the phalanx.
Each metatarsal bows upwards, with greater rise towards the hallux.
The plantar paths follow that arch. The abductors attach to the
proximal phalanges of the first and fifth toes. The short flexor uses
one representative central slip. The arch has no load response.
There is no independent patellar tracking or guarantee against
intersections with adjacent tissues.

The [lower limb muscle tables](https://pressbooks-dev.oer.hawaii.edu/anatomyandphysiology2021/chapter/11-skeletal-muscle-anatomy/)
inform attachment placement. The [superficial rectus](https://www.ncbi.nlm.nih.gov/books/NBK539897/)
and [lateral vastus](https://www.ncbi.nlm.nih.gov/books/NBK532309/)
use separate paths so frontal prominence can vary independently of
overall mass. All profile samples and offsets are authored for Ignis.

For a bilateral study, start with `physiques.warrior` and use this
`settings.edits` object. The first pair moves the medial mass up the
thigh. The second makes the outer calf taper sooner towards the ankle.

```json
{
  "vastus_medialis_left": {"peak": 0.53},
  "vastus_medialis_right": {"peak": 0.53},
  "gastrocnemius_lateral_left": {"taper": [1.0, 1.7]},
  "gastrocnemius_lateral_right": {"taper": [1.0, 1.7]}
}
```

Omit `envelope` to see the muscle and bone layers. Include
`section_bundles` with the desired side-qualified IDs to inspect
the resulting cross sections at the start and peak of a pose.

### Costal margin and iliac crest

In the full atlas each side has six external oblique paths. They start
at different stations on ribs 6 through 11. Shorter, thinner slips near
the chest give way to broader fibres above the iliac crest. Pelvic
width, rib flare, lumbar height and the waist setting shape the fan.
The external sheet overlaps a separate aponeurosis running from the
pubis towards the lateral margin of the rectus sheath. The lower
serratus slips wrap around the thorax in the opposite direction.
The illustrations are art direction. The [layering of the abdominal
wall](https://www.ncbi.nlm.nih.gov/books/NBK525975/) informs these paths,
which group fibres rather than resolving every anatomical attachment.

Full-body `settings.flank_taper` (0 to 1, default 0.8) controls the
inward sweep of the long oblique paths between ribs and pelvis, along
with the position of the deeper wall. It is separate from `settings.waist`,
which sets overall breadth. Zero removes the added sweep. When the
iliac crest is wide relative to the waist, the paths already converge
more strongly. The additional sweep then decreases and the lower
attachments spread according to the relative widths. The ilium,
inguinal band and hip muscles continue to shape the lower transition.

The lateral edge of the latissimus responds to development between
the lumbar and humeral attachments. To change that projection without
moving the shoulder joints, set `settings.edits.latissimus_left.volume`
and `settings.edits.latissimus_right.volume` (for example, 1.85 on each).
The extra reach is bounded and falls to zero at both attachments.
The dissection and padded surface use the same underlying sections.
The visible iliac slip uses all 17 rings. The deeper internal oblique
uses 9 for display. The control budget stays the same.

Recompiling a full-body recipe without these controls applies the new
defaults. Setting both to zero removes the sweep and paired variation,
but retains the revised muscle paths and the new dorsal response.
Saved meshes keep their baked appearance.

The order from top to bottom is `oblique_external_upper`, `oblique_costal_07`,
`oblique_external_middle`, `oblique_costal_09`, `oblique_external_lower` and
`oblique_iliac`. The separate `oblique_aponeurosis` shares the abdomen region.
`serratus_costal_08` and `serratus_costal_09` belong to the thorax.
Append `_left` or `_right` for `settings.only` and `settings.edits`. For
example, to add volume only at the left iliac crest and narrow the
uppermost left oblique, pass this object in `settings.edits`.

```json
{
  "oblique_iliac_left": {"volume": 1.12},
  "oblique_external_upper_left": {"aspect": 0.9}
}
```

### Thoracic and cranial studies

The complete bilateral atlas has 354 geometric bundles. This includes
11 intercostal strips per side. Each follows the space between two
consecutive rib curves, with shorter coverage near the floating ends.
The long direction of a strip is the gap it fills. Oblique material grain
suggests the fibre direction. A strip represents a compartment, without
separate layers of intercostal fibres. The thoracic vertebrae currently
move together. These controls do not simulate ventilation.

Change `settings.regions.intercostal` for the entire group, or use
`settings.edits.intercostal_08_left` for a single strip. The serratus
and oblique attachments share rib coordinates with the skeletal compiler.
Use `settings.only` for a cutaway with the skeleton, for example
`["intercostal_07_left","intercostal_08_left","serratus_lower_left","oblique_external_upper_left"]`.
The abdominal wall, pectorals and lats will obscure some arcs in a full view.
The visibility of the costal margin through subcutaneous tissue remains a
separate surface study.

The facial atlas includes occipitalis, nasalis, levator labii and depressor
anguli on both sides. `recipe.head` deforms bone and muscle landmarks in
the same skull coordinates before jaw and neck rotations. The vault
remains partially exposed. There are no eyes, skin, scalp sheet or
expression rig in this dissection. See [head dimensions](anatomy.md#humanoid-shape).
The full dissection with visible bones uses the scene allowance of 64
clips. Isolate a subset or use a fresh scene when publishing another study.

### Surface study

See the [shoulder and axillary surface study](anatomy-envelope-diagnosis.md)
for observed intersections, posed sections and limits of the current fit.

Pass `physiques.male_standard` from `anatomy.templates` unchanged. Top-level
`envelope` changes the output to a single rigged outer surface driven by
the atlas. The dissection and the envelope are alternate presentations.
Use the bilateral full humanoid without an isolation filter or appendages.
The measurements and section report still describe the underlying
compartments. The output also reports the number of animation keys.

* For a fascia study set `envelope` to `{"fat_mm":0}`. The default
  fascia thickness is 2 mm. Choose 0.5…5 mm.
* Set `fat_mm` to 0…22 mm and use `fat_regions` to replace individual
  regional factors (0…2). At rest the defaults reduce padding on face,
  hands, feet, shins and forearms, and add padding over the pelvis.
  Thickness units refer to a stature of 1.8 m and scale with the body.
* `smoothing`, `coupling`, `slide` and `folds` are fractions in 0…1.
  Coupling transfers the change of outward support of selected muscle
  bellies. Each lateral vastus has a second surface control near its
  distal taper, so the outer belly can expand while its lower edge
  draws in. Rebuilding the envelope adds these two tracks to the rig.
  Slide transfers the bounded axial component of the movement.
  Both gains are modulated by the same regional response as resting relief.
  Folds move a narrow band at the inner elbow and knee during flexion.
* Add `skin: {}` for a 1.5 mm reference outer layer and a teal study
  material. Inside skin, `tint` is linear RGB. Colour, pores and freckles
  are independently editable. The procedural material uses a 96 mm
  repeating triplanar tile with seeded pigment, spots, recessed pores and
  branching vessels. Tune `vein_width_mm` (0.4…6), `vein_color` (0…1)
  and `vein_height_mm` (0…2) separately. Zero height leaves pigment only.
  Height controls lighting relief. It does not displace silhouette vertices.

### Paired tissue and ear controls

The `high_elf` and `warrior` entries illustrate how to vary the surface
without changing the underlying muscle inventory. To compare successive
layers, copy a physique from `anatomy.templates`, pass its `recipe` to
`anatomy.compile`, then pass the physique to `anatomy.muscles` first
without and then with `envelope`. Use separate fresh scenes for the
full dissections. The underlying height and pose are shared by both
muscle calls. The skeleton alone uses the bind pose.

* `envelope.bust` is optional. Specify all three fields together.
  `projection_mm` (10–105) measures forward reach from each side of
  the padded chest. `breadth` (0.65–1.15) multiplies the width of
  each half of the rib cage. `drop_mm` (0–45) lowers the centre from
  75% of stature. The volumes attach to the thoracic spine and join
  the tissue field before smoothing. They have no independent dynamics.
* `envelope.ear_tip_mm` (0–65, default 0) extends both pinnae outward,
  upward and back in the skull frame. It scales with `skull_scale`.
  Small extensions can disappear at the current grid resolution.
* Millimetres above are relative to a 1.8 m body. The inputs describe
  construction dimensions. The final smoothed mesh can differ.

### Adult garment fitting

An omitted `envelope.adult_pelvis` retains the neutral surface for every
physique. To add simplified adult external geometry for clothing studies,
choose one of the following objects inside `envelope`:

```json
{"adult_pelvis":{"anatomy":"penile","scale":1.0}}
```

```json
{"adult_pelvis":{"anatomy":"vulvar","scale":1.0}}
```

The optional linear scale ranges from 0.75 to 1.25. Use the shared
[pelvic shape controls](anatomy-tissues.md#optional-adult-pelvic-support)
for local dimensions and left or right prominence. Set the entire
`adult_pelvis` value to `null` to return to neutral. The compiler finds
the front of the padded pelvic surface, adds the pubic and external
volumes in its local frame and binds them with the rest of the mesh.
Choose this independently of body type. A garment can use the resulting
outer mesh as a fit reference. This is a first shape approximation with
no internal anatomy, separate dynamics, cloth solver or gameplay logic.
Choose it before fitting garments. Recompilation can change vertex indices.

### Proportions and cross sections

For a neutral study omit `envelope.skin` and keep
the fat layer. Set `settings.waist` to 0.90, 1.00 or 1.15 to compare
the same frame. The multiplier adjusts the abdominal wall paths and
the broad fascial contour. The pelvis and shoulder pivots stay fixed.
Flank sections now follow the interval between the hip and waist and
the spread of the iliac crests. Recompiling older recipes can therefore
change their waist-to-hip transition.
Muscle volume, local padding and smoothing also contribute to the
result, so a 10% change in this control is not a 10% change in girth.

With `envelope`, the MCP response includes `bind_outlines_m` for
`hips` (hip height), `waist` (66% from hip height to 0.666 of the
reference stature) and `lower_chest` (0.706 of the reference stature).
Each reports `height_m`, `width_m`, `depth_m` and `perimeter_m` of the
triangle contour crossing the anterior midline in the undeformed mesh.
The contour follows shared edges, excluding separate arm loops. If an
arm joins the trunk at the measurement level the perimeter includes it.
A missing or ambiguous loop gives null. The levels are artistic landmarks.
Use the same recipe, material and layer settings for comparisons.

The envelope compiler merges elliptical samples of the bind sections,
rigid bone samples and cavity fills on a 0.0024 body-unit grid. Interpolated
cross sections follow the live trunk, upper and lower limbs. Independent
lateral and sagittal radii moderate the support sampled from individual
muscles. The contour moves toward the support field, with bounded travel at
voids and isolated protrusions. At the trunk the grid samples the front
and rear zero crossings of the padded anatomy before contouring. Increasing
fat widens a local average of those depths independently on the two faces,
preserving broad volumes while softening small valleys. The weighting
fades near the sides, hip and neck. Between the shoulder and wrist, the
compiler slices the padded muscle ellipsoids and bony landmarks of
each arm separately. It measures their outer extent along 32 directions
per grid row. The resulting contour bridges gaps between bundles and
retains bounded grooves from the underlying field. Fat spreads the
support along the arm. The result blends into the shoulder and palm.
The forearm also carries surface controls for the brachioradialis,
pronator, radial and digital flexors and extensors. At the elbow the
arm influences blend across the bisector of the two bone axes. The
existing fold control retains its weight.

Each side measures a separate set of transverse supports for the
latissimus and teres major. Their padded outer edge guides the rear
of the armpit channel independently of the front. The same boundary
separates arm and trunk motion below the fold. Towards the shoulder
the transition widens across the deltoid. One extra control per side
rotates halfway between the scapula and humerus around the moving
shoulder centre. It also follows the rise of the highest support
among the three deltoid heads in the scapula frame. The excursion is
limited to 0.032 of stature before applying `envelope.coupling` and
vertex weights. The chest and upper arm retain local muscle drivers
within their respective shares of the blend.

The surface is built in the bind pose and deformed with the rig.
It does not refit each posed section or resolve tissue contact.
Motion can still cause local intersections, especially around flexed joints.

At lower definition, each thigh also takes the broad inner
contour from the padded adductors. A strip across the medial surface
is averaged along the leg, keeping the outside edge and knee in place.
At the ankle, each leg also samples the padded posterior
depth along its axis in the bind pose. The section follows this depth
towards the heel while preserving its front edge. A rounded rear cap
joins the sole to the calcaneus.

The contribution of local muscle detail depends on regional development
(before individual edits), `definition` and padding. Higher development
retains more relief at a given definition. Above 8 mm of local fat,
the contribution decreases gradually up to 24 mm. At 0.8 definition
or more with light padding, the full original contribution is retained.
The field blends neighbouring regions across the hips, shoulders and
elbows. Relief returns to full strength at the knee and towards the
ankle and wrist. The broad contour still follows regional mass and
thickness. These transfer curves are artistic controls. For a direct
comparison use `physiques.warrior` with `envelope.fat_mm` set to 1, 5.5
and 17 and keep `fat_regions` unchanged. The compiler no longer stamps
separate pectoral, abdominal, upper-arm or quadriceps bulges onto the mesh.
Subcutaneous fat remains a regional thickness and smoothing model with
no independently simulated mass. The umbilicus, spine, gluteal cleft,
patella and ankle retain local landmark corrections. This
is an artistic approximation and local geometry can intersect the separate
dissection. The compiler smooths the field and rebuilds distal digits as
tapered capsules. The interdigital clearance uses the grid diagonal since
even diagonal neighbours can share a surface vertex. A height mask confines
toe carving to the forefoot.
The surface component connected to the crown is retained. Shallow brow,
eyelid, nose and lip details are applied in the skull frame. Dual cell
vertices share indexed quads. Near the wrists, a local subdivision splits
edges shared by the hand triangles before diffusion. Diffusion smooths
positions and spreads ownership over four controls per vertex. The thumb
web and palm combine these weights with distance-based influences from
the metacarpals and proximal phalanges. The palm
arch and metacarpal heads follow the wrist frame. Each finger uses its
phalanges to place tapered tips, pads and creases. These surface details
do not add new joints or change the resolution of the underlying field. Skeletal motion, belly offsets
and crease controls are baked in asset space. The finite grid limits fine
detail, particularly between digits. Contact is computed in the muscle
study. The outer mesh approximates the response with skinning and a subset
of the sections. The method has no manifold guarantee, skin self-contact,
tissue dynamics, or finished face topology. Large bends can pinch or stretch
the surface. These geometric layers do not constitute a force solver.

## Growth of authored rest meshes

For an existing muscle mesh use Rust `anatomy::MuscleGrowth::deform` or
the MCP extension `anatomy.growth`. This operation takes the project's own
geometry. It does not select a physique, load a reference atlas, change the
scene or run the bundle generator described above. Supply one belly per call.
Retain the rest mesh and controls to regenerate a character without compounding
deformations.

- `positions` contains 1–131072 rest XYZ triples in local coordinates.
  `path` contains 2–64 centreline XYZ triples in the same units and frame.
  The points must advance along the chord from first to last. Use separate
  paths for branches or bundles that turn back on themselves.
- `scale` is the peak transverse linear multiplier (0.5–2). One gives rest.
  `peak` is a fraction of the chord (0.1–0.9) strictly outside the protected
  ends. `attachment` (0–0.25) is the fixed fraction at **each** end.
- Optional `mobility` is one number in [0,1] per vertex. Zero pins tendon,
  bone-facing or other constrained vertices. Missing or empty means free.
  Supply a smooth mask across the transition.
- Optional `thickness_axis` is a local XYZ direction for flat muscle sheets.
  Its transverse projection selects just one growth direction.

Each section uses a linearly interpolated centre. A cubic smoothstep rises
from either fixed end to the peak. Axial coordinates stay fixed. The result
contains only `positions`, ordered for reuse with the original triangles
and weights. Recompute normals and bounds. At fixed path, mask, peak and
attachment, offsets are linear in scale minus one, so an editor can reuse a
single displacement field for interactive adjustment.

This is a shape control in the rest pose. It cannot infer attachments, resolve
collisions, guarantee triangle orientation or predict a target mass. Review
the paths and contact surfaces before rigging or generating outer layers.

## Rest builds for an authored humanoid

`anatomy.templates` returns `builds.slender`, `builds.bodybuilder` and
`builds.orc`. These editable starting points correspond to a slight human,
a muscular human and a broad, long-armed fantasy humanoid. The recipes
contain no reference geometry. They are independent of `physiques`, which
selects the existing procedural bundle generator.

1. Place a neutral A-stance body on the ground at the origin (+Y up,
   −Z forward). Use a common full source `height` in the same units for
   every part. The controls assume a pelvis near half height, shoulders
   around 80% and arms clear of the waist.
2. Submit the recipe's `frame`, `height` and `positions` (1–131072 XYZ
   triples per batch) to `anatomy.frame`, or call
   `anatomy::RestFrame::reshape` in Rust. Apply to rest vertices, joints,
   attachment points and centreline samples consistently. Rebuild bind
   transforms, normals and bounds after reshaping. This is a spatial
   deformation of the supplied geometry, not an articulated pose.
3. Use the regional `growth` multipliers as `anatomy.growth` scale values
   on reshaped muscle bellies. Leave other regions at one and retain
   independent masks for insertions. Apply `stature_scale` uniformly to
   the assembled result once. Leg length also changes total height.
   Regenerate each build from the same source.

Frame multipliers accept 0.65–1.8. `shoulders` adjusts upper width,
`chest` adjusts upper depth, `waist`, `hips`, `neck` and `limb_width`
control regional breadth and depth. `arm_length` extends along the
vertical drop from the shoulder and `leg_length` scales the lower half.
`jaw` widens and advances the lower face. `head_forward` is a signed
fraction of source height from −0.08 to 0.10. Use one for all multipliers
and zero for forward offset for neutral proportions.

The spatial regions are soft estimates. Overlapping arms and trunk, very
different source proportions or extreme controls can distort structures.
These commands do not enforce rigid bone shape, solve collisions or
produce a playable rig. Inspect silhouettes and contacts before binding.

For a heavy fantasy build the frame also accepts four optional controls.
They default to zero so existing recipes retain their proportions.

- `head_drop` (0–0.065) lowers the head relative to the torso. Subtract
  this fraction of source stature when estimating the resulting height.
- `shoulder_lift` (0–0.05) raises the medial shoulder line into the neck.
- `arm_bulk` (0–0.65) adds a fraction of limb width around the A-stance
  arm axes without enlarging the legs.
- `stance` (0–0.09) moves each foot out by up to this fraction of the
  source stature, fading toward the hips. It shapes the rest mesh and
  does not solve a bent-knee pose.

All controls act before uniform scale. A large forward shift combined
with head drop compresses the cervical region. Inspect the jaw and
shoulder line separately from the arm silhouette.

Optional `anatomy.growth` controls for broad bellies default to zero.
`fullness` (0–1) extends peak growth over more of the path while leaving
the attachment zones unchanged. `projection` is a local XYZ vector of
length at most 0.25, measured in fractions of chord length per unit change
in scale. Its transverse component adds an outward displacement after
the radial or sheet term, under the same mobility and longitudinal masks.
For example a 200 mm horizontal pectoral path with projection [0,0,-0.1]
and scale 1.5 adds 10 mm forward at a fully mobile peak. Mirror the lateral
component for the opposite side. Author the vector in the mesh frame.
This bias is independent of the optional thickness axis and reverses below
scale one. It does not compute bone contact.

### Shoulder and sheet controls

`frame.arm_outset` is the lateral offset per elbow as a fraction of
source stature (0–0.04, default zero). It fades in from the shoulder and
continues down the forearm. Use this for an open stance independently of
arm thickness. It is a rest-space adjustment, not joint rotation. The
neck warp distinguishes posterior support from forward facial translation.
Shoulder lift acts most strongly on the medial posterior girdle.

`anatomy.growth.radial_gain` (optional, 0–1, default one) attenuates
centreline expansion before adding the projection term. For a flat fan
use a transverse path across the sheet, a small radial gain and a broad
projection away from the support. This avoids amplifying the initial
convexity as much as fusiform growth would. The projection still obeys
mobility and protected ends. Use the same path for adjacent slips when
their independently fitted axes would create discontinuous peaks.

For the external atlas study (millimetres, Z up, negative Y forward),
the heavy builds use zero radial gain on the pectoralis major and upper
trapezius. The transverse paths run from the midline toward each arm,
with lengths of 190 and 177 mm respectively times the shoulder factor.
Pectoral projection is forward, strongest on the clavicular slip and
weakest on the abdominal slip. For the upper trapezius, taper upward
motion with smoothstep over the first 85 mm above the inferior edge
and fade it toward the spine. These are authoring choices in the local
catalogue recipe. The templates alone supply frame and group scales,
without mesh-specific paths, masks or atlas geometry.

### Extended rest growth

For an elongated muscle belly, set optional `anatomy.growth.plateau`
to the fraction of the unprotected span receiving full profile weight
(0–0.8, default 0). Each ramp retains the fraction `1 - plateau` of
its former length, so an off-centre peak keeps its relative bias.
Mobility, local cross-section and radial gain still affect displacement.
For example, the atlas study uses peak 0.48, plateau 0.49, fullness 0.28
and radial gain 0.72 for both biceps heads on heavy builds. This shapes
the rest mesh only. It does not simulate activation or conserve volume.
