# Mesh projection for procedural materials

Choose **Projetar pela malha em metros** in the mesh material editor. In a procedural recipe, including a species bark recipe, the corresponding fields are

```json
{
  "mapping": { "kind": "mesh" },
  "tile_size": [0.46, 0.55]
}
```

Use an opaque tileable material. Tile width and height are in local meters before instance scaling. The renderer reads the mesh's rest positions even if the asset has separate material coordinates. Those coordinates remain available for switching back to another mapping. A single material tile can serve multiple meshes and levels of detail.

The shader projects onto ZY, XZ and XY. On both vertical planes the second coordinate points up. The fourth powers of the absolute rest face normal components determine the normalized blend. Each active projection has its own pixel footprint, view offset, height gradient and relief shadow. The distant image baker uses the same orientation and weights for surface samples, without view-dependent parallax.

## Tradeoffs

- Up to three projections contribute per pixel. Parallax and self-shadowing add work on each active plane.
- Directional patterns follow local axes. Use fiber mapping when tracking the axis of each individual stem matters more than preserving feature size.
- Blending can soften detail around diagonal faces. Hard changes in face orientation can change the blend abruptly. Local scaling, including nonuniform instance scaling and stretching after deformation, scales the pattern with the object.
- This mode needs no UV unwrap. It does not generate a unique atlas or guarantee an isometric mapping of a curved surface.
