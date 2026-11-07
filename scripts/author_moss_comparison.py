#!/usr/bin/env python3
"""Author a seeded companion tree and a native two-tree moss comparison scene.

The existing scene and botanical source remain untouched. Branches/leaves are
generated through the ancestral grammar; the native compiler derives wood and
the independent coating. This is an asset-authoring tool, not a test runner.
"""
import argparse
import copy
import json
import mmap
import time

from verify_lab import Client, ROOT
from regenerate_ancestral_study import graph


OUT = ROOT / 'artifacts/moss-comparison'


def prepare(args):
    base = json.loads((ROOT / args.source).read_text())
    config = json.loads((ROOT / args.grammar).read_text())
    config['seed'] = args.seed
    config['prefix'] = 'ancestral_moss_variant'
    generated = graph(config, True)
    variant = copy.deepcopy(base)
    variant['prefix'] = config['prefix']
    variant['source']['seed'] = args.seed
    variant['source']['name'] = 'Árvore ancestral branca · variante com musgo espesso'
    # Root axes and major scaffold retain the mature recipe. The new grammar
    # seed changes actual fine branch/leaf curves, not just a material tint.
    root_stems = [system['stem'] for system in base['source']['root_systems']]
    roots = [copy.deepcopy(o) for o in base['source']['organs']
             if any(o['id'].startswith(stem + '/root') for stem in root_stems)]
    variant['source']['organs'] = generated['source']['organs'] + roots
    known = {o['id'] for o in variant['source']['organs']}
    missing = set(variant['edits']) - known
    if missing:
        raise ValueError(f'New grammar cannot retain authored organ edits: {sorted(missing)}')
    if variant.get('manual') or variant.get('pruned'):
        raise ValueError('Use an unsculpted/unpruned source to regenerate a companion individual')
    settings = variant['settings']
    settings['position'] = [base['settings']['position'][0] + args.spacing,
                            *base['settings']['position'][1:]]
    settings['cable_network']['seed'] += 1
    layer = settings['moss_layer']
    layer.update(seed=layer['seed'] + 22, thickness_m=args.thickness,
                 patch_size_m=args.patch_size, fragmentation=args.fragmentation,
                 edge_width_m=max(layer['edge_width_m'], args.thickness * 2.5))
    OUT.mkdir(parents=True, exist_ok=True)
    source = OUT / 'variant.ignis-botany'
    source.write_text(json.dumps(variant, separators=(',', ':')) + '\n')
    prior = {o['id']: o for o in base['source']['organs']}
    changed = sum(prior.get(o['id'], {}).get('path') != o['path']
                  for o in generated['source']['organs'])
    report = dict(original_source=args.source, original_scene=args.scene,
                  variant_seed=args.seed, organs=len(variant['source']['organs']),
                  changed_or_new_curve_count=changed, spacing_m=args.spacing,
                  original_moss=base['settings']['moss_layer'], variant_moss=layer,
                  original_preserved=True)
    # Read the small light object without deserializing another copy of the
    # complete baked mesh scene. Native scene files use this unique root key.
    with (ROOT / args.scene).open('rb') as stream, mmap.mmap(stream.fileno(), 0, access=mmap.ACCESS_READ) as data:
        token = b'"light":'
        start = data.find(token)
        if start < 0:
            raise ValueError('Source scene has no lighting configuration')
        light, _ = json.JSONDecoder().raw_decode(data[start+len(token):start+len(token)+65536].decode())
    if light.get('shadow'):
        shadow = light['shadow']
        shadow['center'][0] += args.spacing/2
        shadow['extent'] += args.spacing/2
    report['presentation_light'] = light
    (OUT / 'recipe.json').write_text(json.dumps(vars(args), indent=2) + '\n')
    print(json.dumps(dict(prepared_source=str(source), changed_or_new_curves=changed)), flush=True)
    return base, variant, report


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--scene', default='artifacts/moss-layer/current.scene.json')
    parser.add_argument('--source', default='artifacts/moss-layer/current.ignis-botany')
    parser.add_argument('--grammar', default='examples/ancestral-study.recipe.json')
    parser.add_argument('--seed', type=int, default=58392)
    parser.add_argument('--thickness', type=float, default=.035)
    parser.add_argument('--patch-size', type=float, default=2.4)
    parser.add_argument('--fragmentation', type=float, default=.45)
    parser.add_argument('--spacing', type=float, default=85)
    parser.add_argument('--prepare-only', action='store_true')
    args = parser.parse_args()
    base, variant, report = prepare(args)
    if args.prepare_only:
        return
    # A large native source can take over a minute to compile synchronously.
    # Extend this authoring request's transport timeout, not a rendering budget.
    import verify_lab
    select = verify_lab.select.select
    verify_lab.select.select = lambda r, w, x, timeout=None: select(r, w, x, max(timeout or 0, 600))
    c = Client(ROOT / 'target/release/ignis', log_path=OUT / 'runtime.log',
               startup_args=('--scene', args.scene))
    try:
        c.request('initialize', dict(protocolVersion='2025-11-25', capabilities={},
                                    clientInfo=dict(name='moss-comparison-authoring', version='1')))
        c.request('notifications/initialized', notification=True)
        started = time.monotonic()
        report['publication'] = c.call('botany', operation=dict(kind='load',
            path='artifacts/moss-comparison/variant.ignis-botany', publish=True))
        report['generation_seconds'] = time.monotonic() - started
        print(json.dumps(dict(compiled_seconds=report['generation_seconds'])), flush=True)
        report['original'] = c.call('botany', operation=dict(kind='inspect_moss_layer', prefix=base['prefix']))
        report['variant'] = c.call('botany', operation=dict(kind='inspect_moss_layer', prefix=variant['prefix']))
        (OUT / 'observations.json').write_text(json.dumps(report, indent=2) + '\n')
        # Expand only the neutral presentation ground, leaving the first tree's
        # instances, geometry, source and material resources intact.
        ground = dict(id='ancestral_ground', geometry=dict(
            positions=[[-100, .035, -100], [args.spacing+100, .035, -100],
                       [-100, .035, 100], [args.spacing+100, .035, 100]],
            triangles=[[0, 2, 1], [1, 2, 3]]))
        c.call('edit_scene', edits=[dict(op='mesh', edit=dict(kind='put_asset', asset=ground))])
        c.call('set_light', light=report['presentation_light'])
        c.call('set_camera', camera=dict(position=[args.spacing/2, 45, 155],
                                        target=[args.spacing/2, 14, 0], fov_degrees=50))
        c.call('save_scene', path='artifacts/moss-comparison/current.scene.json')
        print('Saved comparison scene with both trees', flush=True)
        report['overview'] = c.call('capture', path='artifacts/moss-comparison/overview.png',
                                    width=1600, height=1000)
        for label, offset in [('original', 0), ('variant', args.spacing)]:
            c.call('set_camera', camera=dict(position=[offset+20, 9, 29],
                                            target=[offset, 5, 0], fov_degrees=43))
            c.call('capture', path=f'artifacts/moss-comparison/{label}-base.png', width=1400, height=1000)
        (OUT / 'observations.json').write_text(json.dumps(report, indent=2) + '\n')
    finally:
        c.close()


if __name__ == '__main__':
    main()
