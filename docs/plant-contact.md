# Player contact with vegetation

Aurora dos Pinheiros is the central working scene for Ignis. It is a local
project outside the repository. Its entry scene comes from the project
manifest. The same options work in other single-player planet projects.

## Choose what moves

Add this member to the scene's `*.runtime.json` companion to enable it on
open. Each switch defaults to false. The settings belong to the session and
survive a reset. Changing them through MCP leaves the file unchanged.

```json
{
  "plant_contact": {
    "grass": true,
    "branches": true,
    "articulated": true
  }
}
```

For a live change, send an `engine_command` request such as

```json
{"command":{"op":"set_plant_contact","grass":true,"branches":false,"articulated":true}}
```

- `grass` bends nearby blades and plumes on the continuous planet field.
- `branches` affects shared geometry whose generated material has limb or
  flutter response. Motion is attenuated toward the trunk and the base.
  Distant image representations do not receive contacts.
- `articulated` replaces the surface player's visible box with a walking
  mannequin. The same sixteen capsules define its surface and load the
  vegetation. With this option off, contact follows the actual player box.
  The existing box controller always handles movement against terrain.
  The supported player height is 1–2 m with width and depth up to 1.2 m.

Use Tab in the local surface view to see the player in third person. Walk with
WASD. First person hides the body and keeps its contacts. The global orbit
view has no contact rendering. To disable everything, send
`{"command":{"op":"set_plant_contact"}}`. With both vegetation switches off,
the engine skips the solver. The mannequin can still draw on its own.

`inspect_planet_runtime.plant_contact` reports the current switches, number of
capsules, loaded lattice cells, peak displacement in metres and nearest
flexible plant placement in the local frame. A cell under load may contain
no vegetation. The counters describe the force field. Inspect the particular
plant in a capture to see whether its geometry moves.

## Response and cost

Each 60 Hz step uses the actual displacement after character collision.
The stride follows horizontal distance. The direction of each contact
combines the outward surface normal and motion of the body part. A damped
spring at each sample responds to contact, then relaxes toward zero. The
4 × 2.4 × 4 m volume follows the player in whole 10 cm increments, retaining
the wake in place as the planet anchor moves. This bounds memory and work
independently of the size of the forest. Samples leaving the volume expire.
Fast travel can skip contacts between ticks.

Two arrays of 38,400 nodes hold the moving lattice. An RGBA8 signed texture
takes 150 KiB per renderer and carries displacement and strength. Disabled
sessions retain the texture binding and skip field uploads. The vertex stage
checks proximity before sampling. Grass samples near the foot and higher up
the stem. Its bend increases with height from a fixed root, redirecting the
wind bend under load. Branch geometry samples the field after wind sway.
Both camera and shadow passes read the same field. Branch contact bypasses
the static shadow cache to keep moving casters current.

The response is one-way and local to the surface player. It does not
constrain the controller, solve each branch joint, guarantee separation,
break stems, or persist tracks. The mannequin approximates a walking body.
Arbitrary skinned avatars and multiple actors are outside this adapter.
