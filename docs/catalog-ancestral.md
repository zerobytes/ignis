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
