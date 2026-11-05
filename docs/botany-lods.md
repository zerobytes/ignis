# Optional botanical render LODs

Botanical sources can generate multiple derived native render representations.
This complements Horizon's generic mesh compiler: it uses organ ownership and
posed/material vertices rather than asking IGL1 to simplify disjoint leaves.
It does not change the canonical plant, growth history, physical mesh, pruning,
colliders or original materials. No Scene/replay/save format bump belongs to
this feature. Source/version changes from other botany work are independent.

## Generate and use

MCP `botany` operations (also available in Vegetation → LODs botânicos opcionais):

```json
{"kind":"compile_lods","prefix":"cuihua_0","settings":{"enabled":true,"regenerate_on_edit":true,"hysteresis":0.1,"tiers":[{"distance_m":20,"cell_fraction":0.025,"wood_sections":6,"min_wood_radius_fraction":0},{"distance_m":60,"cell_fraction":0.06,"wood_sections":3,"min_wood_radius_fraction":0.0006},{"distance_m":160,"cell_fraction":0.13,"wood_sections":2,"min_wood_radius_fraction":0.0013}]}}
```

`inspect_lods` reports source/level triangle counts, reductions, settings and
whether the source identity still matches. `set_lods_enabled` toggles consumption;
`preview_lod` takes `level:null` for automatic,0 for full source and1..N for direct
comparison at the same camera. `clear_lods` releases a plant's package.

Distances are metres from the common plant bounding sphere, multiplied by the
instance's uniform scale. Each part uses that common bound, not its own leaf/fruit
bounds. Copied instances can choose independently, sharing each level's geometry.
Defaults are starting settings for a small tree, not certified thresholds for
all tree sizes, viewport resolutions or materials. Configure distances for the
asset/viewing conditions. Up to8 increasing distances/cell fractions are allowed.
Hysteresis changes entry/exit thresholds by the configured fraction. Transitions
are discrete; no crossfade or impostor/atlas shader is implemented here.

Generation is explicit and synchronous in the paused local editor. With
`regenerate_on_edit`, confirmed botanical publication reuses its already compiled
source to rebuild the representations before commit. A LOD generation failure
never rejects a valid plant edit: it removes the old package, reports the error
and renders full source. Temporary authoring/age/physics previews keep full
source whenever their geometry differs; regeneration is not performed per frame.
Without regeneration, source edits leave a stale package that is never drawn.

## Spatial method and fidelity boundary

Whole leaves are assigned to spatial cells by their actual posed centers,
relative to the actual complete plant span. Every vertex of a leaf stays in its
assigned cluster; vertices are never clipped at grid boundaries. This prevents
planar cell cuts from imposing visible horizontal/vertical rows. Each cell keeps support samples in26 directions, including the six axis
extremes. A convex envelope joins those real samples. Tiny/coplanar border cells
receive finite thin envelopes rather than disappearing. Individual leaf pores,
small gaps, normals and shading are deliberately approximated. This is not
random foliage deletion or a single solid shell around the whole crown.

Wood is grouped by botanical axis and consecutive, overlapping curve intervals.
It retains the posed/sculpted support points of each interval, including thick
sections, rather than replacing the entire tree with a straight cylinder.
Coarser levels use fewer intervals. The closest LOD preserves native trunk and
large-axis triangles. For foliage-bearing plants, configurable minimum relative
wood radius removes very thin twigs at later levels; the measured radial extent
of their authored vertices includes bulges. Root axes are retained. Leafless
plants conservatively disable this omission so a bare canopy is not erased.
Reproductive parts retain their full geometry.
Material coordinates are copied from support donors; each proxy uses the original
material and instance color. Material interpolation/projection normals can differ
on the new surface; this is not pixel-equivalent shading. Smooth proxy normals
are recalculated by the native mesh path. No extracted reference pixels or new
external textures are needed.

A part that would cost more keeps the cheaper preceding representation. Spatial
support retention is an approximation to crown/branch shape, not a certificate
of every silhouette ray, collective coverage, shadow, lighting or moving camera.
Sparse crowns, palm leaflets, winter branches and extreme sculpting need their
own visual review. The source remains available whenever a level is unsuitable.
No reduction in triangle count alone establishes FPS, total memory savings or
acceptance of the tree's artistic resemblance.

## Runtime, invalidation and storage

The native render-frame adapter selects the generated geometry before ordinary
mesh preparation. The generic renderer, procedural materials, culling and shared
geometry path consume it. IGL1's compiler/eligibility rules are unchanged; these
botanical representations do not pretend to be certified IGL1 packets. Horizon
can consume the derived meshes without learning a species-specific simplifier.
The adapter currently uses configured distances, not Horizon's IGL1 pixel-error
selector. Source physical data and biological scheduling remain independent.

Source geometry Arc identity gates the warm path; no full recipe serialization,
mesh hashing, hull building or growth simulation occurs in distance selection.
Materials are taken from the current source. Instance plans reuse their allocation;
unchanged plans/materials/placements reuse an Arc of the prepared render document.
No per-instance name formatting, nested instance searches or full document cloning
occurs on the warm unchanged path. Selection/document assembly still has CPU
overhead and level switches can rebuild/upload render streams. The cache
retains source CPU geometry and generated levels; no RAM reduction is promised.
Mesh-component selection, orbital/planet rendering and scenes with aerodynamic
bodies conservatively use full source. Botanical deformation previews similarly
fall back when their geometry no longer matches. Ordinary render shadows use
the selected representation too; full-resolution shadow-source separation is not
implemented by this adapter.

`save_lods`/`load_lods` use a separate `.ignis-botany-lods` JSON sidecar, version1.
It includes settings, source/state SHA256, bounds and reduced native geometry.
Source identity and geometry admission are checked before installation; malformed
or mismatched packages leave the existing cache intact. Source hashing is a cold
streaming operation. Sidecars do not replace `.ignis-botany`, enter Scene saves,
or auto-load implicitly. Auto-generation policy belongs to the loaded package;
load it explicitly after loading the source, or generate it in an asset pipeline.

Work guards: at most8tiers,131072 spatial groups per part,256MiB estimated generated
geometry per compilation and96MiB serialized sidecar. These are resource guards,
not limits on the canonical tree. Existing source topology/finite-coordinate
checks remain in force. No new automated tests or verification scripts were
created; use compilation/static analysis and direct MCP/render inspection under
the project's current zero-new-tests rule.


## Static cost review

Generation is cold work: one botanical bake (or the existing publication bake),
bounded support samples per cluster, convex envelopes and a streaming source hash.
Canonical source vertices and donor channels are read once per level; no recursive
JSON copies per organ. Direction vectors, donor channels and source extents are
shared through a generation. Native root/large-axis triangles use compact index
remapping. Per-frame selection is linear in instances per compiled plant, with
small organ-part lookups; the unchanged render document is shared by Arc. No
locks, I/O, hull generation, full source hash or plant regeneration are performed
in the draw path. The memo is local editor/runtime state, not save/network data.
Source geometry and generated representations remain resident on CPU. GPU bytes,
shader/overdraw costs and frame cadence require separate measurement.


## Direct native inspection — Cuihua

Native Metal captures in `artifacts/botany-lods` use the actual complete catalog
Cuihua source and original procedural materials. Full2,366,466triangles;
LOD1=455,574(−80.75%); LOD2=43,904(−98.14%); LOD3=8,780(−99.63%).
`mesh_triangle_count` in actual capture metadata confirms these are drawn levels,
not only theoretical compiler candidates. Automatic camera distances30/90/200m
selected those three levels. Source/LOD pairs keep camera/light/viewport fixed;
nearby forced-level captures and an auxiliary side view expose simplification.
The macro crown remains recognizable. Internal gaps, normals, fine twigs and
foliage shading differ, especially when a far LOD is forced into a close view.
The original rejected Cuihua art is not declared accepted by this LOD work.

Selected geometry bytes were340,795,392 /65,626,944 /6,346,464 /1,288,608.
Resident GPU allocations still retain source/cached buffers, so these figures
are selected payloads, not total-memory savings. No FPS benchmark was run.
The initial vertex-clipped cell prototype showed grid-like cuts and was replaced
with whole-leaf assignment before these captures. Hull degeneracies remain
subject to normal mesh admission; finite thin fallback envelopes handle tips.
Review: `artifacts/botany-lods/review.html`. No new automated test or verifier.


The Birch source was inspected independently:721,264→147,128→22,000→6,272
triangles. Near/forced-distant native captures retain its narrow yellow crown
rather than the Cuihua silhouette; far levels visibly coarsen internal gaps and
lighting when forced close. This is a second geometry/material case, not a
claim of universal botanical fidelity.

A final native living session loaded the saved Cuihua sidecar, advanced day7420
→7421 and pruned `fruit_support0`. Both confirmations regenerated valid packages.
After pruning, the full source had2,365,578triangles and the levels455,154 /
43,642 /8,542. The automatic distant capture actually drew8,542triangles.
Evidence and source/binary hashes: `living-session.json` and `provenance.json`
in the artifact directory. Release lib/bin build, cargo check and Clippy passed
on the shared working tree; unrelated Horizon and woody-anatomy changes remain
outside this commit. GUI artistic acceptance and FPS remain separate.
