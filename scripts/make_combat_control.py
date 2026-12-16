#!/usr/bin/env python3
"""Writes examples/program-combat-control.scene.json: programs version 25.

Control effects as data only:

- `medo`: a fear status; the orc runs away from the player and cannot act;
- `roubar`: steals the orc's buff (`furia`) with the time it had left;
- `renovar` / `atrasar`: shorten the player's own cooldown, lengthen the
  orc's;
- `disfarce`: the player counts as a guard, so the guard's hostile area
  attack no longer reaches it;
- `domar`: the wolf joins the player for a while (faction and orders), bites
  the orc instead of the player and goes back to the wild afterwards;
- `cuidar_dos_bichos`: heals only the player's own summons and tamed beasts.

Usage: python3 scripts/make_combat_control.py
"""
import json
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
BASE = ROOT / 'examples/program-values.scene.json'
OUT = ROOT / 'examples/program-combat-control.scene.json'


def lit(v):
    return {'kind': 'literal', 'value': v}


def dmg(v):
    return {'kind': 'influence', 'components': [{'natures': ['dano'], 'polarity': 'subtract', 'amount': lit(v)}]}


def heal(v):
    return {'kind': 'influence', 'components': [{'natures': ['cura'], 'polarity': 'add', 'amount': lit(v)}]}


def npc(id, pos, faction, color, life=600):
    return {
        'id': id, 'name': id,
        'transform': {'position': pos, 'size': [0.6, 1.8, 0.6]},
        'color': list(color), 'body': 'npc',
        'npc': {
            'objectives': [{'priority': 1, 'when': 'always', 'action': {'kind': 'wait'}}],
            'surface': 'floor', 'speed': 2.0, 'stop_distance': 1.0, 'enabled': True,
            'awareness': {'mode': 'perceptive', 'vision_range': 0.1, 'fov_degrees': 10.0,
                          'initial_facing_degrees': 0.0, 'memory_ticks': 1, 'search_ticks': 1,
                          'search_turn_degrees_per_second': 0.0},
        },
        'vitality': {'initial': life, 'maximum': 1000, 'scale': 1},
        'faction': faction,
    }


def area(radius, relation, effects, **filter):
    return {'id': 's', 'select': {'kind': 'query', 'shape': {'kind': 'sphere', 'radius': radius},
                                  'center': 'caster', 'filter': {'relation': relation, **filter} if relation else filter},
            'effects': effects}


def main():
    base = json.loads(BASE.read_text())
    keep = {e['id']: e for e in base['entities'] if e['id'] in ('floor', 'jogador')}
    jogador = keep['jogador']
    jogador['vitality'] = {'initial': 1000, 'maximum': 1000, 'scale': 1}
    entities = [keep['floor'], jogador,
                npc('orc', [0, 0.9, 3], 'orcs', (0.4, 0.7, 0.3)),
                npc('guarda', [-3, 0.9, 1], 'guardas', (0.3, 0.3, 0.8)),
                npc('lobo', [3, 0.9, 2], 'feras', (0.5, 0.5, 0.5))]
    base['entities'] = entities
    base['name'] = 'program-combat-control'
    base['faction_relations'] = [
        {'from': a, 'to': b, 'attitude': 'hostile'}
        for a, b in [('herois', 'orcs'), ('orcs', 'herois'), ('guardas', 'herois'), ('herois', 'guardas'),
                     ('feras', 'herois'), ('feras', 'orcs'), ('herois', 'feras'), ('orcs', 'feras')]
    ]
    base['influence'] = {
        'version': 2, 'natures': ['dano', 'cura'],
        'bars': [{'id': 'vida', 'storage': {'kind': 'vitality'}}],
        'profiles': [{'id': 'ser', 'bars': ['vida'], 'default_bar': 'vida'}],
        'holders': [{'subject': {'kind': 'entity', 'id': e['id']}, 'profile': 'ser'}
                    for e in entities if 'vitality' in e],
    }
    target = {'kind': 'target'}
    caster = {'kind': 'caster'}
    P = [
        {'id': 'medo', 'range': 20, 'stages': [{'id': 's', 'select': target,
            'effects': [{'kind': 'status', 'status': 'apavorado'}]}]},
        {'id': 'furia_prog', 'cooldown': {'ticks': 300}, 'stages': [{'id': 's', 'select': caster,
            'effects': [{'kind': 'status', 'status': 'furia'}]}]},
        {'id': 'roubar', 'range': 20, 'stages': [{'id': 's', 'select': target,
            'effects': [{'kind': 'steal', 'tags': ['buff']}]}]},
        {'id': 'golpe_lento', 'range': 20, 'cooldown': {'ticks': 600}, 'stages': [{'id': 's', 'select': target,
            'effects': [dmg(10)]}]},
        {'id': 'renovar', 'stages': [{'id': 's', 'select': caster,
            'effects': [{'kind': 'cooldown', 'programs': ['golpe_lento'], 'change_ticks': lit(-3600000)}]}]},
        {'id': 'atrasar', 'range': 20, 'stages': [{'id': 's', 'select': target,
            'effects': [{'kind': 'cooldown', 'change_ticks': lit(600)}]}]},
        {'id': 'disfarce', 'stages': [{'id': 's', 'select': caster,
            'effects': [{'kind': 'status', 'status': 'uniforme'}]}]},
        {'id': 'varrer_inimigos', 'stages': [area(8, 'hostile', [dmg(25)])]},
        {'id': 'domar', 'range': 20, 'stages': [{'id': 's', 'select': target,
            'effects': [{'kind': 'tame', 'ticks': 300}]}]},
        {'id': 'cuidar_dos_bichos', 'stages': [area(10, None, [heal(50)], summoned_by_caster=True)]},
    ]
    base['programs'] = {
        'version': 25, 'programs': P,
        'grants': [{'entity': 'jogador', 'programs': ['medo', 'roubar', 'golpe_lento', 'renovar', 'atrasar',
                                                      'disfarce', 'domar', 'cuidar_dos_bichos']},
                   {'entity': 'orc', 'programs': ['furia_prog']},
                   {'entity': 'guarda', 'programs': ['varrer_inimigos']},
                   {'entity': 'lobo', 'programs': ['varrer_inimigos']}],
        'statuses': [
            {'id': 'apavorado', 'tags': ['controle.medo'], 'duration_ticks': 60,
             'flee': {'speed': 4.0}, 'blocks': {'all': True}},
            {'id': 'furia', 'tags': ['buff'], 'duration_ticks': 600,
             'modifiers': [{'attribute': 'forca', 'add': 10}]},
            {'id': 'uniforme', 'tags': ['disfarce'], 'duration_ticks': 600,
             'faction': {'kind': 'named', 'faction': 'guardas'}},
        ],
    }
    OUT.write_text(json.dumps(base, indent=1) + '\n')
    print('wrote', OUT.relative_to(ROOT))


if __name__ == '__main__':
    main()
