#!/usr/bin/env python3
"""Author terrain with rigid placements of the approved native rock field via MCP."""
import argparse
import json
from pathlib import Path
from verify_lab import Client, ROOT
from open_earth_walk import init
from author_terrain_workshop import author


def create(args):
    recipe = json.loads(args.source.read_text())
    template = json.loads(args.template.read_text())['settings']
    scale = args.rock_scale
    for key in ('width_meters', 'height_meters', 'depth_meters', 'layer_meters',
                'block_meters', 'relief_meters', 'bevel_meters', 'spacing_meters'):
        template[key] *= scale
    if template.get('edge_wear'):
        for key in ('width_meters', 'period_meters', 'chip_size_meters', 'chip_depth_meters'):
            template['edge_wear'][key] *= scale
    out = ROOT / args.output
    out.mkdir(parents=True, exist_ok=True)
    client = Client(ROOT / 'target/release/ignis', log_path=out / 'placement.log')
    try:
        init(client)
        result = client.call('terrain_workshop', operation=dict(
            kind='derive_reference_walls', recipe=recipe, template=template,
            span_meters=template['width_meters'], probe_meters=args.probe,
            minimum_drop_meters=args.minimum_drop))
        recipe['rocks']['reference_walls'] = result['reference_walls']
        recipe['rocks']['resolution_meters'] = args.resolution
        recipe['rocks']['tile_cells'] = 64
        recipe['materials']['mode'] = 'layer_groups'
        recipe['source']['id'] = 'reference_field_highlands'
        client.call('terrain_workshop', operation=dict(kind='save_recipe',
            path=f'{args.output}/source.ignis-landscape', recipe=recipe))
        (out / 'placement.json').write_text(json.dumps(result, indent=2) + '\n')
        print(f"Authored {len(result['reference_walls']['placements'])} editable wall placements", flush=True)
    finally:
        client.close()
    author(out / 'source.ignis-landscape', args.output, batch_tiles=args.batch_tiles)


if __name__ == '__main__':
    parser = argparse.ArgumentParser()
    parser.add_argument('--source', type=Path, default=ROOT / 'examples/terrain-workshop/highlands.ignis-landscape')
    parser.add_argument('--template', type=Path, default=ROOT / 'examples/terrain-workshop/large-block-cover.recipe.json')
    parser.add_argument('--rock-scale', type=float, default=2)
    parser.add_argument('--probe', type=float, default=3)
    parser.add_argument('--minimum-drop', type=float, default=2)
    parser.add_argument('--resolution', type=float, default=.3)
    parser.add_argument('--batch-tiles',type=int,default=3)
    parser.add_argument('--output', default='artifacts/terrain-workshop/reference-highlands')
    create(parser.parse_args())
