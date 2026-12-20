// Plant leaves as copies of their species' leaf geometry: every leaf or
// shoot is one placement of a template. A copy long on screen draws the
// geometry; a short one draws the geometry's two crossed cards. The placed
// point goes through the shared plant path (wind, crown light) and shades
// with the plant's own leaf material. Appended to the scene shader.
struct FoliageVertex {position:vec4<f32>,normal:vec4<f32>};
// Position and scale, then rotation (quaternion), in the plant's frame.
struct FoliagePlacement {position_scale:vec4<f32>,rotation:vec4<f32>};
// Plant position and scale, rotation, leaf tint, and (material, -, -, -).
struct FoliagePlant {position_scale:vec4<f32>,rotation:vec4<f32>,tint:vec4<f32>,material:vec4<u32>};
// A template's card: extents low (xyz) and its image layer (w), then high.
struct FoliageCardInfo {low:vec4<f32>,high:vec4<f32>};
@group(1) @binding(0) var<storage,read> foliage_vertices:array<FoliageVertex>;
@group(1) @binding(1) var<storage,read> foliage_placements:array<FoliagePlacement>;
@group(1) @binding(2) var<storage,read> foliage_plants:array<FoliagePlant>;
// This draw's selected copies: plant in the high bits, placement in the low.
@group(1) @binding(3) var<storage,read> foliage_list:array<vec2<u32>>;
@group(1) @binding(4) var<storage,read> foliage_template_of:array<u32>;
@group(1) @binding(5) var<storage,read> foliage_cards:array<FoliageCardInfo>;
@group(1) @binding(6) var foliage_card_image:texture_2d_array<f32>;
@group(1) @binding(7) var foliage_card_sampler:sampler;
const FOLIAGE_PLACEMENT_BITS:u32=21u;
fn foliage_rotate(q:vec4<f32>,v:vec3<f32>)->vec3<f32> {let t=2.0*cross(q.xyz,v);return v+q.w*t+cross(q.xyz,t);}
fn foliage_instance(plant:FoliagePlant)->StaticInstance {
    let s=plant.position_scale.w;let q=plant.rotation;
    var i:StaticInstance;
    i.x=vec4<f32>(foliage_rotate(q,vec3<f32>(s,0.0,0.0)),0.0);
    i.y=vec4<f32>(foliage_rotate(q,vec3<f32>(0.0,s,0.0)),0.0);
    i.z=vec4<f32>(foliage_rotate(q,vec3<f32>(0.0,0.0,s)),0.0);
    i.translation=vec4<f32>(plant.position_scale.xyz,1.0);
    i.tint=plant.tint.xyz;i.material=plant.material.x;
    return i;
}
struct FoliageCopy {beam:u32,code:u32,image_share:f32,shadow_share:f32,placement:u32,placed:FoliagePlacement,instance:StaticInstance,scale:f32};
fn foliage_copy(instance:u32)->FoliageCopy {
    let item=foliage_list[instance];let entry=item.x;
    var out:FoliageCopy;
    out.scale=bitcast<f32>(item.y);
    out.placement=entry&((1u<<FOLIAGE_PLACEMENT_BITS)-1u);
    out.placed=foliage_placements[out.placement];
    let plant=foliage_plants[entry>>FOLIAGE_PLACEMENT_BITS];
    out.instance=foliage_instance(plant);
    out.beam=plant.material.w;
    out.code=foliage_template_of[2u*out.placement+1u];
    out.image_share=1.0-plant.tint.w;
    out.shadow_share=bitcast<f32>(plant.material.z);
    return out;
}
fn foliage_local(c:FoliageCopy,p:vec3<f32>)->vec3<f32> {
    return c.placed.position_scale.xyz+foliage_rotate(c.placed.rotation,p*c.placed.position_scale.w);
}
@vertex fn vs_plant_foliage(@builtin(vertex_index) vertex:u32,@builtin(instance_index) instance:u32)->VertexOut {
    let c=foliage_copy(instance);let i=c.instance;let v=foliage_vertices[vertex];
    let local=foliage_local(c,v.position.xyz);let n=foliage_rotate(c.placed.rotation,v.normal.xyz);
    var out:VertexOut;
    out.image_share=c.image_share;
    let posed=beam_vertex(i,local,c.beam,c.code);
    out.world=posed.world;
    out.clip=globals.view_projection*vec4<f32>(out.world,1.0);
    out.normal=normalize(mat3x3<f32>(i.x.xyz,i.y.xyz,i.z.xyz)*beam_rotate(posed.rotation,n));
    out.color=i.tint*foliage_light(local,i.material);
    out.rest=local;out.material=i.material;out.material_projection_weights=abs(n);
    return out;
}
@vertex fn vs_plant_foliage_shadow(@builtin(vertex_index) vertex:u32,@builtin(instance_index) instance:u32)->ShadowOut {
    let c=foliage_copy(instance);let local=foliage_local(c,foliage_vertices[vertex].position.xyz);
    var out:ShadowOut;
    out.clip=globals.shadow_projection*vec4<f32>(beam_vertex(c.instance,local,c.beam,c.code).world,1.);
    out.rest=local;out.material=c.instance.material;
    out.image_share=c.shadow_share;
    return out;
}
// Two crossed cards, six corners each: the length/normal plane, then the
// length/side plane.
const FOLIAGE_CORNERS=array<vec2<f32>,6>(vec2<f32>(0.0,0.0),vec2<f32>(1.0,0.0),vec2<f32>(0.0,1.0),vec2<f32>(0.0,1.0),vec2<f32>(1.0,0.0),vec2<f32>(1.0,1.0));
struct FoliageCardCorner {local:vec3<f32>,uv:vec2<f32>,layer:u32};
fn foliage_card_corner(c:FoliageCopy,vertex:u32)->FoliageCardCorner {
    let card=foliage_cards[foliage_template_of[2u*c.placement]];
    let plane=vertex/6u;let q=FOLIAGE_CORNERS[vertex%6u];
    var p=vec3<f32>(mix(card.low.x,card.high.x,q.x),0.0,0.0);
    if plane==0u {p.y=mix(card.low.y,card.high.y,q.y);} else {p.z=mix(card.low.z,card.high.z,q.y);}
    // A thinned card grows about its centre.
    let centre=vec3<f32>(0.5*(card.low.x+card.high.x),select(0.0,0.5*(card.low.y+card.high.y),plane==0u),select(0.5*(card.low.z+card.high.z),0.0,plane==0u));
    p=centre+(p-centre)*c.scale;
    var out:FoliageCardCorner;
    out.local=foliage_local(c,p);out.uv=vec2<f32>(q.x,(f32(plane)+q.y)*0.5);out.layer=u32(card.low.w);
    return out;
}
struct FoliageCardOut {
    @builtin(position) clip:vec4<f32>,
    @location(0) world:vec3<f32>,
    @location(1) color:vec3<f32>,
    @location(2) rest:vec3<f32>,
    @location(3) @interpolate(flat) material:u32,
    @location(4) uv:vec2<f32>,
    @location(5) @interpolate(flat) layer:u32,
    // The template's axes in the world, to turn the image's normals.
    @location(6) axis_x:vec3<f32>,
    @location(7) axis_y:vec3<f32>,
    @location(8) axis_z:vec3<f32>,
    @location(9) @interpolate(flat) image_share:f32,
};
@vertex fn vs_plant_foliage_card(@builtin(vertex_index) vertex:u32,@builtin(instance_index) instance:u32)->FoliageCardOut {
    let c=foliage_copy(instance);let i=c.instance;let k=foliage_card_corner(c,vertex);
    let m=mat3x3<f32>(i.x.xyz,i.y.xyz,i.z.xyz);
    var out:FoliageCardOut;
    out.image_share=c.image_share;
    let posed=beam_vertex(i,k.local,c.beam,c.code);
    out.world=posed.world;
    out.clip=globals.view_projection*vec4<f32>(out.world,1.0);
    out.color=i.tint*foliage_light(k.local,i.material);
    out.rest=k.local;out.material=i.material;out.uv=k.uv;out.layer=k.layer;
    out.axis_x=normalize(m*beam_rotate(posed.rotation,foliage_rotate(c.placed.rotation,vec3<f32>(1.0,0.0,0.0))));
    out.axis_y=normalize(m*beam_rotate(posed.rotation,foliage_rotate(c.placed.rotation,vec3<f32>(0.0,1.0,0.0))));
    out.axis_z=normalize(m*beam_rotate(posed.rotation,foliage_rotate(c.placed.rotation,vec3<f32>(0.0,0.0,1.0))));
    return out;
}
fn foliage_unoctahedral(e:vec2<f32>)->vec3<f32> {
    let f=e*2.0-1.0;var n=vec3<f32>(f.x,1.0-abs(f.x)-abs(f.y),f.y);
    let t=max(-n.y,0.0);n.x+=select(t,-t,n.x>=0.0);n.z+=select(t,-t,n.z>=0.0);
    return normalize(n);
}
@fragment fn fs_plant_foliage_card(in:FoliageCardOut,@builtin(front_facing) front:bool)->@location(0) vec4<f32> {
    let texel=textureSample(foliage_card_image,foliage_card_sampler,in.uv,in.layer);
    if texel.a<0.5 || (in.image_share>0.0 && plant_image_pixel(in.clip.xy,in.image_share)) {discard;}
    let n=foliage_unoctahedral(texel.rg);
    var v:VertexOut;
    v.clip=in.clip;v.world=in.world;v.color=in.color;v.rest=in.rest;v.material=in.material;
    // The image's normal faces the card's viewer side; flip it with the face.
    let facing=select(-1.0,1.0,front);
    v.normal=normalize(in.axis_x*n.x+(in.axis_y*n.y+in.axis_z*n.z)*facing);
    v.material_projection_weights=abs(n);
    return vec4<f32>(shade_surface(v,true).color,1.0);
}
struct FoliageCardShadow {
    @builtin(position) clip:vec4<f32>,
    @location(0) uv:vec2<f32>,
    @location(1) @interpolate(flat) layer:u32,
    @location(2) @interpolate(flat) image_share:f32,
};
@vertex fn vs_plant_foliage_card_shadow(@builtin(vertex_index) vertex:u32,@builtin(instance_index) instance:u32)->FoliageCardShadow {
    let c=foliage_copy(instance);let k=foliage_card_corner(c,vertex);
    var out:FoliageCardShadow;
    out.clip=globals.shadow_projection*vec4<f32>(beam_vertex(c.instance,k.local,c.beam,c.code).world,1.0);
    out.image_share=c.shadow_share;
    out.uv=k.uv;out.layer=k.layer;
    return out;
}
@fragment fn fs_plant_foliage_card_shadow(in:FoliageCardShadow) {
    if in.image_share>0.0 && plant_image_pixel(in.clip.xy,in.image_share) {discard;}
    if textureSampleLevel(foliage_card_image,foliage_card_sampler,in.uv,in.layer,0.0).a<0.5 {discard;}
}

// A retained drift bridges neighbouring shoots. Anchor it in the deformed
// beam frame but keep its upper surface aligned with local gravity.
fn crown_pillow(c:FoliageCopy,vertex:u32)->VertexOut {
    let i=c.instance;
    let local=foliage_local(c,vec3<f32>(0.46,0.,0.));
    let posed=beam_vertex(i,local,c.beam,c.code);
    let up=globals.crown.xyz;
    let tangent=mat3x3<f32>(i.x.xyz,i.y.xyz,i.z.xyz)*beam_rotate(posed.rotation,foliage_rotate(c.placed.rotation,vec3<f32>(1.,0.,0.)));
    var side=cross(up,tangent);
    if dot(side,side)<0.00001 {side=cross(up,select(vec3<f32>(1.,0.,0.),vec3<f32>(0.,0.,1.),abs(up.x)>0.8));}
    side=normalize(side);
    let basis=mat3x3<f32>(cross(side,up),up,side);
    let q=foliage_vertices[vertex].position.xyz;
    let h=c.placement*747796405u+2891336453u;
    let seed=f32(h>>16u)/65536.;
    let exposure=foliage_light(local,i.material);
    let growth=sqrt(clamp(globals.crown.w/0.028,0.,1.))*smoothstep(0.,0.16+0.55*seed,globals.film_origin.w);
    let span=clamp(length(tangent)*c.placed.position_scale.w*2.15,0.29,0.55);
    let variation=f32(h&65535u)/65536.;
    let thickness=0.078+globals.crown.w*2.85;
    let parent=vec3<f32>(span,thickness,span*(0.55+0.23*seed));
    let size=growth*(0.83+0.47*seed)*mix(0.72,1.,exposure);
    var radii=parent;
    var offset=vec3<f32>(0.,0.46*thickness,0.);
    if c.scale<0. {
        let direction=select(-1.,1.,(h&256u)!=0u);
        offset+=parent*vec3<f32>(direction*(0.24+0.32*variation),0.54,0.62*seed-0.31);
        radii*=vec3<f32>(0.47+0.23*seed,0.65+0.26*variation,0.74);
    }
    // A smooth overhang at the ends, with normals transformed by the
    // inverse transpose of the same bend and nonuniform scale.
    let bend=0.28+0.32*variation;
    let slope=(variation-0.5)*0.55;
    let dome=vec3<f32>(q.x,q.y-bend*q.x*q.x+slope*q.x,q.z);
    let n=vec3<f32>(q.x+q.y*(2.*bend*q.x-slope),q.y,q.z);
    var out:VertexOut;
    if u32(materials.items[i.material].detail_domain.w)!=3u {return out;}
    let shift=offset*select(abs(c.scale),1.,c.scale<0.);
    out.world=posed.world+size*(basis*(shift+dome*radii*abs(c.scale)));
    out.clip=globals.view_projection*vec4<f32>(out.world,1.);
    out.normal=normalize(basis*(n/radii));
    out.color=globals.snow_color.xyz*mix(vec3<f32>(0.55,0.65,0.78),vec3<f32>(1.),smoothstep(-0.7,0.6,q.y))*mix(0.78,1.,exposure);
    out.rest=local;
    out.material=0u;
    out.image_share=c.image_share;
    return out;
}
@vertex fn vs_crown_pillow(@builtin(vertex_index) vertex:u32,@builtin(instance_index) instance:u32)->VertexOut {
    return crown_pillow(foliage_copy(instance),vertex);
}
@vertex fn vs_crown_pillow_shadow(@builtin(vertex_index) vertex:u32,@builtin(instance_index) instance:u32)->ShadowOut {
    let c=foliage_copy(instance);
    let v=crown_pillow(c,vertex);
    var out:ShadowOut;
    out.clip=globals.shadow_projection*vec4<f32>(v.world,1.);
    out.rest=v.rest;
    out.material=v.material;
    out.image_share=c.shadow_share;
    return out;
}

// Short-range scattering inside snow softens the needle shadows. Keep
// directional contrast and the scene air path at the cluster boundary.
@fragment fn fs_crown_pillow(in:VertexOut)->@location(0) vec4<f32> {
    let n=normalize(in.normal);
    let sky=smoothstep(-0.85,0.65,dot(n,globals.crown.xyz));
    let direct=max(0.,dot(n,-normalize(globals.light.xyz)));
    let sun=visibility(in.world+n*0.008);
    let fill=mix(0.31,0.68,sky);
    let light=mix(fill,1.,globals.light.w)+(1.-globals.light.w)*(1.-fill)*sun*direct;
    let color=atmosphere_surface(in.color*light,in.world);
    if in.image_share>0. && plant_image_pixel(in.clip.xy,in.image_share) {discard;}
    if outside_horizon(in.world) {discard;}
    return vec4<f32>(color,1.);
}
