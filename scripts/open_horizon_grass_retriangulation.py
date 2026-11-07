#!/usr/bin/env python3
"""Open Mundo with the experimental grass retriangulation for human inspection."""
import argparse
import json
import os
from pathlib import Path
import subprocess

from verify_lab import Client, ROOT


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--source', action='store_true',
                        help='Use the previous recipe-derived templates instead')
    parser.add_argument('--coarse', action='store_true',
                        help='Use sampled support triangles for distant levels')
    parser.add_argument('--shared-template', action='store_true',
                        help='Reuse one index template across planting instances')
    args = parser.parse_args()
    if args.source and args.coarse:
        parser.error('--source and --coarse are mutually exclusive')
    project = ROOT / 'games/land-of-survivors'
    out = ROOT / 'artifacts/horizon-visibility'
    out.mkdir(parents=True, exist_ok=True)
    stamp = out / 'live-window.json'
    if stamp.exists():
        previous = json.loads(stamp.read_text())
        process = subprocess.run(['ps', '-p', str(previous['pid']), '-o', 'command='],
                                 capture_output=True, text=True)
        if process.returncode == 0 and '--planet-runtime games/land-of-survivors/world/mundo.runtime.json' in process.stdout:
            print(json.dumps({'already_running': True, **previous}))
            return
    binary = Path('/Applications/Ignis.app/Contents/MacOS/ignis')
    if not binary.exists():
        parser.error('Install the single Ignis app with scripts/package_macos.py first')
    for key in list(os.environ):
        if key.startswith('IGNIS_HORIZON_'):
            os.environ.pop(key)
    os.environ['IGNIS_HORIZON_GRASS_RETRIANGULATE'] = '0' if args.source else '1'
    os.environ['IGNIS_HORIZON_GRASS_COARSE'] = '1' if args.coarse else '0'
    os.environ['IGNIS_HORIZON_FIELD_SHARED'] = '1' if args.shared_template else '0'
    manifest = json.loads((project / 'world/mundo.grass-sources.json').read_text())
    sources = []
    for part in manifest['components']:
        path = (project / part['path']).resolve()
        if not path.is_relative_to(project.resolve()):
            parser.error('Botanical source must belong to the game project')
        sources.append({'role': part['role'], 'recipe': json.loads(path.read_text())})
    c = Client(binary, window=True, detached=True, log_path=out / 'live-window.log',
               startup_args=('--scene', 'games/land-of-survivors/scenes/Mundo.scene.json',
                             '--continuous', '--planet-runtime',
                             'games/land-of-survivors/world/mundo.runtime.json',
                             '--first-person', 'player'))
    try:
        c.request('initialize', {'protocolVersion': '2025-11-25', 'capabilities': {},
                                'clientInfo': {'name': 'horizon-grass-viewer', 'version': '1'}})
        c.request('notifications/initialized', notification=True)
        c.call('pause')
        c.call('set_planet_grass', config=json.loads((project / 'world/mundo.grass.json').read_text()),
               sources=sources)
        c.call('set_viewport_performance', settings={'enabled': True, 'vsync': False})
        c.call('play')
        result = {'pid': c.process.pid, 'retriangulation': not args.source,
                  'coarse': args.coarse,
                  'shared_template_requested': args.shared_template,
                  'controls': 'Click to look; WASD walk; Shift run; P pause; F3 FPS; Esc release'}
        stamp.write_text(json.dumps(result, indent=2) + '\n')
        print(json.dumps(result))
    except BaseException:
        c.close()
        raise
    else:
        # Native window owns its lifetime after MCP EOF. No binary/app copy.
        c.process.stdin.close()
        c.process.stdout.close()
        c.log.close()


if __name__ == '__main__':
    main()
