"""Native 2 km terrain with embedded seeded plateau mountains and ordinary ridges."""
import copy,hashlib,json,math,struct
from pathlib import Path
from verify_lab import Client,ROOT
from open_earth_walk import init
from verify_terrain import position
from relief_compositions import ZERO
from mixed_mountain_region import terrain,region,transformed_instances,bounds,covering_region

OUT=ROOT/'artifacts/mixed-mountain-region';PREFIX='artifacts/mixed-mountain-region'
SOURCE=ROOT/'artifacts/overlapping-plateaus/world.scene.json'

def height_on_grid(c,doc,x,z):
 ix=math.floor((x+1000)/4);iz=math.floor((z+1000)/4);x0=-1000+ix*4;z0=-1000+iz*4
 samples=c.call('query_terrain',query=dict(kind='sample',document=doc,points=[position(x0,z0),position(x0+4,z0),position(x0,z0+4),position(x0+4,z0+4)]))['samples']
 a,b,e,d=[struct.unpack('<f',struct.pack('<f',s['height_meters']))[0] for s in samples];u=(x-x0)/4;v=(z-z0)/4
 return a+(b-a)*u+(e-a)*v if u+v<=1 else d+(e-d)*(1-u)+(b-d)*(1-v)

def main():
 OUT.mkdir(parents=True,exist_ok=True)
 if not SOURCE.exists():raise RuntimeError('Generate the approved overlapping plateau formation first')
 source_hash=hashlib.sha256(SOURCE.read_bytes()).hexdigest();authored=json.loads(SOURCE.read_text());doc=terrain();instances=transformed_instances(authored)
 box=bounds(authored,instances);subregion=covering_region(box);c=Client(ROOT/'target/release/ignis',log_path=OUT/'native.log')
 try:
  init(c);c.call('generate',recipe=dict(width=20,depth=20,seed=221,obstacles=0))
  player=copy.deepcopy(next(e for e in c.call('inspect')['scene']['entities'] if e['id']=='player'))
  placement=c.call('query_terrain',query=dict(kind='inspect_region',document=doc,region=subregion))
  assets={a['id']:a for a in authored['meshes']['assets']};base=next(i for i in instances if i['id']=='foundation_turf')
  foundation_top=max(p[1]*base['scale']+base['position'][1] for p in assets[base['asset']]['geometry']['positions'])
  minimum=placement['bounds'][0][1];burial=4.05;offset=minimum-burial-foundation_top
  for i in instances:i['position'][1]+=offset
  assert abs((foundation_top+offset)-(minimum-burial))<1e-6
  c.call('load_scene',path=str(SOURCE.relative_to(ROOT)));c.call('edit_scene',edits=[dict(op='set_mesh_collision',instance='floor',enabled=False)])
  edits=[dict(op='mesh',edit=dict(kind='put_instance',instance=i)) for i in instances]
  edits.extend([dict(op='mesh',edit=dict(kind='remove_instance',id='floor')),dict(op='mesh',edit=dict(kind='remove_asset',id='floor'))])
  c.call('edit_scene',edits=edits)
  stored=next(i for i in c.call('inspect_meshes')['instances'] if i['id']=='foundation_turf')
  actual_top=max(p[1]*stored['scale']+stored['position'][1] for p in assets[stored['asset']]['geometry']['positions'])
  assert minimum-actual_top>=4,dict(minimum=minimum,actual_top=actual_top)
  # Existing visual sea backdrop hides the finite region edge below datum0.
  sea=dict(version=1,space_version=1,id='sea_context',revision=1,datum=ZERO,base=dict(kind='constant',height_meters=0),operations=[])
  c.call('publish_terrain',publication=dict(document=sea,patch=dict(origin=position(-4096,-4096),cells=[4,4],spacing_meters=2048),stride=1,asset='sea_context',instance='sea_context',frame_origin=ZERO,color=[.035,.15,.21],material=dict(reflectance=dict(roughness=.24,f0=.025)),collision=False))
  spawn_x,spawn_z=160,-590;spawn_h=height_on_grid(c,doc,spawn_x,spawn_z);assert spawn_h>1
  player.pop('footsteps',None);player['name']='Explorador do relevo misto';player['transform']=dict(position=[spawn_x,spawn_h+.94,spawn_z],size=[.6,1.8,.6]);player['character_controller']=dict(max_slope_degrees=40,slide_slope_degrees=45,snap_distance=.2)
  c.call('edit_scene',edits=[dict(op='upsert',entity=player)])
  light=dict(direction=[.45,-.75,.55],ambient=.26,direct_intensity=1.15,direct_color=[1,.96,.9],
    atmosphere=dict(density=.00006,color=[.65,.76,.88],sun_color=[1,.94,.82],sun_strength=.05,reduce_details=False,
      layers=dict(sky_color=[.65,.76,.88],mountain_color=[.06,.11,.16],detail_start=500,detail_end=2500,influence=.3)))
  c.call('set_light',light=light)
  views=dict(overview=dict(position=[1220,880,-1250],target=[0,130,40],fov_degrees=53),
    formation=dict(position=[520,330,-780],target=[-40,105,-60],fov_degrees=58),
    reverse=dict(position=[-1250,900,1150],target=[0,120,0],fov_degrees=53))
  c.call('set_camera',camera=views['overview'])
  material=dict(pattern=dict(kind='ridged',frequency=[.01,.015,.01],low=[.38,.43,.31],high=[1,.94,.80],bump=.035,warp=.45,octaves=4,seed=47,contrast=1.3),reflectance=dict(roughness=.95,f0=.025))
  pub=c.call('publish_terrain_region',publication=dict(document=doc,region=region(),frame_origin=ZERO,asset='regional_ground',instance='regional_ground',color=[.29,.37,.19],material=material,collision=True,world_material_coordinates=True))
  assert pub['terrain']['vertices']==251001 and pub['terrain']['triangles']==500000 and not pub['visual_only']
  assert pub['terrain']['source_sha256']==placement['source_sha256']
  c.call('save_terrain',path=f'{PREFIX}/terrain.ignis-terrain',document=doc)
  for name,view in views.items():c.call('set_camera',camera=view);c.call('capture',path=f'{PREFIX}/{name}.png',width=1600,height=1000)
  c.call('set_camera',camera=views['overview']);c.call('save_scene',path=f'{PREFIX}/world.scene.json');c.call('load_scene',path=f'{PREFIX}/world.scene.json');c.call('capture',path=f'{PREFIX}/reload.png',width=1600,height=1000)
  assert (OUT/'reload.png').read_bytes()==(OUT/'overview.png').read_bytes()
  c.call('set_execution_mode',mode='continuous');c.call('step',ticks=60)
  grounded=c.call('inspect_character_controllers')['controllers']['player'];assert grounded['grounded'],grounded
  actor=next(i for i in c.call('inspect_instances')['instances'] if i['authored_id']=='player')['reference']
  c.call('set_player_view',view=dict(actor=actor,yaw_degrees=160,pitch_degrees=8,eye_height=.65,fov_degrees=75))
  start=c.call('inspect_player_view')['resolved']['pivot']
  c.call('set_input',input=dict(x=1,z=0));c.call('step',ticks=120);end=c.call('inspect_player_view')['resolved']['pivot'];state=c.call('inspect_character_controllers')['controllers']['player']
  assert math.dist(start,end)>3 and state['grounded'],dict(start=start,end=end,state=state)
  c.call('set_input',input=dict(x=0,z=0));c.call('capture',path=f'{PREFIX}/walk.png',width=1600,height=1000)
  c.call('set_player_view',view=None);c.call('load_scene',path=f'{PREFIX}/world.scene.json');c.call('set_execution_mode',mode='recorded');c.call('step',ticks=2)
  response=c.request('tools/call',dict(name='engine_command',arguments=dict(command=dict(op='save_replay',path=f'{PREFIX}/world.replay.json'))))['result']
  replay=dict(saved=not response['isError'])
  if response['isError']:replay['error']=response.get('structuredContent',response)
  else:
   verified=c.call('run_replay',path=f'{PREFIX}/world.replay.json');assert verified['matched'] and verified['meshes_matched'];replay['matched']=True
  assert hashlib.sha256(SOURCE.read_bytes()).hexdigest()==source_hash
  report=dict(terrain=pub['terrain'],bounds_xz=[[-1000,-1000],[1000,1000]],placement=dict(group_bounds_xz=box,covering_region=subregion,terrain_height_range=[placement['bounds'][0][1],placement['bounds'][1][1]],buried_foundation_top=actual_top,burial_margin=minimum-actual_top,y_offset=offset,all_foundation_below_mesh=True),source_preserved=True,reload_pixels_equal=True,grounded_walk=dict(start=start,end=end,distance=math.dist(start,end),grounded=True),replay=replay,fully_resident=True,native_window=False,human_acceptance=False)
  (OUT/'verification.json').write_text(json.dumps(report,indent=2))
  (ROOT/'examples/mixed-mountain-region.recipe.json').write_text(json.dumps(dict(seed=12345,terrain=doc,region=region(),plateau_source=str(SOURCE.relative_to(ROOT)),plateau_source_sha256=source_hash,instances=instances,embedding=report['placement'],light=light,views=views,spawn=player),indent=2)+'\n')
  print(json.dumps(dict(vertices=251001,triangles=500000,placement=report['placement'],walk=report['grounded_walk'],replay=replay)))
 finally:c.close()
if __name__=='__main__':main()
