# Player contact with vegetation

Aurora dos Pinheiros is the central working scene for Ignis. It is a local
project outside the repository. Its entry scene comes from the project
manifest. The same options work in other single-player planet projects.

## The entity owns its force

Give the emitting entity a single [component](components.md) in the scene.
A player, NPC or other entity can expose the same data to any reader.

```json
{"components":{"contact_force":{"enabled":true,"strength":1.0}}}
```

Without this component, or when disabled or at zero strength, the entity
supplies no contact. Projects using the old surface switches must add the
component to their player. Strength is a relative multiplier from 0 to 4.
The default is 1 when enabled. It affects pressure. A solid branch still
blocks any enabled, nonzero source.

Use **Cena → Exercer força ao encostar** and **Intensidade** in the live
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
| `solid_wood` | true | False omits this plant from the wood collision index. |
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
- `solid_wood` enables **Cena → Colidir com troncos e galhos**. The player
  stops or slides along the woody axes, including small branches. Leaves,
  needles and grass remain passable. This is independent of **Deslocar
  galhos**, which controls the visible response. Changes affect the next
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
by the instances and remains available for live switching. With collision
off, movement skips the wood query. With collision on, each step transforms
the player's movement bounds into the local frame of nearby resident
placements. Only candidate spans enter the same Rapier sweep as the ground.
The controller can slide along a branch or stand on a low one.

Inspect `plant_contact.wood_spans` for the last candidate count and
`plant_contact.wood_hits` for the last movement sweep's wood contacts.
Several hits may come from one branch. Compare `controller.desired_translation`
and `controller.corrected_translation` while walking into it.

The collider follows the resting skeleton, including placement, rotation
and scale. Wind, local bending, sculpted bark and the mannequin's swinging
limbs can produce small visible overlaps or gaps. This requires a single
botanical recipe and its generated wood asset in each landmark resource.
An arbitrary imported mesh has no implicit wood collider.

## Response and cost

Each 60 Hz step uses the actual displacement after character collision.
The stride follows horizontal distance. The direction of each contact
combines the outward surface normal and motion of the body part. Two damped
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
wind bend under load. Branch geometry samples the field after wind sway.
Both camera and shadow passes read the same field. Branch contact bypasses
the static shadow cache to keep moving casters current.

Flexible deformation is local to the surface player. It does not solve each
branch joint, break stems or persist tracks. The mannequin approximates a walking body.
Arbitrary skinned avatars and multiple actors are outside this adapter.
