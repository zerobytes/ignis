# World-prepared botanical moss

Moss can be prepared **after** placing, rotating and uniformly scaling a tree in
an authored world. This is an explicit paused-editor/build operation. Gameplay
loads the resulting static coating mesh and material; the render loop does not
resample the habitat, cast ecological rays or regenerate the coating.

The botanical source retains its species/seed, growth model, moss response and
coverage settings. World preparation derives a separate coating from the actual
wood/foliage meshes. It never replaces their geometry. The existing local moss
mode remains available.

## Editor workflow

In Vegetation, open **Preparar musgo no mundo**:

1. Set the long-term world environment and save it for the selected source or
   all botanical sources with moss. This opts them into world preparation.
2. Place wood and foliage instances together. Rotation/scale belong to the
   instance, rather than to the species definition.
3. Click **Preparar vegetação do mundo**, or supply the wood/foliage instance IDs
   and prepare one placement. The optional instance environment overrides the
   complete default environment, for example with the terrain height at a tree.
4. Use **Validar preparação para exportar o mundo** before an export/build.

An explicit preparation also discovers new instances of each configured wood
asset. It pairs foliage by identical placement. Ambiguous foliage requires an
explicit target. Instances with no matching foliage can prepare from wood alone.
Registered targets retain their chosen foliage and environment override.

Moving a prepared tree should move wood, foliage and coating together. Editor
changes mark the preparation stale; they do not generate another mesh. Inspection
also compares source, actual geometry/material and placement fingerprints.
Preparation updates only changed results. Saving an unfinished editor scene is
allowed; the explicit ready gate rejects pending preparation.

**Voltar ao musgo local** removes the world preparation records and registered
clone coatings, and restores a source-local coating on the canonical plant. It
keeps the wood and foliage meshes/instances.

## MCP operations

Use the `botany` tool with an `operation` payload:

```json
{
  "kind": "set_world_moss_environment",
  "prefixes": ["tree"],
  "environment": {
    "humidity": 0.7,
    "rainfall": 0.8,
    "sun_exposure": 0.8,
    "sun_direction": [0.7, 0.7, 0.2],
    "up": [0, 1, 0],
    "ground_height_m": 0,
    "base_moisture": 0.85,
    "base_falloff_m": 2,
    "wind_exposure": 0.2,
    "ambient_light": 0.25
  }
}
```

`sun_direction` points **toward** the representative long-term sun; it is not the
current rendering light. `ground_height_m` is the plane coordinate along the
normalized world `up` vector. A terrain/world authoring step can sample height,
biome and moisture and supply a complete `environment` per target. This feature
does not automatically query arbitrary scene terrain, neighbouring blockers or
weather. Self-shading uses the selected tree's wood and optional foliage only.

```json
{
  "kind": "prepare_world_moss",
  "targets": [{
    "prefix": "tree",
    "wood_instance": "copy_wood",
    "foliage_instance": "copy_leaves"
  }]
}
```

Targets optionally include `environment`. An empty `targets` list prepares all
registered and newly discovered placements of world-configured sources. Empty
`prefixes` selects all sources for environment, inspection and clear operations.

```json
{"kind": "inspect_world_moss", "require_ready": true}
```

The ready gate reports an error if any selected world coating is pending. Plain
inspection reports per-placement status/reasons without generation or mutation.
`clear_world_moss` returns selected sources to local mode.

## Coordinates, persistence and reuse

Preparation transforms world up/sun/ground into the instance's local frame.
Uniform scale is applied before sampling and removed from the final geometry;
material coordinates retain the metric preparation domain. Patch width, relief
height, texture scale and moisture falloff therefore keep their world sizes even
when a smaller tree instance is used.

The scene stores placement snapshots, input/source/result fingerprints and
prepared coating assets. Equivalent local geometry/environment/scale shares the
same in-memory derived geometry. Changing only material settings can reuse the
geometry and replace its material. Each instance owns its coating ID/transform,
while wood/foliage remain shared. This is content reuse, not a promise of reduced
serialized scene size or a persistent disk cache across unrelated scenes.

Standalone `.ignis-botany` save/load clears placement preparation records. The
source can be placed in another world and prepared again; a saved world scene
retains its prepared results and is immediately renderable after loading. Species
inference and the stored species DNA exclude world preparation context.

Source regeneration (including growth/age edits) invalidates preparation. The
world mode is a static snapshot: attached, rigged or animated instances are
rejected. Return to local mode before a botanical deformation laboratory session.
Dynamic moss growth, arbitrary deformation and runtime weather response are not
implemented by this stage.

## Native authoring example

`python3 scripts/author_world_moss.py` creates the current asset in
`artifacts/world-moss/current.scene.json` and inspection images. It uses the
compact native habitat scaffold, not a replacement for the complete ancestral
showcase. Four placements share wood/foliage assets; one has a different scale,
one receives a rotation edit, and a raised terrace provides a sampled ground
height override. `authoring.json` records preparation/cache/status results and
scene reload readiness. It is an authoring tool, not an automated test harness.

Recipe 34 and Scene 138 carry the optional world preparation data; replay version
148 follows the scene change. Botanical Source 9 and protocol 5 are unchanged.
Older sources keep their existing local behavior. Release compilation and native
MCP authoring are separate from artistic acceptance and runtime FPS measurement.

Current native run (`28477069c793f2c0`): three orientations/scales generated
coatings; the raised placement reused equivalent geometry. After the rotation
edit only that placement regenerated and the other three remained ready. The
saved scene reopened with all four ready; standalone source save contained zero
prepared placement records. Images were inspected directly. This establishes the
authoring/persistence flow, not an FPS result or acceptance of the full tree art.

For an interactive review with the complete existing ancestral tree, use
`python3 scripts/author_world_moss_gallery.py --open`. It preserves the prior
scene and writes `artifacts/world-moss-gallery/current.scene.json`. Two copies
share the wood/foliage and have independent world-prepared coatings at 0 and
120 degrees. The review window starts with native mouse/WASD inspection flight;
Space/C move vertically and Shift increases speed. Its inspection player is
session-only and is not written into the saved asset.

The static coating compiler discards only faces whose final f32 area is exactly
zero after clipping, cushion displacement and scale conversion. Refining a thin
border can otherwise produce a valid intermediate triangle which collapses in
the stored representation. Small nonzero-area faces and legacy botanical bakes
are retained; bark geometry/material coordinates are untouched. A completely
unrepresentable coating remains an error rather than silently dropping coverage.

Complete-tree authoring run (`bc2af18466a84d05`): both world coatings prepared
successfully; final f32 regularization omitted 2 and 4 zero-area faces. The
complete comparison was saved, overview/base images inspected, and the native
window reported inspection flight active with mouse/WASD, 12 m/s movement and
45 m/s fast movement. No runtime FPS measurement is claimed.
