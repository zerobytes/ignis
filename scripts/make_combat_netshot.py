#!/usr/bin/env python3
"""Writes examples/program-combat-netshot.scene.json: programs version 27.

Networked shooting on a range:

- lag compensation: `corredor` runs across the lane in front of the player
  (+z); a shot that says which tick the client was showing hits it where it
  stood then, a shot without it hits where it is now;
- penetration (-z lane): a wooden plank, then two dummies; the rifle crosses
  the plank and the first dummy, the pistol stops in the first dummy;
- (+x lane): a steel plate stops the pistol before the dummy behind it.

The `penetration` reading scales the damage of each hit.

Usage: python3 scripts/make_combat_netshot.py
"""
import json
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
BASE = ROOT / 'examples/program-values.scene.json'
OUT = ROOT / 'examples/program-combat-netshot.scene.json'


def lit(v):
    return {'kind': 'literal', 'value': v}


def ctx(name):
    return {'kind': 'context', 'name': name}


def dummy(id, pos, life=1000, color=(0.8, 0.75, 0.6)):
    return {'id': id, 'name': id, 'transform': {'position': pos, 'size': [0.6, 1.8, 0.6]},
            'color': list(color), 'body': 'npc', 'faction': 'alvos',
            'vitality': {'initial': life, 'maximum': life, 'scale': 1},
            'npc': {'objectives': [{'priority': 0, 'when': 'always', 'action': {'kind': 'wait'}}],
                    'surface': 'floor', 'speed': 1.0, 'stop_distance': 1.0, 'enabled': True}}


def plate(id, pos, size, density, color):
    return {'id': id, 'name': id, 'transform': {'position': pos, 'size': size},
            'color': list(color), 'body': 'fixed', 'density': density}


def shot(id, power=None):
    carrier = {'kind': 'ray', 'range': 40, 'offset': [0, 0.5, 0]}
    amount = lit(100)
    if power is not None:
        carrier['penetration'] = {'power': power}
        amount = {'kind': 'product', 'terms': [lit(100), ctx('penetration')]}
    return {'id': id, 'range': 40, 'stages': [{
        'id': 's', 'select': {'kind': 'direction'}, 'carrier': carrier,
        'effects': [{'kind': 'influence',
                     'components': [{'natures': ['dano'], 'polarity': 'subtract', 'amount': amount}]}]}]}


def main():
    base = json.loads(BASE.read_text())
    floor = [e for e in base['entities'] if e['id'] == 'floor'][0]
    player = [e for e in base['entities'] if e['id'] == 'jogador'][0]
    runner = dummy('corredor', [-6, 0.9, 10], color=(0.9, 0.3, 0.2))
    runner['npc']['speed'] = 4.0
    runner['npc'].pop('objectives')
    runner['npc']['patrol'] = {'route': {'kind': 'points', 'points': [[-6.0, 10.0], [6.0, 10.0]]},
                               'traversal': 'ping_pong', 'wait_ticks': 0, 'travel_ticks': 1800,
                               'retry_ticks': 60, 'arrival_distance': 0.25}
    entities = [
        floor, player, runner,
        plate('parede', [0, 1.5, 14], [16, 3, 0.4], None, (0.5, 0.5, 0.55)),
        plate('tabua', [0, 1.0, -3], [1.2, 2.0, 0.1], 600, (0.6, 0.4, 0.2)),
        dummy('boneco1', [0, 0.9, -5]),
        dummy('boneco2', [0, 0.9, -7]),
        plate('chapa', [3, 1.0, 0], [0.05, 2.0, 1.2], 7850, (0.7, 0.72, 0.75)),
        dummy('boneco3', [5, 0.9, 0]),
    ]
    base['entities'] = entities
    base['name'] = 'program-combat-netshot'
    base['version'] = max(base['version'], 159)  # fixed bodies with a density
    base['faction_relations'] = [{'from': 'herois', 'to': 'alvos', 'attitude': 'hostile'}]
    base['influence'] = {
        'version': 2, 'natures': ['dano'],
        'bars': [{'id': 'vida', 'storage': {'kind': 'vitality'}}],
        'profiles': [{'id': 'ser', 'bars': ['vida'], 'default_bar': 'vida'}],
        'holders': [{'subject': {'kind': 'entity', 'id': e['id']}, 'profile': 'ser'}
                    for e in entities if 'vitality' in e],
    }
    base['programs'] = {
        'version': 27,
        'programs': [shot('tiro'), shot('fuzil', power=800), shot('pistola', power=100)],
        'grants': [{'entity': 'jogador', 'programs': ['tiro', 'fuzil', 'pistola']}],
        'controls': [{'entity': 'jogador', 'slots': ['tiro', 'fuzil', 'pistola']}],
        'lag_compensation': {'max_ticks': 30},
    }
    OUT.write_text(json.dumps(base, indent=1) + '\n')
    print('wrote', OUT.relative_to(ROOT))


if __name__ == '__main__':
    main()
