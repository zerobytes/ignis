// Plant parts drawn as Horizon cluster hierarchies (wood up close): each
// instance of a draw is one selected cluster of one plant, up to 128
// triangles over the source asset's own vertices. Vertices past the
// cluster's triangles collapse to a point. The point goes through the
// shared plant path (wind, crown light) and shades with the part's own
// material. Appended to the scene shader.
// Position and rest x; normal and rest y; rest z and projection weights.
struct ClusterVertex {a:vec4<f32>,b:vec4<f32>,c:vec4<f32>};
struct ClusterInfo {own:vec4<f32>,parent:vec4<f32>,errors:vec2<f32>,first:u32,count:u32};
struct ClusterPlant {position_scale:vec4<f32>,rotation:vec4<f32>,tint:vec4<f32>,material:vec4<u32>};
@group(1) @binding(0) var<storage,read> cluster_vertices:array<ClusterVertex>;
@group(1) @binding(1) var<storage,read> cluster_indices:array<u32>;
@group(1) @binding(2) var<storage,read> cluster_infos:array<ClusterInfo>;
@group(1) @binding(3) var<storage,read> cluster_plants:array<ClusterPlant>;
// Selected clusters: (plant, cluster) pairs.
@group(1) @binding(4) var<storage,read> cluster_list:array<vec2<u32>>;
fn cluster_rotate(q:vec4<f32>,v:vec3<f32>)->vec3<f32> {let t=2.0*cross(q.xyz,v);return v+q.w*t+cross(q.xyz,t);}
fn cluster_instance(plant:ClusterPlant)->StaticInstance {
    let s=plant.position_scale.w;let q=plant.rotation;
    var i:StaticInstance;
    i.x=vec4<f32>(cluster_rotate(q,vec3<f32>(s,0.0,0.0)),0.0);
    i.y=vec4<f32>(cluster_rotate(q,vec3<f32>(0.0,s,0.0)),0.0);
    i.z=vec4<f32>(cluster_rotate(q,vec3<f32>(0.0,0.0,s)),0.0);
    i.translation=vec4<f32>(plant.position_scale.xyz,1.0);
    i.tint=plant.tint.xyz;i.material=plant.material.x;
    return i;
}
struct ClusterCorner {valid:bool,vertex:ClusterVertex,instance:StaticInstance};
fn cluster_corner(vertex:u32,instance:u32)->ClusterCorner {
    let entry=cluster_list[instance];let info=cluster_infos[entry.y];
    var out:ClusterCorner;
    out.instance=cluster_instance(cluster_plants[entry.x]);
    out.valid=vertex/3u<info.count;
    out.vertex=cluster_vertices[cluster_indices[info.first*3u+min(vertex,info.count*3u-1u)]];
    return out;
}
@vertex fn vs_plant_cluster(@builtin(vertex_index) vertex:u32,@builtin(instance_index) instance:u32)->VertexOut {
    let k=cluster_corner(vertex,instance);let i=k.instance;let v=k.vertex;
    let local=v.a.xyz;
    var out:VertexOut;
    out.world=shared_world(i,local);
    out.clip=globals.view_projection*vec4<f32>(out.world,1.0);
    if !k.valid {out.clip=vec4<f32>(0.0,0.0,-2.0,1.0);}
    out.normal=normalize(mat3x3<f32>(i.x.xyz,i.y.xyz,i.z.xyz)*v.b.xyz);
    out.color=i.tint*foliage_light(local,i.material);
    out.rest=vec3<f32>(v.a.w,v.b.w,v.c.x);out.material=i.material;out.material_projection_weights=v.c.yzw;
    return out;
}
@vertex fn vs_plant_cluster_shadow(@builtin(vertex_index) vertex:u32,@builtin(instance_index) instance:u32)->ShadowOut {
    let k=cluster_corner(vertex,instance);let v=k.vertex;
    var out=shared_shadow(v.a.xyz,vec3<f32>(v.a.w,v.b.w,v.c.x),k.instance.material,k.instance);
    if !k.valid {out.clip=vec4<f32>(0.0,0.0,-2.0,1.0);}
    return out;
}
