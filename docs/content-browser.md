# Project content browser

The Project panel becomes Content (Conteúdo): a filesystem-backed browser of the
current game, rather than a flat manifest scene list. Reference: Unreal's Content
Browser navigation, Sources tree, filters and Asset View:
https://dev.epicgames.com/documentation/en-us/unreal-engine/content-browser-interface-in-unreal-engine

## Decision before implementation

Use the existing project root and real directories. Keep the manifest as the
authority for playable scenes and preserve scene document tabs. Do not introduce
a second asset database or migrate files automatically. File kinds are extension
hints, not proof that a document is valid or imported. Meshes/materials embedded
in scenes are not independent files and are not invented as filesystem entries.

The panel has a lazy folder tree, breadcrumbs, back/forward/up, search in the
current folder, type filters, list/tiles, details and explicit folder creation.
The Content shortcut in the bottom bar docks the browser beneath the viewport,
with room for icons and a folder tree, using existing editor layout actions. The
complete docking plan is validated before queuing it; repeated use activates the
existing lower panel. Layout limits fall back to opening the existing panel.
Saved layouts and legacy templates are not rewritten or migrated. Narrow panels
start in list view; wide panels start with icons. Either view is user-selectable.
Single click selects; double click/Enter navigates folders or opens registered
scenes in tabs. Other files have details and a copyable relative path; native
sources with existing safe preview/load commands can expose explicit actions.
Unregistered scene files remain visible with an explanation; opening does not
silently register or overwrite them. New scene creation retains its existing
dialog and manifest rules. Move/rename/delete and reference repair are outside
this increment: naive filesystem moves would break authored references.

## Static review before implementation

1. Directory I/O only on first open, navigation, refresh, filter/search gesture,
   tree expansion or a successful project write; no scanning in stable redraw.
2. Cache only directory metadata, never clone scenes, meshes or file payloads.
3. Share typed browse/folder commands between MCP and UI; no new dependency,
   Scene/replay/manifest/layout version or asset registry.
4. Reuse scene open/tab/save guards. Selection does not mutate a scene.
5. Page 256 entries with a visible continuation; no silent omission beyond a
   page. Lazy tree loads only requested directories. Search is folder-local.
6. Existing egui painter draws vector type icons; no thumbnails, texture decode,
   GPU passes/readbacks or simulation work.
7. Existing sequential dispatcher; no filesystem watcher, thread or lock added.
8. Root/manifest changes invalidate cache; manual refresh sees external changes.
   Resolve paths inside root, reject traversal and symlink escapes on operations;
   show unavailable links distinctly instead of treating them as openable assets.
9. No automated tests/cases/harnesses/scripts created or extended. Compile/static
   analysis and direct MCP/offscreen editor inspection under the user's policy.
10. Synchronous directory scans and metadata per page/gesture remain real costs.
    No global recursive search, universal asset editor, import, drag/drop, rename
    dependency repair or human native-input acceptance is claimed.

## Implementation review

The session's `content_revision` changes only after successful folder creation or
scene save. Both native and MCP writes therefore invalidate metadata caches;
ordinary scene edits/camera movement do not trigger directory I/O. Manifest/root
changes also invalidate the browser. Refresh reloads expanded tree nodes only;
pagination explicitly exposes the next 256 names, with folders first. Stable
redraw reads cached metadata, prepares one scene-document list and paints at most
one page. Typed filtering is metadata-only and keeps navigation folders visible.

Folder creation uses the same product name validation and root resolver as other
authoring commands. Existing folders are never overwritten. External/dangling
links appear unavailable and cannot be navigated/opened. Non-UTF-8 or overlong
relative paths have a visible omission count; this is not a claim to open arbitrary
OS paths. Search and sorting do not read/parse assets or recurse through the game.

List cells have an explicit parent width rather than taking the grid's initial
minimum width. Selection reserves a fixed footer, so the first click does not
move an item away from the second click. Scene activation still uses
OpenProjectScene and all existing document/unsaved guards. Other file types open
an honest details view with path and size; there is no silent publish/import.

One directory scan per requested page, and separate cold folder-tree metadata,
are retained synchronous costs. Opened/expanded tree metadata grows with user
navigation, not a recursive startup index. Filename/type labels are small UI
allocations; no source geometry or GPU resource is copied. Refresh is explicit
for external filesystem edits; no watcher, background indexing or FPS claim.

## Direct inspection

An isolated MCP session opened the existing Estudo project and created Assets,
its Materiais/Particulas/Texturas/Vegetacao subfolders, Scripts and Audio through
CreateContentFolder. Real native material, particle and botany files, plus a PNG,
were copied into this demonstration's folders. Folder-only browsing, filename
search of registered scenes and typed particle/material/image listings returned
their actual relative paths, kinds and byte counts. A `..` folder request was
rejected by the shared resolver; creating Assets twice returned an error without
replacing it. Creating Audio after an existing editor capture changed the cached
panel's count from five to six without scene edits. This is direct product use,
not a new automated test/harness or a recursive-search/large-project benchmark.

The first sidebar capture exposed insufficient space. The bottom Content
shortcut now validates and queues existing Split/Close/Resize actions so the
browser has a wider area; the old default layout structure is retained for
legacy layout readers. The footer is compact and reserves the same height before
and after selection. Saving/loading a custom layout remains explicit.

Final release `b3d4bd75cd09bcf5` compiled successfully and was inspected through
the real executable. Shared Split/Close/Resize operations docked Content below
the viewport, then two registered scenes opened/activated without replacing
their documents. Final real renderer capture was visually reviewed:
`artifacts/scene-documents/workspace/Estudo/artifacts/content-browser.png`.
Native pointer/keyboard acceptance is separate from this MCP/offscreen evidence.
The user's running application was not restarted or closed; `/Applications/Ignis.app`
still symlinks the single canonical `target/release/ignis` and needs save/reopen
to load newer code. No installer or additional app/binary copy was produced.

Product-only check/compilation, formatting of the new modules and diff checks
were used; no automated tests, cases, harnesses or regression scripts were added,
expanded or run. Strict product-only Clippy reported ten existing findings in
other modules (botany, render, planet/grass and surface field), not the new
browser modules; repository-wide clean Clippy is not claimed. Source changes
from parallel fronts were preserved and are outside this delivery.
