#!/usr/bin/env python3
"""Replace a prepared world's moss material through native source authoring.

Updates existing coatings in place, reusing their prepared geometry, and saves
the owning botanical source with the scene. This is an asset-authoring command.
"""
import argparse
import copy
import json
import os
from pathlib import Path

from verify_lab import Client, ROOT


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--scene', default='artifacts/world-moss-gallery/current.scene.json')
    parser.add_argument('--recipe', default='assets/materials/moss/forest.recipe.json')
    args = parser.parse_args()
    scene = ROOT / args.scene
    out = scene.parent
    material = json.loads((ROOT / args.recipe).read_text())
    material['mapping'] = dict(kind='triplanar')
    import verify_lab
    select = verify_lab.select.select
    verify_lab.select.select = lambda r, w, x, t=None: select(r, w, x, max(t or 0, 600))
    os.environ['IGNIS_MCP_STARTUP_TIMEOUT'] = '600'
    os.environ['IGNIS_RENDER_QUALITY'] = '1'
    c = Client(ROOT / 'target/release/ignis', log_path=out / 'material.log',
               startup_args=('--scene', args.scene))
    try:
        c.request('initialize', dict(protocolVersion='2025-11-25', capabilities={},
                                    clientInfo=dict(name='moss-material-application', version='1')))
        c.request('notifications/initialized', notification=True)
        world = c.call('botany', operation=dict(kind='inspect_world_moss', require_ready=True))
        prefixes = sorted({p['target']['prefix'] for p in world['placements']})
        if not prefixes:
            raise ValueError('Choose a scene with prepared world moss')
        report = dict(scene=args.scene, recipe=args.recipe, sources=[])
        for prefix in prefixes:
            prior = c.call('botany', operation=dict(kind='inspect_moss_layer', prefix=prefix))
            settings = copy.deepcopy(prior['settings'])
            settings['material'] = material
            settings['textured'] = True
            c.call('botany', operation=dict(kind='set_moss_layer', prefix=prefix,
                   settings=settings, preview=False, policy='preserve'))
            report['sources'].append(dict(prefix=prefix, previous_material=prior['settings']['material']))
        report['preparation'] = c.call('botany', operation=dict(kind='prepare_world_moss'))
        print(json.dumps(report['preparation']), flush=True)
        report['ready'] = c.call('botany', operation=dict(kind='inspect_world_moss', require_ready=True))
        c.call('save_scene', path=args.scene)
        for prefix in prefixes:
            c.call('botany', operation=dict(kind='save', prefix=prefix,
                   path=str((out / f'{prefix}.ignis-botany').relative_to(ROOT))))
        views = dict(base=dict(position=[24, 9, 35], target=[0, 5, 0], fov_degrees=43),
                     moss_detail=dict(position=[6, 3, 12], target=[2, 1.2, 6], fov_degrees=43))
        for name, camera in views.items():
            c.call('set_camera', camera=camera)
            c.call('capture', path=str((out / f'{name}.png').relative_to(ROOT)), width=1400, height=1000)
        report['views'] = views
        (out / 'material-application.json').write_text(json.dumps(report, indent=2) + '\n')
        print(json.dumps(dict(scene=args.scene, ready=report['ready']['ready'])), flush=True)
    finally:
        c.close()


if __name__ == '__main__':
    main()
