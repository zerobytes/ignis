# Development workflow

The canonical source and Git history are maintained at
**https://github.com/zerobytes/ignis**. All new engine, documentation, asset and
website development belongs to this repository.

## Exclusive working scene

Use **Aurora dos Pinheiros** for all system development, integration and
visual evaluation. Open the project's entry scene, `scenes/aurora-chuva.scene.json`.
Keep the dry variant as a reference. Do not switch to a separate demo for
individual systems without an explicit request. Keep the private project,
sources and captures outside Git.

The rain appearance is awaiting art direction. The target is at least 25 FPS
on the reference Mac at unchanged resolution and visual quality. See
[live gameplay controls](live-controls.md) and
[player contact with vegetation](plant-contact.md).

## Working with Git

`center` is the sole development branch for Ignis. Use it for engine, tooling,
documentation and website work. Target `center` for contributions. Maintainers
integrate `center` into the protected `main` branch by pull request.

For a fresh development checkout, run

```sh
git clone --branch center https://github.com/zerobytes/ignis.git
```

The previous `bucket-edge` line was integrated before the history rewrite
that removed `examples/`. Port any outstanding edits onto `center` without
merging branches based on that earlier history.

Agents must work on the existing `center` branch.
Create a branch only when the user explicitly requests its creation. This
project rule applies across chats and worktrees, including temporary branches
and branches created implicitly by tools. A request to implement a feature,
isolate work, integrate changes or open a pull request grants no such permission.

For an existing checkout, confirm the selected branch before editing.

```sh
git status --short --branch
# Edit and run the checks appropriate to the change.
git add <changed-files>
git commit -m "Describe the change"
```

Use the public `origin` for maintainer pushes. A commit records work locally.
When publication is authorized, push `center` to `origin/center`.

Do not send changes to a second repository. A retained private repository is a
historical archive, not another development branch or a required mirror. The
earlier snapshot exporter is retained as a historical utility, not the normal
development or release process. Do not merge the pre-publication private Git
history into this repository. Port any needed changes onto `center`.

Local project context and reference inputs excluded by `.gitignore` stay on the
developer's machine. Do not force-add those files. Preserve upstream licenses
and include only assets that may be redistributed.

## Validation and versions

### Preserving results during refactoring

Preserve the developer's requested visual style and quality, from low poly to
realistic, and the behavior of existing scenes. Frame rate is the next priority.
Keep quality settings fixed when measuring performance. Changing resolution,
LOD, simulation fidelity or effects to recover lost FPS changes the result.

Before changing a subsystem, capture a representative scene in release mode.
Repeat the same camera, inputs, seed and simulation instants after the change.
Compare deterministic images pixel for pixel and inspect the affected state,
including rejected operations. Keep MCP commands, units and responses stable
and understandable without knowledge of internal wiring.

Check how the work scales before implementing a change. Identify what triggers
it and what sets its cost, such as the number of entities, contacts, vertices,
samples or commands. Account for allocations, data copies, GPU transfers and
synchronization. Keep work that only depends on edits out of the frame loop.
When a change affects a scaling factor, compare representative workloads at
different sizes. A small scene alone cannot rule out a regression at scale.

Compare repeated measurements on the same hardware after warmup. Keep the
viewport, presentation mode and workload fixed. Report native presentation FPS
separately from offscreen frame times and inspect slow frames as well as typical
ones. Investigate discrepancies before accepting a refactor. A reproducible
loss blocks acceptance. If measurement noise prevents a conclusion, report the
uncertainty and the coverage of the comparison.

### Temporary policy: no new automated tests

Effective November 5, 2026, by explicit user decision, do not create any new
automated tests for Ignis or the games in this checkout. Do not extend existing
tests or add test harnesses, regression scripts, or renamed substitutes for
automated tests. This applies across all project chats until the user explicitly
revokes the policy.

Prioritize implementation, compilation/static analysis, and direct use of the
application or MCP with inspection of the results. Automated suites are not a
routine delivery gate during this phase. Preserve existing tests and CI; their
deletion or modification is not authorized by this policy. Keep production input
validation and integrity guards. This policy overrides older instructions to
create tests or new verification scripts.

Follow [CONTRIBUTING.md](../CONTRIBUTING.md) and the
[quickstart](quickstart.md#verification) for validation. CI runs on public pushes
and pull requests. Use public commits and tags for releases; do not create a
parallel private version sequence.

## Local macOS application

The single local application is **`/Applications/Ignis.app`**, shown as **Ignis**
in Finder. Build and install from the canonical checkout:

```sh
cargo build --locked --release --bin ignis
python3 scripts/package_macos.py
open /Applications/Ignis.app
```

The app opens the editor's project browser by default. Its executable is always
a symbolic link to this checkout's `target/release/ignis`, so every successful
release build becomes the installed version immediately; repackaging is not
needed after each build. A running process retains its loaded code: save work,
close its window, and reopen Ignis to use the new build. Source changes become
available only after compilation succeeds. The checkout and build volume must
remain accessible; this is a local development installation, not a portable
distribution bundle.

When `land_of_survivors_app` has been built, the same installer links its current
example executable inside this bundle. `open -n /Applications/Ignis.app --args --game`
opens the game's title/character flow; `--game --play` enters with the
selected character. No second installed app or binary copy is created. The game
launcher `games/land-of-survivors/app.py` uses this installed entry when available.

Do not create additional installed apps for demos or modes. The Play and Wind
launchers use the same bundle and pass their scene/mode as arguments. Explicit
launcher arguments are passed through unchanged, with the checkout root set;
an invocation without arguments adds `--editor`. Legacy `--editor --install`
packaging flags remain compatible and install to the same single path.

The installer unregisters and removes recognized obsolete Editor/Play/Wind
launchers for this checkout, preserving running apps and unexpected contents.
It refuses to overwrite another checkout's canonical installation. Keep one
current release executable and incremental compiler state; do not retain old
bundles, versioned installers, or duplicate binaries. Deliveries involving the
engine must leave this installation pointing to their current successful build.

## Content library

The repository holds the engine, not content: whoever clones it to develop should
not download plants, characters or demos. `assets/` is ignored by Git. Ready-made
plants and materials are published in
[ignis-catalog](https://github.com/zerobytes/ignis-catalog); data the engine
itself embeds lives beside its code in `src/`.

Some authoring scripts, examples and older documents read or write files under
`assets/` (for example `assets/botany/`). To run them, put a copy of the library
at `assets/` in the checkout. Earlier versions of the files stay in Git history.

## Playable demo packages

A demo is an ordinary project outside this repository. To hand one out:

1. Get the executable: on macOS build `cargo build --release --bin ignis`;
   for Windows run the manual **Windows build** workflow on GitHub Actions and
   download `ignis.exe` from the run's artifacts.
2. Package the project:
   `scripts/package_demo.py ../my-demo --out ../my-demo-pack --exe ignis.exe --zip`.
   It copies only what the entry scene reaches (runtime companions, every JSON
   path, sidecars named after kept files) into `project/` and writes `Play.bat`,
   `play.command` and `play.sh`.
3. Check the package opens before sending it:
   `ignis --project ../my-demo-pack/project --play`.

`--project DIR` opens a project's entry scene the way the editor does
(planet runtime, grass and views included); `--play` starts it running.
Captures, artifacts and other scenes stay behind unless a kept file names
them; `--all-scenes` keeps every scene the project lists.

## Website publication

Website source and generated `website/dist` files use this same Git history.
When authorized to publish the website:

1. Run `python3 website/deploy.py --prepare` to refresh the release manifest.
2. Commit the intended website files on `center` and integrate them into
   public `main` through the normal pull request workflow.
3. Run `python3 website/deploy.py` to deploy and verify that exact static release
   on both Firebase Hosting and GitHub Pages.

The deployment command requires the static files to match committed public
`main`. It does not create remote-only source commits or push unrelated local
work. A mismatch stops publication and identifies the required commit/push step.
