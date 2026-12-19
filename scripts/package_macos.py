#!/usr/bin/env python3
"""Install one local Ignis.app linked to this checkout's current release build."""
import argparse
import json
import os
from pathlib import Path
import plistlib
import shlex
import shutil
import subprocess
import sys


APP = Path('/Applications/Ignis.app')
IDENTIFIER = 'dev.ignisengine.editor'
LSREGISTER = Path('/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister')


def install(root=None):
    root = Path(root or Path(__file__).resolve().parents[1]).resolve()
    binary = root / 'target/release/ignis'
    if sys.platform != 'darwin':
        raise RuntimeError('The application bundle installer requires macOS')
    if not binary.is_file():
        raise RuntimeError('Run cargo build --locked --release --bin ignis first')
    metadata = json.loads(subprocess.check_output(
        ['cargo', 'metadata', '--locked', '--no-deps', '--format-version', '1'], cwd=root
    ))
    version = next(p['version'] for p in metadata['packages'] if p['name'] == 'ignis-engine')
    contents = APP / 'Contents'
    macos = contents / 'MacOS'
    info = contents / 'Info.plist'
    if APP.exists() or APP.is_symlink():
        if APP.is_symlink() or not info.is_file():
            raise RuntimeError(f'Refusing to replace an unrecognized app: {APP}')
        metadata = plistlib.loads(info.read_bytes())
        if metadata.get('CFBundleIdentifier') != IDENTIFIER:
            raise RuntimeError(f'Another application already occupies {APP}')
        if metadata.get('IgnisSourceRoot') != str(root):
            raise RuntimeError(f'{APP} belongs to another checkout; inspect it before replacing it')
    macos.mkdir(parents=True, exist_ok=True)
    temporary = macos / '.ignis-link'
    temporary.unlink(missing_ok=True)
    # Always use a symbolic link: Cargo replaces the executable's inode on a
    # successful build, so a hard link would silently retain the previous build.
    temporary.symlink_to(binary)
    os.replace(temporary, macos / 'ignis')
    game = root / 'target/release/examples/land_of_survivors_app'
    if game.is_file():
        temporary = macos / '.game-link'
        temporary.unlink(missing_ok=True)
        temporary.symlink_to(game)
        os.replace(temporary, macos / 'land-of-survivors')
    temporary = macos / '.launch'
    temporary.write_text(
        '#!/bin/sh\n'
        'if [ "$1" = "--game" ]; then\n'
        '  shift\n'
        '  exec "$(dirname "$0")/land-of-survivors" "$@"\n'
        'fi\n'
        'if [ "$#" -eq 0 ]; then set -- --editor; fi\n'
        'exec "$(dirname "$0")/ignis" --root '
        + shlex.quote(str(root)) + ' "$@"\n', encoding='utf-8'
    )
    temporary.chmod(0o755)
    os.replace(temporary, macos / 'launch')
    temporary = contents / '.Info.plist'
    with temporary.open('wb') as file:
        plistlib.dump({
            'CFBundleIdentifier': IDENTIFIER,
            'CFBundleName': 'Ignis',
            'CFBundleDisplayName': 'Ignis',
            'CFBundleExecutable': 'launch',
            'CFBundlePackageType': 'APPL',
            'CFBundleShortVersionString': version,
            'CFBundleVersion': version,
            'NSHighResolutionCapable': True,
            'IgnisSourceRoot': str(root),
            'IgnisBuildPath': str(binary),
        }, file)
    os.replace(temporary, info)
    if LSREGISTER.is_file():
        subprocess.run([str(LSREGISTER), '-f', str(APP)], check=True)
    return APP


def remove_legacy_apps(root):
    """Remove only recognized launchers for this checkout, never user projects."""
    root = Path(root).resolve()
    binary = root / 'target/release/ignis'
    running = subprocess.run(['ps', '-axo', 'command='], capture_output=True,
                             text=True, check=True).stdout.splitlines()
    identities = {
        'Ignis Editor': ('dev.ignisengine.editor', 'ignis'),
        'Ignis Play': ('dev.ignisengine.play', 'ignis'),
        'Ignis Wind': ('dev.ignisengine.wind', 'ignis-wind'),
        'Ignis': ('dev.ignisengine.laboratory', 'ignis'),
    }
    for directory in (Path.home() / 'Applications', Path('/Applications'), root / 'artifacts'):
        for name, (identifier, executable) in identities.items():
            app = directory / f'{name}.app'
            if app == APP or not app.exists() or app.is_symlink():
                continue
            info = app / 'Contents/Info.plist'
            entry = app / 'Contents/MacOS' / executable
            if not info.is_file():
                continue
            metadata = plistlib.loads(info.read_bytes())
            if metadata.get('CFBundleIdentifier') != identifier or not entry.is_symlink() or entry.resolve() != binary:
                print(f'Preserved unrecognized or independent app: {app}')
                continue
            if any(str(app) + '/' in command for command in running):
                print(f'Preserved running app; close it and reinstall: {app}')
                continue
            # Old local bundles contain launchers and metadata only. Preserve
            # anything unexpected rather than deleting an imported project.
            allowed = {'Contents/Info.plist', f'Contents/MacOS/{executable}',
                       'Contents/MacOS/launch', 'Contents/MacOS/laboratory'}
            if any(str(path.relative_to(app)) not in allowed
                   for path in app.rglob('*') if not path.is_dir()):
                print(f'Preserved app with additional contents: {app}')
                continue
            if LSREGISTER.is_file():
                subprocess.run([str(LSREGISTER), '-u', str(app)], check=True)
            shutil.rmtree(app)
            print(f'Removed obsolete launcher: {app}')


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--editor", action="store_true", help="Compatibility flag; editor is already the default")
    parser.add_argument("--install", action="store_true", help="Compatibility flag; always installs /Applications/Ignis.app")
    parser.parse_args()
    root = Path(__file__).resolve().parents[1]
    app = install(root)
    remove_legacy_apps(root)
    print(app)


if __name__ == "__main__":
    main()
