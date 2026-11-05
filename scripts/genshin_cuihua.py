#!/usr/bin/env python3
"""Author three original, living, apple-bearing Cuihua-inspired catalog assets."""
import argparse,json,math
from pathlib import Path
import botany_math as b
from botany_exemplars import Builder,curved,radius_at
from verify_lab import ROOT,Client
from genshin_birch import sample,layer
DEST=ROOT/'assets/botany/genshin-cuihua'
OUT=ROOT/'artifacts/cuihua'
def graph(cfg, variant, index):
    """A spatially partitioned leaf volume, supported by a real fork graph."""
    from botany_exemplars import mean, partition
    seed = cfg['seed'] + index * 1009
    x = Builder('Cuihua · ' + variant['name'], seed)
    x.axis_samples = cfg['axis_samples']
    height, reach = variant['height_m'], variant['reach_m']
    lean = variant['lean']
    first = (lean[0], height * cfg['first_fork_fraction'], lean[1])
    targets = []
    # Fill the body, not just independent spheres at the old branch tips.
    for k in range(cfg['crown_sites']):
        key = str(k)
        y = 1. - 2. * (k + .5) / cfg['crown_sites']
        a = k * 2.3999632297 + variant['phase']
        radial = (.16 + .84 * b.uniform(seed, key, 'body_radius')) ** (1./3.)
        disk = math.sqrt(1. - y*y)
        lobe = 1. + .055 * math.sin(3*a + .7) + .035 * math.sin(5*a - y)
        targets.append((lean[0] + reach * disk * math.cos(a) * radial * lobe,
                        height * (.66 + .29*y*radial),
                        lean[1] + reach * .91 * disk * math.sin(a) * radial * lobe))
    terminal = []
    def grow(ident, parent, points, end, radius, depth):
        start = x.sample(parent, 1.).p if parent else (0., 0., 0.)
        d = b.sub(end, start)
        curved(x, ident, parent, 1. if parent else 0., end,
               d if parent else b.UP, radius, tip=.80 if len(points)>1 else .30,
               taper=1., arch=min(.018,.025*b.norm(d)), noise=min(.018,.02*b.norm(d)))
        if parent:
            x.by_id[ident]['connection'] = 'fork'
        if len(points)==1:
            terminal.append(ident)
            return
        groups=partition(points)
        incoming=x.sample(ident,1.).t
        split=b.normal_to(incoming,b.sub(mean(groups[1]),mean(groups[0])))
        for side,group in enumerate(groups):
            target=mean(group)
            proposed=b.sub(target,end)
            r=radius*(.78 if depth<2 else .55)*(len(group)/len(points))**.5
            takeoff=b.add(b.mul(incoming,cfg['branch_forward']),b.mul(split,(1 if side else -1)*math.sqrt(1-cfg['branch_forward']**2)))
            takeoff=b.unit(b.lerp(takeoff,b.unit(proposed),.40))
            length=max(8*r,min(b.norm(proposed)*.65,reach*.48*.75**depth))
            length*=.84+.32*b.uniform(seed,ident+str(side),'internode')
            finish=b.add(end,b.mul(takeoff,length))
            grow(f'{ident}/f{side}',ident,group,finish,r,depth+1)
    grow('trunk', None, targets, first, variant['trunk_radius_m'], 0)
    for host in terminal:
        # Paired sprays overlap adjacent cells and fill every crown layer.
        for j in range(cfg['shoots_per_tip']):
            ident = f'{host}/shoot{j}'
            u = .38 + .55 * (j+.5)/cfg['shoots_per_tip']
            f = x.sample(host,u)
            a = j*2.399963 + math.tau*b.uniform(seed,host,'spray_phase')
            d = b.unit(b.add(b.add(b.mul(f.n,math.cos(a)),b.mul(f.b,math.sin(a))),b.mul(f.t,.3)))
            length = .32 + .20*b.uniform(seed,ident,'length')
            curved(x,ident,host,u,b.add(f.p,b.mul(d,length)),d,.0013,
                   tip=.85,arch=.012,noise=.006)
            x.by_id[ident]['connection']='sheath'
            for k in range(cfg['leaves_per_shoot']):
                lid = f'{ident}/leaf{k:02d}'
                lu = .06 + .92*k/(cfg['leaves_per_shoot']-1)
                lf = x.sample(ident,lu)
                angle = a + k*2.399963
                outward = b.unit(b.add(b.add(b.mul(lf.n,math.cos(angle)),b.mul(lf.b,math.sin(angle))),b.mul(lf.t,.45)))
                # Broad surfaces incline toward sky, with varied rolls.
                normal = b.normal_to(outward,b.UP)
                normal = b.rotate(normal,b.mul(outward,.85*(b.uniform(seed,lid,'roll')-.5)))
                size = .72+.48*b.uniform(seed,lid,'size')
                x.leaf(lid,ident,lu,outward,cfg['leaf_length_m']*size,
                       cfg['leaf_width_m']*size,normal=normal,bend=-.05,
                       target=(0.,-1.,0.),attraction=.4)
                shape=x.by_id[lid]['shape']
                shape.update(fold=.035,cup=.04)
                shape['outline'].update(base_power=.55,tip_power=1.1)
    # Dedicated living reproduction sites descend from low canopy twigs.
    # Their positions are spatial, not tied to the render camera.
    for j,angle in enumerate([.2,2.3,4.45]):
        target=(lean[0]+reach*.65*math.cos(angle),height*.39,
                lean[1]+reach*.65*math.sin(angle))
        # Authored grammar9 production sites are primary axes. Curve each
        # support from the trunk through the low canopy, ending downwards.
        curved(x,f'fruit_support{j}','trunk',.84+.05*j,target,
               (math.cos(angle),.65,math.sin(angle)),.025,
               end_direction=(.05,-1.,.05),tip=.055,arch=.45,
               noise=.012,young=4e8)
        x.by_id[f'fruit_support{j}']['connection']='sheath'
    # A smooth height-dependent crown envelope acts on all centerlines,
    # including supporting wood, rather than trimming a flat foliage shell.
    for organ in x.organs:
        shaped=[]
        for px,py,pz in organ['path']:
            q=max(0.,min(1.,(py/height-cfg['taper_start'])/(1.-cfg['taper_start'])))
            scale=1.-cfg['upper_taper']*q*q*(3.-2.*q)
            shaped.append((lean[0]+(px-lean[0])*scale,py,lean[1]+(pz-lean[1])*scale))
        organ['path']=shaped
    r=x.recipe(variant['id'],bark_color=[1.,1.,1.],leaf_color=[1.,1.,1.])
    r['version']=r['source']['version']=7
    r['settings'].update(axis_samples=cfg['axis_samples'],sides=cfg['sides'],blade_samples=cfg['blade_samples'])
    return r

def material_recipe(cfg, index, part):
    common=dict(seed=cfg['seed']+index,unique_instances=False,plane='xy',normal_filter='pixel',view_steps=8,shadow_steps=0,relief='bump')
    if part=='wood':
        return dict(common,tile_size=[1.5,2.5],height_m=.008,base=sample(cfg['bark_base'],.95),layers=[layer('ridged',[16,2],[.055,.033,.018],111,threshold=(.44,.8),warp=.45),layer('noise',[6,3],cfg['bark_high'],112,strength=.5),layer('noise',[3,2],[.075,.11,.025],113,threshold=(.68,.9),strength=.45)])
    return dict(common,tile_size=[1.2,1.2],height_m=.0003,base=sample(cfg['foliage_base'],.83,transmission=.12),layers=[layer('noise',[3,3],cfg['foliage_high'],121,strength=1,warp=.35),layer('noise',[13,15],cfg['foliage_detail'],122,strength=.45)])


def main():
 cfg=json.loads((ROOT/'examples/genshin-cuihua.recipe.json').read_text());DEST.mkdir(parents=True,exist_ok=True);OUT.mkdir(parents=True,exist_ok=True)
 parser=argparse.ArgumentParser(description=__doc__);parser.add_argument('--only',choices=[v['id'] for v in cfg['variants']]);args=parser.parse_args()
 c=Client(ROOT/'target/release/ignis',log_path=OUT/'author.log')
 def bot(**o):return c.call('botany',operation=o)
 try:
  c.request('initialize',dict(protocolVersion='2025-11-25',capabilities={},clientInfo=dict(name='cuihua-assets',version='1')));c.request('notifications/initialized',notification=True)
  c.call('generate',recipe=dict(width=32,depth=32,seed=32510,obstacles=0));scene=c.call('inspect')['scene'];scene['entities']=[];scene['botany']=[];scene['meshes']=dict(assets=[],instances=[])
  (OUT/'empty.scene.json').write_text(json.dumps(scene));c.call('load_scene',path='artifacts/cuihua/empty.scene.json')
  entries=[]
  for i,v in enumerate(cfg['variants']):
   if args.only and v['id']!=args.only:continue
   r=graph(cfg,v,i);prefix=v['id'];candidate=OUT/'candidate.ignis-botany';candidate.write_text(json.dumps(r,separators=(',',':')))
   bot(kind='load',path='artifacts/cuihua/candidate.ignis-botany',publish=True)
   bot(kind='adopt_living',prefix=prefix,timing=cfg['timing'],born=0)
   r=next(r for r in bot(kind='inspect')['recipes'] if r['prefix']==prefix)
   d=r['living']['definition'];sites=d['authored']['sites'];d['authored']['sites']={k:sites[k] for k in ['fruit_support0','fruit_support1','fruit_support2']};d['maximum_nodes']=3
   d['schedule']=dict(period=365,phase=0,maturity=1095,flower_duration=30,fruit_duration=60,ripe_duration=90)
   candidate.write_text(json.dumps(r,separators=(',',':')));bot(kind='load',path='artifacts/cuihua/candidate.ignis-botany',publish=True)
   bot(kind='living',prefix=prefix,action=dict(kind='advance',time=7420))
   for part in ['wood','leaves']:
    m=material_recipe(cfg,i,part)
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
  candidate.unlink(missing_ok=True)
  if args.only:
   previous=json.loads((DEST/'library.json').read_text())['entries'];entries=[next((new for new in entries if new['id']==old['id']),old) for old in previous]
  (DEST/'library.json').write_text(json.dumps(dict(recipe='examples/genshin-cuihua.recipe.json',entries=entries),indent=2)+'\n')
 finally:c.close()
if __name__=='__main__':main()
