// Conservative reciprocal-depth hierarchy. Layers share an allocation; their
// active extents halve with ceil division, preserving odd framebuffer edges.
override source_scale:u32=1u;
@group(0) @binding(0) var previous:texture_2d<f32>;
@group(0) @binding(1) var next_level:texture_storage_2d<r32float,write>;
@compute @workgroup_size(8,8) fn main(@builtin(global_invocation_id) id:vec3<u32>) {
    let size=(textureDimensions(previous)+source_scale-1u)/source_scale;
    let next_size=(size+1u)/2u;
    if any(id.xy>=next_size) {return;}
    var farthest=1.0;
    for(var y=0u;y<2u;y+=1u) {for(var x=0u;x<2u;x+=1u) {
        let point=id.xy*2u+vec2<u32>(x,y);var d=0.0;
        if all(point<size) {d=textureLoad(previous,vec2<i32>(point),0).x;}
        farthest=min(farthest,d);
    }}
    textureStore(next_level,vec2<i32>(id.xy),vec4<f32>(farthest));
}
