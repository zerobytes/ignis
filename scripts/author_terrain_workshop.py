#!/usr/bin/env python3
"""Author/inspect editable terrain workflow recipes using native MCP operations."""
import argparse
import copy
import json
import math
from pathlib import Path
from verify_lab import Client, ROOT
from open_earth_walk import init

def author(path, output, inspect_only=False, batch_tiles=None):
    recipe=json.loads(path.read_text())
    out=ROOT/output
    out.mkdir(parents=True, exist_ok=True)
    c=Client(ROOT/'target/release/ignis',log_path=out/'author.log')
    try:
        init(c)
        description=c.call('terrain_workshop',operation=dict(kind='describe'))
        report=c.call('terrain_workshop',operation=dict(kind='inspect',recipe=recipe))
        (out/'inspection.json').write_text(json.dumps(report,indent=2)+'\n')
        print(json.dumps(report),flush=True)
        c.call('terrain_workshop',operation=dict(kind='save_recipe',path=f'{output}/source.ignis-landscape',recipe=recipe))
        if inspect_only:
            print(json.dumps(description),flush=True)
            return
        c.call('generate',recipe=dict(width=30,depth=30,seed=221,obstacles=0))
        scene=c.call('inspect')['scene']
        player=copy.deepcopy(next(e for e in scene['entities'] if e['id']=='player'))
        extent=[v*recipe['patch']['spacing_meters'] for v in recipe['patch']['cells']]
        query=c.call('terrain_workshop',operation=dict(kind='sample_surface',recipe=recipe,points=[[extent[0]/2,extent[1]/2]]))
        height=query['samples'][0]['position'][1]
        anchor=recipe['patch']['origin']
        anchor_local=[int(c)*1024+v for c,v in zip(anchor['cell'],anchor['offset'])]
        player['transform']['position']=[anchor_local[0]+extent[0]/2,height+.85,anchor_local[2]+extent[1]/2]
        player['footsteps']=None
        edits=[dict(op='remove',id=e['id']) for e in scene['entities'] if e['id']!='player']+[dict(op='upsert',entity=player)]
        c.call('edit_scene',edits=edits)
        publication=dict(recipe=recipe,prefix='landscape',anchor=anchor,frame_origin=dict(cell=['0','0','0'],offset=[0,0,0]),domain=dict(kind='plane'),collision=True,replace_existing=False)
        if batch_tiles:
            if not recipe.get('rocks') or batch_tiles < 1:
                raise ValueError('Batch authoring requires volume rocks and a positive tile span')
            side=recipe['rocks']['tile_cells']
            interval=recipe['rocks']['resolution_meters']
            counts=[math.ceil(math.ceil(e/interval)/side) for e in extent]
            batches=[]
            for z in range(0,counts[1],batch_tiles):
                for x in range(0,counts[0],batch_tiles):
                    candidate=dict(publication)
                    candidate['prefix']=f'landscape_b{len(batches)}'
                    candidate['tile_window']=dict(minimum=[x,z],maximum=[min(x+batch_tiles,counts[0]),min(z+batch_tiles,counts[1])])
                    batch=c.call('terrain_workshop',operation=dict(kind='publish',publication=candidate))
                    batches.append(batch)
                    print(f'Authored tile batch {len(batches)}: {candidate["tile_window"]}',flush=True)
            result=dict(batches=batches,totals={key:sum(b['terrain'][key] for b in batches) for key in ('vertices','triangles','instances','texture_samples')},shared_full_source=True)
        else:
            result=c.call('terrain_workshop',operation=dict(kind='publish',publication=publication))
        (out/'publication.json').write_text(json.dumps(result,indent=2)+'\n')
        print(json.dumps(result),flush=True)
        wide=max(extent)
        center=[anchor_local[0]+extent[0]/2,height,anchor_local[2]+extent[1]/2]
        camera=dict(position=[center[0]+wide*.9,center[1]+wide*.7,center[2]-wide],target=center,fov_degrees=52)
        c.call('set_light',light=dict(direction=[.6,-.8,.3],ambient=.3,direct_intensity=1.0,direct_color=[1,.96,.91]))
        c.call('set_camera',camera=camera)
        c.call('save_scene',path=f'{output}/world.scene.json')
        c.call('capture',path=f'{output}/overview.png',width=1600,height=1000)
        if recipe.get('rocks'):
            c.call('set_camera',camera=dict(position=[center[0]+24,center[1]+18,center[2]-38],target=[center[0],center[1]-2,center[2]],fov_degrees=58))
            c.call('capture',path=f'{output}/detail.png',width=1600,height=1000)
        print(f'Authored {output}/world.scene.json',flush=True)
    finally:
        c.close()

if __name__=='__main__':
    parser=argparse.ArgumentParser()
    parser.add_argument('--recipe',type=Path,default=ROOT/'examples/terrain-workshop/valley.ignis-landscape')
    parser.add_argument('--output',default='artifacts/terrain-workshop/valley')
    parser.add_argument('--inspect',action='store_true')
    parser.add_argument('--batch-tiles',type=int)
    args=parser.parse_args()
    author(args.recipe,args.output,args.inspect,args.batch_tiles)
