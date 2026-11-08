#!/usr/bin/env python3
"""Author original conical Canadian spruce sources through native Ignis botany.

Python writes organ curves only. Native compilers own meshes, growth and LODs.
Reference and authored assumptions: docs/canadian-conifers.md.
"""
import argparse
import gzip
import hashlib
import shutil
import json
import math
from pathlib import Path
import botany_math as b
from botany_exemplars import Builder, curved, radius_at
from genshin_birch import sample, layer
from verify_lab import Client, ROOT

DEST = ROOT / 'assets/botany/canadian-conifers'
OUT = ROOT / 'artifacts/canadian-conifers'


def graph(cfg, variant, index):
    seed = cfg['seed'] + index * 1009
    x = Builder(variant['name'], seed)
    x.axis_samples = cfg['axis_samples']
    h, reach = variant['height_m'], variant['radius_m']
    lean = variant['lean']
    curved(x, 'trunk', None, 0., (lean[0], h, lean[1]), b.UP,
           variant['trunk_radius_m'], end_direction=b.UP, tip=.035,
           arch=0., noise=.018, taper=1.28)

    def needles(host, count, phase, factor=1., start=.025, end=.975):
        for k in range(count):
            ident = f'{host}/n{k:03d}'
            u = start + (end-start) * (k + .5) / count
            f = x.sample(host, u)
            a = phase + k * 2.39996323
            lateral = b.add(b.mul(f.n, math.cos(a)), b.mul(f.b, math.sin(a)))
            direction = b.unit(b.add(b.mul(lateral, .93), b.mul(f.t, .36)))
            normal = b.normal_to(direction, b.UP)
            normal = b.rotate(normal, b.mul(direction, .75 * (b.uniform(seed,ident,'roll')-.5)))
            length = cfg['needle_length_m'] * factor * (.72 + .5*b.uniform(seed,ident,'size'))
            # Foliage has no children: explicit curved centreline avoids an unnecessary
            # numerical integrator for every short, nearly straight needle.
            midpoint = b.add(f.p, b.add(b.mul(direction, length*.5), (0.,length*.025,0.)))
            organ = dict(id=ident,parent=host,insertion=u,path=[f.p,midpoint,b.add(f.p,b.mul(direction,length))],normal=normal,
                         shape=dict(kind='blade',width=cfg['needle_width_m']*factor,thickness=.00028,
                                    fold=.38,cup=.025,outline=dict(kind='strip',base_power=.18,tip_power=.65)),
                         birth=0.,duration=.7,density=850.,young=2e7,shear=8e6)
            x.organs.append(organ)

    def spray(host, angle, size, level):
        # Lateral twigs form irregular feathered fans; different fans overlap in 3D.
        for j in range(cfg['twig_pairs']):
            u = .12 + .82*j/(cfg['twig_pairs']-1)
            f = x.sample(host, u)
            for side in [-1,1]:
                ident=f'{host}/t{j:02d}_{side}'
                a=angle+side*(.60+.44*(1-u))+.13*(b.uniform(seed,ident,'yaw')-.5)
                length=size*(.18+.24*(1-u))*(.82+.3*b.uniform(seed,ident,'reach'))
                direction=b.unit((math.cos(a),-.48+.96*b.uniform(seed,ident,'tilt'),math.sin(a)))
                end=b.add(f.p,b.mul(direction,length))
                end=b.add(end,(0.,size*.065*(b.uniform(seed,ident,'height')-.4),0.))
                curved(x,ident,host,u,end,direction,min(.0038,max(.0013,radius_at(x,host,u)*.40)),
                       end_direction=(math.cos(a)*.65,.7,math.sin(a)*.65),tip=.32,
                       arch=-.018*size,noise=.012*size,taper=1.2)
                x.by_id[ident]['connection']='sheath'
                needles(ident,cfg['needles_per_twig'],a,factor=.62+.38*(1-level))
        needles(host,32,angle,factor=.8)

    for j in range(cfg['primary_branches']):
        v=j/(cfg['primary_branches']-1)
        ident=f'b{j:02d}'
        u=variant['crown_base']+(.965-variant['crown_base'])*v
        u+=.004*(b.uniform(seed,ident,'height')-.5)
        f=x.sample('trunk',u)
        a=variant['phase']+j*2.39996323+.17*(b.uniform(seed,ident,'phase')-.5)
        length=reach*(1-v)**variant['cone_power']*(.90+.18*b.uniform(seed,ident,'length'))+.065
        radius=min(radius_at(x,'trunk',u)*.27,.044*(1-.83*v))
        end=b.add(f.p,(length*math.cos(a),-length*.055+v*.12,length*math.sin(a)))
        curved(x,ident,'trunk',u,end,(math.cos(a),.12,math.sin(a)),radius,
               end_direction=(math.cos(a)*.65,.55,math.sin(a)*.65),tip=.13,
               arch=-length*.065,noise=.022*length,taper=1.22)
        x.by_id[ident]['connection']='sheath'
        spray(ident,a,length,v)
        # Four basal forks extend the apparent tier around the trunk, without
        # increasing the living grammar's independent primary-site count.
        for side in [-2,-1,1,2]:
            arm=f'{ident}/arm{side}';q=.13;root=x.sample(ident,q)
            aa=a+side*(.62+.08*b.uniform(seed,arm,'yaw'))
            al=length*(.80+.08*b.uniform(seed,arm,'reach'))
            endpoint=b.add(root.p,(al*math.cos(aa),-.065*al+side*(h/cfg['primary_branches'])*.17+length*.05*(b.uniform(seed,arm,'lift')-.5),al*math.sin(aa)))
            curved(x,arm,ident,q,endpoint,(math.cos(aa),.07,math.sin(aa)),max(.0014,radius*.48),
                   end_direction=(math.cos(aa)*.65,.65,math.sin(aa)*.65),tip=.18,
                   arch=-length*.04,noise=.018*length,taper=1.3)
            x.by_id[arm]['connection']='sheath'
            spray(arm,aa,al,v)
    # Real needles attached directly along the exposed leader, no extra site axes.
    needles('trunk',240,variant['phase'],factor=.55,start=.91,end=.999)
    r=x.recipe(variant['id'],bark_color=[1.,1.,1.],leaf_color=[1.,1.,1.])
    r['version']=r['source']['version']=7
    r['settings'].update(blade_samples=cfg['blade_samples'],sides=cfg['sides'])
    return r


def materials(seed):
    common=dict(seed=seed%65536,unique_instances=False,plane='xy',normal_filter='pixel',view_steps=8,shadow_steps=2)
    return dict(
        wood=dict(common,tile_size=[1.,1.],base=sample([.11,.085,.055],.95),height_m=.003,relief='bump',layers=[
            layer('ridged',[24,3],[.28,.23,.16],seed+1,strength=.65,warp=.38),
            layer('noise',[60,45],[.055,.052,.04],seed+2,strength=.35)]),
        leaves=dict(common,tile_size=[1.2,1.2],base=sample([.028,.10,.041],.86,transmission=.12),height_m=.00015,relief='bump',layers=[
            layer('noise',[4,5],[.10,.27,.075],seed+3,strength=.85,warp=.36),
            layer('noise',[27,20],[.065,.18,.085],seed+4,strength=.36)]))


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--restore',action='store_true',help='Restore native JSON sources from the tracked lossless archives')
    parser.add_argument('--only',nargs='+',choices=['canadian_spruce_0','canadian_spruce_1','canadian_spruce_2'])
    args=parser.parse_args()
    cfg=json.loads((ROOT/'examples/canadian-conifers.recipe.json').read_text())
    if args.restore:
        manifest=json.loads((DEST/'library.json').read_text())
        for entry in manifest['entries']:
            if args.only and entry['id'] not in args.only:continue
            target=DEST/entry['path']
            with gzip.open(DEST/entry['source_archive'],'rb') as src, target.open('wb') as dst:
                shutil.copyfileobj(src,dst)
            if hashlib.sha256(target.read_bytes()).hexdigest()!=entry['source_sha256']:
                target.unlink()
                raise RuntimeError('Decoded source differs from its archive manifest')
            print('Restored',target)
        return
    DEST.mkdir(parents=True,exist_ok=True);OUT.mkdir(parents=True,exist_ok=True)
    c=Client(ROOT/'target/release/ignis',log_path=OUT/'runtime.log')
    try:
        c.request('initialize',{'protocolVersion':'2025-11-25','capabilities':{},'clientInfo':{'name':'canadian-conifer-authoring','version':'1'}})
        c.request('notifications/initialized',notification=True)
        def bot(**kw):return c.call('botany',operation=kw)
        c.call('generate',recipe=dict(width=40,depth=40,seed=cfg['seed'],obstacles=0))
        scene=c.call('inspect')['scene'];scene['entities']=[];scene['botany']=[];scene['meshes']=dict(assets=[],instances=[])
        (OUT/'empty.scene.json').write_text(json.dumps(scene));c.call('load_scene',path='artifacts/canadian-conifers/empty.scene.json')
        entries=[]
        for i,v in enumerate(cfg['variants']):
            if args.only and v['id'] not in args.only:continue
            r=graph(cfg,v,i);prefix=v['id'];candidate=OUT/'candidate.ignis-botany';candidate.write_text(json.dumps(r,separators=(',',':')))
            print('Authored graph',prefix,len(r['source']['organs']),flush=True)
            bot(kind='load',path='artifacts/canadian-conifers/candidate.ignis-botany',publish=True)
            bot(kind='adopt_living',prefix=prefix,timing=cfg['timing'],born=0)
            bot(kind='living',prefix=prefix,action=dict(kind='advance',time=14600))
            for part,m in materials(cfg['seed']+i*101).items():
                c.call('material',operation=dict(kind='generate',asset=prefix+'_'+part,recipe=m,execution=dict(fixed=dict(resolution=256))))
                c.call('material',operation=dict(kind='save',asset=prefix+'_'+part,path=f'assets/botany/canadian-conifers/{prefix}_{part}.ignis-material'))
            bot(kind='save',prefix=prefix,path=f'assets/botany/canadian-conifers/{prefix}.ignis-botany')
            c.call('set_light',light=dict(direction=[.5,-.8,-.65],ambient=.25,direct_intensity=1.1,
                environment=dict(sky=[.42,.58,.78],horizon=[.5,.57,.5],ground=[.12,.16,.06],axis=[0,1,0],intensity=.35),
                shadow=dict(center=[0,4,0],extent=8,resolution=2048,bias=.0004,receiver_plane_bias=True)))
            c.call('set_camera',camera=dict(position=[10,6,16],target=[0,v['height_m']*.46,0],fov_degrees=38))
            c.call('save_scene',path=f'artifacts/canadian-conifers/{prefix}.scene.json')
            c.call('capture',path=f'artifacts/canadian-conifers/{prefix}.png',width=1400,height=1400)
            c.call('set_camera',camera=dict(position=[-18,7,11],target=[0,v['height_m']*.46,0],fov_degrees=38))
            c.call('capture',path=f'artifacts/canadian-conifers/{prefix}-side.png',width=1200,height=1400)
            lod=bot(kind='compile_lods',prefix=prefix,settings={})
            bot(kind='save_lods',prefix=prefix,path=f'artifacts/canadian-conifers/{prefix}.ignis-botany-lods')
            source=DEST/(prefix+'.ignis-botany')
            archive=source.with_suffix(source.suffix+'.gz')
            with source.open('rb') as src, archive.open('wb') as raw, gzip.GzipFile(fileobj=raw,mode='wb',compresslevel=6,mtime=0) as dst:
                shutil.copyfileobj(src,dst)
            entries.append(dict(**v,source_archive=archive.name,source_sha256=hashlib.sha256(source.read_bytes()).hexdigest(),seed=r['source']['seed'],path=prefix+'.ignis-botany',materials={prefix+'_'+p:prefix+'_'+p+'.ignis-material' for p in ['wood','leaves']},lods=lod))
            print('Finished',prefix,json.dumps(lod),flush=True)
            c.call('load_scene',path='artifacts/canadian-conifers/empty.scene.json')
        previous=json.loads((DEST/'library.json').read_text())['entries'] if (DEST/'library.json').exists() else []
        merged={e['id']:e for e in previous};merged.update({e['id']:e for e in entries})
        (DEST/'library.json').write_text(json.dumps(dict(recipe='examples/canadian-conifers.recipe.json',entries=list(merged.values())),indent=2)+'\n')
        candidate.unlink(missing_ok=True)
    finally:c.close()

if __name__=='__main__':main()
