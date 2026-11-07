#!/usr/bin/env python3
"""Author a curved moss material swatch with native baked maps and camera views.

This creates a material/scene for visual art direction. It does not change the
botanical coating geometry or update existing tree sources.
"""
import argparse
import json
import math
from pathlib import Path

from verify_lab import Client, ROOT


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--output', default='artifacts/moss-material')
    parser.add_argument('--recipe', type=Path, default=ROOT / 'assets/materials/moss/forest.recipe.json',
                        help='Editable forest moss recipe; baked through the native material library')
    parser.add_argument('--baseline-material', default='artifacts/moss-material/baseline.ignis-material')
    args = parser.parse_args()
    out = ROOT / args.output
    out.mkdir(parents=True, exist_ok=True)
    import verify_lab
    select = verify_lab.select.select
    verify_lab.select.select = lambda r, w, x, t=None: select(r, w, x, max(t or 0, 600))
    c = Client(ROOT / 'target/release/ignis', log_path=out / 'runtime.log')
    try:
        c.request('initialize', dict(protocolVersion='2025-11-25', capabilities={},
                                    clientInfo=dict(name='moss-material-authoring', version='1')))
        c.request('notifications/initialized', notification=True)
        initial = c.call('inspect')
        entities = initial['scene']['entities']
        c.call('edit_scene', edits=[dict(op='remove', id=e['id']) for e in entities])
        # A one-metre-wide cylindrical substrate, identical for both materials.
        # Curvature makes projection/normal response visible without modelling
        # any leaflets, tuft geometry or replacement botanical relief.
        positions = []
        triangles = []
        steps = 96
        for y in range(steps + 1):
            for x in range(steps + 1):
                angle = (x / steps - .5) * 1.25
                positions.append([math.sin(angle), y / steps * 1.5, math.cos(angle) - 1])
        for y in range(steps):
            for x in range(steps):
                a = y * (steps + 1) + x
                triangles.extend([[a, a + 1, a + steps + 2], [a, a + steps + 2, a + steps + 1]])
        c.call('edit_mesh', edit=dict(kind='put_asset', asset=dict(id='moss_swatch',
            geometry=dict(positions=positions, triangles=triangles), shading='smooth')))
        c.call('edit_mesh', edit=dict(kind='put_instance', instance=dict(id='moss_swatch',
            asset='moss_swatch', position=[0, 0, 0], rotation=[0, 0, 0, 1], scale=1, color=[1, 1, 1])))
        light = dict(direction=[-.55, -.65, -.7], ambient=.22, direct_intensity=1.1,
                     environment=dict(sky=[.55, .68, .85], horizon=[.6, .65, .66],
                                      ground=[.15, .10, .05], axis=[0, 1, 0], intensity=.35))
        c.call('set_light', light=light)
        views = dict(close=dict(position=[.13, .85, .65], target=[0, .75, 0], fov_degrees=43),
                     medium=dict(position=[.2, .95, 2.8], target=[0, .75, 0], fov_degrees=43))
        old = json.loads((ROOT / 'examples/species/ancestral-wide-crown.ignis-species').read_text())['settings']['moss_layer']['material']
        reports = dict(build=initial['build_id'], baseline_material=args.baseline_material if (ROOT / args.baseline_material).is_file() else None,
                       light=light, views=views, substrate_vertices=len(positions),
                       substrate_triangles=len(triangles), botanical_geometry_changed=False)
        for label in ['before', 'after']:
            if label == 'before' and (ROOT / args.baseline_material).is_file():
                operation = dict(kind='load', path=args.baseline_material, asset='moss_swatch')
            else:
                operation = (dict(kind='generate', recipe=old) if label == 'before'
                             else dict(kind='preset', preset='moss'))
                if label == 'after' and args.recipe:
                    operation = dict(kind='generate', recipe=json.loads(args.recipe.read_text()))
                operation.update(asset='moss_swatch', execution=(dict(fixed=dict(resolution=1024)) if label == 'before' else 'runtime'))
            result = c.call('material', operation=operation)
            reports[label] = {k: result[k] for k in ['execution', 'resolution', 'sample_bytes', 'recipe']}
            # Botanical coatings use triplanar source-rest coordinates.
            if label == 'after':
                recipe = result['recipe']
                recipe['mapping'] = dict(kind='triplanar')
                result = c.call('material', operation=dict(kind='generate', asset='moss_swatch',
                    recipe=recipe, execution=dict(fixed=dict(resolution=1024))))
                reports[label] = {k: result[k] for k in ['execution', 'resolution', 'sample_bytes', 'recipe']}
                (out / 'moss.recipe.json').write_text(json.dumps(recipe, indent=2) + '\n')
            for name, camera in views.items():
                c.call('set_camera', camera=camera)
                c.call('capture', path=f'{args.output}/{label}-{name}.png', width=1400, height=1100)
            if label == 'after':
                c.call('material', operation=dict(kind='save', asset='moss_swatch', path=f'{args.output}/forest-moss.ignis-material'))
                c.call('save_scene', path=f'{args.output}/current.scene.json')
        (out / 'authoring.json').write_text(json.dumps(reports, indent=2) + '\n')
        print(json.dumps(dict(scene=str(out / 'current.scene.json'), preview=str(out / 'after-close.png'))))
    finally:
        c.close()


if __name__ == '__main__':
    main()
