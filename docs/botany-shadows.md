# Botanical shadow participation

A plant can cast directional shadows and receive them independently. Both are
true by default; disabling casting retains shadows from other objects on grass.
This changes lighting, not growth, geometry, collision, wind or ambient occlusion.

Implementation plan / static cost review: reuse material state for all generated
parts (including flowers/fruits and LODs), omit defaults on disk and preserve
procedural palettes/maps during edits. Reject nondefault state in older recipe /
scene versions. Filter casters in per-view CPU submission even with visibility
culling disabled; retain a fragment guard. Use unused attenuation.w bits in the
existing GPU material layout, avoiding new buffers or vertex channels. Receiving
off skips directional shadow-map sampling, leaving material microrelief/AO intact.
Object impostors with nondefault participation use source geometry until their
atlas supports these flags. No per-frame botanical regeneration is introduced.

No automated tests, test cases or harnesses are added. Validate with compilation
and direct MCP/render use, persistence and visual inspection. Triangle/draw
omission alone is not a measured FPS improvement.

## Authoring

In Vegetação → Sombras da planta, toggle **Projetar sombras** and **Receber
sombras**. This works for living plants as well as authored static botanical
sources. Changes commit through the existing transactional publish/undo path.

MCP engine command (the same operation as the editor):

```json
{"op":"botany","operation":{"kind":"set_shadows","prefix":"ln_esmeralda_0_green","shadows":{"cast":false,"receive":true}}}
```

For recipes, use version16 and `settings.shadows`:

```json
{"shadows":{"cast":false,"receive":true}}
```

Use both true to restore the previous appearance. Both false disables only
directional shadow participation, not ambient light or material shading.
The setting covers every botanical part, including reproductive organs. Existing
LODs regenerate when configured to do so; otherwise they invalidate and the full
source is used until recompilation. New LOD meshes inherit current materials.
For multi-component grass assets, configure each component prefix.

Material `shadows` is also generic mesh state, independent of the botanical
source. Scene122 / replay132 and material library3 gate nondefault participation;
older recipes/scenes/material files remain readable with both flags true. GPU
material size is unchanged; legacy padding value1 is retained and the two higher
bits carry opt-outs. Existing default materials omit the new JSON field.

## Direct native inspection

Release compilation and library/bin static checking completed. Direct MCP authoring
used the emerald grass source (659 organs,42,177 triangles; enlarged within existing
scale guards for visibility) on a ground plane beside a shadow-casting box.
Opened native captures in `artifacts/botany-shadows/`: `cast-and-receive.png`,
`receive-only.png`, `neither.png`, and `receive-only-lod1.png`. Grass silhouettes
remain; individual blade shadows on the ground disappear when casting is off.
The box still darkens grass in receive-only mode; disabling receiving removes
that darkening on the blades while the box's ground shadow remains.
`receive-only.scene.json` was saved/reopened and captured as `reopened.png`.
LOD1 retained receive-only behavior; native tiers42,177→7,525→4,807→1,317 triangles
were generated and regenerated after the configuration change.

A living-tree source was also loaded, assigned a procedural Wood material,
configured receive-only, saved and advanced365 game days. Both snapshots retained
the flags on wood, leaves, flowers, green fruit and ripe fruit, including the
independent procedural bark material. The exported material uses library3.
No tests/cases/harnesses were created or run; these were direct application
commands and image inspection, not a regression suite or a performance benchmark.

The current release binary is the target of `/Applications/Ignis.app`; existing
human sessions retain their loaded binary until saved and reopened. No other app
bundle or historical executable was created. No public push/deploy is included.
