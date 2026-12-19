# Earthwork

Ground that players and agents can dig, dump, push, level and blast while the
game runs. An earthwork site is a grid of material columns: each column stores
up to eight authored layers (material, thickness) over a fixed floor. Runtime deposits can build up to 32 layers. Digging removes
layers from the top, dumping adds them, and loose material slides to its angle
of repose. Meshes and colliders are rebuilt per chunk, only where the ground
changed. Direction and the steps around it are in the
[editable world roadmap](editable-world-roadmap.md); this is steps 2 and 3 for
height-field ground (overhangs and tunnels stay with massifs and volumetric
terrain). Shallow water flows over the sites (roadmap step 4).

The [simulation audit (pt-BR)](earthwork-simulation-audit.pt-BR.md) records
observed transfer errors, the limits of tool contact and rock extraction,
and a proposed path to continuous earthmoving.

## Document

`Scene.earthwork` (scene version 145), replaced as a whole with
`earthwork.replace` on the paused scene.

| Field | Meaning |
| --- | --- |
| `materials[]` | `id`, `color` (linear), `density` kg/m³, `repose_degrees` (≥ 89.9: never slides), `hardness` 0..1 (a dig with lower `strength` stops at it), `broken` (material a fracture turns it into), `swell` (legacy hint, see below), `roughness`, `resistance_kpa` (scene 153: what a contact tool must press with to cut it, and its work per volume; none is 100; see [Contact tools](#contact-tools)), `friction` (scene 152: bodies on the exposed material use the lower of this and their own friction; none keeps 0.8), `surface` (scene 149: `grain` 0..1, `size_m` 0.02..10, `stones` 0..1; see [Surface detail](#surface-detail)) |
| `sites[]` | `id`, `origin` (corner and floor height), `cell_size` 0.1..4 m, `cells` [x, z] 2..512, `layers[]` bottom first (`material`, `thickness`, optional `noise` amplitude, wavelength, seed, octaves), `walls` (draw strata on the site edges), `chunks` (edited chunks, written by the engine), `water` (water depth of wet chunks, written by the engine) |
| `settle_budget` | Columns relaxed per tick over all sites (1000..2,000,000, default 40,000) |
| `chunk_budget` | Chunks remeshed and recollided per tick (default 24) |
| `absorb[]` | Granular stones that become ground: `stones` (granular material IDs or tags), `material` (earthwork material), `rest_seconds` |
| `absorb_budget` | Stones absorbed per tick at most (default 256) |
| `max_moving_stones` | Moving stones over sites allowed before the slowest near the ground become ground |
| `water` | Shallow water over the sites (scene version 146); absent keeps them dry. See [Water](#water) |
| `weather` | Optional local rain, snow, interception, infiltration and meltwater (scene 164). See [Local weather](weather.md). |
| `tools[]` | Shapes carried by bodies that work the ground as they move. See [Tools](#tools) |
| `loose` | Loose material (scene 158): what is lifted becomes grains of soil and water. See [Loose material](#loose-material) |

Limits: 4 sites, 32 materials, 8 initial layers, 32 layers per edited column, 512×512 cells per site,
64 actions per call, 250,000 columns per action.

Fracture and stone absorption conserve the source mass. The volume ratio is
source density divided by destination density. Set rubble density to intact
density divided by the intended expansion. The former independent `swell`
multiplier is still readable but no longer overrides the densities.
At the edited layer limit, the nearest repeated layers of one material
coalesce. This preserves composition while approximating the depth order.
The chunk layout is unchanged. Older readers reject columns over eight
layers. Use matching builds for multiplayer and saves of these sites.

## Operations

`{"op": "earthwork", "operation": {...}}` over MCP and the dispatcher.

| Operation | Effect |
| --- | --- |
| `inspect` | Sites, chunk counts, volumes per material, last tick's settle and rebuild counts, absorbed stones, the document |
| `replace` | New document (paused). Generated ground comes from the layer recipes; edited chunks from `chunks` |
| `act` | Up to 64 actions, all validated before any is applied |
| `sample` | Up to 1024 `[x, z]` points with height, top material and slope, plus water depth, ground moisture and weather when configured |
| `set_weather` | Set the site's event before play or clear it with `weather: null` |
| `inspect_weather` | Weather settings, current stores, wind, cumulative delivery, balance error and batch time |
| `bake` | Paused, stores the runtime ground and water (as left by play) into the scene document |

Actions, each with an optional `site` (default: the site under the shape):

| Action | Fields | Effect |
| --- | --- | --- |
| `dig` | `shape`, `strength` | Removes material inside the shape from the top down; stops at layers harder than `strength`. The shape must reach the surface |
| `dump` | `centre`, `radius`, `load[]` (material, volume m³) | Drops a cone of material; settling spreads it |
| `fill` | `shape`, `material` | Fills the shape up to its top with one material |
| `push` | `centre`, `half_extents` [x, z], `yaw_degrees`, `height`, `strength` | A blade: cuts above `height` and deposits the cut ahead of the blade |
| `level` | same as push | Cuts above and fills below `height` |
| `fracture` | `shape`, `strength` | Turns material inside into the same mass of its `broken` material |
| `pour` | `centre`, `radius`, `volume` m³, optional `liquid` | Adds water or a declared component evenly over the disc |
| `drain` | `shape` | Removes the water inside the shape (a pump; needs `water`) |
| `unload` | `tool`, `centre` (default under the tool's body), `radius` | Dumps what a tool carries |
| `spill` | `shape`, `material` (none: water), `moisture` 0..1 | Fills the shape with loose grains, which fall from there (needs `loose` and a scene that has run) |

Shapes: `sphere` (centre, radius), `box` (centre, half_extents, yaw_degrees),
`cylinder` (centre, radius, half_height).

An action batch reserves grain capacity and tool loads and checks grid bounds
before editing. Repeated unloads in one batch see an empty tool after the first.
Unloading transfers every carried material. A small dump between cell centres
lands on the cell containing the centre. An attached blade leaves surplus in
a strip ahead, limiting the cut to available fill at a closed site boundary.
The standalone level action still returns surplus to its caller.

The reply reports removed, added and spilled volume and columns touched.
`outcome.mass_kg` covers only `removed`. For a deposit or in-place fracture
compare the inventory before and after the action.
Before the scene runs (paused at tick 0), an action settles fully and is
stored in the scene (undo works). Once the scene has run, playing or paused and
stepped by hand, it changes the runtime ground only, and settling runs within
the tick's budget until `bake`; storing it would rebuild the running world
(bodies, machines) from the scene.

### Accounting for material and water

Open **Terreno escavável → Estoque total** in the editor for the breakdown.
Use `earthwork.inspect` to compare `inventory` before and after a transfer.
The totals are computed on demand in double precision from the simulation
state. The site display still rounds to litres. Expect floating-point drift.

- `materials[id]` gives `ground_m3`, `tools_m3`, `grains_m3`, `suspended_m3`,
  `total_m3` and `dry_mass_kg`. Compare the combined `inventory.dry_mass_kg`
  across fracture, where both material and volume can change.
- `water` gives `surface_m3`, `grains_m3`, `pore_m3`, `tools_pore_m3`,
  `weather_m3`, `total_m3` and `mass_kg`. Grain mass includes its actual pore water.
  A held grain counts once. The loose ground moisture indicator controls
  appearance and behaviour. Only the separate weather soil store holds volume.

These totals cover the earthwork sites and their tools and grains. Rigid
stones enter when absorbed. Account separately for authoring actions, open
edges, evaporation, sources, drains and grains lost below the world.
Use a checkpoint or portable save for a working machine. Older builds can
reject the new per-tool `wet` field. Missing fields load as dry. Baking stores the
terrain and surface water and does not preserve live loads or grains.

## Runtime

- **Settling.** Changed columns join an active queue. Each relaxed column
  moves half its largest excess over `tan(repose) × distance` to the lowest of
  its eight neighbours, top layer first; neighbours wake in turn.
- **Colliders.** One Rapier heightfield per chunk (32×32 columns), replaced
  when the chunk changes; characters, bodies and granular stones collide with
  it.
- **Drawing.** Its own path in the renderer: one vertex buffer per chunk,
  uploaded only when the chunk changed. Four detail levels (every 1st, 2nd, 4th,
  8th column) are built the first time a view needs them; skirts hide cracks
  between levels. Slopes show the strata they cut through, blended between
  vertices.
- **Stones to ground.** With `absorb` rules, granular stones resting over a site
  for `rest_seconds` become a dump of the rule's material with the stone's
  mass divided by the receiving material's density; `max_moving_stones` turns the slowest
  moving stones near the ground into ground too. Absorbed stones do not wake
  their neighbours.

## Water

### Choosing what runs

Omit `earthwork.water` and the site's water map for a dry site. Existing
water documents continue to simulate by default. Scene 163 adds independent
controls. The editor's **Terreno escavável** document form and the
`earthwork.replace` command use the same options.

| Choice | Runtime cost and behaviour |
| --- | --- |
| No water | No site depth, flux, displacement, sediment or water mesh buffers. |
| `"water": {"visual_only": true}` | Build a surface once from the authored depth chunks and terrain. Discard the temporary depth raster. No physical medium, wetting, per-step water work or water feed updates. |
| `"water": {}` | Shallow flow, buoyancy and drag. Use authored depths, sources or pour actions to supply water. |
| `water.erosion` | Add sediment transport and its buffers only when present. |
| `water.displacers` | Enable solid displacement for listed spheres only. |
| `water.liquids` | Track up to eight liquid components in simulated water. Each adds a partial depth field. Transport reuses two scratch fields across all components. |
| `water.metering` | Scan surface inventory before and after each flow step. Off by default. |

Visual water keeps its original shape during play, even if the player cuts
underneath it. Rebuilding the scene (including baking terrain changes)
reconstructs it from the authored depths over the new ground. Use simulated
water for editable channels. Visual mode rejects springs, drains, evaporation,
open boundaries, erosion, displacement and metering. Pour and drain require
simulated water. Independent loose grains stay under the loose material settings.

### Liquid mixtures

Scene 165 adds optional components to the existing shallow-water solver.
Use this `water` value in a site's Earthwork document.

```json
{
  "metering": true,
  "liquids": [
    {"id":"dye","color":[0.06,0.20,0.85],"density":1050,"viscosity":1.2,"diffusion":0.04},
    {"id":"oil","color":[0.45,0.23,0.03],"density":850,"viscosity":6,"film":true,"tags":["slick"]}
  ]
}
```

On a wet site covering the origin, the following MCP command adds 20 litres of dye
and 5 litres of oil. Omit `liquid` to pour plain water. A positive entry in
`water.sources` can specify the same liquid ID. Drains remove the local mixture
proportionally. Rain and meltwater dilute it.

```json
{"op":"earthwork","operation":{"op":"act","actions":[
  {"action":"pour","centre":[0,0,0],"radius":0.4,"volume":0.020,"liquid":"dye"},
  {"action":"pour","centre":[0,0,0],"radius":0.4,"volume":0.005,"liquid":"oil"}
]}}
```

Each component occupies part of the total water depth. The rest is the carrier.
Outgoing flux transports the donor column's fractions. Diffusion exchanges a
component with available carrier in adjacent wet cells. Increasing relative
viscosity damps flow and slows diffusion. Mechanics uses the volume-weighted
density in kg/m³ and scales drag by local relative viscosity. The character
controller keeps its authored float and slowdown settings. Evaporation takes
carrier first and limits the remaining components to the available depth.

Use unique IDs and linear RGB colours. `tint` controls colour strength per metre
of component depth. A film must be lighter than the carrier. Films contribute
colour above bulk components, spread by thickness gradient and use the upper
interval of the column for contacts. All components share one velocity field.
This approximation cannot model independent vertical currents or phase separation.
Each component's `threshold` sets its minimum volume fraction for contact events
(default 0.001). See [fluid contacts](fluid-contacts.md).

Use `earthwork.sample` at an [x, z] point to read `mixture.components`,
`density_kg_m3` and `relative_viscosity`. `earthwork.inspect` reports
`liquid_volumes_m3` and `mixture_field_bytes` per site. The combined
`inventory.water.components` includes water grains, wet soil and tool loads.
Component volumes are already included in total liquid volume. Baking stores
surface composition in the engine-managed `columns` map on each liquid. Use a
portable save to resume live flow and carried loads. Existing scenes without
components allocate no mixture fields.

### Measuring a channel

`earthwork.inspect` reports `water_mode` and the resident scalar/vector buffer
capacities in `water_field_bytes`, including the `erosion_field_bytes` subset.
These exclude mesh storage, solver scratch space, document data and loose soil.
For simulated sites `earthwork.sample` also reports `surface_y_m` (null on dry
land), `flow_m_s` in world XYZ, and `excluded_height_m`. The existing
`water_depth` is the volume of liquid per square metre. The free surface includes
any additional submerged solid thickness.

Read a section through the **Medir vazão** control or a command like this one
for the new channel in the water lab.

```json
{"op":"earthwork","operation":{"op":"discharge","site":"vale","axis":"z","face":163,"start":123,"end":160}}
```

Face indices start at zero on the low boundary of the axis and end at the
cell count on the high boundary. For Z, face 163 lies between rows 162 and
163. The section spans X columns 123 through 159 inclusive. The result sums
the last substep's directional face rates in m³/s. Net flow is positive
toward increasing coordinates. In transient conditions the discharge at
successive sections can differ as the intervening channel fills or drains.

With metering on, `water.last_balance` covers a single hydraulic step. It
starts after tools have moved material and water, before sources run. The
residual is final volume minus initial volume minus actual inputs plus
actual withdrawals, boundary losses and evaporation. The signal resets on
load and excludes transfers by tools before the step. Check the separate
inventory for water carried in grains and soil.

### Displacing water with rigid bodies

Each `water.displacers` entry specifies `site`, entity or mechanics `body`,
`radius` in metres and optional body-local `offset` in metres. For example,
`{"site":"vale","body":"boia_rio","radius":0.5}`. Missing or despawned bodies
have no effect. Up to 32 spheres can be configured. The surface and flow
use extra head from a sampled submerged sphere. The volume inventory
includes only liquid. Checkpoints and portable saves keep this offset.
The remote mirror receives an additional field only for displaced chunks.

This is a shallow-water approximation for isolated bodies. A 4×4 sample
pattern per covered cell estimates the sphere thickness inside the water
column at the beginning of the flow step. Very small bodies can fall between
samples. Overlapping projections use the largest thickness per cell, so a
stack of objects can be undercounted. The existing body buoyancy model is
independent. This does not solve sealed cavities, pressure pipes or jets.

### Shallow flow

Each column holds a water depth over its ground. Water moves by the
virtual-pipe model: every column keeps an outflow through its four faces,
accelerated by the difference in surface height (ground plus water) and
limited to what the column holds, so volume is conserved. Ground edits change
the surface under the water at once: a dug channel fills, a dam holds a lake,
a breach drains it, and a dump into a pond raises its level. A film of 1 mm
stays where water passed and does not flow, so a puddle stops spreading.

| Field | Meaning |
| --- | --- |
| `shallow_color`, `deep_color` | Linear colours, blended by depth |
| `damping` | Flux kept between steps, 0.5..1 (default 0.995) |
| `evaporation_mm_h` | Loss to evaporation and soaking |
| `open_edges` | Water leaves through the site edges instead of being held |
| `max_substeps` | Substeps per tick at most (1..32, default 8); the step shortens with depth so a wave crosses under half a column per substep |
| `mesh_budget` | Water meshes rebuilt per tick (default 16) |
| `sources[]` | `site`, `centre` [x, z], `radius`, `rate` m³/s (negative drains): springs, pipes, rain on a disc |
| `opacity`, `clarity_m` | Coverage of a thin sheet, and the depth over which water turns opaque (defaults 0.3 and 2.5 m) |
| `erosion` | Scene 151: flowing water wears the ground, carries it and drops it. See [Erosion](#erosion) |
| `medium` | How the water acts on what is in it: `id`, `tags` (default `["water"]`), `density` (1000), `drag_coefficient`, `angular_damping`, `character_float` (fraction of a character's height under water when floating, 0.8), `character_slow` (walking speed lost fully submerged, 0.5) |

Only chunks with water and their neighbours are stepped; a water mesh is
rebuilt when the surface changes by more than 4 mm, when the wet footprint changes or when edits invalidate the chunk. Water is drawn in the
transparency pass, coloured and covering more with depth, so the ground and
whatever is in the water show through shallow water.

The water is a medium like a mechanics medium box, for everything that reads
media:

- mechanics rigid bodies float, sink, drift with the current and report
  `entered_medium` / `left_medium` with the water's ID and tags (in once the
  lower half is wet); ropes and point bodies get buoyancy and drag;
- scene dynamic entities float, sink and drift the same way; their entity
  `density` (kg/m³, scene 150) sets their mass, and one without it keeps
  the unit density of older scenes and rides on the surface;
- granular stones get buoyancy and drag in the column they are in;
- characters with a controller rise toward floating at `character_float`,
  fall slower, walk slower and drift with the current;
- program reactions on `entered_medium` / `left_medium` and field rules match
  the water's tags (a `water` rule puts out `fire` fields over the water). `inspect` reports volume, wet chunks, cells
stepped and milliseconds per site; `sample` adds `water_depth`. Edits made
while paused store the water in the scene with the ground.

## Erosion

With `water.erosion`, flowing water carries material. Each column's flow
can carry up to `capacity` × speed × depth (depth capped at 1 m). Under that
load the water wears the ground's top away at `pickup_rate` of the missing
load per second (at most `max_rate_m_s`), stopping at materials harder than
`strength`; over it, it drops `settle_rate` of the excess per second. The
carried material moves with the water between columns, and water that dries
out drops all of it. A column that moved 5 mm is remeshed, re-collided and
woken for settling, so undercut banks slump.

| Field | Default |
| --- | --- |
| `capacity` | 0.02 m per metre of depth per m/s |
| `pickup_rate`, `settle_rate` | 0.5 per second |
| `strength` | 0.35 (soils, clay and gravel wear; rock does not) |
| `max_rate_m_s` | 0.05 |

`inspect` reports per site the volume worn away, dropped and in suspension,
and the last tick's erosion time. Material in suspension is runtime state:
`bake` drops it where it is before storing the ground. Each column carries one
material at a time. A column picks up only its exposed material and only
when compatible with its suspended load. When two different loads meet,
the smaller contribution settles at the destination with its original
identity. With several inflows this approximation depends on processing
order. Water that leaves through open edges takes its load with it.

## Loose material

With `loose` (scene 158), soil and water lifted from the sites become
**grains**: spheres of one radius that fall, pile, slide, slosh and flow, and
go back into the columns once they come to rest. The columns stay the cheap
ground of a whole site; grains exist only for what is moving.

| Field | Default | Meaning |
| --- | --- | --- |
| `radius` | 0.08 | Grain radius, m (0.03..0.5). A grain stands for a cube of loose material 2·radius on a side (4.096 litres at the default) |
| `capacity` | 20,000 | Most grains alive (up to 100,000) |
| `substeps`, `iterations` | 4, 2 | Solver substeps per tick and contact passes per substep |
| `water_viscosity` | 0.08 | How much neighbouring water grains share velocity per substep, 0..1 |
| `settle_seconds` | 0.3 | A soil grain at rest this long becomes ground again |
| `rest_speed` | 0.25 | Slower than this, m/s, a grain rests |
| `pore_water` | 0.3 | Water a soaked soil grain holds in its pores, as a share of its volume (0..0.6) |
| `drying_hours` | 6 | Hours for soaked ground away from water to dry out |

The local renderer reconstructs separate surfaces for each material and
water from overlapping density kernels. Surface nets sample occupied
tiles only. Soil uses irregular lobes, water uses a smooth surface, and
airborne samples stretch along their velocity. Large loads use coarser
sampling and scattered debris can fall back to faceted fragments. Local
loads use the terrain and transparent water passes. Remote snapshots
retain their existing grain representation. The
surface approximates the load. The inventory uses the volume per solver
sample and the tool's carried fractions. A visual fragment has no separate
mass. Water impacts feed horizontal flux into the shallow field. Small
ballistic drops and soil fines are visual effects.

In scene 160 a material may specify `cohesion` in m/s² (0–100, default 0).
It scales the short-range attraction of grains of the same material.
Damp soil holds together more strongly, saturated mud loses this bond,
and grains separate when the relative speed or gap exceeds the bond limit.
This is a reduced clump model with no permanent fracture history.

How grains behave:

- Each substep predicts positions under gravity, pushes overlapping grains
  apart (shared by mass), holds grains out of solid shapes and the sites'
  ground, and takes friction from the slip of every contact. Overlap left
  from the last substep is resolved without adding speed, and a push adds at
  most 0.5 m/s, so a pile or a rising floor does not launch grains.
- **Soil** grains take their material's density and slide at its repose
  angle: their friction is `tan(repose_degrees)`.
- **Water** grains slip on everything and share velocity with their
  neighbours (`water_viscosity`); they flow out of a tipped container and
  spread.
- Grains collide with every solid collider: mechanics bodies (also hollow
  ones made of `parts`), scene bodies and terrain. They push moving bodies
  back with the impulse that holds them: a bucket's motors carry the weight
  of its load.
- Under the sites' water a grain is buoyed by the water's density and
  dragged.
- A grain that touches a body, off the ground, is part of a **load**, and so
  is every grain off the ground resting on it. A load never settles.
- A soil grain at rest (not in a load) for `settle_seconds` becomes ground:
  its volume is laid on the column under it (half) and its eight neighbours
  (the other half). A water grain joins the sites' water as soon as it
  touches the ground or the water, unless it is in a load.

**Moisture.** With `loose`, every column has a moisture, 0 (dry) to 1
(soaked), updated twice a second: 1 under the sites' water, 0.7 of its
wettest neighbour's beside it (a damp bank fading over a few columns), and
otherwise drying by 1 per `drying_hours`. Wet ground is drawn darker.

- A grain tool's grains carry the moisture of the ground they were cut
  from: digging in a lake brings mud, digging dry ground brings dry soil.
  `spill` sets it.
- Soil touching water grains, or under the sites' water, soaks it up (wet
  through in about two seconds).
- Damp soil holds together: its friction rises to 1.7 times its dry
  friction at moisture 0.6. Wetter, it turns to mud: past 0.8 it flows and
  shares velocity like water, with a quarter of its dry friction when
  soaked.
- A soil grain that becomes ground wets the column it lands on with its
  moisture.
- **Pore water.** A grain tool's wet grain takes `moisture · pore_water`
  of its volume from the sites' water over where it is made (none where
  there is no water there: a damp bank gives damp soil, not water). Spilled
  mud brings its own. When the grain becomes ground, that water runs out
  where it lands. For a closed site, track surface water, water grains and
  pore water together, including the water in incomplete tool loads.
  Surface pickup requires enough water in the source cell for a full
  water grain. A smaller amount stays in that cell.

`inspect` reports `loose`: grains, held (in loads), moving, soil volume per
material, soil grains by wetness (dry, damp, mud), pore water, columns of wet ground,
water volume, totals spawned and settled, water returned and the
bodies pushed last tick. Grains and ground moisture are in checkpoints and portable saves.

### Grain tools

A tool with `grains` digs with the shape of its body and carries what it
digs as grains. Its `shape` is then the body's **hollow** in the body's frame
(a bucket's inside: a box, turned with the body; a sphere or a cylinder
counts by its bounding box).

- Each tick, where the body's underside is over a column, or within one
  column of it, and the body presses the ground at least as hard as the top
  material's cutting resistance (as a contact tool), the column is cut to
  2.5 cm below the underside. The ground is a surface through column
  centres, so the columns around the footprint come down too, and the body
  sinks as hard as it is pushed.
- What is cut becomes soil grains in the hollow's free places, lowest
  first, then in a heap above the rim (up to half the hollow's narrower
  half width, narrowing as it rises; only its own friction holds it). A
  full hollow stops the cut. The tool also checks its rated capacity and
  the global grain limit before cutting. Fractions wait in the tool's load
  by material with their moisture and pore water. An explicit `unload`
  deposits those fractions and returns their water at the destination.
  Physical grains stay in the solver and pour out by tipping the tool.
- Under the sites' water, the hollow's free places fill with water grains,
  taken from the water. Soil cut under water pushes the water grains out
  of its places, back into the water.
- Grains in the hollow are a load: they stay until the body tilts them out,
  and they slide and pour out at their own friction, water first.
- The work of cutting slows the body, as for a contact tool.

**With an edge** (a bucket's lip, scene 159) the tool cuts like a blade:

- Moving against `inward` faster than 2 cm/s, the edge also cuts the slice
  of ground it swept this tick, down to the edge, without needing pressure.
  An edge drawn through the ground towards the machine scrapes a layer as
  deep as it went in.
- Everything the tool cuts enters through the edge: soil grains appear in
  the hollow's free places nearest the edge, moving with the edge plus
  inward at its advance speed (at least 0.5 m/s), and the grain solver
  carries them in. The hollow fills from the mouth back. Admission is limited
  to one row per step within seven radii of the lip. A short render interpolation
  starts the new surface at the nearest point on the cutting edge.
- Upside down (the hollow's up pointing below the horizon), the tool cuts
  nothing.
- Cost: a full demo bucket (about 70 grains) adds about 0.7 ms per tick in
  release; a few hundred grains run on one thread.

## Surface detail

A material's `surface` draws detail where the material is exposed, computed
per pixel from world position with no textures: `grain` mottles the colour
and bumps the shading at features of `size_m`, and `stones` covers that share
of the surface with stones or clods a little smaller than `size_m`. Detail
fades where its features shrink under a pixel. Without `surface` (or with
zeroes) the material draws as flat colour at no extra cost. On cut slopes the
detail follows the stratum each vertex exposes, so the layers read as
different soils.

## Tools

A tool is a shape carried by a body, a scene entity (a player, an NPC, a
vehicle) or a mechanics body by ID. Each tick its body moved at least
`min_speed`, the shape is placed at the body's pose and works the ground:

| Field | Meaning |
| --- | --- |
| `id`, `body` | Tool ID; the entity or mechanics body carrying it |
| `shape` | Working shape in the body's frame: centre relative to the body; a box turns with the body's heading plus its own yaw |
| `mode` | `dig` (into the tool's load, a bucket or shovel), `push` (a blade cutting above the shape's bottom and pushing ahead along the body's heading), `level` (cut above, fill below) |
| `strength` | Hardness still cut, 0..1 |
| `capacity_m3` | Limits new pickup. For grain tools it includes soil, water grains in the hollow and carried fractions |
| `min_speed` | m/s the body must move for the tool to work |
| `heading` | `body` (turns with the body: machines, vehicles) or `motion` (faces the way the body moves: characters, whose bodies do not turn) |
| `contact` | Scene 153: the tool works by force instead of by reach (below) |
| `grains` | Scene 158, dig mode, needs `loose`: the tool digs with its body's own shape and fills its hollow with grains (see [Grain tools](#grain-tools)) |
| `edge` | Scene 159, grain tools: the cutting edge, `start` and `end` in the body's frame and `inward` (from the edge into the hollow); see [Grain tools](#grain-tools) |
| `blade` | Scene 160, body-facing contact push box. Sets drawbar limit and optional grade stop |
| `power_assist` | Scene 161, optional, defaults to false. Supply cutting power externally to a grading blade or grain bucket |

### Grading a road

Use a dedicated moving blade body and a `push` tool with `contact: true`.
The lower front edge of its working box faces local +Z after the box yaw.
For a vehicle driving along +X, set the yaw to 90 degrees. In
[the quarry example](../examples/earthwork/README.md) the blade has
`"blade": {"grade_y": 2.30, "max_force_n": 150000}`. Omit `grade_y` for
a free edge that follows the lift joint. This option only affects the blade
body. Put tracks and load-bearing chassis colliders on separate bodies.

Advancing or lowering the lip cuts the strip of columns across its span.
The lip follows the hinge rotation even with stationary tracks. All removed
volume first moves forward. A strip steeper than the material's repose angle
can spread into adjacent rows ahead, over a pressure zone of one blade height.
The rest of the pile moves through the same neighbour transfers as any bank.
The blade retains the pile across its width. Soil escapes around the open ends,
through a gap under a raised edge or over the crest as it fills. Lifting and
reversing leaves the pile in the terrain.

With normal power, the impulse opposes travel, using cutting resistance for
estimated fresh soil and sliding friction for the pile. Available effort
limits penetration. Hard ground and separate stones retain rigid contacts.
Ordinary push tools use the existing rules.

The [river valley](../examples/vale-dos-rios/README.md) omits `grade_y` and
opts its two tools into `power_assist`. This bypasses the blade drawbar limit
and cutting drag, and supplies bucket penetration pressure without charging
the moving body for the work. Material hardness, finite site depth, geometry,
capacity, the mass of the load and the stability of the carrier still apply.
Use `strength` to choose which strata yield to the tool.

The model estimates the fresh surface one blade height ahead. Accuracy
depends on cell size, pose and speed. It resolves one column vertically,
allows slumping over the rim and under a lifted edge, and skips jumps
over eight cells in a tick. It approximates soil pressure and side flow.
It has no calibrated soil stress model or compaction.

### Contact tools

With `contact: true` a tool cuts only what its body presses hard enough, and
cutting costs the body work:

- Each tick the contact force between the body and the ground, over the
  shape's footprint, gives a pressure. The tool works only when it reaches the
  `resistance_kpa` of the material exposed under the shape (100 kPa when the
  material sets none: loose soil; clay ~300; soft rock thousands).
- The work of cutting, resistance × volume cut (1 kPa = 1 kJ/m³), comes out of
  the body's motion as a force against it, never more than stops it. A pile a
  blade pushes ahead costs only its sliding friction once it was cut.
- So a machine with too little force or traction stalls in hard ground, and a
  weak press does not cut at all; the static rule (pressure ≥ resistance) and
  the work rule agree: a steady push cuts when force > resistance × area.
- Give a contact tool `min_speed: 0`: a bucket pressed into the ground is
  held still by it until it cuts, so a speed gate would never let it start.
- The body must collide with the ground (it presses on it), and the shape
  must reach past the body's colliders by at least a cell on every side: the
  ground under a narrower cut is interpolated from the uncut cells around it,
  so the body stays on it.
- `inspect` gives each contact tool's last `pressure_kpa` and `resisting_n`
  (the cutting force, averaged over about 10 ticks).

A `push` or `level` tool on a body that stands on the ground it cuts needs its
shape's bottom at or above the body's feet: lower, the body drops into its own
cut every tick and digs itself down.

A game builds an excavator, a bulldozer, a shovel or a plough from these:
bodies and links for the machine, a tool on the bucket or blade, and
`unload` where the bucket tips. `inspect` lists each tool with its body, whether
the body exists and the load per material.

## Editor

The editor's **Terreno escavável…** window (top bar) shows each site's
settling columns, changed chunks, water volume, erosion totals, material
volumes and tools, edits the document as a form built from its schema and
composes actions the same way. *Aplicar* sends `replace`, *Gravar na cena*
`bake`, *Remover* an empty `replace` and *Aplicar ações* `act`, the same
`earthwork` operations MCP clients send; document changes need the scene
paused.

## Multiplayer

A host shares its running ground with remote clients (protocol 10, content
18). Since protocol 14 every snapshot also carries the loose grains (up to
4096, in centimetres, with material and moisture; about 6 bytes each), which
clients draw as small boxes in the material's colour, darker when wet, or the
water's. The content carries the document the host's ground started from; every
chunk whose ground or water differs from it then follows on a reliable
stream of its own (deflated JSON with each chunk's host revisions): water at
most five times a second, a chunk's ground at most once a second, since
erosion wears it a little all the time. A client keeps a drawn copy and takes
only newer revisions, so messages may arrive in any order. While hosting,
`act` works on the running ground while playing; `replace` and `bake` are
refused, since they would leave the clients' content behind. The host's
`inspect_multiplayer_host` counts `earthwork_feed_bytes`, and a client's
`inspect_multiplayer_client` reports its `earthwork` copy (updates applied,
chunks held, ground and water volume).

## Saves

Native checkpoints (version 7) store each site's changed chunks with their
exact column heights, chunks awaiting a rebuild, the settling queue in order,
the water (depth, flux, sediment and wear in every chunk that holds any, wet
and changed chunks, erosion totals), the ground body and chunk colliders by
handle, tool loads and resting stones. A run saved, continued and loaded
continues identically. Portable saves (version 4) store the same without
backend handles and rebuild the chunk colliders on load; ground and water
continue identically, bodies within float rounding (their contact caches are
rebuilt). Drawn meshes are rebuilt on load in both.

## Measured

Release build, Apple M-series, `inspect_performance` and profiled `capture`
(see [performance baseline](performance-baseline.md)).

| Case | Result |
| --- | --- |
| 512×512 site (256×256 m at 0.5 m), digging and dumping continuously while playing | 495 bites in 10 s, tick 0.14 ms mean, earthwork phase 0.06 ms (peak 0.78) |
| Frame build after a bite | 0.1–0.25 ms; ~4 chunks uploaded |
| Drawing the 512×512 site, 1920×1080 | 253,000 vertices drawn (levels 12/20/72/152 chunks), 16 MB resident |
| Earthwork ground at 1920×1080 with its own pipeline (no material evaluation) | scene pass 1.2 ms GPU, same image (8.5 ms with the generic scene pipeline) |
| 128×128 site: lake behind a clay dam, a breach, a spring | earthwork phase 0.1–0.2 ms per tick, volume conserved to the litre |
| 512×512 site flooded end to end (192,000 m³ over 260,000 wet columns, a 40 m³/s spring), machine under load | earthwork phase 2.0–2.5 ms per tick: passes 0.6 ms on up to 8 threads, step overhead 0.6 ms, 16 water meshes 0.5–0.9 ms; scene pass 1.1 ms GPU |
| A 2 m³/s spring running 24 m down a 1 m trench to a dug plain, with erosion, 60 s | channel floor lowered 0.1–0.3 m, deepest at the drop into the plain; a 0.5 m fan at the mouth; 16.1 m³ worn, 4.0 m³ dropped, 0.9 m³ in suspension, the rest carried out through open edges (ground change matches to 0.01 m³); erosion 0.05–0.09 ms per tick, earthwork phase 0.2–0.37 ms |
| Ground at 1920×1080 filling the view, five materials with `surface` (grain, stones) | scene pass 2.4–3.2 ms GPU (machine under load); 1.15 ms without `surface` |
| Host and client, channel with erosion; a 12×10×12 m dig on the host while playing; 16 s | client ground and water volume equal to the host's once the host pauses (36 423.63 m³ and 13.67 m³), images alike; feed about 76 KB/s with erosion running |
| Checkpoint round trip: channel with erosion, a floating log; save, 5 s, load, 5 s | ground, water, erosion totals, material volumes and the log identical to the run without the round trip; portable save: identical but the log 5×10⁻⁷ m off |
| A crate (150 kg, 0.8 m), a rock (300 kg, 0.3 m radius) and a character dropped in a 2.3 m pond | the crate floats with its centre at the surface, the rock sinks to the bottom, the character floats with 0.57 m of its centre under water (80% submerged) |
| Scene dynamic boxes (0.8 m) with density 600, 900 and 2600 kg/m³ and none, in a 2.3 m pond | wood settles with its centre 0.02–0.04 m under the surface (0.08 expected), ice 0.36 (0.32), stone on the bottom, the box without density on the surface |
| A character walking with a blade (`push`, `heading: motion`, bottom at its feet) in six directions | walks 3.7–4.0 m/s every way, as without the tool; with the blade facing a fixed direction it stalled in all but one |
| A character walking with a dig tool (box 1.0×0.6×1.2 m under its feet), capacity 3 m³ | historical, before the capacity fix: filled 3.09 m³ in under a second; `unload` returns it, volume conserved |
| Contact `dig` tool (0.8×0.6 m edge) pressed down by a slider motor at 0.3 m/s into soil of 100 kPa | 80 kN cuts at 0.25 m/s (1.75 m³ in 6 s); 30 kN (63 kPa) does not cut; with 1000 kPa soil 80 kN does not cut |
| 800 kg four-wheeled machine with a welded 2.6 m blade (contact `push`, cut level at the blade's edge), wheels driven at 2.5 m/s | soil of 20 kPa: the blade rides on it, 1.6 m/s; 5 kPa: cuts and slows from 0.6 to 0.2 m/s as the pile grows; 1 kPa: 0.4–0.8 m/s |
| 1000 granular stones falling on a site | granular 17.6 ms peak tick; with `absorb` the tick falls to 7 ms by 8 s; with `max_moving_stones: 300` the peak is 5 ms and 0.24 ms by 8 s |

## Limits and next

- Height field only: no overhangs or tunnels (massifs and volumetric terrain
  keep those). Massif cuts and terrain do not yet write into sites.
- Editable sites remain separate from the planet runtime. The experimental
  [puddle adapter](weather.md#puddle-models) uses the water solver on a
  moving local terrain sample. In multiplayer remote clients draw the ground but
  do not collide with it locally (they do not simulate), and cannot act on it.
- Replays re-run water, erosion, settling and tools from recorded inputs, but
  `act` on the running ground is not recorded: exporting a replay after one is
  refused (reset first). The replay check compares bodies and actors, not the
  ground itself.
- Surface detail is procedural (no image textures); water is flat colour.
- Water has no waves or foam; erosion carries one material per column.
- A native checkpoint taken while a tool cuts under a body that stands on
  the ground continues identically for two ticks, then drifts (a 5 kPa
  dozer: 1.5 cm after 25 ticks): the ground colliders rebuilt after the
  cut are not yet reproduced bit for bit. With no cut in progress it is
  identical. This was so before contact tools.
- A tool without `contact` works by shape alone: it does not slow its body.
  Contact work counts the gross cut including a leveller's own fill.
  Pressure is taken over the whole footprint.
