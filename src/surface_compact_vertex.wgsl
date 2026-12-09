
struct CompactControl { eye:vec3<f32>, blocks:u32, ranges:array<vec4<u32>,6>, organs:array<vec4<u32>,6>, arena:vec4<u32>, organ:vec4<u32> };
@group(1) @binding(6) var<storage,read> compacted_roots:array<u32>;
@group(1) @binding(7) var<uniform> compact:CompactControl;
@vertex fn vs_field_compacted(@builtin(instance_index) instance:u32,@builtin(vertex_index) vertex:u32)->VertexOut {
    var level=0u;
    for(var l=1u;l<6u;l+=1u) {if vertex>=compact.organs[l].z {level=l;}}
    let occurrence=compacted_roots[compact.arena.x+compact.ranges[level].x*256u+instance];
    let local_vertex=vertex-compact.organs[level].z;
    let dense=compact.organs[level].w;
    if dense!=0xffffffffu && occurrence<compact.arena.w {
        let organ=u32(blade_vertices[field.levels[level].x+local_vertex].root.w);
        if organ<compacted_roots[dense] {
            let slot=compacted_roots[dense+1u+organ];
            if slot>0u {
                let bit=slot-1u;
                let mask=compacted_roots[compact.arena.y+occurrence*compact.arena.z+bit/32u];
                if (mask&(1u<<(bit%32u)))==0u {
                    var hidden:VertexOut;hidden.clip=vec4<f32>(2.0,2.0,2.0,1.0);return hidden;
                }
            }
        }
    }
    return shared_field_surface(occurrence,local_vertex,false);
}

// One indirect draw per (level, organ): the instance list holds only the
// occurrences where this organ is visible, so no hidden organ is assembled.
@vertex fn vs_field_organ(@builtin(instance_index) instance:u32,@builtin(vertex_index) vertex:u32)->VertexOut {
    var level=0u;
    for(var l=1u;l<6u;l+=1u) {if vertex>=compact.organs[l].z {level=l;}}
    let local_vertex=vertex-compact.organs[level].z;
    let organ=u32(blade_vertices[field.levels[level].x+local_vertex].root.w);
    let slot=compact.organs[level].x+compacted_roots[compact.organs[level].w+1u+organ]-1u;
    let occurrence=compacted_roots[compact.organ.y+compacted_roots[compact.organ.x+slot]+instance];
    return shared_field_surface(occurrence,local_vertex,false);
}
