// Plant wood and big static meshes drawn as Horizon cluster hierarchies: each
// instance of a draw is one selected cluster of one plant, up to 128
// triangles over the source asset's own vertices. Vertices past the
// cluster's triangles collapse to a point. The point goes through the
// shared plant path (wind, crown light) and shades with the part's own
// material. Appended to the scene shader.
// Position and rest x; rest y, rest z (bits), octahedral normal (two
// snorm16), projection weights (unorm8 x, y, z).
struct ClusterVertexPacked {a:vec4<f32>,b:vec4<u32>};
struct ClusterVertex {position:vec3<f32>,rest:vec3<f32>,normal:vec3<f32>,weights:vec3<f32>};
// first: packed triangles (three 8-bit corners into the cluster's vertex
// list starting at `vertices`).
struct ClusterInfo {own:vec4<f32>,parent:vec4<f32>,errors:vec2<f32>,first:u32,count:u32,vertices:u32,pad0:u32,pad1:u32,pad2:u32};
struct ClusterPlant {position_scale:vec4<f32>,rotation:vec4<f32>,tint:vec4<f32>,material:vec4<u32>};
@group(1) @binding(0) var<storage,read> cluster_vertices:array<ClusterVertexPacked>;
@group(1) @binding(1) var<storage,read> cluster_triangles:array<u32>;
@group(1) @binding(2) var<storage,read> cluster_infos:array<ClusterInfo>;
@group(1) @binding(3) var<storage,read> cluster_plants:array<ClusterPlant>;
// Selected clusters: (plant, cluster) pairs.
@group(1) @binding(4) var<storage,read> cluster_list:array<vec2<u32>>;
@group(1) @binding(5) var<storage,read> cluster_refs:array<u32>;
fn cluster_unpack(p:ClusterVertexPacked)->ClusterVertex {
    var v:ClusterVertex;
    v.position=p.a.xyz;v.rest=vec3<f32>(p.a.w,bitcast<f32>(p.b.x),bitcast<f32>(p.b.y));
    let e=unpack2x16snorm(p.b.z);var n=vec3<f32>(e.x,1.0-abs(e.x)-abs(e.y),e.y);
    let t=max(-n.y,0.0);n.x+=select(t,-t,n.x>=0.0);n.z+=select(t,-t,n.z>=0.0);
    v.normal=normalize(n);v.weights=unpack4x8unorm(p.b.w).xyz;
    let b=p.b.w;
    if (b&0x80000000u)!=0u {
        let channels=vec3<f32>(f32((b>>12u)&31u)/31.,f32((b>>17u)&127u)/127.,f32((b>>24u)&127u)/127.);
        v.weights=vec3<f32>(f32(b&63u)/63.,f32((b>>6u)&63u)/63.,-1.-f32(pack4x8unorm(vec4<f32>(channels,0.))));
    }
    return v;
}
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
struct ClusterCorner {beam:u32,code:u32,image_share:f32,shadow_share:f32,valid:bool,vertex:ClusterVertex,instance:StaticInstance,flat:bool,face:vec3<f32>};
fn cluster_corner(vertex:u32,instance:u32)->ClusterCorner {
    let entry=cluster_list[instance];let info=cluster_infos[entry.y];
    var out:ClusterCorner;
    let plant=cluster_plants[entry.x];
    out.instance=cluster_instance(plant);
    out.image_share=1.0-plant.tint.w;
    out.shadow_share=bitcast<f32>(plant.material.z);
    out.valid=vertex/3u<info.count;
    let corner=min(vertex,info.count*3u-1u);
    let local=(cluster_triangles[info.first+corner/3u]>>(8u*(corner%3u)))&255u;
    let source_id=cluster_refs[info.vertices+local];
    out.vertex=cluster_unpack(cluster_vertices[source_id]);
    out.beam=plant.material.w;
    out.code=0u;
    if out.beam>0u {out.code=cluster_refs[info.pad0+(source_id-info.pad1)];}
    // Faceted assets shade each triangle flat: its own face normal.
    out.flat=plant.material.y!=0u;
    if out.flat {
        let packed=cluster_triangles[info.first+corner/3u];
        var q:array<vec3<f32>,3>;
        for (var c=0u;c<3u;c++) {q[c]=cluster_vertices[cluster_refs[info.vertices+((packed>>(8u*c))&255u)]].a.xyz;}
        out.face=cross(q[1]-q[0],q[2]-q[0]);
    }
    return out;
}
@vertex fn vs_plant_cluster(@builtin(vertex_index) vertex:u32,@builtin(instance_index) instance:u32)->VertexOut {
    let k=cluster_corner(vertex,instance);let i=k.instance;let v=k.vertex;
    let local=v.position;
    var out:VertexOut;
    let posed=beam_vertex(i,local,k.beam,k.code);
    out.world=branch_cap(i,local,beam_rotate(posed.rotation,v.normal),posed.world);
    out.clip=globals.view_projection*vec4<f32>(out.world,1.0);
    out.image_share=k.image_share;
    if !k.valid {out.clip=vec4<f32>(0.0,0.0,-2.0,1.0);}
    out.normal=normalize(mat3x3<f32>(i.x.xyz,i.y.xyz,i.z.xyz)*beam_rotate(posed.rotation,select(v.normal,k.face,k.flat)));
    out.color=i.tint*foliage_light(local,i.material);
    out.rest=v.rest;out.material=i.material;out.material_projection_weights=v.weights;
    return surface_vertex(out);
}
@vertex fn vs_plant_cluster_shadow(@builtin(vertex_index) vertex:u32,@builtin(instance_index) instance:u32)->ShadowOut {
    let k=cluster_corner(vertex,instance);let v=k.vertex;
    var out:ShadowOut;
    let posed=beam_vertex(k.instance,v.position,k.beam,k.code);
    let cap=branch_cap(k.instance,v.position,beam_rotate(posed.rotation,v.normal),posed.world);
    out.clip=globals.shadow_projection*vec4<f32>(cap,1.);
    out.rest=v.rest;out.material=k.instance.material;
    out.image_share=k.shadow_share;
    if !k.valid {out.clip=vec4<f32>(0.0,0.0,-2.0,1.0);}
    return out;
}
