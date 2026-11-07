# Ancestral tree catalog delivery

The approved original white tree, two white seed individuals and blue-lilac,
wine and pink individuals are prepared as separate catalog assets. Compact
first-party species/environment/palette records live in the independent
`ignis-catalog/recipes/ancestral` repository; generated meshes and full organ
snapshots are versioned release downloads, not large engine Git presets.

`scripts/author_catalog_ancestral.py` preserves the original/custom and colored
organ graphs, normalizes placement to the origin and explicitly prepares the
independent moss layer in the recorded environment. The two old white samples
are regenerated with seeds41/42 from the current dense-crown species profile.
The catalog authoring record pins input hashes and identifies this distinction.
Each native source and scene is saved with the prepared coating; standalone
source saving leaves world preparation records out, while the scene retains them.

`examples/export_web_meshes.rs` accepts an optional `prepared_scene`. It validates
the botanical binding against the standalone source, requires moss readiness and
exports only that source's owned parts. The native scene retains original
geometry, source binding, texture maps, rest/material coordinates and edge weights.
An explicit `portable_colors` presentation makes a copy with representative PBR
colors and compacts unused vertices. GLB and the web preview use that copy; the
full native scene is untouched. The portal discloses this appearance difference.

The full GLB is assembled from independently validated static parts. It is not
limited by the browser preview's aggregate192MiB transfer envelope. GLB still
has its u32 container length guard; native geometry checks remain in force.
The original tree with the thick moss layer contains5,498,763vertices and
10,578,105triangles; its reduced preview contains2,473,855vertices and
4,619,744triangles. These are asset counts, not an FPS certification.

The catalog's production packager, `tools/package_prepared_trees.py`, combines
the native scene, full portable GLB, exact editable botanical snapshot, compact
species file, pinned authoring record, license and member checksums. Package
integrity checks are part of export/publication, not a new regression/test suite.
It captures authoring bytes from a Git commit, preventing later content edits
from changing an in-progress package's provenance.

The source mode supports aging/growth authoring. Growth, pruning, placement or
structural changes require a new explicit world moss preparation. Browser/GLB
presentations are static. Native compatibility requires recipe34 / scene138.
No reference photos, game-extracted meshes or vendor texture packs are included.
Asset license is CC BY4.0, separately from the Ignis engine license.

## Publication — November 7, 2026

Catalog commit `d5ec9de07e824d3276fe7a619e4e2de75fd1a504` publishes all six
records (37 assets total). The immutable release is `ancestral-v1.0.0`; all
12 uploaded ZIP/preview files matched local sizes and GitHub-reported SHA-256.
Portal publication used isolated public-base PRs4/5, excluding unrelated engine
work. PR5 updates one numeric fixture in the existing oversized-preview case
from65 to97MiB; it adds no cases and preserves the rejection assertion/CI.

Both Firebase and GitHub Pages serve release
`6869a848ff44e68c0c47778e5abfaef62432269d28f9ee9518203d3bbdf7bcc3`; all148
served hashes were checked on each host. Pages' first file synchronization timed
out; a retry succeeded. The public Firebase page showed all six cards and the
local WebGPU preview rendered successfully. Native and browser appearance scopes
remain separate. Screenshot, upload/served integrity and publication records are
in `artifacts/catalog-ancestral/`. Current ZIPs/previews and editable authoring
scenes use stable asset paths; raw exporter duplicates were removed by packaging.

The native exporter/authoring changes remain in the local development history;
portal publication did not push unrelated engine commits. Native asset editing
still requires a build with the declared recipe34/scene138 support.
