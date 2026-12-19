# Ignis — working notes for Claude

Ignis is a Rust 3D game engine: the foundation and construction tools for any 3D
game, with abstract, parameter-driven, reusable systems, operated AI first and
human second. The native editor and MCP clients drive the same typed command API.

## Read first

- [docs/vision.md](docs/vision.md) — the principles. Check every design decision
  and change against them; where the code contradicts them, the code changes.
- [docs/extension-model.md](docs/extension-model.md) — how plugins and data
  extend the engine (open decision).
- [docs/overview.md](docs/overview.md) and [docs/status.md](docs/status.md) — how
  the pieces fit and what works today.
- [docs/development.md](docs/development.md) — local workflow and app install.

## Key entry points

| Path | Role |
| --- | --- |
| `src/engine.rs` | `Command` enum and the shared `execute` dispatcher |
| `src/physics.rs` | `Simulation` and the per-tick system order |
| `src/render.rs` | wgpu renderer |
| `src/render_pipelines.rs` | Pipeline registry, precompiled while loading |
| `src/mcp.rs` | MCP stdio transport; schema generated from `Request` |
| `src/service.rs` | Project-root services, files and capture |
| `src/model.rs` | `Scene`, `Entity` and format versioning |

## Rules

- **Branch policy.** Develop only on the existing `center` branch. Maintainers
  integrate `center` into `main` by pull request. Create a branch only on an
  explicit user request. See the [Git workflow](docs/development.md).
- **MCP and editor parity.** Never add a game or editor control that exists only
  in the UI. Expose it through the shared dispatcher (and so MCP) first or at the
  same time.
- **No pipeline compiles during gameplay.** Ask `render_pipelines` for shaders,
  layouts and pipelines and declare new ones in their system's warmup (see
  [docs/pipeline-precache.md](docs/pipeline-precache.md)).
- **Validate before mutating**, preserve IDs, and version every persisted format.
- **Offline first.** Single player must work without network, account or server.
- **Games live outside this repository** (for example `../land-of-survivors`).
  Never add demos, game projects, ready-made assets or game-specific code here;
  `assets/` is ignored by Git (see docs/development.md).
- **No automated tests until the engine is far more complete.** Breaking
  decisions happen all the time, so tests would be rewritten constantly. Do not
  write, port or fix tests; delete a suite that stops compiling. Validate each
  milestone with the build, clippy, the demos over MCP (`scripts/show_demo.py
  <demo> --check`) and checkpoint/replay through MCP (see docs/development.md).
- Do not push or publish without the owner's authorization.

## Checks used by CI

```bash
cargo clippy --locked --no-default-features --all-targets -- -D warnings
cargo build --locked --no-default-features --bin ignis
```

The repository is not rustfmt-clean, so CI does not check formatting; run
rustfmt only on files you create.
