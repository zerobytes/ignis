# Full botanical snapshot for Unreal

The exporter packages the current tree for a local, cross-engine performance
comparison. It retains every source triangle, its winding, positions and smooth
normals. This is a static snapshot: Ignis growth, pruning, fire, wind, seasons and
plant simulation do not transfer to Unreal.

```sh
cargo build --release --example export_botany_glb
target/release/examples/export_botany_glb \
  artifacts/moss-layer/current.scene.json ancestral_study artifacts/unreal-tree
```

The output directory is replaced in place for this specimen. It contains:

- `ancestral-tree.glb`: wood, leaves and the separate physical moss layer.
- Four 1024×1024 PNGs: the native fixed color and response fields for bark/moss.
  Color is sRGB; response is linear RGBA = roughness, metalness, AO, height.
- `export.json`: source versions, part counts, transforms, source camera/light,
  chart parameters, limitations, and an FNV-1a fingerprint of ordered triangle
  positions. The fingerprint describes geometry, not a security guarantee.
- `import_unreal.py` and `sampling.ush`: Unreal Python material importer and HLSL.

## Import

Keep these files together. In the target Unreal 5.8 project, enable the Python
Editor Script Plugin if necessary and use **Tools → Execute Python Script** to
run `import_unreal.py`. It imports into `/Game/IgnisTreeComparison`, creates three
materials and assigns them. If that directory already exists it stops to
preserve existing content. Change `DEST` deliberately for another destination.
The script does not edit a map or change project rendering settings.

**Importing only the GLB does not reproduce the appearance.** Its glTF materials
are placeholders; vertex colors carry shader data. The Python step is required.
The importer configures Interchange before geometry import: separate meshes,
full precision UVs, original normals, no collision generation, no lightmap UV
atlas, no triangle removal and Nanite disabled. Textures and custom materials
are then imported and saved. Partial failures leave the new destination for
inspection; they never delete existing assets automatically.

Place all three meshes at a shared origin and scale 1. Interchange handles glTF
metres/Y-up to Unreal centimetres/Z-up. The native coordinates are retained in
UV channels for the shader. The wood uses eight UV sets; use full precision.
Wood vertices are expanded at triangle corners to retain coherent independent
charts. This increases vertex storage; no triangle is added or simplified.

## Appearance conversion

The bark retains six independent chart projections, chart blend weights,
current surface maturity, source tile size, tint and bump height. The moss
retains source-rest triplanar coordinates, normal-based weights, the same
three-sample stochastic tiling/hash/rotations and height-aware blend, its own
material maps, and the intrinsic 40% darker rim. Moss remains separate geometry.
All PBR channels use the same stochastic sample weights.

This is an appearance bridge, not the native Ignis shader running in Unreal.
Chart selection and weights are sampled at face corners and interpolated,
instead of performing a vascular nearest-segment search for every shaded pixel.
Evolution gain is averaged across charts. PNG and Unreal vertex-color
quantization, texture compression/filtering, surface-gradient bump and lighting
introduce differences. The export currently requires fixed tiles and rejects
legacy moss embedded directly in bark. It does not bake directional lighting
into base color. There is no pixel-equivalence claim.

## Current specimen and comparison

The source tree has 7,798,753 triangles: wood 1,502,723; leaves 3,560,448;
moss 2,735,582. Source vertices total 4,122,328; chart seams increase exported
vertices to 7,874,411. The GLB is about 699 MiB. This is the full close-up tree,
not the reduced catalog/browser preview.

For the first comparison leave Nanite disabled and use one tree, no collision
or gameplay tick. Match the camera framing and **2085×1474 internal rendering
resolution**, 100% screen percentage and a fixed exposure as closely as possible.
The recorded source camera is `[9,7,16]`, looking at `[0,4,0]`, vertical FOV 45°.
The installed glTF importer maps coordinates to `(x,z,y)*100`, giving eye
`[900,1600,700]` and target `[0,0,400]` in Unreal centimetres. Horizontal FOV is
approximately 60.7° at that aspect ratio. Do not compare a small editor viewport
or upscaled output to native full-resolution rendering.

After import/shader compilation settles, inspect `stat unit` and `stat gpu` in
Standalone Game, with VSync/FPS caps disabled for that comparison. Record frame,
GPU, game and draw times, resolution, lighting/shadow/GI settings and the active
material. Then measure a separate Nanite-enabled configuration. Nanite changes
submitted geometry and is a useful optimized-Unreal comparison; report it
separately from the original triangle path. A second constant-material run can
help separate geometry cost from appearance shading.

Even with the same source geometry/maps, the converted chart shader performs
less per-pixel anatomical work. A speedup there cannot, by itself, quantify a
pure graphics-API or geometry advantage. Unreal lighting/GI is also a different
render workload. The earlier Ignis measurements remain in
[moss-scene-cost.md](moss-scene-cost.md).

## Isolated viewing project

The requested independent blank project is at
`/Volumes/Zero/EpicGames/Unreal Projects/IgnisTreePreview/IgnisTreePreview.uproject`.
It uses the installed Unreal **5.8.4**, without copying LandOfChaos or its content.
The only scene content is the imported tree, a plain floor, movable sun/skylight,
sky atmosphere, fixed exposure, PlayerStart and two viewing cameras.

Reopen its game view with:

```sh
python3 scripts/open_unreal_tree_preview.py
```

Use `--editor` to open the same project in the editor. The native FPS/unit overlay
is enabled by the game launcher. The initial view comes from the full-tree CameraActor. The game launcher then
activates Unreal's native debug/spectator camera so the user can inspect freely;
`--fixed-camera` retains the presentation shot. Interactive launches omit
`-unattended`; `-Silent` and Slate notification suppression remain enabled.
Click the game window, move the mouse to look, use W/S to approach/back away,
A/D to strafe, Q/E to move vertically, and the wheel to adjust flight speed.
Comma/period change the FOV; Backspace toggles the debug camera instructions.
The map also contains `Ignis close comparison` for a later matched framing run.
Free movement and rotation were exercised directly in the native window: W
changed the camera location from `[6500,-10500,3600]` to approximately
`[6253.5,-9888.2,3308.3]`, and mouse motion changed orientation. The instructions
were hidden afterward and the game remained open.
The blank scene is a viewing setup, not a plant gameplay integration.

For another new empty destination, `scripts/create_unreal_tree_project.py DIR`
creates the module-free project/configuration. Import the exported package, then
run `scripts/setup_unreal_tree_scene.py` with the editor's Python API. The scene
script refuses to replace an existing map unless its explicit `UPDATE` flag is
provided; updates reuse uniquely named preview actors. The importer likewise
has explicit `run(resume=True)` for finishing its own interrupted destination.
Successful geometry is saved before material generation, so resuming does not
repeat the large import. Existing unrelated destinations remain protected.

The viewing scene uses Lumen software tracing with mesh distance fields,
virtual shadow maps, TSR at 100% internal screen percentage, a 50,000 lux sun,
fixed exposure bias -14, and cached-lighting pre-exposure EV14. These outdoor
lighting settings improve visibility; they do **not** reproduce Ignis light
intensities. The source geometry and procedural-map conversion are unchanged.

## Validation status

The Rust exporter compiles and has run on the complete saved specimen. The GLB
structure and counts were inspected directly; it records a fingerprint of
source triangle positions. The Python import was executed in Unreal and API
compatibility problems were corrected: reflected custom structs use property
setters, masks use their unnamed input, and editor-only mesh subsystems are
optional in commandlets. Resume preserves already imported textures and meshes.

The three meshes and converted materials are saved in the isolated project,
`TreePreview.umap` was authored and opened in native `-game` mode, and the final
frame was visually inspected. Its native overlay showed approximately **40–55
FPS at 1600×900 internal resolution**, full-tree framing, Nanite off, after
loading and distance-field construction. This is a live observation, not a
computed average or a controlled same-view comparison. CPU/GPU contention from
other applications and capture overhead were not isolated. No speedup factor
versus Ignis is established. An initial capture with a wrong camera and missing
Lumen prerequisites was discarded.

Current launch details and authoring transforms/bounds are in
`artifacts/unreal-tree/launch.json`, `unreal-scene.json` and
`runtime-observations.json`; logs use stable current filenames in that directory.
No automated test or harness was created or run. User visual acceptance and a
matched-close-view performance comparison remain separate follow-up gates.
