# Live gameplay controls

Open a game project with an entry scene in `ignis.project.json`. The
companion window belongs to the same process, gameplay session and graphics
device as the game. To start both windows from an Ignis checkout, run

```sh
target/release/ignis --project /absolute/path/to/game --play --live-controls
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
- **Clima → Esmaecimento máximo a 1 km** sets the extra contrast loss at
  100% relative humidity. The panel shows the current loss at 100 m and
  1 km. Mute precipitation with **Ativa** to judge the air alone. Set the
  maximum to zero to compare against the dry atmosphere without changing
  the rain/snow mix. See [humidity and aerial perspective](weather.md#humidity-and-aerial-perspective).
- **Clima → Luz e atmosfera** estimates cloud cover from the current
  precipitation rate. Clear **Cobertura automática pela precipitação** to
  hold a particular cover, even in dry weather. **Opacidade das nuvens**
  controls how strongly the cover changes sunlight and atmospheric colour.
  **Sol e densidade do ar** adjusts direct sunlight and the extra storm
  haze. The total at 1 km includes base density, humidity and extra haze.
  Editing opacity, cloud colour or extra haze fixes just that value.
  Check its automatic control to follow the weather again.
- **Clima → Luz e atmosfera → Resposta do clima** shows the current
  wet and storm weights and the sustained wind speed. Set the input
  thresholds and target values here. For the default storm, try 32 mm/h
  of liquid rain at 94% humidity and at least 24 m/s mean wind.
- **Clima → Luz e atmosfera → Cores do clima** lets you tint the clouds.
  Under **Personalizar paleta**, pick colours for horizon air, sky and
  diffuse light, solar glow, direct sunlight, rain and snow. For precise
  art direction set cloud opacity to zero. **Restaurar luz e cores** drops
  the override and leaves precipitation and wind untouched. See the
  [gameplay controls and environment settings](weather.md#weather-lighting).
- **Clima → Profundidade da chuva** controls focus distance, near blur
  and the share of samples allocated to the denser volume. **Alcance e
  transparência** adjusts visibility range, base opacity, the near limit
  of the dense volume and five relative opacity values. Increasing focus
  also raises the range if needed. **Restaurar profundidade** restores
  just these parameters. The budget stays in **Distribuição**.
- **Clima → Flocos de neve** controls wind response, flutter and rotation.
  **Tamanho e queda** adjusts diameter, the proportion of smaller flakes,
  terminal speed and orientation. **Foco e transparência** controls the
  distance distribution, near blur and opacity. **Restaurar flocos** restores
  just the scene's flake settings. Use **Neve** under **Precipitação** and
  check the local snow fraction. These are [airborne effects](weather.md#falling-snow).
- **Clima → Superfícies e poças** reports local saturation by material,
  canopy exposure, water depth and distance to the deepest sampled pool.
  **Neve acumulada e degelo** controls density, canopy capacity, visible
  relief on wood and the temperature response. In **Acumular precipitação**,
  set hours, minutes and seconds per click. Each click adds that interval at
  the current rate to the existing surface state. Two clicks of **Acumular
  +10 h** add 20 hours. The manual total excludes scene pre-roll and normal
  gameplay. **Limpar água e neve** clears both stores and the manual total.
  Pause to hold the result. For gradual drying or thaw, turn off **Ativa**
  under precipitation, leave **Receber chuva e neve** enabled and resume.
  **Resposta dos materiais** controls
  capture, retention, drying, darkening, roughness and sky reflection.
  Choose **Visual** or **Fluidos · Earthwork** under **Poças nas depressões**.
  Clear and apply the same interval after each switch for a fresh comparison.
  Earthwork is the default. **Ondas e luz na água** adjusts the local
  wave resolution, spacing, damping, player displacement, wind ripples
  and bed caustics. Turn off **Simular marolas locais** to keep the
  regional water alone with its lighting. [Wave settings and limits](weather.md#player-waves-and-water-lighting).
  **Armazenamento no solo e nas copas** sets
  storage, infiltration, seepage and drip rates. The panel separates
  material wetness from physical soil saturation and local water volume.
  See [precipitation receivers](weather.md#precipitation-receivers) and
  [snow on branches](weather.md#snow-on-branches).
- **Clima → Vento** adjusts the same horizontal mean as the **Vento** tab.
  Both speed sliders cover 0–50 m/s. For higher speeds, edit the number
  directly. Changing the speed keeps the direction, vertical component,
  gusts and turbulence. The local wind readout includes those variations.
  In this shortcut, **Calmo** clears the base field immediately and
  **Restaurar vento** restores the scene wind immediately.
- **Vento → Interferência no vento** controls the shared
  [local velocity field](wind.md#local-refinement-around-obstacles).
  Configure spacing, reach, resistance and priority by category or by
  selected body. **Controles avançados → Exibir vetores de vento** shows
  the local velocity arrows. Restore the scene settings to resume automatic
  activation with interactive mist.
- **Neblina** controls [volumetric mist](mist.md). In an empty scene, turn
  on **Exibir neblina e gases** for a morning bank or choose **Densa** for
  thicker fog. Each preset button adds a bank at the current location.
  **Floresta** and **Água** also enable automatic formation. Select a bank
  to tune its density, colour, height, footprint and response to wind.
  **Centralizar aqui** moves its horizontal centre to your current location.
  The bank stays there as you walk. Use **Vento** to change the airflow.
  **Deslocar gás com os corpos** previews the wake of nearby moving bodies.
  Adding the first bank turns this on. To inspect the wake, choose **Calmo**
  in the wind controls, set a bank height of 1.5 m, switch to third person
  and walk across the bank. Stop to watch the trail fill back in. The
  preview leaves authored gas volumes and contact events unchanged.
  **Luz e sombras**, **Estrutura dos bancos**, **Formação automática** and
  **Qualidade da neblina** apply across the document. To compare with the
  original scene, choose **Restaurar neblina da cena**. This discards only
  the session's mist adjustments. The global visibility switch also hides
  smoke and gas but leaves physical interactions running.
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
Planetary rain drives local films and splashes. Earthwork exchanges water
across five resolutions. Switching to Visual clears the regional inventory.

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
  "intensity_mm_h":24,"air_c":-6,"humidity":0.94,"humidity_haze_1km":0.30,"particles":6600,
  "reference_y_m":0,"cooling_c_per_km":6.5,"fall_height_m":8,
  "start_s":0,"duration_s":86400
}}}
```

The response includes the settings, active state, number of candidates
before clipping (`sample_count`), local air temperature,
snow fraction, additional contrast loss at 1 km (`humidity_fade_1km`, as
a fraction) and last sampled wind in metres per second. Surface drift
continues across changes and pauses with the simulation. Motion samples
wind every six ticks. Orbital views omit the visual sample.

```json
{"op":"set_planet_precipitation","settings":null}
```
