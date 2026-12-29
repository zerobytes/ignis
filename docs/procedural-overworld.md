# Continuous procedural overworlds

A local game can open a planar `.ignis-world` document directly. Ignis creates
the player in memory and samples the terrain around the starting position.
The game can author interiors and dungeons as separate scene files.

```sh
ignis --root /path/to/game --overworld world/your-world.ignis-world --play
```

Use `temperature` and `moisture` Surface drafts to define two continuous fields
in the range 0–1. Each biome declares a position in those fields, a relief
draft and two surface colors. `blend` controls how broadly neighboring
biome contributions mix. The same weighted height field drives rendering
and collision. A biome can also contribute a visual water surface and
seeded rock rules using the engine's procedural rock recipes.

`start` is a canonical world-space position with a zero vertical component.
The generator supplies the player's elevation. `tile_radius` is one or two.
A radius of two keeps up to 25 tiles of 1,024 m on a side. Each tile has a 16 m
terrain grid. Neighbors sample the same global addresses at their shared
vertices. The renderer may shade normals differently at tile boundaries.

On crossing a tile boundary, the runtime prepares the incoming mesh and
static colliders before publishing the new set. It keeps the same player
body and clock and shifts the local physics origin by a whole tile. Tile
generation is synchronous on a boundary crossing. The signed world-space
cell domain bounds logical addresses while the tile radius bounds residency.

MCP can load the document with `load_overworld { path }`, read the active
coordinates and tile set with `inspect_overworld`, and query the generator
with `sample_overworld { points }` for up to 4,096 canonical positions.
Queries use the horizontal coordinates and leave the tile set unchanged.
This release supports one local player. Persistent world edits, saved progression, multiplayer, and
transitions to a dungeon are separate runtime contracts.

## Rendering

The overworld `light` uses the same directional light, shadow, environment
probe and atmospheric layers as scene rendering. With `appearance.shadow_follows_player`,
the shadow center becomes an offset from the player. The projection advances
in texel-aligned steps so static shadows can be reused as the player walks.
`appearance.weather_lighting` adds the native sky and cloud controls.
`inspect_overworld` reports the resolved shadow and cloud cover.
Set `appearance.near_clip_meters` between 0.01 and 1 m to tune the camera's
near plane. A larger value gives distant surfaces more depth precision while
clipping geometry closer to the eye. Inspection flight and explicit capture
settings can override the world default.

### Biome lighting

Each entry of `biomes` can include a `lighting` object. For example, use
this fragment for a warm key light and cooler shadows.

```json
{
  "lighting": {
    "direct_gain": 1.25,
    "direct_color": [1.0, 0.82, 0.64],
    "fill_gain": 0.75,
    "fill_color": [0.60, 0.77, 1.0],
    "fog_color": [0.63, 0.74, 0.86],
    "fog_density": 0.0008
  }
}
```

Gains range from 0 to 4 and default to 1. Colors use linear RGB from 0
to 1. Direct and fill colors default to white. Their products with gain
multiply the shared weather-resolved light and diffuse fill, respectively.
A zero global direct intensity stays dark. The diffuse environment receives
the fill tint while specular reflections retain the shared environment.
Fog color and extinction (0 to 1 per meter) override the corresponding
global channels independently. Omit either or use null to inherit it.
A density of zero clears exponential fog while preserving authored layers.

The resident terrain grid supplies normalized climate weights every 16 m.
The renderer interpolates the weighted responses at each surface's XZ
position, including across tile boundaries. Opposite sides of a valley can
therefore have different illumination in one view. Fog uses the receiving
surface's profile over its distance to the eye, an approximation for rays
crossing several climates. The background sky, sun or moon direction and
shadow projection remain global. With no profiles there is no field upload.

Use the lighting panel or live climate controls to preview changes. The MCP
equivalent is `{"op":"set_biome_lighting","biome":"ridge","lighting":{"fill_gain":0.6}}`.
This replaces the session profile for the specified biome ID. Pass
`"lighting":null` to remove it. To persist a profile, put it in the world
document. `inspect_overworld` reports profiles and grid spacing.
`sample_overworld` evaluates the continuous generator at each requested
point, so values may differ from the interpolated grid. For either fog
channel the result is its contribution plus (1 − weight) times the shared
value.

### Terrain and water

An optional `appearance.terrain_variation` Surface draft in the range −1 to 1
controls the blend between each biome's two ground colors. A biome's `surface`
can add exposed colors on steeper faces and set roughness. Slopes at tile edges
use the same neighboring heights on both sides. `appearance.terrain_detail`
adds a standard Ignis detail layer in padded atlas UV coordinates.
Water in an overworld uses Ignis hydrography. A biome's `water_level_meters`
sets the standing water elevation wherever that biome dominates. The depth
comes from the resident terrain triangles, including the shoreline where
the water meets the bed. These surfaces use the same wave shading,
screen-space reflections, refraction and depth-dependent absorption as
permanent water on a planet.

`water_appearance` can set the deep-water linear RGB `color` and
`clarity_m` (0.05–100 metres). The older material fields still load in
version-1 worlds. Hydrography takes its optical appearance from the biome's
color and clarity, and its depth from terrain. Overworld biome rules supply
standing water levels. Watersheds, rainfall runoff and shallow-water
dynamics belong to the planetary runtime.

`inspect_overworld` reports the water renderer and the resident water
batch and triangle counts.

### Massif chains

A biome's `massifs.chains` can assemble shared massif templates into ridgelines.
Each layout names an `anchor` template and one to three ordered `members`.
A member names its `template` and gives `offset_meters` as X and Z from the
anchor in the anchor's rotated local space, plus a relative `yaw_degrees`.
Author overlapping foothills using the template shapes and their rotations.
When multiple layouts share an anchor, the tile seed selects the layout.

The engine anchors each member to terrain and stops at a member that would
leave the tile, cross out of the eligible biome, enter standing water or exceed
the existing ground-placement limits. The members share their templates'
meshes, distance LODs and collision shapes. Talus can form at the exposed toes
of each member. `inspect_overworld` lists the resident placements with their
positions, yaw and `chain_index` (zero for the anchor).

### Ground cover

`appearance.ground_cover` lays a tileable material over terrain selected by
the `biomes` strength map. `diffuse`, `arm` and `displacement` refer to
matching square PNGs in the project root. The renderer uses linearized color,
roughness, indirect occlusion and height for shading. `width_meters` is a
power of two from 1 to 32 so neighboring terrain cells share the image phase.
`relief_meters` controls the strength of shading relief. `patch_meters` sets the
size of natural variations in the coverage, which also thins on steep faces.
An optional `grass_suppression` between 0 and 1 reduces planting under this
cover. The material shares one mip chain across tiles and blends into their
existing terrain. Relief is evaluated in shading on the existing mesh.

## Vegetation

The optional `vegetation` field refers to a root-relative ecology document.
It lists native `.ignis-species` files and seeds for shared templates. The
templates can feed the same projected botanical representations as a planet
population. Derived templates are cached below `artifacts/overworld-vegetation`
and regenerated after a change to the profile, seed or engine build.
`impostor_pixels` selects 128 or 256 pixels per view for this ecology.
Both sizes keep the same 64 views and the same projected selection rules.
The images use hemi-octahedral directions and store coverage, albedo,
normal, depth and transmission. They are rasterized from generated geometry.

`inspect_overworld` reports the available representations for each variant
under `vegetation.templates[].representations`. The geometry count includes
the source. Each `hemi_octahedral` pair gives the number of views and pixels
per side of each view. The selector can choose source, near, geometric,
cards, depth impostor and billboard. It can skip ranks, particularly when
blending from Horizon clusters and instanced leaves into a whole-tree image.
At walk-up distance it submits source wood, with screen-space cluster cuts
where available. Leaf geometry and shadow thresholds remain independent.

Each generated template has a bounded local cache stream using the plant
package byte budget (512 MiB). Matching fixed bark fields are stored as
recipes. On loading, the engine regenerates their mip chain at the authored
resolution and shares the immutable samples. A cache hit can therefore still
involve material work. An oversized template remains usable in memory.

For naturally joined axes, `settings.wood_quality` accepts `economy`,
`intermediate` or `aaa`. The latter two progressively split long edges on
thick wood and project midpoints using the two endpoint tangent planes.
Neighboring faces share the same edge split. Secondary sheath shoots have
a tapered base but retain separate topology. Structural cable networks
use their own `cable_network.trunk_quality` and field extraction instead.
Omit both options to keep legacy geometry.

Each layer defines metres per resident cell, candidates per axis, a resident
radius and a continuous patch field. Its rules multiply the biome weights by
elevation, slope, patch cover and water-depth bands. An optional `biome_weight`
band applies to the combined weight of the biomes listed in a rule. Its four
thresholds define the rise, plateau and fall, each within 0–1. This allows
plants that need interior conditions to thin gradually at biome edges.
Dry terrain can use a different set of plants from shallow water within the
same biome. Plant roots
land on the rendered terrain triangles. Placement is deterministic by global
cell and seed. Incoming cells are independent, and neighboring cells keep their
existing plants when the residency window moves.

The renderer shares template geometry. Projected detail selection and wind use
the existing botanical paths. The planting layers are presentation instances
with independent residency budgets. The overworld terrain and rock colliders
continue to be owned by the surface runtime.

An ecology can also include a `grass` field with a regional grass `profile`,
native foliage and optional plume recipes, biome occupancy weights and a wind
response. Its six generated blade levels use the same renderer as planetary
grass. The planar adapter samples the resident terrain triangles, excludes
submerged locations and keeps blade addresses stable as the physics origin
moves. The profile's spherical center has no effect on planar placement.
An optional `grass.biome_styles` map adjusts the shared blades by biome. Each
entry sets `height_scale`, `width_scale`, `seedhead_scale` and a linear RGB
`tint` multiplier. Biomes without an entry use the shared recipe as authored.
Ignis blends the adjustments per planting block using the local biome weights.
`inspect_overworld` reports the residency window, planted sites and the grass
style at the center of that window.
