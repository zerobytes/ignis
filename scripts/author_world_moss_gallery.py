#!/usr/bin/env python3
"""Author/open complete ancestral trees with explicitly world-prepared moss."""
import argparse
import copy
import json
import math
import os
from pathlib import Path

from verify_lab import Client, ROOT


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--scene', default='artifacts/moss-layer/current.scene.json')
    parser.add_argument('--output', default='artifacts/world-moss-gallery')
    parser.add_argument('--open', action='store_true')
    args = parser.parse_args()
    out = ROOT / args.output
    out.mkdir(parents=True, exist_ok=True)
    import verify_lab
    select = verify_lab.select.select
    verify_lab.select.select = lambda r, w, x, t=None: select(r, w, x, max(t or 0, 600))
    os.environ['IGNIS_RENDER_QUALITY'] = '1'
    os.environ['IGNIS_MCP_STARTUP_TIMEOUT'] = '600'
    c = Client(ROOT / 'target/release/ignis', window=args.open, detached=args.open,
               log_path=out / 'window.log', startup_args=('--scene', args.scene, '--continuous'))
    leave_open = False
    try:
        c.request('initialize', dict(protocolVersion='2025-11-25', capabilities={},
                                    clientInfo=dict(name='world-moss-gallery', version='1')))
        c.request('notifications/initialized', notification=True)
        initial = c.call('inspect')
        prefix = 'ancestral_study'
        layer = json.loads((ROOT / 'artifacts/species/ancestral-colors/wine_44.ignis-botany').read_bytes())['settings']['moss_layer']
        layer['material'] = json.loads((ROOT / 'assets/materials/moss/forest.recipe.json').read_text())
        layer['seed'] = 38491
        layer['habitat'] = json.loads((ROOT / 'examples/moss-habitat.json').read_text())
        environment = json.loads((ROOT / 'examples/moss-world-environment.json').read_text())
        c.call('botany', operation=dict(kind='set_world_moss_environment', prefixes=[prefix], environment=environment))
        layer['world'] = dict(environment=environment, prepared=[])
        c.call('botany', operation=dict(kind='set_moss_layer', prefix=prefix, settings=layer, preview=False, policy='preserve'))
        templates = {i['id']: i for i in c.call('inspect_meshes')['instances']}
        targets = []
        placements = [('original', [0, 0, 0], 0), ('rotated', [90, 0, 0], 120)]
        for name, position, yaw in placements:
            angle = math.radians(yaw) / 2
            ids = []
            for part in ['wood', 'leaves']:
                i = copy.deepcopy(templates[f'{prefix}_{part}'])
                i['id'] = f'{prefix}_{part}' if name == 'original' else f'rotated_{part}'
                i.update(position=position, rotation=[0, math.sin(angle), 0, math.cos(angle)], scale=1)
                c.call('edit_mesh', edit=dict(kind='put_instance', instance=i))
                ids.append(i['id'])
            targets.append(dict(prefix=prefix, wood_instance=ids[0], foliage_instance=ids[1]))
        print('Preparing complete trees after their final rotation...', flush=True)
        preparation = c.call('botany', operation=dict(kind='prepare_world_moss', targets=targets))
        ready = c.call('botany', operation=dict(kind='inspect_world_moss', require_ready=True))
        print('Prepared both complete trees', flush=True)
        ground = dict(id='ancestral_ground', geometry=dict(
            positions=[[-100, .035, -100], [190, .035, -100], [-100, .035, 100], [190, .035, 100]],
            triangles=[[0, 2, 1], [1, 2, 3]]))
        c.call('edit_mesh', edit=dict(kind='put_asset', asset=ground))
        light = dict(direction=[-.6275, -.6428, -.4394], ambient=.04,
                     direct_intensity=1.15, direct_color=[1, .96, .9],
                     environment=dict(sky=[.52, .64, .78], horizon=[.65, .67, .53],
                                      ground=[.10, .16, .04], axis=[0, 1, 0], intensity=.16),
                     shadow=dict(center=[45, 12, 0], extent=90, resolution=2048, bias=.0008))
        c.call('set_light', light=light)
        eye = [45, 35, 155]
        target = [45, 15, 0]
        c.call('set_camera', camera=dict(position=eye, target=target, fov_degrees=48))
        c.call('save_scene', path=f'{args.output}/current.scene.json')
        c.call('capture', path=f'{args.output}/gallery.png', width=1600, height=1000)
        c.call('set_camera', camera=dict(position=[24, 9, 35], target=[0, 5, 0], fov_degrees=43))
        c.call('capture', path=f'{args.output}/base.png', width=1400, height=1000)
        report = dict(build=initial['build_id'], scene=f'{args.output}/current.scene.json',
                      placements=placements, preparation=preparation, ready=ready,
                      complete_tree=True, geometry_shared=True, source_preserved=args.scene)
        if args.open:
            actor = dict(id='world_moss_inspector', name='World moss inspection', body='player', color=[1, .5, .08],
                         transform=dict(position=[eye[0], eye[1] + .8 - 1.45, eye[2]], size=[.7, 1.6, .7]),
                         character_controller=dict(max_slope_degrees=45, slide_slope_degrees=50,
                                                   offset=.01, snap_distance=.2))
            c.call('edit_scene', edits=[dict(op='upsert', entity=actor)])
            direction = [b-a for a, b in zip(eye, target)]
            distance = math.sqrt(sum(v*v for v in direction))
            c.call('set_player_view', view=dict(actor=actor['id'], mode='first_person', eye_height=1.45,
                   yaw_degrees=math.degrees(math.atan2(direction[0], -direction[2])),
                   pitch_degrees=math.degrees(math.asin(direction[1] / distance)), fov_degrees=48))
            c.call('set_inspection_flight', config=dict(speed=12, fast_speed=45, follow_pitch=True, near_clip=.5))
            c.call('play')
            c.call('set_viewport_performance', settings=dict(enabled=True, vsync=False))
            report['window'] = dict(pid=c.process.pid, flight=c.call('inspect_inspection_flight'),
                                    view=c.call('inspect_player_view'))
        (out / 'authoring.json').write_text(json.dumps(report, indent=2) + '\n')
        print(json.dumps(dict(scene=report['scene'], ready=ready['ready'],
                              pid=c.process.pid if args.open else None)), flush=True)
        leave_open = args.open
    finally:
        if leave_open:
            c.process.stdin.close()
            c.process.stdout.close()
            c.log.close()
        else:
            c.close()


if __name__ == '__main__':
    main()
