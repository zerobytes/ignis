#!/usr/bin/env python3
"""Writes examples/program-combat-bodies.scene.json: programs version 28.

Grabbing, carrying and throwing actors and bodies:

- `vitima` stands where the guard (`guarda`, facing +z) sees it; the player
  stands just behind a tall wall, out of the guard's sight. Dead bodies draw
  a look every 30 ticks (`corpses`): left there, the guard investigates;
  carried behind the wall, it never sees it;
- `refem` is grabbed alive (stunned while carried) and thrown;
- `boneco` is flung without being carried (a throw of the targets).

Usage: python3 scripts/make_combat_bodies.py
"""
import json
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
BASE = ROOT / 'examples/program-values.scene.json'
OUT = ROOT / 'examples/program-combat-bodies.scene.json'


def lit(v):
    return {'kind': 'literal', 'value': v}


def npc(id, pos, faction, color, life=300, awareness=None):
    e = {'id': id, 'name': id, 'transform': {'position': pos, 'size': [0.6, 1.8, 0.6]},
         'color': list(color), 'body': 'npc', 'faction': faction,
         'vitality': {'initial': life, 'maximum': life, 'scale': 1},
         'npc': {'objectives': [{'priority': 0, 'when': 'always', 'action': {'kind': 'wait'}}],
                 'surface': 'floor', 'speed': 1.0, 'stop_distance': 1.0, 'enabled': True}}
    if awareness:
        e['npc']['awareness'] = awareness
    return e


def displace(who, motion):
    return {'kind': 'displace', 'who': who, 'motion': motion}


def program(id, effects, select=None, range_=6):
    return {'id': id, 'range': range_, 'stages': [{
        'id': 's', 'select': select or {'kind': 'target'}, 'effects': effects}]}


def main():
    base = json.loads(BASE.read_text())
    floor = [e for e in base['entities'] if e['id'] == 'floor'][0]
    player = [e for e in base['entities'] if e['id'] == 'jogador'][0]
    player['transform']['position'] = [1.2, 0.9, 1.0]
    guard = npc('guarda', [0, 0.9, -8], 'guardas', (0.2, 0.3, 0.8), awareness={
        'mode': 'perceptive', 'vision_range': 15.0, 'fov_degrees': 90.0,
        'initial_facing_degrees': 180.0, 'memory_ticks': 600, 'search_ticks': 600,
        'search_turn_degrees_per_second': 0.0})
    entities = [
        floor, player, guard,
        npc('vitima', [-0.5, 0.9, 0], 'guardas', (0.3, 0.4, 0.9)),
        npc('refem', [2.2, 0.9, 2.0], 'guardas', (0.5, 0.6, 0.9)),
        npc('boneco', [1.2, 0.9, 2.2], 'guardas', (0.8, 0.75, 0.6)),
        {'id': 'muro', 'name': 'muro', 'transform': {'position': [1.5, 2.0, 0], 'size': [3, 4, 0.4]},
         'color': [0.5, 0.5, 0.55], 'body': 'fixed'},
    ]
    base['entities'] = entities
    base['name'] = 'program-combat-bodies'
    base['faction_relations'] = [{'from': 'herois', 'to': 'guardas', 'attitude': 'hostile'},
                                 {'from': 'guardas', 'to': 'herois', 'attitude': 'hostile'}]
    base['influence'] = {
        'version': 2, 'natures': ['dano'],
        'bars': [{'id': 'vida', 'storage': {'kind': 'vitality'}}],
        'profiles': [{'id': 'ser', 'bars': ['vida'], 'default_bar': 'vida'}],
        'holders': [{'subject': {'kind': 'entity', 'id': e['id']}, 'profile': 'ser'}
                    for e in entities if 'vitality' in e],
    }
    kill = {'kind': 'influence', 'components': [{'natures': ['dano'], 'polarity': 'subtract', 'amount': lit(1000)}]}
    base['programs'] = {
        'version': 28,
        'programs': [
            program('matar', [kill], range_=30),
            # On the shoulders, a little behind.
            program('carregar', [displace('targets', {'kind': 'carry', 'ticks': 36000, 'offset': [0, 0, -0.2]})]),
            program('largar', [displace('carried', {'kind': 'release'})], select={'kind': 'caster'}),
            program('agarrar', [{'kind': 'status', 'status': 'agarrado'},
                                displace('targets', {'kind': 'carry', 'ticks': 36000})]),
            program('arremessar', [displace('carried', {'kind': 'throw', 'speed': lit(8), 'pitch_degrees': 30})],
                    select={'kind': 'direction'}),
            program('lancar', [displace('targets', {'kind': 'throw', 'speed': lit(7), 'pitch_degrees': 45})]),
        ],
        'grants': [{'entity': 'jogador', 'programs': ['matar', 'carregar', 'largar', 'agarrar', 'arremessar', 'lancar']}],
        'controls': [{'entity': 'jogador', 'slots': ['matar', 'carregar', 'largar', 'agarrar', 'arremessar', 'lancar']}],
        'statuses': [{'id': 'agarrado', 'tags': ['agarrado'], 'duration_ticks': 600,
                      'blocks': {'all': True}}],
        'corpses': {'sight': {'radius': 15, 'ticks': 30}, 'every_ticks': 30},
    }
    OUT.write_text(json.dumps(base, indent=1) + '\n')
    print('wrote', OUT.relative_to(ROOT))


if __name__ == '__main__':
    main()
