# Posed tissue studies

Call `anatomy.templates` with `{}`. For a first study copy
`physiques.male_standard`, replace `envelope` with a top-level `tissues`
set to the value of `tissue_presets.fascia` and pass the resulting
object to `anatomy.muscles`. The native tool returns a report by default. Add
`publish` with a fresh identifier and the current revision for a static
smooth mesh. Use `anatomy.templates` to obtain both `physiques` and
[tissue_presets](../src/anatomy/tissues.json). Copy a physique's
`recipe` and `settings` and put the selected preset in `tissues` at the
top level. Omit `envelope` entirely. Omitting both returns the dissection.

The study requires a bilateral full humanoid atlas without appendages
or a bundle filter. Each publication evaluates one pose. Change
`settings.pose` and rebuild to inspect another pose. The tool rejects
`animate_to` and `muscles_only` when `tissues` is present. The existing
dissection and envelope modes retain their separate animation paths.

## Regional coverage

For the standard adult studies, pair each physique with the tissue preset
of the same name. `male_standard` starts at 20% with balanced deposition.
`female_standard` starts at 24% and `high_elf` at 21%. Both use
gluteofemoral deposition and paired chest supports. Copy the desired
`physiques` entry, remove `envelope` and set `tissues` to the corresponding
entry from `tissue_presets`. The ear extension belongs to the envelope
only. These are editable examples. The compiler does
not infer tissue choices from a name, skeleton, sex or pelvic setting.

For example, the following object can replace the entire `tissues` value
on either physique.

```json
{
  "body_fat_percent": 24,
  "distribution": "gluteofemoral",
  "bust": {"projection_mm": 47, "breadth": 1.05, "drop_mm": 16},
  "maps": {
    "fascia": 1, "deep": 1, "superficial": 1,
    "fingertips": 1, "palm": 1, "heel": 1, "breast": 1, "lateral_hip": 0.74
  }
}
```

`lateral_hip` defaults to 0. All other map controls default to 1.
The compiler reports resolved controls
under `tissues.settings.maps`. Rebuilding older tissue recipes uses
the new regional profiles. Existing baked assets stay unchanged.

| Control under `maps` | Range | Effect |
| --- | --- | --- |
| `fascia` | 0–1 | Blends from constant `fascia_mm` to a regional thickness. |
| `deep` | 0–1 | Adds the deep profile to the regional base, favoring the lower abdomen and posterior hip over wrists and ankles. |
| `superficial` | 0–1 | Tunes a separate outer profile, including posterior upper arms, medial thighs and plantar surfaces. |
| `palm`, `fingertips`, `heel` | 0–2 | Scale local superficial preferences around the carpus, distal phalanges and plantar heel. Zero removes the local preference. |
| `breast` | 0–2 | Scales extra deep and superficial deposition on the optional chest support. |
| `lateral_hip` | 0–1 | Favors the outside of the proximal thigh over the iliac crest in both adipose layers. The gradient follows the pelvis and femur before regional smoothing and volume allocation. |

The maps follow posed segment frames. The compiler blends weights across
nearby sources at reference radii of 9 mm for fascia, 26 mm for deep fat
and 19 mm for superficial fat. It applies the small palm, fingertip and
heel footprints after this step. The [plantar heel pad](https://link.springer.com/article/10.1007/s12178-026-10063-6)
is approximated by one footprint. Its internal chambers and compression
under load remain outside this model. Local preferences draw from the same
percentage budget. They have no effect on a compartment of zero volume.
Grid resolution limits fine details, especially individual fingertips.

`bust` anchors each side to the posed pectoral sections and follows the
thoracic spine. Its non-muscular core participates in the support volume
before interstitial fill. Omitting `bust` omits both cores. Projection
(10–105) and inferior displacement (0–45) use reference millimetres.
Breadth (0.65–1.15) scales the chest footprint. Each core reserves a
medial margin before fill. The lower pole rounds off below the fullest
section. The upper sections narrow and recede toward a fixed thoracic
height as drop increases. Changing drop therefore changes the slope
without moving the top attachment. The final contour also
includes fascia and regional fat. This geometric approximation omits
internal gland anatomy, gravity response and tissue dynamics.

[Ultrasound fat patterning](https://www.scielo.cl/pdf/ijmorphol/v43n1/0717-9502-ijmorphol-43-01-175.pdf#page=4)
and [thigh fascia imaging](https://pmc.ncbi.nlm.nih.gov/articles/PMC7930759/)
inform the regional distinctions. The lateral thigh has extra fascial
reinforcement. [Digital pulp anatomy](https://pubmed.ncbi.nlm.nih.gov/14758214/)
and [breast anatomy](https://www.bcrf.org/about-breast-cancer/breast-anatomy-explained/)
motivate distinct local controls. The continuous gradients and parameter
values are authored approximations. No population atlas or patient data
is loaded at runtime.

## Optional adult pelvic support

For an adult garment fitting study, select `adult_penile` or
`adult_vulvar` in `anatomy.templates.tissue_presets`. Both start at
20 percent with the same distribution. Alternatively, set
`tissues.adult_pelvis` on any full-body study. Omission keeps the neutral
surface, regardless of the physique, proportions or adipose distribution.

```json
{
  "tissues": {
    "body_fat_percent": 24,
    "adult_pelvis": {
      "anatomy": "vulvar",
      "scale": 1.0,
      "length": 1.0,
      "width": 1.0,
      "pubic_fullness": 1.0,
      "vulvar": {
        "labial_thickness": 1.0,
        "labial_spacing": 1.0,
        "left_projection": 1.1,
        "right_projection": 0.9
      }
    }
  }
}
```

| Property | Range | Effect |
| --- | --- | --- |
| anatomy | `penile`, `vulvar` | Required within the optional object. Selects the external support. |
| scale | 0.75–1.25 | Overall linear size relative to stature. |
| length | 0.8–1.2 | Extent along the local downward axis. |
| width | 0.8–1.2 | Transverse extent. |
| pubic_fullness | 0.7–1.3 | Depth of the pubic pad before regional fat allocation. |
| penile.shaft_length | 0.6–1.5 | Downward reach of the shaft from its fixed root. |
| penile.shaft_diameter | 0.7–1.3 | Cross-sectional diameter of the shaft. |
| penile.scrotal_scale | 0.7–1.3 | Linear size of the paired lobes around their attachment. |
| vulvar.labial_thickness | 0.7–1.3 | Transverse thickness of both outer folds. |
| vulvar.labial_spacing | 0.8–1.2 | Distance between the fold axes. |
| vulvar.left_projection | 0.6–1.4 | Anterior prominence of the anatomical left fold. |
| vulvar.right_projection | 0.6–1.4 | Anterior prominence of the anatomical right fold. |

Only the block matching `anatomy` is accepted. Both blocks are optional.
For example, to change shaft length while keeping the other local settings
at their defaults, use the following value of `adult_pelvis`.

```json
{"anatomy":"penile","penile":{"shaft_length":1.15}}
```

Omit `adult_pelvis` or set it to `null` to disable the entire feature.
The same object works in `envelope.adult_pelvis`. Each path places the
shared shape relative to its own support. Surface filtering, contact
and grid resolution affect the final dimensions. These ranges are
authoring limits. They carry no clinical interpretation.

All optional multipliers default to 1. The pelvic frame follows the
sacrum and uses the anterior pelvic arches' shared midline landmark.
The pubic pad also scales with pelvic width. The penile profile has a
curved resting shaft and paired scrotal volumes. The vulvar profile has
paired folds on a shared perineal support. The external volume is part
of the support count before fascia or adipose allocation. The pad can
receive regional fat while the free surfaces have limited growth.
Compare `layer: "fascia"` with the final study using the same placement
and controls. The mesh is a stylized external fitting reference. Internal
organs, fine surface detail, independent dynamics and cloth simulation
are outside this model.

## Percentage and regional distribution

Try `tissue_presets.balanced_20` in `tissues`.
To use another physique, keep its recipe and settings,
remove `envelope` and add this top-level property.

```json
{
  "tissues": {
    "body_fat_percent": 20,
    "distribution": "balanced",
    "deep_fraction": 0.4,
    "groove_fill": 1
  }
}
```

The `balanced_20`, `central_20` and `gluteofemoral_20` presets also work
directly. A percentage and manual fat thicknesses are mutually exclusive.
The same anatomy can take any distribution, independent of the template.

| Control | Meaning |
| --- | --- |
| body_fat_percent | 0–45 in the authoring model. Zero shows the fascial contour. |
| distribution | Balanced by default. Central prioritizes the abdominal and lumbar regions. Gluteofemoral prioritizes the pelvis and thighs. |
| regions | Optional base weights by zone. The profile modifies those weights. The report gives the combined values before spatial interpolation. |
| deep_fraction | Fraction of added volume in the deep compartment, 0–1. The default is 0.4. |
| groove_fill | Strength of preferential deposition in recesses, 0–1. Default 1. At 0, only regional allocation and the ordinary expansion of the contour remain. |

The compiler seals the fascia and counts occupied cells as proxy lean
volume. With mass fraction p, the target number of additional cells is
`lean_cells × (1.10 / 0.9007) × p / (1 − p)`, rounded to the nearest
cell. The density assumptions come from a conventional
[two-component model](https://pmc.ncbi.nlm.nih.gov/articles/PMC6366261/).
All added volume goes into the two visible deposits. The model does not
separately simulate visceral or essential fat, water content or organ
masses. Percentages are authoring values with no clinical calibration.

The nearest posed structures carry a deposition weight and a local
response to grooves. Regional preferences have their largest relative
effect at low total volume and gradually diminish as more areas fill.
The compiler samples occupancy near the expected advancing surface at
two different scales. A forearm-sized neighbourhood (18–27 reference mm
filter radius) responds to narrower grooves. A broader one (31–44 mm)
spans the larger sheets of the trunk. Both widen between 10 and 32
percent. The nearest posed regions set the blend, diffused across their
boundaries. Preferential filling increases from 5 to 22 percent, with
less response near bony landmarks, fingers and toes. Convex ridges can
carry thinner deposits while the fascial support stays intact.
[Regional ultrasound measurements](https://pubmed.ncbi.nlm.nih.gov/12674836/)
motivate including both upper arms and forearms. The radii, relative
weights and percentage curves are artistic choices. Changing any preference
redistributes a fixed budget across the grid. Each stage ranks exterior cells by its own
weights and share of groove filling. The superficial stage starts at the
deep boundary and accounts for the cells already occupied after contact.
The maximum local advance is 70 reference mm. Requests beyond the
available regional capacity return an error.

The report under `tissues.composition` includes the target, distribution,
split, groove control and the percentage represented by the selected
adipose boundary before contour extraction. The deep boundary includes
only its share. Exact ties and discretization can shift the included value.
Grid resolution, pose and the proxy lean volume can change the resulting
geometry. The selected percentage refers to the field before final air
sealing, contour extraction and vertex smoothing.

The profiles reflect broad [population tendencies](https://pmc.ncbi.nlm.nih.gov/articles/PMC6795075/).
[Regional gain and loss](https://pmc.ncbi.nlm.nih.gov/articles/PMC3396439/)
can differ in timing. This static model has no weight history and imposes
no universal sequence of gain and loss.

## Inspecting the volumes

Each layer includes the previous volumes and publishes its outer boundary.
All thicknesses use millimetres at 1.80 m multiplied by stature / 1.80 m.
The colours distinguish compartments in the studio.

| tissues.layer | Display | Control | Default | Range |
| --- | --- | --- | --- | --- |
| interstitial | terracotta | fill_mm | 7 | 0–14 |
| fascia | blue grey | fascia_mm | 1.6 | 0.5–4 |
| deep_adipose | amber | deep_mm | 3 | 0–12 |
| superficial_adipose (default) | gold | superficial_mm | 5 | 0–18 |

`regions` overrides local adipose multipliers from 0 to 2 by muscle atlas
zone. The report lists base multipliers before map sampling. These are separate from
`settings.regions`, which changes muscle mass. The two deposits have
independent thicknesses and profiles over the shared base weights. Both can be zero.
Manual thickness presets have no implied percentage.

To examine the [shoulder issue](anatomy-envelope-diagnosis.md), publish
the recipe with `tissues.layer` set to `fascia`, then publish the same
recipe without `tissues` at the same position with another ID. The depth
buffer reveals exposed muscle. Repeat with the same studio lighting and
camera for other layers. Only the visible side is assessed in each view.

## Geometry and scope

The input triangles follow the bone transforms and the pose sample of
each bundle after contact resolution. The atlas supplies the same ring
count, auxiliary stride and angular sampling as the dissection. A central
volume follows the spine inside the trunk to reserve visceral space.
A second core fills the neck between the anterior straps and vertebrae.
A posterior connective support follows the vertebrae between the trapezius
sheets, tapering towards the base of the skull. The latissimus sections
turn around the rib cage in the atlas itself. The rectus and its sheath
sit further back under the chest and the lumbar sheet follows the waist.
The support field uses point-to-triangle distances close to these sources,
an upwind extension beyond the narrow band, and exterior air connectivity.
A subcell safety margin protects thin structures. Each pose uses an adaptive
grid of up to 24 million samples. `cell_mm` reports its actual pitch.

A bounded local average fills recessed areas while retaining high points.
The fascial boundary grows outwards. The adipose stages diffuse regional
weights spatially and add extra material in grooves, bounded by local pad
thickness. Each operation only adds occupied space on the shared lattice.
The selected boundary is extracted with shared cell vertices and smoothed
at the scale of the grid. The published mesh contains no dermal material,
outer body profile, rig, or animation tracks.

`estimated_increment_cm3` reports approximate differences of occupied
sample counts converted to cubic centimetres before final air sealing
and meshing. The support entry includes
the cavity proxy, enclosed spaces and the sampling allowance. These are
model volumes. Subcell thicknesses are nominal field offsets. Independent
mesh extraction and smoothing can affect separation locally.

Short lateral sweeps continue the deep abdominal wall from the iliac
crest to the lower ribs. They use the same waist width as the obliques
and follow the corresponding lumbar and thoracic joints. A central
pubic support ends above the free adductors. Their proximal spread
follows the pelvis width. A paired deep support bridges from each
pelvic attachment into the femoral triangle beneath sartorius.
The upper stations follow the iliac flare and remain fixed to the
sacrum behind the inguinal band. The lower stations follow the thigh.
This deep support also applies to neutral studies.

## Contact between surfaces

For this bilateral pose model, the grid places a sample on the shared
medial plane. A partition follows that plane from below the pubic
arch to the ankles. Aligning the grid shifts its X origin by at most
half a cell, which can change the tessellation elsewhere on the body.
In front of the arch, the separation extends higher
so that raised thighs can approach the abdomen without joining across
the midline. The thigh and calf regions meet at the moving knee.
The constraint applies to the support and each subsequent layer. It
reduces growth at the inguinal fold and excludes reserved cells from
percentage allocation.
On free rows, the transverse filter treats each half as a separate
domain. Regional preferences use samples on their own side. The
interstitial and manual thickness filters continue distance into air.
The percentage model extends the same-side fascial distance through
the plane, then applies its occupancy advance to the extension. Both
transverse passes finish independently before filtering in Y and Z.
This lets the estimated front extend beyond the plane without sampling
the other leg or creating a false edge in the occupancy estimate.
The actual deposition still stops at the partition.
Rows through the common attachment retain a continuous neighbourhood.

At contact the two crossing cells share a positive midline sample.
Its distance follows the advancing surfaces, with a numerical allowance
of 0.03 cell per side at full contact. This lets the interpolated
surfaces approach within one cell without welding the two sides.
The allowance is a sampling parameter. Actual clearance varies with
the support, deposition, contour extraction and smoothing. The mass
estimate still counts whole cells. This static construction can partition
overlapping supports and does not solve soft-body contact. With adult
anatomy enabled the compiler partitions the thighs before adding the
central support. It reserves space beside the free scrotal and penile
volumes and excludes blocked cells from the adipose budget. Hip flexion
lifts those volumes heuristically. The mobile support has a separate
contact patch for the inner thighs. Its width follows the paired volumes
plus sampling clearance. It tapers with depth and distance down the thigh.
The actual central surface keeps its finer shape. Both manual and percentage
deposits slow near the patch boundary to avoid a raised rim. The vulvar
profile retains its common support without a mobile patch.

Extreme contact can deform the inner thigh contour. Grid resolution
limits narrow clefts and small folds.
The [envelope path](anatomy-muscles.md#adult-garment-fitting) uses the
same external shape in the bind pose with its own surface blend.

Both paths resolve alternating signs on a lattice face before extracting
the mesh. Four crossings on a single face would otherwise generate four
triangles sharing one edge. Protected midline samples stay exterior
during this repair. The tissue path fills a subcell gap, while
the positive-inside envelope releases a subcell contact. This can change
vertex indices even on a neutral envelope. Local smoothing of the paired
folds leaves skeletal weight diffusion unchanged. A closed mesh still
does not establish contact behavior or independent movement.

Arm bones, deltoids, arm, forearm and hand bundles carry an ownership
label along the nearest-surface distance front. Two box passes estimate
the local share of arm samples. The transition indicates competing
surfaces. Away from the shoulder attachments, the compiler reserves
air at this interface and reduces growth nearby. The shoulder cut-off
is relative to the posed humerus. A crease between two muscles with
the same label can still receive adipose. Both manual and percentage
allocation respect the clearance. The percentage model distributes
the remaining volume among eligible cells.

This cannot reopen a gap already occupied by the arm or torso support.
Within each hand, a second constraint locates the closest two distinct
finger rays using posed phalanges. It reserves air near their bisector
and can release dilation between the shafts. The constraint fades at
the proximal webs and skips rays closer than 8 thousandths of stature
times the hand scale. Subcell gaps can still disappear during extraction.
This static clearance does not solve finger collisions in a grasp.

The fascia is a common boundary over the filled support. Individual
fascial septa, sliding, compression, volume redistribution in motion and
persistent vertex correspondence remain open. A new pose may have a
different lattice, connectivity and volume.

## Comparing the contours

For the hip study, use `physiques.male_standard` with `envelope` removed
and `tissues` copied from `tissue_presets.adult_penile`. Set
`tissues.body_fat_percent` to 26. Keep the arm pose and change only
`settings.pose.hip` and `settings.pose.knee` together, from 0° to 35°,
60° and 65°. Set the camera to [0, 0.86, −1.55] looking at [0, 0.86, 0]
with a vertical FOV of 19° at 820 × 720. For an oblique view use
[0.84, 0.71, −1.30] looking at [0, 0.855, 0]. To isolate the influence
of the optional support, compare the medial thigh with a neutral study
at the same pose and percentage, omitting only `tissues.adult_pelvis`.
Use `tissues.layer` set to `fascia` to distinguish the support contour
from a ridge due to deposition. Use the same lighting for both studies.

For the 1.77 m example in the studio, use the rear camera from
[the shoulder study](anatomy-envelope-diagnosis.md) adjusted to position
[0, 1.2961, 2.5148], target [0, 1.2961, 0], vertical FOV 14.5°, and
920 × 720. Use light direction [−0.65, −0.55, −0.8], ambient 0.31
and direct intensity 0.94. With all pose angles zero, compare 8, 14,
20, 26 and 32 percent on the same `male_standard` template. For an
isolated comparison of groove filling, keep the target at 24 percent and change only
`groove_fill` from 0 to 1. To inspect the profile with the arms clear
of the lower ribs, set `settings.pose.forward` to 85 degrees and use the
central distribution. Position the camera at [2.9028, 1.1682, −0.0354]
with target [0, 1.1682, 0], vertical FOV 17.6° and 600 × 900.

For a second build with hypertrophy, use the `bodybuilder` template at
8 and 24 percent in the balanced profile. Keep all pose angles at zero.
View both legs along the Z axis to distinguish contact from occlusion.
The two medial surfaces can come closer than a single cell.
A closed mesh alone cannot distinguish a fused bridge from a clean
separation between the limbs.

## Fitted skin in a static pose

Use the same `recipe`, `settings` and tissue distribution for both surfaces.
For instance, take `physiques.female_standard` from `anatomy.templates`,
remove `envelope`, copy `tissue_presets.female_standard` into `tissues`,
then set `tissues.layer` to `"skin"`. Pass this object to `anatomy.muscles`.
Change the layer back to `"superficial_adipose"` for the matching support.
The separate `tissue_presets.skin` is a starting point for a balanced study.

The following optional `tissues.skin` object shows the defaults. Omit
it on other layers.

```json
{"thickness_mm":1.6,"tension":0.55,"regional_contrast":1.0}
```

* Thickness ranges from 0.2 to 3 reference mm, scaled by stature / 1.8 m.
* Regional contrast ranges from 0 (uniform) to 1 (full artistic map).
  At full contrast the factors are 0.65 for face, 0.75 for hands, 0.85
  for neck and breast, 0.9 for forearms, 1.1 for pelvis and feet and
  1 elsewhere. Transitions diffuse over connected mesh edges.
* Tension ranges from 0 to 1. It adds at most one local thickness
  in recesses, measured from the smoothed neighbourhood along the
  outward normal. This is a shape control without physical units.

The surface reuses the vertices and faces of the extracted adipose mesh.
Opposing samples limit outward travel across narrow gaps. Local backoff
protects triangle orientation. A fit that fails this guard is rejected.
The `tissues.skin` report includes the effective controls, source,
mean offset in world mm, number of vertices limited by contact and mesh
counts. Adipose mass and grid volume estimates exclude this mesh offset.

This is a single static outer surface with a neutral inspection tint.
It inherits defects and connections in the supporting mesh. The sampled
contact guard cannot guarantee freedom from all triangle intersections.
Changing poses requires a new bake. The legacy animated `envelope` remains
separate.

## Trunk depth in the rest skeleton

For an adult male comparison choose `physiques.male_calibrated` and
`tissue_presets.male_calibrated` from `anatomy.templates`, then set
`tissues.layer` to `skin`. Compare with the matching `male_standard`
pair. Remove the legacy envelope from the latter. Both target 20%
in the mass model. The calibrated study changes shoulder separation,
slope, rib width, waist, muscle development, tissue distribution and
groove filling together. To isolate depth, change only
`recipe.trunk_depth` on a single physique.

The optional humanoid recipe object `"trunk_depth":{"chest":0.69,"waist":0.70}`
specifies two independent front-to-back scale factors, each 0.55–1.5.
Omitting it keeps the original geometry. The profile fades in between
51% and 60% of reference stature, blends waist to chest between 63.5%
and 74%, then fades out between 80% and 88%. These stations follow
the current upright atlas. Extreme hip heights may need different
stations. Both recipe versions support this control.

The fit acts in bind space on axial and scapular bones, pivots, rib
guides, intercostal paths and muscle anchors before posing. Free limb
pivots and the authored muscle thickness controls stay independent.
The posed connective supports use the same depth profile. Ratios of
final surface depths can differ from the input factors. The original
animated envelope retains its own approximations. The reference study
is an artistic calibration for a single build, not a population average.
