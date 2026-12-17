# Ignis Director

Film the active, paused 3D scene from an editor or an MCP client. Director v1
animates cameras, lighting and optionally the visual wind field while the
world stays at the chosen simulation tick. A sequence is a separate JSON document with the extension
`.ignis-director`. Keep the scene and the sequence together. The sequence
stores the camera work, cuts and lighting overrides. It does not embed a world
snapshot. One sequence is active per project session and can be reused on a
different scene tab. Check the scene path and tick in `inspect` before filming.

## First film

Start the native editor from the repository root with the included cottage.

```sh
target/release/ignis --root . --scene examples/elven-cottage.scene.json --editor
```

1. Choose **Director** in the top workspace strip. Enter
   `examples/cottage.ignis-director` and choose **Abrir**. The sample runs for
   eight seconds at 24 fps. Its cuts are at frames 0, 60 and 120.
2. Choose **Monitor** and **Loop**. The monitor follows the active cut at the
   output aspect ratio. Pause or click in the timeline to inspect a frame.
   The white line is the playhead. The diamonds show keys for the selected
   camera and the global light. You can select a camera for editing independently
   of the one on air.
3. In **Trajetórias**, drag to orbit, Shift-drag to pan and scroll to zoom.
   This moves an independent stage camera. Choose **Voltar à vista da cena**
   to reset it to the editor view or to the player camera on a planet.
   Pull back to see the cameras. Drag a camera key to move it in the plane
   parallel to the view, or edit the XYZ fields for precise depth. Click a key
   to jump to it. Choose **+ Da vista** to create a camera from the editor view.
4. Move to another frame, reposition the editor view and use **Gravar posição,
   alvo e lente da vista**. Select a camera and choose **Cortar aqui** to take
   it live. Set **Curva** before recording a key. The key button beside a channel
   records its current value and outgoing curve. The minus removes a key.
5. Expand **Iluminação da sequência** to key light direction, linear color,
   intensity and ambient illumination. An unkeyed channel inherits the scene.
   Enable **Animar vento na filmagem** to advance the rendered wind field.
6. Enter a new sequence filename and choose **Salvar** to keep the original.
   Director has independent undo and redo. While the tab is open, the save
   and undo shortcuts apply to the film. Save scene edits separately.
7. Under **Render offline**, specify a new output path. Use a directory name
   without an extension for a PNG sequence, or a filename ending in `.mp4` for
   silent H.264 video. Export runs synchronously. The editor and other commands
   wait for it to finish. Use a short range via MCP for expensive shots.

## MCP workflow

Send each object below as the arguments to `engine_command` in the **same
session**. Start the engine with the same scene as above and `--mcp`. Add
`--editor` to share the session with a human. Headless capture needs a GPU.
The command schema is available via `tools/list`.

```jsonl
{"command":{"op":"director","operation":{"action":"load","path":"examples/cottage.ignis-director"}}}
{"command":{"op":"director","operation":{"action":"inspect"}}}
{"command":{"op":"director","operation":{"action":"sample","frame":60}}}
{"command":{"op":"director","operation":{"action":"compose","frame":60,"width":1280,"height":720,"points":[[1.35,1.98,2.4]],"occlusion":true}}}
{"command":{"op":"director","operation":{"action":"seek","frame":60,"preview":true}}}
{"command":{"op":"director","operation":{"action":"capture","frame":60,"path":"artifacts/door.png","width":1280,"height":720}}}
{"command":{"op":"director","operation":{"action":"export","path":"artifacts/lantern.mp4","width":1280,"height":720}}}
```

| Action | Effect |
| --- | --- |
| `stage` | Set a temporary trajectory view with `camera`. Pass `null` to reset it. This leaves the sequence, editor camera, player and undo history unchanged. |
| `new`, `load`, `save` | Start with the current stage camera, open or save a sequence. Paths are relative to the project root. |
| `inspect`, `sample` | Read the document, revision and cursor or resolve one frame without seeking. |
| `replace` | Submit a complete `sequence` taken from the sample file or inspector. Use this for coordinated edits across tracks. |
| `put_camera`, `cut` | Insert or replace a complete `camera` by ID, or set the camera ID at a particular `frame`. |
| `undo`, `redo` | Restore sequence edits. The history holds 32 previous documents. |
| `open`, `seek`, `play` | Set the editor panel's `open` flag, set `frame` and `preview`, or control loop playback with `playing`. Seeking pauses the sequence. |
| `compose` | Project up to 1024 world points in input order. Pixels start at the top left. Optional geometry rays use the mesh and box picking geometry up to 2M triangles. A clear ray cannot certify final visibility through effects or transparent surfaces. Use capture to check actual pixels. |
| `capture`, `export` | Return a real PNG and shot metadata, or render a range with optional inclusive `start` and exclusive `end`. The default covers every frame. |

Send `expected_director_revision` alongside `operation` to guard a shared edit
against stale authoring state. The outer `expected_revision` guards the world
separately. Invalid edits leave the prior sequence and history intact. Saving a
document or capturing an individual PNG can replace the named file. Export
requires a new destination and stages the result before publication.

## Filming on a planet

Open a compatible planet project, enter surface view and pause. Work in metres
relative to the current local anchor. The stage view starts at the player
camera if present. Both stage navigation and actual film cameras move freely
within the 125 m camera allowance of the resident terrain. They do not use
the player boom, sweep for collisions, stream new tiles or move the actor.
Check framing after walking to a different location. A sequence stores local
positions, so opening it elsewhere changes which landscape it films.

The monitor, `compose`, PNG and MP4 use the surface projection, including an
optional finite horizon. Unkeyed lighting inherits the local sun direction
and horizon atmosphere. A shot that would require terrain beyond the current
atmospheric coverage is rejected. Use `inspect` to read `available`,
`planet_surface`, `stage_camera`, `clip` and the current sample. While the panel
is open on a paused surface, `capture_editor` also supports the offscreen
Director layout. Orbital cameras and networking remain outside this mode.

To start a sequence from a specific angle, send the following commands with
the simulation paused. The last command restores the stage view. The camera
recorded by `new` stays in the sequence.

```jsonl
{"command":{"op":"director","operation":{"action":"stage","camera":{"position":[8,4,15],"target":[0,2,0],"fov_degrees":34}}}}
{"command":{"op":"director","operation":{"action":"new"}}}
{"command":{"op":"director","operation":{"action":"stage","camera":null}}}
```

## Timing and output

- Frames run from zero through `frames - 1`. An integer rate of 1–120 fps
  defines output time independently of viewport speed and physics. Preview
  follows elapsed time and may skip frames. Export samples every frame.
- Set `animate_wind` on the sequence with `replace` or the editor. It defaults
  to false, including for earlier files. When enabled, the render grid samples
  the paused wind time plus `frame / fps` seconds. `sample.wind_seconds` is
  null when the scene has no active render wind source. Seeking, looping and
  exporting a subrange all use absolute sequence frames. Grass and wind-enabled
  trees share this clock. For each shot the renderer reconstructs plant springs
  at the current camera from up to two seconds of recent wind, starting no
  earlier than frame zero. This keeps the result independent of seek order
  and leaves the live viewport's spring history intact. Physics, actor animation,
  particles and the live simulation clock stay at the paused tick.
- Independent scalar and XYZ tracks hold their first and last values beyond
  the keyed interval. Each key selects `hold`, `linear` (default), `smooth`
  (smoothstep) or `cubic` (Hermite with time-weighted neighboring tangents).
  The first cut must be at zero. A cut changes cameras on its own frame.
  Each camera keeps running on the same clock across cuts.
- V1 accepts up to 32 cameras, 21,600 frames and 1 MiB of compact sequence
  JSON. All sampled poses and lights must satisfy the native camera and light
  constraints, including the 10–120 degree vertical field of view.
- Offline Director captures start each frame with fresh temporal antialiasing,
  plant and generated LOD selection, and a fresh shadow map. A cut or a seek
  should not reuse the previous shot's image or its wind-blown shadows.
  The interactive viewport retains temporal history. GPU rendering can still
  produce small pixel differences between captures.
- Export dimensions are 64–2048 pixels per axis. PNG output includes a
  manifest and six-digit frame numbers in original sequence time. MP4 requires
  even dimensions and local FFmpeg with libx264. The engine checks
  `IGNIS_FFMPEG`, then `$HOME/.local/share/ignis/bin/ffmpeg`, then `PATH`.
  PNG output works independently of FFmpeg. V1 leaves video color metadata
  to the encoder. For color-critical work use the native sRGB PNG sequence
  and configure color management in the finishing tool.
- Use an offline scene or a supported planetary surface. The shot uses the
  authored world at the paused tick, without editor
  work lights, grid, selection or debug guides. Simulation recording, audio
  tracks, physical lens effects, independent studio lights and in-game
  cutscene playback remain future work.
