#!/usr/bin/env python3
"""Open the native catalog-birch LOD authoring view; preserve other windows.

Use Exibir > LOD compilado to switch automatic selection or inspect each tier.
This is a scene launcher, not a validation suite or performance benchmark.
"""
import argparse
import json
import os
from pathlib import Path
from verify_lab import Client, ROOT


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--binary', type=Path, default=ROOT/'target/release/ignis')
    parser.add_argument('--distance', type=float, help='Camera distance from the tree centre in metres')
    parser.add_argument('--preview', type=int, choices=[0, 1, 2], help='Explicit authoring preview; omitted uses automatic LOD')
    args = parser.parse_args()
    out = ROOT/'artifacts/horizon-birch-lods'
    scene = 'artifacts/genshin-birch/birch_0.scene.json'
    package = 'artifacts/horizon-birch-lods/birch.ignis-lod'
    if not (ROOT/package).is_file():
        parser.error('Compile the birch .ignis-lod package through CompileMeshLods first')
    keys = [k for k in os.environ if k.startswith('IGNIS_HORIZON_')]
    removed = {k: os.environ.pop(k) for k in keys}
    try:
        c = Client(args.binary.resolve(), detached=True, log_path=out/'window.log',
                   startup_args=('--editor', '--scene', scene, '--continuous'))
    finally:
        os.environ.update(removed)
    try:
        c.request('initialize', dict(protocolVersion='2025-11-25', capabilities={}, clientInfo=dict(name='horizon-birch-viewer', version='1')))
        c.request('notifications/initialized', notification=True)
        c.call('load_mesh_lods', path=package)
        c.call('set_mesh_lod_settings', settings=dict(enabled=True, error_px=.25, color_error=.002))
        if args.distance is not None:
            distance = args.distance
            if distance <= 0:
                parser.error('--distance must be positive')
            c.call('set_camera', camera=dict(position=[.144445+.0793*distance, 4.17674+.119*distance, -.2808746+.9897*distance],target=[.144445,4.17674,-.2808746],fov_degrees=36.))
        if args.preview is not None:
            c.call('preview_mesh_lod', level=args.preview)
        result = dict(pid=c.process.pid, scene=scene, package=package, preview_level=args.preview,
                      controls='Exibir > LOD compilado: Automático / Prévia1 / Prévia2 / Prévia3; checkbox disables LOD',
                      inspection=c.call('inspect_mesh_lods'))
        (out/'window.json').write_text(json.dumps(result, indent=2))
        print(json.dumps(dict(pid=c.process.pid, scene=scene, controls=result['controls'])))
    except BaseException:
        c.close()
        raise
    else:
        c.process.stdin.close()
        c.process.stdout.close()
        c.log.close()


if __name__ == '__main__':
    main()
