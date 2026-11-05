#!/usr/bin/env python3
"""Open a wind scene using the single installed Ignis application."""
import argparse
import subprocess
import sys
from pathlib import Path
from verify_lab import ROOT


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--scene', default='examples/wind-vortex.scene.json')
    args = parser.parse_args()
    binary = ROOT / 'target/release/ignis'
    if not binary.is_file() or not (ROOT / args.scene).is_file():
        raise RuntimeError('Build the current executable and generate the wind scene first')
    options = ['--root', str(ROOT), '--scene', args.scene, '--window', '--continuous']
    if sys.platform != 'darwin':
        subprocess.Popen([str(binary), *options], start_new_session=True)
        return
    from package_macos import install
    app = install(ROOT)
    subprocess.run(['open', '-n', str(app), '--args', *options], check=True)


if __name__ == '__main__':
    main()
