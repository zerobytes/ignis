#!/usr/bin/env python3
"""Two smoke plumes in one breeze: one opts into the world wind, one does not.

Builds `examples/wind-smoke.scene.json` over MCP and checks that
- the `wind` module carries its plume downwind while the other plume ignores
  the same world wind (each consumer opts in);
- calming the world wind brings the opted-in plume back over its source;
- previews are pure functions of the tick (same-time and seek-return PNGs).

Usage: python3 scripts/demo_wind_smoke.py [--binary target/release/ignis]
Then: target/release/ignis --root . --scene examples/wind-smoke.scene.json --continuous
"""
import argparse
import json
from pathlib import Path
from verify_lab import Client, ROOT

OUT = ROOT / 'artifacts/wind/smoke'
BREEZE = {
    'mean': [2.6, 0., 0.6],
    'gusts': [{'amplitude': [1.2, 0., 0.3], 'period_seconds': 6., 'phase_radians': 0.}],
    'turbulence': {'seed': 7, 'modes': 8, 'rms_speed': 0.6, 'min_wavelength': 3.,
                   'max_wavelength': 18., 'advection': [2.6, 0., 0.6]},
}


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('--binary', type=Path, default=ROOT / 'target/release/ignis')
    args = parser.parse_args()
    OUT.mkdir(parents=True, exist_ok=True)
    c = Client(args.binary, log_path=OUT / 'runtime.log')
    report = {'checks': []}

    def op(kind, **kw):
        return c.call('particles', operation={'kind': kind, **kw})

    def wind(field):
        document = c.call('wind', operation={'op': 'inspect'})['document']
        document['field'] = field
        return c.call('wind', operation={'op': 'replace', 'document': document})

    def capture(name):
        c.call('capture', path=f'artifacts/wind/smoke/{name}.png', width=1280, height=800)
        return (OUT / f'{name}.png').read_bytes()

    try:
        c.request('initialize', {'protocolVersion': '2025-11-25', 'capabilities': {},
                                 'clientInfo': {'name': 'wind-smoke', 'version': '1'}})
        c.request('notifications/initialized', notification=True)
        c.call('generate', recipe={'seed': 7, 'width': 24, 'depth': 20, 'obstacles': 0})
        entities = c.call('inspect')['scene']['entities']
        for e in entities:
            e['visible'] = False
        c.call('edit_scene', edits=[{'op': 'upsert', 'entity': e} for e in entities])
        c.call('set_camera', camera={'position': [2, 4, 16], 'target': [2, 3, 0], 'fov_degrees': 50})
        c.call('set_light', light={'direction': [-0.4, -1, -0.25], 'ambient': 0.3, 'direct_intensity': 0.7})
        c.call('edit_mesh', edit={'kind': 'put_asset', 'asset': {
            'id': 'floor', 'shading': 'flat', 'material': {}, 'geometry': {
                'positions': [[-12, 0, -6], [12, 0, -6], [12, 0, 6], [-12, 0, 6]],
                'triangles': [[0, 2, 1], [0, 3, 2]]}}})
        c.call('edit_mesh', edit={'kind': 'put_instance', 'instance': {
            'id': 'floor', 'asset': 'floor', 'position': [0, -0.05, 0], 'rotation': [0, 0, 0, 1],
            'scale': 1, 'color': [0.08, 0.1, 0.14]}})
        op('preset', preset='smoke', id='smoke_wind')
        op('preset', preset='smoke', id='smoke_still')
        document = op('inspect')['document']
        for source in document['sources']:
            source['version'] = 2
            if source['id'] == 'smoke_wind':
                source['emitters'][0]['modules'].append({'kind': 'wind', 'response': 0.9, 'steps': 4})
        document['instances'][0]['position'] = {'cell': ['-1', '0', '0'], 'offset': [1021., 0., 0.]}
        document['instances'][1]['position']['offset'] = [3., 0., 0.]
        op('replace', document=document)
        wind(BREEZE)
        c.call('save_scene', path='examples/wind-smoke.scene.json')

        tick = 240
        op('preview', tick=tick)
        windy = op('inspect')['presentation']
        capture('breeze')
        wind({})
        op('preview', tick=tick)
        calm = op('inspect')['presentation']
        capture('calm')
        (moved, still) = windy['slot_centroids']
        (rest, still_calm) = calm['slot_centroids']
        drift = [a - b for a, b in zip(moved, rest)]
        report['opted_in_drift_m'] = drift
        report['wind_samples'] = windy['stats']['wind_samples']
        assert drift[0] > 1.0, drift
        assert windy['stats']['wind_samples'] > 0 and calm['stats']['wind_samples'] == 0
        report['checks'].append('wind module carries its plume downwind; calm wind leaves it over the source')
        assert still == still_calm, (still, still_calm)
        report['checks'].append('plume without the module ignores the world wind')

        c.call('load_scene', path='examples/wind-smoke.scene.json')
        op('preview', tick=tick)
        a = capture('warm')
        assert capture('same-time') == a
        for t in (3000, 0, tick):
            op('preview', tick=t)
        assert capture('seek-return') == a
        report['checks'].append('saved scene reloads; same-time and seek-return captures are exact')
        op('preview', tick=None)
    finally:
        c.close()
    (OUT / 'verification.json').write_text(json.dumps(report, indent=2) + '\n')
    print(json.dumps(report, indent=2))


if __name__ == '__main__':
    main()
