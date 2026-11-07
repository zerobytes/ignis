"""Native terrain controls and conservative whole-formation placement."""
import math,random
from seeded_plateaus import derive
from verify_terrain import position

SIZE=2000;STEP=4

def terrain(seed=12345):
 rng=random.Random(derive(seed,'mixed-mountain-region'))
 ridges=[]
 for center,az,w,d,h in [((0,440),0,1620,760,325),((550,10),83,1380,620,245),((-540,410),51,1000,590,190)]:
  ridges.append(dict(kind='ridge',center=position(*center),azimuth_degrees=az,width_meters=w,depth_meters=d,
   height_meters=h,phase=rng.uniform(0,6),crest_wander=.14,slope_exponent=rng.uniform(1.15,1.4),folds_meters=h*.055,end_fade=.22))
 return dict(version=2,space_version=1,id='mixed_mountain_region',revision=1,datum=position(0,0),base=dict(kind='constant',height_meters=-24),operations=[
  dict(kind='raise',center=position(0,0),radius_meters=1200,amount_meters=108),
  dict(kind='noise',seed=seed%65536,period_meters=512,octaves=4,persistence=.46,amplitude_meters=8,style='smooth'),
  dict(kind='noise',seed=(seed+1)%65536,period_meters=64,octaves=3,persistence=.4,amplitude_meters=1.2,style='smooth'),*ridges],water_level_meters=0)

def region():return dict(origin=position(-1000,-1000),cells=[500,500],spacing_meters=STEP)

def transformed_instances(scene,center=(-120,-180),scale=1.35,yaw=-.16):
 co,si=math.cos(yaw),math.sin(yaw);result=[]
 for old in scene['meshes']['instances']:
  if old['id']=='floor':continue
  assert abs(old['rotation'][0])+abs(old['rotation'][2])<1e-7
  p=old['position'];angle=yaw+2*math.atan2(old['rotation'][1],old['rotation'][3]);row=dict(old)
  row.update(position=[center[0]+scale*(co*p[0]+si*p[2]),scale*p[1],center[1]+scale*(-si*p[0]+co*p[2])],scale=old['scale']*scale,rotation=[0,math.sin(angle/2),0,math.cos(angle/2)])
  result.append(row)
 return result

def bounds(scene,instances):
 assets={a['id']:a for a in scene['meshes']['assets']};lo=[math.inf]*2;hi=[-math.inf]*2
 for inst in instances:
  angle=2*math.atan2(inst['rotation'][1],inst['rotation'][3]);co,si=math.cos(angle),math.sin(angle);k=inst['scale'];p=inst['position']
  for x,_,z in assets[inst['asset']]['geometry']['positions']:
   q=[p[0]+k*(co*x+si*z),p[2]+k*(-si*x+co*z)]
   lo=[min(a,b) for a,b in zip(lo,q)];hi=[max(a,b) for a,b in zip(hi,q)]
 return [lo,hi]

def covering_region(box):
 # All vertices of all master-grid triangles intersecting the AABB, plus halo.
 lo=[math.floor((v+1000)/STEP)-1 for v in box[0]];hi=[math.ceil((v+1000)/STEP)+1 for v in box[1]]
 assert all(0<=a<b<=500 for a,b in zip(lo,hi)),box
 return dict(origin=position(-1000+lo[0]*STEP,-1000+lo[1]*STEP),cells=[hi[i]-lo[i] for i in [0,1]],spacing_meters=STEP)
