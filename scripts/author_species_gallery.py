#!/usr/bin/env python3
"""Author a native gallery of independent trees from one reusable species file."""
import argparse
import json
import math
from pathlib import Path
import time
from verify_lab import Client, ROOT


def capture_isolated(c,prefix,out,view_config,label):
    """Author inspection views without changing the saved tree or gallery."""
    instances=c.call('inspect_meshes')['instances']
    changed=[]
    for instance in instances:
        if instance['id'].startswith(prefix+'_') or instance['id']=='inspection_ground':
            continue
        moved=json.loads(json.dumps(instance))
        moved['position']=[instance['position'][0]+5000,instance['position'][1],instance['position'][2]+5000]
        changed.append(instance)
        c.call('edit_scene',edits=[dict(op='mesh',edit=dict(kind='put_instance',instance=moved))])
    ground=dict(id='inspection_ground',geometry=dict(positions=[[-100,-.025,50],[100,-.025,50],[-100,-.025,280],[100,-.025,280]],triangles=[[0,2,1],[1,2,3]]))
    c.call('edit_scene',edits=[dict(op='mesh',edit=dict(kind='put_asset',asset=ground)),dict(op='mesh',edit=dict(kind='put_instance',instance=dict(id='inspection_ground',asset='inspection_ground',position=[0,0,0],rotation=[0,0,0,1],scale=1,color=[.18,.23,.12])))])
    captures={}
    try:
        c.call('set_light',light=view_config['light'])
        for name,camera in view_config['views'].items():
            c.call('set_camera',camera=camera)
            path=str((out/f'{label}-{name}.png').relative_to(ROOT))
            captures[name]=c.call('capture',path=path,width=view_config['width'],height=view_config['height'])
        if view_config.get('detail_pick'):
            detail=view_config['detail_pick']
            c.call('set_camera',camera=view_config['views'][detail['view']])
            hit=c.call('pick_editor_mesh',x=detail['x'],y=detail['y'],width=view_config['width'],height=view_config['height'])['hit']
            if not hit or hit['instance']!=prefix+'_moss_layer':
                raise ValueError('The configured coating close-up must pick the selected moss layer')
            ray=[a-b for a,b in zip(view_config['views'][detail['view']]['position'],hit['position'])];length=math.sqrt(sum(v*v for v in ray))
            camera=dict(position=[a+n/length*detail['distance_m'] for a,n in zip(hit['position'],ray)],target=hit['position'],fov_degrees=45)
            light=json.loads(json.dumps(view_config['light']))
            light['shadow']['center']=hit['position'];light['shadow']['extent']=4
            c.call('set_light',light=light);c.call('set_camera',camera=camera)
            captures['moss_detail']=c.call('capture',path=str((out/f'{label}-moss-detail.png').relative_to(ROOT)),width=view_config['width'],height=view_config['height'])
            captures['moss_detail']['inspection_hit']=hit;captures['moss_detail']['inspection_camera']=camera;captures['moss_detail']['inspection_light']=light
            c.call('set_light',light=view_config['light'])
        foliage=next(i for i in instances if i['id']==prefix+'_leaves')
        neutral=json.loads(json.dumps(foliage));neutral['color']=[.86,.88,.83]
        c.call('edit_scene',edits=[dict(op='mesh',edit=dict(kind='put_instance',instance=neutral))])
        try:
            c.call('set_camera',camera=view_config['views']['front'])
            captures['neutral']=c.call('capture',path=str((out/f'{label}-neutral.png').relative_to(ROOT)),width=view_config['width'],height=view_config['height'])
        finally:
            c.call('edit_scene',edits=[dict(op='mesh',edit=dict(kind='put_instance',instance=foliage))])
    finally:
        c.call('edit_scene',edits=[dict(op='mesh',edit=dict(kind='remove_instance',id='inspection_ground')),dict(op='mesh',edit=dict(kind='remove_asset',id='inspection_ground'))])
        if changed:c.call('edit_scene',edits=[dict(op='mesh',edit=dict(kind='put_instance',instance=i)) for i in changed])
    (out/f'{label}-views.json').write_text(json.dumps(dict(prefix=prefix,configuration=view_config,captures=captures),indent=2)+'\n')
    return captures


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--profile',default='examples/species/broadleaf.ignis-species')
    parser.add_argument('--seeds',type=int,nargs='+',default=[41,42,43])
    parser.add_argument('--age',type=float,default=50)
    parser.add_argument('--spacing',type=float,default=20)
    parser.add_argument('--output',default='artifacts/species/broadleaf')
    parser.add_argument('--palette',type=Path,help='JSON variants with seed, prefix and leaf appearance settings')
    parser.add_argument('--keep-scene',help='Load and preserve this scene before adding new individuals')
    parser.add_argument('--row-z',type=float,default=0,help='Depth of the new gallery row')
    parser.add_argument('--branches-of',help='Capture this new individual without foliage, without changing the saved scene')
    parser.add_argument('--isolated-prefix',help='Capture this individual alone using --inspection-views')
    parser.add_argument('--inspection-views',type=Path,help='Recorded camera/light configuration for isolated inspection')
    parser.add_argument('--inspect-coatings',action='store_true',help='Record native coating area and offset metadata')
    parser.add_argument('--open',action='store_true',help='Open this gallery in a separate navigable window')
    args=parser.parse_args()
    out=ROOT/args.output;out.mkdir(parents=True,exist_ok=True)
    # Large authored species can take over a minute in the native volume baker.
    import verify_lab
    select=verify_lab.select.select
    verify_lab.select.select=lambda r,w,x,t=None:select(r,w,x,max(t or 0,600))
    c=Client(ROOT/'target/release/ignis',log_path=out/'runtime.log')
    reports=[]
    try:
        c.request('initialize',dict(protocolVersion='2025-11-25',capabilities={},clientInfo=dict(name='species-gallery-authoring',version='1')))
        c.request('notifications/initialized',notification=True)
        if args.keep_scene:
            c.call('load_scene',path=args.keep_scene)
        else:
            initial=c.call('inspect')
            c.call('edit_scene',edits=[dict(op='remove',id=e['id']) for e in initial['scene']['entities']])
        variants=json.loads((ROOT/args.palette).read_text())['variants'] if args.palette else [dict(seed=s,prefix=f'individual_{i}') for i,s in enumerate(args.seeds)]
        if args.branches_of and not any(v['prefix']==args.branches_of for v in variants):
            parser.error('--branches-of must name an individual in the new gallery row')
        if args.isolated_prefix and (not args.inspection_views or not any(v['prefix']==args.isolated_prefix for v in variants)):
            parser.error('--isolated-prefix requires --inspection-views and a matching new individual')
        profile=json.loads((ROOT/args.profile).read_text())
        bounds=[]
        for i,variant in enumerate(variants):
            seed=variant['seed'];prefix=variant['prefix'];x=(i-(len(variants)-1)/2)*args.spacing
            individual_profile=json.loads(json.dumps(profile))
            for key in ['leaf_color','leaf_pattern']:
                if key in variant:individual_profile['settings'][key]=variant[key]
            started=time.monotonic()
            result=c.call('botany',operation=dict(kind='generate_individual',profile=individual_profile,prefix=prefix,seed=seed,age_years=args.age,position=[x,0,args.row_z]))
            reports.append(dict(seed=seed,prefix=prefix,seconds=time.monotonic()-started,**result))
            if args.inspect_coatings and individual_profile['settings'].get('moss_layer'):
                reports[-1]['coating']=c.call('botany',operation=dict(kind='inspect_moss_layer',prefix=prefix))
            bounds.append((result['compiled']['bounds_min'],result['compiled']['bounds_max']))
            c.call('botany',operation=dict(kind='save',prefix=prefix,path=f'{args.output}/{prefix}.ignis-botany'))
            print(json.dumps(dict(seed=seed,individual=result['individual'],compiled=result['compiled'])),flush=True)
        lo=[min(b[0][j] for b in bounds) for j in range(3)]
        hi=[max(b[1][j] for b in bounds) for j in range(3)]
        width=hi[0]-lo[0];height=hi[1]-lo[1];center=[(lo[j]+hi[j])/2 for j in range(3)]
        distance=max(width*.85,height*1.5,20)
        ground_id='palette_ground' if args.keep_scene else 'species_ground'
        ground_z=lo[2]-100 if args.keep_scene else lo[2]-20
        ground=dict(id=ground_id,geometry=dict(positions=[[lo[0]-20,-.03,ground_z],[hi[0]+20,-.03,ground_z],[lo[0]-20,-.03,hi[2]+20],[hi[0]+20,-.03,hi[2]+20]],triangles=[[0,2,1],[1,2,3]]))
        c.call('edit_scene',edits=[dict(op='mesh',edit=dict(kind='put_asset',asset=ground)),dict(op='mesh',edit=dict(kind='put_instance',instance=dict(id=ground_id,asset=ground_id,position=[0,0,0],rotation=[0,0,0,1],scale=1,color=[.18,.23,.12])))])
        gallery_light=dict(direction=[-.45,-.8,-.3],ambient=.22,direct_intensity=1.1,shadow=dict(center=center,extent=min(256,max(width*.6,height,20)),resolution=2048,bias=.0008))
        c.call('set_light',light=gallery_light)
        eye=[center[0],center[1]+height*.2,center[2]+distance]
        c.call('set_camera',camera=dict(position=eye,target=center,fov_degrees=45))
        c.call('save_scene',path=f'{args.output}/current.scene.json')
        reports.append(dict(camera=dict(eye=eye,target=center,fov=45)))
        capture=c.call('capture',path=f'{args.output}/gallery.png',width=1600,height=1000)
        (out/'observations.json').write_text(json.dumps(dict(profile=args.profile,retained_scene=args.keep_scene,individuals=reports,capture=capture),indent=2)+'\n')
        if args.isolated_prefix:
            views=json.loads((ROOT/args.inspection_views).read_text())
            capture_isolated(c,args.isolated_prefix,out,views,'wine')
            c.call('set_light',light=gallery_light)
        if args.branches_of:
            item=next(r for r in reports if r.get('prefix')==args.branches_of)
            source=json.loads((out/f'{args.branches_of}.ignis-botany').read_text())
            source['settings']['leaf_density']=0
            temporary=out/'branch-inspection-source.ignis-botany'
            temporary.write_text(json.dumps(source,separators=(',',':')))
            try:
                c.call('botany',operation=dict(kind='load',path=str(temporary.relative_to(ROOT)),publish=True))
                a=item['compiled']['bounds_min'];b=item['compiled']['bounds_max']
                target=[(a[j]+b[j])/2 for j in range(3)]
                span=max(b[j]-a[j] for j in range(3));rise=b[1]-a[1]
                detail_eye=[target[0]+span*.65,target[1]+rise*.2,target[2]+span*.95]
                c.call('set_camera',camera=dict(position=detail_eye,target=target,fov_degrees=45))
                c.call('capture',path=f'{args.output}/branches.png',width=1200,height=1200)
            finally:
                temporary.unlink(missing_ok=True)
    finally:
        c.close()
    if args.open:
        entry=Path('/Applications/Ignis.app/Contents/MacOS/ignis')
        viewer=Client(entry if entry.is_file() else ROOT/'target/release/ignis',window=True,detached=True,log_path=out/'window.log',startup_args=('--scene',f'{args.output}/current.scene.json','--continuous'))
        try:
            viewer.request('initialize',dict(protocolVersion='2025-11-25',capabilities={},clientInfo=dict(name='species-gallery-viewer',version='1')))
            viewer.request('notifications/initialized',notification=True)
            actor=dict(id='species_viewer',name='Species inspection',body='player',color=[1,.5,.08],transform=dict(position=[eye[0],eye[1]-.65,eye[2]],size=[.7,1.6,.7]),character_controller=dict(max_slope_degrees=45,slide_slope_degrees=50,offset=.01,snap_distance=.2))
            viewer.call('edit_scene',edits=[dict(op='upsert',entity=actor)])
            delta=[b-a for a,b in zip(eye,center)]
            viewer.call('set_player_view',view=dict(actor=actor['id'],mode='first_person',eye_height=1.45,fov_degrees=45,yaw_degrees=math.degrees(math.atan2(delta[0],-delta[2])),pitch_degrees=math.degrees(math.atan2(delta[1],math.hypot(delta[0],delta[2])))))
            viewer.call('set_inspection_flight',config=dict(speed=8,fast_speed=35,follow_pitch=True,near_clip=.05))
            viewer.call('play');viewer.call('set_viewport_performance',settings=dict(enabled=True,vsync=False))
            info=dict(pid=viewer.process.pid,scene=f'{args.output}/current.scene.json',flight=viewer.call('inspect_inspection_flight'))
            (out/'window.json').write_text(json.dumps(info,indent=2)+'\n');print(json.dumps(info),flush=True)
        except BaseException:
            viewer.close();raise
        else:
            viewer.process.stdin.close();viewer.process.stdout.close();viewer.log.close()


if __name__=='__main__':
    main()
