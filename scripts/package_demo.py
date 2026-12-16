#!/usr/bin/env python3
"""Package an Ignis project as a playable demo folder.

The demo holds an engine executable, a trimmed copy of the project and
launchers that open its entry scene playing:

    <out>/ignis(.exe)
    <out>/project/ignis.project.json ...
    <out>/Play.bat, play.command, play.sh

Only what the entry scene reaches is copied. The packager starts from the
scenes it keeps (the entry scene, or every listed scene with --all-scenes)
and follows references:

- a scene's runtime companion (`foo.runtime.json` beside `foo.scene.json`);
- every JSON string that names a file or folder inside the project;
- sidecars named after a kept file (`foo.ignis-botany.ignis-plant-render`).

Kept folders are copied whole and kept JSON files are followed in turn.
Anything the engine reaches some other way (a path built in code) is not
seen here: check a package by opening it with `ignis --project <out>/project`
before handing it out.

Usage:
    package_demo.py PROJECT --out DIR [--exe PATH ...] [--all-scenes] [--zip]
"""

import argparse
import json
import os
import shutil
import sys
from pathlib import Path

PROJECT_FILE = "ignis.project.json"


def strings(value):
    if isinstance(value, str):
        yield value
    elif isinstance(value, dict):
        for item in value.values():
            yield from strings(item)
    elif isinstance(value, list):
        for item in value:
            yield from strings(item)


def inside(root, text):
    """The project path `text` names, if it is one."""
    if not text or len(text) > 512 or "\n" in text or text.startswith(("http:", "https:")):
        return None
    try:
        path = (root / text).resolve()
    except (OSError, ValueError):
        return None
    if path == root or not path.exists():
        return None
    return path


def reach(root, scenes):
    kept, queue = set(), [root / s for s in scenes]
    while queue:
        path = queue.pop().resolve()
        if path in kept or not path.exists():
            continue
        kept.add(path)
        name = path.name
        if name.endswith(".scene.json"):
            queue.append(path.with_name(name[: -len(".scene.json")] + ".runtime.json"))
        for sibling in path.parent.iterdir():
            if sibling.name.startswith(name + ".") and sibling != path:
                queue.append(sibling)
        if path.is_dir():
            files = (p for p in path.rglob("*") if p.is_file())
        else:
            files = [path]
        for file in files:
            if file.suffix != ".json":
                continue
            try:
                data = json.loads(file.read_text(encoding="utf-8"))
            except (OSError, ValueError, UnicodeDecodeError):
                continue
            for text in strings(data):
                # Project-relative first, then relative to the file itself.
                found = inside(root, text) or inside(file.parent, text)
                if found and root in found.parents:
                    queue.append(found)
    # A kept folder holds its files: drop entries already under one.
    folders = {p for p in kept if p.is_dir()}
    return sorted(p for p in kept if not any(f in p.parents for f in folders))


def copy(root, out, kept):
    total = 0
    for path in kept:
        target = out / path.relative_to(root)
        target.parent.mkdir(parents=True, exist_ok=True)
        if path.is_dir():
            shutil.copytree(path, target, dirs_exist_ok=True)
            total += sum(p.stat().st_size for p in target.rglob("*") if p.is_file())
        else:
            shutil.copy2(path, target)
            total += path.stat().st_size
    return total


LAUNCHERS = {
    "Play.bat": '@echo off\r\ncd /d "%~dp0"\r\nignis.exe --project project --play\r\nif errorlevel 1 pause\r\n',
    "play.command": '#!/bin/sh\ncd "$(dirname "$0")" && exec ./ignis --project project --play\n',
    "play.sh": '#!/bin/sh\ncd "$(dirname "$0")" && exec ./ignis --project project --play\n',
}


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("project", type=Path)
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--exe", type=Path, action="append", default=[], help="engine executable(s) to place beside the project")
    parser.add_argument("--all-scenes", action="store_true", help="keep every scene the project lists, not only its entry")
    parser.add_argument("--zip", action="store_true", help="also write <out>.zip")
    args = parser.parse_args()

    root = args.project.resolve()
    manifest = json.loads((root / PROJECT_FILE).read_text(encoding="utf-8"))
    if manifest.get("version") != 1:
        sys.exit(f"Unsupported {PROJECT_FILE} version {manifest.get('version')}")
    entry = manifest["entry_scene"]
    scenes = list(manifest.get("scenes", [])) if args.all_scenes else [entry]
    if entry not in scenes:
        scenes.insert(0, entry)

    out = args.out.resolve()
    if out.exists() and any(out.iterdir()):
        sys.exit(f"{out} is not empty")
    project = out / "project"
    kept = [p for p in reach(root, scenes) if p.name != PROJECT_FILE]
    size = copy(root, project, kept)
    manifest["scenes"] = scenes
    (project / PROJECT_FILE).write_text(json.dumps(manifest, indent=1, ensure_ascii=False), encoding="utf-8")

    for exe in args.exe:
        shutil.copy2(exe, out / exe.name)
    for name, text in LAUNCHERS.items():
        path = out / name
        path.write_bytes(text.encode())
        path.chmod(0o755)

    for path in kept:
        print(path.relative_to(root))
    print(f"{len(kept)} entries, {size / 2**20:.0f} MiB of project data in {out}")
    if args.zip:
        archive = shutil.make_archive(str(out), "zip", out.parent, out.name)
        print(f"wrote {archive} ({os.path.getsize(archive) / 2**20:.0f} MiB)")


if __name__ == "__main__":
    main()
