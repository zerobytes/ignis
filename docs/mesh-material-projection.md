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

## Adaptive material generation

In the mesh material editor, choose a procedural preset, enable **Projetar pela malha em metros**, then **Adaptar à geometria**. Edit the runtime recipe before baking a fixed tile. Turning off mesh mapping removes the adaptive settings. Existing recipes without `adaptive` keep their original behavior.

For MCP use the `material` command. To inspect without editing, pass an operation like

```json
{"kind":"analyze_mesh","asset":"stone","offset":0}
```

The response contains up to 128 consecutive source vertices, a nullable next offset, the number of vertices with thickness samples, settings and the projection frame (matrix columns). Optional `settings` overrides the asset settings for this query. Each page runs a fresh analysis. For bulk use, call `materials::adaptive::analyze(&geometry, settings)` directly. The vertex fields are independent of percentage gains. The parallel `masks` array contains effective dirt, wear and sharpening after gains, in shader order.

To generate, take the recipe returned by `{"kind":"inspect","asset":"stone"}`, set the following fields and submit the complete recipe through `material` operation `generate`. Use an existing asset ID. An empty adaptive object selects the defaults shown here.

```json
{
  "mapping": {"kind":"mesh"},
  "adaptive": {"dirt":85,"wear":80,"thin_mm":50,"stretch":80,"align":true}
}
```

Dirt, wear and stretch are percentages from 0 to 100. The thin threshold is 1 to 65535 local millimeters. Both runtime and fixed tiles receive the response after sampling. Saving a material preserves the settings. Applying it to another mesh computes that mesh's masks. A standalone 2D tile has no mesh response.

### How to read the fields

- Shared, oppositely directed indexed edges contribute signed dihedral angle times edge length. Positive bends are convex with outward winding. `curvature_per_m` estimates signed mean curvature over one third of incident triangle area. `concavity` and `convexity` separately retain negative and positive bend magnitudes, normalized by matched edge length and saturated. Split seams, nonmanifold edges, reversed faces and uneven tessellation can change the result.
- `thickness_m` averages first inward ray hits from incident face centers, weighted by face area. A small scale-dependent origin bias avoids self hits. Null indicates no usable hit. Open shells may miss, nearby disconnected parts can intercept rays and sub-bias sheets can disappear. This is directional thickness, unsuitable for structural measurements.
- `normal` is area weighted. With alignment enabled, the horizontal direction least represented in the face normal tensor becomes projection X. Nearly isotropic meshes keep their axes. `tangent` projects this axis onto the local tangent plane. The shared frame preserves phase across triangles. It does not trace curved fibers.
- `area_ratio` compares authored 3D material area to geometric area. `distortion` measures departure from unit scale using both singular values of the triangle mapping, including area-preserving stretch. Without a chart these are one and zero for used vertices. `projected_area_loss` estimates the fractional area lost by the metric planes using fourth-power blending. The larger loss, scaled by stretch, shifts the blend towards eighth powers of the relative normal components. This suppresses grazing projections but cannot eliminate distortion at equal angles.
- `dirt` favors recesses and upward faces in local +Y. `wear` favors convex bends and thin sections. Filtered tile height breaks up both masks. Dirt darkens and warms the color, increases roughness and height, and reduces indirect light. Wear brightens, polishes and lowers the surface. These are static artistic estimates. No contact history, particle deposition, water flow, erosion or visibility integral is simulated.

The renderer caches projected positions and masks by geometry identity and settings. A change can rebuild a triangle acceleration structure and cast one ray per face synchronously. Very coarse meshes interpolate over broad regions. The adaptive height uses screen derivatives after composition, including when the tile requests pixel filtering. Parallax traversal and relief shadows still follow the underlying tile. Displacement baking uses the combined height at source vertices and recomputes masks on the resulting geometry. Deformation, instance scaling and world rotation do not update the rest analysis.

## Distributing materials over a mesh

Choose an opaque procedural base in the mesh editor. Enable **Projetar pela malha em metros** and **Adaptar à geometria**, then click **Musgo nas fissuras**. Open **Camada 1** to adjust the rule, texture size and relief. **Adicionar outro material** applies another preset. Removing a layer leaves the base in place. Turning off adaptation clears the layers. For a fixed base, return to runtime mode to edit its recipe.

The same operation is available through MCP. Replace `stone` with the mesh asset ID.

```json
{"op":"material","operation":{"kind":"add_coating","asset":"stone","preset":"moss"}}
```

This switches the recipe to mesh projection and enables adaptive settings if needed. The operation returns the complete recipe. Use `material.generate` with the edited recipe for a custom layer or to change ordering. To put a second material on upward faces, for example, use

```json
{"op":"material","operation":{"kind":"add_coating","asset":"stone","preset":"ceramic","rule":{"recess":0,"shelter":0,"upward":100,"ridge":0,"low":0,"spread_mm":0}}}
```

Each of the two optional entries in `recipe.coatings` carries an independent opaque runtime `program` with mesh projection, bump relief and its own seed, tile size and surface channels. Nested coatings, adaptive settings on the child, fixed child tiles and per-instance child variation are rejected. The base tile may be fixed. Library files preserve the recipes. A new target mesh supplies fresh masks.

### Distribution rules

The tool computes one influence score per layer and vertex. Each signed weight ranges from −300 to 300 percent. Omitted values use the fissure preset. Set unwanted terms to zero.

| Field | Default | Input |
| --- | ---: | --- |
| `recess` | 115 | Inward bends |
| `shelter` | 120 | Nearby surface blocking outward rays |
| `upward` | 8 | Positive local Y component of the rest normal |
| `ridge` | −80 | Outward bends |
| `low` | 0 | Relative depth below the top of the local bounding box |
| `spread_mm` | 245 | Distance over which a unit score decays to zero along connected edges |

Shelter uses eight inclined rays per face, up to 0.75 local meters. Hits nearer the face count more. The tool averages by area at shared vertices. It uses only the target mesh, so surrounding objects, sunlight, humidity and time do not enter the calculation. The weighted sum is clamped to 0–1. Each vertex keeps the strongest score reaching it along mesh edges after linear distance decay. Zero spread disables this step. Disconnected surfaces can shelter one another but cannot exchange influence by propagation.

The renderer interpolates the scores, then uses the coating's own filtered height to make irregular boundaries. `threshold` controls the onset, `softness` sets the transition half-width, `breakup` sets height influence and `strength` limits coverage. A zero score always gives zero coverage. Later layers cover earlier ones. Color, roughness, occlusion, metalness and emission blend together. Relief adds in meters above the base. Base parallax and relief shadows do not trace the coating. This is a static material effect. Only a separate displacement bake changes vertices.

Use `material.analyze_mesh` to inspect `vertices[].shelter` and the parallel `coating_scores` pairs before pixel-level breakup. Unused slots are zero and uncoated assets return null for the score array. Scores use 8 bits per vertex in ordinary mesh streams and 7 in static clusters. Sparse triangles can smear boundaries, split seams break propagation, and a crack painted only in a texture has no geometric recess. Large meshes can incur a synchronous cost when changing the rule. Adjust the threshold or strength first when tuning coverage.

See [surface fields and solid patterns](material-fields.md) for reusable node graphs, coating bindings, 3D veins and rings, and sampling points by surface density.
