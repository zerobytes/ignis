# Grassworks forest comparison — 2026-11-06

Sources inspected: https://grassworks.techredux.co/forest-demo and its delivered
script /forest-demo/skfNgkCU3K/PnxAZbNNx3xDRY.js, plus the vendor's public home page.
This is static inspection, not a measured browser GPU capture. The supplied user
image reports 43 FPS and 1.61M triangles; neither is an independent measurement.
No third-party implementation is incorporated into Ignis.

Concrete demo configuration in the delivered bundle:

- Grass tile size 10, maximum distance 160 (scene world units).
- Four grass tiers: detail/density 5/7.5, 3/2, 1/1, 1/1, with distance fractions
  0.2, 0.52, 0.8, 1 and transition widths 0.02 and 0.12.
- Grass casts no shadows and receives shadows in the configuration inspected.
- Renderer meshlet subsystem enables occlusion, LOD threshold 1.5, shadow LOD
  threshold 2. Presence of these settings is not a measured culling efficiency.
- High quality preset: pixel ratio 1, shadow resolution 2048, shadow distance 60.
  Ultra raises pixel ratio to 1.5. Ratio 1 need not equal device native density.
- Vendor describes WebGPU/TSL, instancing, camera-relative tiled residence,
  frustum/distance culling, and four independently configurable detail/density tiers.

Why this matters for Horizon:

The vendor deliberately bounds active grass and reduces both blade topology and
density. JavaScript orchestrates GPU rendering; it does not rasterize blades on
the CPU. Browser versus Rust alone does not explain the performance difference.
The demo's meshlet and independent shadow LOD path is materially more developed
than Horizon's experimental per-region face scan/index rewrite path.

Horizon currently still allows a near catalogue birch to return to 721,264 source
triangles. Eight full trees alone total 5,770,112, before source shadows. This is
not directly equivalent to the demo HUD's triangle counter, whose pass accounting
has not been verified. It nevertheless shows how poorly our current representation
budget matches the desired dense appearance. Existing Ignis botanical-valley
profiling also documents large submission cost and shadow work; occlusion alone
cannot repair those representation and batching costs.

Priority: bounded camera-relative groundcover, useful near/intermediate LODs,
independent shadow representations/budget, and GPU-driven clustered submission.
Compare at equal physical drawing-buffer resolution and comparable visual density.
The supplied reference is a valid product target; its scoped rendering does not
invalidate its quality. No claim of matching FPS, exact forest size, GPU memory,
actual runtime backend or tree topology is established by this inspection.
