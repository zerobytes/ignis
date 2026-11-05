#!/usr/bin/env python3
"""Open the 20 km birch world with native Horizon LODs and inspection flight."""
import argparse
import json
import os
from pathlib import Path
import subprocess
import time

from open_world_walk import native_entry
from verify_lab import Client, ROOT

OUT = ROOT / 'artifacts/horizon-birch-world'
SCENE = 'artifacts/horizon-birch-world/world.scene.json'


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--binary', type=Path)
    args = parser.parse_args()
    saved = json.loads((OUT / 'population.json').read_text())
    scene = ROOT / SCENE
    if not scene.is_file():
        parser.error('Build the world with scripts/build_horizon_birch_world.py first')
    launch_path = OUT / 'window.json'
    if launch_path.exists():
        previous = json.loads(launch_path.read_text())
        command = subprocess.run(['ps', '-p', str(previous['pid']), '-o', 'command='],
                                 capture_output=True, text=True).stdout
        if '--scene ' + SCENE in command:
            print(json.dumps(dict(pid=previous['pid'], already_open=True, scene=SCENE)))
            return
    # Other research packets must not leak into this scene through the shell.
    removed = {key: os.environ.pop(key) for key in list(os.environ)
               if key.startswith('IGNIS_HORIZON_')}
    try:
        c = Client(args.binary or native_entry(), window=True, detached=True,
                   log_path=OUT / 'window.log',
                   startup_args=('--scene', SCENE, '--mesh-lods', saved['recipe']['tree_lods'],
                                 '--continuous', '--first-person', 'player'))
    finally:
        os.environ.update(removed)
    try:
        c.request('initialize', dict(protocolVersion='2025-11-25', capabilities={},
                                    clientInfo=dict(name='horizon-birch-world', version='1')))
        c.request('notifications/initialized', notification=True)
        c.call('set_viewport_performance', settings=dict(enabled=False, vsync=False))
        c.call('pause')
        c.call('load_mesh_lods', path=saved['recipe']['tree_lods'])
        c.call('set_mesh_lod_settings', settings=dict(enabled=True, error_px=.25, color_error=.002))
        c.call('set_player_view', view=saved['view'])
        c.call('set_inspection_flight', config=saved['flight'])
        c.call('play')
        c.call('set_viewport_performance', settings=dict(enabled=True, vsync=False))
        # A live presentation reading, not an automated comparison or benchmark.
        time.sleep(1)
        presentation = c.call('inspect_viewport_performance')
        capture = c.call('capture', path='artifacts/horizon-birch-world/panorama.png', width=1400, height=900)
        (OUT / 'panorama.json').write_text(json.dumps(capture, indent=2) + '\n')
        result = dict(pid=c.process.pid, scene=SCENE, trees=saved['trees'],
            extent_meters=saved['extent_meters'], view=saved['view'], flight=saved['flight'],
            presentation=presentation,
            controls='Click+mouse; WASD; Space up; C down; Shift fast; Ctrl slow; V flight/walk; F3 FPS; Esc release')
        launch_path.write_text(json.dumps(result, indent=2) + '\n')
        print(json.dumps(result))
    except BaseException:
        c.close()
        raise
    else:
        c.process.stdin.close()
        c.process.stdout.close()
        c.log.close()


if __name__ == '__main__':
    main()
