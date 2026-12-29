@group(0) @binding(23) var biome_light:texture_2d_array<f32>;

// One texel per climate sample, including the outer shared tile boundary.
// The metric changes with residency, never with the camera or sun.
fn biome_layer(world:vec3<f32>,layer:i32)->vec4<f32> {
    let m=globals.biome_metric;
    let uv=((world.xz-m.x)*m.y+0.5)*m.z;
    return textureSampleLevel(biome_light,environment_sampler,uv,layer,0.);
}
fn biome_active()->bool {return globals.biome_metric.w>0.;}
