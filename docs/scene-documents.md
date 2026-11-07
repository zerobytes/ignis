# Scene documents and project navigation

The project browser selects a scene on a single click. Double-click, Enter, or
the labelled Open action opens it. Every scene row has a scene icon, a readable
name, a type label, a path, and its open/modified/entry status. Selection alone
never replaces a document.

Opening a scene creates a document tab; opening an already-open path activates
its existing tab without reading over its in-memory edits. Horizontal scrolling
keeps every tab accessible. There is no additional fixed tab cap; existing
project-manifest, file and scene-resource limits still apply. A tab owns its authoring
engine/history, saved revision, view, selection and scene-specific tool state.
Inactive scenes do not simulate. Switching requires a paused local editor and
preserves each document's undo/redo without cloning its scene or rebuilding its
physics. Changing projects or closing the application considers every dirty tab.
Closing one dirty tab requires Save, Discard, or Cancel; saving failure cannot
continue into a close. Saving as another open document's path is rejected.
Untitled documents can be named in the save prompt. Saving a new project-local
scene also registers it in the manifest without overwriting an unregistered file.
Independent game-UI and motion-library editors remain service-wide; closing a
scene tab does not discard these separate authored libraries.

## Contract and implementation decision

Document identity is session-local and separate from the scene path. Scene,
replay, project and editor layout formats are unchanged. Document management is
exposed through the shared dispatcher/MCP. Existing OpenProjectScene and
NewProjectScene preserve current work by opening another tab. Project replacement
still requires an explicit discard decision. Old direct LoadScene remains a
replacement command and is guarded in the editor UI.

Move an Engine and its associated editing state when activating a document;
retain inactive engines in a dynamic session collection. A lightweight tab list
does not copy meshes. Reject new/switch operations during multiplayer or playback
before reading/publishing candidates. Prepare candidates before changing active
ownership. A monotonic activation revision prevents commands from an earlier
document view from matching a later one; refresh component selection references
and end live-edit coalescing when activating. GUI drafts are cancelled on a
document identity change.

Alternatives considered: saving/restoring JSON would lose unsaved history and
reconstruct physics on every switch; separate windows would not satisfy tabs;
keeping full Service objects would duplicate network/GPU/audio resources. Moving
the engine keeps its history and immutable mesh Arcs, at the cost of retaining
each open scene's CPU physics/history. Only the active document uses the shared
renderer; no background simulation or new GPU device per tab.

## Static review before implementation

1. Opening/switching is explicit user work, not a per-frame filesystem scan.
2. Switches move owned state; only the small editor settings/layout are copied
   when a fresh scene is opened. No scene/history serialization on switching.
3. Typed IDs and validated project-local paths; no format or dependency changes.
4. One shared backend for the project panel, document bar and MCP.
5. Dynamic tab list with no additional fixed cap; scene/asset budgets unchanged.
6. Existing active viewport renderer is reused; no additional GPU/readback work.
7. Sequential dispatcher and existing lock; no background jobs or workers.
8. Document identity/revision invalidates drafts; failed reads/writes preserve
   the active scene and all dirty documents.
9. Follow the November 5 no-new-tests policy: compile/static analysis and direct
   application/MCP inspection only; do not create or extend tests or harnesses.
10. Retained inactive physics/history and synchronous scene loading are explicit
    costs. Tabs are in-memory documents, not an autosave or crash-recovery claim.

## Delivery and direct inspection — November 7, 2026

Product release compilation succeeded. Direct MCP editing opened three scenes,
edited two, returned to the original, duplicated its retained object and undid
that operation using its retained history. Closing a dirty inactive tab, saving
over another open path, replacing a project with dirty background tabs and
exiting with dirty background tabs were refused. Saving an inactive tab left
the active tab unchanged; reopening an open scene retained its document and
edits. A stale revision from a previous activation was rejected.

The final release inspected through MCP was `156c0be4294dce29`: closing the last
clean document produced an untitled document, its edited scene was saved and
registered as Rascunho, and further scenes opened without replacing it. Final
capture: `artifacts/scene-documents/workspace/Estudo/artifacts/scene-tabs-final.png`.
The earlier three-document capture is beside it. The captures were visually
reviewed, including the project-browser footer and scene icons. The document
menu uses a drawn triangle to avoid a missing-font glyph.

No automated tests, cases, harnesses or verification scripts were created or
extended, and no automated suite was run. A strict product-only Clippy attempt
reported unrelated existing findings in botany, terrain/planet and render code;
the document module's collapsible branch was corrected. No repository-wide
clean-Clippy result is claimed. Native accessibility attachment timed out, so
physical mouse/keyboard interaction and human acceptance remain separate from
MCP inspection and real renderer captures.

Scene/document switching moves the engine and its CPU history; no background
simulation, scene clone or physics reconstruction was introduced on activation.
The browser allocates small metadata labels per frame and does not rescan files.
Project registration and writes remain synchronous and atomic per destination;
multi-document Save-and-continue stops on a failed save before closing/changing
projects. Saving some documents before a later failure is intentionally retained.
The native command loop stops processing drafts composed for an earlier document
after activation. Shared independent game-UI and animation libraries are preserved.

The single installation `/Applications/Ignis.app` already links to this checkout's
current release. No additional app or binary copy was created. A running editor
keeps its loaded code and must be saved/reopened to use a newer release. Parallel
groundcover and catalog work is outside this unit; its shared-file hunks are not
part of the document commit or a claim of validation for those features.
