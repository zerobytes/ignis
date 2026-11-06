// Models remain indexed and shared. Each occurrence fetches only its transform.
struct MicroBlock {
    row0:vec4<f32>,row1:vec4<f32>,row2:vec4<f32>,
    normal0:vec4<f32>,normal1:vec4<f32>,normal2:vec4<f32>,
};
struct MicroObject {world:mat4x4<f32>,tint:vec3<f32>,material:u32};
@group(1) @binding(0) var<storage,read> micro_blocks:array<MicroBlock>;
@group(1) @binding(1) var<storage,read> micro_objects:array<MicroObject>;
fn micro_position(b:MicroBlock,p:vec3<f32>)->vec3<f32>{
    let v=vec4<f32>(p,1.);return vec3<f32>(dot(b.row0,v),dot(b.row1,v),dot(b.row2,v));
}
@vertex fn vs_micro(@location(0) p:vec3<f32>,@location(1) n:vec3<f32>,
    @location(6) block:u32,@location(7) object:u32)->VertexOut {
    let b=micro_blocks[block];let o=micro_objects[object];let local=micro_position(b,p);
    let normal=normalize(vec3<f32>(dot(b.normal0.xyz,n),dot(b.normal1.xyz,n),dot(b.normal2.xyz,n)));
    var out:VertexOut;out.world=(o.world*vec4<f32>(local,1.)).xyz;
    out.clip=globals.view_projection*vec4<f32>(out.world,1.);
    out.normal=normalize(mat3x3<f32>(o.world[0].xyz,o.world[1].xyz,o.world[2].xyz)*normal);
    out.color=o.tint;out.rest=local;out.material=o.material;
    // Approximate material projection domain: full procedural shading is retained.
    out.material_projection_weights=normal*normal;
    return out;
}
@vertex fn vs_micro_shadow(@location(0) p:vec3<f32>,@location(6) block:u32,@location(7) object:u32)->ShadowOut {
    let local=micro_position(micro_blocks[block],p);let o=micro_objects[object];
    var out:ShadowOut;out.clip=globals.shadow_projection*o.world*vec4<f32>(local,1.);
    out.rest=local;out.material=o.material;return out;
}
