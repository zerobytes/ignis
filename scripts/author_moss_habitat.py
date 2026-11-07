#!/usr/bin/env python3
"""Author an editable native comparison of noise and environmental moss.

Uses a compact trunk/root specimen; existing tree galleries remain untouched.
"""
import argparse
import copy
import json
from pathlib import Path
from verify_lab import Client, ROOT


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--source', default='assets/botany/figueira_rs.ignis-botany')
    parser.add_argument('--habitat', default='examples/moss-habitat.json')
    parser.add_argument('--output', default='artifacts/moss-habitat')
    parser.add_argument('--coverage', type=float, default=.35)
    args = parser.parse_args()
    out = ROOT / args.output
    out.mkdir(parents=True, exist_ok=True)
    import verify_lab
    select = verify_lab.select.select
    verify_lab.select.select = lambda r, w, x, t=None: select(r, w, x, max(t or 0, 600))
    c = Client(ROOT / 'target/release/ignis', log_path=out / 'runtime.log')
    try:
        c.request('initialize', dict(protocolVersion='2025-11-25', capabilities={},
                                    clientInfo=dict(name='moss-habitat-authoring', version='1')))
        c.request('notifications/initialized', notification=True)
        initial = c.call('inspect')
        c.call('edit_scene', edits=[dict(op='remove', id=e['id']) for e in initial['scene']['entities']])
        base = json.loads((ROOT / args.source).read_text())
        # Keep the complete root systems and the first scaffold orders from
        # this native species. This is a compact authoring specimen, not a
        # restriction on the vegetation generator.
        depth = {}
        roots = [system['stem'] + '/root' for system in base['source'].get('root_systems', [])]
        selected = []
        for organ in base['source']['organs']:
            depth[organ['id']] = depth.get(organ['parent'], -1) + 1
            if organ['shape']['kind'] == 'axis' and (depth[organ['id']] <= 2 or any(organ['id'].startswith(root) for root in roots)):
                selected.append(organ)
        base['source']['organs'] = selected
        base['version'] = 33
        base['settings']['radius'] = base['settings'].get('radius', 1) * .5
        base['settings']['bark_color'] = [.20, .145, .09]
        base['settings']['moss_layer'] = dict(coverage=args.coverage, seed=38491,
            patch_size_m=1.5, fragmentation=.45, thickness_m=.1, edge_width_m=.0875,
            edge_darkening=.4, textured=True, resolution=1024,
            material=json.loads((ROOT / 'assets/materials/moss/forest.recipe.json').read_text()),
            relief=dict(scale_m=.17, strength=.8, mesh_edge_m=.075,
                        size_variation=.35, height_variation=.25, fullness=1.1),
            habitat=json.loads((ROOT / args.habitat).read_text()))
        report = dict(build=initial['build_id'], source=args.source, coverage=args.coverage,
                      specimens={}, habitat_profile=args.habitat, same_source_and_seed=True)
        ground = dict(id='habitat_ground',geometry=dict(
            positions=[[-65,0,-30],[65,0,-30],[-65,0,35],[65,0,35]],triangles=[[0,2,1],[1,2,3]]))
        c.call('edit_scene',edits=[dict(op='mesh',edit=dict(kind='put_asset',asset=ground)),
            dict(op='mesh',edit=dict(kind='put_instance',instance=dict(id='habitat_ground',asset='habitat_ground',
                position=[0,0,0],rotation=[0,0,0,1],scale=1,color=[.14,.18,.10])))])
        for label, x, influence in [('noise', -24, 0), ('habitat', 24, base['settings']['moss_layer']['habitat']['strength'])]:
            recipe = copy.deepcopy(base)
            recipe['prefix'] = f'moss_{label}'
            recipe['settings']['position'] = [x,0,0]
            recipe['settings']['moss_layer']['habitat']['strength'] = influence
            source = out / f'{label}.ignis-botany'
            source.write_text(json.dumps(recipe, separators=(',', ':')) + '\n')
            compiled = c.call('botany', operation=dict(kind='load',path=str(source.relative_to(ROOT)),publish=True))
            c.call('botany', operation=dict(kind='save',prefix=recipe['prefix'],path=str(source.relative_to(ROOT))))
            coating = c.call('botany', operation=dict(kind='inspect_moss_layer',prefix=recipe['prefix']))
            report['specimens'][label] = dict(compiled=compiled, coating=coating)
            c.call('set_light', light=dict(direction=[-.45,-.8,-.3],ambient=.22,direct_intensity=1.1,
                shadow=dict(center=[x,5,0],extent=24,resolution=2048,bias=.0008)))
            c.call('set_camera',camera=dict(position=[x+7,4.5,11],target=[x,1.6,0],fov_degrees=43))
            c.call('capture',path=f'{args.output}/{label}-base.png',width=1500,height=1100)
        c.call('set_light',light=dict(direction=[-.45,-.8,-.3],ambient=.22,direct_intensity=1.1,
            shadow=dict(center=[0,5,0],extent=65,resolution=2048,bias=.0008)))
        c.call('set_camera',camera=dict(position=[0,32,112],target=[0,5,0],fov_degrees=43))
        c.call('save_scene',path=f'{args.output}/current.scene.json')
        c.call('capture',path=f'{args.output}/gallery.png',width=1600,height=1000)
        (out / 'authoring.json').write_text(json.dumps(report,indent=2)+'\n')
        print(json.dumps({k:dict(coverage=v['coating']['covered_fraction'],distribution=v['coating']['habitat_distribution'])
                          for k,v in report['specimens'].items()}),flush=True)
    finally:
        c.close()


if __name__ == '__main__':
    main()
