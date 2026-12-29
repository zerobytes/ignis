# Surface fields and solid patterns

A material can own one ordered graph under `recipe.fields`. The same graph runs on different rest meshes. Only its parameters and bindings travel with a saved material. Original coating rules remain available wherever an output is unbound. Existing recipes can omit the entire field.

## Authoring

In the mesh material library, edit a runtime recipe, choose **Projetar pela malha em metros**, **Adaptar à geometria**, **Campos de superfície e volume**, then **Usar grafo**. Start with **Criar grafo de depósitos em fendas** or add a source. An arrow selects an earlier node by index. Use **Ver** and apply the material to inspect a node as a grayscale surface under scene lighting. Return **Inspecionar** to **Padrão** and apply again to restore the composite before saving or baking displacement. Preview is a recipe setting and travels with it.

The deposits graph combines local concavity and shelter, subtracts convexity, spreads over 245 mm, adds a broader diffused component and gates it with 3D noise. Regional deposits drive dirt. The final mask drives coating A if present. Add a moss coating to see growth in the sheltered regions. Replace that coating to reuse the same mask for a different material. The editor exposes the ordered node list, inputs and output bindings. Graphs can also be transferred independently via MCP.

## MCP

Use the `material` tool on a procedural mesh asset in a paused local editor. Substitute the actual asset ID. This example builds a recess mask, a broad stain and a continuous mineral pattern.

```json
{
  "operation": {
    "kind": "set_fields",
    "asset": "stone",
    "fields": {
      "nodes": [
        {"op":"source","signal":"concavity"},
        {"op":"source","signal":"shelter"},
        {"op":"add","a":0,"b":1},
        {"op":"source","signal":"convexity"},
        {"op":"subtract","a":2,"b":3},
        {"op":"spread","a":4,"radius_mm":245},
        {"op":"diffuse","a":5,"passes":4},
        {"op":"max","a":5,"b":6},
        {"op":"noise","scale_mm":900,"seed":73},
        {"op":"ramp","a":8,"low_milli":60,"high_milli":530},
        {"op":"multiply","a":7,"b":9}
      ],
      "dirt":6,
      "coatings":[10,null],
      "volume":{"pattern":"veins","axis":[1,2,0],"period_mm":750,"width":12}
    }
  }
}
```

* `set_fields` sets mesh mapping and enables adaptive analysis. Use `fields:null` to clear the graph and keep the underlying adaptive recipe. The response contains the full recipe. Use `generate` to apply a complete recipe and `save` / `load` to reuse a material file. Fixed base tiles retain their separate graph.
* `{"kind":"analyze_mesh","asset":"stone","offset":0}` returns a page of up to 128 vertices. `fields[node][local_index]` holds raw output before clamping, `masks` and `coating_scores` hold effective outputs before packing. The preview takes over the first mask. Each request evaluates the mesh again.
* `{"kind":"scatter_field","asset":"stone","node":10,"count":64,"seed":17}` returns up to 512 local points per request. Each carries a source triangle, barycentric weights, position, interpolated normal, gradient and density. Sampling integrates clamped linear density over triangle area. Zero total mass returns no points. This read-only operation creates no actors or particles. The seed and source triangle order determine placement. There is no minimum spacing.
* `preview`, `dirt`, `wear`, `stretch` and each of the two `coatings` entries accept a zero-based node index or null. Bindings replace the corresponding effective value, clamped to 0..1. Layer coverage still applies its threshold, softness, breakup and strength. The [adaptive projection](mesh-material-projection.md) describes packing, channel response, displacement and limitations.

## Node reference

| Operation | Inputs and units |
| --- | --- |
| `source` | `signal` selects `concavity`, `convexity`, `curvature` (signed 1/m), `thickness` (m, zero on miss), `thickness_hit`, `shelter`, `dirt`, `wear`, `distortion`, `area_ratio`, `projection_loss`, `normal_x/y/z`, `tangent_x/y/z`, `relative_x/y/z` (bounds normalized per axis), or `axis` (position along the projection frame X axis in m). Use a single component such as `normal_y`. |
| `input` | `channel` selects an external array. The material renderer uses `default_milli` divided by 1000. |
| `noise` | `scale_mm` and `seed` define a continuous value field sampled at vertices. |
| `add`, `subtract`, `multiply`, `min`, `max` | Node indices `a` and `b`. |
| `invert`, `normalize`, `gradient` | `a`. One minus the input, whole-mesh min/max normalization (constant maps to zero), or magnitude of the area-weighted surface gradient per metre. |
| `power`, `ramp`, `curve` | `a` plus `percent` for the exponent on a nonnegative base, increasing `low_milli` and `high_milli` for a smooth threshold, or five `points` in percent linearly interpolated at quarters of the unit interval. |
| `diffuse`, `dilate`, `erode` | `a` and `passes`. Half-step inverse-edge-length averaging, maximum or minimum over each one-ring. Physical extent varies with tessellation. |
| `spread`, `distance` | `a` and `radius_mm`. Maximum clamped influence minus edge-path length divided by radius, or distance in metres to a vertex reaching `threshold` percent, capped at radius even on disconnected components. |

Nodes reference only previous nodes. Limits are 32 nodes, 32 Mi scalar samples and 64 neighbourhood passes, charging eight per spread or distance. Isolated or unwelded islands keep independent neighbourhoods. The global frame, bounds, normalization and occlusion probes can still depend on other components. Diffusion and edge-path distance approximate regional structure. Subtriangle detail belongs in the fragment pattern or coating tile.

## Solid domain

`volume.pattern` accepts `veins`, `rings`, `strata` or `grain`. The renderer evaluates 3D noise and a warped phase at the interpolated metric position. Rings use distance from the specified axis through the origin. Strata use a smooth periodic profile. Grain uses the fine noise band. The footprint fades fine detail toward a mean. Rust sampling uses the same formulas for displacement and distant material images. CPU and GPU floating point and footprint estimates can differ.

Specify a nonzero integer `axis`, `period_mm` (1..65535), `seed` (0..65535), phase `warp` (0..255 percent), band `width` (1..100 percent for veins and rings), `strength`, linear RGB `color`, `roughness` (20..100), `height` and indirect visibility `ao` as percentages. Optional `mask` values 0 through 4 select effective dirt, wear, stretch, coating A or coating B. Coating slots can carry masks even without a layer. The volume is applied after adaptive shading and before coatings. Height uses the base recipe depth. Displacement samples source vertices and still rejects inverted triangles. Preview disables displacement.

For pieces cut from one solid, retain the original 3D coordinates for every vertex in `geometry.material_coordinates`, including interpolated coordinates on new cut faces. Set `source_domain:true` on all pieces. This selects that domain for the metric tile, volume and node noise and suppresses independent principal-axis realignment. Missing coordinates reject the edit. Keep the same period, origin, axis and seed. UV charts or independently centered coordinates cannot reconstruct a missing shared volume. Geometry-dependent masks, normals and bounds may change at a cut. The feature does not fracture geometry.

## Runtime consumers

`materials::fields::Graph::deposits()` creates the editor preset. `Graph::evaluate` runs a single evaluation. For repeated queries, construct `materials::fields::Surface::new(&geometry, &graph, settings)` once to retain the geometric analysis. Pass vertex-order slices to `surface.evaluate(&[&wetness])`. Use `surface.gradient` for vector output and `surface.scatter` for area-weighted points. Recreate the surface and remap or reset external state when topology changes.

`surface.advance(&mut wetness, &exposure, deposit, loss, dt)` integrates a bounded reservoir for constant rates per second over a caller-supplied step. The gain is deposition times clamped exposure times remaining capacity. Loss is proportional to the current value. The caller owns state, time and persistence. This Rust path allows gameplay data to enter graph evaluation. The static mesh renderer uses authored input defaults and has no automatic weather, contact or save-game connection. Shelter, dirt, wear and accumulation are artistic estimates. The mesh alone cannot establish age, humidity, species, material identity or physical erosion.
