struct Globals {
    view_projection: mat4x4<f32>,
    shadow_projection: mat4x4<f32>,
    light: vec4<f32>,
    shadow_settings: vec4<f32>,
    view_position: vec4<f32>,
    environment: vec4<f32>,
    atmosphere: vec4<f32>,
    atmosphere_sun: vec4<f32>,
    atmosphere_right: vec4<f32>,
    atmosphere_up: vec4<f32>,
    atmosphere_forward: vec4<f32>,
    atmosphere_sky: vec4<f32>,
    atmosphere_base: vec4<f32>,
    atmosphere_detail: vec4<f32>,
    planet_optics: vec4<f32>,
    planet_radial: vec4<f32>,
    planet_space: vec4<f32>,
    planet_eye_high:vec4<f32>,planet_eye_low:vec4<f32>,
    planet_axis0:vec4<f32>,planet_axis1:vec4<f32>,planet_axis2:vec4<f32>,
    direct_light:vec4<f32>,
    grass_far:array<vec4<f32>,4>,
    // World wind for plants: [mean wind x, z (m/s), seconds, on], [gust direction x, z, travelled metres, 1 / gust wavelength],
    // [grid corner x, z, spacing, cells per side]; then per grid cell the
    // world wind's drag now and through two springs (see plant_air_at).
    plant_wind:array<vec4<f32>,4>,
    plant_air:array<vec4<f32>,512>,
    contact:array<vec4<f32>,2>,
    contact_body:array<vec4<f32>,32>,
    weather_sky:vec4<f32>,
    film_profiles:array<vec4<f32>,5>,
    film_x:vec4<f32>,
    film_z:vec4<f32>,
    film_water:vec4<f32>,
    film_origin:vec4<f32>,
    film_cells:array<vec4<u32>,256>,
    snow_color:vec4<f32>,
    snow_cells:array<vec4<u32>,64>,
    // Local up and visible depth of retained crown snow in metres.
    crown:vec4<f32>,
    sky_cover:array<vec4<u32>,64>,
    runoff_levels:array<vec4<f32>,5>,
    runoff_cells:array<vec4<u32>,1280>,
    wave_map:vec4<f32>,
    wave_light:vec4<f32>,
    wave_body:vec4<f32>,
    snow_tracks:array<vec4<f32>,24>,
    water_color:vec4<f32>,
    water_lens:vec4<f32>,
    basin:vec4<f32>,
    swell:array<vec4<f32>,8>,
    hull:array<vec4<f32>,3>,
    shore:vec4<f32>,
    shore_cells:array<vec4<u32>,1024>,
    water_projection:vec4<f32>,
    channel_metric:vec4<f32>,
    // native biome metric
};
@group(0) @binding(0) var<uniform> globals: Globals;
@group(0) @binding(1) var shadow_map: texture_depth_2d;
@group(0) @binding(2) var shadow_sampler: sampler_comparison;
fn world_ambient_visibility(world:vec3<f32>,normal:vec3<f32>)->f32 {return 1.;}
// Far meadow: continues planet grass past its blades. Same hashes as the
// patch and gust noise in surface_field.wgsl, so dry patches and wave crests
// line up across the fade.
fn meadow_hash(value:u32)->u32{var x=value;x^=x>>16u;x*=0x7feb352du;x^=x>>15u;x*=0x846ca68bu;return x^(x>>16u);}
fn meadow_corner(c:vec2<i32>,seed:u32)->f32{
    return f32(meadow_hash(bitcast<u32>(c.x)*0x27d4eb2fu^bitcast<u32>(c.y)*0x165667b1u^seed)&65535u)/65535.0;
}
// How much of a noise with this cell size a pixel of this footprint (metres)
// can show: lattice noise finer than about a pixel aliases into checkers,
// stripes and moire far away, so it fades to its mean there.
fn meadow_fade(cell:f32,footprint:f32)->f32{
    return 1.0-smoothstep(0.25*cell,0.7*cell,footprint);
}
// Use the same cell identity as field_surface. Interpolate cell variation
// instead of drawing a camera-facing silhouette for a group of plants.
fn meadow_cell(c:vec2<i32>,seed:u32)->f32 {
    let id=meadow_hash(bitcast<u32>(c.x)^(bitcast<u32>(c.y)*0x9e3779b9u)^seed);
    return f32(meadow_hash(id)&65535u)/65536.-0.5;
}
fn meadow_grain(q:vec2<f32>,seed:u32)->f32 {
    let c=vec2<i32>(floor(q));
    let f=fract(q);
    let w=f*f*(3.-2.*f);
    let a=mix(meadow_cell(c,seed),meadow_cell(c+vec2<i32>(1,0),seed),w.x);
    let b=mix(meadow_cell(c+vec2<i32>(0,1),seed),meadow_cell(c+vec2<i32>(1,1),seed),w.x);
    return mix(a,b,w.y);
}
// Periodic lattice on the padded terrain atlas chart. Shared tile edges
// have the same value and gradient, independent of the floating origin.
fn terrain_grain(q: vec2<f32>, period: i32, seed: u32) -> f32 {
    let p = q * f32(period);
    let cell = vec2<i32>(floor(p));
    let mask = vec2<i32>(period - 1);
    let f = fract(p);
    let w = f * f * (3.0 - 2.0 * f);
    let a = mix(meadow_cell(cell & mask, seed), meadow_cell((cell + vec2<i32>(1, 0)) & mask, seed), w.x);
    let b = mix(meadow_cell((cell + vec2<i32>(0, 1)) & mask, seed), meadow_cell((cell + vec2<i32>(1, 1)) & mask, seed), w.x);
    return mix(a, b, w.y);
}
fn meadow_patch(xz:vec2<f32>,footprint:f32)->f32{
    let seed=bitcast<u32>(globals.grass_far[1].y);
    var sum=0.0;var amp=0.5;var q=xz/globals.grass_far[1].x;var cell=globals.grass_far[1].x;
    for(var o=0;o<3;o+=1){
        let c=vec2<i32>(floor(q));let t=fract(q);let u=t*t*(3.0-2.0*t);
        let v=mix(mix(meadow_corner(c,seed),meadow_corner(c+vec2<i32>(1,0),seed),u.x),mix(meadow_corner(c+vec2<i32>(0,1),seed),meadow_corner(c+vec2<i32>(1,1),seed),u.x),u.y);
        sum+=amp*mix(0.5,v,meadow_fade(cell,footprint));
        q=q*2.03+vec2<f32>(17.1,9.3);amp*=0.5;cell/=2.03;
    }
    return sum/0.875;
}
fn meadow_wave_noise(q:vec2<f32>)->f32{
    let seed=bitcast<u32>(globals.grass_far[1].y)^0x9e3779b9u;
    let c=vec2<i32>(floor(q));let t=fract(q);let u=t*t*(3.0-2.0*t);
    let w=vec2<i32>(((c.x%64)+64)%64,c.y);let w1=vec2<i32>((((c.x+1)%64)+64)%64,c.y);
    return mix(mix(meadow_corner(w,seed),meadow_corner(w1,seed),u.x),mix(meadow_corner(w+vec2<i32>(0,1),seed),meadow_corner(w1+vec2<i32>(0,1),seed),u.x),u.y);
}
fn meadow_wave(xz:vec2<f32>,footprint:f32)->f32{
    let d=globals.grass_far[2].xy;
    // The finer octave runs at twice the frequency along the wind.
    let cell=0.5/max(globals.grass_far[3].x,1e-6);
    let along=(dot(xz,d)-globals.grass_far[2].z)*globals.grass_far[3].x;
    let across=(d.x*xz.y-d.y*xz.x)*globals.grass_far[3].x;
    let fine=mix(0.5,meadow_wave_noise(vec2<f32>(along*2.0+17.0,across*1.3)),meadow_fade(cell,footprint));
    let coarse=mix(0.5,meadow_wave_noise(vec2<f32>(along,across*0.5)),meadow_fade(2.0*cell,footprint));
    return smoothstep(0.38,0.78,0.65*coarse+0.35*fine);
}

struct DetailSegment { start: vec4<f32>, end: vec4<f32>, };
struct SurfacePattern {
    frequency: vec4<f32>, low: vec4<f32>, high: vec4<f32>, control: vec4<f32>, response: vec4<f32>,
};
struct SurfaceMaterial {
    frequency: vec4<f32>,
    low: vec4<f32>,
    high: vec4<f32>,
    control: vec4<f32>,
    response: vec4<f32>,
    detail_tint: vec4<f32>,
    detail_control: vec4<f32>,
    detail_domain: vec4<f32>,
    segments: array<DetailSegment, 32>,
    secondary: SurfacePattern,
    surface: vec4<f32>,
    emissive: vec4<f32>,
    glass: vec4<f32>,
    attenuation: vec4<f32>,
    coverage: SurfacePattern,
    procedural: vec4<u32>,
    shade_center: vec4<f32>,
    shade_radii: vec4<f32>,
    wind0: vec4<f32>,
    wind1: vec4<f32>,
    wind2: vec4<f32>,
};
// Sky light within a material's foliage volume at asset-local `p`; matches
// materials::FoliageShade::light.
fn foliage_light(p: vec3<f32>, index: u32) -> f32 {
    let radii = materials.items[index].shade_radii;
    if radii.w < 0.5 { return 1.0; }
    let center = materials.items[index].shade_center;
    let q = (p - center.xyz) / max(radii.xyz, vec3<f32>(1e-6));
    let depth = clamp(length(q), 0.0, 1.0);
    let height = clamp(q.y * 0.5 + 0.5, 0.0, 1.0);
    let open = clamp(0.7 * depth * depth + 0.3 * height, 0.0, 1.0);
    return center.w + (1.0 - center.w) * open;
}
struct MaterialTable { items: array<SurfaceMaterial>, };
@group(0) @binding(3) var<storage, read> materials: MaterialTable;
@group(0) @binding(4) var environment_specular: texture_cube<f32>;
@group(0) @binding(5) var environment_diffuse: texture_cube<f32>;
@group(0) @binding(6) var environment_dfg: texture_2d<f32>;
@group(0) @binding(7) var environment_sampler: sampler;
// Portable material previews have no world field. Native shaders insert it here.
fn biome_active()->bool {return false;}
fn biome_layer(world:vec3<f32>,layer:i32)->vec4<f32> {return vec4<f32>(0.);}
fn local_direct(world:vec3<f32>)->vec3<f32> {
    if !biome_active() {return globals.direct_light.xyz;}
    return globals.direct_light.xyz*biome_layer(world,0).rgb;
}
fn local_fill(world:vec3<f32>)->vec3<f32> {
    if !biome_active() {return vec3<f32>(1.);}
    return biome_layer(world,1).rgb;
}
struct VertexOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) world: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) color: vec3<f32>,
    @location(3) rest: vec3<f32>,
    @location(4) @interpolate(flat) material: u32,
    @location(5) material_projection_weights: vec3<f32>,
    @location(6) chart0: vec4<f32>,
    @location(7) chart1: vec4<f32>,
    @location(8) chart2: vec4<f32>,
    @location(9) chart_weights: vec4<f32>,
    @location(10) chart_last: vec4<f32>,
    @location(11) chart_evolution: vec4<f32>,
    @location(12) @interpolate(flat) image_share: f32,
};
// Adaptive meshes carry stretch and two independent coverage scores.
// Unpack before interpolation, keeping the ordinary vertex layout unchanged.
fn surface_vertex(v:VertexOut)->VertexOut {
    var out=v;
    if v.material_projection_weights.z<=-1. && v.material_projection_weights.x>=0. {
        let fields=unpack4x8unorm(u32(-1.-v.material_projection_weights.z));
        out.material_projection_weights.z=fields.x;
        out.chart0=vec4<f32>(fields.yz,0.,0.);
    }
    return out;
}
@vertex fn vs_main(@location(0) position: vec3<f32>, @location(1) normal: vec3<f32>, @location(2) color: vec3<f32>,
                  @location(3) rest: vec3<f32>, @location(4) material: u32,
                  @location(5) material_projection_weights: vec3<f32>) -> VertexOut {
    var out: VertexOut;
    var world = position;
    // Negative grain tags local grass. Only the tip carries a nonzero lever arm.
    if material_projection_weights.x == -2.0 {
        let wind = vec2<f32>(globals.atmosphere_right.w, globals.atmosphere_forward.w);
        let phase = dot(position.xz, vec2<f32>(0.68,0.32)) - 2.7*globals.atmosphere_up.w;
        let lean = wind * (0.30 + 0.13*sin(phase)) / (4.0 + length(wind));
        world += vec3<f32>(lean.x,-0.5*dot(lean,lean),lean.y)*material_projection_weights.y;
    }
    out.clip = globals.view_projection * vec4<f32>(world, 1.0);
    out.world = world;
    out.normal = normal;
    out.color = color;
    out.rest = rest;
    out.material = material;
    out.material_projection_weights = material_projection_weights;
    return surface_vertex(out);
}
struct ShadowOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) rest: vec3<f32>,
    @location(1) @interpolate(flat) material: u32,
    @location(2) @interpolate(flat) image_share: f32,
};
@vertex fn vs_shadow(@location(0) position: vec3<f32>, @location(3) rest: vec3<f32>, @location(4) material: u32) -> ShadowOut {
    var out: ShadowOut;
    out.clip = globals.shadow_projection * vec4<f32>(position, 1.0);
    out.rest = rest; out.material = material;
    return out;
}
// Compile-time diagnostic oracle; other shader consumers retain the legacy default.
override cull_zero_light_shadow: bool = false;
const quality_shadow_filter: bool = false;
fn fade_shadow_edge(visibility: f32, uv: vec2<f32>) -> f32 {
    let width = fract(globals.shadow_settings.x);
    if width == 0.0 { return visibility; }
    let border = min(uv, 1.0 - uv);
    return mix(1.0, visibility, smoothstep(0.0, width, min(border.x, border.y)));
}
fn visibility(world: vec3<f32>) -> f32 {
    if globals.shadow_settings.x < 0.5 { return 1.0; }
    let p = globals.shadow_projection * vec4<f32>(world, 1.0);
    let ndc = p.xyz / p.w;
    let uv = vec2<f32>(ndc.x * 0.5 + 0.5, 0.5 - ndc.y * 0.5);
    var gradient = vec2<f32>(0.0);
    var footprint_bias = 0.0;
    if globals.shadow_settings.w > 0.5 {
        // Differentiate geometry, not the bumped shading normal. Compute before
        // the per-fragment light-volume branch, including quads at its boundary.
        let dx = dpdx(vec3<f32>(uv, ndc.z));
        let dy = dpdy(vec3<f32>(uv, ndc.z));
        let determinant = dx.x*dy.y - dx.y*dy.x;
        let scale = length(dx.xy)*length(dy.xy);
        if abs(determinant) > max(1e-20, scale*1e-4) {
            let slope = vec2<f32>(dx.z*dy.y-dy.z*dx.y, dx.x*dy.z-dy.x*dx.z) / determinant;
            // Bound grazing amplification to 1% of light depth per texel. An
            // ill-conditioned receiver uses the legacy constant bias instead.
            let limit = 0.01 / globals.shadow_settings.z;
            gradient = clamp(slope, vec2<f32>(-limit), vec2<f32>(limit));
            // Hardware comparison filtering compares one reference with the
            // four neighbouring depths: account for the remaining footprint.
            footprint_bias = dot(abs(gradient), vec2<f32>(globals.shadow_settings.z));
        }
    }
    if any(uv < vec2<f32>(0.0)) || any(uv > vec2<f32>(1.0)) || ndc.z < 0.0 || ndc.z > 1.0 {
        return 1.0;
    }
    var sum = 0.0;
    var weights = 0.0;
    let radius = 1;
    for (var y = -radius; y <= radius; y++) {
        for (var x = -radius; x <= radius; x++) {
            let offset = vec2<f32>(f32(x), f32(y)) * globals.shadow_settings.z * select(1.0, 1.5, quality_shadow_filter);
            var reference = ndc.z - globals.shadow_settings.y;
            if globals.shadow_settings.w > 0.5 {
                reference += dot(gradient, offset) - footprint_bias;
            }
            let weight = select(1.0, f32((2-abs(x))*(2-abs(y))), quality_shadow_filter);
            sum += weight * textureSampleCompareLevel(shadow_map, shadow_sampler, uv + offset, reference);
            weights += weight;
        }
    }
    return fade_shadow_edge(sum / weights, uv);
}
// Sky light without an environment map. Outdoors (atmosphere, no IBL) the
// flat ambient becomes sky from above and darker, warmer bounce from below,
// and dims under cover: points straight above the surface that the sun's
// shadow map sees as occluded mean a canopy or roof overhead. The average
// over a sphere stays near the authored ambient.
fn ambient_up()->vec3<f32>{
    return select(vec3<f32>(0.0,1.0,0.0),normalize(globals.planet_axis1.xyz),dot(globals.planet_axis1.xyz,globals.planet_axis1.xyz)>0.25);
}
fn sky_openness(world:vec3<f32>,up:vec3<f32>)->f32{
    if globals.shadow_settings.x<0.5 {return 1.0;}
    let side=normalize(cross(up,select(vec3<f32>(1.0,0.0,0.0),vec3<f32>(0.0,0.0,1.0),abs(up.x)>0.9)));
    let other=cross(up,side);
    var lit=0.0;
    let heights=array<f32,6>(1.5,3.0,5.0,7.5,10.0,14.0);
    let angles=array<f32,6>(0.0,2.1,4.2,1.05,3.15,5.25);
    for(var i=0;i<6;i+=1){
        let q=world+up*heights[i]+(side*cos(angles[i])+other*sin(angles[i]))*heights[i]*0.35;
        let c=globals.shadow_projection*vec4<f32>(q,1.0);let ndc=c.xyz/c.w;
        let uv=vec2<f32>(ndc.x*0.5+0.5,0.5-ndc.y*0.5);
        if any(uv<vec2<f32>(0.0)) || any(uv>vec2<f32>(1.0)) || ndc.z<0.0 || ndc.z>1.0 {lit+=1.0;continue;}
        let sample=textureSampleCompareLevel(shadow_map,shadow_sampler,uv,ndc.z-globals.shadow_settings.y*4.0);
        lit+=fade_shadow_edge(sample,uv);
    }
    return lit/6.0;
}
fn sky_cover_cell(i:vec2<u32>)->f32{
    let k=i.y*32u+i.x;
    return unpack4x8unorm(globals.sky_cover[k/16u][(k/4u)%4u])[k%4u];
}
// The surface field has a fixed world footprint. Only the direct sun should
// pick up the high-frequency silhouettes of individual moving needles.
fn surface_sky(world:vec3<f32>)->f32{
    if globals.shadow_settings.x<0.5 {return 1.;}
    let p=vec4<f32>(world,1.);
    let cell=vec2<f32>(dot(p,globals.film_x),dot(p,globals.film_z))/globals.film_water.x;
    let uv=(cell-16.)*0.5+15.5;
    let edge=15.5-max(abs(uv.x-15.5),abs(uv.y-15.5));
    if edge<=0. {return 1.;}
    let i=vec2<u32>(floor(uv));
    let t=fract(uv);
    let a=mix(sky_cover_cell(i),sky_cover_cell(i+vec2<u32>(1,0)),t.x);
    let b=mix(sky_cover_cell(i+vec2<u32>(0,1)),sky_cover_cell(i+vec2<u32>(1,1)),t.x);
    return 1.-mix(a,b,t.y)*smoothstep(0.,6.,edge);
}
fn outdoor_ambient(world:vec3<f32>,normal:vec3<f32>,surface:bool)->vec3<f32>{
    if globals.atmosphere.w<=0.0 || globals.environment.x>0.0 {return vec3<f32>(1.0);}
    let up=ambient_up();
    let sky_color=select(globals.atmosphere.xyz,globals.weather_sky.xyz,globals.weather_sky.w>0.);
    let sky=sky_color/max(dot(sky_color,vec3<f32>(0.2126,0.7152,0.0722)),0.05);
    let ground=vec3<f32>(1.12,1.0,0.78);
    let facing=dot(normal,up)*0.5+0.5;
    var open:f32;
    if surface {open=surface_sky(world);} else {open=sky_openness(world,up);}
    // Under cover the sky term fades more than the bounce.
    let light=mix(ground*0.5,sky*1.2,facing);
    return light*mix(vec3<f32>(0.42,0.46,0.44),vec3<f32>(1.0),open);
}
// Integrate a five-texel footprint using nine bilinear comparisons. Pair
// neighbouring texels in light space, including fractional boundary weights,
// so a moving silhouette never toggles a whole row of samples at once.
fn ground_visibility(world:vec3<f32>,dx:vec3<f32>,dy:vec3<f32>)->f32 {
    if globals.shadow_settings.x<0.5 {return 1.;}
    let m=globals.shadow_projection;
    let p=m*vec4<f32>(world,1.);
    let uv=p.xy*vec2<f32>(0.5,-0.5)+0.5;
    if any(uv<vec2<f32>(0.)) || any(uv>vec2<f32>(1.)) || p.z<0. || p.z>1. {return 1.;}
    let texel=globals.shadow_settings.z;
    // Project geometric tangents into UV/depth. A constant comparison
    // reference across the kernel turns a slope into a striped self-shadow.
    let scale=vec3<f32>(0.5,-0.5,1.);
    let plane=cross((m*vec4<f32>(dx,0.)).xyz*scale,(m*vec4<f32>(dy,0.)).xyz*scale);
    var slope=vec2<f32>(0.);
    if abs(plane.z)>1e-20 {
        slope=clamp(-plane.xy*(texel/plane.z),vec2<f32>(-0.01),vec2<f32>(0.01));
    }
    let bias=max(globals.shadow_settings.y,abs(slope.x)+abs(slope.y));
    let f=fract(uv/texel-0.5);
    let w=array<vec2<f32>,3>(2.-f,vec2<f32>(2.),1.+f);
    let d=array<vec2<f32>,3>(1./w[0]-2.-f,0.5-f,2.+f/w[2]-f);
    var sum=0.;
    for(var y=0;y<3;y++){
        for(var x=0;x<3;x++){
            let offset=vec2<f32>(d[x].x,d[y].y);
            let reference=p.z-bias+dot(slope,offset);
            sum+=w[x].x*w[y].y*textureSampleCompareLevel(shadow_map,shadow_sampler,uv+offset*texel,reference);
        }
    }
    return fade_shadow_edge(sum/25.,uv);
}
// The waterline has no caster of its own. A compact bilinear kernel keeps
// narrow caster silhouettes that the wider terrain filter washes out.
fn water_sun(world:vec3<f32>)->f32 {
    if globals.shadow_settings.x<0.5 {return 1.;}
    let q=globals.shadow_projection*vec4<f32>(world,1.);
    let uv=q.xy*vec2<f32>(0.5,-0.5)+0.5;
    if any(uv<vec2<f32>(0.)) || any(uv>vec2<f32>(1.)) || q.z<0. || q.z>1. {return 1.;}
    let d=vec2<f32>(0.42,0.18)*globals.shadow_settings.z;
    let e=vec2<f32>(d.y,-d.x);
    let z=q.z-globals.shadow_settings.y;
    let visibility=0.25*(textureSampleCompareLevel(shadow_map,shadow_sampler,uv+d,z)
        +textureSampleCompareLevel(shadow_map,shadow_sampler,uv-d,z)
        +textureSampleCompareLevel(shadow_map,shadow_sampler,uv+e,z)
        +textureSampleCompareLevel(shadow_map,shadow_sampler,uv-e,z));
    // Fade before leaving the directional light's finite projection.
    let border=min(uv,1.-uv);
    let edge=min(min(border.x,border.y),min(q.z,1.-q.z));
    return mix(1.,visibility,smoothstep(0.,max(0.095,fract(globals.shadow_settings.x)),edge));
}
fn selected_visibility(world: vec3<f32>, needed: bool) -> f32 {
    if globals.shadow_settings.x < 0.5 { return 1.0; }
    let p = globals.shadow_projection * vec4<f32>(world, 1.0);
    let ndc = p.xyz / p.w;
    let uv = vec2<f32>(ndc.x * 0.5 + 0.5, 0.5 - ndc.y * 0.5);
    var gradient = vec2<f32>(0.0);
    var footprint_bias = 0.0;
    if globals.shadow_settings.w > 0.5 {
        // Differentiate geometry, not the bumped shading normal. Compute before
        // the per-fragment light-volume branch, including quads at its boundary.
        let dx = dpdx(vec3<f32>(uv, ndc.z));
        let dy = dpdy(vec3<f32>(uv, ndc.z));
        let determinant = dx.x*dy.y - dx.y*dy.x;
        let scale = length(dx.xy)*length(dy.xy);
        if abs(determinant) > max(1e-20, scale*1e-4) {
            let slope = vec2<f32>(dx.z*dy.y-dy.z*dx.y, dx.x*dy.z-dy.x*dx.z) / determinant;
            // Bound grazing amplification to 1% of light depth per texel. An
            // ill-conditioned receiver uses the legacy constant bias instead.
            let limit = 0.01 / globals.shadow_settings.z;
            gradient = clamp(slope, vec2<f32>(-limit), vec2<f32>(limit));
            // Hardware comparison filtering compares one reference with the
            // four neighbouring depths: account for the remaining footprint.
            footprint_bias = dot(abs(gradient), vec2<f32>(globals.shadow_settings.z));
        }
    }
    // Derivatives above remain uniform even when direct contribution is zero.
    if !needed { return 1.0; }
    if any(uv < vec2<f32>(0.0)) || any(uv > vec2<f32>(1.0)) || ndc.z < 0.0 || ndc.z > 1.0 {
        return 1.0;
    }
    var sum = 0.0;
    var weights = 0.0;
    let radius = 1;
    for (var y = -radius; y <= radius; y++) {
        for (var x = -radius; x <= radius; x++) {
            let offset = vec2<f32>(f32(x), f32(y)) * globals.shadow_settings.z * select(1.0, 1.5, quality_shadow_filter);
            var reference = ndc.z - globals.shadow_settings.y;
            if globals.shadow_settings.w > 0.5 {
                reference += dot(gradient, offset) - footprint_bias;
            }
            let weight = select(1.0, f32((2-abs(x))*(2-abs(y))), quality_shadow_filter);
            sum += weight * textureSampleCompareLevel(shadow_map, shadow_sampler, uv + offset, reference);
            weights += weight;
        }
    }
    return fade_shadow_edge(sum / weights, uv);
}
// Light reaching a point inside a hair mass: the depth of hair between the
// point and the shadow map's nearest occluder, in metres, attenuated
// exponentially (a cheap stand-in for a deep opacity map). Averaged over a
// few texels so the interior darkens smoothly.
fn hair_transmittance(world: vec3<f32>) -> f32 {
    if globals.shadow_settings.x < 0.5 { return 1.0; }
    let p = globals.shadow_projection * vec4<f32>(world, 1.0);
    let ndc = p.xyz / p.w;
    let uv = vec2<f32>(ndc.x * 0.5 + 0.5, 0.5 - ndc.y * 0.5);
    if any(uv < vec2<f32>(0.0)) || any(uv > vec2<f32>(1.0)) || ndc.z < 0.0 || ndc.z > 1.0 { return 1.0; }
    let m = globals.shadow_projection;
    let per_metre = max(length(vec3<f32>(m[0].z, m[1].z, m[2].z)), 1e-6);
    let size = vec2<f32>(textureDimensions(shadow_map));
    var sum = 0.0;
    for (var y = -1; y <= 1; y++) {
        for (var x = -1; x <= 1; x++) {
            let texel = clamp(vec2<i32>(uv * size) + vec2<i32>(x, y) * 2, vec2<i32>(0), vec2<i32>(size) - 1);
            let occluder = textureLoad(shadow_map, texel, 0);
            let depth = max(ndc.z - globals.shadow_settings.y - occluder, 0.0) / per_metre;
            // About 6 mm of hair halves the light; scattering keeps a floor.
            sum += max(exp(-depth / 0.009), 0.12);
        }
    }
    return fade_shadow_edge(sum / 9.0, uv);
}
fn hash_cell(p: vec3<i32>, seed: u32) -> f32 {
    let q = bitcast<vec3<u32>>(p);
    var h = (q.x * 1597334677u) ^ (q.y * 3812015801u) ^ (q.z * 2798796415u) ^ seed;
    h = (h ^ (h >> 16u)) * 2246822519u;
    h = (h ^ (h >> 13u)) * 3266489917u;
    h = h ^ (h >> 16u);
    return f32(h & 16777215u) / 16777215.0;
}
// Accumulation and thaw reveal a nested subset of one fixed support map.
// Independent of grass settings, camera, elapsed time and vertical relief.
fn drift_missing(rest:vec3<f32>)->bool {
    let cover=globals.film_origin.w;
    if cover>=0.999 {return false;}
    return cover<value_noise(vec3<f32>(rest.x,0.,rest.z)*2.5,0xb41f583du);
}
fn value_noise(p: vec3<f32>, seed: u32) -> f32 {
    let base = vec3<i32>(floor(p));
    let f = fract(p);
    let w = f * f * (3.0 - 2.0 * f);
    let a = mix(hash_cell(base, seed), hash_cell(base + vec3<i32>(1,0,0), seed), w.x);
    let b = mix(hash_cell(base + vec3<i32>(0,1,0), seed), hash_cell(base + vec3<i32>(1,1,0), seed), w.x);
    let c = mix(hash_cell(base + vec3<i32>(0,0,1), seed), hash_cell(base + vec3<i32>(1,0,1), seed), w.x);
    let d = mix(hash_cell(base + vec3<i32>(0,1,1), seed), hash_cell(base + vec3<i32>(1,1,1), seed), w.x);
    return mix(mix(a,b,w.y), mix(c,d,w.y), w.z);
}
fn cellular_noise(p: vec3<f32>, seed: u32) -> f32 {
    let base = vec3<i32>(floor(p));
    var first = 100.0;
    var second = 100.0;
    for (var z = -1; z <= 1; z++) {
        for (var y = -1; y <= 1; y++) {
            for (var x = -1; x <= 1; x++) {
                let cell = base + vec3<i32>(x,y,z);
                let center = vec3<f32>(cell) + vec3<f32>(hash_cell(cell, seed), hash_cell(cell, seed+11u), hash_cell(cell, seed+23u));
                let distance = length(p - center);
                if distance < first { second = first; first = distance; }
                else if distance < second { second = distance; }
            }
        }
    }
    let plate = smoothstep(0.015, 0.15, second - first);
    return plate * (0.75 + 0.25 * value_noise(p * 0.35, seed+97u));
}
fn pattern_field(p: vec3<f32>, footprint: f32, control: vec4<f32>, response: vec4<f32>) -> f32 {
    let seed = u32(control.w);
    // Every octave is wider than the footprint fades out: the field is its mean.
    if footprint * (1.0 + control.y) >= 0.75 && control.z >= 1.0 {
        return clamp(0.0 * response.z + 0.5, 0.0, 1.0);
    }
    var coordinate = p;
    if control.y > 0.0 {
        let low = p * 0.08;
        coordinate += control.y * (vec3<f32>(value_noise(low, seed+11u),
            value_noise(low, seed+23u), value_noise(low, seed+37u)) - 0.5);
    }
    var value = 0.0;
    var weight = 0.5;
    var total = 0.0;
    var frequency = 1.0;
    for (var octave = 0u; octave < 4u; octave++) {
        if octave >= u32(control.z) { break; }
        let coverage = 1.0 - smoothstep(0.25, 0.75, footprint * frequency * (1.0 + control.y));
        var n = 0.5;
        if coverage > 0.0 {
            if response.y > 1.5 { n = cellular_noise(coordinate * frequency, seed + octave * 1013u); }
            else {
                n = value_noise(coordinate * frequency, seed + octave * 1013u);
                if response.y > 0.5 { n = 1.0 - abs(n * 2.0 - 1.0); }
            }
        }
        value += weight * mix(0.5, n, coverage);
        total += weight;
        weight *= 0.5;
        frequency *= 2.0;
    }
    return clamp((value / max(total, 0.0001) - 0.5) * response.z + 0.5, 0.0, 1.0);
}
// All coordinates are authored in the existing rest-material domain.
fn detail_coordinate(rest: vec3<f32>, plane: f32) -> vec2<f32> {
    if plane < 0.5 { return rest.xy; }
    if plane < 1.5 { return rest.xz; }
    return rest.yz;
}
// Reads the segments from the table: a local copy of the whole material,
// segments included, would not fit in registers.
fn surface_detail(q: vec2<f32>, footprint: f32, index: u32) -> f32 {
    let domain = materials.items[index].detail_domain;
    let count = u32(materials.items[index].detail_control.z);
    var local = q;
    if domain.x > 0.0 {
        local = fract(q / domain.xy) * domain.xy;
    }
    var field = 0.0;
    for (var i = 0u; i < 32u; i++) {
        if i >= count || field >= 1.0 { break; }
        let s = materials.items[index].segments[i];
        // Zero coverage along the whole segment leaves the maximum unchanged.
        if 1.5 * max(s.start.z, s.end.z) <= footprint { continue; }
        let delta = s.end.xy - s.start.xy;
        let t = clamp(dot(local - s.start.xy, delta) / max(dot(delta, delta), 0.000000000001), 0.0, 1.0);
        let radius = mix(s.start.z, s.end.z, t);
        let distance = length(local - (s.start.xy + t * delta));
        let aa = max(footprint * 0.5, 0.0000001);
        let coverage = 1.0 - smoothstep(0.25, 0.75, footprint / max(2.0 * radius, 0.0000001));
        var cross_section = 1.0 - smoothstep(radius-aa, radius+aa, distance);
        if domain.z > 0.5 {
            cross_section = 1.0 - smoothstep(0.0, radius, distance);
        }
        field = max(field, cross_section * coverage);
    }
    return field;
}
fn projection_blend(weights: vec3<f32>, sharpness: f32) -> vec3<f32> {
    let p = pow(max(weights, vec3<f32>(0.0)), vec3<f32>(sharpness * 0.5));
    let total = p.x + p.y + p.z;
    if total <= 0.00000001 { return vec3<f32>(1.0 / 3.0); }
    return p / total;
}
// Legacy diffuse removal/white specular plus Schlick weight, in Lambert units.
fn dielectric(normal: vec3<f32>, light: vec3<f32>, world: vec3<f32>, roughness: f32, f0: f32) -> vec3<f32> {
    let to_view = globals.view_position.xyz - world;
    let no_l = dot(normal, light);
    if f0 <= 0.0 || no_l <= 0.0 || dot(to_view, to_view) < 0.00000001 { return vec3<f32>(0.0); }
    let view = normalize(to_view);
    let no_v = dot(normal, view);
    let half_sum = light + view;
    if no_v <= 0.0 || dot(half_sum, half_sum) < 0.00000001 { return vec3<f32>(0.0); }
    let half_vector = normalize(half_sum);
    let no_h = clamp(dot(normal, half_vector), 0.0, 1.0);
    let vo_h = clamp(dot(view, half_vector), 0.0, 1.0);
    let alpha = roughness * roughness;
    let a2 = alpha * alpha;
    let d_base = no_h * no_h * (a2 - 1.0) + 1.0;
    let distribution = a2 / max(3.14159265 * d_base * d_base, 0.00000001);
    let masking = 0.5 / max(no_l * sqrt(no_v*no_v * (1.0-a2) + a2)
        + no_v * sqrt(no_l*no_l * (1.0-a2) + a2), 0.000001);
    let one_minus = 1.0 - vo_h;
    let fresnel = f0 + (1.0-f0) * one_minus*one_minus*one_minus*one_minus*one_minus;
    return vec3<f32>(fresnel * no_l, 3.14159265 * distribution * masking * fresnel * no_l,
        one_minus*one_minus*one_minus*one_minus*one_minus);
}
// Distant split-sum probe; no visibility from the local directional shadow map.
struct EnvironmentResponse {diffuse:vec3<f32>,specular:vec3<f32>};
fn environment_response(base: vec3<f32>, normal: vec3<f32>, world: vec3<f32>, material: SurfaceMaterial) -> EnvironmentResponse {
    let metallic = material.high.w;
    let f0 = material.response.w;
    var result = vec3<f32>(0.0);
    var specular = vec3<f32>(0.0);
    if metallic < 1.0 {
        var irradiance = textureSampleLevel(environment_diffuse, environment_sampler, normal, 0.0).rgb;
        if material.response.x > 0.0 {
            irradiance += material.response.x * textureSampleLevel(environment_diffuse, environment_sampler, -normal, 0.0).rgb;
        }
        result = base * irradiance * ((1.0-f0) * (1.0-metallic));
    }
    if f0 > 0.0 || metallic > 0.0 {
        let to_view = globals.view_position.xyz-world;
        if dot(to_view,to_view) > 0.00000001 {
            let view = normalize(to_view);
            let no_v = dot(normal,view);
            if no_v > 0.0 {
                let roughness = material.low.w;
                let reflection = reflect(-view,normal);
                let radiance = textureSampleLevel(environment_specular, environment_sampler, reflection, roughness*globals.environment.y).rgb;
                let coordinate = vec2<f32>((clamp(no_v,0.001,1.0)-0.001)/0.999, (roughness-0.2)/0.8);
                let packed = textureSampleLevel(environment_dfg, environment_sampler, (coordinate*63.0+0.5)/64.0, 0.0);
                let weights = vec2<f32>(256.0/257.0,1.0/257.0);
                let ab = vec2<f32>(dot(packed.rg,weights),dot(packed.ba,weights));
                var dielectric_color = vec3<f32>(0.0);
                if f0 > 0.0 {dielectric_color = vec3<f32>(f0*ab.x+ab.y);}
                let metal_color = clamp(base,vec3<f32>(0.0),vec3<f32>(1.0))*ab.x+vec3<f32>(ab.y);
                specular += radiance * mix(dielectric_color,metal_color,metallic);
            }
        }
    }
    return EnvironmentResponse(result,specular);
}
fn environment_light(base:vec3<f32>,normal:vec3<f32>,world:vec3<f32>,material:SurfaceMaterial)->vec3<f32> {let r=environment_response(base,normal,world,material);return r.diffuse+r.specular;}
// Known at pipeline compilation; enabled only when the asset has no procedural channels.
override uniform_material: bool = false;
fn glass_transmission(base: vec3<f32>, normal: vec3<f32>, world: vec3<f32>, material: SurfaceMaterial) -> vec3<f32> {
    let to_view = globals.view_position.xyz-world;
    let view = to_view / max(length(to_view), 0.000001);
    let no_v = clamp(abs(dot(normal,view)), 0.001, 1.0);
    let fresnel = select(0.0, material.response.w + (1.0-material.response.w)*pow(1.0-no_v,5.0), material.response.w > 0.0);
    let cos_inside = sqrt(max(1.0-(1.0-no_v*no_v)/(material.glass.x*material.glass.x), 0.000001));
    let path = material.glass.y / (material.glass.z * cos_inside);
    if material.glass.y == 0.0 { return vec3<f32>(1.0-fresnel); }
    let tint = clamp(base * material.attenuation.xyz, vec3<f32>(0.0), vec3<f32>(1.0));
    // Preserve exact zero absorption channels without evaluating pow(0,0).
    let absorption = select(vec3<f32>(0.0), pow(max(tint,vec3<f32>(1e-30)), vec3<f32>(path)), tint > vec3<f32>(0.0));
    return absorption * (1.0-fresnel);
}
// Recipe1. Packed immutable programs and fixed, box-filtered periodic mip maps.
struct ProceduralData { items: array<vec4<f32>>, };
@group(0) @binding(8) var<storage,read> procedural_data: ProceduralData;
struct SurfaceSample { color:vec4<f32>, response:vec4<f32>, emission:vec4<f32>, };
// Continuous source-space field. Keep in sync with materials/fields/volume.rs.
fn field_volume(base:SurfaceSample, at:u32, p:vec3<f32>, fp:f32, masks:vec3<f32>, scores:vec2<f32>)->SurfaceSample {
    let spec=procedural_data.items[at];
    let axis=procedural_data.items[at+1u];
    let color=procedural_data.items[at+2u];
    let params=procedural_data.items[at+3u];
    let q=p/spec.y;
    let along=dot(q,axis.xyz);
    let n=value_noise(q*0.43,u32(spec.w))-0.5;
    let fine=value_noise(q*1.7,u32(spec.w)+13u)-0.5;
    let phase=select(along,length(q-axis.xyz*along),spec.x==2.)+spec.z*(n+fine*0.26);
    let blur=clamp(fp/spec.y,0.,1.);
    let edge=0.015+blur*0.5;
    var v=1.-smoothstep(params.z-edge,params.z+edge,abs(fract(phase)-0.5));
    var mean=params.z*2.;
    if spec.x==3. { v=0.5+0.5*cos(phase*6.283185307);mean=0.5; }
    if spec.x==4. { v=fine+0.5;mean=0.5; }
    var mask=1.;
    if params.w>3. { mask=scores[u32(params.w)-4u]; }
    else if params.w>0. { mask=masks[u32(params.w)-1u]; }
    let weight=axis.w*mask*mix(v,mean,blur);
    var result=base;
    result.color=mix(base.color,color,weight);
    result.response.y=mix(base.response.y,params.x,weight);
    result.response.w=mix(base.response.w,params.y,weight);
    return result;
}
fn sample_mix(a:SurfaceSample,b:SurfaceSample,t:f32)->SurfaceSample {
    return SurfaceSample(mix(a.color,b.color,t),mix(a.response,b.response,t),mix(a.emission,b.emission,t));
}
fn sample_load(at:u32)->SurfaceSample {return SurfaceSample(procedural_data.items[at],procedural_data.items[at+1u],procedural_data.items[at+2u]);}
fn periodic_hash(p:vec2<i32>,n:vec2<i32>,seed:u32)->f32 {
    let w=((p%n)+n)%n;let q=vec2<u32>(w);
    var h=(q.x*1597334677u) ^ (q.y*3812015801u) ^ seed;
    h=(h^(h>>16u))*2246822519u;h=(h^(h>>13u))*3266489917u;h=h^(h>>16u);
    return f32(h&16777215u)/16777215.0;
}
fn periodic_noise(uv:vec2<f32>,n:vec2<i32>,seed:u32)->f32 {
    let p=uv*vec2<f32>(n);let b=vec2<i32>(floor(p));let f=fract(p);let w=f*f*(3.0-2.0*f);
    return mix(mix(periodic_hash(b,n,seed),periodic_hash(b+vec2<i32>(1,0),n,seed),w.x),
        mix(periodic_hash(b+vec2<i32>(0,1),n,seed),periodic_hash(b+vec2<i32>(1,1),n,seed),w.x),w.y);
}
fn moss_fibres(uv:vec2<f32>,n:vec2<i32>,seed:u32,aa:f32)->f32 {
    let p=uv*vec2<f32>(n);let base=vec2<i32>(floor(p));var value=0.0;
    for(var y=-1;y<=1;y++){for(var x=-1;x<=1;x++){
        let c=base+vec2<i32>(x,y);let d=p-vec2<f32>(c)-vec2<f32>(periodic_hash(c,n,seed+11u),periodic_hash(c,n,seed+23u));
        let radius=length(d);if radius>=0.8 {continue;}
        var tuft=0.0;
        let sprout_count=2u+u32(periodic_hash(c,n,seed+101u)*2.0);
        for(var sprout=0u;sprout<sprout_count;sprout++){
            let channel=137u+sprout*293u;let phase=periodic_hash(c,n,seed+channel)*6.28318530718;
            let si=sin(phase);let co=cos(phase);let q=vec2<f32>(d.x*co+d.y*si,-d.x*si+d.y*co);
            let extent=0.30+0.30*periodic_hash(c,n,seed+channel+1u);
            if q.x < -0.04 || q.x>extent+0.2 {continue;}
            let curl=(periodic_hash(c,n,seed+channel+2u)-0.5)*0.28;
            let axis=curl*(q.x/extent)*(q.x/extent);
            var shoot=(1.0-smoothstep(0.004-aa,0.012+aa,abs(q.y-axis)))*smoothstep(0.0,0.04,q.x)*(1.0-smoothstep(extent*0.85,extent,q.x))*0.45;
            let leaf_count=3u+u32(periodic_hash(c,n,seed+channel+19u)*3.0);
            for(var k=0u;k<leaf_count;k++){for(var side_index=0u;side_index<2u;side_index++){
                let leaf=channel+11u+k*17u+side_index*83u;let side=select(-1.0,1.0,side_index==1u);
                let t=extent*(f32(k)+0.35+0.55*periodic_hash(c,n,seed+leaf))/f32(leaf_count);
                let root=vec2<f32>(t,curl*(t/extent)*(t/extent));
                let dir=normalize(vec2<f32>(0.35+0.6*periodic_hash(c,n,seed+leaf+1u),side*(0.65+0.3*periodic_hash(c,n,seed+leaf+2u))));
                let across=vec2<f32>(-dir.y,dir.x);let v=q-root;
                let leaf_length=(0.08+0.10*periodic_hash(c,n,seed+leaf+3u))*(1.0-0.25*t/extent);
                let along=dot(v,dir)/leaf_length;if along<0.0 || along>1.0 {continue;}
                let width=(0.014+0.020*periodic_hash(c,n,seed+leaf+4u))*sqrt(max(0.0,sin(3.14159265359*along)));
                let blade=(1.0-smoothstep(width*0.15-aa,width+aa+0.003,abs(dot(v,across))))*smoothstep(0.0,0.12,along)*(1.0-smoothstep(0.75,1.0,along));
                shoot=max(shoot,blade*(0.5+0.5*periodic_hash(c,n,seed+leaf+5u)));
            }}tuft=max(tuft,shoot*(0.65+0.35*periodic_hash(c,n,seed+channel+7u)));
        }value=max(value,tuft*(1.0-smoothstep(0.65,0.8,radius)));
    }}return clamp(value,0.0,1.0);
}
fn recipe_field(uv:vec2<f32>,n:vec2<i32>,seed:u32,kind:f32,aa:f32)->f32 {
    if kind>4.5 {return moss_fibres(uv,n,seed,aa);}
    if kind<0.5 {return periodic_noise(uv,n,seed);}
    if kind<1.5 {return 1.0-abs(2.0*periodic_noise(uv,n,seed)-1.0);}
    if kind>3.5 {return 0.5+0.5*sin(6.28318530718*(uv.x*f32(n.x)+periodic_noise(uv,vec2<i32>(2),seed)));}
    var p=uv*vec2<f32>(n);
    if kind>2.5 {
        p.x+=0.5*f32(((i32(floor(p.y))%2)+2)%2)*select(0.0,1.0,n.y%2==0);
        let b=vec2<i32>(floor(p));let f=fract(p);let edge=min(min(f.x,1.0-f.x),min(f.y,1.0-f.y));
        return smoothstep(0.035-aa,0.065+aa,edge)*(0.7+0.3*periodic_hash(b,n,seed));
    }
    let b=vec2<i32>(floor(p));var first=100.0;var second=100.0;
    for(var y=-1;y<=1;y++){for(var x=-1;x<=1;x++){
        let c=b+vec2<i32>(x,y);
        let delta=p-vec2<f32>(c)-vec2<f32>(periodic_hash(c,n,seed),periodic_hash(c,n,seed+11u));
        let d=length(delta);if d<first {second=first;first=d;}else if d<second {second=d;}
    }}
    return smoothstep(0.02-aa,0.12+aa,second-first);
}
fn fixed_texel(at:u32,size:u32,p:vec2<i32>)->SurfaceSample {
    let n=i32(size);let q=((p%n)+n)%n;
    return sample_load(at+3u*(u32(q.y)*size+u32(q.x)));
}
fn fixed_gpu_sample(info:vec4<u32>,uv:vec2<f32>,lod:f32)->SurfaceSample { return sample_load(info.y+2u); }
fn fixed_level(info:vec4<u32>,uv:vec2<f32>,level:u32)->SurfaceSample {
    var size=info.z;var at=info.y+6u;
    for(var l=0u;l<level;l++){at+=3u*size*size;size/=2u;}
    let p=fract(uv)*f32(size)-0.5;let b=vec2<i32>(floor(p));let f=fract(p);
    return sample_mix(sample_mix(fixed_texel(at,size,b),fixed_texel(at,size,b+vec2<i32>(1,0)),f.x),
        sample_mix(fixed_texel(at,size,b+vec2<i32>(0,1)),fixed_texel(at,size,b+vec2<i32>(1,1)),f.x),f.y);
}
// Marble1: periodic mineral domains, normalized fracture distance and fine grain.
fn marble_noise(uv:vec2<f32>,n:i32,seed:u32,fp:f32)->f32 {
    let coverage=1.0-smoothstep(0.25,0.75,fp*f32(n));
    if coverage<=0.0 {return 0.5;}
    return mix(0.5,periodic_noise(uv,vec2<i32>(n),seed),coverage);
}
fn marble_grain(uv:vec2<f32>,n:i32,seed:u32,fp:f32)->f32 {
    let coverage=1.0-smoothstep(1.0,3.0,fp*f32(n));if coverage<=0.0 {return 0.5;}
    let p=uv*f32(n);let offset=fp*f32(n)*0.25;var sum=0.0;
    for(var y=-1;y<=1;y+=2){for(var x=-1;x<=1;x+=2){sum+=periodic_hash(vec2<i32>(floor(p+vec2<f32>(f32(x),f32(y))*offset)),vec2<i32>(n),seed);}}
    return mix(0.5,sum*0.25,coverage);
}
fn marble_fbm(uv:vec2<f32>,n:i32,seed:u32,octaves:u32,fp:f32)->f32 {
    var value=0.0;var total=0.0;var weight=0.5;
    for(var i=0u;i<5u;i++) {
        if i>=octaves {break;}
        var q=uv;var footprint=fp;
        if i%2u!=0u {q=vec2<f32>(uv.x+uv.y,uv.y-uv.x);footprint*=1.4142135623730951;}
        value+=weight*marble_noise(q,n*i32(1u<<i),seed+i*1013u,footprint);total+=weight;weight*=0.5;
    }
    return value/total;
}
fn marble_cell(uv:vec2<f32>,n:i32,seed:u32)->vec2<f32> {
    let p=uv*f32(n);let base=vec2<i32>(floor(p));var first=100.0;var second=100.0;var a=vec2<f32>(0.0);var b=vec2<f32>(0.0);var domain=0.0;
    for(var y=-1;y<=1;y++){for(var x=-1;x<=1;x++) {
        let c=base+vec2<i32>(x,y);let q=vec2<f32>(c)+vec2<f32>(periodic_hash(c,vec2<i32>(n),seed),periodic_hash(c,vec2<i32>(n),seed+11u));let d=dot(p-q,p-q);
        if d<first {second=first;b=a;first=d;a=q;domain=periodic_hash(c,vec2<i32>(n),seed+912u);}else if d<second {second=d;b=q;}
    }}
    return vec2<f32>(0.5*(second-first)/max(length(b-a),0.00001),domain);
}
fn marble_sample(at:u32,uv:vec2<f32>,footprint:f32,seed:u32)->SurfaceSample {
    let dark=procedural_data.items[at];let light=procedural_data.items[at+1u];let calcite=procedural_data.items[at+2u];let gilding=procedural_data.items[at+3u];
    let structure=procedural_data.items[at+4u];let finish=procedural_data.items[at+5u];let shape=procedural_data.items[at+6u];let details=procedural_data.items[at+7u];
    let a=marble_fbm(uv,2,seed+17u,5u,footprint);let b=marble_fbm(uv,3,seed+53u,5u,footprint);
    let q=uv+structure.z*(vec2<f32>(a,b)-0.5)+0.004*(vec2<f32>(marble_noise(uv,96,seed+71u,footprint),marble_noise(uv,96,seed+89u,footprint))-0.5);
    let fp=footprint*(1.0+structure.z*3.0);
    let cloud=marble_fbm(q,4,seed+97u,5u,fp);let small=marble_fbm(q,15,seed+131u,3u,fp);
    let flow=marble_fbm(uv,2,seed+17u,3u,footprint);
    let phase=dot(uv,shape.xy)+shape.z*(flow-0.5)+0.015*(small-0.5);
    let bands=0.5+0.5*sin(6.28318530718*phase);let folded=0.5+0.5*sin(6.28318530718*(phase*3.0+small*0.7));
    var value=smoothstep(0.22,0.76,cloud+0.17*(bands-0.5));value=mix(value,smoothstep(0.1,0.9,bands)*0.65+folded*0.35,structure.w);
    let strata=0.5+0.5*sin(6.28318530718*(phase*32.0+small*2.4))*(1.0-smoothstep(0.25,0.75,fp*64.0));let patches=marble_fbm(uv,27,seed+173u,5u,footprint);
    value=pow(clamp(value+0.6*(patches-0.5)+structure.w*0.22*(strata-0.5),0.0,1.0),light.w);
    var color=mix(dark.xyz,light.xyz,value);
    let primary=marble_cell(q,i32(structure.x),seed+211u);let secondary=marble_cell(q,10,seed+307u);let hairline=marble_cell(q,47,seed+401u);
    let aa=min(fp*structure.x*0.5,0.15);let width_variation=smoothstep(0.2,0.8,small);let width=structure.y*(0.15+2.8*width_variation*width_variation);
    let network_width=width*mix(1.0,0.12,finish.x);
    let network=1.0-smoothstep(max(0.0,network_width*0.85-aa),network_width*1.05+aa,primary.x);
    let main_width=structure.y*(0.65+0.7*small);let line=abs(sin(3.14159265359*phase));let main=1.0-smoothstep(max(0.0,main_width*0.9-footprint),main_width*1.05+footprint,line);
    let fine=(1.0-smoothstep(0.003-fp*5.0,0.013+fp*5.0,secondary.x))*smoothstep(0.32,0.72,cloud+0.25*small);
    let hair=(1.0-smoothstep(0.001-fp*23.5,0.006+fp*23.5,hairline.x))*smoothstep(0.42,0.7,small)*0.65;
    let fine_fade=1.0-smoothstep(0.001,0.012,fp);
    let white=max(max(network*mix(1.0,0.65,finish.x),main*finish.x),max(fine,hair)*finish.y*fine_fade)*calcite.w;
    color*=(1.0+finish.z*2.0*(patches-0.5))*mix(1.0,0.35+(secondary.y*0.35+hairline.y*0.65)*1.2,details.x);
    var quartz=mix(calcite.xyz*0.45+light.xyz*0.1,calcite.xyz,smoothstep(0.15,0.85,marble_fbm(uv,40,seed+487u,3u,footprint)));
    quartz=mix(quartz,calcite.xyz,main*0.65);
    color=mix(color,light.xyz,details.x*smoothstep(0.77,0.94,hairline.y)*0.45);
    color=mix(color,quartz,white);
    let gw=shape.w*(0.15+2.8*width_variation*width_variation);
    let gold_network_width=gw*mix(1.0,0.12,details.z);
    var gold=(1.0-smoothstep(max(0.0,gold_network_width*0.85-aa),gold_network_width*1.05+aa,primary.x))*gilding.w;
    let flow_width=shape.w*(0.65+0.7*small);
    let flow_gold=1.0-smoothstep(max(0.0,flow_width*0.85-footprint),flow_width*1.05+footprint,line);
    gold=max(gold,flow_gold*details.z*gilding.w);
    gold=max(gold,(1.0-smoothstep(0.002-fp*5.0,0.009+fp*5.0,secondary.x))*smoothstep(0.34,0.8,cloud)*gilding.w*0.8*fine_fade);
    if finish.x>0.0 {
        let halo=(1.0-smoothstep(main_width*1.05,main_width*1.25+footprint,line))*(1.0-main)*smoothstep(0.38,0.62,small);
        gold=max(gold,halo*gilding.w);
    }
    let grain=marble_grain(uv,i32(details.y),seed+503u,footprint);
    let gold_color=mix(gilding.xyz*0.45,gilding.xyz,smoothstep(0.15,0.85,grain));
    color=mix(color,gold_color,gold);
    let flecks=smoothstep(0.6,0.94,grain)*finish.z*0.22*(1.0-white)*(1.0-gold);
    color=mix(color,mix(light.xyz,calcite.xyz,0.25),flecks);
    color=clamp(color,vec3<f32>(0.0),vec3<f32>(2.0));
    let roughness=clamp(mix(dark.w+0.025*(grain-0.5),0.27+0.05*grain,gold),0.2,1.0);
    return SurfaceSample(vec4<f32>(color,roughness),vec4<f32>(gold*finish.w,0.5+0.015*(grain-0.5)+0.035*white+0.015*gold,1.0,1.0),vec4<f32>(0.0));
}

// Rock1 shares deterministic periodic noise with the mineral programs.
fn rock_cell(uv:vec2<f32>,n:vec2<i32>,seed:u32)->vec4<f32> {
    let p=uv*vec2<f32>(n);let base=vec2<i32>(floor(p));var first=100.0;var second=100.0;var a=vec2<f32>(0.0);var b=vec2<f32>(0.0);var id=0.0;
    for(var y=-1;y<=1;y++){for(var x=-1;x<=1;x++){
        let c=base+vec2<i32>(x,y);let q=vec2<f32>(c)+0.15+0.7*vec2<f32>(periodic_hash(c,n,seed),periodic_hash(c,n,seed+11u));let d=dot(p-q,p-q);
        if d<first {second=first;b=a;first=d;a=q;id=periodic_hash(c,n,seed+912u);}else if d<second {second=d;b=q;}
    }}
    return vec4<f32>(0.5*(second-first)/max(length(b-a),0.00001),id,p-a);
}
fn rock_sample(at:u32,uv:vec2<f32>,footprint:f32,seed:u32)->SurfaceSample {
    let dark=procedural_data.items[at];let light=procedural_data.items[at+1u];let oxide=procedural_data.items[at+2u];let mineral=procedural_data.items[at+3u];
    let blocks=procedural_data.items[at+4u];let finish=procedural_data.items[at+5u];let strata=procedural_data.items[at+6u];let shape=procedural_data.items[at+7u];let detail=procedural_data.items[at+8u];
    let a=marble_fbm(uv,2,seed+31u,4u,footprint);let b=marble_fbm(uv,3,seed+71u,4u,footprint);
    let q=vec2<f32>(uv.x+shape.x*uv.y,uv.y)+finish.x*(vec2<f32>(a,b)-0.5)+0.006*(vec2<f32>(marble_noise(uv,73,seed+89u,footprint),marble_noise(uv,73,seed+101u,footprint))-0.5);
    let fp=footprint*(1.0+finish.x*3.0+abs(shape.x));let n=vec2<i32>(blocks.xy);
    let primary=rock_cell(q,n,seed+151u);let secondary=rock_cell(q,n*vec2<i32>(3,2),seed+233u);
    let coarse=marble_fbm(q,7,seed+317u,4u,fp);let small=marble_fbm(q,27,seed+389u,4u,fp);
    let grain=marble_grain(uv,i32(finish.w),seed+431u,footprint);
    let aa=min(fp*f32(max(n.x,n.y))*0.5,0.18);let width=blocks.z*(0.25+2.5*pow(smoothstep(0.2,0.8,small),2.0));
    let main=1.0-smoothstep(max(0.0,width*0.45-aa),width+aa,primary.x);
    let sub=(1.0-smoothstep(max(0.0,width*0.12-aa*2.0),width*0.4+aa*2.0,secondary.x))*smoothstep(0.27,0.7,coarse)*detail.z;
    let joint=max(main,sub);let slope=fract(primary.y*vec2<f32>(17.0,43.0))-0.5;
    let plane=0.62+0.3*(primary.y-0.5)+1.5*dot(primary.zw,slope);
    let cut=0.9-0.75*abs(primary.z*0.7-primary.w*0.8+primary.y-0.5);
    let bevel=smoothstep(width,width+0.12*shape.w+0.005,primary.x);
    let face=mix(0.6,clamp(min(plane,cut),0.15,0.95),finish.y)*mix(1.0,0.7+0.3*bevel,shape.w);
    let count=i32(strata.x);var phase=dot(uv,shape.xy)*strata.x+strata.z*strata.x*0.2*(a-0.5)+0.12*(small-0.5);
    phase+=strata.w*1.6*(periodic_noise(vec2<f32>(phase/strata.x,0.37),vec2<i32>(max(count/3,1),1),seed+503u)-0.5);
    let layer=i32(floor(phase));let t=fract(phase);let hardness=periodic_hash(vec2<i32>(layer,0),vec2<i32>(count,1),seed+547u);
    let rise=smoothstep(0.015,0.08,t);let lip=1.0-smoothstep(0.68,0.98,t);let shelf=rise*lip;
    let lamination=mix(0.5,abs(sin(3.14159265359*(phase*4.0+small*0.65))),1.0-smoothstep(0.25,0.75,footprint*strata.x*4.0*length(shape.xy)));
    let layer_height=0.24+0.48*hardness+0.2*shelf-0.045*(1.0-lamination)-detail.w*0.2*(1.0-shelf);let pits=smoothstep(0.57,0.78,small)*shape.z;
    let height=clamp(mix(face,layer_height,strata.y*0.9)-joint*blocks.w*0.5-pits*0.12+detail.y*((small-0.5)*0.75+(marble_noise(uv,96,seed+467u,footprint)-0.5)*0.08),0.02,0.98);
    var value=mix(0.34+0.46*coarse+0.22*(primary.y-0.5),0.18+0.68*hardness+0.12*shelf,strata.y);
    value=pow(clamp(value+finish.z*0.24*(grain-0.5)+0.35*(small-0.5)+strata.y*0.06*(lamination-0.5),0.0,1.0),light.w);
    var color=mix(dark.xyz,light.xyz,value);let rust=mix(smoothstep(0.46,0.76,small)*(joint*0.65+smoothstep(0.68,0.83,coarse)*0.35),smoothstep(0.25,0.72,hardness)*(0.55+0.45*small),strata.y)*oxide.w;
    color=mix(color,oxide.xyz,rust);let crystals=smoothstep(0.55,0.8,small)*smoothstep(0.59,0.86,grain)*mineral.w;
    let seams=(1.0-smoothstep(0.008,0.035,t))*smoothstep(0.82,0.96,hardness)*strata.y*mineral.w;
    color=mix(color,mineral.xyz,max(crystals,seams));
    let roughness=clamp(dark.w+detail.x*(grain-0.5)+0.1*pits+0.06*joint,0.2,1.0);
    let ao=clamp(1.0-0.5*joint*blocks.w-0.2*(1.0-shelf)*strata.y-0.12*pits,0.25,1.0);
    return SurfaceSample(vec4<f32>(color,roughness),vec4<f32>(0.0,height,1.0,ao),vec4<f32>(0.0));
}
// Rock2 coats a continuous surface. Large fracture planes belong to source geometry.
fn rock_surface_sample(at:u32,uv:vec2<f32>,footprint:f32,seed:u32)->SurfaceSample {
    let dark=procedural_data.items[at];let light=procedural_data.items[at+1u];let oxide=procedural_data.items[at+2u];let mineral=procedural_data.items[at+3u];
    let blocks=procedural_data.items[at+4u];let finish=procedural_data.items[at+5u];let strata=procedural_data.items[at+6u];let shape=procedural_data.items[at+7u];let detail=procedural_data.items[at+8u];
    return rock_surface_fields(uv,footprint,seed,dark,light,oxide,mineral,blocks,finish,strata,shape,detail);
}
fn rock_surface_fields(uv:vec2<f32>,footprint:f32,seed:u32,
    dark:vec4<f32>,light:vec4<f32>,oxide:vec4<f32>,mineral:vec4<f32>,blocks:vec4<f32>,
    finish:vec4<f32>,strata:vec4<f32>,shape:vec4<f32>,detail:vec4<f32>)->SurfaceSample {
    let a=marble_fbm(uv,2,seed+31u,4u,footprint);let b=marble_fbm(uv,3,seed+71u,4u,footprint);
    let q=vec2<f32>(uv.x+shape.x*uv.y,uv.y)+finish.x*(vec2<f32>(a,b)-0.5);
    let fp=footprint*(1.0+finish.x*3.0+abs(shape.x));
    let coarse=marble_fbm(q,4,seed+317u,4u,fp);let small=marble_fbm(q,37,seed+389u,4u,fp);let fine=marble_fbm(q,128,seed+467u,2u,fp);
    let grain=marble_grain(uv,i32(finish.w),seed+431u,footprint);
    let frequency=i32(blocks.x)*7+i32(blocks.y)*3;
    let seam=abs(marble_fbm(q,frequency,seed+151u,3u,fp)-0.5);let cross=abs(marble_fbm(q,frequency*2,seed+233u,2u,fp)-0.5);
    let aa=min(fp*f32(frequency)*0.12,0.08);let width=blocks.z*(0.35+1.3*small);
    let interrupted=smoothstep(0.53,0.7,coarse)*smoothstep(0.42,0.64,small);
    let fissure=min(1.0,(1.0-smoothstep(width,width+0.008+aa,seam))+detail.z*(1.0-smoothstep(width*0.4,width*0.4+0.008+aa,cross)))*interrupted*(1.0-smoothstep(0.3,0.9,fp*f32(frequency)));
    let phase=dot(uv,shape.xy)*strata.x+strata.z*strata.x*0.15*(a-0.5)+strata.w*0.8*(small-0.5);
    let band=sin(6.28318530718*phase)*(1.0-smoothstep(0.2,0.75,footprint*strata.x*length(shape.xy)));
    let pits=smoothstep(0.62,0.83,fine)*shape.z;
    let height=clamp(0.5+detail.y*((small-0.5)*0.55+(fine-0.5)*0.3)+finish.y*0.04*(coarse-0.5)+strata.y*band*(0.015+0.025*detail.w)-fissure*blocks.w*0.2-pits*0.08,0.02,0.98);
    let value=pow(clamp(0.52+0.65*(coarse-0.5)+0.25*(small-0.5)+finish.z*0.32*(grain-0.5)+strata.y*0.17*band,0.0,1.0),light.w);
    var color=mix(dark.xyz,light.xyz,value);
    let rust=oxide.w*smoothstep(0.45,0.75,b)*(0.35+0.65*small);color=mix(color,oxide.xyz,rust);
    let crystals=smoothstep(0.54,0.76,small)*smoothstep(0.56,0.8,grain)*mineral.w;
    color=mix(color,mineral.xyz,crystals*0.65);color=mix(color,dark.xyz,fissure*blocks.w*0.25);
    let roughness=clamp(dark.w+detail.x*(grain-0.5)+shape.w*0.06*(small-0.5)+pits*0.08,0.2,1.0);
    let ao=clamp(1.0-0.12*fissure*blocks.w-0.08*pits,0.85,1.0);
    return SurfaceSample(vec4<f32>(color,roughness),vec4<f32>(0.0,height,1.0,ao),vec4<f32>(0.0));
}

fn stone_weathering(p:vec3<f32>,variation:vec2<f32>,seed:u32,fp:f32,large_patch:f32)->vec2<f32> {
    // Coarser joint planes pass through the mass, including where the
    // projection changes. Break their continuity along weathered faces.
    let q=p.xz+vec2<f32>(0.68,-0.85)*p.y;
    let chips=marble_noise(q,47,seed,fp)-0.5;
    let chips2=marble_noise(q,88,seed+1u,fp)-0.5;
    let fault=dot(p,vec3<f32>(0.46,0.79,0.38))+0.31*large_patch+
        0.043*marble_noise(q*0.25,36,seed,fp*0.25)+0.008*chips;
    let distance_to_joint=abs(fract(fault*1.55+variation.y)-0.5)/1.55;
    let joint=(1.-smoothstep(0.001,0.008+fp,distance_to_joint))*
        smoothstep(0.30,0.64,marble_noise(q*0.25,13,seed+7u,fp*0.25))*meadow_fade(0.044,fp);
    let chipped=chips*0.92+chips2*0.72;
    return vec2<f32>(chipped,joint);
}

// The same Rock2 mineral model as authored meshes. Blend in tile space so
// steep faces retain their scale, with one seed and weathering tint per mass.
fn river_stone(p:vec3<f32>,n:vec3<f32>,kind:f32,variation:vec2<f32>,fp:f32)->SurfaceSample {
    var dark=vec3<f32>(0.045,0.045,0.05);
    var light=vec3<f32>(0.45,0.423,0.385);
    var banding=0.04;
    if kind>2.5 {
        dark=vec3<f32>(0.115,0.053,0.025);light=vec3<f32>(0.56,0.38,0.25);banding=0.45;
    } else if kind>1.5 {
        dark=vec3<f32>(0.035,0.027,0.02);light=vec3<f32>(0.405,0.39,0.365);banding=0.85;
    } else if kind>0.5 {
        dark=vec3<f32>(0.014,0.016,0.019);light=vec3<f32>(0.145,0.16,0.17);
    }
    let seed=u32(round(variation.x))+317u;
    let tone=mix(vec3<f32>(0.72,0.8,0.89),vec3<f32>(1.22,1.1,0.94),variation.y);
    let large_patch=meadow_wave_noise(p.xz*0.65+p.y*vec2<f32>(0.52,-0.47));
    var albedo=mix(dark,light,0.45);
    var relief=0.;
    var rough=0.81;
    let detail=1.-smoothstep(0.023,0.09,fp);
    if detail>0. {
        let w=n*n*n*n;
        let weight=w/max(dot(w,vec3<f32>(1.)),0.00001);
        var total=0.;
        var color=vec4<f32>(0.);
        let uvw=p*0.45;
        let planes=array<vec2<f32>,3>(uvw.zy,uvw.xz,uvw.xy);
        for(var j=0u;j<3u;j++){
            let blend=weight[j]*smoothstep(0.02,0.09,weight[j]);
            if blend<=0. {continue;}
            let uv=planes[j]+0.16*(large_patch-0.5)*vec2<f32>(1.,-0.34);
            let stone=rock_surface_fields(uv,fp*0.45,seed+109u*j,
                vec4<f32>(dark,0.78),vec4<f32>(light,1.22),
                vec4<f32>(0.33,0.165,0.072,0.18),vec4<f32>(0.75,0.725,0.63,0.89),
                vec4<f32>(3.,4.,0.026,0.97),vec4<f32>(0.15,0.66,1.,330.),
                vec4<f32>(18.,banding,0.28,0.76),vec4<f32>(0.,1.,0.61,0.68),
                vec4<f32>(0.24,0.9,0.48,0.32));
            color+=blend*vec4<f32>(stone.color.xyz*stone.response.w,stone.color.w);
            relief+=blend*(stone.response.y-0.5);
            total+=blend;
        }
        color/=max(total,0.001);
        let weather=stone_weathering(p,variation,seed,fp,large_patch);
        let chipped=weather.x;
        let joint=weather.y;
        let mineral=max(vec3<f32>(0.01),color.xyz*1.42-albedo*0.42);
        albedo=mix(albedo,mineral*(1.+chipped)*(1.-0.82*joint),detail);
        relief+=0.19*chipped-0.48*joint;
        rough=mix(rough,color.w,detail);
    }
    let tint=tone*(0.65+0.68*large_patch);
    return SurfaceSample(vec4<f32>(tint*albedo,rough),vec4<f32>(1.,0.032*relief*detail,1.,1.),vec4<f32>(0.));
}

// Partially buried, tilted pebbles. Select the highest exposed cap among
// overlapping candidates. The smaller fraction fills gaps in the coarse bed.
fn gravel_caps(p:vec2<f32>,seed:u32,share:f32,aa:f32)->vec3<f32> {
    let base=vec2<i32>(floor(p));
    var cap=-1.;
    var tone=0.;
    var rise=0.;
    for(var y=-1;y<=1;y++){for(var x=-1;x<=1;x++){
        let cell=base+vec2<i32>(x,y);
        let q=bitcast<vec2<u32>>(cell);
        var h=(q.x*2654435761u)^(q.y*2246822519u)^seed;
        h=(h^(h>>15u))*2246822519u;
        h=(h^(h>>13u))*3266489917u;
        h=h^(h>>16u);
        if f32(h&255u)>255.*share {continue;}
        let random=vec3<f32>(f32((h>>8u)&255u),f32((h>>16u)&255u),f32(h>>24u))/255.;
        let offset=p-vec2<f32>(cell)-(random.xy*0.96+0.02);
        let angle=vec2<f32>(f32(h&31u),f32((h>>13u)&31u))-15.5;
        let axis=normalize(angle);
        let radius=0.21+0.5*random.z;
        let v=vec2<f32>(dot(offset,axis),dot(offset,vec2<f32>(axis.y,-axis.x))*(1.+0.98*fract(random.x*19.)))/radius;
        let dist=mix(dot(v,v),max(v.x*v.x,v.y*v.y),0.57*fract(random.y*17.));
        let score=radius*(1.-dist+0.17*v.x-0.19*v.x*v.y);
        if score>cap {
            cap=score;
            tone=fract(dot(random,vec3<f32>(12.43,19.91,4.52)));
            rise=radius*sqrt(clamp(1.-dist,0.,1.));
        }
    }}
    return vec3<f32>(smoothstep(-aa,aa+0.04,cap),rise,tone);
}

fn mapped_channel(v:VertexOut,fp:f32)->SurfaceSample { return SurfaceSample(); }
fn channel_surface(v:VertexOut,fp:f32)->SurfaceSample {
    let p=v.material_projection_weights.yz;
    if v.chart0.w>3.5 {
        let n=normalize(v.normal);
        var rock=SurfaceSample();
        if globals.channel_metric.x>0. {rock=mapped_channel(v,fp);}
        else {rock=river_stone(v.chart1.xyz,n,v.chart0.w-4.,p,fp);}
        let habitat=v.chart1.w*smoothstep(-0.12,0.76,dot(n,ambient_up()));
        if habitat>0.02 {
            let q=v.chart1.xz+v.chart1.y*vec2<f32>(0.69,-0.48)+fract(round(p.x)*0.0137);
            let clump=meadow_wave_noise(q*3.6);
            let tuft=mix(0.5,meadow_wave_noise(q*19.2),meadow_fade(0.05,fp));
            let fibre=mix(0.5,meadow_wave_noise(q*94.),meadow_fade(0.01,fp));
            let fuzz=0.08+min(0.22,fp*1.4);
            let moss=smoothstep(0.95-fuzz,0.95+fuzz,habitat+0.61*clump+0.25*tuft+0.13*fibre);
            let green=mix(vec3<f32>(0.025,0.048,0.009),vec3<f32>(0.16,0.225,0.047),tuft*clump);
            rock.color=mix(rock.color,vec4<f32>(green*(0.48+fibre),0.94),moss);
            rock.response.y+=moss*(0.005+0.006*tuft+0.003*fibre);
        }
        return rock;
    }
    if globals.channel_metric.x>0. {return mapped_channel(v,fp);}
    let field=meadow_wave_noise(p*0.51);
    let mottling=meadow_wave_noise(p*3.41);
    let grain=mix(0.5,meadow_wave_noise(p*54.1),meadow_fade(0.018,fp));
    let cover=smoothstep(0.02,0.97,v.chart0.x+(mottling-0.5)*0.24);
    let bare=smoothstep(0.1,0.9,v.chart0.y+(mottling-0.5)*0.34);
    let gravel=clamp(v.chart0.z+(field-0.5)*0.4+(mottling-0.5)*0.28,0.,1.);
    var sediment=mix(vec3<f32>(0.328,0.244,0.153),vec3<f32>(0.154,0.129,0.102),gravel);
    sediment*=0.26+0.43*field+0.48*mottling+0.57*grain;
    var height=0.001*(grain-0.5);
    if fp<0.056 && bare<0.995 {
        let q=p+0.038*(vec2<f32>(mottling,meadow_wave_noise(p*4.27))-0.5);
        let warp=vec2<f32>(grain-0.5,meadow_wave_noise(p*29.)-0.5)*0.004;
        let uv=q+warp;
        for(var i=0u;i<2u;i++){
            let size=select(0.038,0.124,i==1u);
            let fade=1.-smoothstep(0.11,0.45,fp/size);
            if fade<=0. {continue;}
            let coord=select(vec2<f32>(uv.x*0.6-uv.y*0.8,uv.y*0.6+uv.x*0.8),
                vec2<f32>(uv.x*0.936+uv.y*0.352,uv.y*0.936-uv.x*0.352),i==1u);
            let share=select(0.35+0.64*gravel,0.04+0.93*gravel,i==1u);
            let chip=gravel_caps(coord/size,1351u+73u*i,share,max(0.015,fp/size));
            let warm=fract(7.315*chip.z);
            let tint=mix(vec3<f32>(0.67,0.78,0.86),vec3<f32>(1.18,0.87,0.58),warm);
            let albedo=tint*(0.064+0.30*chip.z*chip.z)*(0.61+0.78*grain);
            let amount=fade*chip.x;
            sediment=mix(sediment,albedo*(0.62+0.88*chip.y),amount);
            height=mix(height,0.26*size*chip.y,amount);
        }
    }
    var result=SurfaceSample(vec4<f32>(sediment,0.84),vec4<f32>(1.,height,1.,1.),vec4<f32>(0.));
    if bare>0.001 {
        let stone=river_stone(vec3<f32>(p.x,0.,p.y),vec3<f32>(0.,1.,0.),v.chart0.w,vec2<f32>(21000.,0.51),fp);
        result=sample_mix(result,stone,bare);
    }
    result.response.x=cover;
    result.response.y*=cover;
    return result;
}

override fixed_recipe: bool = false;
override anatomical_material: bool = true;
fn recipe_tile_sample(info:vec4<u32>,uv:vec2<f32>,footprint:f32)->SurfaceSample {
    if info.x==3u {
        let lod=clamp(log2(max(1.0,footprint*f32(info.z))),0.0,log2(f32(info.z)));
        return fixed_gpu_sample(info,uv,lod);
    }
    if info.x==2u {
        let last=u32(log2(f32(info.z)));let lod=clamp(log2(max(1.0,footprint*f32(info.z))),0.0,f32(last));
        let level=u32(floor(lod));
        return sample_mix(fixed_level(info,uv,level),fixed_level(info,uv,min(level+1u,last)),fract(lod));
    }
    if fixed_recipe { return sample_load(info.y+2u); }
    var sample=sample_load(info.y+2u);let metadata=procedural_data.items[info.y+5u];let uv0=fract(uv);
    let seed0=u32(metadata.x)|(u32(metadata.z)<<16u);
    var words=0u;
    if metadata.w>2.5 {sample=rock_surface_sample(info.y+6u,uv0,footprint,seed0);words=9u;}
    else if metadata.w>1.5 {sample=rock_sample(info.y+6u,uv0,footprint,seed0);words=9u;}
    else if metadata.w>0.5 {sample=marble_sample(info.y+6u,uv0,footprint,seed0);words=8u;}
    for(var layer=0u;layer<8u;layer++) {
        if layer>=u32(metadata.y) {break;}
        let at=info.y+6u+words+6u*layer;let f=procedural_data.items[at];let settings=procedural_data.items[at+1u];let mask=procedural_data.items[at+2u];
        let seed=(u32(metadata.x)|(u32(metadata.z)<<16u))+(u32(f.w)|(u32(settings.z)<<16u));var q=uv0;
        let packed_warp=u32(settings.w);let warp_n=vec2<i32>(i32(packed_warp>>8u),i32(packed_warp&255u));
        // The first octave is the widest: once it fades out the layer is its mean.
        let widest=footprint*f32(max(i32(f.y),i32(f.z)))*(1.0+settings.y*2.0*f32(max(warp_n.x,warp_n.y)));
        if widest>=0.75 && settings.x>=1.0 {
            var t=smoothstep(mask.x,mask.y,0.5);if mask.w>0.5 {t=1.0-t;}
            sample=sample_mix(sample,sample_load(at+3u),t*mask.z);continue;
        }
        if settings.y>0.0 {q+=settings.y*(vec2<f32>(periodic_noise(uv0,warp_n,seed+11u),periodic_noise(uv0,warp_n,seed+23u))-0.5);}
        var value=0.0;var total=0.0;var weight=0.5;var n=vec2<i32>(f.yz);
        for(var octave=0u;octave<4u;octave++) {
            if octave>=u32(settings.x) {break;}
            let fp=footprint*f32(max(n.x,n.y))*(1.0+settings.y*2.0*f32(max(warp_n.x,warp_n.y)));let coverage=1.0-smoothstep(0.25,0.75,fp);
            var v=0.5;if coverage>0.0 {v=recipe_field(q,n,seed+octave*1013u,f.x,fp*0.5);}
            value+=weight*mix(0.5,v,coverage);total+=weight;weight*=0.5;n*=2;
        }
        var t=smoothstep(mask.x,mask.y,value/total);if mask.w>0.5 {t=1.0-t;}
        sample=sample_mix(sample,sample_load(at+3u),t*mask.z);
    }
    return sample;
}
// Triangular lattice blending: each shared lattice vertex owns one transform.
// A vanishing edge weight gives the same field on either side of every seam.
fn recipe_sample(info:vec4<u32>,uv:vec2<f32>,footprint:f32)->SurfaceSample {
    return recipe_sample_lattice(info,uv,footprint,vec2<u32>(0u),false);
}
fn recipe_sample_lattice(info:vec4<u32>,uv:vec2<f32>,footprint:f32,lattice_origin:vec2<u32>,terrain:bool)->SurfaceSample {
    // One recipe_tile_sample call site, looped once without the lattice and
    // three times with it: the Metal compiler inlines every call, and this
    // function is reached from many places (relief marching, triplanar,
    // gradients), so separate sites multiplied its pipeline compile time.
    let flag=procedural_data.items[info.y].w;let lattice=flag>=1.5;
    var options=vec4<f32>(0.0);if lattice {options=procedural_data.items[info.y+u32(flag)-2u];}
    let seed=u32(options.x)|(u32(options.y)<<16u);
    // Unit row spacing lets whole terrain tiles translate the lattice exactly.
    let skew=select(vec2<f32>(uv.x-uv.y*0.57735026,uv.y*1.1547005),vec2<f32>(uv.x-uv.y*0.5,uv.y),terrain);
    let cell=vec2<i32>(floor(skew));let f=fract(skew);
    var offsets=array<vec2<i32>,3>(vec2<i32>(0,0),vec2<i32>(1,0),vec2<i32>(0,1));var bary=vec3<f32>(1.0-f.x-f.y,f.x,f.y);
    if f.x+f.y>1.0 {offsets=array<vec2<i32>,3>(vec2<i32>(1,1),vec2<i32>(0,1),vec2<i32>(1,0));bary=vec3<f32>(f.x+f.y-1.0,1.0-f.x,1.0-f.y);}
    var result=SurfaceSample(vec4<f32>(0.0),vec4<f32>(0.0),vec4<f32>(0.0));var total=0.0;
    for(var i=0u;i<select(1u,3u,lattice);i++) {
        var q=uv;let c=cell+offsets[i];
        if lattice {
            let site=vec3<i32>(bitcast<vec2<i32>>(lattice_origin+bitcast<vec2<u32>>(c)),0);
            let center=vec2<f32>(f32(c.x)+0.5*f32(c.y),f32(c.y)*select(0.8660254,1.0,terrain));let delta=uv-center;
            q=delta;var turn=0u;if options.w>0.5 {turn=u32(floor(hash_cell(site,seed+31u)*4.0))%4u;}
            if turn==1u {q=vec2<f32>(-delta.y,delta.x);}else if turn==2u {q=-delta;}else if turn==3u {q=vec2<f32>(delta.y,-delta.x);}
            q+=vec2<f32>(hash_cell(site,seed+11u),hash_cell(site,seed+23u));
        }
        let sample=recipe_tile_sample(info,q,footprint);
        if !lattice {return sample;}
        let weight=pow(max(bary[i],0.0),options.z)*(0.25+sample.response.y*sample.response.y);
        result.color+=sample.color*weight;result.response+=sample.response*weight;result.emission+=sample.emission*weight;total+=weight;
    }
    return SurfaceSample(result.color/max(total,1e-20),result.response/max(total,1e-20),result.emission/max(total,1e-20));
}
struct AnatomyHits { ids:vec4<u32>,groups:vec4<u32>,distances:vec4<f32>,count:u32, };
fn anatomy_hits(at:u32,p:vec3<f32>)->AnatomyHits {
    let header=procedural_data.items[at];let nodes=u32(header.x);let capsules=at+5u+3u*nodes;
    let continuous=procedural_data.items[at+4u].y>0.5;let stride=select(5u,7u,continuous);
    var result=AnatomyHits(vec4<u32>(0u),vec4<u32>(0u),vec4<f32>(1e30),0u);
    var node=0u;var best=1e30;
    loop {
        if node>=nodes {break;}
        let lo=procedural_data.items[at+5u+3u*node];let hi=procedural_data.items[at+6u+3u*node];let leaf=procedural_data.items[at+7u+3u*node];
        let bound=length(max(max(lo.xyz-p,p-hi.xyz),vec3<f32>(0.0)))-hi.w;
        if bound>best+4.0*header.z {node=u32(lo.w);continue;}
        for(var i=0u;i<u32(leaf.y);i++) {
            let id=u32(leaf.x)+i;let base=capsules+stride*id;let a=procedural_data.items[base];let b=procedural_data.items[base+1u];let frame=procedural_data.items[base+2u];
            let ab=b.xyz-a.xyz;let t=clamp(dot(p-a.xyz,ab)/dot(ab,ab),0.0,1.0);let d=length(p-a.xyz-ab*t)-mix(a.w,b.w,t);best=min(best,d);
            var slot=result.count;
            for(var j=0u;j<result.count;j++) {if result.groups[j]==u32(frame.w) {slot=j;break;}}
            if slot<result.count && d>=result.distances[slot] {continue;}
            if slot==result.count && result.count==3u && d>=result.distances[2] {continue;}
            result.ids[slot]=id;result.groups[slot]=u32(frame.w);result.distances[slot]=d;
            result.count=min(3u,max(result.count,slot+1u));
            loop {
                if slot==0u {break;}
                if result.distances[slot]>=result.distances[slot-1u] {break;}
                let distance=result.distances[slot-1u];let ident=result.ids[slot-1u];let group=result.groups[slot-1u];
                result.distances[slot-1u]=result.distances[slot];result.ids[slot-1u]=result.ids[slot];result.groups[slot-1u]=result.groups[slot];
                result.distances[slot]=distance;result.ids[slot]=ident;result.groups[slot]=group;slot-=1u;
            }
        }
        node+=1u;
    }
    return result;
}
fn anatomy_grid(uv:vec2<f32>,footprint:f32)->f32 {
    let q=abs(fract(uv/0.25)-0.5);let edge=max(q.x,q.y);let aa=min(0.04,footprint/0.25);
    return mix(0.85,0.08,smoothstep(0.46-aa,0.48+aa,edge));
}
fn anatomy_rotate(q:vec4<f32>,p:vec3<f32>)->vec3<f32> {
    return p+2.0*cross(q.xyz,cross(q.xyz,p)+q.w*p);
}
// Coating is evaluated in the undeformed source rest space, outside chart blending.
// x=coverage, y=geometric offset, z=shaded height in metres, w=color variation.
fn moss_field(at:u32,p:vec3<f32>,footprint:f32)->vec4<f32> {
    let a=procedural_data.items[at];let b=procedural_data.items[at+1u];let c=procedural_data.items[at+2u];
    if a.x<=0.0 {return vec4<f32>(0.0,0.0,0.0,0.5);}
    let seed=u32(a.z)|(u32(a.w)<<16u);var mask=1.0;
    if a.x<1.0 {
        var q=p/a.y;
        if b.x>0.0 {let low=q*0.6;q+=(vec3<f32>(value_noise(low,seed+11u),value_noise(low,seed+23u),value_noise(low,seed+37u))-0.5)*(b.x*0.9);}
        let density=mix(value_noise(q,seed),value_noise(q*2.0,seed+53u),0.4*b.x);
        let score=smoothstep(0.15,0.85,density);let edge=b.y+min(0.3,footprint/a.y);
        let threshold=(1.0+edge)-(1.0+2.0*edge)*a.x;mask=smoothstep(threshold-edge,threshold+edge,score);
    }
    if mask==0.0 {return vec4<f32>(0.0,0.0,0.0,0.5);}
    let q=p/b.w;let lump=0.65*value_noise(q,seed+101u)+0.35*value_noise(q*2.0,seed+173u);
    let raw=value_noise(p/c.x,seed+307u);let grain=1.0-abs(2.0*raw-1.0);let fade=1.0-smoothstep(0.35,0.8,footprint/c.x);
    let micro=mix(0.5,grain,fade);
    var variation=clamp(0.2+0.55*micro+0.25*lump,0.0,1.0);
    if c.w>0.0 {
        let qleaf=p/c.x;let cell=vec3<i32>(floor(qleaf));
        let r=vec3<f32>(hash_cell(cell,seed+401u),hash_cell(cell,seed+409u),hash_cell(cell,seed+419u))*2.0-1.0;
        let axis=normalize(r+vec3<f32>(0.003,0.007,0.011));let reference=select(vec3<f32>(0.0,1.0,0.0),vec3<f32>(0.0,0.0,1.0),abs(axis.z)<0.8);
        let across=normalize(cross(axis,reference));let normal=cross(axis,across);
        let local=qleaf-floor(qleaf)-0.5-r*0.025;
        let leaf=vec3<f32>(dot(local,axis)/0.4,dot(local,across)/0.16,dot(local,normal)/0.27);
        let aa=min(0.1,footprint/c.x);let shape=1.0-smoothstep(0.65-aa,1.0+aa,length(leaf));
        let pigment=clamp(0.56+0.32*hash_cell(cell,seed+431u)+0.08*leaf.x,0.0,1.0);
        let background=0.18+0.15*micro+0.2*lump;
        let visible=1.0-smoothstep(0.25,0.8,footprint/c.x);
        variation=mix(variation,mix(background,pigment,shape),c.w*visible);
    }
    var height=(micro-0.5)*c.y;
    let granules=procedural_data.items[at+5u];
    if granules.x>0.0 && footprint<0.8*granules.x {
        var qgran=p/granules.x;let low=qgran*0.37;
        qgran+=(vec3<f32>(value_noise(low,seed+509u),value_noise(low,seed+521u),value_noise(low,seed+541u))-0.5)*0.65;
        let cell=vec3<i32>(floor(qgran));let local=qgran-floor(qgran)-0.5;let edge=abs(local);
        let window=(1.0-smoothstep(0.43,0.5,edge.x))*(1.0-smoothstep(0.43,0.5,edge.y))*(1.0-smoothstep(0.43,0.5,edge.z));
        let jitter=(vec3<f32>(hash_cell(cell,seed+577u),hash_cell(cell,seed+587u),hash_cell(cell,seed+599u))-0.5)*0.24;
        let radius=0.25+0.1*hash_cell(cell,seed+607u);
        let mound=1.0-smoothstep(0.08,1.0,length((local-jitter)*vec3<f32>(1.0,1.1,1.0))/radius);
        let tint=hash_cell(cell,seed+557u);let selected=select(0.0,1.0,granules.w==1.0 || hash_cell(cell,seed+569u)<granules.w);
        let visible=1.0-smoothstep(0.25,0.8,footprint/granules.x);
        let delta=granules.z*((mound-0.5)*0.5+(tint-0.5)*0.3*window)*visible;
        let dark=selected*mound*procedural_data.items[at+3u].w*visible;
        variation=clamp(variation+delta,0.0,1.0)*(1.0-dark);
        height+=(mound*(0.7+0.3*tint)-0.5)*granules.y*visible;
    }
    return vec4<f32>(mask,mask*b.z*(0.3+0.7*lump),height,variation);
}
fn anatomy_sample(info:vec4<u32>,p:vec3<f32>,dx:vec3<f32>,dy:vec3<f32>,hits:AnatomyHits)->SurfaceSample {
    let at=info.w;let header=procedural_data.items[at];let capsules=at+5u+3u*u32(header.x);let tile=procedural_data.items[info.y].xy;
    let young=procedural_data.items[at+1u];let mature=procedural_data.items[at+2u];let evolution=procedural_data.items[at+3u];let growth_response=procedural_data.items[at+4u].x;
    let continuous=procedural_data.items[at+4u].y>0.5;let stride=select(5u,7u,continuous);
    var distances=hits.distances;var nearest=hits.distances.x;var farthest=nearest;
    if continuous {
        nearest=1e30;farthest=-1e30;
        for(var i=0u;i<hits.count;i++) {
            let base=capsules+stride*hits.ids[i];let a=procedural_data.items[base];let b=procedural_data.items[base+1u];
            let ab=b.xyz-a.xyz;let t=clamp(dot(p-a.xyz,ab)/dot(ab,ab),0.0,1.0);
            let d=length(p-a.xyz-ab*t)-mix(a.w,b.w,t);distances[i]=d;nearest=min(nearest,d);farthest=max(farthest,d);
        }
    }
    var result=SurfaceSample(vec4<f32>(0.0),vec4<f32>(0.0),vec4<f32>(0.0));var total=0.0;
    for(var i=0u;i<hits.count;i++) {
        let base=capsules+stride*hits.ids[i];let a=procedural_data.items[base];let b=procedural_data.items[base+1u];let frame=procedural_data.items[base+2u];let arc=procedural_data.items[base+3u];let clocks=procedural_data.items[base+4u];
        let ab=b.xyz-a.xyz;var tangent=normalize(ab);var n=frame.xyz;var binormal=cross(tangent,n);let delta=p-a.xyz;let t=clamp(dot(delta,ab)/dot(ab,ab),0.0,1.0);
        let arc_gain=(arc.y-arc.x)/length(ab);
        var q=vec2<f32>(dot(delta,n),dot(delta,binormal));var v=arc.x+dot(delta,tangent)*arc_gain;
        if continuous {
            let rotation=normalize(mix(procedural_data.items[base+5u],procedural_data.items[base+6u],t));
            n=anatomy_rotate(rotation,vec3<f32>(1.0,0.0,0.0));binormal=anatomy_rotate(rotation,vec3<f32>(0.0,1.0,0.0));tangent=anatomy_rotate(rotation,vec3<f32>(0.0,0.0,1.0));
            let radial=delta-ab*t;q=vec2<f32>(dot(radial,n),dot(radial,binormal));v=mix(arc.x,arc.y,t)+dot(radial,tangent)*arc_gain;
        }
        let powers=q*q*q*q;let w=powers.y/max(powers.x+powers.y,1e-16);
        let du=vec2<f32>(dot(dx,n),dot(dx,tangent)*arc_gain)/tile;let dv=vec2<f32>(dot(dy,n),dot(dy,tangent)*arc_gain)/tile;
        let du2=vec2<f32>(dot(dx,binormal),dot(dx,tangent)*arc_gain)/tile;let dv2=vec2<f32>(dot(dy,binormal),dot(dy,tangent)*arc_gain)/tile;
        let fp=max(length(du),length(dv));let fp2=max(length(du2),length(dv2));
        var pair=array<SurfaceSample,2>();
        for(var k=0u;k<2u;k++) {pair[k]=recipe_sample(info,vec2<f32>(select(q.x,q.y,k==1u),v)/tile,select(fp,fp2,k==1u));}
        var sample=sample_mix(pair[0],pair[1],1.0-w);
        if header.w>0.5 {
            let footprint=max(length(dx),length(dy));let g=mix(anatomy_grid(vec2<f32>(q.y,v),footprint),anatomy_grid(vec2<f32>(q.x,v),footprint),w);
            sample=SurfaceSample(vec4<f32>(vec3<f32>(g),0.9),vec4<f32>(0.0,0.5,1.0,1.0),vec4<f32>(0.0));
        } else {
            let age=max(0.0,mix(clocks.z,clocks.w,t));let m=1.0-exp(-age/evolution.x);let growth=max(0.0,mix(arc.z,arc.w,t));
            let gain=mix(young.w,mature.w,m)+growth_response*growth/(1.0+growth);
            sample.color=vec4<f32>(sample.color.xyz*mix(young.xyz,mature.xyz,m)*(1.0-0.35*evolution.w),clamp(sample.color.w-evolution.z+mix(evolution.y,evolution.z,m)-0.2*evolution.w,0.2,1.0));
            sample.response.y=clamp(0.5+(sample.response.y-0.5)*gain,0.0,1.0);
        }
        let distance=length(delta-ab*t)-mix(a.w,b.w,t);var weight=exp(-(distance-hits.distances.x)/header.z);
        if continuous {
            weight=exp(-(distances[i]-nearest)/header.z);
            if hits.count==3u && farthest-nearest>1e-5 {let window=clamp((farthest-distances[i])/(farthest-nearest),0.0,1.0);weight*=window*window*(3.0-2.0*window);}
        }
        result.color+=sample.color*weight;result.response+=sample.response*weight;result.emission+=sample.emission*weight;total+=weight;
    }
    var surface=SurfaceSample(result.color/max(total,1e-20),result.response/max(total,1e-20),result.emission/max(total,1e-20));
    let coating=u32(procedural_data.items[at+4u].z);
    if coating>0u && header.w<0.5 && procedural_data.items[at+coating].x>0.0 {
        let field=moss_field(at+coating,p,max(length(dx),length(dy)));let properties=procedural_data.items[at+coating+2u];
        let dark=procedural_data.items[at+coating+3u].xyz;let light=procedural_data.items[at+coating+4u].xyz;
        surface.color=vec4<f32>(mix(surface.color.xyz,mix(dark,light,field.w),field.x),mix(surface.color.w,properties.z,field.x));
        let bark=(surface.response.y-0.5)*procedural_data.items[at+4u].w;
        let height=mix(bark,field.z,field.x);
        surface.response.y=clamp(0.5+height/max(procedural_data.items[info.y+1u].x,1e-12),0.0,1.0);
        surface.response.x*=1.0-field.x;surface.response.w=mix(surface.response.w,0.97,field.x);surface.emission*=1.0-field.x;
    }
    return surface;
}

override prepared_anatomy: bool = false;
fn prepared_anatomy_sample(info:vec4<u32>,in:VertexOut,offset:vec2<f32>)->SurfaceSample {
    let tile=procedural_data.items[info.y].xy;
    let charts=array<vec4<f32>,3>(in.chart0,in.chart1,in.chart2);
    let weights=array<vec2<f32>,3>(in.chart_weights.xy,in.chart_weights.zw,in.chart_last.xy);
    let ages=array<vec2<f32>,3>(in.chart_last.zw,in.chart_evolution.xy,in.chart_evolution.zw);
    let young=procedural_data.items[info.w+1u];let mature=procedural_data.items[info.w+2u];let evolution=procedural_data.items[info.w+3u];
    var surface=SurfaceSample(vec4<f32>(0.),vec4<f32>(0.),vec4<f32>(0.));
    for(var j=0u;j<3u;j++) {
        let chart=charts[j]/tile.xyxy;
        let dx=dpdx(chart);let dy=dpdy(chart);
        let q=chart+dx*offset.x+dy*offset.y;
        let a=recipe_sample(info,q.xy,max(length(dx.xy),length(dy.xy)));
        let b=recipe_sample(info,q.zw,max(length(dx.zw),length(dy.zw)));
        let sum=weights[j].x+weights[j].y;
        var s=SurfaceSample(a.color*weights[j].x+b.color*weights[j].y,a.response*weights[j].x+b.response*weights[j].y,a.emission*weights[j].x+b.emission*weights[j].y);
        let m=ages[j].x;
        s.color=vec4<f32>(s.color.xyz*mix(young.xyz,mature.xyz,m)*(1.-0.35*evolution.w),clamp(s.color.w/max(sum,1e-20)-evolution.z+mix(evolution.y,evolution.z,m)-0.2*evolution.w,0.2,1.)*sum);
        s.response.y=clamp(0.5+(s.response.y/max(sum,1e-20)-0.5)*ages[j].y,0.,1.)*sum;
        surface.color+=s.color;surface.response+=s.response;surface.emission+=s.emission;
    }
    return surface;
}

fn recipe_uv(rest:vec3<f32>,domain:vec4<f32>)->vec2<f32> {
    if domain.z>2.5 && domain.z<3.5 {
        var angle=0.5;
        if dot(rest.xz,rest.xz)>1e-12 {angle=atan2(rest.x,rest.z)/6.283185307179586+0.5;}
        return vec2<f32>(angle,rest.y)/domain.xy;
    }
    return detail_coordinate(rest,domain.z)/domain.xy;
}
fn recipe_delta(rest:vec3<f32>,delta:vec3<f32>,domain:vec4<f32>)->vec2<f32> {
    if domain.z>2.5 && domain.z<3.5 {
        let radius2=max(dot(rest.xz,rest.xz),1e-12);
        let angular=(rest.z*delta.x-rest.x*delta.z)/(6.283185307179586*radius2);
        return vec2<f32>(angular,delta.y)/domain.xy;
    }
    return recipe_uv(delta,domain);
}
// Local metric planes. On a vertical surface the second coordinate always
// points up, even as the normal turns from X to Z.
fn mesh_plane(p:vec3<f32>,axis:u32)->vec2<f32> {
    return select(select(p.zy,p.xz,axis==1u),p.xy,axis==2u);
}
fn triplanar_sample(info:vec4<u32>,p:vec3<f32>,w:vec3<f32>,footprint:f32)->SurfaceSample {
    let tile=procedural_data.items[info.y].xy;let none=SurfaceSample(vec4<f32>(0.0),vec4<f32>(0.0),vec4<f32>(0.0));
    // A projection with no weight contributes nothing.
    var a=none;var b=none;var c=none;
    if w.x!=0.0 {a=recipe_sample(info,p.yz/tile,footprint);}
    if w.y!=0.0 {b=recipe_sample(info,p.xz/tile,footprint);}
    if w.z!=0.0 {c=recipe_sample(info,p.xy/tile,footprint);}
    return SurfaceSample(a.color*w.x+b.color*w.y+c.color*w.z,a.response*w.x+b.response*w.y+c.response*w.z,a.emission*w.x+b.emission*w.y+c.emission*w.z);
}
struct ReliefSample { sample:SurfaceSample, shadow:f32, uv:vec2<f32>, };
fn recipe_relief(info:vec4<u32>,uv:vec2<f32>,footprint:f32,du:vec3<f32>,dv:vec3<f32>,normal:vec3<f32>,world:vec3<f32>,geometric_pixel:f32)->ReliefSample {
    let domain=procedural_data.items[info.y];let relief=procedural_data.items[info.y+1u];
    var q=uv;var depth=0.0;var shadow=1.0;
    let delta=globals.view_position.xyz-world;let view=delta/max(length(delta),0.000001);let no_v=dot(normal,view);
    // Bound grazing offsets and fade when the relief becomes subpixel.
    var world_pixel=footprint*max(domain.x,domain.y);
    if domain.z>2.5 {world_pixel=geometric_pixel;}
    let depth_scale=max(relief.x,1e-8);
    let fade=smoothstep(0.05,0.2,no_v)*(1.0-smoothstep(depth_scale*0.5,depth_scale*2.0,max(world_pixel,1e-8)));
    if domain.w>0.5 && domain.w<1.5 && relief.x>0.0 && fade>0.0 {
        let shift=vec2<f32>(dot(du,view),dot(dv,view))*relief.x*fade/max(no_v,0.05);
        let steps=u32(relief.y);var previous=0.0;var lo=0.0;var hi=1.0;
        for(var i=0u;i<=48u;i++) {
            if i>steps {break;}
            let t=f32(i)/f32(steps);let h=1.0-recipe_sample(info,uv-shift*t,footprint).response.y;
            if t>=h {lo=previous;hi=t;break;}previous=t;
        }
        for(var i=0u;i<4u;i++) {let t=(lo+hi)*0.5;let h=1.0-recipe_sample(info,uv-shift*t,footprint).response.y;if t>=h {hi=t;}else{lo=t;}}
        depth=(lo+hi)*0.5;q=uv-shift*depth;
        let light=-normalize(globals.light.xyz);let no_l=dot(normal,light);
        if relief.z>0.0 && no_l>0.05 {
            let light_shift=vec2<f32>(dot(du,light),dot(dv,light))*relief.x*fade/no_l;
            for(var i=1u;i<=24u;i++) {
                if i>u32(relief.z) {break;}
                let t=depth*f32(i)/relief.z;let surface_depth=1.0-recipe_sample(info,q+light_shift*t,footprint).response.y;
                if surface_depth+0.015<depth-t {shadow=1.0-fade;break;}
            }
        }
    }
    return ReliefSample(recipe_sample(info,q,footprint),shadow,q);
}

// Procedural skin (materials::skin). Parameters live in segment slots 0..1.
// Feature points are jittered inside the middle half of each cell, so the
// eight cells around the sample always contain the nearest one.
fn skin_cell(p: vec3<f32>, seed: u32) -> vec2<f32> {
    let base = vec3<i32>(floor(p - 0.5));
    var best = 100.0; var id = 0.0;
    for (var i = 0; i < 8; i++) {
        let cell = base + vec3<i32>(i & 1, (i >> 1) & 1, (i >> 2) & 1);
        let jitter = vec3<f32>(hash_cell(cell, seed), hash_cell(cell, seed+7u), hash_cell(cell, seed+13u));
        let d = length(p - vec3<f32>(cell) - 0.25 - 0.5 * jitter);
        if d < best { best = d; id = hash_cell(cell, seed+29u); }
    }
    return vec2<f32>(best, id);
}
fn warp_small(p: vec3<f32>, seed: u32) -> vec3<f32> {
    return (vec3<f32>(value_noise(p * 600.0, seed + 40u), value_noise(p * 600.0, seed + 41u), value_noise(p * 600.0, seed + 42u)) - 0.5) * 0.5;
}
fn skin_fade(footprint: f32, frequency: f32) -> f32 { return 1.0 - smoothstep(0.25, 0.75, footprint * frequency); }
struct SkinSample { albedo: vec3<f32>, height: f32, roughness: f32, cavity: f32, };
fn skin_sample(p: vec3<f32>, footprint: f32, material: SurfaceMaterial, region: vec3<f32>) -> SkinSample {
    let k0 = material.segments[0].start; let k1 = material.segments[0].end;
    let k2 = material.segments[1].start; let k3 = material.segments[1].end;
    let seed = u32(k3.y) * 7919u + 17u;
    let mottling = k3.x;
    // Pigment and blood vary in soft blotches at centimetre scales.
    let m = (value_noise(p * 14.0, seed) - 0.5) * 0.65 + (value_noise(p * 41.0, seed + 1u) - 0.5) * 0.35;
    var mel = max(k0.x * (1.0 + mottling * 0.45 * m) + region.y, 0.0);
    var pheo = k0.y;
    let blood = max(k0.z * (1.0 + mottling * 0.9 * (value_noise(p * 8.0, seed + 2u) - 0.5)) + region.x, 0.0);
    // Freckles: small irregular spots of varied strength, clustered by a low field.
    let cluster = smoothstep(0.3, 0.8, value_noise(p * 5.0, seed + 5u) * 0.7 + value_noise(p * 17.0, seed + 6u) * 0.3);
    let fc = skin_cell(p * 300.0 + warp_small(p, seed), seed + 3u);
    let edge = 0.12 + 0.12 * fract(fc.y * 53.0);
    let spot = (1.0 - smoothstep(edge * 0.3, edge, fc.x)) * step(1.0 - k2.z * cluster, fc.y)
        * (0.3 + 0.7 * fract(fc.y * 37.0)) * skin_fade(footprint, 300.0);
    mel += spot * 0.22 * k2.z; pheo += spot * 0.7 * k2.z;
    // Veins: broad, soft bluish bands that only read through thin, fair skin.
    let warp = vec3<f32>(value_noise(p * 2.0, seed + 7u), value_noise(p * 2.0, seed + 8u), value_noise(p * 2.0, seed + 9u)) * 1.6;
    let ridge = 1.0 - abs(2.0 * value_noise(p * 4.0 + warp, seed + 10u) - 1.0);
    let vein = smoothstep(0.8, 0.97, ridge) * k2.w * (1.0 - k0.x) * (1.0 - k0.x);
    let sigma = mel * vec3<f32>(0.95, 1.4, 1.85) + pheo * vec3<f32>(0.04, 0.2, 0.42) + blood * vec3<f32>(0.02, 0.36, 0.3);
    var albedo = vec3<f32>(0.9, 0.82, 0.77) * exp(-sigma);
    albedo = mix(albedo, albedo * vec3<f32>(0.82, 0.9, 1.04), vein * 0.45);
    albedo *= k1.xyz;
    // Relief in metres: pores, orange-peel bumps and the fine cross-hatched
    // creases of the surface; all fade out before they alias.
    let pore_fade = skin_fade(footprint, 1100.0);
    let pore = (1.0 - smoothstep(0.0, 0.22, skin_cell(p * 1100.0, seed + 11u).x)) * pore_fade * k2.x;
    let bump = (value_noise(p * 420.0, seed + 12u) - 0.5) * skin_fade(footprint, 420.0);
    let hatch = pow(1.0 - abs(2.0 * value_noise(p * vec3<f32>(700.0, 1400.0, 700.0), seed + 13u) - 1.0), 8.0)
        * skin_fade(footprint, 1400.0) * k2.y;
    let height = -pore * 0.00006 + bump * 0.00003 * (0.5 + k2.x) - hatch * 0.00004;
    let cavity = (1.0 - 0.18 * pore - 0.1 * hatch) * clamp(region.z, 0.0, 1.0);
    let oil = k1.w * (0.6 + 0.8 * value_noise(p * 12.0, seed + 14u));
    let roughness = clamp(mix(0.58, 0.32, oil) + 0.15 * pore + 0.06 * k2.x * (1.0 - pore_fade), 0.22, 0.9);
    return SkinSample(albedo, height, roughness, cavity);
}
struct ShadedSurface { color: vec3<f32>, normal: vec3<f32>, base: vec3<f32>, sun_visibility:f32, };
// The same material response is used by full meshes, distant tree
// representations and generated grass. One packed texel per local site.
fn rain_site(p:vec2<u32>,kind:u32)->vec4<f32> {
    let i=p.y*32u+p.x;
    let packed=globals.film_cells[i/4u][i%4u];
    var cell=unpack4x8unorm(packed);
    cell.w=f32((packed>>select(24u,28u,kind==5u))&15u)/15.;
    return cell;
}
// Filter shallow rain coverage separately from total column depth. Blending
// a river cell with a dry bank must never manufacture a few mm of puddle.
struct Runoff {
    // Wetness, encoded horizontal velocity and compressed depth for bed lighting.
    field:vec4<f32>,
    pool:f32,
};
fn runoff_site(level:u32,p:vec2<u32>)->Runoff{
    let i=level*1024u+p.y*32u+p.x;
    let bits=globals.runoff_cells[i/4u][i%4u];
    var field=unpack4x8unorm(bits);
    field.x=f32(bits&127u)/127.;
    var pool=0.;
    if (bits&128u)!=0u {
        let mm=3.*field.w/max(0.001,1.-field.w);
        // A thin film wets the receiver. Deeper pools have a free surface.
        pool=smoothstep(1.,4.5,mm)*(1.-smoothstep(18.,36.,mm));
    }
    return Runoff(field,pool);
}
fn blend_runoff(a:Runoff,b:Runoff,t:f32)->Runoff{
    return Runoff(mix(a.field,b.field,t),mix(a.pool,b.pool,t));
}
// Use the transported observer, not the snapped tile centre. Both grids
// cover the entire circular overlap at walking speed. The edge guard also
// handles a player outrunning a weather update.
fn runoff_weight(p:vec2<f32>,spacing:f32,edge:f32)->f32{
    let centre=vec2<f32>(globals.film_x.w,globals.film_z.w)+globals.film_origin.xy;
    let d=(p-centre)/spacing;
    return (1.-smoothstep(36.,121.,dot(d,d)))*smoothstep(0.,1.,edge);
}
fn runoff_at(p:vec2<f32>)->Runoff{
    var pool=0.;
    var sum=vec4<f32>(0.);
    var left=1.;
    for(var l=0u;l<5u;l++){
        let tile=globals.runoff_levels[l];
        let uv=(p-tile.xy)/tile.z-0.5;
        let edge=15.5-max(abs(uv.x-15.5),abs(uv.y-15.5));
        if edge<=0. {continue;}
        let w=left*runoff_weight(p,tile.z,edge);
        if w<=0. {continue;}
        let i=vec2<u32>(floor(uv));
        let t=fract(uv);
        let a=blend_runoff(runoff_site(l,i),runoff_site(l,i+vec2<u32>(1,0)),t.x);
        let b=blend_runoff(runoff_site(l,i+vec2<u32>(0,1)),runoff_site(l,i+vec2<u32>(1,1)),t.x);
        let value=blend_runoff(a,b,t.y);
        sum+=w*value.field;
        pool+=w*value.pool;
        left-=w;
        if left<=0. {break;}
    }
    return Runoff(sum+left*vec4<f32>(0.,128./255.,128./255.,0.),pool);
}
fn rain_field(coord:vec2<f32>,dry:vec4<f32>,kind:u32)->vec4<f32> {
    let uv=coord/globals.film_water.x-0.5;
    let edge=15.5-max(abs(uv.x-15.5),abs(uv.y-15.5));
    if edge<=0.0 {return dry;}
    let i=vec2<u32>(floor(uv));
    let t=fract(uv);
    let a=mix(rain_site(i,kind),rain_site(i+vec2<u32>(1,0),kind),t.x);
    let b=mix(rain_site(i+vec2<u32>(0,1),kind),rain_site(i+vec2<u32>(1,1),kind),t.x);
    return mix(dry,mix(a,b,t.y),smoothstep(0.0,3.0,edge));
}
// Interpolate coverage before thresholding to hide the simulation grid.
fn snow_site(p:vec2<u32>)->f32 {
    let i=p.y*32u+p.x;
    return unpack4x8unorm(globals.snow_cells[i/16u][(i/4u)%4u])[i%4u];
}
fn snow_cover(kind:u32,world:vec3<f32>,n:vec3<f32>,rest:vec3<f32>,index:u32)->f32 {
    if kind==0u || globals.film_origin.z<=0. { return 0.; }
    let crown=kind==2u || kind==3u;
    let coord=vec2<f32>(dot(globals.film_x.xyz,world)+globals.film_x.w,dot(globals.film_z.xyz,world)+globals.film_z.w);
    let uv=coord/globals.film_water.x-0.5;
    let edge=15.5-max(abs(uv.x-15.5),abs(uv.y-15.5));
    var load=select(globals.film_origin.z,globals.film_origin.w,crown);
    if !crown && globals.snow_color.w>0. && edge>0. {
        let i=vec2<u32>(floor(uv));
        let t=fract(uv);
        let a=mix(snow_site(i),snow_site(i+vec2<u32>(1,0)),t.x);
        let b=mix(snow_site(i+vec2<u32>(0,1)),snow_site(i+vec2<u32>(1,1)),t.x);
        load=mix(load,mix(a,b,t.y),smoothstep(0.,3.,edge));
    }
    if load<=0. {return 0.;}
    // No lattice noise for full cover. Follow the undeformed branch
    // through wind motion and anchor ground variation to metre coordinates.
    var amount=1.;
    if load<0.999 {
        let q=select(coord+globals.film_origin.xy,rest.xz+rest.y*vec2<f32>(0.37,0.68),crown);
        let grain=meadow_wave_noise(q*1.8);
        amount=smoothstep(0.,0.82,load*(1.48-0.66*grain));
    }
    let up=dot(n,ambient_up());
    var support=smoothstep(0.24,0.87,up);
    if kind==3u {
        support=0.81*smoothstep(0.03,0.72,up);
    } else if kind==4u {
        support=0.48+0.51*smoothstep(0.03,0.72,abs(up));
    }
    if kind==2u {
        // A raised cap is visible in profile. Keep the trunk and the
        // underside clean even when the bark has a strong bump texture.
        let lip=smoothstep(0.,0.008,globals.crown.w);
        support=mix(support,smoothstep(0.025,0.36,up),lip);
        support*=mix(0.90,1.,foliage_light(rest,index));
    } else if kind==3u {support*=mix(0.40,1.,foliage_light(rest,index));}
    return support*amount;
}
fn rain_rings(p:vec2<f32>,clock:f32)->vec2<f32>{
    let tile=vec2<f32>(0.86*p.x+0.51*p.y,0.86*p.y-0.51*p.x)*2.1
        +0.46*vec2<f32>(meadow_wave_noise(p*0.87),meadow_wave_noise(p*1.13+7.));
    let cell=floor(tile);
    let key=meadow_hash(bitcast<u32>(i32(cell.x))^meadow_hash(bitcast<u32>(i32(cell.y))));
    let cycle=clock*1.65+f32(key&65535u)/65536.;
    let seed=meadow_hash(key+u32(floor(cycle)));
    let offset=vec2<f32>(f32(seed&255u),f32((seed>>8u)&255u))/255.;
    let r=fract(tile)-0.32-offset*0.36;
    let d=length(r);
    let age=fract(cycle);
    let wave=(d-age*0.31)*55.;
    let radial=r/max(0.01,d)*sin(wave)*exp(-0.17*wave*wave)*(1.-age)*(1.-smoothstep(0.25,0.32,d));
    return vec2<f32>(0.86*radial.x-0.51*radial.y,0.51*radial.x+0.86*radial.y);
}
// Adapted from dxu/wobble-fx pond.mjs and waves.js (MIT). Coordinates stay
// in the hydraulic frame across camera rotations and render anchor shifts.
@group(0) @binding(21) var contact_waves:texture_2d<f32>;
fn local_wave(p:vec2<f32>)->vec4<f32>{
    let grid=globals.wave_map;
    if grid.w==0. {return vec4<f32>(0.);}
    let q=(p-grid.xy)/grid.z;
    if any(q<vec2<f32>(0.)) || any(q>=vec2<f32>(grid.w-1.)) {return vec4<f32>(0.);}
    let uv=(q+0.5)/vec2<f32>(textureDimensions(contact_waves));
    return textureSampleLevel(contact_waves,contact_filter,uv,0.);
}
fn local_slope(p:vec2<f32>)->vec2<f32>{return local_wave(p).yz;}
// Extend the pond's sinusoidal displacement over open water. A few long
// intersecting fronts produce a diamond lattice, even with warped phase.
// Sample a log-spaced spectrum in golden-angle order. The direction of each
// component stays fixed in the basin as the wind changes its energy.
// Four modes per call, with constant indices so the backend can fold the
// wave vectors, dispersion and phase offsets. One height and analytic slope
// for both the water vertices and the reflected/refracted rays.
fn pond_band(p:vec2<f32>,t:f32,foot:f32,wind:vec2<f32>,first:f32)->vec3<f32>{
    let i=first+vec4<f32>(0.,1.,2.,3.);
    let angle=2.39996323*i;
    let x=cos(angle);
    let z=sin(angle);
    let phase=fract((i+1.)*(i+1.)*0.41421356)*6.2831853;
    let k=3.1*exp2(i*(3.25/47.));
    // Match the pond's rate near k=9 rad/m. Whole turns per 600 s
    // keep both height and slope continuous across the weather clock wrap.
    let omega=round(sqrt(1.85*k)*95.492966)/95.492966;
    let along=max(vec4<f32>(0.),x*wind.x+z*wind.y);
    let resolved=1.-smoothstep(vec4<f32>(0.65),vec4<f32>(2.65),k*foot);
    let steepness=0.0215*(0.12+0.88*along*along)*resolved;
    let a=(x*p.x+z*p.y)*k+phase-omega*t;
    let slope=steepness*cos(a);
    return vec3<f32>(dot(steepness/k,sin(a)),dot(slope,x),dot(slope,z));
}
fn pond_swells(p:vec2<f32>,t:f32,foot:f32)->vec3<f32>{
    let air=globals.wave_light.xy;
    let wind=air/max(2.,length(air));
    var waves=vec3<f32>(0.);
    waves+=pond_band(p,t,foot,wind,0.);
    waves+=pond_band(p,t,foot,wind,4.);
    waves+=pond_band(p,t,foot,wind,8.);
    waves+=pond_band(p,t,foot,wind,12.);
    waves+=pond_band(p,t,foot,wind,16.);
    waves+=pond_band(p,t,foot,wind,20.);
    waves+=pond_band(p,t,foot,wind,24.);
    waves+=pond_band(p,t,foot,wind,28.);
    waves+=pond_band(p,t,foot,wind,32.);
    waves+=pond_band(p,t,foot,wind,36.);
    waves+=pond_band(p,t,foot,wind,40.);
    waves+=pond_band(p,t,foot,wind,44.);
    return waves;
}
// Advect short-lived packets of surface relief rather than translating a
// fixed patch forever. A shared birth seed keeps the two samples continuous
// at each handoff. The fourth kernel component is the height whose gradient
// is stored in xy. Use the same field for geometry and specular response.
fn mixing_roll(p:vec2<f32>,flow:vec2<f32>,amount:f32,depth:f32)->vec3<f32>{
    if amount<=0.001 || depth<=0.001 {return vec3<f32>(0.);}
    let clock=globals.film_water.y*1.5;
    let birth=u32(floor(clock));
    let f=fract(clock);
    let shift=flow*(0.55*min(1.,4./max(0.001,length(flow))));
    let scale=0.84;
    let a=water_noise((p-shift*f)*scale,5101u+birth%900u);
    let b=water_noise((p+shift*(1.-f))*scale,5101u+(birth+1u)%900u);
    let w=smoothstep(0.,1.,f);
    let packet=mix(a,b,w)*inverseSqrt(1.-2.*w*(1.-w));
    let lift=min(0.28,depth*0.65)*amount;
    return lift*vec3<f32>(packet.w,scale*packet.xy);
}
// Millimetres relative to the resting plane, and hydraulic coverage.
// Match the bilinear sample and gradient used by the buoyancy queries.
fn shore_cell(i:u32)->vec2<f32>{
    let bits=globals.shore_cells[i/4u][i%4u];
    return vec2<f32>((f32(bits&65535u)-32768.)*0.001,f32(bits>>16u)/65535.);
}
fn shore_surface(xz:vec2<f32>)->vec4<f32>{
    let q=(xz-globals.shore.xy)/globals.shore.z;
    if any(q<vec2<f32>(0.)) || any(q>=vec2<f32>(63.)) { return vec4<f32>(0.); }
    let i=u32(q.y)*64u+u32(q.x);
    let a=shore_cell(i);
    let b=shore_cell(i+1u);
    let c=shore_cell(i+64u);
    let d=shore_cell(i+65u);
    let f=fract(q);
    let lo=mix(a,b,f.x);
    let hi=mix(c,d,f.x);
    let state=mix(lo,hi,f.y);
    let slope=vec2<f32>(mix(b.x-a.x,d.x-c.x,f.y),hi.x-lo.x)/globals.shore.z;
    return vec4<f32>(state,slope);
}
@vertex fn vs_water(@location(0) position: vec3<f32>, @location(1) normal:vec3<f32>,
                    @location(2) color:vec3<f32>, @location(3) rest:vec3<f32>,
                    @location(4) material:u32, @location(5) weights:vec3<f32>)->VertexOut{
    var out:VertexOut;
    var world=position;
    var water_rest=rest;
    var column=weights;
    let still_optics=weights.z>1.5 && rest.y<0.;
    let current=select(color,vec3<f32>(0.),still_optics);
    let lake_id=material&0x00ffffffu;
    let rim=weights.z>1.5 && lake_id!=0u;
    if rim && lake_id==u32(globals.basin.x) {
        let near_bank=1.-smoothstep(0.,globals.basin.y,weights.y);
        let skew=0.16+0.18*near_bank;
        var rise=0.;
        var slope=vec2<f32>(0.);
        for(var i=0u;i<8u;i++){
            let band=globals.swell[i];
            let phase=dot(position.xz,band.xy)+band.z+0.48*near_bank;
            let s=sin(phase);
            rise+=band.w*(s+skew*(s*s-0.5));
            slope+=band.xy*(band.w*cos(phase)*(1.+2.*skew*s));
        }
        let scale=(f32(material>>24u)/255.)*(1.-0.14*near_bank);
        let r=rise/globals.basin.z;
        let cap=inverseSqrt(1.+near_bank*r*r);
        let lift=rise*scale*cap;
        world+=ambient_up()*lift;
        water_rest+=vec3<f32>(slope.x,0.,slope.y)*(scale*cap*cap*cap);
        column.y+=lift;
        // Only a steep crest in the shallows can entrain air. Leave the
        // retreating sheet transparent and avoid a permanent white outline.
        let breaker=near_bank*smoothstep(0.14,0.46,r)*smoothstep(0.09,0.32,length(slope));
        column.z+=0.38*breaker;
        column.x+=0.16*breaker;
    }
    let hull_shore=rim && globals.basin.w>0.;
    if weights.z>0.5 && (weights.y>0. || hull_shore) {
        let p=vec2<f32>(dot(globals.film_x.xyz,position)+globals.film_x.w,
                        dot(globals.film_z.xyz,position)+globals.film_z.w)+globals.film_origin.xy;
        let wake=local_wave(p);
        let lake=select(0.,1.-smoothstep(0.03,0.55,length(current)),weights.z>1.5);
        var lift=select(wake.x,0.,hull_shore);
        if hull_shore {
            column.y+=wake.x;
            world+=ambient_up()*wake.x;
        }
        if lake>0. && globals.wave_light.z>0. {
            lift+=lake*globals.wave_light.z*pond_swells(p,globals.film_water.y,0.).x;
        }
        let flow=select(rest.xz,vec2<f32>(dot(current,globals.film_x.xyz),dot(current,globals.film_z.xyz)),weights.z>1.5);
        lift+=mixing_roll(p,flow,rest.y*globals.water_lens.w,weights.y).x;
        world+=ambient_up()*lift*smoothstep(0.,0.12,weights.y);
    } else if weights.z==0. && weights.y>0. {
        world.y+=mixing_roll(position.xz,rest.xz,rest.y,weights.y).x;
    }
    if rim && lake_id==u32(globals.shore.w) {
        let shore=shore_surface(position.xz);
        let w=shore.y;
        let change=w*(shore.x-(column.y-weights.y));
        world+=ambient_up()*change;
        column.y+=change;
        let slope=mix(water_rest.xz-rest.xz,shore.zw,w);
        water_rest=vec3<f32>(rest.x+slope.x,water_rest.y,rest.z+slope.y);
        // A steep shallow front can break against the bed. Do not carry
        // offshore whitecaps across the dry beach or through a backwash.
        let front=smoothstep(0.18,0.62,length(shore.zw))*smoothstep(0.03,0.23,shore.x)
            *smoothstep(0.01,0.18,column.y);
        column.z=mix(column.z,weights.z+0.42*front,w);
        column.x=mix(column.x,weights.x+0.19*front,w);
    }
    out.world=world;
    out.clip=globals.view_projection*vec4<f32>(world,1.);
    out.normal=normal;
    out.color=color;
    out.rest=water_rest;
    out.material=material;
    out.material_projection_weights=column;
    return out;
}
// Compact radial height kernels at the corners of an equilateral
// triangle. At its opposite edge the kernel and its derivatives vanish.
// Return slope, Laplacian and height for optics and surface displacement.
fn water_kernel(p:vec2<f32>,cell:vec2<i32>,seed:u32)->vec4<f32>{
    let r2=dot(p,p);
    let u=max(0.,0.75-r2);
    let h=2.*meadow_corner(vec2<i32>(cell.x&63,cell.y),seed)-1.;
    return h*u*u*vec4<f32>(-8.*u*p,48.*r2-16.*u,u*u);
}
fn water_noise(q:vec2<f32>,seed:u32)->vec4<f32>{
    let v=vec2<f32>(q.x-q.y*0.57735027,q.y*1.15470054);
    let cell=vec2<i32>(floor(v));
    let f=fract(v);
    let p=vec2<f32>(f.x+0.5*f.y,0.8660254*f.y);
    let b=vec2<f32>(0.5,0.8660254);
    var c=water_kernel(p-b,cell+vec2<i32>(0,1),seed)
         +water_kernel(p-vec2<f32>(1.,0.),cell+vec2<i32>(1,0),seed);
    if f.x+f.y<1. {return c+water_kernel(p,cell,seed);}
    return c+water_kernel(p-b-vec2<f32>(1.,0.),cell+vec2<i32>(1,1),seed);
}
// A fixed basis for each scale prevents the lake from turning with a gust.
// Whole periods along the first axis keep advection continuous at 600 s.
fn water_band(p:vec2<f32>,w:vec2<f32>,axis:vec2<f32>,scale:f32,cycles:f32,seed:u32,foot:f32)->vec3<f32>{
    let along=dot(w,axis);
    let strength=(1.-smoothstep(0.18,0.72,foot*scale))*along*along;
    if strength<0.0001 {return vec3<f32>(0.);}
    let cross_axis=vec2<f32>(-axis.y,axis.x);
    let q=vec2<f32>(dot(p,axis),dot(p,cross_axis))*scale
        -vec2<f32>(sign(along)*cycles*(64./600.)*globals.film_water.y,0.);
    let s=water_noise(q,seed);
    return strength*vec3<f32>(axis*s.x+cross_axis*s.y,s.z*scale);
}
fn current_ripples(p:vec2<f32>,flow:vec2<f32>,detail:f32)->vec2<f32>{
    let q=p+vec2<f32>(0.051,-0.044)*detail;
    // Cross-fade two short advected samples. Spatially varying currents
    // would stretch one continuously translated field without bound.
    let phase=fract(globals.film_water.y);
    let other=fract(phase+0.5);
    let a=mix(water_noise((q-flow*(phase-0.5))*2.7,7003u).xy,
              water_noise((q-flow*(other-0.5))*2.7,7003u).xy,
              smoothstep(0.,0.5,abs(phase-0.5)));
    return a*length(flow)+flow*dot(a,flow)/max(0.001,length(flow));
}
fn wind_waves(p:vec2<f32>,world:vec3<f32>,foot:f32)->vec3<f32>{
    if globals.wave_light.z==0. {return vec3<f32>(0.);}
    let air=plant_air_at(plant_place(world).xz);
    let pressure=length(air.now);
    let speed=sqrt(pressure/max(0.05,1.-pressure/1200.));
    let v=mix(globals.wave_light.xy,air.now*(speed/max(pressure,0.0001)),air.inside);
    let w=v/max(2.,length(v));
    let bands=0.046*water_band(p,w,vec2<f32>(0.982,0.189),0.51,6.,193u,foot)
             +0.049*water_band(p,w,vec2<f32>(-0.326,0.945),0.82,8.,751u,foot)
             +0.051*water_band(p,w,vec2<f32>(0.794,0.608),1.73,13.,101u,foot)
             +0.045*water_band(p,w,vec2<f32>(0.564,-0.826),3.82,18.,391u,foot)
             +0.033*water_band(p,w,vec2<f32>(0.978,-0.209),8.17,26.,911u,foot)
             +0.031*water_band(p,w,vec2<f32>(0.134,0.991),12.41,33.,523u,foot);
    return bands*(min(1.,length(v)/8.)*globals.wave_light.z);
}
fn bed_focus(world:vec3<f32>,p:vec2<f32>,depth:f32,light:vec3<f32>)->f32{
    let distance_m=length(globals.view_position.xyz-world);
    if depth<0.025 || distance_m>36. || globals.wave_light.w==0. {return 0.;}
    let sun=vec2<f32>(dot(light,globals.film_x.xyz),dot(light,globals.film_z.xyz));
    let incident=sun*0.75;
    let q=p+incident*depth/sqrt(max(0.1,1.-dot(incident,incident)));
    let waves=wind_waves(q,world,0.001*distance_m);
    let a=q+depth*0.25*waves.xy;
    var curvature=waves.z;
    if globals.wave_map.w>0. {
        let h=globals.wave_map.z;
        let v=local_slope(a);
        curvature+=((local_slope(a+vec2<f32>(h,0.)).x-v.x)
                   +(local_slope(a+vec2<f32>(0.,h)).y-v.y))/h;
    }
    let focus=1./max(0.28,1.-0.32*depth*curvature)-1.;
    return focus*globals.wave_light.w*exp(-0.85*depth)*smoothstep(0.025,0.12,depth)
        *(1.-smoothstep(15.,36.,distance_m));
}

struct RainFilm {
    dark:f32, weight:f32, roughness:f32, reflection:vec3<f32>, normal:vec3<f32>, water_depth:f32,
};
fn rain_film(kind:u32,world:vec3<f32>,n:vec3<f32>,rest:vec3<f32>,index:u32,face:vec3<f32>)->RainFilm {
    let dry=RainFilm(1.,0.,1.,vec3<f32>(0.),n,0.);
    var water_depth=0.;
    if kind==0u || globals.film_water.w==0. {return dry;}
    let k=globals.film_profiles[kind-1u];
    let uv=vec2<f32>(dot(globals.film_x.xyz,world)+globals.film_x.w,dot(globals.film_z.xyz,world)+globals.film_z.w);
    let p=uv+globals.film_origin.xy;
    let up=ambient_up();
    let exposed=abs(dot(n,up));
    var wet=k.x;
    var pool=0.;
    var local_n=n;
    if kind!=3u {
        let sample=rain_field(uv,vec4<f32>(globals.film_profiles[0].x,globals.film_profiles[3].x,0.,wet),kind);
        if kind==1u {
            wet=sample.x;
            var sheet=sample.z;
            var flow=vec2<f32>(0.);
            if globals.runoff_levels[0].w>0. {
                let region=runoff_at(p);
                water_depth=0.003*region.field.w/max(0.001,1.-region.field.w);
                flow=(region.field.yz*255.-128.)/31.;
                wet=max(wet,region.field.x);
                sheet=region.pool;
            }
            if sheet>0.01 {
                // Use the actual supporting triangle, independent of the
                // normal map. Fade the mirror from 1.5 to 4 degrees of tilt.
                let level=abs(dot(face,up))*inverseSqrt(max(dot(face,face),1e-30));
                let flat=smoothstep(0.997564,0.999657,level);
                let detail=meadow_wave_noise(p*1.27)+0.48*meadow_wave_noise(p*4.1)+0.15*meadow_wave_noise(p*11.);
                pool=flat*smoothstep(0.04,0.5,sheet)*smoothstep(0.65,0.86,sqrt(sheet)*1.08+0.47-detail*0.79);
                var wave=rain_rings(p,globals.film_water.y)*globals.film_water.z*wet;
                let speed=length(flow);
                if speed>0.03 {
                    wave+=current_ripples(p,flow,detail*5.)*min(0.55/speed,0.4);
                }
                if water_depth>0.001 && water_depth<0.04 && globals.wave_map.w>0. {
                    wave-=local_slope(p)*2.5*(1.-smoothstep(0.018,0.04,water_depth));
                }
                let delta=wave.x*globals.film_x.xyz+wave.y*globals.film_z.xyz;
                local_n=normalize(mix(n,up+delta*0.34,0.95*pool));
            }
        } else if kind==4u {wet=sample.y;}
        else {wet=sample.w;}
    }
    if kind==2u || kind==3u {
        // The outer crown catches more water than the inner branches.
        wet*=mix(0.52,1.,foliage_light(rest,index));
    }
    wet*=mix(0.64,1.,exposed);
    let strength=max(wet,pool);
    if strength<=0. {return dry;}
    let eye=normalize(globals.view_position.xyz-world);
    let grazing=1.-clamp(abs(dot(local_n,eye)),0.,1.);
    let fresnel=grazing*grazing*grazing*grazing*grazing;
    let ray=reflect(-eye,local_n);
    let sky=select(globals.atmosphere.xyz,globals.weather_sky.xyz,globals.weather_sky.w>0.);
    let reflected=mix(globals.atmosphere.xyz,sky,smoothstep(0.,0.8,dot(ray,up)));
    // Shallow water over rough soil scatters some of the sky tint.
    let luminance=dot(reflected,vec3<f32>(0.2126,0.7152,0.0722));
    let gloss=mix(k.w*wet*(0.085+0.48*fresnel),0.055+0.50*fresnel,pool);
    var light=mix(reflected,vec3<f32>(luminance),0.64*pool)*gloss*smoothstep(-0.15,0.45,dot(ray,up));
    if kind==3u || kind==4u {
        // A clear coat reflects the incident sky, independently of the
        // pigment below. Broaden the sky opening for rougher blades.
        let opening=smoothstep(-0.32-k.z*0.45,0.50,dot(ray,up));
        let sky_radiance=select(atmosphere_color(ray),globals.atmosphere_sky.xyz,globals.atmosphere_sky.w>0.);
        let sky_luma=dot(sky_radiance,vec3<f32>(0.2126,0.7152,0.0722));
        // Broad sky highlights survive an overcast sun. At a glancing angle
        // the rim reflects the bright horizon even on a near-vertical blade.
        let rim=grazing*grazing;
        let coat=wet*k.w*(0.075+0.36*rim+0.48*fresnel)*(1.-0.55*k.z);
        let incident=mix(sky_radiance,vec3<f32>(sky_luma),0.5);
        light=incident*coat*max(opening,0.40*rim);
    }
    let bed=smoothstep(0.018,0.045,water_depth);
    return RainFilm(mix(1.-wet*k.y,0.28,pool),strength,mix(k.z,0.19,pool),light*(1.-bed),local_n,water_depth);
}

fn shade_surface(in: VertexOut, front: bool) -> ShadedSurface {
    return shade_surface_with_map(in,front,-1.,false,false);
}
// The surface field uses the default material at slot zero. Plant images
// use the same material with optional transmission. Specialize those two
// entry points without fetching the full detail, hair and skin tables.
// Sheets also use the same filtered sun lookup for lighting and transmission.
@group(0) @binding(22) var boot_prints:texture_2d_array<f32>;
struct SnowHit {
    relief:vec4<f32>,
    uv:vec2<f32>,
    layer:i32,
}
fn snow_print(p:vec2<f32>)->SnowHit{
    for(var i=23; i>=0; i--){
        let mark=globals.snow_tracks[i];
        if mark.w<=0. {continue;}
        let uv=(p-mark.xy)*mark.z+0.5;
        if all(uv>vec2<f32>(0.)) && all(uv<vec2<f32>(1.)) {
            let relief=textureSampleLevel(boot_prints,contact_filter,uv,i,0.);
            if abs(relief.x)>0.00001 {return SnowHit(relief*mark.w,uv,i);}
        }
    }
    return SnowHit();
}
// light.mjs. Measure the snow between the sample and the sun until
// the ray leaves the impression. A gap of air breaks the scattering path.
fn snow_transmission(hit:SnowHit,sun:vec3<f32>,past:f32)->vec4<f32>{
    let mark=globals.snow_tracks[hit.layer];
    let cell=1./(mark.z*f32(textureDimensions(boot_prints).x));
    let planar=vec2<f32>(dot(globals.film_x.xyz,sun),dot(globals.film_z.xyz,sun));
    let reach=max(0.0001,length(planar));
    let toward=planar/reach;
    let climb=dot(sun,ambient_up())/reach;
    var t=cell*1.2;
    var open=1.;
    var path=0.;
    var last=0.;
    var last_at=0.;
    var squarely=1.;
    var outside=false;
    for(var i=0;i<44;i++){
        let stride=max(cell*0.8,t*0.115);
        let uv=hit.uv+toward*t*mark.z;
        if any(abs(uv-0.5)>vec2<f32>(0.5)) {break;}
        let h=textureSampleLevel(boot_prints,contact_filter,uv,hit.layer,0.).x*mark.w;
        let over=h-(hit.relief.x+t*climb);
        open=min(open,1.-smoothstep(-t*0.005-0.001,t*0.005+0.002,over));
        if over < -0.001 && !outside {
            let falls=(last-over)/(t-last_at);
            squarely=falls/sqrt(1.+falls*falls);
            outside=true;
        }
        last=over;
        last_at=t;
        path+=stride*smoothstep(0.,0.006,over)*select(1.,40.,outside);
        if path>0.6 || t*climb+hit.relief.x>0.085 {break;}
        t+=stride;
    }
    let thickness=(path+0.0028)/clamp(squarely*past,0.004,1.)-0.0028;
    let through=0.0056/(thickness+0.0028)*exp(-thickness*vec3<f32>(9.,4.,0.))*smoothstep(0.,0.010,thickness);
    return vec4<f32>(through,open);
}
// dxu/wobble-fx sparkle.mjs. Evaluate the five crystal facets at a
// world-locked site in the material pass, behind the scene depth test.
fn crystal_flash(p:vec2<f32>,n:vec3<f32>,sun:vec3<f32>,eye:vec3<f32>,fp:f32,level:f32)->vec3<f32>{
    let d=max(0.01,length(eye));

    let size=0.0024*exp2(level);
    let cell=vec2<i32>(floor(p/size));
    let seed=bitcast<u32>(i32(level)*7919);
    let spot=vec2<f32>(meadow_corner(cell,seed+1u),meadow_corner(cell,seed+2u));
    let radius=clamp(fp/size,0.025,0.42);
    let offset=length(fract(p/size)-spot);
    if offset>=radius {return vec3<f32>(0.);}
    let aim=normalize(sun+eye/d);
    var lined=0.;
    for(var i=0u;i<5u;i++){
        let around=6.2831853*meadow_corner(cell,seed+3u+i*2u);
        let upward=2.*meadow_corner(cell,seed+4u+i*2u)-1.;
        let side=sqrt(max(0.,1.-upward*upward))*vec2<f32>(cos(around),sin(around));
        let face=normalize(1.35*n+globals.film_x.xyz*side.x+globals.film_z.xyz*side.y+ambient_up()*upward);
        lined=max(lined,dot(face,aim));
    }
    let flash=smoothstep(0.990,1.,lined);
    let luck=meadow_corner(cell,seed+13u);
    let strength=(0.030+0.10*luck+0.9*pow(luck,6.)+5.*pow(luck,18.))*clamp(3.2/d,0.25,1.);
    var tint=vec3<f32>(0.215,0.275,0.36);
    if meadow_corner(cell,seed+14u)<0.28 {
        let hue=fract(meadow_corner(cell,seed+15u)+(1.-lined)*100.);
        let prism=clamp(1.5-abs(4.*hue-vec3<f32>(1.,2.,3.)),vec3<f32>(0.),vec3<f32>(1.));
        tint*=mix(vec3<f32>(1.),2.1*prism,0.62);
    }
    return tint*95.*strength*flash*(1.-smoothstep(0.,radius,offset));
}

fn shade_surface_with_map(in: VertexOut, front: bool, sun_map: f32, plain_diffuse: bool, blade:bool) -> ShadedSurface {
    var material:SurfaceMaterial;
    if plain_diffuse {
        material.response.x=materials.items[in.material].response.x;
        material.low.w=1.;
    } else {
        material=materials.items[in.material];
    }
    let px = dpdx(in.world);
    let py = dpdy(in.world);
    let geometric_normal = normalize(in.normal)*select(-1.0,1.0,front);
    // Specular antialiasing: where the normal turns within a pixel (needles,
    // blades, twigs smaller than a pixel) widen the highlight to what the
    // pixel averages, instead of a single bright texel that sparkles.
    let normal_dx=dpdx(geometric_normal);let normal_dy=dpdy(geometric_normal);
    let normal_variance=0.25*(dot(normal_dx,normal_dx)+dot(normal_dy,normal_dy));
    let alpha_rough=material.low.w*material.low.w;
    material.low.w=sqrt(sqrt(alpha_rough*alpha_rough+min(2.0*normal_variance,0.18)));
    let air = air_transmission(in.world,in.material);
    if air < AIR_SURFACE && material.surface.w <= 0.5 {
        return ShadedSurface(air_only(in.world), geometric_normal, vec3<f32>(0.0),0.);
    }
    let detailed = !plain_diffuse && !uniform_material && air >= AIR_DETAIL;
    var recipe_color=vec3<f32>(1.0);var recipe_height=0.0;var recipe_shadow=1.0;var recipe_ao=1.0;
    var overlay_weight=0.0;var overlay_height=0.0;
    var pixel_gradient=vec2<f32>(0.0);var pixel_normals=false;
    let rest_dx=dpdx(in.rest);let rest_dy=dpdy(in.rest);
    if detailed && material.procedural.x>0u {
        let info=material.procedural;let domain=procedural_data.items[info.y];
        let uv=recipe_uv(in.rest,domain);let dx=recipe_delta(in.rest,rest_dx,domain);let dy=recipe_delta(in.rest,rest_dy,domain);
        let r1=cross(py,geometric_normal);let r2=cross(geometric_normal,px);let determinant=dot(px,r1);
        var du=vec3<f32>(0.0);var dv=vec3<f32>(0.0);
        if abs(determinant)>1e-12 {du=(dx.x*r1+dy.x*r2)/determinant;dv=(dx.y*r1+dy.y*r2)/determinant;}
        var result:ReliefSample;
        if (info.w&0x80000000u)!=0u {
            let at=info.w&0x7fffffffu;
            let footprint=max(length(dx),length(dy));
            var base=recipe_tile_sample(info,uv,footprint);
            let weights=vec2<f32>(base.response.y,base.emission.x);
            base.emission.x=0.0;
            var sample=base;
            for(var index=0u;index<2u;index++) {
                let weight=weights[index];
                if weight<=0.0 {continue;}
                let image=vec4<u32>(procedural_data.items[at+index*2u]);
                if image.x==0u {continue;}
                let mapping=procedural_data.items[at+index*2u+1u];
                let scale=1.0-2.0*mapping.w;
                let chart=(uv-vec2<f32>(mapping.w))/scale;
                let q=chart*mapping.x+vec2<f32>(mapping.y);
                let fp=footprint*mapping.x/scale;
                var layer=SurfaceSample(vec4<f32>(0.0),vec4<f32>(0.0),vec4<f32>(0.0));
                if procedural_data.items[image.y].w>=1.5 {
                    let packed=vec4<u32>(procedural_data.items[at+4u]);
                    let tile=packed.xy|(packed.zw<<vec2<u32>(16u));
                    let repeats=u32(mapping.x);
                    // Hash world lattice sites while evaluating the UV in tile-local
                    // space. The z step translates both axes of the staggered grid.
                    let origin=vec2<u32>(tile.x*repeats-tile.y*(repeats/2u),tile.y*repeats);
                    layer=recipe_sample_lattice(image,q,fp,origin,true);
                } else {
                    // Legacy layers mix two orientations in periodic patches.
                    let blend=smoothstep(0.36,0.64,periodic_noise(chart,vec2<i32>(31),4471u));
                    for(var i=0u;i<2u;i++) {
                        let weight=select(1.0-blend,blend,i==1u);
                        if weight>0.0 {
                            let rotated=vec2<f32>(-q.y,q.x)+vec2<f32>(0.32,0.71);
                            let texel=recipe_tile_sample(image,select(q,rotated,i==1u),fp);
                            layer.color+=texel.color*weight;
                            layer.response+=texel.response*weight;
                            layer.emission+=texel.emission*weight;
                        }
                    }
                }
                // Retain the original base weight while mixing both layers.
                if overlay_weight==0.0 {
                    sample=sample_mix(base,layer,weight);
                } else {
                    sample.color=sample.color+weight*(layer.color-base.color);
                    sample.response=sample.response+weight*(layer.response-base.response);
                    sample.emission=sample.emission+weight*(layer.emission-base.emission);
                }
                overlay_weight+=weight;
                overlay_height+=(layer.response.y-0.5)*mapping.z*weight;
            }
            result=ReliefSample(sample,1.0,uv);
        } else if prepared_anatomy {
            let sample=prepared_anatomy_sample(info,in,vec2<f32>(0.));result=ReliefSample(sample,1.0,uv);
            if procedural_data.items[info.y+1u].w>0.5 {
                let depth=procedural_data.items[info.y+1u].x;
                pixel_gradient=vec2<f32>(prepared_anatomy_sample(info,in,vec2<f32>(1.,0.)).response.y-sample.response.y,prepared_anatomy_sample(info,in,vec2<f32>(0.,1.)).response.y-sample.response.y)*depth;
                pixel_normals=true;
            }
        } else if anatomical_material && info.w>0u && (info.w&0x40000000u)==0u {
            // The sample and its two pixel neighbours share one call site (see
            // recipe_sample): looped once, or three times for pixel normals.
            let hits=anatomy_hits(info.w,in.rest);let gradient=procedural_data.items[info.y+1u].w>0.5;
            var sample=SurfaceSample(vec4<f32>(0.0),vec4<f32>(0.0),vec4<f32>(0.0));var h=vec3<f32>(0.0);
            for(var k=0u;k<select(1u,3u,gradient);k++) {
                let s=anatomy_sample(info,in.rest+select(select(vec3<f32>(0.0),rest_dx,k==1u),rest_dy,k==2u),rest_dx,rest_dy,hits);
                if k==0u {sample=s;}h[k]=s.response.y;
            }
            result=ReliefSample(sample,1.0,uv);
            let height=procedural_data.items[info.y+1u].x;
            if gradient {pixel_gradient=vec2<f32>(h.y-h.x,h.z-h.x)*height;pixel_normals=true;}
        } else if domain.z>3.5 && domain.z<4.5 {
            var rest_normal=abs(cross(rest_dx,rest_dy));if max(rest_normal.x,max(rest_normal.y,rest_normal.z))<1e-25 {rest_normal=abs(geometric_normal);}let scaled=rest_normal/max(max(rest_normal.x,max(rest_normal.y,rest_normal.z)),1e-30);let powers=scaled*scaled*scaled*scaled;let weights=powers/max(dot(powers,vec3<f32>(1.0)),1e-30);
            let fp=max(length(rest_dx),length(rest_dy))/min(domain.x,domain.y);
            let gradient=procedural_data.items[info.y+1u].w>0.5;
            var sample=SurfaceSample(vec4<f32>(0.0),vec4<f32>(0.0),vec4<f32>(0.0));var h=vec3<f32>(0.0);
            for(var k=0u;k<select(1u,3u,gradient);k++) {
                let s=triplanar_sample(info,in.rest+select(select(vec3<f32>(0.0),rest_dx,k==1u),rest_dy,k==2u),weights,fp);
                if k==0u {sample=s;}h[k]=s.response.y;
            }
            result=ReliefSample(sample,1.0,uv);
            let depth=procedural_data.items[info.y+1u].x;
            if gradient {pixel_gradient=vec2<f32>(h.y-h.x,h.z-h.x)*depth;pixel_normals=true;}
        } else {
            // A single sampling site for planar, fiber, and mesh materials.
            // Avoid an angular singularity on a small branch. Project the
            // surface differential as well as the position, so a receding
            // plane cannot blur a better-oriented projection through its mip.
            let metric=domain.z>4.5;
            let relief=procedural_data.items[info.y+1u];
            let gradient=domain.z<5.5 && info.w==0u && relief.w>0.5 && relief.x>0.0;
            var weights=vec3<f32>(1.,0.,0.);
            if metric {
                let area=abs(cross(rest_dx,rest_dy));
                let largest=max(area.x,max(area.y,area.z));
                if largest>1e-25 {
                    let n=area/largest;
                    var power=n*n*n*n;
                    if domain.z>5.5 {
                        power=mix(power,power*power,in.material_projection_weights.z);
                    }
                    weights=power/dot(power,vec3<f32>(1.));
                }
            }
            result=ReliefSample(SurfaceSample(vec4<f32>(0.),vec4<f32>(0.),vec4<f32>(0.)),0.,uv);
            for(var plane=0u;plane<select(1u,3u,metric);plane++) {
                let w=weights[plane];
                if w==0. {continue;}
                var q=uv;var qx=dx;var qy=dy;var gu=du;var gv=dv;
                if metric {
                    q=mesh_plane(in.rest,plane)/domain.xy;
                    qx=mesh_plane(rest_dx,plane)/domain.xy;
                    qy=mesh_plane(rest_dy,plane)/domain.xy;
                    if abs(determinant)>1e-12 {
                        gu=(qx.x*r1+qy.x*r2)/determinant;
                        gv=(qx.y*r1+qy.y*r2)/determinant;
                    }
                }
                let fp=max(length(qx),length(qy));
                let hit=recipe_relief(info,q,fp,gu,gv,geometric_normal,in.world,max(length(px),length(py)));
                result.sample.color+=w*hit.sample.color;
                result.sample.response+=w*hit.sample.response;
                result.sample.emission+=w*hit.sample.emission;
                result.shadow+=w*hit.shadow;
                if gradient {
                    var h=vec2<f32>(0.);
                    for(var k=0u;k<2u;k++) {h[k]=recipe_sample(info,hit.uv+select(qx,qy,k==1u),fp).response.y;}
                    pixel_gradient+=w*(h-hit.sample.response.y)*relief.x;
                }
            }
            pixel_normals=gradient;
            if domain.z>5.5 {
                // Adapt after tile filtering, retaining metric relief sampling.
                let masks=in.material_projection_weights;
                let h=result.sample.response.y;
                let dirt=clamp(masks.x*(1.25-0.5*h),0.,1.);
                let wear=clamp(masks.y*(0.65+0.7*h),0.,1.);
                let stain=mix(vec3<f32>(1.),vec3<f32>(0.39,0.29,0.20),dirt);
                let tone=result.sample.color.rgb*stain;
                let rough=mix(mix(result.sample.color.w,0.98,dirt),0.28,wear);
                result.sample.color=vec4<f32>(mix(tone,tone*1.18+vec3<f32>(0.135),wear),rough);
                result.sample.response.y=clamp(h+0.24*dirt-0.18*wear,0.,1.);
                result.sample.response.w*=1.-0.55*dirt;
                if (info.w&0x40000000u)!=0u {
                    let at=info.w&0x3fffffffu;
                    let field_kind=procedural_data.items[at+4u].x;
                    if field_kind<0. {
                        result.sample=SurfaceSample(vec4<f32>(vec3<f32>(masks.x),1.),vec4<f32>(0.,0.,1.,1.),vec4<f32>(0.));
                        result.shadow=1.;
                    } else if field_kind>0. {
                        result.sample=field_volume(result.sample,at+4u,in.rest,max(length(rest_dx),length(rest_dy)),masks,in.chart0.xy);
                    }
                    for(var slot=0u;slot<2u && field_kind>=0.;slot++) {
                        let score=in.chart0[slot];
                        if score<=0. {continue;}
                        let image=vec4<u32>(procedural_data.items[at+slot*2u]);
                        let rule=procedural_data.items[at+slot*2u+1u];
                        if image.x==0u || rule.w<=0. || score+0.5*rule.z<=rule.x-rule.y {continue;}
                        let tile=procedural_data.items[image.y].xy;
                        var layer=SurfaceSample(vec4<f32>(0.),vec4<f32>(0.),vec4<f32>(0.));
                        for(var axis=0u;axis<3u;axis++){
                            let w=weights[axis];
                            if w==0. {continue;}
                            let fp=max(length(mesh_plane(rest_dx,axis)/tile),length(mesh_plane(rest_dy,axis)/tile));
                            let texel=recipe_sample(image,mesh_plane(in.rest,axis)/tile,fp);
                            layer.color+=texel.color*w;
                            layer.response+=texel.response*w;
                            layer.emission+=texel.emission*w;
                        }
                        let signal=score+(layer.response.y-0.5)*rule.z;
                        let amount=rule.w*smoothstep(rule.x-rule.y,rule.x+rule.y,signal)*min(1.,score/rule.y);
                        let base_height=result.sample.response.y;
                        result.sample=sample_mix(result.sample,layer,amount);
                        result.sample.response.y=base_height;
                        overlay_height+=amount*layer.response.y*procedural_data.items[image.y+1u].x;
                    }
                }
                pixel_normals=false;
            }
        }
        recipe_color=result.sample.color.xyz;recipe_height=result.sample.response.y*procedural_data.items[info.y+1u].x+overlay_height;
        let relief=procedural_data.items[info.y+1u];
        if relief.y<0.0 {recipe_color*=1.0+relief.y*(1.0-clamp(in.material_projection_weights.x,0.0,1.0));}
        recipe_shadow=result.shadow;recipe_ao=result.sample.response.w;
        material.low.w=result.sample.color.w;material.high.w=result.sample.response.x;material.response.w=0.04;
        material.response.x=result.sample.emission.w;material.emissive=vec4<f32>(result.sample.emission.xyz,0.0);
    }
    let skin_on=(u32(material.attenuation.w)&8u)!=0u;
    var skin=SkinSample(vec3<f32>(0.0),0.0,0.5,1.0);
    if !uniform_material && skin_on {
        let fp=max(length(rest_dx),length(rest_dy));
        skin=skin_sample(in.rest,fp,material,in.color);
        material.low.w=skin.roughness;material.response.w=0.028;material.high.w=0.0;
    }
    let skin_hx=dpdx(skin.height);let skin_hy=dpdy(skin.height);
    // Hair strands (creature groom): rest = (along strand, strand random, side).
    let hair_on=(u32(material.attenuation.w)&16u)!=0u;
    let hair_tx=dpdx(in.rest.x);let hair_ty=dpdy(in.rest.x);let hair_fw=fwidth(in.rest.z);
    if hair_on {material.response.w=0.0;material.high.w=0.0;}
    var recipe_hx=dpdx(recipe_height);var recipe_hy=dpdy(recipe_height);
    if pixel_normals {recipe_hx=pixel_gradient.x;recipe_hy=pixel_gradient.y;}
    var tint = vec3<f32>(1.0);
    var hx = 0.0;
    var hy = 0.0;
    if detailed && !fixed_recipe && !prepared_anatomy {
        let p = in.rest * material.frequency.xyz;
        // Derivatives remain in uniform control flow; neutral materials skip noise.
        let footprint = max(length(dpdx(p)), length(dpdy(p)));
        let secondary_p = in.rest * material.secondary.frequency.xyz;
        let secondary_footprint = max(length(dpdx(secondary_p)), length(dpdy(secondary_p)));
        let detail_q = detail_coordinate(in.rest, material.detail_control.y);
        let detail_footprint = max(length(dpdx(detail_q)), length(dpdy(detail_q)));
        let rest_dx = dpdx(in.rest);
        let rest_dy = dpdy(in.rest);
        let footprint_xy = max(length(rest_dx.xy), length(rest_dy.xy));
        let footprint_zy = max(length(rest_dx.zy), length(rest_dy.zy));
        let footprint_xz = max(length(rest_dx.xz), length(rest_dy.xz));
        var height = 0.0;
        var projected = vec3<f32>(0.0);
        var projection_weights = vec3<f32>(1.0 / 3.0);
        if material.frequency.w > 0.5 {
            let field = pattern_field(p, footprint, material.control, material.response);
            tint = mix(material.low.xyz, material.high.xyz, field);
            height = field * material.control.x;
        }
        if material.secondary.frequency.w > 0.5 {
            let field = pattern_field(secondary_p, secondary_footprint, material.secondary.control, material.secondary.response);
            tint *= mix(material.secondary.low.xyz, material.secondary.high.xyz, field);
            height += field * material.secondary.control.x;
        }
        if material.detail_control.z > 0.0 {
            if material.detail_control.w <= 0.0 {
                // Keep the planar path's arithmetic and authored coordinates intact.
                let detail = surface_detail(detail_q, detail_footprint, in.material)*(1.0-overlay_weight);
                tint *= mix(vec3<f32>(1.0), material.detail_tint.xyz, detail * material.detail_tint.w);
                height += detail * material.detail_control.x;
            } else {
                // Weights order is the material normal axis: X->ZY, Y->XZ, Z->XY.
                projected = vec3<f32>(
                    surface_detail(in.rest.zy, footprint_zy, in.material),
                    surface_detail(in.rest.xz, footprint_xz, in.material),
                    surface_detail(in.rest.xy, footprint_xy, in.material));
                projection_weights = projection_blend(in.material_projection_weights, material.detail_control.w);
                let detail = dot(projection_weights, projected);
                tint *= mix(vec3<f32>(1.0), material.detail_tint.xyz, detail * material.detail_tint.w);
            }
        }
        // Derivatives execute after reconvergence, including mixed material quads.
        let projected_dx = dpdx(projected);
        let projected_dy = dpdy(projected);
        hx = dpdx(height);
        hy = dpdy(height);
        if material.detail_control.w > 0.0 {
            // Frozen-weight screen covectors, not a derivative of the blended tint.
            hx += material.detail_control.x * dot(projection_weights, projected_dx);
            hy += material.detail_control.x * dot(projection_weights, projected_dy);
        }
    }
    let ground_chart = (in.rest.xy - vec2<f32>(material.detail_domain.x)) * material.detail_domain.y;
    let ground_footprint = max(length(dpdx(ground_chart)), length(dpdy(ground_chart)));
    var ground_height = 0.0;
    if (u32(material.attenuation.w) & 32u) != 0u && ground_footprint < 0.003 {
        let bare = 1.0 - overlay_weight;
        let clods = terrain_grain(ground_chart, 256, 0x153c9u) * meadow_fade(1.0 / 256.0, ground_footprint);
        var granules = 0.0;
        var grit = 0.0;
        if ground_footprint < 0.00018 {
            granules = terrain_grain(ground_chart, 4096, 0x317b9u) * meadow_fade(1.0 / 4096.0, ground_footprint);
        }
        if ground_footprint < 0.000023 {
            grit = terrain_grain(ground_chart, 32768, 0x18e53u) * meadow_fade(1.0 / 32768.0, ground_footprint);
        }
        tint *= 1.0 + bare * (0.38 * clods + 0.50 * granules + 0.28 * grit);
        ground_height = bare * (0.013 * granules + 0.0025 * grit);
    }
    hx += dpdx(ground_height);
    hy += dpdy(ground_height);
    // Evaluate relief before lighting. Differentiate outside the branch
    // and limit the slope across object silhouettes and subpixel grains.
    var channel=SurfaceSample(vec4<f32>(0.),vec4<f32>(0.),vec4<f32>(0.));
    if in.material_projection_weights.x < -3.5 && in.chart0.x>0.001 {
        channel=channel_surface(in,max(length(px),length(py)));
        material.low.w=mix(material.low.w,channel.color.w,channel.response.x);
        material.response.w=mix(material.response.w,0.035,channel.response.x);
    }
    // The floor between nearby blades is soil and litter. Keep its relief
    // anchored to the same frame as the roots through planet rebases.
    var loam=vec4<f32>(0.);
    var soil_weight=0.;
    if globals.atmosphere_detail.w>0. && globals.planet_optics.x==0. && in.material>0u && in.material<=u32(globals.planet_space.w) {
        let fp=max(length(px),length(py));
        soil_weight=(1.-smoothstep(0.012,0.065,fp))*(1.-smoothstep(8.,42.,distance(in.world,globals.view_position.xyz)));
        if soil_weight>0. && channel.response.x<1. {
            let rel=in.world-globals.planet_eye_high.xyz;
            let q=vec2<f32>(dot(rel,globals.planet_axis0.xyz),dot(rel,globals.planet_axis2.xyz));
            let salt=bitcast<u32>(globals.grass_far[1].y);
            let r=vec2<f32>(0.6*q.x-0.8*q.y,0.8*q.x+0.6*q.y);
            let humus=meadow_grain(q*3.7,salt);
            let clods=meadow_grain(r*26.+humus,salt^311u)*meadow_fade(0.038,fp);
            let grit=meadow_grain(q*113.+clods,salt^137u)*meadow_fade(0.009,fp);
            let straw=meadow_grain(r*vec2<f32>(12.,172.)+humus*3.,salt^109u);
            let litter=smoothstep(0.23,0.43,straw+0.22*clods)*meadow_fade(0.006,fp);
            let dirt=vec3<f32>(0.094,0.061,0.033)*(1.+0.74*humus+0.91*clods+0.84*grit);
            loam=vec4<f32>(mix(dirt,vec3<f32>(0.24,0.164,0.063),litter),
                (0.006*clods+0.0017*grit+0.001*litter)*soil_weight*(1.-channel.response.x));
        }
    }
    let soil_gradient=vec2<f32>(dpdx(loam.w),dpdy(loam.w));
    if soil_weight>0. {
        let cap=0.42*vec2<f32>(length(px),length(py));
        let bump=clamp(soil_gradient,-cap,cap);
        hx+=bump.x;
        hy+=bump.y;
    }
    let delta_h=vec2<f32>(dpdx(channel.response.y),dpdy(channel.response.y));
    if channel.response.x>0. {
        let limit=0.58*vec2<f32>(length(px),length(py));
        let relief_slope=clamp(delta_h,-limit,limit);
        hx=mix(hx,0.,channel.response.x)+relief_slope.x;
        hy=mix(hy,0.,channel.response.x)+relief_slope.y;
    }
    hx+=recipe_hx;hy+=recipe_hy;
    if skin_on {hx+=skin_hx;hy+=skin_hy;}
    tint*=recipe_color;
    var normal = normalize(in.normal);
    if (material.response.x > 0.0 || material.surface.x >= 1.0 || material.surface.w > 0.5) && !front { normal = -normal; }
    let r1 = cross(py, normal);
    let r2 = cross(normal, px);
    let determinant = dot(px, r1);
    if abs(determinant) > 0.0000000001 {
        normal = normalize(abs(determinant) * normal - sign(determinant) * (hx*r1 + hy*r2));
    }
    var receiver=0u;
    if globals.film_water.x>0. {
        receiver=select(u32(materials.items[in.material].detail_domain.w),4u,blade);
    }
    let snow_normal=select(normal,normalize(in.normal),receiver==2u);
    let snow=snow_cover(receiver,in.world,snow_normal,in.rest,in.material);
    let film=rain_film(receiver,in.world,normal,in.rest,in.material,cross(px,py));
    if film.weight>0. {
        var roughness=max(film.roughness,0.20);
        if receiver==3u || receiver==4u {
            // Retain specular anti-aliasing on thin needles, even when soaked.
            let a=roughness*roughness;
            roughness=sqrt(sqrt(a*a+min(2.*normal_variance,0.18)));
            material.high.w*=1.-film.weight;
        }
        material.low.w=mix(material.low.w,roughness,film.weight);
        material.response.w=mix(material.response.w,0.023,film.weight);
        normal=film.normal;
    }
    var hit_snow=SnowHit();
    var imprint=vec4<f32>(0.);
    var snow_p=vec2<f32>(0.);
    if snow>0. {
        if receiver==1u {
            snow_p=vec2<f32>(dot(globals.film_x.xyz,in.world)+globals.film_x.w,
                            dot(globals.film_z.xyz,in.world)+globals.film_z.w)+globals.film_origin.xy;
            if globals.snow_tracks[0].w>0. && distance(in.world,globals.view_position.xyz)<32. {
                hit_snow=snow_print(snow_p);
                imprint=hit_snow.relief;
            }
        }
        material.low.w=mix(material.low.w,0.88-0.21*imprint.w,snow);
        material.high.w*=1.-snow;
        material.response.x*=1.-snow;
        material.response.w=mix(material.response.w,0.018,snow);
        normal=normalize(mix(normal,normalize(in.normal),snow*0.28));
        normal=normalize(normal-snow*(globals.film_x.xyz*imprint.y+globals.film_z.xyz*imprint.z));
        if receiver==2u {normal=normalize(mix(normal,globals.crown.xyz,0.68*snow));}
    }
    let light = -normalize(globals.light.xyz);
    let diffuse = max(dot(normal, light), 0.0) + material.response.x * max(dot(-normal, light), 0.0);
    var visible: f32;
    if (u32(material.attenuation.w) & 16u) != 0u {
        visible = hair_transmittance(in.world);
    } else if (u32(material.attenuation.w) & 4u) != 0u {
        visible = recipe_shadow;
    } else if plain_diffuse && sun_map>=0. {
        visible = sun_map;
    } else if receiver==1u {
        visible = ground_visibility(in.world,px,py)*recipe_shadow;
        // Trace incoming sunlight back through the water to the entry
        // point. Apply the same visibility to diffuse light and caustics.
        if film.water_depth>0.025 && dot(light,ambient_up())>0. {
            let up=ambient_up();
            let incident=-refract(-light,up,0.7502);
            let entry=in.world+incident*(film.water_depth/max(0.6,dot(incident,up)));
            let submerged=smoothstep(0.025,0.16,film.water_depth);
            visible=mix(visible,water_sun(entry)*recipe_shadow,submerged);
        }
    } else if cull_zero_light_shadow || plain_diffuse {
        // Test the bumped/flipped normal and retain thin-sheet backlighting.
        let needed = dot(normal, light)>0.0 || (material.response.x>0.0 && dot(-normal,light)>0.0);
        visible = selected_visibility(in.world, needed)*recipe_shadow;
    } else if (u32(material.attenuation.w)&8u)!=0u {
        // Skin lights past the terminator; sample the map off the surface so
        // the wrapped band does not pick up self-shadow acne.
        // A wider kernel across the surface gives skin its soft shadow edge.
        let o=in.world+geometric_normal*0.012;
        let t=normalize(cross(geometric_normal,select(vec3<f32>(0.0,1.0,0.0),vec3<f32>(1.0,0.0,0.0),abs(geometric_normal.y)>0.9)));
        let b=cross(geometric_normal,t);
        let r=0.006;
        visible = (visibility(o)*2.0+visibility(o+t*r)+visibility(o-t*r)+visibility(o+b*r)+visibility(o-b*r)
            +visibility(o+(t+b)*r*1.6)+visibility(o-(t+b)*r*1.6)+visibility(o+(t-b)*r*1.6)+visibility(o-(t-b)*r*1.6))/10.0;
    } else { visible = visibility(in.world)*recipe_shadow; }
    var scattered_snow=vec3<f32>(0.);
    if abs(imprint.x)>0.00001 && visible>0. && dot(light,ambient_up())>0. {
        let lit=snow_transmission(hit_snow,light,visible);
        scattered_snow=lit.xyz*snow;
        visible*=mix(1.,lit.w,snow);
    }
    var base = in.color * tint;
    // Skin: red light scatters furthest, so it sees a softer normal and wraps
    // past the terminator; the albedo comes from pigment, not the instance.
    var diffuse_rgb=vec3<f32>(diffuse);
    var hair_tangent=vec3<f32>(0.0,1.0,0.0);
    if hair_on {
        let k0=materials.items[in.material].segments[0].start;let k1=materials.items[in.material].segments[0].end;
        let r=in.rest.y;let t=clamp(in.rest.x,0.0,1.0);let cap=in.rest.x<0.0;
        let mel=clamp(k0.x*(1.0+k0.w*1.2*(fract(r*13.7)-0.5)),0.0,1.0);
        let pheo=clamp(k0.y*(1.0+k0.w*(fract(r*29.3)-0.5)),0.0,1.0);
        // Eumelanin darkens almost neutrally, pheomelanin warms; fitted so
        // 0.5/0.3 reads as mid brown and 1.0 as near black.
        var hair=vec3<f32>(0.86,0.8,0.66)*exp(-(mel*mel*vec3<f32>(5.0,5.6,6.4)+mel*vec3<f32>(0.6,0.9,1.3)+pheo*vec3<f32>(0.1,0.55,1.4)));
        // Fake hairs across the ribbon (one per 80 µm), fading out once a
        // pixel covers several of them.
        let z=in.rest.z+r*17.0;let zf=fract(z);let hz=fract(floor(z)*0.6180339+r*3.1);
        if !cap && hz<k0.z {hair=vec3<f32>(0.75,0.74,0.71);}
        let along=clamp(1.0-2.0*abs(zf-0.5),0.0,1.0);
        let fake=mix(0.82,mix(0.55,1.0,along)*mix(0.85,1.15,hz),1.0-smoothstep(0.35,0.9,hair_fw));
        let lock=mix(0.72,1.25,fract(r*7.73+0.31));
        // Conditions: oil darkens a little, dryness pales the tips, dirt
        // greys, water darkens strongly (light travels further in the fibre).
        let k2=materials.items[in.material].segments[1].start;
        hair=hair*(1.0-0.12*k2.x)*mix(vec3<f32>(1.0),vec3<f32>(1.25,1.2,1.1),k2.y*t*t);
        hair=mix(hair,vec3<f32>(0.2,0.18,0.15)*(0.6+0.6*fract(r*3.3)),k2.z*0.6);
        hair=hair*mix(1.0,0.45,k2.w)*mix(vec3<f32>(1.0),hair/max(max(hair.r,hair.g),0.001),0.3*k2.w);
        base=hair*k1.xyz*select(mix(0.55,1.0,smoothstep(0.0,0.35,t))*(1.0+0.15*t)*fake*lock,0.45,cap);
        let g1=cross(py,geometric_normal);let g2=cross(geometric_normal,px);
        hair_tangent=normalize(g1*hair_tx+g2*hair_ty+geometric_normal*1e-6);
        let tl=dot(hair_tangent,light);
        // Kajiya-Kay: strands light by the angle to their axis, wrapped.
        diffuse_rgb=vec3<f32>(mix(0.3,1.0,sqrt(max(1.0-tl*tl,0.0)))*clamp(dot(normal,light)*0.5+0.6,0.0,1.0));
    }
    if skin_on {
        base=skin.albedo*skin.cavity;
        let s=materials.items[in.material].segments[0].start.w;
        let soft=normalize(mix(normal,geometric_normal,0.65));
        let wrap=s*vec3<f32>(0.6,0.25,0.14);
        let nl=vec3<f32>(dot(soft,light),dot(normalize(mix(normal,geometric_normal,0.3)),light),dot(normal,light));
        diffuse_rgb=clamp((nl+wrap)/((1.0+wrap)*(1.0+wrap)),vec3<f32>(0.0),vec3<f32>(1.0));
    }
    if material.glass.w < 0.0 {
        base = material.glass.xyz * clamp(0.55 + dot(base, vec3<f32>(0.2126, 0.7152, 0.0722)) * 3.0, 0.55, 1.4);
    }
    var soil_exposure=1.;
    if globals.atmosphere_detail.w>0.0 && globals.planet_optics.x==0.0 && in.material>0u && in.material<=u32(globals.planet_space.w) {
        let rel=in.world-globals.planet_eye_high.xyz;
        let p=vec3<f32>(dot(rel,globals.planet_axis0.xyz),dot(rel,globals.planet_axis1.xyz),dot(rel,globals.planet_axis2.xyz));
        let radius=globals.planet_radial.w;
        let altitude=p.y+globals.planet_radial.x+dot(p.xz,p.xz)/(2.0*radius);
        let up=normalize(globals.planet_axis1.xyz+(p.x*globals.planet_axis0.xyz+p.z*globals.planet_axis2.xyz)/radius);
        let slope=smoothstep(globals.planet_axis1.w,globals.planet_axis0.w,abs(dot(normal,up)));
        let region=1.0-smoothstep(globals.planet_radial.z*0.9,globals.planet_radial.z,length(p.xz));
        let height=1.0-smoothstep(globals.planet_radial.y-200.0,globals.planet_radial.y,altitude);
        // Distant meadow coverage uses the same regional mask as the root field.
        // Individual leaves remain geometry near the player; no opaque grass wall.
        var meadow=globals.planet_space.xyz;
        let ground_footprint=max(length(px),length(py));
        if globals.grass_far[0].w>0.0 {
            let n=meadow_patch(p.xz,ground_footprint);let share=globals.grass_far[0].w;
            meadow=mix(meadow,globals.grass_far[0].xyz*0.9,smoothstep(1.0-share-0.12,1.0-share+0.12,n)*0.75);
        }
        if globals.grass_far[3].w>0.0 {
            let crest=meadow_wave(p.xz,ground_footprint)*globals.grass_far[3].w;
            meadow=mix(meadow*(1.0+0.7*crest),vec3<f32>(dot(meadow,vec3<f32>(0.3,0.5,0.2))),crest*0.25);
        }
        // Blade cover: a dense field shades its own soil and reads darker
        // and grainier than lit ground. The ground keeps that look under and
        // past the blades, so the field does not end where they thin out.
        let cover=globals.grass_far[1].z;
        if cover>0.0 {
            // Filter each scale toward zero variation, keeping mean coverage
            // fixed even when the camera looks straight down at the field.
            let pitch=max(globals.grass_far[1].w,0.001);
            let seed=bitcast<u32>(globals.grass_far[1].y);
            let cells=p.xz/pitch;
            let cell_weight=meadow_fade(pitch,ground_footprint);
            let leaf_weight=meadow_fade(pitch*0.25,ground_footprint);
            var variation=0.;
            if cell_weight>0. {
                variation+=0.46*cell_weight*meadow_grain(cells-0.5,seed);
            }
            if leaf_weight>0. {
                let fine=vec2<f32>(0.8*cells.x+0.6*cells.y,0.8*cells.y-0.6*cells.x);
                variation+=0.64*leaf_weight*meadow_grain(fine*4.,seed^0x85ebca6bu);
            }
            meadow*=mix(1.,0.60+variation,cover);
            // Wet turf scatters the highlight. Keep the open water surface intact.
            let turf=slope*region*height*cover*(1.-snow)*(1.-smoothstep(0.01,0.12,film.water_depth));
            soil_exposure=1.-0.92*turf;
            material.low.w=mix(material.low.w,0.82,turf);
        }
        let floor_mix=soil_weight*clamp(0.86-0.46*channel.response.x,0.,1.);
        meadow=mix(meadow,loam.xyz,floor_mix);
        base=mix(base,meadow,slope*region*height);
    }
    if channel.response.x>0. {
        base=mix(base,channel.color.xyz,channel.response.x);
        soil_exposure=mix(soil_exposure,1.,channel.response.x);
    }
    base*=film.dark;
    if snow>0. {
        let cavity=smoothstep(0.,0.082,-imprint.x);
        let shade=vec3<f32>(0.83,0.87,0.91)-vec3<f32>(0.34,0.26,0.17)*cavity;
        base=mix(base,globals.snow_color.xyz*shade,snow);
    }
    let occlusion=world_ambient_visibility(in.world,normalize(in.normal));
    let ambient_visibility=occlusion*outdoor_ambient(in.world,normal,receiver==1u || receiver==4u);
    var color = base * (globals.light.w * ambient_visibility + (1.0 - globals.light.w) * diffuse_rgb * visible);
    if hair_on {
        let view=normalize(globals.view_position.xyz-in.world);let h=normalize(light+view);
        let k2=materials.items[in.material].segments[1].start;
        let rough=clamp(materials.items[in.material].segments[0].end.w*(1.0-0.4*k2.x-0.5*k2.w)+0.35*k2.y+0.2*k2.z,0.08,1.0);
        let shine=(1.0+1.2*k2.x+2.0*k2.w)*(1.0-0.6*k2.y)*(1.0-0.7*k2.z);
        // Three-lobe strand scattering after Karis 2016 (Unreal): R off the
        // cuticle (white, shifted toward the root), TT through the strand
        // (tinted, toward the light from behind), TRT inside and back
        // (tinted, shifted toward the tip). Longitudinal Gaussians in the
        // sum of the light and view angles to the strand; azimuthal fits.
        let tl=clamp(dot(light,hair_tangent),-1.0,1.0);let tv=clamp(dot(view,hair_tangent),-1.0,1.0);
        let lp=light-hair_tangent*tl;let vp=view-hair_tangent*tv;
        let cos_phi=clamp(dot(lp,vp)*inverseSqrt(max(dot(lp,lp)*dot(vp,vp),1e-6)),-1.0,1.0);
        let cos_d=sqrt(max(1.0-0.25*(asin(tl)-asin(tv))*(asin(tl)-asin(tv)),0.05));
        let shift=0.035;let r2=rough*rough;
        let sum_l=tl+tv;
        let b_r=max(r2,0.02);let b_tt=max(0.5*r2,0.01);let b_trt=max(2.0*r2,0.04);
        let m_r=exp(-0.5*(sum_l+2.0*shift)*(sum_l+2.0*shift)/(b_r*b_r))/(2.5066*b_r);
        let m_tt=exp(-0.5*(sum_l-shift)*(sum_l-shift)/(b_tt*b_tt))/(2.5066*b_tt);
        let m_trt=exp(-0.5*(sum_l-4.0*shift)*(sum_l-4.0*shift)/(b_trt*b_trt))/(2.5066*b_trt);
        let fres=0.0465+(1.0-0.0465)*pow(1.0-sqrt(clamp(0.5+0.5*dot(light,view),0.0,1.0)),5.0);
        let colour=max(base,vec3<f32>(0.001));
        let through=pow(colour,vec3<f32>(0.5/cos_d));
        let n_r=0.25*sqrt(clamp(0.5+0.5*cos_phi,0.0,1.0))*fres;
        let n_tt=exp(-3.65*cos_phi-3.98)*(1.0-fres)*(1.0-fres);
        let n_trt=exp(17.0*cos_phi-16.78)*fres*(1.0-fres)*(1.0-fres);
        // The root shell under the strands has no strand axis: no sheen.
        let strand_lit=select(1.0,0.0,in.rest.x<0.0);
        let spec=(vec3<f32>(m_r*n_r)*8.0+m_tt*n_tt*through*4.0+m_trt*n_trt*through*through*8.0)*shine*strand_lit;
        color+=(1.0-globals.light.w)*visible*spec;
    }
    if material.high.w > 0.0 {
        // F0=1 obtains NoL, GGX factor and Schlick weight from the common kernel.
        let terms = dielectric(normal, light, in.world, material.low.w, 1.0);
        var fd = 0.0;
        if material.response.w > 0.0 {
            fd = material.response.w + (1.0-material.response.w) * terms.z;
        }
        let conductor = clamp(base, vec3<f32>(0.0), vec3<f32>(1.0));
        let fm = conductor + (vec3<f32>(1.0)-conductor) * terms.z;
        let dielectric_direct = base * ((1.0-fd) * terms.x) + vec3<f32>(fd * terms.y);
        let metal_direct = fm * terms.y;
        color = base * globals.light.w * ambient_visibility + (1.0-globals.light.w) * visible
            * mix(dielectric_direct, metal_direct, material.high.w);
    } else if material.response.w > 0.0 {
        let response = dielectric(normal, light, in.world, material.low.w, material.response.w);
        color += (1.0 - globals.light.w) * visible * (vec3<f32>(response.y) - base * response.x);
    }
    if detailed && material.procedural.x>0u {color-=base*globals.light.w*ambient_visibility*(1.0-recipe_ao);}
    let direct_rgb=local_direct(in.world);
    let fill_rgb=local_fill(in.world);
    if biome_active() || any(direct_rgb != vec3<f32>(1.0)) {
        let ambient_color = base * globals.light.w * recipe_ao * ambient_visibility;
        color = ambient_color*fill_rgb + (color-ambient_color) * direct_rgb;
    }
    if globals.environment.x > 0.0 {
        let response=environment_response(base,normal,in.world,material);
        color += globals.environment.x * recipe_ao * (response.diffuse*ambient_visibility*fill_rgb+response.specular);
    }
    if material.surface.w > 0.5 {
        // Thin-sheet glass has reflection, no diffuse lobe or invented ambient.
        let direct = dielectric(normal, light, in.world, material.low.w, material.response.w).y;
        if globals.direct_light.w > 0.5 && !biome_active() {
            // Preserve the old scalar multiplication order for exact white renders.
            color = vec3<f32>((1.0-globals.light.w) * globals.environment.z * visible * direct);
        } else {
            color = ((1.0-globals.light.w) * visible * direct) * direct_rgb;
        }
        if globals.environment.x > 0.0 {
            color += globals.environment.x * environment_light(vec3<f32>(0.0), normal, in.world, material);
        }
    }
    color+=base*direct_rgb*(1.-globals.light.w)*scattered_snow;
    if receiver==1u && snow>0. && visible>0. && film.water_depth<0.002 && diffuse>0. {
        let eye=globals.view_position.xyz-in.world;
        let scale=log2(max(0.01,length(eye))/0.22);
        let lod=floor(scale);
        let fp=max(length(px),length(py));
        let flash=mix(crystal_flash(snow_p,normal,light,eye,fp,lod),
                      crystal_flash(snow_p,normal,light,eye,fp,lod+1.),smoothstep(0.,1.,fract(scale)));
        color+=flash*direct_rgb*visible*diffuse*snow*(1.-globals.light.w)*(1.-imprint.w);
    }
    if receiver==1u && film.water_depth>0.025 && visible>0. && globals.wave_light.w>0. {
        let q=vec2<f32>(dot(globals.film_x.xyz,in.world)+globals.film_x.w,
                        dot(globals.film_z.xyz,in.world)+globals.film_z.w)+globals.film_origin.xy;
        let focus=bed_focus(in.world,q,film.water_depth,light);
        color=max(vec3<f32>(0.),color+base*direct_rgb*
            ((1.-globals.light.w)*visible*max(dot(normal,light),0.)*focus));
    }
    // The sky reflection already carries the incident colour. Applying the
    // diffuse sky tint a second time can turn leaf highlights violet.
    if receiver==3u || receiver==4u {
        let open=clamp(dot(ambient_visibility,vec3<f32>(0.2126,0.7152,0.0722)),0.,1.);
        color+=(1.-snow)*film.reflection*open;
    } else {
        color+=(1.-snow)*film.reflection*ambient_visibility*soil_exposure;
    }
    if any(material.emissive.xyz > vec3<f32>(0.0)) { color += material.emissive.xyz; }
    // World-space metre grid on the floor, generated by the renderer.
    let coord = in.world.xz;
    let grid = abs(fract(coord - 0.5) - 0.5) / max(fwidth(coord), vec2<f32>(0.0001));
    let line = 1.0 - min(min(grid.x, grid.y), 1.0);
    if globals.environment.w < 0.5 && in.world.y < 0.02 && in.world.y > -0.02 && in.normal.y > 0.9 {
        color = mix(color, color + vec3<f32>(0.055, 0.075, 0.08), line * 0.65);
    }
    if biome_active() || globals.atmosphere.w > 0.0 || globals.atmosphere_sky.w > 0.0 {
        if globals.planet_optics.x > 0.0 && in.material>0u && in.material<=u32(globals.planet_space.w) {
            color=planet_terrain_air(color,in.world,in.rest);
        }else if material.surface.w > 0.5 {
            let alpha = 1.0-dot(glass_transmission(base,normal,in.world,material),vec3<f32>(1.0/3.0));
            color = atmosphere_through(color/max(alpha,0.000001), in.world, air)*alpha;
        } else {
            color = atmosphere_through(color, in.world, air);
        }
    }
    return ShadedSurface(color, normal, base, visible);
}
fn surface_opacity(rest: vec3<f32>, material: SurfaceMaterial) -> f32 {
    if uniform_material { return material.surface.y; }
    let p = rest * material.coverage.frequency.xyz;
    let footprint = max(length(dpdx(p)), length(dpdy(p)));
    let domain0=procedural_data.items[material.procedural.y];
    let domain=vec4<f32>(max(domain0.xy,vec2<f32>(0.000001)),domain0.zw);
    let uv=recipe_uv(rest,domain);
    let rest_dx=dpdx(rest);let rest_dy=dpdy(rest);
    let dx=recipe_delta(rest,rest_dx,domain);let dy=recipe_delta(rest,rest_dy,domain);
    var opacity = material.surface.y;
    // Opaque is validated to full coverage. Derivatives above remain quad-uniform;
    // skip a second mineral evaluation in the color pass and all opaque shadows.
    if material.surface.x==0.0 {return opacity;}
    if material.procedural.x>0u {
        if anatomical_material && material.procedural.w>0u && (material.procedural.w&0xc0000000u)==0u {opacity*=anatomy_sample(material.procedural,rest,rest_dx,rest_dy,anatomy_hits(material.procedural.w,rest)).response.z;}
        else {opacity*=recipe_sample(material.procedural,uv,max(length(dx),length(dy))).response.z;}
    }
    if material.coverage.frequency.w > 0.5 {
        let field = pattern_field(p, footprint, material.coverage.control, material.coverage.response);
        opacity *= mix(material.coverage.low.x, material.coverage.high.x, field);
    }
    return clamp(opacity, 0.0, 1.0);
}
// Hair strand coverage. A groom ribbon carries, across its width, one fake
// hair per unit of rest.z; each hair covers `HAIR_FILL` of its cell. The
// stripe is box-filtered over the pixel footprint, so a distant ribbon turns
// into its average coverage instead of aliasing, and the tip thins out.
const HAIR_FILL: f32 = 0.75;
fn hair_stripe(x: f32) -> f32 { return floor(x) * HAIR_FILL + min(fract(x), HAIR_FILL); }
// Coverage at which a hair pixel is drawn opaque (with depth) instead of
// blended: the dense core of a lock is solid, its thin strands and tips blend.
const HAIR_SOLID: f32 = 0.5;
fn hair_coverage(rest: vec3<f32>, footprint: f32) -> f32 {
    if rest.x < 0.0 { return rest.z; }
    let z = rest.z + rest.y * 17.0;
    let w = max(footprint, 0.0001);
    let stripe = (hair_stripe(z + 0.5 * w) - hair_stripe(z - 0.5 * w)) / w;
    let tip = 1.0 - smoothstep(0.75, 1.0, rest.x);
    // Hair leaves the skin thin: no square ribbon ends at the hairline.
    let root = smoothstep(0.0, 0.05, rest.x);
    return clamp(stripe * tip * root * 0.97, 0.0, 1.0);
}
// Both representations use the same threshold at each raster pixel.
// Give each 2x2 block one sample per coverage quartile, then scramble its
// order independently. This keeps small areas balanced without the
// diagonal bands of a screen-wide linear gradient. The light raster uses
// the same mask, with no frame-dependent state or extra texture.
fn plant_image_pixel(pixel:vec2<f32>,share:f32)->bool {
    let p = vec2<u32>(pixel);
    let block = p / 2u;
    let seed = meadow_hash(block.x * 0x9e3779b9u ^ block.y * 0x85ebca6bu ^ 0x68bc21ebu);
    let axes = (seed >> 2u) % 6u;
    let across = 1u + axes / 2u;
    // Pick two distinct nonzero two-bit codes so the four corners get
    // four distinct ranks under XOR. The translation scrambles the origin.
    let down = 1u + (across + (axes & 1u)) % 3u;
    let rank = (seed & 3u) ^ ((p.x & 1u) * across) ^ ((p.y & 1u) * down);
    let jitter = f32(seed >> 16u) / 65536.0;
    return (f32(rank) + jitter) * 0.25 < share;
}
@fragment fn fs_main(in: VertexOut, @builtin(front_facing) front: bool) -> @location(0) vec4<f32> {
    let shaded = shade_surface(in, front);
    let material = materials.items[in.material];
    let opacity = surface_opacity(in.rest, material);
    let hair_fw = fwidth(in.rest.z);
    if in.image_share>0.0 && plant_image_pixel(in.clip.xy,in.image_share) { discard; }
    if outside_horizon(in.world) { discard; }
    if (u32(material.attenuation.w) & 16u) != 0u && hair_coverage(in.rest, hair_fw) < HAIR_SOLID { discard; }
    if material.surface.x == 1.0 && opacity < material.surface.z { discard; }
    return vec4<f32>(shaded.color, 1.0);
}
// Stones and clods of earthwork ground, as discs on the plane the surface
// mostly faces: the nearest jittered lattice point, kept by its hash with
// probability `share`. Centres stay within 0.2 of their cell's middle and
// radii under 0.3, so only the 2x2 cells nearest the point can reach it.
// Returns (coverage, bump height, shade) in 0..1.
fn earthwork_stones(p: vec2<f32>, layer: i32, share: f32) -> vec3<f32> {
    let base = vec2<i32>(floor(p - 0.5));
    var best = 100.0;
    var shade = 0.0;
    for (var y = 0; y <= 1; y++) {
        for (var x = 0; x <= 1; x++) {
            let cell = base + vec2<i32>(x, y);
            let q = bitcast<vec2<u32>>(cell);
            var h = (q.x * 2654435761u) ^ (q.y * 2246822519u) ^ (u32(layer) * 3266489917u) ^ 83u;
            h = (h ^ (h >> 15u)) * 2246822519u;
            h = (h ^ (h >> 13u)) * 3266489917u;
            h = h ^ (h >> 16u);
            // Low byte decides the stone; the rest jitter, size and shade it.
            if f32(h & 255u) / 256.0 >= share { continue; }
            let b = vec3<f32>(f32((h >> 8u) & 255u), f32((h >> 16u) & 255u), f32(h >> 24u)) / 255.0;
            let radius = 0.18 + 0.12 * b.z;
            let centre = vec2<f32>(cell) + 0.5 + (b.xy - 0.5) * 0.4;
            let d = length(p - centre) / radius;
            if d < best { best = d; shade = fract(b.z * 7.31 + b.x); }
        }
    }
    let inside = 1.0 - smoothstep(0.85, 1.0, best);
    return vec3<f32>(inside, sqrt(max(1.0 - best * best, 0.0)), shade);
}
// Earthwork ground: per-pixel detail of the exposed material (projection
// weights carry grain, feature size in metres and stone share) over its
// vertex colour, faded where the features shrink under a pixel.
@fragment fn fs_earthwork(vertex_in: VertexOut, @builtin(front_facing) front: bool) -> @location(0) vec4<f32> {
    if outside_horizon(vertex_in.world) { discard; }
    // Emissive guidance geometry in the dynamic earthwork stream.
    if vertex_in.material_projection_weights.x < -2.5 { return vec4<f32>(vertex_in.color, 1.0); }
    var in = vertex_in;
    let grain = clamp(in.material_projection_weights.x, 0.0, 1.0);
    let size = max(in.material_projection_weights.y, 0.02);
    let stones = clamp(in.material_projection_weights.z, 0.0, 1.0);
    let px = dpdx(in.world);
    let py = dpdy(in.world);
    let footprint = max(length(px), length(py)) / size;
    let p = in.world / size;
    var tint = 1.0;
    var height = 0.0;
    if grain > 0.001 {
        let coarse = 1.0 - smoothstep(0.3, 1.0, footprint);
        let fine = 1.0 - smoothstep(0.3, 1.0, footprint * 4.0);
        let n0 = value_noise(p, 11u);
        let wide = value_noise(p * 0.15 + vec3<f32>(1.7), 41u);
        var n1 = 0.5;
        if fine > 0.0 { n1 = value_noise(p * 4.0 + vec3<f32>(7.1, 3.3, 5.7), 23u); }
        tint = 1.0 + grain * ((n0 - 0.5) * 0.7 * coarse + (n1 - 0.5) * 0.45 * fine + (wide - 0.5) * 0.5);
        height = grain * (n0 * 0.6 * coarse + n1 * 0.25 * fine) * size * 0.12;
    }
    let stone_fade = 1.0 - smoothstep(0.5, 1.5, footprint * 1.6);
    if stones > 0.001 && stone_fade > 0.0 {
        let a = abs(in.normal);
        var plane = p.xz;
        var layer = 0;
        if a.x > a.y && a.x > a.z { plane = p.zy; layer = 1; }
        else if a.z > a.y { plane = p.xy; layer = 2; }
        let st = earthwork_stones(plane * 1.6, layer, stones);
        let stone = st.x * stone_fade;
        tint = mix(tint, 0.7 + 0.6 * st.z, stone);
        height += stone * st.y * size * 0.18;
    }
    in.color = in.color * max(tint, 0.0);
    // Bump from the surface gradient of the height (screen derivatives).
    let n = normalize(in.normal);
    let r1 = cross(py, n);
    let r2 = cross(n, px);
    let det = dot(px, r1);
    let hx = dpdx(height);
    let hy = dpdy(height);
    if abs(det) > 1e-12 {
        let gradient = (hx * r1 + hy * r2) / det;
        in.normal = normalize(n + gradient);
    }
    return vec4<f32>(shade_surface(in, front).color, 1.0);
}
// Selected only for validated opaque materials with no horizon discard. Keeping
// discard out of the reachable shader permits ordinary hardware early depth.
@fragment fn fs_opaque(in:VertexOut,@builtin(front_facing) front:bool)->@location(0) vec4<f32> {
    return vec4<f32>(shade_surface(in,front).color,1.0);
}
@fragment fn fs_shadow(in: ShadowOut) {
    if in.image_share>0.0 && plant_image_pixel(in.clip.xy,in.image_share) { discard; }
    let material = materials.items[in.material];
    if (u32(material.attenuation.w) & 2u) != 0u { discard; }
    let hair_fw = fwidth(in.rest.z);
    if (u32(material.attenuation.w) & 16u) != 0u {
        // Hashed coverage: the shadow of a lock is as dense as its strands.
        let h = fract(sin(dot(vec3<f32>(floor(in.rest.z + in.rest.y * 17.0), in.rest.y * 91.0, floor(in.rest.x * 40.0)), vec3<f32>(12.9898, 78.233, 37.719))) * 43758.5453);
        if h > hair_coverage(in.rest, hair_fw) { discard; }
        return;
    }
    let opacity = surface_opacity(in.rest, material);
    if material.surface.x >= 2.0 || (material.surface.x == 1.0 && opacity < material.surface.z) { discard; }
}
struct TransparentOut {
    @location(0) accumulation: vec4<f32>,
    @location(1) transmission: vec4<f32>,
    @location(2) additive: vec4<f32>,
};
fn transparent_surface(in: VertexOut, front: bool, multiplier:f32, tint:vec3<f32>) -> TransparentOut {
    let shaded = shade_surface(in, front);
    let material = materials.items[in.material];
    let hair_fw = fwidth(in.rest.z);
    var coverage = surface_opacity(in.rest, material)*multiplier;
    if (u32(material.attenuation.w) & 16u) != 0u {
        coverage = hair_coverage(in.rest, hair_fw);
        // Solid pixels were drawn in the opaque pass.
        if coverage >= HAIR_SOLID { discard; }
        coverage *= multiplier;
    }
    if outside_horizon(in.world) { discard; }
    var out: TransparentOut;
    out.accumulation = vec4<f32>(0.0);
    out.transmission = vec4<f32>(1.0);
    out.additive = vec4<f32>(0.0);
    if material.surface.x == 3.0 {
        out.additive = vec4<f32>(min(shaded.color * tint * coverage, vec3<f32>(64.0)), 0.0);
        return out;
    }
    var transmission = vec3<f32>(1.0-coverage);
    var color = shaded.color * tint * coverage;
    if material.surface.w > 0.5 {
        transmission = mix(vec3<f32>(1.0), glass_transmission(shaded.base,shaded.normal,in.world,material), coverage);
    }
    let alpha = clamp(1.0-dot(transmission, vec3<f32>(1.0/3.0)), 0.0, 1.0);
    // A bounded world-distance weight avoids dependence on the near/far projection.
    let weight = clamp(1.0/(1.0+0.01*length(in.world-globals.view_position.xyz)), 0.01, 1.0);
    out.accumulation = vec4<f32>(min(color, vec3<f32>(64.0))*weight, alpha*weight);
    out.transmission = vec4<f32>(transmission, 1.0-alpha);
    return out;
}

@fragment fn fs_transparent(in:VertexOut,@builtin(front_facing) front:bool)->TransparentOut {return transparent_surface(in,front,1.,vec3<f32>(1.));}
// The opaque pass has finished. No transparent drawing reads its own output.
@group(1) @binding(0) var water_background:texture_2d<f32>;
@group(1) @binding(1) var water_depth_map:texture_depth_2d;
fn water_z(uv:vec2<f32>)->f32 {
    let size=vec2<i32>(textureDimensions(water_depth_map));
    let pixel=clamp(vec2<i32>(uv*vec2<f32>(size)),vec2<i32>(0),size-1);
    let z=textureLoad(water_depth_map,pixel,0);
    return abs(globals.water_projection.y)/max(1e-9,abs(globals.water_projection.x-z));
}
fn water_uv(clip:vec4<f32>)->vec2<f32>{
    return clip.xy*vec2<f32>(0.5,-0.5)/max(0.001,clip.w)+0.5;
}
fn water_screen_weight(uv:vec2<f32>)->f32{
    let d=min(uv,1.-uv);
    return smoothstep(0.005,0.075,min(d.x,d.y));
}
fn water_scene(uv:vec2<f32>)->vec3<f32>{
    return textureSampleLevel(water_background,environment_sampler,uv,0.).rgb;
}
// March the reflected ray in homogeneous camera coordinates. Refine a
// crossing and reject foreground silhouettes and off-screen samples.
fn bank_reflection(start:vec4<f32>,ray:vec3<f32>,fallback:vec3<f32>,weight:f32)->vec3<f32>{
    let steps=u32(globals.water_lens.y);
    if steps==0u || weight<0.005 {return fallback;}
    let dir=globals.view_projection*vec4<f32>(ray,0.);
    if dir.w<0.05 {return fallback;}
    var previous=0.;
    var shift=vec2<f32>(0.);
    var probe=0.003;
    let reach=clamp(12.+2.2*start.w,18.,95.);
    for(var i=1u;i<=steps;i++){
        let u=f32(i)/f32(steps);
        let t=0.07+reach*u*u;
        let q=start+dir*t;
        let origin=water_uv(q);
        let uv=origin+shift;
        if water_screen_weight(uv)<=0. {break;}
        var z=water_z(uv);
        // Move the remaining ray beside a foreground occluder. Spend at
        // most six pairs of probes per ray, then require a real crossing.
        // Copying colour here would reflect the bed under the occluder.
        while z<=start.w+0.03 && probe<0.10 {
            let d=vec2<f32>(probe,0.);
            probe*=2.;
            let a=water_z(origin-d);
            let b=water_z(origin+d);
            let left=a>start.w+0.03 && water_screen_weight(origin-d)>0.;
            let right=b>start.w+0.03 && water_screen_weight(origin+d)>0.;
            if left || right {
                let use_left=left && (!right || a<b);
                shift=select(d,-d,use_left);
                z=select(b,a,use_left);
            }
        }
        if z<q.w && z>start.w+0.03 {
            var lo=previous;
            var hi=t;
            for(var j=0;j<3;j++){
                let mid=0.5*(lo+hi);
                let at=start+dir*mid;
                let scene_z=water_z(water_uv(at)+shift);
                if scene_z<at.w && scene_z>start.w+0.03 {hi=mid;} else {lo=mid;}
            }
            let h=start+dir*hi;
            let hit=water_uv(h)+shift;
            let depth=water_z(hit);
            let tolerance=0.09+0.015*h.w+(t-previous)*0.16;
            let near=smoothstep(0.025,0.18,depth-start.w);
            let confidence=near*(1.-smoothstep(0.25*tolerance,tolerance,abs(h.w-depth)));
            return mix(fallback,water_scene(hit),confidence*weight*water_screen_weight(hit));
        }
        previous=t;
    }
    return fallback;
}
// Two independently born parcels overlap. A new parcel enters at zero
// weight, and its domain changes at every birth over the 600 s water clock.
fn air_parcel(q:vec2<f32>,birth:u32,foot:f32)->vec4<f32> {
    let spin=mat2x2<f32>(vec2<f32>(0.8,0.6),vec2<f32>(-0.6,0.8));
    let r=spin*q+vec2<f32>(f32(meadow_hash(birth)&65535u),
                             f32(meadow_hash(birth+91u)&65535u))/1024.;
    let bend=vec2<f32>(meadow_wave_noise(r),meadow_wave_noise(spin*r*1.7+5.3))-0.5;
    let cloud=meadow_wave_noise(r*1.43+0.52*bend)-0.5;
    let jet=spin*(r+0.24*bend);
    let ripple=water_noise(jet*3.6,birth+8251u).xy;
    let trail=spin*(jet+vec2<f32>(-ripple.y,ripple.x)*0.043);
    let roll=meadow_wave_noise(trail*4.3)-0.5;
    let fine=meadow_fade(0.085,foot)*(meadow_wave_noise(spin*trail*11.8)-0.5);
    let gradient=transpose(spin*spin*spin)*water_noise(trail*12.7,birth+631u).xy;
    return vec4<f32>(0.26*cloud+0.42*roll+0.32*fine,0.12*cloud+0.46*roll+0.78*fine,gradient);
}
fn river_air(p:vec2<f32>,flow:vec2<f32>,power:vec2<f32>,foot:f32)->vec4<f32> {
    if max(power.x,power.y)<0.001 {return vec4<f32>(0.);}
    let clock=globals.film_water.y*2.+0.23*meadow_wave_noise(p*0.78);
    let birth=u32(floor(clock));
    let phase=fract(clock);
    let drift=flow*(0.41*min(1.,5./max(0.01,length(flow))));
    let old=air_parcel(p-drift*phase,birth%1200u,foot);
    let new_field=air_parcel(p+drift*(1.-phase),(birth+1u)%1200u,foot);
    let blend=smoothstep(0.,1.,phase);
    let advected=mix(old,new_field,blend)*inverseSqrt(1.-2.*blend*(1.-blend));
    // The mesh supplies the crest and bubble fields separately. Advection
    // only frays the edges of a cap and varies the suspended bubble density.
    let density=power.x*max(0.,0.68+1.14*advected.x*meadow_fade(0.24,foot));
    let edge=advected.y*meadow_fade(0.18,foot);
    let cap=smoothstep(0.045,0.32,power.y*(1.+0.95*edge));
    let foam=min(0.88,1.9*power.y)*cap*clamp(0.82+0.88*edge,0.,1.);
    return vec4<f32>(density,foam,advected.zw);
}
fn lake_surface(in:VertexOut,dx:vec3<f32>,dy:vec3<f32>)->TransparentOut{
    let to_eye=globals.view_position.xyz-in.world;
    let dist=max(0.001,length(to_eye));
    let eye=to_eye/dist;
    let up=ambient_up();
    let p=vec2<f32>(dot(globals.film_x.xyz,in.world)+globals.film_x.w,
                    dot(globals.film_z.xyz,in.world)+globals.film_z.w)+globals.film_origin.xy;
    let foot=max(length(dx),length(dy));
    let uv=in.clip.xy/vec2<f32>(textureDimensions(water_background));
    let start=globals.view_projection*vec4<f32>(in.world,1.);
    let z=water_z(uv);
    let gap=max(0.,z-start.w)*dist/max(0.001,start.w);
    // Project the visible gap onto the local water plane, then convert to
    // vertical depth. A horizontal ray can still hit sloping water. Limit
    // foreshortening to 8:1 near tangency, where screen depth alone cannot
    // resolve the bed. The hydraulic column bounds long rays into the lake.
    let base=normalize(in.normal);
    let column=max(0.,in.material_projection_weights.y);
    let projection=abs(dot(eye,base))/max(0.125,abs(dot(base,up)));
    let depth=min(column,gap*clamp(projection,0.125,1.));
    let shore_depth=globals.water_lens.z;
    let surface=select(1.,smoothstep(0.,max(0.001,shore_depth),depth),shore_depth>0.);
    let coverage=smoothstep(0.,1.,in.material_projection_weights.x)*smoothstep(0.,0.035,depth);
    let fine=1.-smoothstep(0.025,0.16,foot);
    // Permanent still-water vertices can carry authored tint and clarity in
    // place of current and mixing. They keep the same water optics and waves.
    let still_optics=in.material_projection_weights.z>1.5 && in.rest.y<0.;
    let current=select(in.color,vec3<f32>(0.),still_optics);
    let stream=vec2<f32>(dot(current,globals.film_x.xyz),dot(current,globals.film_z.xyz));
    let lake=select(0.,1.-smoothstep(0.03,0.55,length(stream)),in.material_projection_weights.z>1.5);
    let wake=local_wave(p);
    let t=globals.film_water.y;
    let motion=select(in.rest.xz,stream,in.material_projection_weights.z>1.5);
    let resolved=meadow_fade(0.8,foot);
    var rolls=vec3<f32>(0.);
    if resolved>0. {
        rolls=mixing_roll(p,motion,in.rest.y*globals.water_lens.w,column);
    }
    var slope=wind_waves(p,in.world,foot).xy+wake.yz+rolls.yz*resolved;
    let power=max(vec2<f32>(0.),in.material_projection_weights.zx-vec2<f32>(2.,1.));
    let entrained=river_air(p,stream,power,foot)*smoothstep(0.005,0.09,depth);
    // Surface air gathers on positive rolls, leaving the troughs clear.
    let crest=smoothstep(0.004,0.048,rolls.x);
    var foam=max(entrained.y,crest*min(0.65,2.8*power.y)*resolved);
    let bubbles=wake.w*smoothstep(0.005,0.08,depth);
    if lake>0. && globals.wave_light.z>0. && foot<2.65/3.1 {
        // The regional wind field already supplies short capillary ripples.
        slope+=lake*globals.wave_light.z*pond_swells(p,t,foot).yz;
    }
    if bubbles>0. {
        let detail=vec2<f32>(meadow_wave_noise(p*vec2<f32>(13.,26.)+0.72*t),
                             meadow_wave_noise(p*vec2<f32>(27.,49.)-0.62*t))-0.5;
        let roughness=vec2<f32>(meadow_wave_noise(p*63.+t*1.28),meadow_wave_noise(p*48.-t*1.16))-0.5;
        slope+=roughness*0.39*bubbles*meadow_fade(0.024,foot);
        let steep=smoothstep(0.17,0.91,length(wake.yz));
        let crest=steep*smoothstep(0.002,0.068,wake.x);
        let froth=bubbles*(0.38+0.36*steep)+0.11*crest;
        let grain=meadow_wave_noise(p*62.+0.56*t+2.*detail);
        let fleck=meadow_wave_noise(p*139.-0.28*t+1.6*roughness);
        let glitter=meadow_wave_noise(27.*p+t*0.41);
        let radial=distance(p,globals.wave_body.xy)-globals.wave_body.z;
        let trail=(1.-smoothstep(0.03,0.14,radial))*smoothstep(0.04,0.32,bubbles)*globals.wave_body.w;
        let islands=smoothstep(0.76,1.17,0.30*grain+0.57*fleck+0.37*glitter+detail.x*0.26+0.15*steep+0.16*trail);
        foam=max(foam,min(0.89,(froth+0.18*trail)*mix(0.18,islands,meadow_fade(0.024,foot))));
    }
    if globals.wave_body.w>0. {
        let delta=p-globals.wave_body.xy;
        let width=0.005+0.5*foot;
        let meniscus=0.005/width*exp(-abs(length(delta)-globals.wave_body.z)/width);
        slope-=0.30*meniscus*delta/max(0.015,globals.wave_body.z);
    }
    if fine>0. {
        var flow=stream;
        if in.material_projection_weights.z>1.5 {
            // Permanent streams carry their own world velocity in the colour
            // attribute, preserving slow currents below the rain atlas quantum.
            // Render shear in reflected and transmitted light, without an
            // opaque white layer. The larger pressure gradient is geometric.
            if in.rest.y>0. {
                slope+=fine*in.rest.y*0.083*current_ripples(p,flow,1.7)/max(0.7,length(flow));
            }
        } else {
            flow=(runoff_at(p).field.yz*255.-128.)/31.;
        }
        // Still water has no advected slope. Skip both noise phases.
        let speed=length(flow);
        if speed>0. {
            slope+=fine*current_ripples(p,flow,meadow_wave_noise(p)*4.)*min(0.025/max(0.001,speed),0.034);
        }
        if globals.film_water.z>0. {
            slope+=fine*0.105*globals.film_water.z*rain_rings(p,globals.film_water.y);
        }
    }
    // Turbulent surface detail follows shear. Air below the interface
    // cannot change the gloss or tilt a mirror on a calm patch.
    let churn=select(0.,smoothstep(0.08,0.95,in.rest.y),in.material_projection_weights.z>1.5);
    slope+=churn*meadow_fade(0.075,foot)*0.095*entrained.zw;
    slope*=mix(0.24,1.,smoothstep(0.,0.22,depth));
    let pressure=select(vec3<f32>(0.),vec3<f32>(in.rest.x,0.,in.rest.z),in.material_projection_weights.z>1.5);
    // The river normal carries its background grade. Add the wake and
    // ripples as height derivatives in the same unit-up frame.
    let n=normalize(base-dot(base,up)*(pressure+globals.film_x.xyz*slope.x+globals.film_z.xyz*slope.y));
    let facing=clamp(abs(dot(n,eye)),0.,1.);
    let ray=reflect(-eye,n);
    let light=-normalize(globals.light.xyz);
    let sun=water_sun(in.world);
    let direct=local_direct(in.world)*(1.-globals.light.w)*sun;
    let ambient=globals.light.w*outdoor_ambient(in.world,up,true)*local_fill(in.world);
    let illumination=ambient+direct*max(0.,dot(light,up));
    // Dielectric water. Fresnel is about two percent at normal incidence.
    // Unresolved capillary waves broaden the highlight at the horizon.
    let rough=0.065+0.085*smoothstep(0.025,0.38,foot)+0.095*churn;
    // Taper the coherent reflection over the wet bank independently of
    // absorption. Even a very shallow, muddy pool can obscure the bed.
    let fresnel=mix(0.0204+surface*(0.9796-rough)*pow(1.-facing,5.),0.021+surface*0.8*pow(1.-facing,4.),lake);
    var sky=atmosphere_color(ray);
    if globals.atmosphere_sky.w>0. {sky=mix(sky,globals.atmosphere_sky.xyz,smoothstep(0.,0.28,dot(ray,up)));}
    if globals.environment.x>0. {
        sky=textureSampleLevel(environment_specular,environment_sampler,ray,rough*globals.environment.y).rgb*globals.environment.x;
    }
    let opening=smoothstep(-0.12,0.16,dot(ray,up));
    let tint=select(globals.water_color.rgb,in.color,still_optics);
    let clarity=select(globals.water_color.w,-in.rest.y,still_optics);
    let scatter=tint*illumination;
    let environment=mix(scatter,sky,0.25+0.75*opening);
    let reflected=bank_reflection(start,ray,environment,smoothstep(0.024,0.105,fresnel));
    let gloss=2./(rough*rough);
    let sun_lobe=pow(clamp(dot(ray,light),0.,1.),gloss)*min(6.,gloss*0.024);
    // Refract towards the bed and limit the sample to adjacent visible
    // background. Rejected samples use the original, undistorted pixel.
    let refracted=refract(-eye,n,0.7502);
    let path=min(gap,depth/max(0.55,abs(dot(refracted,up))));
    let offset=water_uv(start+globals.view_projection*vec4<f32>(refracted*min(path,2.),0.))-uv;
    let through=uv+offset*min(0.045/max(0.00001,length(offset)),0.42*globals.water_lens.x);
    var bend=0.;
    var bed=vec3<f32>(0.);
    if globals.water_lens.x>0. && dot(offset,offset)>1e-10 {
        let behind=water_z(through)-start.w;
        let valid=smoothstep(0.003,0.06,behind)*(1.-smoothstep(0.25,1.5,abs(behind-(z-start.w))/(0.25+gap)));
        bend=0.86*valid*water_screen_weight(through)*smoothstep(0.,0.12,depth);
        bed=water_scene(through);
    }
    // Beer-Lambert through the column. The floor and submerged objects
    // keep their own colour at short paths. The water tint emerges with depth.
    // Keep the transmitted hue consistent with the authored deep colour.
    // Equal RGB channels give neutral extinction at the chosen clarity.
    let mean=dot(tint,vec3<f32>(1./3.));
    let peak=max(0.001,max(tint.r,max(tint.g,tint.b)));
    let extinction=mix(max(vec3<f32>(0.5),1.+(mean-tint)/peak),
        vec3<f32>(2.96,1.1,0.84),lake)/clarity;
    let transmission=exp(-path*extinction);
    let air=air_path_transmission(in.world);
    let volume=atmosphere_through(scatter,in.world,air)*(1.-transmission);
    let sparkle=sun_lobe*direct*air;
    // Entrained air scatters along the refracted ray below the interface.
    // Preserve the reflected scene above it. Only surface foam covers both.
    let bubbly_path=min(path,0.34/max(0.55,abs(dot(refracted,up))));
    let clear=exp(-3.4*bubbly_path*(entrained.x+0.38*bubbles));
    let diffuse=mix(illumination,ambient+direct*max(0.,dot(light,n)),0.32+0.5*churn);
    let whitewater=atmosphere_through(vec3<f32>(0.52,0.68,0.69)*diffuse,in.world,air);
    let below=mix(whitewater,volume+transmission*bed*bend,clear);
    let froth=atmosphere_through(vec3<f32>(0.76,0.83,0.84)*diffuse,in.world,air);
    let source=mix(mix(below,reflected+sparkle,fresnel),froth,foam);
    let remaining=(1.-foam)*(1.-fresnel)*clear*transmission*(1.-bend);
    let tr=mix(vec3<f32>(1.),remaining,coverage);
    let alpha=1.-dot(tr,vec3<f32>(1./3.));
    let weight=clamp(1./(1.+0.01*dist),0.01,1.);
    var out:TransparentOut;
    out.accumulation=vec4<f32>(max(vec3<f32>(0.),source)*coverage,alpha)*weight;
    out.transmission=vec4<f32>(tr,1.-alpha);
    out.additive=vec4<f32>(0.);
    return out;
}
@fragment fn fs_water(in:VertexOut,@builtin(front_facing) front:bool)->TransparentOut {
    let dx=dpdx(in.world);
    let dy=dpdy(in.world);
    if globals.hull[0].w>0. {
        let x=abs(dot(in.world,globals.hull[0].xyz));
        let y=dot(in.world,globals.hull[1].xyz);
        let z=dot(in.world,globals.hull[2].xyz);
        let width=min(0.96,0.92*(z+3.08));
        if z<1.78 && x<width && y> -0.24 {discard;}
    }
    if outside_horizon(in.world) { discard; }
    if in.material_projection_weights.z>0.5 {
        if in.material_projection_weights.y<=0. {discard;}
        return lake_surface(in,dx,dy);
    }
    var water=in;
    if globals.atmosphere_up.w>0. {
        let t=globals.atmosphere_up.w;
        let p=in.world.xz;
        let ripple=sin(9.*p.y-4.*t+2.5*sin(p.x*3.7+t))*cos(4.*p.x+11.*p.y-2.5*t);
        water.normal=normalize(in.normal+vec3<f32>(0.13,0.,0.17)*ripple);
    }
    // A liquid mixture shares the carrier's velocity. Its authored tint
    // stays in color, independently of the movement on its surface.
    if in.material_projection_weights.y>0. {
        let roll=mixing_roll(in.world.xz,in.rest.xz,in.rest.y,in.material_projection_weights.y);
        let tilt=roll.yz*meadow_fade(0.8,max(length(dx),length(dy)));
        water.normal=normalize(water.normal-vec3<f32>(tilt.x,0.,tilt.y));
        water.rest=in.world;
    }
    let shaded=shade_surface(water,front);
    let coverage=clamp(in.material_projection_weights.x,0.,1.);
    let dist=length(globals.view_position.xyz-in.world);
    let weight=clamp(1./(1.+0.01*dist),0.01,1.);
    var out:TransparentOut;
    out.accumulation=vec4<f32>(min(shaded.color,vec3<f32>(64.))*coverage*weight,coverage*weight);
    out.transmission=vec4<f32>(vec3<f32>(1.-coverage),1.-coverage);
    out.additive=vec4<f32>(0.);
    return out;
}

// Diagnostic guides keep stable colors independent of gameplay lighting.
@fragment fn fs_guide(in: VertexOut) -> @location(0) vec4<f32> {
    if outside_horizon(in.world) { discard; }
    return vec4<f32>(in.color, 1.0);
}

// Bounded artistic daylight model. Shared by surfaces and the background;
// no spectral scattering, clouds, solar disc or volumetric shadowing implied.
fn atmosphere_color(direction: vec3<f32>) -> vec3<f32> {
    let alignment = max(dot(direction, -normalize(globals.light.xyz)), 0.0);
    let a2 = alignment * alignment;
    let a4 = a2 * a2;
    let weight = clamp(a4 * a4 * globals.atmosphere_sun.w * globals.environment.z, 0.0, 1.0);
    // The sky shades both distant surfaces and their background along the
    // same ray. Keep the horizon at the colour of the intervening air.
    var air=globals.atmosphere.xyz;
    if globals.weather_sky.w>0. && globals.atmosphere_sky.w==0. {
        air=mix(air,globals.weather_sky.xyz,smoothstep(0.,0.7,dot(direction,ambient_up())));
    }
    return mix(air, globals.atmosphere_sun.xyz, weight);
}
struct AtmosphereOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) ray: vec3<f32>,
};
fn atmosphere_vertex(index:u32,reverse:bool) -> AtmosphereOut {
    let points = array<vec2<f32>, 3>(vec2<f32>(-1.0,-1.0), vec2<f32>(3.0,-1.0), vec2<f32>(-1.0,3.0));
    let clip = vec4<f32>(points[index], select(1.0,0.0,reverse), 1.0);
    var out: AtmosphereOut;
    out.clip = clip;
    out.ray = globals.atmosphere_forward.xyz + clip.x * globals.atmosphere_right.xyz + clip.y * globals.atmosphere_up.xyz;
    return out;
}
// Exact path through a homogeneous finite spherical shell, clipped by the first
// rendered surface. Normalized radius avoids subtracting astronomical squares.
@vertex fn vs_atmosphere(@builtin(vertex_index) index:u32)->AtmosphereOut {return atmosphere_vertex(index,globals.planet_optics.x>0.0);}
@vertex fn vs_atmosphere_reverse(@builtin(vertex_index) index:u32)->AtmosphereOut {return atmosphere_vertex(index,true);}
fn planet_air_path(ray:vec3<f32>,limit:f32)->f32 {
    let eta=globals.planet_optics.y;
    let top=globals.planet_optics.z;
    let radius=1.0+eta;
    let b=radius*dot(globals.planet_radial.xyz,ray);
    var entry=0.0;
    var exit=0.0;
    if radius>=2.0 {
        let perpendicular=radius*length(cross(globals.planet_radial.xyz,ray));
        let outer=1.0+top;
        if perpendicular>outer || b>=0.0 {return 0.0;}
        let half=sqrt(max(0.0,outer*outer-perpendicular*perpendicular));
        entry=-b-half;exit=-b+half;
    } else {
        let c=(eta-top)*(2.0+eta+top);
        let disc=b*b-c;
        if disc<0.0 {return 0.0;}
        let root=sqrt(disc);
        let q=-b-select(-root,root,b>=0.0);
        if abs(q)<1e-20 {return 0.0;}
        entry=min(q,c/q);exit=max(q,c/q);
    }
    return max(0.0,min(limit,exit)-max(0.0,entry));
}
// Generated terrain carries the canonical unit direction *4096 in rest.
// Linear triangle chords sit inside the curved source. Recover interpolated
// radial height to avoid interpreting LOD sagitta as kilometres of extra air.
// This changes optics only: the visible terrain, depth and physics stay meshes.
fn planet_terrain_air(surface:vec3<f32>,world:vec3<f32>,rest:vec3<f32>)->vec3<f32> {
    let normalized_world=world/globals.planet_radial.w;
    let distance=length(normalized_world);
    let ray=normalized_world/max(distance,1e-20);
    let eye_radius=1.0+globals.planet_optics.y;
    let global=normalized_world+eye_radius*globals.planet_radial.xyz;
    let radius=length(global)/max(length(rest)/4096.0,0.1);
    let b=eye_radius*dot(globals.planet_radial.xyz,ray);
    let perpendicular=eye_radius*length(cross(globals.planet_radial.xyz,ray));
    let half=sqrt(max(0.0,radius*radius-perpendicular*perpendicular));
    let near=-b-half;
    let far=-b+half;
    let hit=select(far,near,abs(near-distance)<=abs(far-distance));
    // Root selection near tangency can amplify f32 error. Enforce the same
    // displacement cap consumed by the CPU certificate; otherwise keep the mesh.
    let limit=select(distance,hit,hit>=0.0 && abs(hit-distance)<=globals.planet_eye_high.w);
    let transmission=exp(-planet_air_path(ray,limit)*globals.planet_optics.w);
    return mix(atmosphere_color(ray),surface,transmission);
}
@fragment fn fs_atmosphere(in: AtmosphereOut) -> @location(0) vec4<f32> {
    let direction = normalize(in.ray);
    if globals.planet_optics.x > 0.0 {
        let transmission=exp(-planet_air_path(direction,1e30)*globals.planet_optics.w);
        return vec4<f32>(mix(atmosphere_color(direction),globals.planet_space.xyz,transmission),1.0);
    }
    if globals.atmosphere_sky.w > 0.0 {
        let a = max(dot(direction, normalize(-globals.light.xyz)), 0.0);
        let weight = clamp(pow(a, 8.0) * globals.atmosphere_sun.w * globals.environment.z, 0.0, 1.0);
        return vec4<f32>(mix(globals.atmosphere_sky.xyz, globals.atmosphere_sun.xyz, weight), 1.0);
    }
    return vec4<f32>(atmosphere_color(direction), 1.0);
}

struct DistantOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) world: vec3<f32>,
    @location(1) @interpolate(flat) color: vec3<f32>,
};
@vertex fn vs_distant(@location(0) position: vec3<f32>, @location(1) color: vec3<f32>) -> DistantOut {
    var out:DistantOut;
    out.clip=globals.view_projection*vec4<f32>(position,1.0);
    out.world=position; out.color=color; return out;
}
// No procedural noise, material table, normals, shadow map or environment lookup.
@fragment fn fs_distant(in:DistantOut) -> @location(0) vec4<f32> {
    if outside_horizon(in.world) { discard; }
    return vec4<f32>(atmosphere_surface(in.color,in.world),1.0);
}
fn outside_horizon(world:vec3<f32>) -> bool {
    let limit=globals.atmosphere_detail.z;
    return limit>0.0 && distance(world,globals.view_position.xyz)>limit;
}
// Share of a surface's own colour that reaches the eye through the air.
// Planet terrain has its own air (planet_terrain_air) and keeps full detail.
fn air_transmission(world: vec3<f32>, material: u32) -> f32 {
    if !biome_active() && globals.atmosphere.w <= 0.0 && globals.atmosphere_sky.w <= 0.0 { return 1.0; }
    if globals.planet_optics.x > 0.0 && material>0u && material<=u32(globals.planet_space.w) { return 1.0; }
    return air_path_transmission(world);
}
fn air_path_transmission(world: vec3<f32>) -> f32 {
    let ray = world - globals.view_position.xyz;
    let distance = length(ray);
    if globals.planet_optics.x > 0.0 {
        return exp(-planet_air_path(ray/max(distance,0.000001),distance/globals.planet_radial.w)*globals.planet_optics.w);
    }
    if biome_active() {
        let density=globals.atmosphere.w*(1.-biome_layer(world,1).a)+biome_layer(world,2).a;
        return exp(-density*distance);
    }
    return exp(-globals.atmosphere.w * distance);
}
// Atmospheric fade of colour computation: where the air leaves under 1/64 of
// a surface, its material detail (recipes, patterns, cavities) is below a
// display step and is skipped; under 1/512, the surface itself is, and the
// pixel is the air alone.
const AIR_DETAIL: f32 = 1.0 / 64.0;
const AIR_SURFACE: f32 = 1.0 / 512.0;
fn air_only(world: vec3<f32>) -> vec3<f32> {
    let ray = world - globals.view_position.xyz;
    let air=atmosphere_color(ray / max(length(ray), 0.000001));
    if !biome_active() {return air;}
    return air*(1.-biome_layer(world,0).a)+biome_layer(world,2).rgb;
}
fn atmosphere_surface(surface: vec3<f32>, world: vec3<f32>) -> vec3<f32> {
    return atmosphere_through(surface, world, air_path_transmission(world));
}
// The air over a surface, with its transmission already known.
fn atmosphere_through(surface: vec3<f32>, world: vec3<f32>, transmission: f32) -> vec3<f32> {
    let ray = world - globals.view_position.xyz;
    let distance = length(ray);
    if globals.planet_optics.x > 0.0 {
        return mix(atmosphere_color(ray/max(distance,0.000001)),surface,transmission);
    }
    var color = surface;
    if globals.atmosphere_sky.w > 0.0 {
        let fade = smoothstep(globals.atmosphere_detail.x, globals.atmosphere_detail.y, distance) * globals.atmosphere_base.w;
        color = mix(color, globals.atmosphere_base.xyz, fade);
    }
    return mix(air_only(world),color,transmission);
}

struct StaticInstance {
    @location(6) x: vec4<f32>, @location(7) y: vec4<f32>,
    @location(8) z: vec4<f32>, @location(9) translation: vec4<f32>,
    @location(10) tint: vec3<f32>, @location(11) material: u32,
};
fn plant_hash1(x:f32)->f32{
    return f32(meadow_hash(bitcast<u32>(i32(floor(x)))*0x27d4eb2fu^0x9e3779b9u)&65535u)/65535.0;
}
// A render point's place in the world, along the render axes: a render
// frame that travels with the eye moves every render point each step, but
// a plant's place, its hashes and its air stay put.
fn plant_place(p:vec3<f32>)->vec3<f32>{return p+globals.plant_wind[3].xyz;}
// Pressure history at a plant root. Fade into the history of the field
// mean at the edge of the sampled grid.
struct PlantAir {now:vec2<f32>,slow:vec2<f32>,fast:vec2<f32>,inside:f32};
fn plant_air_cell(x:i32,z:i32,n:i32)->array<vec4<f32>,2>{
    let k=2*(clamp(z,0,n-1)*n+clamp(x,0,n-1));
    return array<vec4<f32>,2>(globals.plant_air[k],globals.plant_air[k+1]);
}
fn plant_air_at(root:vec2<f32>)->PlantAir{
    var out:PlantAir;
    let g=globals.plant_wind[2];
    if g.w<1.0 {out.inside=0.0;return out;}
    let n=i32(g.w);
    let uv=(root-g.xy)/g.z-0.5;
    let edge=min(min(uv.x,uv.y),min(g.w-1.0-uv.x,g.w-1.0-uv.y));
    out.inside=smoothstep(-0.5,1.5,edge);
    if out.inside<=0.0 {return out;}
    let c=vec2<i32>(floor(uv));let f=fract(uv);
    let a=plant_air_cell(c.x,c.y,n);let b=plant_air_cell(c.x+1,c.y,n);
    let d=plant_air_cell(c.x,c.y+1,n);let e=plant_air_cell(c.x+1,c.y+1,n);
    let v0=mix(mix(a[0],b[0],f.x),mix(d[0],e[0],f.x),f.y);
    let v1=mix(mix(a[1],b[1],f.x),mix(d[1],e[1],f.x),f.y);
    out.now=v0.xy;out.slow=v0.zw;out.fast=v1.xy;
    return out;
}
struct PlantDrag {now:vec2<f32>,spring:vec2<f32>,limbs:vec2<f32>};
fn plant_drag(root:vec2<f32>,hz:f32,limb_hz:f32)->PlantDrag{
    let air=plant_air_at(root);
    let far=globals.plant_wind[1];
    let slow=mix(far.xy,air.slow,air.inside);
    let fast=mix(far.zw,air.fast,air.inside);
    let mix_hz=clamp((vec2<f32>(hz,limb_hz)-0.25)/0.55,vec2<f32>(0.0),vec2<f32>(1.0));
    return PlantDrag(mix(globals.plant_wind[0].xy,air.now,air.inside),
        mix(slow,fast,mix_hz.x),mix(slow,fast,mix_hz.y));
}
// Far off a sway reads larger than it is: a whole crown swings across
// pixels that up close would be one limb's travel. Plants bend less with
// distance, to a third by 400 m, the same for wood and image so the swap
// between them does not jump.
fn plant_far_calm(root:vec3<f32>)->f32{
    return mix(1.0,0.35,smoothstep(60.0,400.0,distance(root,globals.view_position.xyz)));
}
// The projected area of the upper crown dominates the response in a gale.
// Keep the original breeze response and retain headroom for stronger gusts.
fn plant_exposure(pressure:f32)->f32 {
    return 1.0+1.2*smoothstep(60.,470.,pressure);
}
// Integrate min(p*k*h^(p-1), limit). The slope grows continuously up to
// the limit and never falls as the crown narrows. Limiting displacement
// per vertex instead would turn the top back towards the vertical.
fn plant_stem(load:vec2<f32>,rate:f32,h:f32,power:f32)->vec2<f32>{
    let pressure=length(load);
    let k=pressure*plant_exposure(pressure)*rate;
    let p=max(power,1.01);
    let limit=0.52;
    let raw=k*pow(h,p);
    if raw*p<=limit*h {return load*(raw/max(pressure,1e-6));}
    let knee=h*pow(limit*h/(p*raw),1.0/(p-1.0));
    return load*(limit*(h-knee+knee/p)/max(pressure,1e-6));
}
fn plant_limb(bend:f32,r:f32)->f32{
    let limit=0.26*r+1e-5;
    return limit*tanh(min(bend/limit,9.0));
}
// Wind speed (m/s) past which leaves flutter no wider.
const PLANT_FLUTTER_SPEED:f32=8.0;
// World wind on a plant that opts in through its material (PlantWind, set
// by the generator from each stem's taper and wood). The trunk bends as a
// cantilever whose offset grows with a power of height the generator took
// from its taper, so the thick base barely moves and a thin top whips like a
// fishing rod; limbs add a power of their reach from the trunk, so thin
// outer shoots move most. The trunk answers gusts through a spring at its
// own frequency; each tree is a little stiffer or softer than its
// neighbours. Outer shoots and leaves add chaotic motion from the small
// eddies the world wind does not resolve, as much as their limb bends.
fn plant_sway(i: StaticInstance, p: vec3<f32>, world: vec3<f32>) -> vec3<f32> {
    let w1=materials.items[i.material].wind1;
    if globals.plant_wind[0].w<=0.0 || (w1.x<=0.0 && w1.y<=0.0 && w1.z<=0.0) {return world;}
    let w0=materials.items[i.material].wind0;
    let w2=materials.items[i.material].wind2;
    let powers=select(vec2<f32>(2.0),w2.xy,w2.x>0.0);
    let scale=length(i.y.xyz);
    let h=max(p.y-w0.y,0.0)*scale;
    let r=length(p.xz-w0.xz)*scale;
    let t=globals.plant_wind[0].z;
    // Fixed frequencies: a change of wind speed affects amplitude, never
    // elapsed time. Suppress fine motion before it becomes subpixel noise.
    let distance_m=distance(i.translation.xyz,globals.view_position.xyz);
    let fine=1.0-smoothstep(18.0,65.0,distance_m);
    let branch=1.0-smoothstep(30.0,115.0,distance_m);
    let placed=plant_place(world);
    let root=plant_place(i.translation.xyz).xz;
    let tree=plant_hash1(dot(root,vec2<f32>(1.7,9.3)));
    // Individuals differ: a softer tree sways lower and further.
    let soft=0.75+0.5*tree;
    // Limbs ride the same air through their own, quicker spring, so the
    // crown bends as one curve with the trunk instead of against it.
    let drag=plant_drag(root,w1.w/sqrt(soft),w0.w/sqrt(soft));
    let limbs=drag.limbs;
    let force=length(limbs);
    if force<1e-4 && length(drag.spring)<1e-4 {return world;}
    let speed=sqrt(length(drag.now));
    let dir=select(vec2<f32>(1.0,0.0),limbs/max(force,1e-6),force>1e-6);
    let trunk=plant_stem(drag.spring,w1.x*soft,h,powers.x);
    let bend=plant_limb(w1.y*soft*pow(r,powers.y)*force,r);
    let calm=plant_far_calm(i.translation.xyz);
    var off=(trunk+dir*bend)*calm;
    // Wind drives the amplitude of the fine leaf motion.
    let flutter=fine*w1.z*min(speed,PLANT_FLUTTER_SPEED)*min(r,1.5)*sin(t*4.0+dot(placed,vec3<f32>(7.1,5.3,6.7)));
    off+=vec2<f32>(-dir.y,dir.x)*flutter;
    // Bending keeps stem length: what moves sideways drops a little.
    let drop=0.5*dot(trunk,trunk)*calm*calm/max(h,0.5);
    var moved=world+vec3<f32>(off.x,-drop,off.y);
    // Eddies: pockets of faster and slower air through the crown, smaller
    // than the world wind resolves, each tree at its own phase. A thin
    // shoot has too little spring to push back against the wind: pockets
    // press it further downstream, and it eases back only a little in the
    // slower air between them; across the wind and up and down it wanders
    // less. Their reach follows limb bend and fades with distance.
    if w2.z>0.0 && branch>0.0 {
        let q=p*scale;let tt=t*0.72+tree*40.0;
        let pocket=0.5+0.3*sin(dot(q,vec3<f32>(1.7,0.9,-1.3))+tt*2.3)+0.2*sin(dot(q,vec3<f32>(-2.9,1.3,2.1))+tt*3.7);
        let across=sin(dot(q,vec3<f32>(1.2,-1.4,0.7))+tt*1.9);
        let up=sin(dot(q,vec3<f32>(-0.8,1.9,1.1))+tt*2.1);
        let wide=branch*w2.z*min(bend,0.12*r+0.02);
        moved+=wide*vec3<f32>(dir.x*pocket-dir.y*0.3*across,0.2*up,dir.y*pocket+dir.x*0.3*across);
    }
    return moved;
}
@group(0) @binding(17) var contact_volume:texture_3d<f32>;
@group(0) @binding(18) var contact_filter:sampler;

// xyz displacement and its magnitude. Fade at the edge of the moving volume.
fn plant_contact(p:vec3<f32>, fast:f32)->vec4<f32>{
    let grid=globals.contact[0];
    if grid.w==0.0 {return vec4<f32>(0.0);}
    let dims=globals.contact[1].zwz;
    let cell=(p-grid.xyz)/grid.w+vec3<f32>(0.5);
    let border=min(cell,dims-cell);
    let edge=min(border.x,min(border.y,border.z));
    if edge<=0.5 {return vec4<f32>(0.0);}
    // Two spring modes occupy adjacent halves of the volume. Never filter
    // across the seam. Each generated receiver selects its own response.
    let uvw=cell/dims*vec3<f32>(1.0,1.0,0.5);
    let slow=textureSampleLevel(contact_volume,contact_filter,uvw,0.0);
    let quick=textureSampleLevel(contact_volume,contact_filter,uvw+vec3<f32>(0.0,0.0,0.5),0.0);
    return mix(slow,quick,fast)*(0.65*smoothstep(0.5,3.0,edge));
}
// The barrier is applied after *all* motion, including autonomous wind.
// Sweep the segment from the unloaded position, then slide along the
// supporting plane. A gust can otherwise cross a thin limb in one sample.
fn plant_box(start:vec3<f32>,end:vec3<f32>,half_size:vec3<f32>)->vec3<f32>{
    let center=vec3<f32>(0.,half_size.y,0.);
    let r=half_size+vec3<f32>(0.012);
    let p=start-center;
    let q=end-center;
    let delta=end-start;
    var axis=0u;
    var depth=-1e10;
    if all(abs(p)<r) {
        if any(abs(q)>=r) {return end;}
        for(var j=0u;j<3u;j++){
            if abs(q[j])-r[j]>depth {axis=j;depth=abs(q[j])-r[j];}
        }
    } else {
        var leave=1.;
        for(var j=0u;j<3u;j++){
            if abs(delta[j])<1e-7 {
                if abs(p[j])>=r[j] {return end;}
            } else {
                let t0=(-r[j]-p[j])/delta[j];
                let t1=(r[j]-p[j])/delta[j];
                if min(t0,t1)>depth {axis=j;depth=min(t0,t1);}
                leave=min(leave,max(t0,t1));
            }
        }
        if depth<0. || leave<depth {return end;}
    }
    var result=end;
    let side=select(q[axis],p[axis],depth>=0.);
    result[axis]=center[axis]+select(-r[axis],r[axis],side>=0.);
    return result;
}
fn plant_capsule(start:vec3<f32>,end:vec3<f32>,a:vec3<f32>,b:vec3<f32>,r:f32)->vec3<f32>{
    if any(min(start,end)>max(a,b)+vec3<f32>(r)) || any(max(start,end)<min(a,b)-vec3<f32>(r)) {return end;}
    let ab=b-a;
    let d=end-start;
    let inv=1./max(dot(ab,ab),1e-10);
    let start_offset=start-a;
    let radial=start_offset-ab*clamp(dot(start_offset,ab)*inv,0.,1.);
    if dot(radial,radial)<r*r {
        let q=end-a;
        let offset=q-ab*clamp(dot(q,ab)*inv,0.,1.);
        let len=length(offset);
        if len>=r {return end;}
        let n=select(vec3<f32>(1.,0.,0.),offset/max(len,1e-6),len>1e-6);
        return end+n*(r-len);
    }
    // Find the nearest pair of points on the two finite segments.
    let perp=d-ab*(dot(d,ab)*inv);
    let t=clamp(-dot(start_offset,perp)/max(dot(perp,perp),1e-10),0.,1.);
    let closest=a+ab*clamp(dot(start_offset+t*d,ab)*inv,0.,1.);
    let inv_d=1./max(dot(d,d),1e-10);
    let along=clamp(dot(closest-start,d)*inv_d,0.,1.);
    let diff=start+d*along-closest;
    if dot(diff,diff)>=r*r {return end;}
    let foot=dot(closest-start,d)*inv_d;
    let miss=start+d*foot-closest;
    let enter=max(0.,foot-sqrt(max(0.,(r*r-dot(miss,miss))*inv_d)));
    let hit=start_offset+d*enter;
    let normal=hit-ab*clamp(dot(hit,ab)*inv,0.,1.);
    let n=normal/max(length(normal),1e-6);
    return end+n*max(0.,r+max(dot(a-end,n),dot(b-end,n)));
}
fn plant_boundary(start:vec3<f32>,end:vec3<f32>)->vec3<f32>{
    let first=globals.contact_body[0];
    if first.w==0. || any(min(start,end)>vec3<f32>(0.85,2.2,0.85))
        || any(max(start,end)<vec3<f32>(-0.85,-0.15,-0.85)) {return end;}
    if first.w<0. {return plant_box(start,end,first.xyz);}
    var result=end;
    // Resolve overlap at joints after the first swept pass.
    var origin=start;
    for(var pass_idx=0u;pass_idx<3u;pass_idx++){
        let before=result;
        for(var k=0u;k<32u;k+=2u){
            let part=globals.contact_body[k];
            result=plant_capsule(origin,result,part.xyz,globals.contact_body[k+1u].xyz,part.w+0.016);
        }
        if all(before==result) {break;}
        origin=result;
    }
    return result;
}
fn shared_world(i: StaticInstance, p: vec3<f32>) -> vec3<f32> {
    let world=(mat4x4<f32>(i.x, i.y, i.z, i.translation) * vec4<f32>(p,1.0)).xyz;
    let moved=plant_sway(i,p,world);
    if globals.contact[1].y>0.0 && all(min(world,moved)<vec3<f32>(2.3)) && all(max(world,moved)>vec3<f32>(-2.3)) {
        let response=u32(materials.items[i.material].wind2.w);
        let gain=f32(response&255u)/255.0;
        if gain>0.0 {
            let fast=f32(response>>8u)/255.0;
            let base=materials.items[i.material].wind0.xyz;
            let reach=length(p.xz-base.xz)*length(i.y.xyz);
            let flex=smoothstep(0.40,1.10,reach)*smoothstep(0.0,0.25,(p.y-base.y)*length(i.y.xyz));
            let field_load=plant_contact(moved,fast).xyz*gain;
            return plant_boundary(world,moved+field_load*flex);
        }
    }
    return moved;
}
// Use the posed smooth normal for both the visible cap and its shadow.
// The wind and contact pose carries the snow without another geometry pass.
fn branch_cap(i:StaticInstance,p:vec3<f32>,n:vec3<f32>,world:vec3<f32>)->vec3<f32> {
    let layer=globals.crown;
    if layer.w<=0. || materials.items[i.material].detail_domain.w!=2. {return world;}
    let m=mat3x3<f32>(i.x.xyz,i.y.xyz,i.z.xyz);
    let support=smoothstep(0.06,0.76,dot(normalize(m*n),layer.xyz));
    let lift=layer.w*support*mix(0.68,1.,foliage_light(p,i.material));
    return world+layer.xyz*lift;
}
fn shared_cap(i:StaticInstance,p:vec3<f32>,n:vec3<f32>)->vec3<f32> {
    return branch_cap(i,p,n,shared_world(i,p));
}
// Generated wood and shoots share a binding in the source tree, including
// shadow geometry. A pose is an affine rotation about the sampled section.
@group(0) @binding(19) var beam_frames:texture_2d<f32>;
struct BeamVertex {world:vec3<f32>, rotation:vec4<f32>};
fn beam_rotate(q:vec4<f32>,p:vec3<f32>)->vec3<f32>{
    let t=2.0*cross(q.xyz,p);
    return p+q.w*t+cross(q.xyz,t);
}
fn beam_fetch(j:u32,component:u32)->vec4<f32>{
    return textureLoad(beam_frames,vec2<i32>(i32((j%512u)*2u+component),i32(j/512u)),0);
}
fn beam_vertex(i:StaticInstance,p:vec3<f32>,base:u32,code:u32)->BeamVertex{
    var out:BeamVertex;
    out.rotation=vec4<f32>(0.,0.,0.,1.);
    if base==0u || code==0u {
        out.world=shared_world(i,p);
        return out;
    }
    let j=base+(code&1048575u)-2u;
    let t=f32(code>>20u)/4095.;
    let a=beam_fetch(j,0u);let b=beam_fetch(j+1u,0u);
    let u=beam_fetch(j,1u);let v=beam_fetch(j+1u,1u);
    let m=mat3x3<f32>(i.x.xyz,i.y.xyz,i.z.xyz);
    let rest=i.translation.xyz+m*p;
    let sway=plant_sway(i,p,rest);
    // Uniform-scale instances. Apply only the residual bend in tree space.
    let w=p+transpose(m)*(sway-rest)/max(dot(i.y.xyz,i.y.xyz),1e-12);
    let delta=mix((beam_rotate(a,w)-w)+u.xyz,(beam_rotate(b,w)-w)+v.xyz,t);
    let rot=normalize(mix(a,select(-b,b,dot(a,b)>=0.),t));
    let weight=u.w;
    out.rotation=normalize(mix(out.rotation,select(-rot,rot,rot.w>=0.),weight));
    var moved=sway+(m*delta)*weight;
    if globals.contact[1].y>0. && (u32(materials.items[i.material].wind2.w)&255u)>0u{
        // Bound joints already resolve the path. Project residual overlap only.
        moved=plant_boundary(moved,moved);
    }
    out.world=moved;
    return out;
}
// See planet::hydrography::bed_vertex. Decode before raster interpolation.
fn channel_layers(packed:f32)->vec4<f32> {
    let v=u32(-packed-4.);
    return vec4<f32>(f32(v&127u)/127.,f32((v>>7u)&127u)/127.,f32((v>>14u)&127u)/127.,f32(v>>21u));
}
@vertex fn vs_shared(@location(0) position: vec3<f32>, @location(1) normal: vec3<f32>, @location(2) color: vec3<f32>,
    @location(3) rest: vec3<f32>, @location(4) material: u32, @location(5) weights: vec3<f32>, i: StaticInstance) -> VertexOut {
    var out: VertexOut;
    out.world=shared_cap(i,position,normal);
    out.clip = globals.view_projection * vec4<f32>(out.world,1.0);
    out.normal = normalize(mat3x3<f32>(i.x.xyz,i.y.xyz,i.z.xyz) * normal);
    out.color = color*i.tint.xyz*foliage_light(position,i.material); out.rest = rest; out.material = i.material; out.material_projection_weights = weights;
    if weights.x<=-8388616. {
        out.chart0=vec4<f32>(1.,1.,0.,4.+(-weights.x-8388616.));
        out.chart1=vec4<f32>(position,0.);
        if weights.z>=2. {
            out.material_projection_weights.z=(floor(weights.z)-2.)/255.;
            out.chart1.w=fract(weights.z)*2.;
        }
    } else if weights.x<=-4. {out.chart0=channel_layers(weights.x);}
    return surface_vertex(out);
}
fn shared_shadow(normal:vec3<f32>, position: vec3<f32>, rest: vec3<f32>, material: u32, i: StaticInstance) -> ShadowOut {
    var out: ShadowOut;
    out.clip = globals.shadow_projection * vec4<f32>(shared_cap(i,position,normal),1.0);
    out.rest = rest; out.material = material;
    return out;
}
@vertex fn vs_shared_shadow(@location(1) normal:vec3<f32>, @location(0) position: vec3<f32>, @location(3) rest: vec3<f32>, @location(4) material: u32, i: StaticInstance) -> ShadowOut {
    return shared_shadow(normal,position, rest, i.material, i);
}
@vertex fn vs_shared_shadow_compact(@location(1) normal:vec3<f32>, @location(0) position: vec3<f32>, @location(3) rest: vec3<f32>, i: StaticInstance) -> ShadowOut {
    return shared_shadow(normal,position, rest, i.material, i);
}
@vertex fn vs_shared_shadow_minimal(@location(1) normal:vec3<f32>, @location(0) position: vec3<f32>, i: StaticInstance) -> ShadowOut {
    return shared_shadow(normal,position, position, i.material, i);
}
// Static shared vertices have white tint and one material per asset. Keep those
// values once per instance instead of repeating16 bytes at every vertex.
@vertex fn vs_shared_compact(@location(0) position: vec3<f32>, @location(1) normal: vec3<f32>,
    @location(3) rest: vec3<f32>, @location(5) weights: vec3<f32>, i: StaticInstance) -> VertexOut {
    var out: VertexOut;
    out.world=shared_cap(i,position,normal);
    out.clip = globals.view_projection * vec4<f32>(out.world,1.0);
    out.normal = normalize(mat3x3<f32>(i.x.xyz,i.y.xyz,i.z.xyz) * normal);
    out.color = i.tint*foliage_light(position,i.material); out.rest = rest; out.material = i.material; out.material_projection_weights = weights;
    if weights.x<=-8388616. {
        out.chart0=vec4<f32>(1.,1.,0.,4.+(-weights.x-8388616.));
        out.chart1=vec4<f32>(position,0.);
        if weights.z>=2. {
            out.material_projection_weights.z=(floor(weights.z)-2.)/255.;
            out.chart1.w=fract(weights.z)*2.;
        }
    } else if weights.x<=-4. {out.chart0=channel_layers(weights.x);}
    return surface_vertex(out);
}
@vertex fn vs_shared_distant(@location(0) position: vec3<f32>, i: StaticInstance) -> DistantOut {
    var out: DistantOut;
    out.world = shared_world(i,position); out.clip = globals.view_projection*vec4<f32>(out.world,1.0);
    out.color = i.tint.xyz*foliage_light(position,i.material); return out;
}

@vertex fn vs_shared_anatomy(@location(0) position:vec3<f32>,@location(1) normal:vec3<f32>,
    @location(3) rest:vec3<f32>,@location(5) weights:vec3<f32>,
    @location(12) chart0:vec4<f32>,@location(13) chart1:vec4<f32>,@location(14) chart2:vec4<f32>,
    @location(15) blend:vec4<f32>,@location(2) last:vec4<f32>,@location(4) evolution:vec4<f32>,i:StaticInstance)->VertexOut {
    var out:VertexOut;
    out.world=shared_cap(i,position,normal);out.clip=globals.view_projection*vec4<f32>(out.world,1.);
    out.normal=normalize(mat3x3<f32>(i.x.xyz,i.y.xyz,i.z.xyz)*normal);
    out.color=i.tint*foliage_light(position,i.material);out.material=i.material;out.rest=rest;out.material_projection_weights=weights;
    out.chart0=chart0;out.chart1=chart1;out.chart2=chart2;out.chart_weights=blend;out.chart_last=last;out.chart_evolution=evolution;
    return out;
}

// Keep the main clip coordinates (including its near/far clipping). Only the
// depth stored by the auxiliary pass is reversed; this cannot add near-plane
// coverage that the actual surface does not have.
struct OcclusionOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) eye_depth: f32,
    @location(1) world: vec3<f32>,
};
fn occlusion_point(world:vec3<f32>)->OcclusionOut {
    var out: OcclusionOut;
    out.clip = globals.view_projection * vec4<f32>(world,1.0);
    out.eye_depth = out.clip.w;
    out.world = world;
    return out;
}
@vertex fn vs_shared_occlusion(@location(0) position:vec3<f32>, @location(1) normal:vec3<f32>, i:StaticInstance)->OcclusionOut {
    return occlusion_point(shared_cap(i,position,normal));
}
@vertex fn vs_distant_occlusion(@location(0) position:vec3<f32>, i:StaticInstance)->OcclusionOut {
    return occlusion_point(shared_world(i,position));
}
@fragment fn fs_occlusion(in: OcclusionOut) -> @builtin(frag_depth) f32 {
    if outside_horizon(in.world) { discard; }
    return globals.view_position.w / in.eye_depth;
}

@vertex fn vs_occlusion(@location(0) position: vec3<f32>) -> OcclusionOut {
    var out: OcclusionOut;
    out.clip = globals.view_projection * vec4<f32>(position,1.0);
    out.eye_depth = out.clip.w;
    out.world = position;
    return out;
}
struct CoverageDepthOut {
    @builtin(position) clip:vec4<f32>,
    @location(0) rest:vec3<f32>,
    @location(1) @interpolate(flat) material:u32,
    @location(2) eye_depth:f32,
    @location(3) world:vec3<f32>,
};
fn coverage_depth(normal:vec3<f32>,position:vec3<f32>,rest:vec3<f32>,i:StaticInstance)->CoverageDepthOut{
    var out:CoverageDepthOut;
    out.world=shared_cap(i,position,normal);
    out.clip=globals.view_projection*vec4<f32>(out.world,1.0);
    out.rest=rest;out.material=i.material;out.eye_depth=out.clip.w;
    return out;
}
@vertex fn vs_shared_coverage_depth(@location(1) normal:vec3<f32>, @location(0) position:vec3<f32>,@location(3) rest:vec3<f32>,i:StaticInstance)->CoverageDepthOut{
    return coverage_depth(normal,position,rest,i);
}
@vertex fn vs_shared_position_depth(@location(1) normal:vec3<f32>, @location(0) position:vec3<f32>,i:StaticInstance)->CoverageDepthOut{
    return coverage_depth(normal,position,position,i);
}
@fragment fn fs_coverage_depth(in:CoverageDepthOut)->@builtin(frag_depth) f32{
    let material=materials.items[in.material];
    let opacity=surface_opacity(in.rest,material);
    if outside_horizon(in.world) {discard;}
    if material.surface.x>=2.0 || (material.surface.x==1.0 && opacity<material.surface.z){discard;}
    return globals.view_position.w/in.eye_depth;
}

// Material eligibility is validated before upload. Retain full-precision position
// and normal; no procedural coordinate or projection weight is consumed here.
@vertex fn vs_shared_minimal(@location(0) position: vec3<f32>, @location(1) normal:vec3<f32>, i:StaticInstance) -> VertexOut {
    var out:VertexOut;
    out.world=shared_cap(i,position,normal);
    out.clip=globals.view_projection * vec4<f32>(out.world,1.0);
    out.normal=normalize(mat3x3<f32>(i.x.xyz,i.y.xyz,i.z.xyz)*normal);
    out.color=i.tint*foliage_light(position,i.material); out.material=i.material;
    out.rest=vec3<f32>(0.0); out.material_projection_weights=vec3<f32>(0.0);
    return out;
}

// Same full procedural material; only redundant static coordinates are reconstructed.
@vertex fn vs_shared_position_coordinates(@location(0) position: vec3<f32>, @location(1) normal:vec3<f32>, i:StaticInstance) -> VertexOut {
    var out:VertexOut;
    out.world=shared_cap(i,position,normal);
    out.clip=globals.view_projection * vec4<f32>(out.world,1.0);
    out.normal=normalize(mat3x3<f32>(i.x.xyz,i.y.xyz,i.z.xyz)*normal);
    out.color=i.tint*foliage_light(position,i.material); out.material=i.material;
    out.rest=position; out.material_projection_weights=abs(normal);
    return out;
}

// All tiles share the same split geocentric coordinates and observer constants.
// Subtract before rescaling: close border vertices reconstruct bit-identically.
fn planet_vertex(high:vec3<f32>,normal:vec3<f32>,low:vec3<f32>,rest:vec3<f32>,weights:vec3<f32>,i:StaticInstance)->VertexOut {
    let axes=mat3x3<f32>(globals.planet_axis0.xyz,globals.planet_axis1.xyz,globals.planet_axis2.xyz);
    let delta=(high-globals.planet_eye_high.xyz)+(low-globals.planet_eye_low.xyz);
    var out:VertexOut;
    out.world=axes*(delta*globals.planet_radial.w);
    out.clip=globals.view_projection*vec4<f32>(out.world,1.0);
    out.normal=normalize(axes*normal);
    out.color=i.tint;out.rest=rest;out.material=i.material;out.material_projection_weights=weights;
    return surface_vertex(out);
}

// No projection weights are fetched when the material has no detail channel.
@vertex fn vs_shared_planet_compact(@location(0) high:vec3<f32>,@location(1) normal:vec3<f32>,
    @location(3) low:vec3<f32>,@location(5) rest:vec3<f32>,i:StaticInstance)->VertexOut {
    return planet_vertex(high,normal,low,rest,vec3<f32>(0.0),i);
}

@vertex fn vs_shared_planet(@location(0) high:vec3<f32>,@location(1) normal:vec3<f32>,
    @location(3) low:vec3<f32>,@location(5) rest:vec3<f32>,@location(12) weights:vec3<f32>,i:StaticInstance)->VertexOut {
    return planet_vertex(high,normal,low,rest,weights,i);
}
