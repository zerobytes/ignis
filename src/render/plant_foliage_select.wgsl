// Per copy of a leaf geometry, on the GPU: is it in view, and is it long
// enough on screen to need its geometry, or does its card do? Survivors are
// appended to their template's geometry or card list and counted into that
// list's indirect draw.
struct SelectPlacement {position_scale:vec4<f32>,rotation:vec4<f32>};
struct SelectPlant {position_scale:vec4<f32>,rotation:vec4<f32>,tint:vec4<f32>,material:vec4<u32>};
// A plant and one of its leaf geometries: the copies' range and the lists.
struct SelectJob {plant:u32,first:u32,count:u32,kind:u32};
// List starts (u32 units) of a template's geometry and card lists.
// reach: its card serves copies up to this many times lod.x (f32 bits).
struct SelectTemplate {geometry:u32,card:u32,reach:u32,snow:u32,coarse_snow:u32};
// planes: view frustum (xyz normal inward, w offset); eye xyz and focal
// length in pixels; lod: geometry from this many pixels of copy length,
// whether to cull to the frustum, the air's extinction per metre (a copy
// the air dims needs its geometry only as late as a smaller one would).
struct SelectParams {planes:array<vec4<f32>,6>,eye:vec4<f32>,lod:vec4<f32>,snow:vec4<f32>};
@group(0) @binding(0) var<storage,read> select_placements:array<SelectPlacement>;
@group(0) @binding(1) var<storage,read> select_plants:array<SelectPlant>;
@group(0) @binding(2) var<storage,read> select_jobs:array<SelectJob>;
@group(0) @binding(3) var<storage,read> select_templates:array<SelectTemplate>;
@group(0) @binding(4) var<uniform> select_params:SelectParams;
// Indirect draws, five words each: template t's geometry, card and two snow LOD
// draws begin at 4t; the instance count is word 1.
@group(0) @binding(5) var<storage,read_write> select_args:array<atomic<u32>>;
// Entries: plant and placement, then the card's scale (f32 bits).
@group(0) @binding(6) var<storage,read_write> select_list:array<vec2<u32>>;
const SELECT_PLACEMENT_BITS:u32=21u;
fn select_rotate(q:vec4<f32>,v:vec3<f32>)->vec3<f32> {let t=2.0*cross(q.xyz,v);return v+q.w*t+cross(q.xyz,t);}
@compute @workgroup_size(64) fn select_foliage(@builtin(global_invocation_id) id:vec3<u32>) {
    let job=select_jobs[id.y];
    if id.x>=job.count {return;}
    let placement=job.first+id.x;
    let plant=select_plants[job.plant];
    if select_params.lod.y<0.5 && bitcast<f32>(plant.material.z)>=1.0 {return;}
    let c=select_placements[placement];
    let s=plant.position_scale.w;
    let local=c.position_scale.xyz+select_rotate(c.rotation,vec3<f32>(0.5*c.position_scale.w,0.0,0.0));
    let center=plant.position_scale.xyz+select_rotate(plant.rotation,local*s);
    let length=c.position_scale.w*abs(s);
    // Account for wind and the loaded rod before rejecting a rest-space leaf.
    let margin=select(0.58*distance(center,plant.position_scale.xyz),1.2*distance(center,plant.position_scale.xyz)+0.7,plant.material.w>0u);
    let radius=0.75*length+margin;
    if select_params.lod.y>0.5 {
        for(var k=0u;k<6u;k+=1u) {
            let p=select_params.planes[k];
            if dot(p.xyz,center)+p.w< -radius {return;}
        }
    }
    let d=max(distance(center,select_params.eye.xyz),0.01);
    let px=select_params.eye.w*length*exp(-select_params.lod.z*d)/d;
    let t=select_templates[job.kind];
    // One persistent support per sixteen shoots, independent of leaf LOD.
    if select_params.snow.x>0. && d<54. {
        let group_hash=((id.x>>4u)+job.first)*2654435769u;
        if (id.x&15u)==(group_hash>>28u) {
            // Stack only where both lobes resolve. Negative scale tags the
            // smaller lobe, whose centre stays inside its parent while fading.
            let fine=d<11.+3.*f32(group_hash&255u)/255.;
            let draw=4u*job.kind+select(3u,2u,fine);
            let fade=1.-smoothstep(34.,54.,d);
            let stack=(1.-smoothstep(6.,11.,d))*smoothstep(0.003,0.019,select_params.snow.x);
            let pair=stack>0. && (group_hash&3u)!=0u;
            let k=atomicAdd(&select_args[draw*5u+1u],select(1u,2u,pair));
            let start=select(t.coarse_snow,t.snow,fine)+k;
            let entry=(job.plant<<SELECT_PLACEMENT_BITS)|placement;
            select_list[start]=vec2<u32>(entry,bitcast<u32>(fade));
            if pair {select_list[start+1u]=vec2<u32>(entry,bitcast<u32>(-stack));}
        }
    }
    let geometry=px>select_params.lod.x*bitcast<f32>(t.reach);
    // Small cards thin out: a nested, well-mixed share stays, each enlarged
    // by the inverse square root so the crown's coverage holds.
    var scale=1.0;
    if !geometry && px<select_params.lod.w {
        let keep=max(px/select_params.lod.w,0.12);
        var h=placement*747796405u+2891336453u;h=((h>>((h>>28u)+4u))^h)*277803737u;h=(h>>22u)^h;
        if f32(h&0xffffu)/65536.0>=keep {return;}
        scale=inverseSqrt(keep);
    }
    let draw=4u*job.kind+select(1u,0u,geometry);
    let index=atomicAdd(&select_args[draw*5u+1u],1u);
    select_list[select(t.card,t.geometry,geometry)+index]=vec2<u32>((job.plant<<SELECT_PLACEMENT_BITS)|placement,bitcast<u32>(scale));
}
