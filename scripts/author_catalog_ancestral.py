#!/usr/bin/env python3
"""Prepare the approved ancestral specimens as separate editable catalog scenes."""
import argparse
import copy
import hashlib
import json
from pathlib import Path
from verify_lab import Client, ROOT

SPECIMENS = [
 ('ancestral-white', 'Ancestral tree — Original white crown', 'artifacts/moss-layer/current.ignis-botany'),
 ('ancestral-white-41', 'Ancestral tree — White crown, individual 41', 'artifacts/species/ancestral/individual_0.ignis-botany'),
 ('ancestral-white-42', 'Ancestral tree — White crown, individual 42', 'artifacts/species/ancestral/individual_1.ignis-botany'),
 ('ancestral-blue-lilac', 'Ancestral tree — Blue-lilac crown', 'artifacts/species/ancestral-colors/blue_lilac_43.ignis-botany'),
 ('ancestral-wine', 'Ancestral tree — Wine crown', 'artifacts/species/ancestral-colors/wine_44.ignis-botany'),
 ('ancestral-pink', 'Ancestral tree — Pink crown', 'artifacts/species/ancestral-colors/pink_45.ignis-botany'),
]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--only')
    args = parser.parse_args()
    out = ROOT / 'artifacts/catalog-ancestral'
    out.mkdir(parents=True, exist_ok=True)
    import verify_lab
    select = verify_lab.select.select
    verify_lab.select.select = lambda r,w,x,t=None: select(r,w,x,max(t or 0,600))
    catalog=ROOT.parent/'ignis-catalog'
    plan=json.loads((catalog/'recipes/ancestral/authoring.json').read_text())
    environment=plan['world_environment']
    habitat=plan['moss_habitat']
    material=plan['moss_material']
    c = Client(ROOT/'target/release/ignis', log_path=out/'authoring-runtime.log')
    try:
        c.request('initialize',dict(protocolVersion='2025-11-25',capabilities={},clientInfo=dict(name='ancestral-catalog-authoring',version='1')))
        c.request('notifications/initialized',notification=True)
        build = c.call('inspect')['build_id']
        for slug, name, original in SPECIMENS:
            if args.only and args.only != slug:
                continue
            destination = out/slug
            destination.mkdir(exist_ok=True)
            original_bytes = (ROOT/original).read_bytes()
            pinned=next(v for v in plan['variants'] if v['id']=='ignis.mesh.tree.'+slug)
            if hashlib.sha256(original_bytes).hexdigest()!=pinned['original_sha256']:
                raise ValueError('Original tree source differs from the catalog authoring snapshot')
            source = json.loads(original_bytes)
            source['version'] = 34
            source['settings']['position'] = [0,0,0]
            source['settings']['moss_layer'] = dict(coverage=.3,seed=38491,patch_size_m=2.4,
                fragmentation=.45,thickness_m=.1,edge_width_m=.0875,edge_darkening=.4,
                textured=True,resolution=1024,material=copy.deepcopy(material),
                relief=dict(scale_m=.17,strength=.8,mesh_edge_m=.075,size_variation=.35,height_variation=.25,fullness=1.1),
                habitat=copy.deepcopy(habitat),world=dict(environment=environment,prepared=[]))
            path = destination/'source.ignis-botany'
            path.write_text(json.dumps(source,separators=(',',':'))+'\n')
            prefix = source['prefix']
            c.call('generate',recipe=dict(width=16,depth=14,seed=42,obstacles=0))
            entities = c.call('inspect')['scene']['entities']
            c.call('edit_scene',edits=[dict(op='remove',id=e['id']) for e in entities])
            print(f'{slug}: building complete tree',flush=True)
            if slug in ['ancestral-white-41','ancestral-white-42']:
                profile=json.loads((catalog/'recipes/ancestral/ancestral.ignis-species').read_text())
                profile['settings']['moss_layer']=copy.deepcopy(source['settings']['moss_layer'])
                profile['settings']['leaf_color']=[.86,.88,.83]
                profile['settings']['leaf_pattern']=None
                compiled=c.call('botany',operation=dict(kind='generate_individual',profile=profile,prefix=prefix,seed=int(slug.rsplit('-',1)[-1]),age_years=180,position=[0,0,0]))
            else:
                compiled = c.call('botany',operation=dict(kind='load',path=str(path.relative_to(ROOT)),publish=True))
            print(f'{slug}: preparing world coating',flush=True)
            prepared = c.call('botany',operation=dict(kind='prepare_world_moss'))
            ready = c.call('botany',operation=dict(kind='inspect_world_moss',require_ready=True))
            c.call('botany',operation=dict(kind='save',prefix=prefix,path=str(path.relative_to(ROOT))))
            bounds = compiled['compiled']
            lo,hi = bounds['bounds_min'],bounds['bounds_max']
            center = [(a+b)/2 for a,b in zip(lo,hi)]
            span = max(b-a for a,b in zip(lo,hi))
            c.call('set_camera',camera=dict(position=[center[0]+span*.22,center[1]+span*.12,center[2]+span*1.6],target=center,fov_degrees=40))
            c.call('set_light',light=dict(direction=[-.6275,-.6428,-.4394],ambient=.14,direct_intensity=1.1,
                direct_color=[1,.96,.9],environment=dict(sky=[.52,.64,.78],horizon=[.65,.67,.53],ground=[.1,.16,.04],axis=[0,1,0],intensity=.22),
                shadow=dict(center=center,extent=min(256,span*.65),resolution=2048,bias=.0008)))
            c.call('save_scene',path=str((destination/'tree.scene.json').relative_to(ROOT)))
            c.call('capture',path=str((destination/'thumbnail.png').relative_to(ROOT)),width=640,height=640)
            record=dict(id=f'ignis.mesh.tree.{slug}',name=name,prefix=prefix,build=build,
                generation='current-species-seed' if slug in ['ancestral-white-41','ancestral-white-42'] else 'original-organ-graph',
                original=original,original_sha256=hashlib.sha256(original_bytes).hexdigest(),
                source_sha256=hashlib.sha256(path.read_bytes()).hexdigest(),compiled=compiled,
                preparation=prepared,ready=ready,meshes=c.call('inspect_meshes'),
                scene=str((destination/'tree.scene.json').relative_to(ROOT)),source=str(path.relative_to(ROOT)))
            (destination/'authoring.json').write_text(json.dumps(record,indent=2)+'\n')
            print(json.dumps(dict(asset=slug,ready=ready['ready'],compiled=compiled['compiled'])),flush=True)
    finally:
        c.close()


if __name__ == '__main__':
    main()
