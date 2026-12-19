# Player contact with vegetation

Aurora dos Pinheiros is the central working scene for Ignis. It is a local
project outside the repository. Its entry scene comes from the project
manifest. The same options work in other single-player planet projects.

## The entity owns its force

Give the emitting entity a single [component](components.md) in the scene.
A player, NPC or other entity can expose the same data to any reader.

```json
{"components":{"contact_force":{"enabled":true,"strength":1.0,"collides":true}}}
```

The component gives readers two independent signals. An enabled emitter
supplies pressure at a relative strength from 0 to 4 (default 1). Zero
strength turns off pressure. The optional `collides` flag declares a solid
boundary. For example, `{"enabled":false,"collides":true}` lets the wind
press vegetation against a passive body. When the flag is absent it follows
active emission for compatibility. An entity without the component supplies
neither signal. Read the resolved flag through
`Simulation::contact_emitter(id).collides()` or
`inspect_planet_runtime.contact_force.collides`.

Use **Cena → Exercer força ao encostar**, **Intensidade** and
**Corpo sólido para contato** in the live
panel, or send the same operation through MCP.

```json
{"command":{"op":"components","operation":{"op":"set","entity":"player","component":"contact_force","value":{"enabled":true,"strength":0.5}}}}
```

The existing component API handles set, remove and inspect. The continuous
surface session permits mutations of this component only. Reset restores
the authored entity. Other live surface switches survive reset.

In Rust, `Simulation::contact_emitter(id)` reads the effective setting.
`Simulation::contact_force(id)` returns an optional sample with local position,
velocity and strength. `sample.direction()` returns zero at rest. A stationary
body still presses vegetation. The MCP snapshot is
`inspect_planet_runtime.contact_force`. The position stays near the origin
on the transported surface because the world frame follows the player.

## The plant owns its response

Use **Vegetação → Resposta a forças externas** and apply the recipe. The
same `settings.contact` record goes in species settings or in a complete
recipe for the `botany` operations `preview` and `publish`. For example, a
tree with yielding shoots and solid axes starting at 2 cm radius can use
the following recipe fragment.

```json
{
  "version": 36,
  "settings": {
    "contact": {
      "wood_flex": 0.6,
      "foliage_flex": 1.0,
      "recovery": 0.7,
      "solid_wood": true,
      "blocking_radius_m": 0.02
    }
  }
}
```

| Recipe setting | Default | Effect |
| --- | --- | --- |
| `wood_flex`, `foliage_flex` | 1 each | 0 keeps the tissue still under contact, 1 uses its generated compliance, up to 2 increases it within the bend limit. |
| `recovery` | 0.5 | 0 selects slow elastic recovery, 1 selects fast recovery. The middle preserves the generated balance. |
| `solid_wood` | true | False lets the controller pass through this plant even when stiff. |
| `blocking_radius_m` | 0 | The minimum radius for blocking after instance scale. Smaller spans can still bend. |

Recipes through version 35 use the defaults. For custom values, update
the recipe to version 36 and regenerate its assets. Existing packages
retain their original geometry. Their wind coefficients supply the limb
mode for the default response. Wind continues independently of contact.

The generator in `src/botany/contact` owns the spring field, tissue
coefficients and collision index. Tree materials share a representative
limb mode derived from length, section and material stiffness, with separate
wood and leaf gains. Groundcover uses each blade's own length, thickness,
width, modulus and density. The continuous field has 24 blade identities
and one combined stem/plume slot. Inspect `inspect_planet_runtime.grass.contact`
for their gain and fast-mode weight. Prepared templates use the same
calculation from their source recipes.

A gameplay adapter can feed a local `botany::contact::field::Field` with
`contact_force::Sample` and relative box or capsule shapes. Apply contacts
then integrate once per fixed tick. `displacement(point, flex)` samples the
response before root constraints. The current surface adapter connects
the local player's body to nearby field and tree geometry.

## Choose the surface budget

Add this member to the scene's `*.runtime.json` companion to enable it on
open. Each switch defaults to false. The settings belong to the session and
survive a reset. Changing them through MCP leaves the file unchanged.

```json
{
  "plant_contact": {
    "grass": true,
    "branches": true,
    "solid_wood": true,
    "articulated": true
  }
}
```

For a live change, send an `engine_command` request such as

```json
{"command":{"op":"set_plant_contact","grass":true,"branches":true,"solid_wood":true,"articulated":true}}
```

- `grass` bends nearby blades and plumes on the continuous planet field.
- `branches` affects shared geometry whose generated material has limb or
  flutter response. Motion is attenuated toward the trunk and the base.
  Distant image representations do not receive contacts.
- `solid_wood` enables **Cena → Colidir com troncos e galhos**. A solid
  player stops or slides against resistant axes. With **Deslocar galhos**
  enabled, flexible branches can yield to the player's pressure. Disabling
  that switch makes every eligible axis rigid. Leaves, needles and grass
  remain passable. Changes affect the next
  movement step. When switching collision back on, first step clear of
  any wood you walked through. Enabling it inside intersecting branches
  can trap the controller until you switch it off and move clear.
- `articulated` replaces the surface player's visible box with a walking
  mannequin. The same sixteen capsules define its surface and load the
  vegetation. With this option off, contact follows the actual player box.
  The existing box controller handles movement against terrain and wood.
  The supported player height is 1–2 m with width and depth up to 1.2 m.

Use Tab in the local surface view to see the player in third person. Walk with
WASD. First person hides the body and keeps its contacts. The global orbit
view has no contact rendering. To disable everything, send
`{"command":{"op":"set_plant_contact"}}`. With grass and branch deformation
off, the engine skips the lattice solver. The mannequin and wood collision
can each run independently.

`inspect_planet_runtime.plant_contact` reports the current switches, number of
capsules, loaded lattice cells, peak displacement in metres and nearest
flexible plant placement in the local frame. A cell under load may contain
no vegetation. The counters describe the force field. Inspect the particular
plant in a capture to see whether its geometry moves.

## Wood collision

At environment load, Ignis builds one spatial index per botanical template
from its grown axis curves before releasing the recipe. Adjacent samples
form capsules using the larger of their section radii. The index is shared
by the instances. A step queries nearby placements when bending or
blocking is enabled and a corresponding entity signal is present.

Each axis accumulates the cantilever compliance integral
`∫ (L − x)² / (E I) dx` along its tapered sections. For a round section
`I = π r⁴ / 4`. Developmental stiffness scales Young’s modulus. The
translation compliance at the parent insertion also moves the child.
The reduced mass uses 0.236 times the integrated mass of the axis,
using organ density and section area. Uniform scale multiplies mass by
its cube and divides compliance by the scale.

### Bending from the graft to the tip

The plant first computes the wind-only centreline. Contact rotations
persist per loaded section and relax toward zero at 4–18 per second,
depending on mass, compliance and recovery. The solver reapplies those
rotations over the current wind pose before looking for penetration.
An articulated player loads the plant through its individual capsules.
A box player uses the controller envelope.

Up to four alternating passes correct the deepest overlap per candidate
section against the predicted body. Each normal correction uses the sum
of squared transverse lever arms weighted by `ds / EI` through the grafts.
The solver refits the supporting chain before the next contact. A unit
emitter supplies a nominal 180 N limit per correction. This is a local
geometric approximation with bounded rotations, not a global force balance.
An articulated player can clear a flexible shaft if it misses every
predicted capsule by at least 5 mm. Stiff wood stays in the controller sweep.

For a transverse force `F` at arc length `a`, the bending moment at
`s` is `F max(a − s, 0)`. A distributed transverse load `q` adds
`q (L − s)² / 2`. The solver integrates `dθ = M ds / (E I)` over the
taper. It rotates each rest segment through its midpoint orientation
and carries the end orientation into the next segment. This preserves
segment lengths. Outboard of the hand the point load adds no more
curvature. That part of the rod follows the new tangent.

For example, a 2 m branch tapering from 5 cm to 1 cm diameter has
625 times as much section inertia at the base as at the tip. Pushing
halfway along it loads the first metre. Pushing at its tip also loads the
thin outer metre and doubles the moment at the base for the same force.
The graft inherits its parent’s translation and rotation. A strong trunk
therefore behaves approximately as a clamp. Multiple sections of the same axis can carry
contact simultaneously.

The [wind response](wind.md#trees-in-strong-wind) uses the natural
frequency to interpolate between fast and slow pressure histories.
As a safeguard for vanishing radii, wind alone can add at most one
radian per axis per unit of filtered drag (1 m²/s²), distributed by
section length. This lets fine tips unwind as the airflow dies away.
Each new turn uses the tangent after the parent rotation. Cumulative
rotation soft-limits to 1.08 radians per root axis and 1.4 per branch.
These are gameplay parameters. The model omits fracture, plasticity,
torsional modes and exact continuous collision detection.

Inspect the latest step under `inspect_planet_runtime.plant_contact`.

| Field | Meaning |
| --- | --- |
| `wood_spans` | Resistant candidates submitted to the sweep |
| `wood_hits` | Sweep contacts, possibly several on the same branch |
| `yielding_spans` | Displaced candidates clear of the articulated body |
| `loaded_spans` | Actual span loads, independent of the generic lattice |
| `wood_deflection_meters` | Largest section displacement from pressure relative to the wind-only pose |
| `contact_deflection_meters` | Largest displacement at an active point of pressure relative to the wind-only pose |
| `wind_deflection_meters` | Largest section displacement in the wind-only pose |
| `bending_axes` | Axes carrying pressure or recovering from it |
| `posed_trees` | Placements in the local joint buffer |

## Wind and the body boundary

The surface and shadow vertex passes combine wind, flutter, branch pressure
and spring recovery before enforcing the solid boundary. Grass sweeps from
the blade base, with the root pinned. Unbound wood and foliage sweep from their
rest vertices. Bound geometry only projects residual overlap after the rod solve. A crossing slides along a supporting plane of the box or
capsule. Two further projection passes handle overlapping joints. A small
margin allows for interpolation between vertices. Passive bodies use the
same projection without allocating a pressure lattice.

A nearby tree samples the world wind at its placement. Its trunk
carries the projected crown area and each branch carries a band of
foliage along its length. The load follows the horizontal wind and
grows with speed squared, with streamlining above a pressure scale of
1,200 m²/s². Pressure is applied to the wind-bent shaft. The controller
and the renderer read the resulting pose. Wind can change which
sections block motion. It does not impart an impulse to the player.

The near wood hierarchy and foliage copies bind once to their nearest
rest sections using the template index. Each leaf copy rides the same
insertion for all its vertices and both crossed cards. The camera and
shadow shaders interpolate joint transforms. This geometric binding can
choose the wrong axis where branches cross. Coarse triangles can still
span a joint between constrained vertices.

The local budget is 262,144 joint transforms (8 MiB of GPU texture).
Placements nearest the crown edge have priority. A three-metre transition
blends back to the material wind model outside the crown. Other geometry
and distant images use the generated trunk and limb bending powers with
a bounded strong-wind response. The detailed path requires a recipe
and matching plant package with clustered wood and instanced foliage.
Unbound geometry retains the local contact field.

## Response and cost

The 60 Hz body lattice uses actual displacement after character collision.
The stride follows horizontal distance. The direction of each contact
combines the outward surface normal and motion of the body part. Overlapping capsules blend by squared amplitude. Two damped
springs per sample respond to contact, then relax toward zero. Each
receiver mixes them with its generated weight. Turning the emitter off
lets the wake settle and releases the lattice once it is at rest. The
4 × 2.4 × 4 m volume follows the player in whole 10 cm increments, retaining
the wake in place as the planet anchor moves. This bounds memory and work
independently of the size of the forest. Samples leaving the volume expire.
Fast travel can skip contacts between ticks.

Two arrays of 38,400 nodes hold the moving lattice. An RGBA8 signed texture
takes 300 KiB per renderer and carries both spring modes. Idle
sessions retain the texture binding and skip field uploads. The vertex stage
checks proximity before sampling. Grass samples near the foot and higher up
the stem. Its bend increases with height from a fixed root, redirecting the
wind bend under load. Unbound branch geometry samples the field after wind sway.
Both camera and shadow passes read the same field. Branch contact bypasses
the static shadow cache to keep moving casters current.

Detailed contact is local to the surface player. Tracks expire in memory. The mannequin approximates a walking body.
Arbitrary skinned avatars and multiple actors are outside this adapter.
