# Shared broadleaf rendering

Enable **Folha larga compartilhada** in the Vegetation panel or supply the following field in the species settings for Botany generation.

```json
{
  "broadleaf": {
    "width_ratio": 0.57,
    "vein_pairs": 12,
    "serration": 0.082,
    "thickness_mm": 0.22,
    "wax": 0.47,
    "fuzz": 0.08
  }
}
```

A profile with this option treats every blade as a copy of one pinnately veined broadleaf. Use it for single-form broadleaf species. Needle shoots are incompatible. Without the field the existing template selection and leaf pattern are preserved. Regenerate the plant package after editing the profile.

The render model has unit length. Only its scale and base frame come from each organ. The plant's seed, age and number of leaves cannot change the model. Wind and contact still act at the attachment. Authoring, contact and fallback source meshes keep their lower resolution proxies. The high resolution blade is never expanded into the per-organ source mesh.

- Each vein pair adds eight longitudinal intervals with six transverse divisions. At 12 pairs the two-sided surface uses 679 vertices and 1,152 triangles. Equal template geometry from different packages reuses the same GPU vertex and index ranges and silhouette layer. Draw lists remain package-specific.
- The 256 × 256 tile and its mip chain carry pigment multipliers, roughness, height and thin-sheet transmission. Texture coordinates are derived from the unit blade before posing. The midrib and secondary veins increase optical thickness. The attenuation coefficient is artistic. Leaves transmit diffuse backlight and still occlude the background. Wax and fuzz adjust surface response. Fuzz is an optical approximation without hair geometry.
- The existing screen-space selector defaults to full geometry above 40 projected pixels of length, with a separate 120 pixel threshold in the shadow pass. Shorter copies draw two crossed, masked silhouettes using the species tint and bulk transmission. At very small sizes the selector thins the cards and compensates their area.
- When whole-plant images are available, the plant selector blends to directional images according to projected size. Image generation expands a coarse 32-triangle blade per placement to keep baking cost bounded.

Instancing saves storage and setup. Actual vertex and fragment work depends on visible copies, screen coverage and overdraw. Optical thickness is independent of the volume used by physics.
