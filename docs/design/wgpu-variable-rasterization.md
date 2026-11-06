# Native variable rasterization extension proposal

Status: design only; no driver extension or Horizon feature implemented.
Scope: experimental native Metal integration, with a possible separate upstream
contribution. No upstream submission/publication is authorized by this document.

## Evidence and API boundary

Ignis currently uses wgpu27. Local dependency sources are wgpu27.0.1,
wgpu-core27.0.3, wgpu-hal27.0.4 and wgpu-types27.0.1. The Metal backend uses
metal0.32/objc0.2.5; its bindings do not currently expose rasterization rate maps.
The integration point is wgpu-hal/src/metal/command.rs::begin_render_pass,
where the native MTLRenderPassDescriptor is created. Merely changing this
function would bypass required public validation and resource ownership.

Apple documents independent horizontal column rates and vertical row rates:
https://developer.apple.com/documentation/metal/mtlrasterizationratelayerdescriptor
A requested0.5 rate on both axes corresponds nominally to2x2 logical pixels;
the device selects supported rates meeting or exceeding the request.
This is NOT arbitrary per-cell depth-based VRS. Nearby detail in a row/column
can constrain reduction of distant content sharing that row/column.

## Proposed first vertical slice

1. Native device capability query for rasterization maps/layer count; do not
   infer support from a marketing GPU name or Apple family alone.
2. Owned rate-map resource created on the same device, with finite positive
   dimensions and finite rates in(0,1]. Separate logical and physical extents.
3. Optional Metal-only experimental render-pass attachment. Validate device,
   layers, attachment dimensions, viewport and resource lifetimes in core.
4. Map/decoder data for logical-to-physical reconstruction. Sampling color/depth,
   picking, screen-space effects and composition must use the correct domain.
5. All1.0 baseline, then uniform0.5, then nonuniform row/column rates. Only after
   those work should Horizon derive a conservative policy from scene depth.
6. Keep unsupported backends and the normal pass unchanged. Do not expose a
   portable per-pixel-distance API that Metal cannot faithfully implement.

## Acceptance and contribution boundary

Direct native use/captures and compilation/static analysis only during the user's
current no-new-tests period. Do not create a test harness or edit registry cache
sources. Keep any implementation patch versioned separately from registry files,
retain upstream licensing, and avoid embedding Ignis gameplay policy in wgpu.
No FPS claim before total cost includes reconstruction and depth preparation.
The4FPS Mars grass scene remains the eventual performance target, not evidence
that this feature alone can reach30FPS. No new local app bundle; keep the
canonical /Applications/Ignis.app symlink and preserve human sessions.
