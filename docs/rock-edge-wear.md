# Chipped rock edges

The editable controls are described in the
[Portuguese creator guide](terrain-creator-guide.pt-BR.md#quebrar-os-cantos-das-pedras)
and [field contract](dual-contouring-rock.md#metric-irregular-edge-wear).

Both `publish_fractured_rock.settings.edge_wear` and
`terrain_workshop.operation.publication.recipe.rocks.edge_wear` are MCP-first,
optional typed inputs. There is no dedicated visual slider panel yet. Existing
`pattern.density` controls secondary fracture count; edge wear remains independent
of fracture incidence, dimensions and overall relief.

The operation adds subtractive convex-plane-pair chamfers to the source field.
Coherent width variation and compact seeded chip tents change the geometry;
finite-difference Hermite normals include those cuts. Neighboring plates and the
support core remain combined in the same field. It does not bevel every triangle
of the extracted mesh and does not repair pre-existing cracks between tiles.

Inactive/absent settings retain the old field and extractor path. Active wear is
refused by the standalone exact planar-union mode; spatially varying cuts need
the density extractor. Existing sample/output/atlas quotas still apply. Widths
smaller than two grid intervals are reported as potentially unresolved, not
silently refined. Source geometry, atlas quality and numerical manifold limits
remain distinct.

See the [static performance review](terrain-workshop-performance.md#edge-wear-review).
No new automated tests or harnesses are part of this increment.

## Native authoring observations

Direct MCP publication/capture, with identical camera/light within each pair:

- Isolated12×8m stone, seed2718, spacing0.14m: absent wear45360triangles;
  width0.3m/irregularity0.5/chip depth0.2m/seed81477 produced43400triangles,
  21668vertices,481572density samples, zero numerically degenerate faces omitted.
  The native report recorded0.715s extraction in that invocation; this excludes
  other authoring/material/render/IO work and is not a profiling/FPS result.
- Terrain24×24m crop from the highlands source, spacing0.4m,4pieces:
  absent wear17919triangles; width0.8m/irregularity0.65/chip depth0.65m produced
  18773triangles. Both used622980density samples and1135956material samples;
  both reported9numerically degenerate triangles omitted. Collision publication
  used the final geometry. No physical actor-traversal acceptance is inferred.
- Captures show additional chipped strips and irregular face boundaries. The
  terrain still exposes the pre-existing general-density faceting/junction
  limitations. Artist acceptance and manifold correctness are not inferred.

Current captures/reports/scene:
`artifacts/rock-edge-wear/{before,worn,neutral}.png`, `generation.json`,
`baseline-generation.json`, `world.scene.json`; and
`artifacts/terrain-workshop/edge-wear/{before,worn}.png`, `publication.json`,
`baseline-publication.json`, `world.scene.json`, `source.ignis-landscape`.

The terrain crop is re-authored with a finer source/lattice and its own local
fracture frame. Its before/after pair shares that frame; it is not a pixel-identical
crop from the coarser full-scene mesh. Original highlands/approved sources remain
unchanged. All work was headless, with no window foregrounding.

Release cargo check, release executable build and Clippy lib/bin completed.
Clippy denied warnings except the existing concurrent
`suspicious_assignment_formatting` allowance. The dependency future-compatibility
notice for `block` remains unrelated. Owned Rust files were formatted and the
scoped diff passed whitespace checking. No automated cases/suites were run or
created, per the user's current policy. One current release executable was reused;
parallel botany/horizon files and the user's game window were preserved.
