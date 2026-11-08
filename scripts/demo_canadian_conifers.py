#!/usr/bin/env python3
"""Stage an authored conifer in the native renderer; no offline render substitute."""
import argparse
import json
from pathlib import Path
from verify_lab import Client, ROOT


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--variant',type=int,choices=[0,1,2],default=0)
    parser.add_argument('--overview',action='store_true',help='Stage the three derived LOD1 previews together')
    args=parser.parse_args()
    prefix=f'canadian_spruce_{args.variant}'
    out=ROOT/'artifacts/canadian-conifers'
    c=Client(ROOT/'target/release/ignis',log_path=out/'presentation-runtime.log')
    try:
        c.request('initialize',{'protocolVersion':'2025-11-25','capabilities':{},'clientInfo':{'name':'canadian-conifer-presentation','version':'1'}})
        c.request('notifications/initialized',notification=True)
        if args.overview:
            scene=json.loads((out/'empty.scene.json').read_text())
            scene['botany']=[]
            scene['meshes']=dict(assets=[],instances=[])
            for i in range(3):
                tree=f'canadian_spruce_{i}'
                pack=json.loads((out/(tree+'.ignis-botany-lods')).read_text())
                parts=['wood','leaves','flowers','green_fruit','ripe_fruit']
                geometry=pack['levels'][0]['geometry']
                if len(geometry)!=len(parts):raise RuntimeError('Unsupported botanical part layout')
                for part,g in zip(parts,geometry):
                    ident=tree+'_'+part
                    scene['meshes']['assets'].append(dict(id=ident,geometry=g,shading='smooth'))
                    scene['meshes']['instances'].append(dict(id=ident,asset=ident,position=[(i-1)*7,0,0],rotation=[0,0,0,1],scale=1,color=[1,1,1]))
            (out/'overview-input.scene.json').write_text(json.dumps(scene,separators=(',',':')))
            c.call('load_scene',path='artifacts/canadian-conifers/overview-input.scene.json')
            for i in range(3):
                for part in ['wood','leaves']:
                    tree=f'canadian_spruce_{i}'
                    c.call('material',operation=dict(kind='load',asset=tree+'_'+part,path=f'assets/botany/canadian-conifers/{tree}_{part}.ignis-material'))
            prefix='overview-lod1'
        else:
            c.call('load_scene',path=f'artifacts/canadian-conifers/{prefix}.scene.json')
        floor=dict(id='conifer_ground',geometry=dict(positions=[[-100,-.025,-100],[100,-.025,-100],[-100,-.025,100],[100,-.025,100]],triangles=[[0,2,1],[1,2,3]]))
        instance=dict(id='conifer_ground',asset='conifer_ground',position=[0,0,0],rotation=[0,0,0,1],scale=1,color=[.24,.30,.13])
        c.call('edit_scene',edits=[dict(op='mesh',edit=dict(kind='put_asset',asset=floor)),dict(op='mesh',edit=dict(kind='put_instance',instance=instance))])
        c.call('set_light',light=dict(direction=[.65,-.8,-.4],ambient=.25,direct_intensity=1.15,direct_color=[1.,.97,.90],
            environment=dict(sky=[.46,.62,.82],horizon=[.58,.65,.57],ground=[.18,.22,.08],axis=[0,1,0],intensity=.35),
            atmosphere=dict(density=.0003,reduce_details=False,color=[.56,.70,.84],sun_color=[1.,.90,.74],sun_strength=.06,
                layers=dict(sky_color=[.56,.73,.90],mountain_color=[.56,.70,.84],detail_start=2000,detail_end=6000,influence=0)),
            shadow=dict(center=[0,4.5,0],extent=8,resolution=2048,bias=.0003,receiver_plane_bias=True)))
        c.call('set_camera',camera=dict(position=[21,12,36] if args.overview else [11,6,16],target=[0,4.2,0],fov_degrees=38))
        c.call('save_scene',path=f'artifacts/canadian-conifers/{prefix}-hero.scene.json')
        c.call('capture',path=f'artifacts/canadian-conifers/{prefix}-hero.png',width=1600,height=1600)
        print('Native presentation captured',prefix,flush=True)
    finally:c.close()

if __name__=='__main__':main()
