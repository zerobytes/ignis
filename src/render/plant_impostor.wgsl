// Hemi-octahedral plant images: one camera-facing card per distant plant,
// the 3 nearest captured frames blended, each reprojected through its baked
// depth. Appended to the scene shader; shades with the same surface light.
// wind: trunk rate, trunk hertz and trunk base height (PlantWind), on.
struct PlantKind {center_radius:vec4<f32>,grid:vec4<u32>,frames:vec4<u32>,wind:vec4<f32>,limbs:vec4<f32>};
struct FarPlant {position_scale:vec4<f32>,rotation:vec4<f32>,pack:vec4<u32>};
struct PlantParams {material:vec4<u32>,view:vec4<f32>};
@group(1) @binding(7) var plant_snow:texture_2d_array<f32>;
@group(1) @binding(0) var plant_albedo:texture_2d_array<f32>;
@group(1) @binding(1) var plant_surface:texture_2d_array<f32>;
@group(1) @binding(2) var plant_sampler:sampler;
@group(1) @binding(3) var<storage,read> plant_kinds:array<PlantKind>;
@group(1) @binding(4) var<storage,read> far_plants:array<FarPlant>;
@group(1) @binding(5) var<uniform> plant_params:PlantParams;
// Per frame: the rectangle its pixels cover (centre right, centre up, half
// width, half height), cropped to the plant's silhouette from that view.
@group(1) @binding(6) var<storage,read> plant_rects:array<vec4<f32>>;

fn plant_rotate(q:vec4<f32>,v:vec3<f32>)->vec3<f32> {let t=2.0*cross(q.xyz,v);return v+q.w*t+cross(q.xyz,t);}
fn plant_unrotate(q:vec4<f32>,v:vec3<f32>)->vec3<f32> {return plant_rotate(vec4<f32>(-q.xyz,q.w),v);}
// Same axes as the bake's frame_basis.
fn plant_basis_right(forward:vec3<f32>)->vec3<f32> {
    let reference=select(vec3<f32>(0.0,1.0,0.0),vec3<f32>(0.0,0.0,1.0),abs(forward.y)>0.999);
    return normalize(cross(reference,forward));
}
fn plant_frame_direction(cell:vec2<f32>,n:f32)->vec3<f32> {
    let uv=cell/(n-1.0)*2.0-1.0;let x=(uv.x+uv.y)*0.5;let z=(uv.x-uv.y)*0.5;
    return normalize(vec3<f32>(x,1.0-abs(x)-abs(z),z));
}
// Below the horizon the horizon frames stand in: distant plants are seen
// from at most a few degrees beneath their centre.
fn plant_cell(direction:vec3<f32>,n:f32)->vec2<f32> {
    var h=vec3<f32>(direction.x,max(direction.y,0.0),direction.z);
    if dot(h,h)<1e-10 {h=vec3<f32>(1.0,0.0,0.0);}
    let p=h/(abs(h.x)+abs(h.y)+abs(h.z));
    return clamp((vec2<f32>(p.x+p.z,p.x-p.z)*0.5+0.5)*(n-1.0),vec2<f32>(0.0),vec2<f32>(n-1.0));
}
struct PlantFrames {frames:vec3<u32>,weights:vec3<f32>};
fn plant_frames(direction:vec3<f32>,n:u32)->PlantFrames {
    let cell=plant_cell(direction,f32(n));
    let base=min(vec2<u32>(floor(cell)),vec2<u32>(n-2u));let f=cell-vec2<f32>(base);
    let index=base.y*n+base.x;
    var out:PlantFrames;
    if f.x+f.y<=1.0 {
        out.frames=vec3<u32>(index,index+1u,index+n);out.weights=vec3<f32>(1.0-f.x-f.y,f.x,f.y);
    } else {
        out.frames=vec3<u32>(index+n+1u,index+n,index+1u);out.weights=vec3<f32>(f.x+f.y-1.0,1.0-f.x,1.0-f.y);
    }
    return out;
}
fn plant_octahedral_decode(e:vec2<f32>)->vec3<f32> {
    let f=e*2.0-1.0;var n=vec3<f32>(f.x,1.0-abs(f.x)-abs(f.y),f.y);
    let t=max(-n.y,0.0);n.x+=select(t,-t,n.x>=0.0);n.z+=select(t,-t,n.z>=0.0);
    return normalize(n);
}
struct PlantSample {snow:f32,albedo:vec4<f32>,surface:vec4<f32>,point:vec3<f32>};
// The ray `origin + t·direction` (plant frame, unscaled) through frame
// `index`: one step onto the frame's baked depth, then the surface there.
fn plant_sample(kind:PlantKind,index:u32,origin:vec3<f32>,direction:vec3<f32>,lod:f32)->PlantSample {
    var out:PlantSample;out.albedo=vec4<f32>(0.0);out.surface=vec4<f32>(0.5,0.5,0.5,0.0);out.point=kind.center_radius.xyz;
    let n=kind.grid.x;let c=kind.center_radius.xyz;let radius=kind.center_radius.w;
    let forward=plant_frame_direction(vec2<f32>(f32(index%n),f32(index/n)),f32(n));
    let right=plant_basis_right(forward);let up=cross(forward,right);
    let denom=dot(direction,forward);
    if abs(denom)<0.05 {return out;}
    let level=min(u32(lod),kind.grid.z-1u);let half=0.5/f32(kind.grid.y>>level);
    let cell=vec2<f32>(f32(index%n),f32(index/n));
    let rect=plant_rects[kind.frames.x+index];
    var t=dot(c-origin,forward)/denom;var q=origin+direction*t-c;
    var uv=vec2<f32>(dot(q,right)-rect.x,rect.y-dot(q,up))/(2.0*rect.zw)+0.5;
    if any(uv<vec2<f32>(0.0))||any(uv>vec2<f32>(1.0)) {return out;}
    let depth=(textureSampleLevel(plant_surface,plant_sampler,(cell+clamp(uv,vec2<f32>(half),vec2<f32>(1.0-half)))/f32(n),kind.grid.w,lod).b*2.0-1.0)*radius;
    t=dot(c+forward*depth-origin,forward)/denom;q=origin+direction*t-c;
    uv=vec2<f32>(dot(q,right)-rect.x,rect.y-dot(q,up))/(2.0*rect.zw)+0.5;
    if any(uv<vec2<f32>(0.0))||any(uv>vec2<f32>(1.0)) {return out;}
    let at=(cell+clamp(uv,vec2<f32>(half),vec2<f32>(1.0-half)))/f32(n);
    out.albedo=textureSampleLevel(plant_albedo,plant_sampler,at,kind.grid.w,lod);
    out.surface=textureSampleLevel(plant_surface,plant_sampler,at,kind.grid.w,lod);
    // Use the exact same reprojection as the dry crown. Reject snow behind
    // nearer foliage before blending views. Depth is encoded over 2*radius.
    if kind.frames.y!=0u && globals.crown.w>0. && globals.film_origin.w>0. {
        let layer=textureSampleLevel(plant_snow,plant_sampler,at,kind.frames.y-1u,lod).rg;
        if out.albedo.a<0.5 || (out.surface.b-layer.g)*2.*radius<0.16 {
            out.snow=layer.r;
        }
    }
    out.point=c+q;
    return out;
}
struct PlantBlend {snow:f32,color:vec3<f32>,coverage:f32,normal:vec3<f32>,point:vec3<f32>,transmission:f32};
fn plant_blend(kind:PlantKind,frames:vec3<u32>,weights:vec3<f32>,origin:vec3<f32>,direction:vec3<f32>,lod:f32)->PlantBlend {
    var out:PlantBlend;out.color=vec3<f32>(0.0);out.coverage=0.0;out.normal=vec3<f32>(0.0);out.point=vec3<f32>(0.0);out.transmission=0.0;
    var total=0.0;
    for(var k=0u;k<3u;k+=1u) {
        if weights[k]<=0.0 {continue;}
        let s=plant_sample(kind,frames[k],origin,direction,lod);
        out.snow+=weights[k]*s.snow;
        let w=weights[k]*max(s.albedo.a,s.snow);
        out.coverage+=weights[k]*s.albedo.a;total+=w;
        out.color+=s.albedo.rgb*w;out.normal+=plant_octahedral_decode(s.surface.rg)*w;
        out.point+=s.point*w;out.transmission+=s.surface.a*w;
    }
    if total>0.0 {out.color/=total;out.point/=total;out.transmission/=total;}
    out.normal=select(-direction,normalize(out.normal),dot(out.normal,out.normal)>1e-8);
    return out;
}

struct PlantOut {
    @builtin(position) clip:vec4<f32>,
    @location(0) world:vec3<f32>,
    @location(1) @interpolate(flat) instance:u32,
    @location(2) @interpolate(flat) frames:vec3<u32>,
    @location(3) @interpolate(flat) weights:vec3<f32>,
    @location(4) @interpolate(flat) lod:f32,
    // How far the wind has moved the card here: the image is shaded and
    // shadowed where it is drawn, as its swayed shadow caster sees it.
    @location(5) sway:vec3<f32>,
};
const PLANT_CORNERS=array<vec2<f32>,6>(vec2<f32>(-1.0,-1.0),vec2<f32>(1.0,-1.0),vec2<f32>(-1.0,1.0),vec2<f32>(-1.0,1.0),vec2<f32>(1.0,-1.0),vec2<f32>(1.0,1.0));
// The card in PLANT_CARD_ROWS bands stacked up its height (6 vertices
// each), so the wind bends it along a curve as it bends the wood, instead
// of shearing it as one flat plane. x is -1 or 1, y runs -1 to 1.
const PLANT_CARD_ROWS:u32=4u;
fn plant_corner(vertex:u32)->vec2<f32>{
    let c=PLANT_CORNERS[vertex%6u];
    let row=f32(vertex/6u)+0.5*(c.y+1.0);
    return vec2<f32>(c.x,row*2.0/f32(PLANT_CARD_ROWS)-1.0);
}
fn plant_center(p:FarPlant,kind:PlantKind)->vec3<f32> {return p.position_scale.xyz+plant_rotate(p.rotation,kind.center_radius.xyz*p.position_scale.w);}
// The card's extent along its right and up axes (low x, high x, low y,
// high y; plant units): the union of the chosen frames' silhouettes, each
// widened by how far depth can shift it between that frame's direction and
// the view's, and never beyond the bounding sphere. Empty card area costs
// fragments, so tall narrow trees get tall narrow cards.
fn plant_card(kind:PlantKind,chosen:PlantFrames,v:vec3<f32>)->vec4<f32> {
    let n=kind.grid.x;let radius=kind.center_radius.w;
    var e=vec4<f32>(1e9,-1e9,1e9,-1e9);
    for(var k=0u;k<3u;k+=1u) {
        if chosen.weights[k]<=0.0 {continue;}
        let index=chosen.frames[k];let r=plant_rects[kind.frames.x+index];
        let forward=plant_frame_direction(vec2<f32>(f32(index%n),f32(index/n)),f32(n));
        let margin=radius*sqrt(max(1.0-dot(forward,v)*dot(forward,v),0.0));
        e=vec4<f32>(min(e.x,r.x-r.z-margin),max(e.y,r.x+r.z+margin),min(e.z,r.y-r.w-margin),max(e.w,r.y+r.w+margin));
    }
    if e.x>e.y {return vec4<f32>(-radius,radius,-radius,radius);}
    return clamp(e,vec4<f32>(-radius),vec4<f32>(radius));
}
// The trunk's sway at a distant plant: the card shears with the top of the
// tree, as the geometry's cantilever does; its image stays put on the card.
fn plant_far_sway(p:FarPlant,kind:PlantKind,world:vec3<f32>)->vec3<f32>{
    let w=kind.wind;
    if globals.plant_wind[0].w<=0.0 || w.w<=0.0 {return world;}
    let scale=abs(p.position_scale.w);
    let h=max(world.y-p.position_scale.y-w.z*scale,0.0);
    // The same drag, spring, softness and saturation as the near wood
    // (plant_sway), so the image leans as far, as soon and the same way.
    let root=plant_place(p.position_scale.xyz).xz;
    let soft=0.75+0.5*plant_hash1(dot(root,vec2<f32>(1.7,9.3)));
    let drag=plant_drag(root,w.y/sqrt(soft),kind.limbs.z/sqrt(soft));
    // One coherent bend per row. The cropped card changes shape with
    // azimuth, but the actual mean reach of this tree does not.
    let r=kind.limbs.w*scale*clamp(h/max(kind.center_radius.w*scale,1e-3),0.0,1.0);
    let trunk=plant_stem(drag.spring,w.x*soft,h,w.w);
    let force=length(drag.limbs);
    let bend=plant_limb(force*kind.limbs.x*soft*pow(r,max(kind.limbs.y,1.0)),r);
    let calm=plant_far_calm(p.position_scale.xyz);
    let off=(trunk+drag.limbs*(bend/max(force,1e-6)))*calm;
    return world+vec3<f32>(off.x,-0.5*dot(trunk,trunk)*calm*calm/max(h,0.5),off.y);
}
// A card facing the eye through the bounding sphere, pulled half a radius
// toward the viewer so seen from above its lower half stays out of the ground.
@vertex fn vs_plant_impostor(@builtin(vertex_index) vertex:u32,@builtin(instance_index) instance:u32)->PlantOut {
    let p=far_plants[instance];let kind=plant_kinds[p.pack.x];
    // Some near trees need the image for the shadow pass only.
    if bitcast<f32>(p.pack.z)>=1.0 {var skip:PlantOut;skip.clip=vec4<f32>(0.0,0.0,-2.0,1.0);return skip;}
    let center=plant_center(p,kind);let radius=kind.center_radius.w*abs(p.position_scale.w);
    let toward=globals.view_position.xyz-center;let distance=max(length(toward),1e-3);let v=toward/distance;
    let right=plant_basis_right(v);let up=cross(v,right);let q=plant_corner(vertex);
    let local=plant_unrotate(p.rotation,v);
    let chosen=plant_frames(local,kind.grid.x);
    let e=plant_card(kind,chosen,local)*abs(p.position_scale.w);
    let world=center+v*radius*0.5+right*select(e.x,e.y,q.x>0.0)+up*mix(e.z,e.w,0.5*(q.y+1.0));
    // The card moves only across the view: moving it along the view would
    // change its flat depth, and neighbouring cards would swap in front of
    // one another as the wind comes and goes.
    let stem=world-v*radius*0.5;
    let sway=plant_far_sway(p,kind,stem)-stem;
    var out:PlantOut;out.clip=globals.view_projection*vec4<f32>(world+sway-v*dot(sway,v),1.0);out.world=world;out.sway=sway;out.instance=instance;
    out.frames=chosen.frames;out.weights=chosen.weights;
    let pixels=2.0*radius*plant_params.view.x/distance;
    out.lod=clamp(log2(f32(kind.grid.y)/max(pixels,1.0)),0.0,f32(kind.grid.z-1u));
    return out;
}
@fragment fn fs_plant_impostor(in:PlantOut)->@location(0) vec4<f32> {
    let p=far_plants[in.instance];let kind=plant_kinds[p.pack.x];let scale=p.position_scale.w;
    // All atlas reads have explicit LOD. Skip pixels owned by geometry
    // before fetching the three frames, and light only the covered crown.
    let geometry=bitcast<f32>(p.pack.z);
    if geometry>0.0 && !plant_image_pixel(in.clip.xy,1.0-geometry) {discard;}
    let origin=plant_unrotate(p.rotation,globals.view_position.xyz-p.position_scale.xyz)/scale;
    let at=plant_unrotate(p.rotation,in.world-p.position_scale.xyz)/scale;
    let b=plant_blend(kind,in.frames,in.weights,origin,normalize(at-origin),in.lod);
    let covered=b.snow>=0.5 && !drift_missing(b.point);
    if b.coverage<0.5 && !covered {discard;}
    var v:VertexOut;
    v.world=p.position_scale.xyz+plant_rotate(p.rotation,b.point*scale)+in.sway;
    v.clip=globals.view_projection*vec4<f32>(v.world,1.0);
    v.normal=plant_rotate(p.rotation,b.normal);v.color=b.color;v.rest=b.point;
    if covered {
        v.color=globals.snow_color.xyz;
        v.normal=normalize(globals.crown.xyz+0.3*v.normal);
    }
    v.material=plant_params.material.x+select(0u,1u,!covered && b.transmission>0.07);
    v.material_projection_weights=vec3<f32>(0.0);
    let shaded=shade_surface_with_map(v,true,-1.,true,false);
    return vec4<f32>(shaded.color,1.0);
}

struct PlantShadowOut {
    @builtin(position) clip:vec4<f32>,
    @location(0) world:vec3<f32>,
    @location(1) @interpolate(flat) instance:u32,
    @location(2) @interpolate(flat) frames:vec3<u32>,
    @location(3) @interpolate(flat) weights:vec3<f32>,
};
// The card faces the light; its frames are those nearest the sun's direction.
@vertex fn vs_plant_shadow(@builtin(vertex_index) vertex:u32,@builtin(instance_index) instance:u32)->PlantShadowOut {
    let p=far_plants[instance];let kind=plant_kinds[p.pack.x];
    let center=plant_center(p,kind);let radius=kind.center_radius.w*abs(p.position_scale.w);
    if p.pack.w==0u {var skip:PlantShadowOut;skip.clip=vec4<f32>(0.0,0.0,-2.0,1.0);return skip;}
    let v=-normalize(globals.light.xyz);let right=plant_basis_right(v);let up=cross(v,right);let q=plant_corner(vertex);
    // A quarter radius away from the sun: the crown's sunlit half never
    // compares against its own flat caster.
    let local=plant_unrotate(p.rotation,v);
    let chosen=plant_frames(local,kind.grid.x);
    let e=plant_card(kind,chosen,local)*abs(p.position_scale.w);
    let world=center-v*radius*0.25+right*select(e.x,e.y,q.x>0.0)+up*mix(e.z,e.w,0.5*(q.y+1.0));
    let stem=world+v*radius*0.25;
    let sway=plant_far_sway(p,kind,stem)-stem;
    var out:PlantShadowOut;out.clip=globals.shadow_projection*vec4<f32>(world+sway,1.0);out.world=world;out.instance=instance;
    out.frames=chosen.frames;out.weights=chosen.weights;
    return out;
}
@fragment fn fs_plant_shadow(in:PlantShadowOut) {
    let p=far_plants[in.instance];let kind=plant_kinds[p.pack.x];let scale=p.position_scale.w;
    let share=bitcast<f32>(p.pack.w);
    if share<1.0 && !plant_image_pixel(in.clip.xy,share) {discard;}
    let direction=plant_unrotate(p.rotation,normalize(globals.light.xyz));
    let at=plant_unrotate(p.rotation,in.world-p.position_scale.xyz)/scale;
    let b=plant_blend(kind,in.frames,in.weights,at-direction*kind.center_radius.w*4.0,direction,1.0);
    let covered=b.snow>=0.5 && !drift_missing(b.point);
    if b.coverage<0.5 && !covered {discard;}
}
