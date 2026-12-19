// Per cluster of every plant drawn up close, on the GPU: a cluster is drawn
// when its own error projects under the tolerance and the error of the group
// that replaced it does not. Errors and spheres grow towards the roots, so
// each cluster decides alone and the chosen clusters meet without gaps.
// The air's extinction dims errors as it dims contrast.
struct SelectCluster {own:vec4<f32>,parent:vec4<f32>,errors:vec2<f32>,first:u32,count:u32,vertices:u32,pad0:u32,pad1:u32,pad2:u32};
struct SelectPlant {position_scale:vec4<f32>,rotation:vec4<f32>,tint:vec4<f32>,material:vec4<u32>};
struct SelectJob {plant:u32,first:u32,count:u32,pad:u32};
// planes: view frustum (xyz inward normal, w offset); eye xyz and focal
// length in pixels; lod: tolerance in pixels, whether to cull to the
// frustum, the air's extinction per metre.
struct SelectParams {planes:array<vec4<f32>,6>,eye:vec4<f32>,lod:vec4<f32>};
@group(0) @binding(0) var<storage,read> select_clusters:array<SelectCluster>;
@group(0) @binding(1) var<storage,read> select_plants:array<SelectPlant>;
@group(0) @binding(2) var<storage,read> select_jobs:array<SelectJob>;
@group(0) @binding(3) var<uniform> select_params:SelectParams;
// One plain indirect draw; the instance count is word 1.
@group(0) @binding(4) var<storage,read_write> select_args:array<atomic<u32>>;
@group(0) @binding(5) var<storage,read_write> select_list:array<vec2<u32>>;
fn select_rotate(q:vec4<f32>,v:vec3<f32>)->vec3<f32> {let t=2.0*cross(q.xyz,v);return v+q.w*t+cross(q.xyz,t);}
// Pixels a world error of a sphere spans, seen from the eye through air.
fn select_projected(plant:SelectPlant,sphere:vec4<f32>,error:f32)->f32 {
    if error>3.0e38 {return 3.0e38;}
    let s=abs(plant.position_scale.w);
    let center=plant.position_scale.xyz+select_rotate(plant.rotation,sphere.xyz*plant.position_scale.w);
    let d=distance(center,select_params.eye.xyz);
    let near=max(d-sphere.w*s,0.001);
    return error*s*select_params.eye.w/near*exp(-select_params.lod.z*d);
}
@compute @workgroup_size(64) fn select_clusters_main(@builtin(global_invocation_id) id:vec3<u32>) {
    let job=select_jobs[id.y];
    if id.x>=job.count {return;}
    let index=job.first+id.x;
    let plant=select_plants[job.plant];
    if select_params.lod.y<0.5 && bitcast<f32>(plant.material.z)>=1.0 {return;}
    let c=select_clusters[index];
    let tolerance=select_params.lod.x;
    if select_projected(plant,c.own,c.errors.x)>tolerance || select_projected(plant,c.parent,c.errors.y)<=tolerance {return;}
    if select_params.lod.y>0.5 {
        let s=plant.position_scale.w;
        let center=plant.position_scale.xyz+select_rotate(plant.rotation,c.own.xyz*s);
        let radius=c.own.w*abs(s)+select(0.0,1.2*distance(center,plant.position_scale.xyz)+0.7,plant.material.w>0u);
        for(var k=0u;k<6u;k+=1u) {
            let p=select_params.planes[k];
            if dot(p.xyz,center)+p.w< -radius {return;}
        }
    }
    let slot=atomicAdd(&select_args[1],1u);
    select_list[slot]=vec2<u32>(job.plant,index);
}
