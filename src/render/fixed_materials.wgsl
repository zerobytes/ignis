@group(0) @binding(9) var fixed_small: texture_2d_array<f32>;
@group(0) @binding(10) var fixed_medium: texture_2d_array<f32>;
@group(0) @binding(11) var fixed_large: texture_2d_array<f32>;
@group(0) @binding(12) var fixed_sampler: sampler;
fn fixed_channels(image:texture_2d_array<f32>,layer:i32,uv:vec2<f32>,lod:f32,constant:bool,emission:vec4<f32>)->SurfaceSample {
    var e=emission;
    if !constant { e=textureSampleLevel(image,fixed_sampler,uv,layer+2,lod); }
    return SurfaceSample(textureSampleLevel(image,fixed_sampler,uv,layer,lod),textureSampleLevel(image,fixed_sampler,uv,layer+1,lod),e);
}
fn fixed_gpu_sample(info:vec4<u32>,uv:vec2<f32>,lod:f32)->SurfaceSample {
    let m=procedural_data.items[info.y+5u];let b=u32(m.x);let layer=i32(m.y);
    // Smaller periodic tiles are repeated within the array slice. The authored
    // mip chain and explicit footprint LOD retain their metric sample frequency.
    let q=fract(uv)*m.z;
    let e=procedural_data.items[info.y+4u];let constant=m.w>0.5;
    switch b {
        case 0u: { return fixed_channels(fixed_small,layer,q,lod,constant,e); }
        case 1u: { return fixed_channels(fixed_medium,layer,q,lod,constant,e); }
        default: { return fixed_channels(fixed_large,layer,q,lod,constant,e); }
    }
}
