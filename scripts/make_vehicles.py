#!/usr/bin/env python3
"""Writes examples/program-vehicles.scene.json: programs version 29.

Vehicles of three kinds on one field:

- `cavalo`, a mount (an actor driven by steer): the player gets on with
  `montar` and rides it with its own input;
- `carro`, a mechanics car (assembly `carro`: chassis, rear wheels with
  motors, front wheels on steering knuckles): driver plus passenger seat,
  the driver's input turns into throttle and steering;
- `carroca`, a carriage (an actor) with a looping route: an NPC driver
  (`cocheiro`) and a passenger get on and it goes around, braking for
  `pedestre`, who walks back and forth across its last stretch.

Usage: python3 scripts/make_vehicles.py
"""
import json
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
BASE = ROOT / 'examples/program-values.scene.json'
OUT = ROOT / 'examples/program-vehicles.scene.json'


def npc(id, pos, color, size=(0.6, 1.8, 0.6), speed=1.0, faction='povo'):
    return {'id': id, 'name': id, 'transform': {'position': pos, 'size': list(size)},
            'color': list(color), 'body': 'npc', 'faction': faction,
            'vitality': {'initial': 300, 'maximum': 300, 'scale': 1},
            'npc': {'objectives': [{'priority': 0, 'when': 'always', 'action': {'kind': 'wait'}}],
                    'surface': 'floor', 'speed': speed, 'stop_distance': 1.0, 'enabled': True}}


def body(id, part):
    return {'kind': 'body', 'id': part, 'offset': [0, 0, 0]} | ({} if id is None else {})


def anchor(part, offset=(0, 0, 0)):
    return {'kind': 'body', 'id': part, 'offset': list(offset)}


def car_assembly():
    parts = [{'id': 'chassi', 'template': 'chassi', 'offset': [0, 0.75, 0]}]
    links = []
    for side, x in (('e', 1.05), ('d', -1.05)):
        # Rear: wheel on the chassis, with a motor.
        parts.append({'id': f'roda_t{side}', 'template': 'roda', 'offset': [x, 0.4, -1.2],
                      'rotation': [0, 0, 90]})
        links.append({'id': f'motor_{side}', 'template': 'eixo_motor',
                      'start': anchor('chassi', (x, -0.35, -1.2)), 'end': anchor(f'roda_t{side}')})
        # Front: steering knuckle on the chassis, free wheel on the knuckle.
        parts.append({'id': f'manga_{side}', 'template': 'manga', 'offset': [x, 0.4, 1.2]})
        links.append({'id': f'direcao_{side}', 'template': 'pino_direcao',
                      'start': anchor('chassi', (x, -0.35, 1.2)), 'end': anchor(f'manga_{side}')})
        parts.append({'id': f'roda_f{side}', 'template': 'roda', 'offset': [x, 0.4, 1.2],
                      'rotation': [0, 0, 90]})
        links.append({'id': f'eixo_{side}', 'template': 'eixo_livre',
                      'start': anchor(f'manga_{side}'), 'end': anchor(f'roda_f{side}')})
    return {'id': 'carro', 'parts': parts, 'links': links, 'self_collision': False}


def main():
    base = json.loads(BASE.read_text())
    floor = [e for e in base['entities'] if e['id'] == 'floor'][0]
    floor['transform'] = {'position': [0, -0.25, 0], 'size': [64, 0.5, 64]}
    player = [e for e in base['entities'] if e['id'] == 'jogador'][0]
    player['transform']['position'] = [0, 0.9, 0]
    track = {'id': 'pista', 'name': 'pista', 'transform': {'position': [0, -0.26, 0], 'size': [240, 0.5, 240]},
             'color': [0.35, 0.4, 0.3], 'body': 'fixed'}
    entities = [
        floor, track, player,
        npc('cavalo', [-2.5, 1.0, 0], (0.45, 0.3, 0.2), size=(0.8, 2.0, 2.0), speed=3.0),
        npc('carroca', [-12, 1.0, 10], (0.55, 0.4, 0.25), size=(1.6, 2.0, 3.0), speed=3.0),
        npc('cocheiro', [-14, 0.9, 10], (0.3, 0.3, 0.3)),
        npc('passageiro', [-10.5, 0.9, 8], (0.7, 0.6, 0.4)),
        npc('pedestre', [16, 0.9, 20], (0.8, 0.2, 0.2), speed=0.8),
    ]
    # The pedestrian crosses the carriage's last stretch, back and forth.
    walker = entities[-1]['npc']
    del walker['objectives']
    walker['patrol'] = {'route': {'kind': 'points', 'points': [[16.0, 20.0], [8.0, 20.0]]},
                        'traversal': 'ping_pong', 'wait_ticks': 0, 'travel_ticks': 3600,
                        'retry_ticks': 60, 'arrival_distance': 0.25}
    base['version'] = 159
    base['entities'] = entities
    base['name'] = 'program-vehicles'
    base.pop('influence', None)
    base.pop('faction_relations', None)
    base['mechanics'] = {
        'version': 2,
        'body_templates': [
            {'id': 'chassi', 'tags': ['carro'], 'shape': {'kind': 'box', 'half_extents': [0.85, 0.25, 1.7]},
             'mass_kg': 800, 'friction': 0.5, 'color': [0.75, 0.15, 0.12]},
            {'id': 'roda', 'tags': ['roda'], 'shape': {'kind': 'cylinder', 'radius': 0.4, 'half_height': 0.15},
             'mass_kg': 25, 'friction': 1.0, 'color': [0.1, 0.1, 0.1]},
            {'id': 'manga', 'tags': ['manga'], 'shape': {'kind': 'box', 'half_extents': [0.12, 0.12, 0.12]},
             'mass_kg': 60, 'friction': 0.5, 'color': [0.4, 0.4, 0.4]},
        ],
        'link_templates': [
            {'id': 'eixo_motor', 'hinge_axis': [1, 0, 0], 'motor': {'max_force': 1500}},
            {'id': 'eixo_livre', 'hinge_axis': [1, 0, 0]},
            {'id': 'pino_direcao', 'hinge_axis': [0, 1, 0], 'motor': {'max_force': 20000, 'stiffness': 40000, 'damping': 2000}},
        ],
        'assemblies': [car_assembly()],
        'instances': [{'id': 'carro', 'assembly': 'carro', 'position': [10, 0, 0], 'rotation': [0, 0, 0]}],
    }
    route = [[-12, 0, 10], [-12, 0, 30], [12, 0, 30], [12, 0, 10]]
    base['programs'] = {
        'version': 29,
        'programs': [
            {'id': 'montar', 'range': 4, 'stages': [{'id': 's', 'select': {'kind': 'caster'},
                                                     'effects': [{'kind': 'board'}]}]},
            {'id': 'descer', 'stages': [{'id': 's', 'select': {'kind': 'caster'},
                                         'effects': [{'kind': 'alight'}]}]},
        ],
        'grants': [{'entity': 'jogador', 'programs': ['montar', 'descer']}],
        'controls': [{'entity': 'jogador', 'slots': ['montar', 'descer']}],
        'vehicles': [
            {'id': 'cavalo', 'body': {'kind': 'actor', 'entity': 'cavalo'},
             'seats': [{'id': 'sela', 'offset': [0, 1.55, -0.1], 'driver': True, 'exit': [-1.3, 0, -0.1]}],
             'drive': {'kind': 'steer', 'speed': 7}},
            {'id': 'carro', 'body': {'kind': 'mechanics', 'body': 'carro.chassi'},
             'seats': [{'id': 'motorista', 'offset': [0.4, 1.2, 0.1], 'driver': True},
                       {'id': 'carona', 'offset': [-0.4, 1.2, 0.1]}],
             'drive': {'kind': 'wheels',
                       'motors': [{'link': 'carro.motor_e', 'degrees_per_second': 1200},
                                  {'link': 'carro.motor_d', 'degrees_per_second': 1200}],
                       'steering': [{'link': 'carro.direcao_e', 'max_degrees': -30},
                                    {'link': 'carro.direcao_d', 'max_degrees': -30}]}},
            {'id': 'carroca', 'body': {'kind': 'actor', 'entity': 'carroca'},
             'seats': [{'id': 'boleia', 'offset': [0.4, 1.5, 0.9], 'driver': True},
                       {'id': 'banco', 'offset': [0, 1.5, -0.8]}],
             'drive': {'kind': 'steer', 'speed': 3},
             'route': {'points': route, 'loop': True, 'arrive': 1.5, 'stop_distance': 5}},
        ],
    }
    OUT.write_text(json.dumps(base, indent=1) + '\n')
    print('wrote', OUT.relative_to(ROOT))


if __name__ == '__main__':
    main()
