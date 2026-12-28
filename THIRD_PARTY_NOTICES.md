# Third-party materials

The root Ignis Engine Commercial Source License 1.0 covers the original Ignis
work offered in this distribution. It does not replace the licenses or ownership
of third-party materials, or revoke earlier grants for previously published copies.

| Component | Location | License and provenance |
| --- | --- | --- |
| Boolmesh 0.2.2, mesh Boolean kernel (unmodified Cargo dependency) | `Cargo.toml` / `Cargo.lock` | MPL-2.0; copyright Saki Komikado; pinned source package https://crates.io/crates/boolmesh/0.2.2 and upstream https://github.com/komietty/boolmesh. License retained at `licenses/boolmesh-MPL-2.0.txt`. The dependency retains its own license. |
| img2threejs camera-fitting and tapered-sweep subset | `scripts/vendor/img2threejs/` | Apache-2.0; upstream authors, revision and changes in `NOTICE.md`; full license retained in `LICENSE`. |
| Three.js, website renderer | `website/dist/assets/vendor/` | MIT; copyright and license in `LICENSE`. The website renderer is separate from the Rust engine. |
| Space Grotesk, website font | `website/dist/assets/space-grotesk.ttf` | SIL Open Font License 1.1; copyright and license in `font-license.txt`. |

Marching Cubes lookup data in `src/volume_terrain/tables.rs` comes from
[PyMCubes](https://github.com/pmneila/PyMCubes), copyright 2012–2015 P. M. Neila,
BSD-3-Clause. Its complete license is retained in that source file and
`licenses/PyMCubes-BSD-3-Clause.txt`. The field,
extractor, GPU backend and integration are original Ignis code. Density operations
are based on Ryan Geiss's GPU Gems 3 chapter 1 and the companion `density.h`;
NVIDIA demo code/textures are not distributed here.

Rust dependencies are recorded in `Cargo.toml` and `Cargo.lock`. They retain
their upstream licenses; obtain the applicable notices when redistributing
binaries. The root license is not a blanket license for the dependency graph.

Reference inputs without established redistribution permission are omitted from
the public source export. Some research documents and scripts describe local
inputs or generated `artifacts/` that are not included. Do not infer a license
for external material from those descriptions.

Games, scenes and other original content you create with Ignis belong to you,
subject to any third-party material you choose to include. Distributing Ignis
code or binaries in your product still requires compliance with their licenses.

## Wobble FX

Native adaptations of [dxu/wobble-fx](https://github.com/dxu/wobble-fx/tree/d5b1d662859a0cbd421bcb8e885ae4158655eb4d) water and snow algorithms.

MIT License

Copyright (c) 2026 dxu

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
