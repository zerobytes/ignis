const world_ambient_enabled: bool = true;
@group(0) @binding(13) var ambient_positive: texture_3d<f32>;
@group(0) @binding(14) var ambient_negative: texture_3d<f32>;
@group(0) @binding(15) var ambient_sampler: sampler;
struct AmbientRegion {minimum:vec4<f32>,maximum:vec4<f32>};
@group(0) @binding(16) var<uniform> ambient_region:AmbientRegion;
fn world_ambient_visibility(world:vec3<f32>,normal:vec3<f32>)->f32 {
    if !world_ambient_enabled {return 1.;}
    if ambient_region.maximum.w<=0. {return 1.;}
    let p=world+normal*ambient_region.minimum.w*0.6;
    let uv=(p-ambient_region.minimum.xyz)/(ambient_region.maximum.xyz-ambient_region.minimum.xyz);
    if any(uv<vec3<f32>(0.)) || any(uv>vec3<f32>(1.)) {return 1.;}
    let positive=textureSampleLevel(ambient_positive,ambient_sampler,uv,0.).rgb;
    let negative=textureSampleLevel(ambient_negative,ambient_sampler,uv,0.).rgb;
    let weight=abs(normal);let v=dot(select(negative,positive,normal>=vec3<f32>(0.)),weight)/max(weight.x+weight.y+weight.z,0.0001);
    return mix(1.,clamp(v,0.,1.),ambient_region.maximum.w);
}

