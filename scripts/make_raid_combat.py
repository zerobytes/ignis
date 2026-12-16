#!/usr/bin/env python3
"""Turns the world boss raid into a real fight, as data only.

Reads examples/world-boss-raid.scene.json (600 players, 400 allied heroes,
200 enemies, the boss and its summoned captains) and writes
examples/world-boss-raid-combat.scene.json with:

- two weapons as program sources: a long sword and a magic staff;
- three classes as sources: warrior (sword), mage and healer (staff);
- every player and hero equipped with one class (loadout slots `arma` and
  `classe`), with vitality and a regenerating mana bar;
- enemies as sword warriors, the boss with a strike, a stomp, a fire volley
  and the captain summon, the captains with a strike and a war cry;
- NPC objectives that use those programs (healers pick the most hurt ally);
- a tank class (sword) with a defensive stance that blocks half of the damage
  and multiplies its threat by 6, and a taunt;
- threat rules (programs version 26): the boss and its captains attack
  whoever built the most threat on them (damage, and healing on whoever they
  fight), and a taunt forces them onto the tank.

Players act through `ignis loadtest --fight`, which reads each actor's HUD.

Usage: python3 scripts/make_raid_combat.py
"""
import json
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
SOURCE = ROOT / 'examples/world-boss-raid.scene.json'
OUT = ROOT / 'examples/world-boss-raid-combat.scene.json'

def lit(v):
    return {'kind': 'literal', 'value': v}

def param(name, default):
    return {'kind': 'param', 'name': name, 'default': default}

def hit(nature, polarity, amount):
    return {'kind': 'influence', 'components': [{'natures': [nature], 'polarity': polarity, 'amount': amount}]}

def area(center, radius, relation, max_targets, include_caster=False):
    f = {'relation': relation, 'max_targets': max_targets}
    if include_caster:
        f['include_caster'] = True
    return {'kind': 'query', 'shape': {'kind': 'sphere', 'radius': radius}, 'center': center, 'filter': f}

def offense(expects):
    return {'roles': ['offense'], 'expects': [expects], 'evidence': 'vision_current'}

def heal_decision():
    return {'roles': ['heal'], 'expects': ['cura'], 'evidence': 'vision_current'}

PROGRAMS = [
    # Long sword.
    {'id': 'golpe', 'range': 3.0, 'cooldown': {'ticks': 60}, 'decision': offense('dano'),
     'stages': [{'id': 'alvo', 'select': {'kind': 'target'},
                 'effects': [hit('dano', 'subtract', param('dano', 80))]}]},
    # Warrior.
    {'id': 'golpe_forte', 'range': 3.0, 'cooldown': {'ticks': 300}, 'decision': offense('dano'),
     'costs': [{'bar': 'mana', 'units': lit(20)}],
     'stages': [{'id': 'alvo', 'select': {'kind': 'target'},
                 'effects': [hit('dano', 'subtract', lit(300))]}]},
    # Magic staff.
    {'id': 'raio_arcano', 'range': 20.0, 'cooldown': {'ticks': 60}, 'decision': offense('dano'),
     'costs': [{'bar': 'mana', 'units': lit(4)}],
     'stages': [{'id': 'alvo', 'select': {'kind': 'target'},
                 'effects': [hit('dano', 'subtract', param('dano', 50))]}]},
    # Mage: a fire projectile that bursts on impact.
    {'id': 'bola_de_fogo', 'range': 25.0, 'cooldown': {'ticks': 300}, 'decision': offense('dano'),
     'costs': [{'bar': 'mana', 'units': lit(40)}],
     'stages': [{'id': 'lancar', 'select': {'kind': 'target'},
                 'carrier': {'kind': 'body', 'template': 'bola_fogo', 'speed': lit(18), 'offset': [0, 0.5, 0]},
                 'effects': [hit('dano', 'subtract', lit(120))], 'next': ['explosao']},
                {'id': 'explosao', 'when': {'kind': 'impact'}, 'select': area('inherit', 4.0, 'hostile', 16),
                 'effects': [hit('dano', 'subtract', lit(160))]}]},
    # Healer.
    {'id': 'cura', 'range': 20.0, 'cooldown': {'ticks': 90}, 'decision': heal_decision(),
     'costs': [{'bar': 'mana', 'units': lit(25)}],
     'stages': [{'id': 'alvo', 'select': {'kind': 'target'},
                 'effects': [hit('cura', 'add', lit(260))]}]},
    # Tank: a taunt and a stance kept up by a passive.
    {'id': 'provocar', 'range': 20.0, 'cooldown': {'ticks': 480}, 'decision': offense('dano'),
     'stages': [{'id': 'alvo', 'select': {'kind': 'target'},
                 'effects': [{'kind': 'taunt', 'ticks': 240}, hit('dano', 'subtract', lit(40))]}]},
    {'id': 'postura', 'activation': {'kind': 'passive', 'pulse_ticks': 300},
     'stages': [{'id': 's', 'when': {'kind': 'pulse'}, 'select': {'kind': 'caster'},
                 'effects': [{'kind': 'status', 'status': 'postura_defensiva'}]},
                {'id': 'inicio', 'select': {'kind': 'caster'},
                 'effects': [{'kind': 'status', 'status': 'postura_defensiva'}]}]},
    {'id': 'cura_em_area', 'range': 20.0, 'cooldown': {'ticks': 480}, 'decision': heal_decision(),
     'costs': [{'bar': 'mana', 'units': lit(60)}],
     'stages': [{'id': 'area', 'select': area('target', 8.0, 'allied', 16, include_caster=True),
                 'effects': [hit('cura', 'add', lit(140))]}]},
    # Boss.
    {'id': 'golpe_chefe', 'range': 7.0, 'cooldown': {'ticks': 60}, 'decision': offense('dano'),
     'stages': [{'id': 'alvo', 'select': {'kind': 'target'},
                 'effects': [hit('dano', 'subtract', lit(2500))]}]},
    {'id': 'pisada', 'range': 7.0, 'cooldown': {'ticks': 240}, 'decision': offense('dano'),
     'stages': [{'id': 'area', 'select': area('target', 10.0, 'hostile', 32),
                 'effects': [hit('dano', 'subtract', lit(1100))]}]},
    {'id': 'rajada', 'range': 40.0, 'cooldown': {'ticks': 180}, 'decision': offense('dano'),
     'stages': [{'id': 'lancar', 'select': {'kind': 'target'},
                 'carrier': {'kind': 'body', 'template': 'rajada', 'speed': lit(20), 'offset': [0, 2.0, 0]},
                 'effects': [hit('dano', 'subtract', lit(200))], 'next': ['explosao']},
                {'id': 'explosao', 'when': {'kind': 'impact'}, 'select': area('inherit', 6.0, 'hostile', 24),
                 'effects': [hit('dano', 'subtract', lit(800))]}]},
    {'id': 'invocar_capitaes', 'range': 1, 'cooldown': {'ticks': 600},
     'stages': [{'id': 's', 'select': {'kind': 'caster'},
                 'effects': [{'kind': 'summon', 'template': 'capitao', 'count': 4, 'ticks': 3600, 'limit': 8}]}]},
    # Captains (mini bosses).
    {'id': 'golpe_capitao', 'range': 3.0, 'cooldown': {'ticks': 60}, 'decision': offense('dano'),
     'stages': [{'id': 'alvo', 'select': {'kind': 'target'},
                 'effects': [hit('dano', 'subtract', lit(450))]}]},
    {'id': 'brado', 'range': 3.0, 'cooldown': {'ticks': 240}, 'decision': offense('dano'),
     'stages': [{'id': 'area', 'select': area('target', 6.0, 'hostile', 16),
                 'effects': [hit('dano', 'subtract', lit(350))]}]},
]

SOURCES = [
    {'id': 'espada_longa', 'kind': 'weapon', 'programs': ['golpe'], 'params': {'values': {'dano': 90}}},
    {'id': 'cajado_magico', 'kind': 'weapon', 'programs': ['raio_arcano'], 'params': {'values': {'dano': 50}}},
    {'id': 'guerreiro', 'kind': 'class', 'programs': ['golpe_forte']},
    {'id': 'tanque', 'kind': 'class', 'programs': ['provocar', 'postura']},
    {'id': 'mago', 'kind': 'class', 'programs': ['bola_de_fogo']},
    {'id': 'curandeiro', 'kind': 'class', 'programs': ['cura', 'cura_em_area']},
]

# Class: weapon, vitality, colour, NPC objectives (slots in loadout order:
# the weapon's programs, then the class's).
def use(priority, slot, retry=15, **policy):
    action = {'kind': 'use_program', 'slot': slot, 'retry_ticks': retry}
    if policy:
        action['policy'] = policy
    return {'priority': priority, 'when': 'always', 'action': action}

HOSTILE = {'relation': 'hostile', 'approach': {'margin': 0.5}}
def ally(below):
    return {'relation': 'allied', 'allies': {'ranking': 'lowest_health_ratio', 'include_self': True},
            'vitality_below': {'subject': 'target', 'basis_points': below}, 'approach': {'margin': 1.0}}

CLASSES = {
    'tanque': {'weapon': 'espada_longa', 'vitality': 5000, 'color': [0.55, 0.55, 0.6],
               'objectives': [use(2, 2, **HOSTILE), use(1, 1, **HOSTILE)]},
    'guerreiro': {'weapon': 'espada_longa', 'vitality': 1500, 'color': [0.9, 0.42, 0.1],
                  'objectives': [use(2, 2, **HOSTILE), use(1, 1, **HOSTILE)]},
    'mago': {'weapon': 'cajado_magico', 'vitality': 900, 'color': [0.25, 0.42, 1.0],
             'objectives': [use(2, 2, **HOSTILE), use(1, 1, **HOSTILE)]},
    'curandeiro': {'weapon': 'cajado_magico', 'vitality': 1000, 'color': [0.95, 0.92, 0.55],
                   'objectives': [use(3, 3, **ally(6500)), use(2, 2, **ally(8500)), use(1, 1, **HOSTILE)]},
}
WAIT = {'priority': 0, 'when': 'always', 'action': {'kind': 'wait'}}

def class_of(i):
    """5% tanks, 35% warriors, 35% mages, 25% healers, interleaved around the ring."""
    k = i % 20
    return 'tanque' if k == 0 else 'guerreiro' if k < 8 else 'mago' if k < 15 else 'curandeiro'

def main():
    s = json.loads(SOURCE.read_text())
    loadouts, grants, holders = [], [], []
    counts = {}
    players = heroes = enemies = 0
    for e in s['entities']:
        faction = e.get('faction')
        if faction is None:
            continue
        holders.append({'subject': {'kind': 'entity', 'id': e['id']}, 'profile': 'combatente'})
        if faction in ('players', 'aliados'):
            index = players if faction == 'players' else heroes
            if faction == 'players':
                players += 1
            else:
                heroes += 1
            c = class_of(index)
            spec = CLASSES[c]
            counts[(faction, c)] = counts.get((faction, c), 0) + 1
            loadouts.append({'entity': e['id'], 'slots': {'arma': spec['weapon'], 'classe': c}})
            e['vitality'] = {'initial': spec['vitality'], 'maximum': spec['vitality'], 'scale': 1}
            shade = 1.0 if faction == 'players' else 0.7
            e['color'] = [round(v * shade, 3) for v in spec['color']]
            if 'npc' in e:
                e['npc']['objectives'] = spec['objectives'] + [WAIT]
        elif faction == 'enemies':
            enemies += 1
            loadouts.append({'entity': e['id'], 'slots': {'arma': 'espada_longa', 'classe': 'guerreiro'}})
            e['vitality'] = {'initial': 2400, 'maximum': 2400, 'scale': 1}
            e['npc']['objectives'] = CLASSES['guerreiro']['objectives'] + [WAIT]
        elif faction == 'chefe':
            e['vitality'] = {'initial': 9_000_000, 'maximum': 9_000_000, 'scale': 1}
            grants.append({'entity': e['id'], 'programs': ['golpe_chefe', 'pisada', 'rajada', 'invocar_capitaes']})
            e['npc']['objectives'] = [use(4, 4, retry=30), use(3, 2, **HOSTILE), use(2, 3, **HOSTILE),
                                      use(1, 1, **HOSTILE), WAIT]
    for t in s['npc_templates']:
        if t['id'] == 'capitao':
            # Like every other fighter here, captains walk through characters
            # (around a crowd of a thousand the path search would test them all).
            t.setdefault('character_controller', {})['pass_through_characters'] = True
            t['vitality'] = {'initial': 150_000, 'maximum': 150_000, 'scale': 1}
            t['npc']['objectives'] = [use(2, 2, **HOSTILE), use(1, 1, **HOSTILE), WAIT]
            grants.append({'entity': 'capitao', 'programs': ['golpe_capitao', 'brado']})
            holders.append({'subject': {'kind': 'template', 'id': 'capitao'}, 'profile': 'combatente'})
    s['name'] = 'world-boss-raid-combat'
    # Players fight on the heroes' side: hostile to the boss's side, allied
    # with the heroes (the source scene only had relations toward players).
    extra = [('players', 'chefe', 'hostile'), ('players', 'enemies', 'hostile'),
             ('players', 'aliados', 'allied'), ('aliados', 'players', 'allied')]
    relations = {(r['from'], r['to']): r for r in s['faction_relations']}
    for a, b, attitude in extra:
        relations[(a, b)] = {'from': a, 'to': b, 'attitude': attitude}
    s['faction_relations'] = list(relations.values())
    s['influence'] = {
        'version': 3,
        'natures': ['dano', 'cura'],
        'bars': [{'id': 'mana', 'capacity': 200, 'initial': 200, 'rate': {'delta': 2, 'every_ticks': 6}},
                 {'id': 'vida', 'storage': {'kind': 'vitality'}}],
        'profiles': [{'id': 'combatente', 'bars': ['mana', 'vida'], 'default_bar': 'vida'}],
        'holders': holders,
    }
    stance = {'id': 'postura_defensiva', 'tags': ['postura'], 'duration_ticks': 400,
              'stacking': {'kind': 'refresh'},
              'modifiers': [{'attribute': 'ameaca', 'add': 6}],
              'defense': {'kind': 'block', 'reduce': 0.5}}
    s['programs'] = {'version': 26, 'programs': PROGRAMS, 'grants': grants,
                     'sources': SOURCES, 'loadouts': loadouts, 'cues': [], 'statuses': [stance],
                     'threat': {'npcs': ['chefe', 'capitao'], 'healing': 0.5, 'switch_margin': 0.1,
                                'attribute': 'ameaca'}}
    s['mechanics'] = {'version': 2, 'body_templates': [
        {'id': 'bola_fogo', 'representation': 'point', 'shape': {'kind': 'sphere', 'radius': 0.25},
         'mass_kg': 1.0, 'gravity_scale': 0.0, 'remove_on_impact': True, 'lifetime_ticks': 180,
         'color': [1.0, 0.45, 0.1]},
        {'id': 'rajada', 'representation': 'point', 'shape': {'kind': 'sphere', 'radius': 0.5},
         'mass_kg': 4.0, 'gravity_scale': 0.0, 'remove_on_impact': True, 'lifetime_ticks': 240,
         'color': [0.9, 0.1, 0.05]}]}
    OUT.write_text(json.dumps(s, indent=1, ensure_ascii=False) + '\n')
    print(json.dumps({'out': str(OUT.relative_to(ROOT)), 'players': players, 'heroes': heroes,
                      'enemies': enemies, 'classes': {f'{f}/{c}': n for (f, c), n in sorted(counts.items())}}))

if __name__ == '__main__':
    main()
