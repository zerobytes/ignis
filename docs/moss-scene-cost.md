# Ancestral moss scene cost

The user reported about1FPS while inspecting the tree. Native offscreen captures
at2048x1474 used the existing `IGNIS_HORIZON_PROFILE=1` GPU pass timestamps and
warm second frames. Camera, light and geometry were retained during temporary
material ablations; the diagnostic session never saved over the authored scene.

| Temporary state | GPU main pass(ms) | GPU shadow(ms) | CPU draw preparation(ms) |
|---|---:|---:|---:|
| Original40% moss, stochastic sampling |477.36|24.04|6.71|
| Same geometry, ordinary moss sampling |377.24|13.48|6.47|
| Same geometry, constant moss material |351.43|16.02|6.52|
| Moss moved outside camera/shadow bounds |428.89|12.61|6.79|
| Moss outside bounds, constant wood material |50.74|14.09|6.33|

The source contains8,287,270 triangles; the original coating accounts for3,224,097.
The report's triangle count describes source geometry, not exact visible triangles
in every ablation. The two full PBR materials use139,117,328 GPU data bytes in the
current float-buffer representation. Warm uploads stay stable; the measured cost
is predominantly GPU shading, not procedural regeneration inside every frame.
Exposed anatomical bark is particularly expensive. Removing moss alone exposes
more of that material, so coverage reduction is not a guaranteed speedup.

These are diagnostic timings on this camera/device. Capture wall time includes
GPU wait, readback and PNG encoding; its reciprocal is not gameplay FPS. Warm
per-state numbers are diagnostic samples, not a statistical performance study.
Full-scene values and adapter counters are in
`artifacts/moss-layer/performance-before.json`.

The shader previously evaluated two extra height samples for both anatomical and
triplanar bump materials regardless of the existing `NormalFilter` setting. It
now respects Screen (reuse the shaded height's quad derivatives) versus Pixel
(explicit neighbouring-sample differences). Both modes retain height shading,
PBR detail and geometry. Their small shading differences need visual review;
the source settings and editor controls retain the explicit quality/cost choice.

A cheaper derivative path does not solve all remaining rendering work. The hero
asset still carries millions of triangles, skin chart queries and large float PBR
maps. Coating-aware LOD, compact/hardware texture storage and cheaper anatomical
surface lookup remain separate work; this change does not certify a forest at
playable FPS.

## Current update and live window

The updated tree uses30% requested coverage (29.99999512% measured) and40% linear
edge darkening. With the same geometry, switching from explicit neighbouring
height queries to screen derivatives changed the main pass473.93→332.00ms, and
GPU shadow+scene496.46→347.22ms. This is an improvement, not interactive readiness.
The display finish differs slightly; both normal filters remain configurable.

An actual paused native editor window then measured2.353 present calls/s,
424.997ms/frame, at2085x1474 in Immediate mode over a1.275s published window
(3intervals), after8seconds of continuous redraw. Renderer counters reported
7,798,755 source triangles,866,668,716 allocated geometry bytes,139,117,328
procedural material bytes, no geometric LOD substitutions, and stable geometry/
material uploads. Device:Apple M4Pro/Metal. This short observation confirms that
fluency remains poor; it is not a statistical gameplay/scanout guarantee.

The measurement mode was disabled afterward and the tree left open. Records:
`artifacts/moss-layer/edge-observations.json`, `live-observations.json`.
