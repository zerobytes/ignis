#!/usr/bin/env python3
"""Long hair in the world wind: the groom opts in with `wind_response`.

Publishes the female base, binds a minimal standing creature to it, grows
long hair and checks over MCP that
- with `wind_response` > 0 the mean strand tip moves downwind under a gale;
- with `wind_response` 0 the tips are exactly where they are without wind;
- the scene (recipe with the response, scene 154) saves and reloads.

Usage: python3 scripts/demo_wind_hair.py [--binary target/release/ignis]
Writes artifacts/wind/hair/{verification.json,*.png} and
artifacts/wind/hair/hair.scene.json (body meshes are large: not an example).
"""
import argparse
import json
from pathlib import Path
from verify_lab import Client, ROOT

OUT = ROOT / 'artifacts/wind/hair'
FRAMES = 90
HAIR = {
    'zones': [{'bones': ['head'], 'min_weight': 0.5, 'feather': 0.012,
               'planes': [{'bone': 'head', 'offset': [0, 0.03, 0], 'normal': [0, 1, 0.9]}]}],
    'cap': True, 'part': {'bone': 'head', 'offset': [0, 0.03, -0.15]},
    'density': 8, 'max_strands': 6000, 'length': 0.4, 'length_variation': 0.2,
    'lift': 0.1, 'comb': [0, -0.4, 0.3], 'gravity': 9, 'width': 0.002,
    'segments': 10, 'clearance': 0.006, 'seed': 3,
    'hair': {'melanin': 0.4, 'pheomelanin': 0.5},
}


def close(a, b, tolerance=1e-4):
    return max(abs(x - y) for x, y in zip(a, b)) <= tolerance


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('--binary', type=Path, default=ROOT / 'target/release/ignis')
    args = parser.parse_args()
    OUT.mkdir(parents=True, exist_ok=True)
    c = Client(args.binary, log_path=OUT / 'runtime.log')
    call = c.call
    report = {'checks': []}

    def creature(**operation):
        return call('creature', operation=operation)

    def wind(**operation):
        return call('wind', operation=operation)

    def groom(response):
        creature(kind='groom', body='female_body', asset='hair',
                 groom={**HAIR, 'wind_response': response})

    def settle(name):
        """Draw FRAMES frames; the swing settles, then the mean tip."""
        last = None
        for _ in range(FRAMES):
            last = creature(kind='report', entity='hero')
        call('capture', path=f'artifacts/wind/hair/{name}.png', width=900, height=900)
        hair = last['hair']
        assert hair, last
        return hair[0]['mean_tip'], last.get('hair_wind_samples', 0)

    try:
        c.request('initialize', {'protocolVersion': '2025-11-25', 'capabilities': {},
                                 'clientInfo': {'name': 'wind-hair', 'version': '1'}})
        c.request('notifications/initialized', notification=True)
        call('generate', recipe={'width': 8, 'depth': 8, 'seed': 7, 'obstacles': 0})
        call('set_light', light={'direction': [.6, -.8, .7], 'ambient': .3, 'direct_intensity': 1})
        # Character sources are generated (scripts/character/*_source.py);
        # copy one into artifacts/wind/hair first.
        call('publish_character', path='artifacts/wind/hair/human-soft.ignis-character',
             configuration=json.loads((OUT / 'human-default.json').read_text()),
             placement={'prefix': 'female', 'position': [0, -50, 0], 'rotation': [0, 0, 0, 1], 'scale': 1})
        rig = creature(kind='rig_summary', asset='female_body')
        names = [b['name'] for b in call('inspect_mesh', asset='female_body')['asset']['rig']['bones']]
        report['bones'] = len(names)
        bones = call('inspect_mesh', asset='female_body')['asset']['rig']['bones']
        rest = {'id': 'idle', 'duration_ticks': 60, 'tracks': [
            {'bone': 0, 'keys': [{'tick': 0, 'translation': bones[0]['translation'],
                                  'rotation': bones[0]['rotation']}]}]}
        call('edit_mesh', edit={'kind': 'put_clip', 'asset': 'female_body', 'clip': rest})
        spine = [n for n in ('spine05', 'spine04', 'spine03', 'spine02', 'spine01') if n in names]
        groom(0.)
        creature(kind='put', document={
            'version': 1, 'id': 'human', 'asset': 'female_body', 'reference_height': 1.7,
            'parts': [
                {'id': 'pelvis', 'kind': 'pelvis', 'bones': [names[0]]},
                {'id': 'spine', 'kind': 'spine', 'parent': 'pelvis', 'bones': spine},
                {'id': 'neck', 'kind': 'neck', 'parent': 'spine', 'bones': ['neck01']},
                {'id': 'head', 'kind': 'head', 'parent': 'neck', 'bones': ['head']},
            ],
            'gaits': [{'name': 'idle', 'clip': 'idle', 'speed': 0}],
            'attachments': [{'asset': 'hair', 'bone': 'head'}]})
        entities = call('inspect')['scene']['entities']
        player = next(e for e in entities if e.get('kind') == 'player' or e['id'] == 'player')
        for e in entities:
            e['visible'] = False
        hero = {**player, 'id': 'hero', 'creature': 'human', 'visible': True}
        call('edit_scene', edits=[{'op': 'upsert', 'entity': e} for e in entities]
             + [{'op': 'upsert', 'entity': hero}])
        call('set_camera', camera={'position': [0, 1.6, -2.2], 'target': [0, 1.45, 0], 'fov_degrees': 40})
        report['rig'] = {k: rig[k] for k in rig if k != 'bones'} if isinstance(rig, dict) else None

        calm, _ = settle('calm')
        wind(op='preset', preset='gale', heading_degrees=0.)
        ignored, samples_off = settle('gale-response-0')
        assert close(ignored, calm), (ignored, calm)
        report['checks'].append('wind_response 0: tips identical with and without a gale')

        groom(30.)
        assert creature(kind='inspect') is not None
        blown, samples_on = settle('gale-response-30')
        wind(op='preset', preset='calm')
        still, _ = settle('calm-response-30')
        drift = [a - b for a, b in zip(blown, still)]
        report['tip_drift_m'] = drift
        report['hair_wind_samples'] = samples_on - samples_off
        assert drift[0] > 0.02, drift
        assert samples_on > samples_off
        report['checks'].append('wind_response 30: mean tip moves downwind (+X) under a gale')

        wind(op='preset', preset='breeze', heading_degrees=0.)
        breeze, _ = settle('breeze-response-30')
        report['breeze_drift_m'] = [a - b for a, b in zip(breeze, still)]

        call('save_scene', path='artifacts/wind/hair/hair.scene.json')
        saved = json.loads((OUT / 'hair.scene.json').read_text())
        assert saved['version'] >= 154 and saved['grooms'][0]['groom']['wind_response'] == 30
        call('load_scene', path='artifacts/wind/hair/hair.scene.json')
        again, _ = settle('reloaded')
        assert close(again, breeze, 1e-3), (again, breeze)
        report['checks'].append('recipe keeps the response (scene 154); reload swings the same')
    finally:
        c.close()
    (OUT / 'verification.json').write_text(json.dumps(report, indent=2) + '\n')
    print(json.dumps(report, indent=2))


if __name__ == '__main__':
    main()
