#!/usr/bin/env python3
"""Writes examples/program-combat-readings.scene.json: programs version 24.

A small arena that shows the combat readings as data only:

- `apunhalar`: damage by the facing angle (a back hit does ten times more);
- `executar`: damage by the target's health (below 20% it kills);
- `investida`: damage by the caster's speed;
- `golpe_pelas_costas`: a query that reaches only backs (facing filter);
- `ceifar_feridos`: a query that reaches only the hurt (health filter);
- `sequencia_de_abates`: a reaction to the kill that stacks a streak status
  (attribute `abates`) read by `golpe_da_sequencia`;
- `explodir_ao_morrer`: the barrel's reaction to its own death;
- `escudo_frontal`: a block that only covers the front half (arc 180);
- `bola_de_fogo`: a 60-tick cast pushed back by damage (20 ticks a hit,
  at most 40).

Usage: python3 scripts/make_combat_readings.py
"""
import json
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
BASE = ROOT / 'examples/program-values.scene.json'
OUT = ROOT / 'examples/program-combat-readings.scene.json'


def lit(v):
    return {'kind': 'literal', 'value': v}


def ctx(name):
    return {'kind': 'context', 'name': name}


def curve(name, points):
    return {'kind': 'curve', 'input': ctx(name), 'points': points}


def dmg(amount):
    return {'kind': 'influence', 'components': [{'natures': ['dano'], 'polarity': 'subtract', 'amount': amount}]}


def heal(amount):
    return {'kind': 'influence', 'components': [{'natures': ['cura'], 'polarity': 'add', 'amount': amount}]}


def npc(id, pos, facing, life, faction='orcs', color=(0.8, 0.3, 0.3)):
    return {
        'id': id, 'name': id,
        'transform': {'position': pos, 'size': [0.6, 1.8, 0.6]},
        'color': list(color), 'body': 'npc',
        'npc': {
            'objectives': [{'priority': 1, 'when': 'always', 'action': {'kind': 'wait'}}],
            'surface': 'floor', 'speed': 2.0, 'stop_distance': 1.0, 'enabled': True,
            'awareness': {'mode': 'perceptive', 'vision_range': 0.1, 'fov_degrees': 10.0,
                          'initial_facing_degrees': facing, 'memory_ticks': 1, 'search_ticks': 1,
                          'search_turn_degrees_per_second': 0.0},
        },
        'vitality': {'initial': life, 'maximum': 1000, 'scale': 1},
        'faction': faction,
    }


def main():
    base = json.loads(BASE.read_text())
    keep = {e['id']: e for e in base['entities'] if e['id'] in ('floor', 'jogador')}
    jogador = keep['jogador']
    jogador['vitality'] = {'initial': 1000, 'maximum': 1000, 'scale': 1}
    # Facing 0 looks at -Z (towards the player at the origin), 180 at +Z.
    entities = [keep['floor'], jogador,
                npc('frente', [0, 0.9, 3], 0.0, 1000),
                npc('costas', [3, 0.9, 3], 180.0, 1000),
                npc('ferido', [-3, 0.9, 3], 0.0, 150),
                npc('barril', [6, 0.9, 8], 0.0, 1, color=(0.6, 0.4, 0.1)),
                npc('vizinho', [7, 0.9, 9], 0.0, 1000),
                npc('escudeiro', [0, 0.9, -4], 180.0, 1000, color=(0.3, 0.3, 0.8)),
                npc('aliado', [0, 0.9, -8], 180.0, 1000, faction='herois', color=(0.2, 0.7, 0.9))]
    base['entities'] = entities
    base['name'] = 'program-combat-readings'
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
        {'id': 'apunhalar', 'range': 40, 'stages': [{'id': 's', 'select': target,
            'effects': [dmg(curve('facing_angle', [[0, 50], [119, 50], [120, 500], [180, 500]]))]}]},
        {'id': 'executar', 'range': 40, 'stages': [{'id': 's', 'select': target,
            'effects': [dmg(curve('target_health', [[0, 9999], [0.2, 9999], [0.21, 30], [1, 30]]))]}]},
        {'id': 'investida', 'range': 40, 'stages': [{'id': 's', 'select': target,
            'effects': [dmg({'kind': 'sum', 'terms': [lit(10), {'kind': 'product', 'terms': [lit(20), ctx('caster_speed')]}]})]}]},
        {'id': 'golpe_pelas_costas', 'range': 40, 'stages': [{'id': 's',
            'select': {'kind': 'query', 'shape': {'kind': 'sphere', 'radius': 6}, 'center': 'caster',
                       'filter': {'facing_degrees': [120, 180], 'max_targets': 64}},
            'effects': [dmg(lit(77))]}]},
        {'id': 'ceifar_feridos', 'range': 40, 'stages': [{'id': 's',
            'select': {'kind': 'query', 'shape': {'kind': 'sphere', 'radius': 6}, 'center': 'caster',
                       'filter': {'health': [0, 0.5]}},
            'effects': [dmg(lit(11))]}]},
        {'id': 'sequencia_de_abates', 'activation': {'kind': 'reaction'},
         'reaction': {'on': {'kind': 'killed'}},
         'stages': [{'id': 's', 'select': caster,
                     'effects': [{'kind': 'status', 'status': 'sequencia'}, heal(lit(100))]}]},
        {'id': 'golpe_da_sequencia', 'range': 40, 'stages': [{'id': 's', 'select': target,
            'effects': [dmg({'kind': 'product', 'terms': [lit(10), {'kind': 'sum', 'terms': [lit(1), {'kind': 'attribute', 'name': 'abates', 'of': 'instigator'}]}]})]}]},
        {'id': 'explodir_ao_morrer', 'activation': {'kind': 'reaction'},
         'reaction': {'on': {'kind': 'died'}},
         'stages': [{'id': 's',
                     'select': {'kind': 'query', 'shape': {'kind': 'sphere', 'radius': 3}, 'center': 'caster'},
                     'effects': [dmg(lit(200))]}]},
        {'id': 'erguer_escudo', 'stages': [{'id': 's', 'select': caster,
            'effects': [{'kind': 'status', 'status': 'escudo_frontal'}]}]},
        {'id': 'soco', 'range': 40, 'stages': [{'id': 's', 'select': target, 'effects': [dmg(lit(40))]}]},
        {'id': 'bola_de_fogo', 'range': 40, 'activation': {'kind': 'cast', 'ticks': 60},
         'pushback': {'ticks': 20, 'max_ticks': 40},
         'stages': [{'id': 's', 'when': {'kind': 'release'}, 'select': target, 'effects': [dmg(lit(300))]}]},
    ]
    player_programs = ['apunhalar', 'executar', 'investida', 'golpe_pelas_costas', 'ceifar_feridos',
                       'sequencia_de_abates', 'golpe_da_sequencia', 'soco', 'bola_de_fogo']
    base['programs'] = {
        'version': 24, 'programs': P,
        'grants': [{'entity': 'jogador', 'programs': player_programs},
                   {'entity': 'barril', 'programs': ['explodir_ao_morrer']},
                   {'entity': 'escudeiro', 'programs': ['erguer_escudo']},
                   {'entity': 'aliado', 'programs': ['soco']},
                   {'entity': 'frente', 'programs': ['soco']}],
        'statuses': [
            {'id': 'sequencia', 'tags': ['sequencia'], 'duration_ticks': 600,
             'stacking': {'kind': 'stack', 'max': 5}, 'modifiers': [{'attribute': 'abates', 'add': 1}]},
            {'id': 'escudo_frontal', 'tags': ['defesa'], 'duration_ticks': 3600,
             'defense': {'kind': 'block', 'reduce': 1.0, 'arc_degrees': 180}},
        ],
    }
    OUT.write_text(json.dumps(base, indent=1) + '\n')
    print('wrote', OUT.relative_to(ROOT))


if __name__ == '__main__':
    main()
