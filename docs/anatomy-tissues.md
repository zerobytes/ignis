# Posed tissue studies

Use the [shoulder recipe](../examples/anatomy-fascia.json) with
`anatomy.muscles`. The native tool returns a report by default. Add
`publish` with a fresh identifier and the current revision for a static
smooth mesh. Use `anatomy.templates` to obtain both `physiques` and
[tissue_presets](../examples/anatomy-tissues.json). Copy a physique's
`recipe` and `settings` and put the selected preset in `tissues` at the
top level. Omit `envelope` entirely. Omitting both returns the dissection.

The study requires a bilateral full humanoid atlas without appendages
or a bundle filter. Each publication evaluates one pose. Change
`settings.pose` and rebuild to inspect another pose. The tool rejects
`animate_to` and `muscles_only` when `tissues` is present. The existing
dissection and envelope modes retain their separate animation paths.

## Percentage and regional distribution

Try the [20% study](../examples/anatomy-composition.json) in
`anatomy.muscles`. To use another physique, keep its recipe and settings,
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
The broad contour is estimated from local fascial occupancy. Recessed
sites reach their deposition threshold earlier, especially around the
trapezius and latissimus. The effect increases from 5 to 21 percent,
with a weaker response over distal and bony landmarks. The neighbourhood
widens further from 19 to 34 percent. Convex ridges can carry thinner
deposits while the underlying fascia stays intact. These curves and
their transition points are art controls. Changing any preference
redistributes a fixed budget across the grid. The deep and final
boundaries use two thresholds in the same ordered set of exterior cells.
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
zone. The report lists the effective multipliers. These are separate from
`settings.regions`, which changes muscle mass. The two deposits have
independent thicknesses and a shared distribution. Both can be zero.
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

This first pass targets the shoulder, axilla and trunk. Nearby surfaces
can join at contact or below grid resolution, particularly at the fingers.
The fascia is a common boundary over the filled support. Individual
fascial septa, sliding, compression, volume redistribution in motion and
persistent vertex correspondence remain open. A new pose may have a
different lattice, connectivity and volume.

## Shoulder comparison

For the 1.77 m example in the studio, use the rear camera from
[the shoulder study](anatomy-envelope-diagnosis.md) adjusted to position
[0, 1.2961, 2.5148], target [0, 1.2961, 0], vertical FOV 14.5°, and
920 × 720. Use light direction [−0.65, −0.55, −0.8], ambient 0.31
and direct intensity 0.94. With all pose angles zero and a 20% target,
compare groove_fill 0, 0.78 and 1. All three gave the same grid
increments rounded to 10,129 cm³ deep and 15,194 cm³ superficial.
The intermediate setting retained more of the scapular landmark.
A small focal depression between the shoulder blades at 8% and the
nape contour still need review against the underlying anatomy.
