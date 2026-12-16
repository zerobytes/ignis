#!/usr/bin/env python3
"""A leaf blower bends a botanical session's plant.

The botanical XPBD session (opted into scene wind) samples the simulation's
live field before every step, so a gameplay emitter started, moved or stopped
while the session runs reaches the plant.

Checks that
- in calm air the plant stays at rest;
- a jet emitter aimed at it bends it and pushes it along the jet, both by
  explicit session steps and while the session plays on the engine clock;
- after a stop the blower no longer pushes the plant;
- a session without the opt-in ignores the blower.

Usage: python3 scripts/demo_wind_botany.py [--binary target/release/ignis]
Writes artifacts/wind/botany/*.png and verification.json.
"""
import argparse
import json
import math
from pathlib import Path

from botany_exemplars import Builder
from verify_lab import Client, ROOT

OUT = ROOT / 'artifacts/wind/botany'


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('--binary', default=str(ROOT / 'target/release/ignis'))
    args = parser.parse_args()
    OUT.mkdir(parents=True, exist_ok=True)
    c = Client(Path(args.binary), log_path=OUT / 'mcp.log')
    report = {'checks': []}
    try:
        c.request('initialize', {'protocolVersion': '2025-11-25', 'capabilities': {},
                                 'clientInfo': {'name': 'demo-wind-botany', 'version': '1'}})
        c.request('notifications/initialized', notification=True)
        wind = lambda **op: c.call('wind', operation=op)
        physics = lambda action: c.call('botany', operation={'kind': 'physics', 'prefix': 'wind-plant',
                                                             'action': action})
        c.call('generate', recipe={'width': 8., 'depth': 8., 'seed': 42, 'obstacles': 0})
        wind(op='replace', document={'field': {}})
        plant = Builder('Blower fixture')
        stem = plant.axis('stem', None, 0., (0., 1., 0.), 1., .015)
        plant.leaf('blade', stem, .7, (1., .2, 0.), .3, .1, normal=(0., 0., 1.))
        path = 'artifacts/wind/botany/plant.ignis-botany'
        (ROOT / path).write_text(json.dumps(plant.recipe('wind-plant')))
        c.call('botany', operation={'kind': 'load', 'path': path, 'publish': True})
        c.call('set_camera', camera={'position': [0.5, 0.8, 1.6], 'target': [0.1, 0.6, 0.], 'fov_degrees': 50})
        blower = {'id': 'blower', 'fade_seconds': 0.2,
                  'anchor': {'kind': 'point', 'position': [-2.5, 0.7, 0.], 'direction': [1., 0., 0.]},
                  'shape': {'kind': 'jet', 'speed': 6., 'nozzle_radius': 0.25, 'spread_degrees': 10.,
                            'range': 6., 'radial_falloff': 1.5, 'axial_falloff': 0.3}}

        def session(opt_in):
            physics({'kind': 'start', 'settings': {'gravity': [0., 0., 0.], 'wind': [0., 0., 0.], 'ground': None,
                                                   'use_scene_wind': opt_in, 'self_contact': False}})
            return physics({'kind': 'step', 'ticks': 60})

        calm = session(True)
        capture = lambda name: c.call('capture', path=f'artifacts/wind/botany/{name}.png', width=960, height=640)
        capture('calm')
        wind(**{'op': 'emit', 'emitter': blower})
        blown = physics({'kind': 'step', 'ticks': 120})
        capture('blown')
        report['calm'] = {k: calm[k] for k in ('max_frame_rotation_rad', 'force_impulse')}
        report['blown'] = {k: blown[k] for k in ('max_frame_rotation_rad', 'force_impulse')}
        assert calm['max_frame_rotation_rad'] < 1e-6 and math.hypot(*calm['force_impulse']) < 1e-10, report
        assert blown['max_frame_rotation_rad'] > 0.05 and blown['force_impulse'][0] > 1e-6, report
        report['checks'].append('a blower started during the session bends the plant along its jet')

        # Playing on the engine clock picks the live field up the same way.
        physics({'kind': 'play', 'playing': True})
        c.call('step', ticks=60)
        playing = physics({'kind': 'play', 'playing': False})
        capture('playing')
        report['playing'] = {k: playing[k] for k in ('tick', 'max_frame_rotation_rad', 'force_impulse')}
        assert playing['tick'] > blown['tick'] and playing['force_impulse'][0] > blown['force_impulse'][0], report
        report['checks'].append('the playing session keeps feeling the blower on the engine clock')

        wind(op='stop', id='blower')
        c.call('step', ticks=30)
        released = physics({'kind': 'step', 'ticks': 240})
        report['released'] = {k: released[k] for k in ('max_frame_rotation_rad', 'force_impulse')}
        # Wind impulse stops accruing once the jet has faded (the plant's own
        # motion carries on under the session's material model).
        after = released['force_impulse'][0] - playing['force_impulse'][0]
        during = playing['force_impulse'][0] - blown['force_impulse'][0]
        report['released']['impulse_after_stop_vs_last_second'] = [after, during]
        assert after < 0.05 * during, report
        report['checks'].append('after a stop the blower no longer pushes the plant')

        wind(**{'op': 'emit', 'emitter': blower})
        ignored = session(False)
        report['without_opt_in'] = {k: ignored[k] for k in ('max_frame_rotation_rad', 'force_impulse')}
        assert math.hypot(*ignored['force_impulse']) < 1e-10, report
        report['checks'].append('a session without use_scene_wind ignores the blower')
        report['passed'] = True
        (OUT / 'verification.json').write_text(json.dumps(report, indent=2) + '\n')
        print(json.dumps(report, indent=2))
    finally:
        c.close()


if __name__ == '__main__':
    main()
