#!/usr/bin/env python3
"""A network client sees the free aerodynamic bodies of wind-leaves move.

Hosts examples/wind-leaves.scene.json (plus a player body to join with),
connects a second process as client and checks that it receives every
body's rigid pose (protocol 13) and draws them moving: the first leaf's pose
and the client captures differ between two replica ticks. A wind emitter
started on the host reaches the client (protocol 16) and blows in its
composed field until the host stops it.

Usage: python3 scripts/verify_wind_network.py [--binary CLIENT] [--host-binary HOST]
Writes artifacts/wind/net/{client-a,client-b}.png.
"""
import argparse
import json
import time
from pathlib import Path
from verify_lab import Client, ROOT

ENGINE = ROOT
parser = argparse.ArgumentParser()
parser.add_argument('--binary', type=Path, default=ROOT / 'target/debug/ignis')
# Interpolation needs a host at 60 ticks per second (a release build); the
# client draws behind it on an estimate of its clock.
parser.add_argument('--host-binary', type=Path, default=ROOT / 'target/release/ignis')
parser.add_argument('--relevance', action='store_true', help='host with the default per-client relevance')
arguments = parser.parse_args()
B = arguments.binary
OUT = ENGINE / 'artifacts/wind/net'
OUT.mkdir(parents=True, exist_ok=True)
def start(name, binary):
    c = Client(binary, log_path=OUT / f'{name}.log')
    c.request('initialize', {'protocolVersion': '2025-11-25', 'capabilities': {}, 'clientInfo': {'name': name, 'version': '1'}})
    c.request('notifications/initialized', notification=True)
    return c
h = start('host', arguments.host_binary); k = start('client', B)
report = {}
try:
    h.call('load_scene', path='examples/wind-leaves.scene.json')
    report['bodies'] = len(h.call('wind', operation={'op': 'inspect'})['document']['bodies'])
    # wind-leaves has no player body; a client needs one to join.
    h.call('edit_scene', edits=[{'op': 'upsert', 'entity': {'id': 'player', 'name': 'player',
        'transform': {'position': [0, 0.85, 6], 'size': [0.7, 1.6, 0.7]}, 'color': [1, 0.5, 0.08], 'body': 'player'}}])
    h.call('start_multiplayer_host', address='127.0.0.1:0', capacity=2, **({'relevance': {}} if arguments.relevance else {}))
    for _ in range(50):
        t = h.call('inspect_multiplayer_host')['transport']
        if t.get('address'): break
        time.sleep(0.2)
    k.call('connect_multiplayer', address=t['address'], certificate_der=t['certificate_der'])
    for _ in range(100):
        s = k.call('inspect_multiplayer_client')
        if s.get('content') and s.get('wind_bodies'): break
        time.sleep(0.1)
    assert s.get('wind_bodies'), s
    shots = []
    for name in ('a', 'b'):
        s = k.call('inspect_multiplayer_client')
        k.call('capture_multiplayer', path=f'artifacts/wind/net/client-{name}.png', width=960, height=600)
        shots.append({'tick': s['replica_tick'], 'wind_bodies': s['wind_bodies'], 'first': s['wind_first']})
        time.sleep(1.5)
    report['client'] = shots
    # Between snapshots (10 Hz) the drawn pose keeps moving: sample the
    # client's interpolated pose faster than frames arrive.
    seen = []
    for _ in range(30):
        s = k.call('inspect_multiplayer_client')
        seen.append((s['replica_tick'], tuple(s['wind_first']['drawn_position'])))
        time.sleep(0.02)
    ticks = len({t for t, _ in seen})
    drawn = len({p for _, p in seen})
    report['interpolation'] = {'samples': len(seen), 'replica_ticks': ticks, 'distinct_drawn_poses': drawn}
    report['interpolation']['client'] = s.get('interpolation')
    report['interpolation']['replica_tick'] = s.get('replica_tick')
    report['interpolation']['host_tick'] = h.call('inspect_multiplayer_host')['tick']
    assert drawn > ticks, report['interpolation']
    a, b = [(OUT / f'client-{n}.png').read_bytes() for n in 'ab']
    report['captures_differ'] = a != b
    assert shots[0]['wind_bodies'] == report['bodies'] and shots[1]['tick'] > shots[0]['tick']
    assert shots[0]['first']['position'] != shots[1]['first']['position']
    assert a != b
    # Protocol 16: an emitter started on the host reaches the client, whose
    # composed field blows along it; a stop removes it there too.
    h.call('wind', operation={'op': 'emit', 'emitter': {
        'id': 'downwash', 'anchor': {'kind': 'entity', 'entity': 'player', 'offset': [0., 3., 0.],
                                     'direction': [0., -1., 0.]},
        'shape': {'kind': 'jet', 'speed': 20., 'nozzle_radius': 1., 'spread_degrees': 10., 'range': 10.,
                  'ground': {'reach': 8., 'thickness': 0.6}}}})
    for _ in range(50):
        e = k.call('inspect_multiplayer_client')['wind_emitters']
        if e['ids'] and e['probe'] and e['probe']['velocity_mps'][1] < -1.: break
        time.sleep(0.1)
    report['client_emitters'] = e
    assert e['ids'] == ['downwash'] and e['probe']['velocity_mps'][1] < -1., e
    h.call('wind', operation={'op': 'stop'})
    for _ in range(50):
        e = k.call('inspect_multiplayer_client')['wind_emitters']
        if not e['ids']: break
        time.sleep(0.1)
    assert not e['ids'], e
    report['passed'] = True
finally:
    k.close(); h.close()
print(json.dumps(report, indent=2))
