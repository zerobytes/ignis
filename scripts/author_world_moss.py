#!/usr/bin/env python3
"""Prepare a static world of rotated shared tree instances through native MCP.

The script authors a world asset, including its preparation stage, status and
inspection views. It is not a regression or test harness.
"""
import argparse
import copy
import json
import math
from pathlib import Path
from verify_lab import Client, ROOT


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--source', default='artifacts/moss-habitat/habitat.ignis-botany')
    parser.add_argument('--output', default='artifacts/world-moss')
    parser.add_argument('--environment', default='examples/moss-world-environment.json')
    args = parser.parse_args()
    out = ROOT / args.output
    out.mkdir(parents=True, exist_ok=True)
    import verify_lab
    select = verify_lab.select.select
    verify_lab.select.select = lambda r,w,x,t=None: select(r,w,x,max(t or 0,600))
    c=Client(ROOT/'target/release/ignis',log_path=out/'runtime.log')
    try:
        c.request('initialize',dict(protocolVersion='2025-11-25',capabilities={},clientInfo=dict(name='world-moss-authoring',version='1')))
        c.request('notifications/initialized',notification=True)
        initial=c.call('inspect')
        c.call('edit_scene',edits=[dict(op='remove',id=e['id']) for e in initial['scene']['entities']])
        recipe=json.loads((ROOT/args.source).read_text());recipe['version']=34;recipe['prefix']='world_tree'
        recipe['settings']['position']=[0,0,0]
        recipe['settings']['moss_layer']['world']=dict(environment=json.loads((ROOT/args.environment).read_text()),prepared=[])
        source=out/'tree.ignis-botany';source.write_text(json.dumps(recipe,separators=(',',':'))+'\n')
        c.call('botany',operation=dict(kind='load',path=str(source.relative_to(ROOT)),publish=True))
        templates={i['id']:i for i in c.call('inspect_meshes')['instances']}
        targets=[];placements=[]
        for name,position,yaw,scale in [('original',[-28,0,0],0,1),('rotated',[0,0,0],90,.75),('turned',[28,0,0],180,1),('repeated',[0,4,32],0,1)]:
            angle=math.radians(yaw)/2;rotation=[0,math.sin(angle),0,math.cos(angle)]
            ids=[]
            for part in ['wood','leaves']:
                instance=copy.deepcopy(templates[f'world_tree_{part}'])
                instance['id']=f'world_tree_{part}' if name=='original' else f'{name}_{part}'
                instance.update(position=position,rotation=rotation,scale=scale)
                c.call('edit_mesh',edit=dict(kind='put_instance',instance=instance));ids.append(instance['id'])
            environment=None
            if name=='repeated':
                environment=copy.deepcopy(recipe['settings']['moss_layer']['world']['environment'])
                environment['ground_height_m']=4
            targets.append(dict(prefix='world_tree',wood_instance=ids[0],foliage_instance=ids[1],environment=environment))
            placements.append(dict(name=name,position=position,yaw=yaw,scale=scale))
        report=dict(build=initial['build_id'],placements=placements)
        report['pending']=c.call('botany',operation=dict(kind='inspect_world_moss'))
        report['preparation']=c.call('botany',operation=dict(kind='prepare_world_moss',targets=targets))
        report['prepared']=c.call('botany',operation=dict(kind='inspect_world_moss',require_ready=True))
        # A final placement adjustment is an authoring edit. It marks metadata;
        # only the next explicit preparation may replace the coating.
        moved=targets[1];angle=math.radians(120)/2
        instances={i['id']:i for i in c.call('inspect_meshes')['instances']}
        coating=report['preparation']['placements'][1]['coating']
        for identifier in [moved['wood_instance'],moved['foliage_instance'],coating]:
            instance=copy.deepcopy(instances[identifier]);instance['rotation']=[0,math.sin(angle),0,math.cos(angle)]
            c.call('edit_mesh',edit=dict(kind='put_instance',instance=instance))
        report['after_placement_edit']=c.call('botany',operation=dict(kind='inspect_world_moss'))
        report['refresh']=c.call('botany',operation=dict(kind='prepare_world_moss'))
        report['ready']=c.call('botany',operation=dict(kind='inspect_world_moss',require_ready=True))
        ground=dict(id='world_ground',geometry=dict(positions=[[-65,0,-30],[65,0,-30],[-65,0,65],[65,0,65]],triangles=[[0,2,1],[1,2,3]]))
        c.call('edit_scene',edits=[dict(op='mesh',edit=dict(kind='put_asset',asset=ground)),dict(op='mesh',edit=dict(kind='put_instance',instance=dict(id='world_ground',asset='world_ground',position=[0,0,0],rotation=[0,0,0,1],scale=1,color=[.14,.18,.1])))])
        light=dict(direction=[-.45,-.8,-.3],ambient=.22,direct_intensity=1.1,shadow=dict(center=[0,5,12],extent=65,resolution=2048,bias=.0008))
        terrace=dict(id='world_terrace',geometry=dict(positions=[[-15,4,17],[15,4,17],[-15,4,47],[15,4,47]],triangles=[[0,2,1],[1,2,3]]))
        c.call('edit_scene',edits=[dict(op='mesh',edit=dict(kind='put_asset',asset=terrace)),dict(op='mesh',edit=dict(kind='put_instance',instance=dict(id='world_terrace',asset='world_terrace',position=[0,0,0],rotation=[0,0,0,1],scale=1,color=[.14,.18,.1])))])
        c.call('set_light',light=light)
        c.call('set_camera',camera=dict(position=[0,32,112],target=[0,4,10],fov_degrees=43))
        c.call('botany',operation=dict(kind='inspect_world_moss',require_ready=True))
        c.call('save_scene',path=f'{args.output}/current.scene.json')
        c.call('capture',path=f'{args.output}/gallery.png',width=1600,height=1000)
        c.call('set_camera',camera=dict(position=[9,5.5,14],target=[0,1.5,0],fov_degrees=43))
        c.call('capture',path=f'{args.output}/detail.png',width=1500,height=1100)
        c.call('botany',operation=dict(kind='save',prefix='world_tree',path=str(source.relative_to(ROOT))))
        c.call('load_scene',path=f'{args.output}/current.scene.json')
        report['loaded']=c.call('botany',operation=dict(kind='inspect_world_moss',require_ready=True))
        (out/'authoring.json').write_text(json.dumps(report,indent=2)+'\n')
        print(json.dumps(dict(preparation=report['preparation']['placements'],refresh=report['refresh']['placements'],ready_after_load=report['loaded']['ready'])),flush=True)
    finally:
        c.close()


if __name__=='__main__':
    main()
