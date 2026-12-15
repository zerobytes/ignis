# Pipeline precache

The first time a GPU pipeline is used, the driver compiles it, which can stall
that frame by tens of milliseconds. Ignis compiles every pipeline while loading
instead, as Unreal's PSO precaching does, so the first spell of a fight never
stutters.

## The registry

`src/render_pipelines.rs` owns every shader module, bind group layout, pipeline
layout, render pipeline and compute pipeline of a device. Systems ask it, never
the device: `clippy.toml` forbids `wgpu::Device::create_render_pipeline`,
`create_compute_pipeline`, `create_shader_module`, `create_bind_group_layout`
and `create_pipeline_layout` outside it.

Each request is keyed by its whole description: shader source, entry points,
override constants, vertex layouts, target formats, blend, depth and primitive
state. Asking twice returns the same object without compiling again.

## Loading

`Renderer::new` installs the registry in its loading phase and compiles, in
parallel:

1. the scene pipelines (`src/render/core_pipelines.rs`, one per `Kind`) next to
   the systems built at startup (instancing, particles, outline);
2. the warmups of systems built later (`src/render/warmup.rs`): transparency
   composition, atmospheric edges, screen obscurance, sampled coverage, object
   atlases, the surface field variants and surface compaction. These run inside
   one error scope; a warmup that fails is forgotten and compiles on first use.

Tool passes (impostor bake, volume density, planet reference capture) open
their own loading section with `Registry::loading()` instead of being warmed.

A scene declares the effects its abilities may play: every particle source
named by a program cue (`particles::Frame::declare`). When the declaration
changes, the renderer sizes the particle pool for the scene budget, keeps the
effects' images resident and keeps the transparency targets allocated, so the
first cast uploads and allocates nothing.

## Late compilations

A pipeline first compiled after loading is still created, so nothing breaks,
but it is printed with its cost as `LATE PIPELINE COMPILATION` and counted in
the renderer diagnostics (`adapter.pipelines` of a capture reply). Release
builds warn; debug builds print an error, and `IGNIS_LATE_PIPELINES=panic`
turns it into a panic. Fix it by adding the pipeline to its system's warmup.

`IGNIS_PIPELINE_PRECACHE=0` restores sequential, on-demand compilation to
measure what the precache saves.

## Disk cache

On Vulkan, pipelines go through a `wgpu::PipelineCache` saved under
`IGNIS_PIPELINE_CACHE_DIR` (default the user cache directory) when loading
ends. Metal and DX12 have no such cache in wgpu (the OS keeps its own shader
cache); there the step is skipped. `IGNIS_PIPELINE_DISK_CACHE=0` disables it.

## Measurements (M-series Mac, Metal, release)

| | Startup loading, cold OS cache | Startup, warm | First fireball |
| --- | --- | --- | --- |
| Before (sequential, on demand) | 3137 ms, 51 render + 22 compute | 219 ms | 31 ms stall compiling `surface composition` |
| After (registry, parallel) | 1619 ms, 71 render + 25 compute | 152 ms | no compilation |

Scenes: program cues (three fireball casts), particle fire, native tree, fox
character, NPC character controller and terrain walk; no late compilation in
any of them.

## Cold compile time and call sites

Metal's shader cache is system-wide and keyed by shader source. After any
change to `scene.wgsl`, the first process to load a renderer compiles every
scene pipeline from scratch in `MTLCompilerService`; later processes hit the
cache.

The Metal compiler inlines every function call. A large function reached
from many call sites is therefore compiled once per site. `recipe_tile_sample`
is the whole procedural material interpreter (rock, marble, noise layers).
It was reached through `recipe_sample`, with four sites per call, from about
fifteen places: relief marching, triplanar, anatomy and the pixel-gradient
neighbours. So each heavy scene fragment pipeline took 46–57 s to compile
cold. That made the first capture of a fresh build take over three minutes,
and `capture_multiplayer` in `scripts/verify_wind_network.py` timed out.

Those places now share one call site each: a loop that runs once without
the lattice and three times with it, and loops over the sample and its two
pixel neighbours. Each pipeline now compiles cold in 3–5 s, and the rendered
images are unchanged bit for bit (rock and marble galleries).

Keep it that way when writing shaders. To evaluate a heavy function at
several points, use one call inside a loop, not several calls. To measure a
change, translate it with naga and time `makeRenderPipelineState` on a
source that isn't cached yet.
