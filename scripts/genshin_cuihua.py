#!/usr/bin/env python3
"""Author three original, living, apple-bearing Cuihua-inspired catalog assets."""
import json,math
from pathlib import Path
import botany_math as b
from botany_exemplars import Builder,curved,radius_at
from verify_lab import ROOT,Client
from genshin_birch import sample,layer
DEST=ROOT/'assets/botany/genshin-cuihua'
OUT=ROOT/'artifacts/cuihua'
def graph(cfg, variant, index):
    seed = cfg['seed'] + index * 1009
    x = Builder('Cuihua study · ' + variant['name'], seed)
    x.axis_samples = cfg['axis_samples']
    height, reach = variant['height_m'], variant['reach_m']
    lean = variant['lean']
    curved(x, 'trunk', None, 0., (lean[0], height * .97, lean[1]),
           (0., 1., 0.), variant['trunk_radius_m'], tip=.075,
           end_direction=(lean[0] * .2, 1., lean[1] * .2), arch=0.,
           noise=.055, taper=1.15)
    tips = []
    inner_sprays = []
    core_shoots = []

    def fork(host, depth, azimuth, lobe_radius):
        if depth == cfg['fork_depth']:
            tips.append((host, azimuth))
            return
        f = x.sample(host, 1.)
        for side in range(2):
            ident = f'{host}/f{side}'
            a = azimuth + (1 if side else -1) * (.63 + .32 * b.uniform(seed, ident, 'splay'))
            length = max(.24, lobe_radius * (.46 + .17 * b.uniform(seed, ident, 'fork_length')))
            direction = b.unit((math.cos(a), .28 + .55 * b.uniform(seed, ident, 'lift'), math.sin(a)))
            direction = b.unit(b.lerp(f.t, direction, .70))
            endpoint = b.add(f.p, b.mul(direction, length))
            radius = radius_at(x, host, 1.) * .69
            curved(x, ident, host, 1., endpoint, direction, radius,
                   tip=.79 if depth + 1 < cfg['fork_depth'] else .25,
                   arch=.025, noise=.014, taper=1.15)
            x.by_id[ident]['connection'] = 'fork'
            if depth < 2:
                inner_sprays.append((ident, a))
            fork(ident, depth + 1, a, lobe_radius * .74)

    n = cfg['primary_branches']
    for j in range(n):
        v = j / (n - 1)
        ident = f'branch{j:02d}'
        # No identical rings: golden-angle insertion, independent height and reach.
        u = variant['crown_base'] + (.945 - variant['crown_base']) * v
        u += .012 * (b.uniform(seed, ident, 'height') - .5)
        f = x.sample('trunk', u)
        a = j * 2.3999632297 + variant['phase'] + .36 * (b.uniform(seed, ident, 'azimuth') - .5)
        spread = reach * .60 * math.sqrt(max(.15,1.-((v-.48)/.73)**2)) * (.86 + .22 * b.uniform(seed, ident, 'reach'))
        lift = .38 + .48*math.sin(math.pi*v) + .22*b.uniform(seed, ident, 'upturn')
        endpoint = b.add(f.p, (spread * math.cos(a), lift, spread * math.sin(a)))
        r = min(radius_at(x, 'trunk', u) * .46, .055 * (1. - .45 * v))
        curved(x, ident, 'trunk', u, endpoint, (math.cos(a), .48, math.sin(a)),
               r, end_direction=(math.cos(a) * .52, 1., math.sin(a) * .52),
               tip=.42, arch=.07, noise=.035, taper=1.25)
        fork(ident, 0, a, .70 * (1. - .62 * v))
        # Interior ascending shoots connect the outer sprays visually and botanically.
        for inner,at in enumerate([.40,.62,.80]):
            f=x.sample(ident,at)
            direction=b.unit(b.add(b.mul(b.UP,.75),b.add(b.mul(f.n,.4*math.cos(inner*2.4)),b.mul(f.b,.4*math.sin(inner*2.4)))))
            shoot=f'{ident}/interior{inner}'
            curved(x,shoot,ident,at,b.add(f.p,b.mul(direction,1.05)),direction,.003,tip=.40,arch=.025,noise=.012)
            core_shoots.append((shoot,a+inner*1.4))

    def leaves(host, phase, count):
        for k in range(count):
            lid = f'{host}/leaf{k:02d}'
            lu = .06 + .92 * k / (count - 1)
            lf = x.sample(host, lu)
            angle = phase + k * 2.399963 + .7 * b.uniform(seed, lid, 'azimuth')
            d = b.unit(b.add(b.add(b.mul(lf.n, math.cos(angle)), b.mul(lf.b, math.sin(angle))), b.mul(lf.t, .37)))
            normal = b.normal_to(d, b.cross(b.UP, d))
            normal = b.rotate(normal, b.mul(d, .7 * (b.uniform(seed, lid, 'roll') - .5)))
            size = .68 + .50 * b.uniform(seed, lid, 'size')
            x.leaf(lid, host, lu, d, cfg['leaf_length_m'] * size,
                   cfg['leaf_width_m'] * size, normal=normal, bend=-.08,
                   target=(0., -1., 0.), attraction=.6)
            shape = x.by_id[lid]['shape']
            shape.update(fold=.055, cup=.055)
            shape['outline'].update(base_power=.5, tip_power=1.1)

    for host, phase in inner_sprays:
        leaves(host, phase, 16)
    for host, phase in core_shoots:
        leaves(host, phase, 48)

    for host, phase in tips:
        for j in range(cfg['shoots_per_tip']):
            ident = f'{host}/shoot{j}'
            u = .22 + .72 * (j + .5) / cfg['shoots_per_tip']
            f = x.sample(host, u)
            a = phase + j * 2.39996 + .45 * b.uniform(seed, ident, 'rotation')
            lateral = b.add(b.mul(f.n, math.cos(a)), b.mul(f.b, math.sin(a)))
            direction = b.unit(b.add(b.mul(f.t, .22), b.mul(lateral, .98)))
            length = .62 + .38 * b.uniform(seed, ident, 'length')
            curved(x, ident, host, u, b.add(f.p, b.mul(direction, length)), direction,
                   min(.0024, radius_at(x, host, u) * .42), tip=.47,
                   arch=.016, noise=.012, taper=1.15)
            leaves(ident, phase, cfg['leaves_per_shoot'])
    r = x.recipe(variant['id'], bark_color=[1., 1., 1.], leaf_color=[1., 1., 1.])
    r['version'] = r['source']['version'] = 7
    r['settings'].update(axis_samples=cfg['axis_samples'], sides=cfg['sides'], blade_samples=cfg['blade_samples'])
    return r


def main():
 cfg=json.loads((ROOT/'examples/genshin-cuihua.recipe.json').read_text());DEST.mkdir(parents=True,exist_ok=True);OUT.mkdir(parents=True,exist_ok=True)
 c=Client(ROOT/'target/release/ignis',log_path=OUT/'author.log')
 def bot(**o):return c.call('botany',operation=o)
 try:
  c.request('initialize',dict(protocolVersion='2025-11-25',capabilities={},clientInfo=dict(name='cuihua-assets',version='1')));c.request('notifications/initialized',notification=True)
  c.call('generate',recipe=dict(width=32,depth=32,seed=32510,obstacles=0));scene=c.call('inspect')['scene'];scene['entities']=[];scene['botany']=[];scene['meshes']=dict(assets=[],instances=[])
  (OUT/'empty.scene.json').write_text(json.dumps(scene));c.call('load_scene',path='artifacts/cuihua/empty.scene.json')
  entries=[]
  for i,v in enumerate(cfg['variants']):
   r=graph(cfg,v,i);prefix=v['id'];candidate=OUT/'candidate.ignis-botany';candidate.write_text(json.dumps(r,separators=(',',':')))
   bot(kind='load',path='artifacts/cuihua/candidate.ignis-botany',publish=True)
   bot(kind='adopt_living',prefix=prefix,timing=cfg['timing'],born=0)
   r=next(r for r in bot(kind='inspect')['recipes'] if r['prefix']==prefix)
   d=r['living']['definition'];sites=d['authored']['sites'];d['authored']['sites']={k:sites[k] for k in ['branch00','branch02','branch05']};d['maximum_nodes']=3
   d['schedule']=dict(period=365,phase=0,maturity=1095,flower_duration=30,fruit_duration=60,ripe_duration=90)
   candidate.write_text(json.dumps(r,separators=(',',':')));bot(kind='load',path='artifacts/cuihua/candidate.ignis-botany',publish=True)
   bot(kind='living',prefix=prefix,action=dict(kind='advance',time=7420))
   for part in ['wood','leaves']:
    common=dict(seed=cfg['seed']+i,unique_instances=False,plane='xy',normal_filter='pixel',view_steps=8,shadow_steps=0,relief='bump')
    if part=='wood':m=dict(common,tile_size=[1.5,2.5],height_m=.008,base=sample([.17,.085,.032],.95),layers=[layer('ridged',[16,2],[.055,.033,.018],111,threshold=(.44,.8),warp=.45),layer('noise',[6,3],[.29,.17,.065],112,strength=.5),layer('noise',[3,2],[.075,.11,.025],113,threshold=(.68,.9),strength=.45)])
    else:m=dict(common,tile_size=[1.2,1.2],height_m=.0003,base=sample([.035,.12,.012],.83,transmission=.12),layers=[layer('noise',[3,3],[.19,.36,.035],121,strength=1,warp=.35),layer('noise',[13,15],[.08,.22,.018],122,strength=.45)])
    c.call('material',operation=dict(kind='generate',asset=prefix+'_'+part,recipe=m,execution=dict(fixed=dict(resolution=256))))
    c.call('material',operation=dict(kind='save',asset=prefix+'_'+part,path=f'assets/botany/genshin-cuihua/{prefix}_{part}.ignis-material'))
   bot(kind='save',prefix=prefix,path=f'assets/botany/genshin-cuihua/{prefix}.ignis-botany')
   c.call('set_light',light=dict(direction=[.5,-.72,-.6],ambient=.28,direct_intensity=1.2,environment=dict(sky=[.48,.62,.76],horizon=[.6,.65,.6],ground=[.16,.2,.08],axis=[0,1,0],intensity=.4)))
   c.call('set_camera',camera=dict(position=[8,5,12],target=[0,2.8,0],fov_degrees=40))
   # One source at a time keeps native authoring memory and capture composition local.
   c.call('save_scene',path=f'artifacts/cuihua/{prefix}.scene.json')
   c.call('capture',path=f'artifacts/cuihua/{prefix}.png',width=1200,height=1100)
   c.call('set_camera',camera=dict(position=[-10,5,5],target=[0,2.8,0],fov_degrees=40));c.call('capture',path=f'artifacts/cuihua/{prefix}-side.png',width=1200,height=1100)
   entries.append(dict(**v,seed=r['source']['seed'],path=f'{prefix}.ignis-botany',materials={f'{prefix}_{p}':f'{prefix}_{p}.ignis-material' for p in ['wood','leaves']}))
   print(f'Authored {prefix}',flush=True);c.call('load_scene',path='artifacts/cuihua/empty.scene.json')
  candidate.unlink(missing_ok=True);(DEST/'library.json').write_text(json.dumps(dict(recipe='examples/genshin-cuihua.recipe.json',entries=entries),indent=2)+'\n')
 finally:c.close()
if __name__=='__main__':main()
