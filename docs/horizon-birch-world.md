# Horizon birch landscape, 20 x 20 km

The separate scene in `artifacts/horizon-birch-world/world.scene.json` combines
the existing seeded expanded terrain with the canonical Golden birch catalog
mesh and its compiled IGL2 representations. It preserves the original terrain,
birch source, single-object LOD review and the 1 km vegetation laboratory.

The region is 400 km²: nine authored procedural ridge chains, valleys, a channel
and a flat visual ocean. This is a finite, resident region, not an infinite world
or an asynchronous streaming demonstration. Terrain resolution remains the
existing 4 m centre / approximately 32 m exterior; moving the camera does not
regenerate the terrain.

## Construction

The recipe consumes the previously generated local terrain scene/placement,
catalog-birch scene and IGL2 package at the paths listed in the recipe. Those
large research artifacts are not embedded in this source commit; this launcher
is not a standalone fresh-checkout asset download.

```sh
cargo build --release --bin ignis
python3 scripts/build_horizon_birch_world.py
python3 scripts/open_horizon_birch_world.py
```

The build recipe is `examples/horizon-birch-world.recipe.json`. `--trees` and
`--seed` override its population settings; there is no new engine instance cap.
Space, authoring constraints and hardware still constrain a requested population.
The default is **30,000 trees / 60,000 mesh components**, with 10–18 m heights
and seeded yaw/tint variation. Six compact woodland areas have **3–8 m nearest
trunk-base spacing**, with broad open meadows and irregular clearings. Growth
starts from paired points and rejects horizontal overlaps and isolated roots;
the upper bound uses 3D terrain distances, including slope. Several scattered
growth fronts and overlapping, warped clearing shapes avoid uniform rows and
repeated forest rings. Woodland populations vary with the seed; camera position
does not influence placement. It is one tree geometry, not multiple species,
and does not claim continuous forest coverage across all 400 km². Water, steep
slopes, the configured tree line and existing clearings exclude placement.
Population is independent of the camera. Roots use the actual triangle diagonal
and interpolated surface, not an approximate procedural height query.

The terrain is partitioned into 400 approximately 1 km native mesh regions using
existing vertices and the original triangle diagonals. The 2,264,192 source
terrain triangles and their material coordinates remain; collision uses those
same triangles in the new regions. This permits regional visibility and the
existing compact atmospheric compiler, which could not emit geometric levels
for the four original meshes exceeding its u16 source domain. Independent smooth
normal evaluation at asset boundaries remains a visual limitation; partitioning
is not a claim of identical shading. Trees are visual and have no new collision
or wind simulation in this scene.

The builder runs native atmospheric compilation before saving the current scene.
`--prepare-only` skips that step. The IGL2 tree package is reused from
`artifacts/horizon-birch-lods/birch.ignis-lod`, rather than recompiling every
instance. The scene format remains the existing authoring JSON; no JSON parsing,
tree construction or terrain generation is added to the per-frame hot path.

## Runtime and controls

The new generic CLI option `--mesh-lods RELATIVE_PATH` loads and enables a
compiled package through the existing service before creating the first render
surface. The launcher uses it so startup cannot accidentally draw the dense
scene's full source while negotiating MCP configuration.

The generic LOD frame now preserves the incoming perspective clipping override.
Inspection flight therefore keeps the same LOD selector instead of falling back
to full source. Planetary and other unsupported states retain their previous
fallbacks. Near trees retain source geometry; progressively smaller physical
projections select the three compiled levels. There is no distance-only deletion
of trees, no forced preview tier, and no camera-dependent population change.

The initial view frames a generated woodland/clearing in first-person inspection
flight. The observer hint chooses a woodland after population generation, then
frames it from outside its canopy bounds. This camera differs from the older
sparse-distribution view and must not be used as an unchanged FPS comparison:

- Click and move the mouse to look; **WASD** moves.
- **Space / C** goes up/down; **Shift** moves faster; **Ctrl** moves slowly.
- **V** toggles flight/walking; terrain collision applies while walking.
- **F3** toggles FPS display; **Esc** releases the mouse.

The default flight speed is 100 m/s, with 600 m/s while running. Flight is a
session inspection tool, not a saved gameplay ability. Warm directional light
and configurable blue atmospheric layers are enabled, without background blur.
Projected shadows and environment lighting are absent in this fixture because
the existing conservative atmospheric shortcut requires that configuration.

## Evidence and limits

`population.json` records recipe, seed, input hashes, spatial cell counts,
collision regions and cold compilation time. `panorama.png` / `panorama.json`
are direct native captures with renderer selection counters. `window.json`
records the live process, controls and a presentation reading. A single reading
is not a benchmark, GPU timestamp or a comparison with the original renderer.

The preliminary 1400 x 900 view selected all three tree tiers (mostly the lowest)
and used cheaper atmospheric material filling on 69 terrain regions. Geometry
LOD, material substitution, visibility rejection and actual submitted triangles
must remain separate metrics. The generic tree tiers remain approximate; their
maps, memory use, discrete transitions and shadows still have the limitations
documented in `horizon-catalog-lods.md`. No new visual-error certificate or FPS
target is claimed here.

The earlier sparse-distribution native window used a 2200 x 1520 physical viewport. Its title was
observed at approximately 9.9–12.3 FPS in the initial wide view on Apple M4 Pro /
Metal. This is a point observation, not a warmed A/B or an isolated GPU timing;
the launcher may record no initial FPS while its presentation ring is filling.
The scene is available for human exploration, but its remaining cost is still
substantial. The later dense distribution retains the population and resolution but changes placement and the initial camera; these old FPS values do not describe its cost.

This increment uses release compilation, Python syntax checks and direct native
application/MCP inspection. No automated tests, cases, suites, verification
scripts or regression harnesses were added or run. Human visual/navigation
acceptance remains separate from successful generation and opening the scene.

## Dense woodland distribution (November 5)

`woodlands` in the recipe controls stand count, nearest-neighbour distances and
clearing radii. `scripts/woodland_distribution.py` is a reusable build-time point
distributor with a terrain/habitat callback, independent of the tree mesh. The
recorded 30,000-root distribution has nearest-neighbour distances of
3.0007–7.9782 m (mean 3.4417 m). These distances are maintained by the spatial
placement index as roots are admitted; invalid overlapping/isolated populations
are refused before scene publication. They are not a separate regression suite.
Six stand populations are 6,125 / 4,860 / 6,494 / 4,822 / 3,792 / 3,907. Eighteen
overlapping clearing lobes form open areas/passages; they are not eighteen
necessarily disjoint meadows. The nominal lobe radius range is 65–130 m with
seeded elongation and boundary variation. Large open spaces also separate the
woodlands across the 20 km region; this remains a finite population rather than
blanket tree cover of 400 km².

Direct native use confirms automatic IGL2 selection and atmospheric data loaded
in the updated scene. The final 1400 x 900 capture reports 24 atmospheric material
substitutions and IGL2 tiers 2/3 in this initial view. Source geometry/materials,
terrain collision, tree count, LOD package and rendering tolerances are unchanged.
Python syntax checks and native authoring/capture were used; no new automated
tests or verification harnesses were introduced. Human acceptance of the dense
layout remains open.
