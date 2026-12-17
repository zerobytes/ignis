#!/usr/bin/env python3
"""Writes examples/program-combat-threat.scene.json: programs version 26.

A boss that picks its target by threat, and three heroes:

- `dps` stands nearest, so the boss starts on it;
- `tanque` hits with a stance that multiplies its threat by 6 and taunts;
- `cura` heals the damage dealer, which builds threat on the boss too.

The heroes act through MCP activations; the boss attacks on its own.

Usage: python3 scripts/make_combat_threat.py
"""
import json
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
BASE = ROOT / 'examples/program-values.scene.json'
OUT = ROOT / 'examples/program-combat-threat.scene.json'


def lit(v):
    return {'kind': 'literal', 'value': v}


def hit(nature, polarity, v):
    return {'kind': 'influence', 'components': [{'natures': [nature], 'polarity': polarity, 'amount': lit(v)}]}


def npc(id, pos, faction, color, objectives, life=5000, vision=0.1, targeting=None, maximum=5000):
    e = {
        'id': id, 'name': id,
        'transform': {'position': pos, 'size': [0.6, 1.8, 0.6] if id != 'chefe' else [1.6, 3.2, 1.6]},
        'color': list(color), 'body': 'npc',
        'npc': {
            'objectives': objectives,
            'surface': 'floor', 'speed': 0.1 if id == 'chefe' else 2.0, 'stop_distance': 1.0, 'enabled': True,
            'awareness': {'mode': 'perceptive', 'vision_range': vision, 'fov_degrees': 360.0 if vision > 1 else 10.0,
                          'initial_facing_degrees': 180.0, 'memory_ticks': 120, 'search_ticks': 30,
                          'search_turn_degrees_per_second': 0.0},
        },
        'vitality': {'initial': life, 'maximum': max(life, maximum), 'scale': 1},
        'faction': faction,
    }
    if targeting:
        e['npc']['targeting'] = targeting
    return e


def main():
    base = json.loads(BASE.read_text())
    floor = [e for e in base['entities'] if e['id'] == 'floor'][0]
    wait = [{'priority': 0, 'when': 'always', 'action': {'kind': 'wait'}}]
    boss_objectives = [{'priority': 1, 'when': 'always',
                        'action': {'kind': 'use_program', 'slot': 1, 'retry_ticks': 10,
                                   'policy': {'relation': 'hostile'}}}] + wait
    entities = [floor,
                npc('chefe', [0, 1.6, 0], 'monstros', (0.7, 0.1, 0.1), boss_objectives, life=100000,
                    vision=40.0, targeting={'kind': 'hostile_nearest', 'switch_margin': 0.25}),
                npc('dps', [0, 0.9, 3], 'herois', (0.9, 0.4, 0.1), wait, life=3000),
                npc('tanque', [-4, 0.9, 5], 'herois', (0.55, 0.55, 0.6), wait),
                npc('cura', [5, 0.9, 7], 'herois', (0.95, 0.92, 0.55), wait)]
    base['entities'] = entities
    base['name'] = 'program-combat-threat'
    base['faction_relations'] = [{'from': 'herois', 'to': 'monstros', 'attitude': 'hostile'},
                                 {'from': 'monstros', 'to': 'herois', 'attitude': 'hostile'}]
    base['influence'] = {
        'version': 2, 'natures': ['dano', 'cura'],
        'bars': [{'id': 'vida', 'storage': {'kind': 'vitality'}}],
        'profiles': [{'id': 'ser', 'bars': ['vida'], 'default_bar': 'vida'}],
        'holders': [{'subject': {'kind': 'entity', 'id': e['id']}, 'profile': 'ser'}
                    for e in entities if 'vitality' in e],
    }
    target = {'kind': 'target'}
    P = [
        {'id': 'golpe_chefe', 'range': 30, 'cooldown': {'ticks': 30},
         'decision': {'roles': ['offense'], 'expects': ['dano'], 'evidence': 'vision_current'},
         'stages': [{'id': 's', 'select': target, 'effects': [hit('dano', 'subtract', 10)]}]},
        {'id': 'golpe', 'range': 30, 'stages': [{'id': 's', 'select': target,
            'effects': [hit('dano', 'subtract', 100)]}]},
        {'id': 'golpe_forte', 'range': 30, 'stages': [{'id': 's', 'select': target,
            'effects': [hit('dano', 'subtract', 300)]}]},
        {'id': 'postura', 'stages': [{'id': 's', 'select': {'kind': 'caster'},
            'effects': [{'kind': 'status', 'status': 'postura_defensiva'}]}]},
        {'id': 'provocar', 'range': 30, 'stages': [{'id': 's', 'select': target,
            'effects': [{'kind': 'taunt', 'ticks': 180}]}]},
        {'id': 'curar', 'range': 30, 'stages': [{'id': 's', 'select': target,
            'effects': [hit('cura', 'add', 400)]}]},
    ]
    base['programs'] = {
        'version': 26, 'programs': P,
        'grants': [{'entity': 'chefe', 'programs': ['golpe_chefe']},
                   {'entity': 'dps', 'programs': ['golpe', 'golpe_forte']},
                   {'entity': 'tanque', 'programs': ['golpe', 'postura', 'provocar']},
                   {'entity': 'cura', 'programs': ['curar']}],
        'statuses': [{'id': 'postura_defensiva', 'tags': ['postura'], 'duration_ticks': 36000,
                      'modifiers': [{'attribute': 'ameaca', 'add': 6}]}],
        'threat': {'npcs': ['chefe'], 'healing': 0.5, 'switch_margin': 0.1, 'attribute': 'ameaca'},
    }
    OUT.write_text(json.dumps(base, indent=1) + '\n')
    print('wrote', OUT.relative_to(ROOT))


if __name__ == '__main__':
    main()
