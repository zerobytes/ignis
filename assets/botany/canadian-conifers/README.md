# Canadian conical conifers

Original seeded, editable living botanical sources; CC BY4.0, Guilherme Oliveira /
Zerobytes. Based on the visual inventory in docs/canadian-conifers.md.

Three variants: classic, slender and broad. The lossless .ignis-botany.gz archives
contain complete native JSON curves/settings/living grammar, not frozen meshes.
Restore working JSON for the native Botany Load tool:

    python3 scripts/canadian_conifers.py --restore

Author again from examples/canadian-conifers.recipe.json:

    python3 scripts/canadian_conifers.py

Native sources use the current editor format (see decoded version); portable
source archives avoid storing uncompressed files above Git hosting limits.
Archive hashes in library.json refer to decoded native bytes. Material files
are native editable fixed maps plus recipes. Regenerable LOD sidecars, front/side
captures and native scenes are under artifacts/canadian-conifers, outside Git.

Needle blades are a reduced foliar-cluster representation rather than a literal
count/size of individual real needles. Growth timing and metres are authored,
not a biological calibration. Reproductive display durations are zero: generic
broadleaf flowers/red fruit are not conifer cones. Dense primary/twig attachments
use native separate sheath connections; this is not a unified wood boolean solid.
