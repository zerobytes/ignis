#!/usr/bin/env python3
"""Author a small native seasonal garden and its four seasonal views over MCP."""
from pathlib import Path
import json
import select
import time
from verify_lab import Client, ROOT


def main():
    output = ROOT / 'artifacts/botany-seasons'
    output.mkdir(parents=True, exist_ok=True)
    client = Client(ROOT / 'target/release/ignis', log_path=output / 'runtime.log')
    try:
        client.request('initialize', {'protocolVersion': '2025-11-25', 'capabilities': {},
                       'clientInfo': {'name': 'seasonal-garden-author', 'version': '1'}})
        client.request('notifications/initialized', notification=True)
        client.call('generate', recipe={'width': 24, 'depth': 24, 'seed': 239, 'obstacles': 0})
        scene = client.call('inspect')['scene']
        client.call('edit_scene', edits=[{'op': 'remove', 'id': e['id']} for e in scene['entities']])
        ground = {'id': 'season_ground', 'geometry': {
            'positions': [[-20, -.03, -20], [20, -.03, -20], [-20, -.03, 20], [20, -.03, 20]],
            'triangles': [[0, 2, 1], [1, 2, 3]]}}
        client.call('edit_scene', edits=[{'op': 'mesh', 'edit': {'kind': 'put_asset', 'asset': ground}},
            {'op': 'mesh', 'edit': {'kind': 'put_instance', 'instance': {
                'id': 'season_ground', 'asset': 'season_ground', 'position': [0, 0, 0],
                'rotation': [0, 0, 0, 1], 'scale': 1, 'color': [.12, .15, .055]}}}])
        client.call('set_light', light={'direction': [.45, -.8, -.4], 'ambient': .25,
            'direct_intensity': 1.4, 'environment': {'sky': [.5, .65, .8], 'horizon': [.6, .6, .45],
            'ground': [.12, .15, .06], 'axis': [0, 1, 0], 'intensity': .5},
            'shadow': {'center': [0, 2, 0], 'extent': 12, 'resolution': 2048, 'bias': .0005}})
        client.call('set_camera', camera={'position': [8, 5.2, 11], 'target': [0, 1.6, 0], 'fov_degrees': 43})
        def seasons(action):
            result = client.call('botany', operation={'kind': 'seasons', 'action': action})
            print(result, flush=True)
            return result
        seasons({'kind': 'set_calendar', 'calendar': {'day': 60, 'wind_m_s': [.3, 0, .1]}})
        for name, preset in [('platano', 'deciduous'), ('pine', 'evergreen'), ('ornamental', 'continuous_flower')]:
            prefix = 'season_' + name
            client.call('botany', operation={'kind': 'load', 'path': f'assets/botany/seasons/{prefix}.ignis-botany', 'publish': True})
            seasons({'kind': 'set_preset', 'prefix': prefix, 'preset': preset})
        client.call('botany', operation={'kind': 'open', 'open': True, 'prefix': 'season_platano'})
        client.call('save_scene', path='artifacts/botany-seasons/garden.scene.json')
        def capture(path):
            # Cold Metal compilation can exceed the ordinary command deadline.
            client.serial += 1
            payload = {'jsonrpc': '2.0', 'id': client.serial, 'method': 'tools/call',
                'params': {'name': 'engine_command', 'arguments': {'command': {
                    'op': 'capture', 'path': path, 'width': 1400, 'height': 900}}}}
            client.process.stdin.write(json.dumps(payload).encode() + b'\n')
            client.process.stdin.flush()
            start = time.monotonic()
            while not select.select([client.process.stdout], [], [], 30)[0]:
                print('Waiting for native render compilation...', flush=True)
                if time.monotonic() - start > 600:
                    client.transport_failed = True
                    raise RuntimeError('Native capture exceeded ten minutes')
            response = json.loads(client.process.stdout.readline())
            if 'error' in response or response.get('result', {}).get('isError'):
                raise RuntimeError(response)
            print('Rendered ' + path, flush=True)
        for name, day in [('spring', 60), ('summer', 140), ('autumn', 240), ('winter', 300), ('next-spring', 425)]:
            seasons({'kind': 'advance', 'day': day})
            capture(f'artifacts/botany-seasons/{name}.png')
            if name == 'autumn':
                client.call('save_scene', path='artifacts/botany-seasons/autumn.scene.json')
        client.call('load_scene', path='artifacts/botany-seasons/garden.scene.json')
        seasons({'kind': 'shed', 'prefix': 'season_pine', 'fraction': .25})
        client.call('save_scene', path='artifacts/botany-seasons/falling.scene.json')
        capture('artifacts/botany-seasons/falling.png')
        seasons({'kind': 'inspect'})
    finally:
        client.close()


if __name__ == '__main__':
    main()
