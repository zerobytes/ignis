# Quickstart

## Requirements

- Rust 1.88 or newer, including Cargo. Use a current stable toolchain if a locked
  dependency requires a newer compiler.
- Native compiler/linker tools. On macOS, install Xcode Command Line Tools
  (`xcode-select --install`) if they are missing.
- A compatible graphics driver for the wgpu backend when opening a window or
  capturing pixels. Plain inspection and simulation do not initialize a GPU.
- Python 3 for optional verification and authoring scripts. Individual research
  scripts may have additional dependencies; they are not needed for the first run.

Active desktop development and native acceptance currently center on macOS
Apple Silicon/Metal. Linux and Windows use the same Rust sources, but are not
promised as accepted desktop targets. On Linux, default device audio requires
ALSA development headers (`libasound2-dev` on Debian/Ubuntu); window integration
may require additional distro-specific development libraries. A build without
physical audio uses `cargo build --locked --release --no-default-features`.
This disables device output, not the internal sound model.

CI uses Rust 1.97.1 for a reproducible lint baseline, matching the development
toolchain used for this source preview. Newer compilers can introduce new lints.

## Build and inspect

```sh
git clone https://github.com/zerobytes/ignis.git
cd ignis
cargo build --locked --release
./target/release/ignis --help
./target/release/ignis --root "$PWD" \
  --command '{"command":{"op":"inspect"}}'
```

Inspection returns JSON. On Windows, use `target/release/ignis.exe`, your
checkout's absolute path and your shell's JSON quoting rules.

## Open the editor or play

```sh
./target/release/ignis --root "$PWD" --editor
```

Use `--window` instead of `--editor` for the playable view. **P** starts/pauses,
**WASD/arrows** moves and **R** resets. The default room is generated in memory.
You can start with a fresh checkout. To open your own project, use its
absolute folder path and the entry scene declared in `ignis.project.json`.

```sh
./target/release/ignis --project /absolute/path/to/game --play --live-controls
```

**F6** toggles the [live panel](live-controls.md). Planetary precipitation
requires a surface environment with a wind frame. Older documents may
refer to external scenes that are no longer in this repository.

## MCP walkthrough

Configure a local stdio MCP client as shown in the [README](../README.md#connect-an-agent).
Use absolute paths, not a literal `$PWD` inside JSON. Add `--editor` for a shared
visual session, or leave it out to run headlessly. Two processes are two
independent sessions. There is no HTTP MCP endpoint in this setup.

After the MCP handshake, `tools/list` exposes [Ignis Guide](guide.md) and
`engine_command` with its generated JSON Schema. To explore a single operation,
call `guide.describe` with `{"id":"generate"}`. Send the following arguments
to `engine_command` in an expendable scene:

```json
{"command":{"op":"inspect"}}
```

```json
{"command":{"op":"generate","recipe":{"width":16,"depth":14,"seed":42,"obstacles":4}}}
```

```json
{"command":{"op":"step","ticks":120}}
```

```json
{"command":{"op":"capture","path":"artifacts/view.png","width":1280,"height":900}}
```

`generate` replaces the scene: inspect first and save work you need to keep.
Use `expected_revision` for edits that must reject stale state. `capture`
returns an image block with actual rendered PNG pixels and state metadata.
The renderer initializes on demand. File paths are relative to `--root` unless
an operation explicitly selects a project folder. Logs go to stderr; stdout is
newline-delimited JSON-RPC. [Detailed contract](commands.md).

## Verification

For a source build, check the library and binary and inspect the
[Guide inventory](guide.md) without opening a window.

```sh
cargo clippy --locked --release --lib --bin ignis -- -D warnings
./target/release/ignis --command '{"command":{"op":"extension","name":"guide.coverage","params":{}}}'
```

Check the engine version and unresolved operation and tool ids. A complete
index alone cannot establish gameplay behavior or visual quality.
See the [contribution guidelines](../CONTRIBUTING.md).

## Troubleshooting

| Symptom | Next step |
| --- | --- |
| Compiler too old | Update Rust and retry with `--locked`; do not regenerate the lockfile just to suppress a setup error. |
| Audio headers missing | Install the native audio development package or build with `--no-default-features`. |
| GPU adapter unavailable | Update drivers; use `inspect` to separate simulation setup from graphics setup. A headless machine still needs a GPU/software adapter for capture. |
| MCP client cannot start | Confirm both absolute paths, executable permissions and that the client supports local stdio servers. |
| Scene or asset missing | Use the built-in room or point `--project` at your own project folder. Private reference inputs and generated artifacts are intentionally not bundled. |
| Replay rejected after rebuilding | Replays are scoped to their originating build. Use the documented scene or portable-save formats for the applicable persistence use case. |

For an unresolved problem, file a [bug report](https://github.com/zerobytes/ignis/issues/new?template=bug_report.yml)
with the revision, OS, Rust version and first failing command. Remove secrets
and private local paths from logs.
