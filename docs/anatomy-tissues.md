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
The presets are authoring choices without a body fat percentage calibration.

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
