# Live gameplay controls

Open the **Aurora dos Pinheiros** project with its local launcher. The
companion window belongs to the same process, gameplay session and graphics
device as the game. To start both windows from an Ignis checkout, run

```sh
target/release/ignis --project "$PWD/../ignis-aurora-dos-pinheiros" --play --live-controls
```

Use **F6** in the game to open or close the panel. Closing just the panel
keeps the game running and retains current values. Press **Esc** while looking
around to release the mouse. Changing focus releases movement keys. Closing
the game closes both windows.

The game clock keeps running while editing. Use **Pausar** to freeze time,
**Cena → Avançar um tick** to advance 1/60 of a second and **Retomar** to
continue. A paused time-dependent transition resumes on that clock.
The panel refreshes on input and samples telemetry every 250 ms. FPS refers
to game presentations. The controls never change the game's resolution.

## What changes

- **Clima** edits [surface precipitation](weather.md) including intensity,
  air temperature at a reference altitude, humidity, cooling with height,
  wind sampling height, particle budget and event schedule. The phase
  readout uses local air temperature. Chuva and Neve are shortcuts for
  warm and cold conditions. The start time is absolute simulation time in
  seconds. Iniciar agora moves the event start to the current clock.
  Switch off Ativa to mute the event. Restaurar clima returns to the
  environment's authored settings on the current clock. The intensity slider
  covers the visible range from 0 to 32 mm/h. The number accepts up to
  1000 mm/h. Above 32 mm/h use the particle budget to raise visual density.
  The sample count precedes camera clipping and distance fading.
- **Clima → Vento** adjusts the same horizontal mean as the **Vento** tab.
  Both speed sliders cover 0–50 m/s. For higher speeds, edit the number
  directly. Changing the speed keeps the direction, vertical component,
  gusts and turbulence. The local wind readout includes those variations.
  In this shortcut, **Calmo** clears the base field immediately and
  **Restaurar vento** restores the scene wind immediately.
- **Vento** edits the [world wind](wind.md) used by the vegetation and the
  precipitation. Dragging an input directly retargets the live field. The
  transition time applies to presets and restoring the wind on this tab.
  The mean excludes gusts, turbulence and local flow. Use Calmo to clear the
  whole base field. Existing local emitters retain their own lifetimes.
  Expand **Controles avançados** to edit individual components, gusts, turbulence,
  jets and vortices. The compass points right along +X and down along +Z.
- **Cena** controls the player's [contact force](plant-contact.md), including
  its strength. **Corpo sólido para contato** keeps a physical boundary
  even when the player emits no force. This component is shared across systems. The separate
  vegetation switches limit the receivers in the scene. The articulated
  player, camera mode, field of view, pitch and follow distance are also here.
  Select third person to see the body while walking.

Adjustments are local to the running session. Reopening the project loads
the authored values. All controls use the same gameplay commands as MCP.
Rain and snow are still visual in this planetary scene. Surface water,
canopy interception, soil moisture and gas forcing are outside this adapter.

## Gameplay and MCP

Rust callers can read `Engine::planet_precipitation()`, copy the current
`settings`, modify a member and call
`Engine::control_planet_precipitation(Some(settings))`. Pass `None` to restore
the environment. The command replaces the entire control object. Missing
members inside `event` use the shared precipitation defaults. For a partial
edit, read `inspect_planet_runtime.precipitation.settings` first, then send
the updated object via `engine_command`.

```json
{"op":"set_planet_precipitation","settings":{"enabled":true,"event":{
  "intensity_mm_h":24,"air_c":-6,"humidity":0.94,"particles":6600,
  "reference_y_m":0,"cooling_c_per_km":6.5,"fall_height_m":8,
  "start_s":0,"duration_s":86400
}}}
```

The response includes the settings, active state, local air temperature,
snow fraction and last sampled wind in metres per second. Surface drift
continues across changes and pauses with the simulation. Motion samples
wind every six ticks. Orbital views omit the visual sample.

```json
{"op":"set_planet_precipitation","settings":null}
```
