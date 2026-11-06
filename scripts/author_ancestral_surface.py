#!/usr/bin/env python3
"""Author a native ancestral-tree surface snapshot; no geometry or maps generated in Python."""
import argparse
import json
import time
from pathlib import Path
import verify_lab
from verify_lab import Client, ROOT

OUT = ROOT/'artifacts/ancestral-surface'
CONFIG = ROOT/'examples/ancestral-surface.recipe.json'

def profile(config=CONFIG):
    cfg=json.loads(config.read_text())
    material=json.loads((ROOT/cfg['material_recipe']).read_text())
    material['mapping']={'kind':'planar'}
    material['tile_size']=cfg['tile_size_m']
    material['relief']='bump'
    result=dict(material=material,evolution=cfg['evolution'],blend_m=cfg['blend_m'],initial_radius_m=cfg['initial_radius_m'],resolution=cfg['resolution'],diagnostic=False,renewals=[])
    if cfg.get('continuous_frames',False):result['continuous_frames']=True
    if cfg.get('moss') is not None:result['moss']=cfg['moss']
    return result

def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--source',default='artifacts/ancestral-regeneration/ramified-ancestral-study.ignis-botany')
    parser.add_argument('--scene',default='artifacts/ancestral-regeneration/ramified-current.scene.json')
    parser.add_argument('--config',type=Path,default=CONFIG)
    parser.add_argument('--output',type=Path,default=OUT)
    parser.add_argument('--moss-coverage',type=float,help='Override source moss density, from 0 to 1')
    parser.add_argument('--age',type=float,default=180.)
    parser.add_argument('--label',default='adult')
    parser.add_argument('--skip-grid',action='store_true',help='Skip the additional diagnostic-surface extraction')
    parser.add_argument('--review-only',action='store_true',help='Render another age without replacing the current saved asset')
    args=parser.parse_args()
    if not args.label.replace('-','').replace('_','').isalnum():parser.error('label must be alphanumeric')
    out=args.output.resolve();out.mkdir(parents=True,exist_ok=True)
    config=args.config.resolve()
    output_path=str(out.relative_to(ROOT))
    recipe=json.loads((ROOT/args.source).read_text());recipe['version']=max(recipe['version'],20)
    previous_surface=recipe['settings'].get('surface') or {}
    recipe['settings']['surface']=profile(config)
    recipe['settings']['surface']['renewals']=previous_surface.get('renewals',[])
    recipe['settings']['age_years']=args.age
    if args.moss_coverage is not None:
        if not 0<=args.moss_coverage<=1:parser.error('moss coverage requires 0..1')
        recipe['settings']['surface'].setdefault('moss',{})['coverage']=args.moss_coverage
    if recipe['settings']['surface'].get('continuous_frames',False):recipe['version']=max(recipe['version'],22)
    if recipe['settings']['surface'].get('moss') is not None:recipe['version']=max(recipe['version'],23)
    if (recipe['settings']['surface'].get('moss') or {}).get('leaflet_contrast',0)>0:recipe['version']=max(recipe['version'],24)
    if (recipe['settings']['surface'].get('moss') or {}).get('tufts') is not None:recipe['version']=max(recipe['version'],25)
    if (recipe['settings']['surface'].get('moss') or {}).get('granules') is not None:recipe['version']=max(recipe['version'],26)
    if recipe.get('wood_details'):recipe['wood_details']['age_years']=args.age
    # Keep the existing presentation and ground, start a fresh native individual.
    scene=json.loads((ROOT/args.scene).read_text());parts={recipe['prefix']+'_wood',recipe['prefix']+'_leaves'}
    scene['botany']=[]
    scene['meshes']['assets']=[a for a in scene['meshes']['assets'] if a['id'] not in parts]
    scene['meshes']['instances']=[i for i in scene['meshes']['instances'] if i['asset'] not in parts]
    scene['meshes']['objects']=[]
    (out/'stage.scene.json').write_text(json.dumps(scene,separators=(',',':')))
    (out/'candidate.ignis-botany').write_text(json.dumps(recipe,separators=(',',':')))
    original=verify_lab.select.select
    verify_lab.select.select=lambda r,w,x,t=None:original(r,w,x,max(t or 0,600))
    c=Client(ROOT/'target/release/ignis',log_path=out/'runtime.log')
    report=dict(age_years=args.age,source=args.source,geometry_and_maps='native Ignis',artistic_acceptance='pending')
    def capture(name,eye,target,fov):
        c.call('set_camera',camera=dict(position=eye,target=target,fov_degrees=fov))
        c.call('capture',path=f'{output_path}/{args.label}-{name}.png',width=1800,height=1200)
        print('Rendered',name,flush=True)
    try:
        c.request('initialize',dict(protocolVersion='2025-11-25',capabilities={},clientInfo=dict(name='ancestral-surface-authoring',version='1')))
        c.request('notifications/initialized',notification=True)
        c.call('load_scene',path=f'{output_path}/stage.scene.json')
        # Native display prepares shader/device before the expensive tree extraction.
        c.call('capture',path=f'{output_path}/stage.png',width=64,height=64)
        started=time.monotonic()
        report['publication']=c.call('botany',operation=dict(kind='load',path=f'{output_path}/candidate.ignis-botany',publish=True))
        report['generation_seconds']=time.monotonic()-started;print('Published',report['generation_seconds'],flush=True)
        report['surface']=c.call('botany',operation=dict(kind='inspect_surface',prefix=recipe['prefix'],points=[[0,3,6],[3.6,12.8,1],[-4,2.7,5.1]]))
        capture('base',[20,11,33],[0,7,0],45);capture('hero',[3,17,76],[0,16,0],42)
        if not args.review_only:
            c.call('save_scene',path=f'{output_path}/current.scene.json')
            # This input was validated/published natively in a fresh scene. Keep
            # the source without asking Save to re-bake the mesh for sculpt recovery.
            (out/'current.ignis-botany').write_text(json.dumps(recipe,separators=(',',':')))
            c.call('material',operation=dict(kind='save',asset=recipe['prefix']+'_wood',path=f'{output_path}/current.ignis-material'))
        leaves=dict(id=recipe['prefix']+'_leaves',asset=recipe['prefix']+'_leaves',position=[0,-1000,0],rotation=[0,0,0,1],scale=1,color=recipe['settings']['leaf_color'])
        c.call('edit_scene',edits=[dict(op='mesh',edit=dict(kind='put_instance',instance=leaves))])
        capture('knot',[3.2,14,4.5],[3.6,12.8,1],70);capture('trunk',[-12,5,16],[-4,2.7,5.1],32)
        if not args.skip_grid:
            grid=profile(config);grid['diagnostic']=True
            c.call('botany',operation=dict(kind='set_surface',prefix=recipe['prefix'],settings=grid))
            capture('grid',[3.2,14,4.5],[3.6,12.8,1],70)
        report['build']=c.call('inspect')['build_id']
        (out/f'{args.label}-observations.json').write_text(json.dumps(report,indent=2)+'\n')
    finally:
        c.close()
        (out/'candidate.ignis-botany').unlink(missing_ok=True)
        (out/'stage.png').unlink(missing_ok=True)

if __name__=='__main__':main()
