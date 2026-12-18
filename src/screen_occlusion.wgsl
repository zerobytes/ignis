const DISK=array<vec2<f32>,24>(
    vec2<f32>(0.144337567,0.000000000),
    vec2<f32>(-0.184342220,0.168872574),
    vec2<f32>(0.028216531,-0.321512821),
    vec2<f32>(0.232351428,0.303061293),
    vec2<f32>(-0.426393447,-0.075422997),
    vec2<f32>(0.403917096,-0.256938993),
    vec2<f32>(-0.135102365,0.502574059),
    vec2<f32>(-0.257654859,-0.496098754),
    vec2<f32>(0.559007984,0.204148820),
    vec2<f32>(-0.581554660,0.240057308),
    vec2<f32>(0.280347776,-0.599086909),
    vec2<f32>(0.207169872,0.660490205),
    vec2<f32>(-0.624412405,-0.361859755),
    vec2<f32>(0.732506831,-0.161039569),
    vec2<f32>(-0.447037518,0.635864863),
    vec2<f32>(-0.103276014,-0.796973901),
    vec2<f32>(0.634013451,0.534347213),
    vec2<f32>(-0.853183369,0.035281807),
    vec2<f32>(0.622331776,-0.619303232),
    vec2<f32>(-0.041636411,0.900425682),
    vec2<f32>(-0.592150676,-0.709594422),
    vec2<f32>(0.938032059,0.126210892),
    vec2<f32>(-0.794792670,0.552996032),
    vec2<f32>(0.217183078,-0.965400527)
);
struct Params { inverse_vp:mat4x4<f32>, vp:mat4x4<f32>, eye_radius:vec4<f32>, size_focal_strength:vec4<f32>, tuning:vec4<f32>, light:vec4<f32> };
@group(0) @binding(0) var source:texture_2d<f32>;
@group(0) @binding(1) var depths:texture_depth_2d;
@group(0) @binding(2) var<uniform> p:Params;
@group(0) @binding(3) var mask:texture_2d<f32>;
@vertex fn vs_main(@builtin(vertex_index) i:u32)->@builtin(position) vec4<f32> {
    let xy=vec2<f32>(f32((i<<1u)&2u),f32(i&2u));return vec4<f32>(xy*2.0-1.0,0.,1.);
}
fn point(pixel:vec2<i32>)->vec4<f32> {
    let size=vec2<i32>(p.size_focal_strength.xy);
    if any(pixel<vec2<i32>(0)) || any(pixel>=size) {return vec4<f32>(0.);}
    let z=textureLoad(depths,pixel,0);
    if z>=0.9999999 {return vec4<f32>(0.);}
    let uv=(vec2<f32>(pixel)+vec2<f32>(0.5))/p.size_focal_strength.xy;
    let h=p.inverse_vp*vec4<f32>(uv.x*2.-1.,1.-uv.y*2.,z,1.);
    return vec4<f32>(h.xyz/h.w,1.);
}
// World distance between two adjacent depth values at this pixel. Far away a
// forward depth buffer stores the ground in visible steps; occlusion read off
// those steps draws stripes along the slopes, so it fades out where the steps
// grow toward the sampling radius.
fn depth_step(pixel:vec2<i32>,center:vec3<f32>)->f32 {
    let z=textureLoad(depths,pixel,0);
    let uv=(vec2<f32>(pixel)+vec2<f32>(0.5))/p.size_focal_strength.xy;
    let h=p.inverse_vp*vec4<f32>(uv.x*2.-1.,1.-uv.y*2.,min(z+2.4e-7,1.),1.);
    return length(h.xyz/h.w-center);
}
fn neighbour_delta(at:vec2<i32>,axis:vec2<i32>,center:vec3<f32>)->vec3<f32> {
    let a=point(at+axis);let b=point(at-axis);
    let da=a.xyz-center;let db=center-b.xyz;
    if a.w==0. {return db;} if b.w==0. {return da;}
    return select(db,da,dot(da,da)<dot(db,db));
}
// Trace only the contact neighbourhood. A fixed world-space stride used to
// jump hundreds of pixels at walking height. A single visible blade there
// could cast a disconnected, full-strength copy of itself on the ground.
const CONTACT_OFFSETS = array<f32, 6>(2., 4., 7., 11., 16., 22.);
fn contact_visibility(center:vec3<f32>, normal:vec3<f32>, pixel:f32, uncertainty:f32)->f32 {
    let facing=dot(normal,p.light.xyz);
    if facing<=0. {return 1.;}
    // Scale both the normal bias and the depth tolerance with the receiver.
    // Keep a metric upper bound at distance; fade before depth quantisation
    // alone can use up the entire thickness window.
    let stride=min(pixel,2.*p.eye_radius.w/CONTACT_OFFSETS[5]);
    let bias=max(uncertainty,min(0.03,stride));
    let thickness=min(p.light.w,12.*stride);
    if thickness<=bias*2. {return 1.;}
    let start=center+normal*bias;
    let origin_clip=p.vp*vec4<f32>(start,1.);
    let dir_clip=p.vp*vec4<f32>(p.light.xyz*stride,0.);
    var previous=0.;
    var support=0.;
    for(var i=0u;i<6u;i+=1u) {
        let t=CONTACT_OFFSETS[i];
        let clip=origin_clip+dir_clip*t;
        if clip.w<=0. {break;}
        let uv=vec2<f32>(0.5,-0.5)*(clip.xy/clip.w)+0.5;
        if any(uv<vec2<f32>(0.)) || any(uv>=vec2<f32>(1.)) {break;}
        let q=point(vec2<i32>(uv*p.size_focal_strength.xy));
        var hit=0.;
        if q.w>0. {
            let test=start+p.light.xyz*(stride*t);
            let gap=dot(test-q.xyz,normalize(test-p.eye_radius.xyz));
            hit=smoothstep(bias,2.*bias,gap)*(1.-smoothstep(0.65*thickness,thickness,gap));
        }
        // Adjacent samples must agree. Missing depth breaks a run. A smooth
        // peak keeps contact on solid blockers without stacking opacity.
        let pair=min(previous,hit)*(1.-smoothstep(7.,26.,t));
        support=max(support,pair);
        previous=hit;
    }
    return 1.-0.65*support*smoothstep(0.,0.18,facing)*smoothstep(2.*bias,4.*bias,thickness);
}
fn visibility_at(at:vec2<i32>)->f32 {
    let center=point(at);
    if center.w==0. || (p.size_focal_strength.w<=0. && p.tuning.w<=0.) {return 1.;}
    let dx=neighbour_delta(at,vec2<i32>(1,0),center.xyz);
    let dy=neighbour_delta(at,vec2<i32>(0,1),center.xyz);
    let cross_n=cross(dx,dy);
    if dot(cross_n,cross_n)<1e-16 {return 1.;}
    var normal=normalize(cross_n);let toward=p.eye_radius.xyz-center.xyz;
    if dot(normal,toward)<0. {normal=-normal;}
    let radius=p.eye_radius.w;
    let projected_pixels=p.size_focal_strength.z*radius/max(length(toward),0.01);
    if projected_pixels<1. {return 1.;}
    let pixels=clamp(projected_pixels,2.,p.tuning.z);
    let step=depth_step(at,center.xyz);
    let resolved=1.-smoothstep(radius*0.01,radius*0.05,step);
    if resolved<=0. {return 1.;}
    var sum=0.;var weight=0.;
    if p.size_focal_strength.w>0. {
    // Every mask texel takes the whole disk: alternating half disks between
    // neighbouring texels left a checker the upsample could not hide.
    for(var i=0u;i<24u;i+=1u) {
        let offset=vec2<i32>(round(DISK[i]*pixels));
        if all(offset==vec2<i32>(0)) {continue;}
        let q=point(at+offset);
        if q.w==0. {continue;}
        let delta=q.xyz-center.xyz;let distance=length(delta);
        if distance<0.0001 || distance>=radius {continue;}
        // Rises smaller than a few depth steps are the buffer's own stairs.
        let rise=max(0.,dot(normal,delta)-step*4.);
        let hemisphere=max(0.,rise/distance-p.tuning.x);
        // Metric falloff suppresses distant foreground silhouettes and sky borders.
        let falloff=1.-smoothstep(radius*0.2,radius,distance);
        sum+=hemisphere*falloff;weight+=1.;
    }
    }
    let obscurance=clamp(sum/max(weight,4.)*2.5,0.,0.95)*resolved;
    let visibility=max(p.tuning.y,pow(1.-obscurance,p.size_focal_strength.w));
    var contact=1.;
    if p.tuning.w>0. && projected_pixels>=4. {
        contact=contact_visibility(center.xyz,normal,radius/projected_pixels,step*2.);
    }
    return visibility*mix(1.,contact,p.tuning.w);
}
@fragment fn fs_main(@builtin(position) frag:vec4<f32>)->@location(0) vec4<f32> {
    let mask_size=ceil(p.size_focal_strength.xy*0.5);
    let full_pixel=vec2<i32>(frag.xy/mask_size*p.size_focal_strength.xy);
    return vec4<f32>(visibility_at(full_pixel),0.,0.,1.);
}
@fragment fn fs_composite(@builtin(position) frag:vec4<f32>)->@location(0) vec4<f32> {
    let at=vec2<i32>(frag.xy);let color=textureLoad(source,at,0);let center=point(at);
    if center.w==0. {return color;}
    let mask_size=vec2<i32>(textureDimensions(mask));
    let coordinate=(vec2<f32>(at)+vec2<f32>(0.5))/p.size_focal_strength.xy*vec2<f32>(mask_size)-vec2<f32>(0.5);
    let base=vec2<i32>(floor(coordinate));let fraction=fract(coordinate);
    // If all four values are clear, every valid weighted average is one.
    // Invalid neighbours still contribute zero weight at the image edges.
    let lo=max(base,vec2<i32>(0));
    let hi=min(base+vec2<i32>(1),mask_size-vec2<i32>(1));
    let taps=vec4<f32>(textureLoad(mask,lo,0).r,textureLoad(mask,vec2<i32>(hi.x,lo.y),0).r,
        textureLoad(mask,vec2<i32>(lo.x,hi.y),0).r,textureLoad(mask,hi,0).r);
    if all(taps==vec4<f32>(1.)) {return color;}
    let tolerance=max(0.025,length(center.xyz-p.eye_radius.xyz)/p.size_focal_strength.z*3.);
    var sum=0.;var weights=0.;
    for(var y=0;y<=1;y+=1) { for(var x=0;x<=1;x+=1) {
        let index=base+vec2<i32>(x,y);
        if any(index<vec2<i32>(0)) || any(index>=mask_size) {continue;}
        let full_pixel=vec2<i32>((vec2<f32>(index)+vec2<f32>(0.5))/vec2<f32>(mask_size)*p.size_focal_strength.xy);
        let q=point(full_pixel);
        if q.w==0. {continue;}
        let spatial=select(1.-fraction.x,fraction.x,x==1)*select(1.-fraction.y,fraction.y,y==1);
        let weight=spatial*exp(-length(q.xyz-center.xyz)/tolerance);
        sum+=taps[y*2+x]*weight;weights+=weight;
    }}
    let visibility=select(1.,sum/max(weights,0.0001),weights>0.0001);
    return vec4<f32>(color.rgb*visibility,color.a);
}
