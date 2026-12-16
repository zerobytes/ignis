#!/usr/bin/env python3
"""Gameplay wind emitters over MCP: a leaf blower, a shock wave from a
program, a landing craft's downwash, a walker's wake and a smoke ring that
carries smoke.

Checks that
- a jet anchored to an entity clears the settled leaves of wind-leaves in
  its cone and leaves the rest in place; a stop fades it out and removes it;
- the emitter is simulation state: a checkpoint continues exactly, a
  portable save keeps it, and the replay (emit recorded) matches;
- a program `wind` effect (pulse at the delivery point) pushes leaves
  outward from where it lands;
- a downward jet that spreads on the ground (downwash) finds the floor and
  pushes the leaves under it outward along the floor;
- a wake on a walking player drags air behind it and pushes it aside, and
  stops while the player stands;
- a vortex ring is divergence-free, blows forward through its hole, travels,
  and moves an opted-in smoke plume while a plume without the wind module
  stays put.

Usage: python3 scripts/demo_wind_emitters.py [--binary target/release/ignis]
Writes artifacts/wind/emitters/*.png and verification.json.
"""
import argparse
import json
import math
from pathlib import Path
from verify_lab import Client, ROOT

OUT = ROOT / 'artifacts/wind/emitters'


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('--binary', type=Path, default=ROOT / 'target/release/ignis')
    args = parser.parse_args()
    OUT.mkdir(parents=True, exist_ok=True)
    c = Client(args.binary, log_path=OUT / 'runtime.log')
    report = {'checks': []}

    def wind(**operation):
        return c.call('wind', operation=operation)

    def bodies():
        return wind(op='inspect')['bodies']

    def capture(name):
        c.call('capture', path=f'artifacts/wind/emitters/{name}.png', width=1280, height=800)

    try:
        c.request('initialize', {'protocolVersion': '2025-11-25', 'capabilities': {},
                                 'clientInfo': {'name': 'wind-emitters', 'version': '1'}})
        c.request('notifications/initialized', notification=True)

        # ---------------------------------------------------------- blower
        c.call('load_scene', path='examples/wind-leaves.scene.json')
        document = wind(op='inspect')['document']
        document['field'] = {}
        wind(op='replace', document=document)
        c.call('edit_scene', edits=[{'op': 'upsert', 'entity': {
            'id': 'blower', 'name': 'blower', 'color': [0.9, 0.5, 0.1],
            'transform': {'position': [-6., 0.3, 0.], 'size': [0.3, 0.3, 0.3]}}}])
        c.call('set_camera', camera={'position': [0., 9., 12.], 'target': [0., 0., 0.], 'fov_degrees': 50})
        c.call('step', ticks=240)
        settled = bodies()
        capture('blower-before')
        direction = [0.99955, -0.03, 0.]
        blower = {'id': 'blower', 'fade_seconds': 0.2,
                  'anchor': {'kind': 'entity', 'entity': 'blower', 'direction': direction},
                  'shape': {'kind': 'jet', 'speed': 40., 'nozzle_radius': 0.25,
                            'spread_degrees': 6., 'range': 12.}}
        wind(op='emit', emitter=blower)
        probe = wind(op='sample', positions=[[-3., 0.21, 0.], [-3., 0.21, 2.5]],
                     time_seconds=c.call('inspect')['tick'] / 60. + 0.5)['velocity_mps']
        report['blower_probe_mps'] = probe
        assert probe[0][0] > 12. and abs(probe[1][0]) < 1e-9, probe
        c.call('step', ticks=30)
        c.call('save_checkpoint', path='artifacts/wind/emitters/blower.ignis-save')
        c.call('save_portable_save', path='artifacts/wind/emitters/blower.ignis-portable')
        live = wind(op='inspect')['emitters']
        c.call('step', ticks=150)
        blown = bodies()
        capture('blower-after')
        moved = [(a['position'], b['position']) for a, b in zip(settled, blown)]
        inside = [b[0] - a[0] for a, b in moved if a[0] < 2. and abs(a[2]) < 0.8]
        outside = [math.dist(a, b) for a, b in moved if abs(a[2]) > 2.6]
        report['blower'] = {'inside': len(inside), 'inside_mean_dx_m': sum(inside) / max(len(inside), 1),
                            'outside': len(outside), 'outside_max_m': max(outside, default=0.)}
        assert len(inside) >= 4 and sum(inside) / len(inside) > 1., report['blower']
        assert max(outside, default=0.) < 0.3, report['blower']
        report['checks'].append('entity-anchored jet blows the leaves in its cone, not the others')

        c.call('load_checkpoint', path='artifacts/wind/emitters/blower.ignis-save', mode=None)
        assert wind(op='inspect')['emitters'] == live
        c.call('step', ticks=150)
        assert bodies() == blown
        c.call('load_portable_save', path='artifacts/wind/emitters/blower.ignis-portable', mode=None)
        assert wind(op='inspect')['emitters'] == live
        report['checks'].append('checkpoint continues exactly; portable save keeps the emitter')

        c.call('load_checkpoint', path='artifacts/wind/emitters/blower.ignis-save', mode=None)
        c.call('step', ticks=150)
        stopped = wind(op='stop', id='blower')
        assert stopped['stopped'] == 1
        c.call('step', ticks=20)
        assert wind(op='inspect')['emitters'] == []
        c.call('save_replay', path='artifacts/wind/emitters/blower.replay.json')
        replay = c.call('run_replay', path='artifacts/wind/emitters/blower.replay.json')
        assert replay['matched'] and replay['wind_matched'], replay
        report['checks'].append('stop fades and removes it; replay with recorded emit/stop matches')

        # ---------------------------------------------------- program pulse
        c.call('load_scene', path='examples/wind-leaves.scene.json')
        document = wind(op='inspect')['document']
        document['field'] = {}
        wind(op='replace', document=document)
        c.call('edit_scene', edits=[{'op': 'upsert', 'entity': {
            'id': 'caster', 'name': 'caster', 'color': [0.3, 0.6, 1.],
            'transform': {'position': [0., 0.85, 7.], 'size': [0.7, 1.6, 0.7]}, 'body': 'player'}}])
        c.call('programs', operation={'op': 'replace', 'document': {'version': 23, 'programs': [{
            'id': 'shockwave', 'range': 30, 'stages': [{'id': 'blast', 'select': {'kind': 'point'}, 'effects': [{
                'kind': 'wind', 'attach': 'point', 'fade_seconds': 0.05,
                'shape': {'kind': 'pulse', 'peak_speed': 30., 'front_speed': 18., 'thickness': 1.5,
                          'reach': 14.}}]}]}],
            'grants': [{'entity': 'caster', 'programs': ['shockwave']}]}})
        c.call('step', ticks=240)
        settled = bodies()
        center = [0.4, 0.05, 0.3]
        c.call('programs', operation={'op': 'activate', 'actor': 'caster', 'program': 'shockwave',
                                      'point': center, 'direction': [0., 1., 0.]})
        c.call('step', ticks=2)
        fired = wind(op='inspect')['emitters']
        assert len(fired) == 1 and fired[0]['emitter']['shape']['kind'] == 'pulse', fired
        c.call('step', ticks=88)
        pushed = bodies()
        capture('pulse-after')
        flat = lambda p: math.hypot(p[0] - center[0], p[2] - center[2])
        gains = [flat(b['position']) - flat(a['position']) for a, b in zip(settled, pushed)]
        report['pulse'] = {'mean_radial_gain_m': sum(gains) / len(gains),
                           'outward': sum(g > 0.2 for g in gains), 'bodies': len(gains),
                           'emitters_after': len(wind(op='inspect')['emitters'])}
        assert report['pulse']['mean_radial_gain_m'] > 0.5 and report['pulse']['outward'] > len(gains) // 2, report['pulse']
        assert report['pulse']['emitters_after'] == 0, report['pulse']
        report['checks'].append('program wind effect: a pulse at the delivery point pushes leaves outward, then ends')

        # -------------------------------------------------------- downwash
        c.call('load_scene', path='examples/wind-leaves.scene.json')
        document = wind(op='inspect')['document']
        document['field'] = {}
        wind(op='replace', document=document)
        c.call('edit_scene', edits=[{'op': 'upsert', 'entity': {
            'id': 'craft', 'name': 'craft', 'color': [0.7, 0.7, 0.75],
            'transform': {'position': [0.3, 4., 0.2], 'size': [2., 0.6, 3.]}}}])
        # Arrows sit one metre over the camera target: aim it under the floor
        # so they show the spread along the ground.
        c.call('set_camera', camera={'position': [7., 8., 11.], 'target': [0.3, -0.7, 0.2], 'fov_degrees': 50})
        c.call('step', ticks=240)
        settled = bodies()
        wind(op='emit', emitter={'id': 'downwash', 'fade_seconds': 0.5,
                                 'anchor': {'kind': 'entity', 'entity': 'craft', 'offset': [0., -0.4, 0.],
                                            'direction': [0., -1., 0.]},
                                 'shape': {'kind': 'jet', 'speed': 22., 'nozzle_radius': 1.2, 'spread_degrees': 10.,
                                           'range': 12., 'radial_falloff': 1.5, 'axial_falloff': 0.5,
                                           'ground': {'reach': 10., 'thickness': 0.6}}})
        hit = wind(op='inspect')['emitters'][0]['ground']
        assert hit and abs(hit['point'][1]) < 0.05 and hit['normal'][1] > 0.99, hit
        t = c.call('inspect')['tick'] / 60. + 1.
        spread = wind(op='sample', positions=[[0.3 + r, 0.15, 0.2] for r in (0.5, 2., 4., 8., 11.)],
                      time_seconds=t)['velocity_mps']
        c.call('step', ticks=120)
        c.call('set_debug_view', wind=True)
        capture('downwash')
        c.call('set_debug_view', wind=False)
        blown = bodies()
        flat = lambda p: math.hypot(p[0] - 0.3, p[2] - 0.2)
        gains = [flat(b['position']) - flat(a['position']) for a, b in zip(settled, blown)]
        report['downwash'] = {'ground': hit, 'radial_mps_at': dict(zip(['0.5', '2', '4', '8', '11'], [v[0] for v in spread])),
                              'mean_radial_gain_m': sum(gains) / len(gains), 'outward': sum(g > 0.2 for g in gains)}
        assert spread[1][0] > 2. and spread[2][0] > 1. and spread[4] == [0., 0., 0.], report['downwash']
        assert report['downwash']['mean_radial_gain_m'] > 0.5, report['downwash']
        report['checks'].append('downwash finds the floor and spreads the leaves outward along it')

        # ------------------------------------------------------------ wake
        c.call('load_scene', path='examples/wind-leaves.scene.json')
        document = wind(op='inspect')['document']
        document['field'] = {}
        wind(op='replace', document=document)
        c.call('edit_scene', edits=[{'op': 'upsert', 'entity': {
            'id': 'player', 'name': 'player', 'color': [1, 0.5, 0.08], 'body': 'player',
            'transform': {'position': [-7., 0.85, 0.], 'size': [0.7, 1.6, 0.7]}}}])
        c.call('step', ticks=60)
        wind(op='emit', emitter={'id': 'wake', 'fade_seconds': 0.1,
                                 'anchor': {'kind': 'entity', 'entity': 'player'},
                                 'shape': {'kind': 'wake', 'length': 4., 'radius': 1.8, 'drag': 1., 'push': 1.}})

        def behind():
            live = wind(op='inspect')['emitters'][0]
            o = live['origin']
            t = c.call('inspect')['tick'] / 60.
            v = wind(op='sample', positions=[[o[0] - 1., 0.1, 0.], [o[0] - 1., 0.1, 1.], [o[0] + 3., 0.1, 0.]],
                     time_seconds=t)['velocity_mps']
            return live['velocity'], v
        c.call('set_input', input={'x': 1, 'z': 0})
        c.call('step', ticks=90)
        moving, air = behind()
        capture('wake')
        c.call('set_input', input={'x': 0, 'z': 0})
        c.call('step', ticks=30)
        standing, still = behind()
        report['wake'] = {'anchor_velocity': moving, 'behind_mps': air[0], 'beside_mps': air[1], 'ahead_mps': air[2],
                          'standing_velocity': standing, 'standing_behind_mps': still[0]}
        speed = math.hypot(*moving)
        assert speed > 2. and air[0][0] > 0.4 * speed and air[1][2] > 0.1 * speed, report['wake']
        assert air[2] == [0., 0., 0.] and still[0] == [0., 0., 0.], report['wake']
        report['checks'].append('a wake drags air behind a walking player and pushes it aside; none while it stands')

        # ------------------------------------------------------ smoke ring
        c.call('generate', recipe={'seed': 7, 'width': 24, 'depth': 20, 'obstacles': 0})
        entities = c.call('inspect')['scene']['entities']
        for e in entities:
            e['visible'] = False
        c.call('edit_scene', edits=[{'op': 'upsert', 'entity': e} for e in entities])
        c.call('set_camera', camera={'position': [1, 3, 12], 'target': [1, 2.4, 0], 'fov_degrees': 50})

        def op(kind, **kw):
            return c.call('particles', operation={'kind': kind, **kw})
        op('preset', preset='smoke', id='smoke_wind')
        op('preset', preset='smoke', id='smoke_still')
        particles = op('inspect')['document']
        for source in particles['sources']:
            source['version'] = 2
            if source['id'] == 'smoke_wind':
                source['emitters'][0]['modules'].append({'kind': 'wind', 'response': 3., 'steps': 6})
        particles['instances'][0]['position'] = {'cell': ['-1', '0', '0'], 'offset': [1023.5, 0., 0.]}
        particles['instances'][1]['position']['offset'] = [2.5, 0., 0.]
        op('replace', document=particles)
        c.call('step', ticks=180)
        calm = op('inspect')['presentation']['slot_centroids']
        ring = {'id': 'smoke-ring', 'duration_seconds': 3., 'fade_seconds': 0.2,
                'anchor': {'kind': 'point', 'position': [-4., 2.2, 0.], 'direction': [1., 0., 0.]},
                'shape': {'kind': 'ring', 'ring_radius': 1.2, 'core_radius': 0.4, 'peak_speed': 6.,
                          'travel_speed': 1.8}}
        start = c.call('inspect')['tick']
        wind(op='emit', emitter=ring)
        h = 1e-4
        positions = []
        points = [[-3.2 + 0.3 * i, 2.2 + 0.25 * math.sin(i), 0.9 * math.cos(1.3 * i)] for i in range(12)]
        for p in points:
            for axis in range(3):
                for sign in (1, -1):
                    q = list(p)
                    q[axis] += h * sign
                    positions.append(q)
        t = start / 60. + 1.
        v = wind(op='sample', positions=positions, time_seconds=t)['velocity_mps']
        divergence = [sum((v[i * 6 + a * 2][a] - v[i * 6 + a * 2 + 1][a]) / (2 * h) for a in range(3))
                      for i in range(len(points))]
        hole = wind(op='sample', positions=[[-4. + 1.8 * s, 2.2, 0.] for s in (1., 2.)],
                    time_seconds=t)['velocity_mps']
        report['ring'] = {'max_divergence_per_second': max(map(abs, divergence)),
                          'hole_mps_at_1s': hole[0], 'ahead_mps_at_1s': hole[1]}
        assert report['ring']['max_divergence_per_second'] < 1e-5, report['ring']
        assert hole[0][0] > 1. and abs(hole[1][0]) < hole[0][0] / 4, report['ring']
        c.call('step', ticks=150)
        capture('ring')
        ringed = op('inspect')['presentation']['slot_centroids']
        drift = [a - b for a, b in zip(ringed[0], calm[0])]
        report['ring'].update({'opted_in_drift_m': drift, 'still_drift_m': [a - b for a, b in zip(ringed[1], calm[1])]})
        c.call('reset')
        c.call('step', ticks=330)
        baseline = op('inspect')['presentation']['slot_centroids']
        report['ring']['opted_in_vs_no_ring_m'] = [a - b for a, b in zip(ringed[0], baseline[0])]
        report['ring']['still_vs_no_ring_m'] = [a - b for a, b in zip(ringed[1], baseline[1])]
        assert math.dist(ringed[0], baseline[0]) > 0.15, report['ring']
        assert ringed[1] == baseline[1], report['ring']
        report['checks'].append('vortex ring: divergence-free, forward through the hole, moves the opted-in smoke only')
    finally:
        c.close()
    (OUT / 'verification.json').write_text(json.dumps(report, indent=2) + '\n')
    print(json.dumps(report, indent=2))


if __name__ == '__main__':
    main()
