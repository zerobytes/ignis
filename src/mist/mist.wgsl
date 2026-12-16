// Camera frustum cache of cumulative in-scattered radiance and 1 - transmission.
// Source coordinates, plume trajectories and humidity masks remain world-space.
struct Params {
    eye:vec4f, right:vec4f, up:vec4f, forward:vec4f, depth:vec4f,
    sun:vec4f, light:vec4f, grid:vec4f, fog:vec4f, climate:vec4f,
    bank:vec4f, breeze:vec4f,
}
struct Medium {
    center:vec4f, radius:vec4f, color:vec4f, optics:vec4f, motion:vec4f,
    low:vec4f, high:vec4f, path:array<vec4f,13>, flow:array<vec4f,27>,
}
@group(0) @binding(0) var<uniform> u:Params;
@group(0) @binding(1) var<storage,read> zones:array<Medium>;
@group(0) @binding(2) var<storage,read> ground:array<vec4f>;
@group(0) @binding(3) var volume:texture_storage_3d<rgba16float,write>;
@group(0) @binding(4) var integrated:texture_3d<f32>;
@group(0) @binding(5) var linear_sampler:sampler;
@group(0) @binding(6) var surface_depth:texture_depth_2d;

fn hash(v:vec3i)->f32 {
    let q=bitcast<vec3u>(v);
    var h=q.x*1597334677u+q.y*3812015801u+q.z*2798796415u;
    h=(h^(h>>16u))*2246822519u;
    return f32(h^(h>>13u))*2.3283064e-10;
}
fn noise(p:vec3f)->f32 {
    let a=vec3i(floor(p));
    let f=fract(p);
    let t=f*f*(3.-2.*f);
    return mix(
        mix(mix(hash(a),hash(a+vec3i(1,0,0)),t.x),
            mix(hash(a+vec3i(0,1,0)),hash(a+vec3i(1,1,0)),t.x),t.y),
        mix(mix(hash(a+vec3i(0,0,1)),hash(a+vec3i(1,0,1)),t.x),
            mix(hash(a+vec3i(0,1,1)),hash(a+vec3i(1,1,1)),t.x),t.y),t.z);
}
// Two overlapping backtraces reset at zero weight, so wind changes cannot
// accumulate texture distortion with world age.
fn wisps(p:vec3f,v:vec3f,scale:f32,variation:f32)->f32 {
    if variation<=0. {return 1.;}
    let a=u.depth.z/6.;
    let b=fract(a+0.5);
    let x=(p-v*(6.*a-3.))/scale;
    let y=(p-v*(6.*b-3.))/scale;
    let n=mix(noise(y)+0.38*noise(y*2.9),noise(x)+0.38*noise(x*2.9),1.-abs(2.*a-1.));
    return mix(1.,smoothstep(0.2,1.17,n)*1.9,variation);
}
fn flow_plane(i:u32,j:u32,t:vec2f)->vec3f {
    return mix(mix(zones[i].flow[j].xyz,zones[i].flow[j+1u].xyz,t.x),
        mix(zones[i].flow[j+3u].xyz,zones[i].flow[j+4u].xyz,t.x),t.y);
}
fn velocity(i:u32,p:vec3f)->vec3f{
    let span=0.3*(zones[i].high.xyz-zones[i].low.xyz);
    let q=clamp((p-zones[i].center.xyz)/max(span,vec3f(0.001))+1.,vec3f(0.),vec3f(2.));
    let a=min(vec3u(q),vec3u(1));
    let t=q-vec3f(a);
    let j=a.x+3u*a.y+9u*a.z;
    return mix(flow_plane(i,j,t.xy),flow_plane(i,j+9u,t.xy),t.z);
}
// Saturation ratio from a temperature difference (reduced Magnus model).
fn condensed(vapor:f32,h:f32,speed:f32)->f32 {
    let t=u.climate.y;
    let cold=clamp(t-u.climate.z-u.climate.w*0.001*h,-75.,80.);
    let ratio=exp(17.625*(t/(243.04+t)-cold/(243.04+cold)));
    let saturation=(u.climate.x+0.13*vapor)*ratio;
    return smoothstep(0.98,1.21,saturation)/(1.+u.light.w*speed);
}
fn environmental(p:vec3f)->vec4f {
    let uv=(p.xz-u.grid.xy)/u.grid.z;
    if any(uv<vec2f(0.)) || any(uv>=vec2f(u.grid.w-1.)) {return vec4f(0.);}
    let a=vec2u(uv);
    let t=fract(uv);
    let n=u32(u.grid.w);
    let j=a.x+n*a.y;
    let e=mix(mix(ground[j],ground[j+1u],t.x),mix(ground[j+n],ground[j+n+1u],t.x),t.y);
    if e.y+e.z<=0. {return vec4f(0.);}
    let h=e.x/max(0.00001,e.w);
    let y=(p.y-h)/u.bank.x;
    if y< -0.18 || y>1. {return vec4f(0.);}
    let falloff=smoothstep(-0.18,0.02,y)*(1.-smoothstep(0.03,1.,y));
    var air=vec3f(0.);
    if u.breeze.w>0. {
        let q=uv/u.breeze.y;
        let b=vec2u(q);
        let f=fract(q);
        let side=u32(u.breeze.x);
        let r=u32(u.breeze.z)+b.x+side*b.y;
        air=mix(mix(ground[r],ground[r+1u],f.x),mix(ground[r+side],ground[r+side+1u],f.x),f.y).xyz;
    }
    let density=(e.y*condensed(e.y,h,length(air))+e.z)*falloff*u.fog.w*
        wisps(p,air*u.bank.w,u.bank.z,u.bank.y);
    return vec4f(u.fog.xyz*density,density);
}
fn shape(i:u32,p:vec3f,r:vec3f)->f32{
    let m=zones[i].motion;
    let q=vec3f(m.y*p.x+m.x*p.z,p.y,m.y*p.z-m.x*p.x)/r;
    let d=select(max(max(abs(q.x),abs(q.z)),abs(q.y)),length(q),zones[i].radius.w>0.);
    return 1.-smoothstep(1.-zones[i].optics.x,1.,d);
}
fn envelope(i:u32,p:vec3f)->f32{
    let spread=zones[i].motion.z;
    if spread<0. {return shape(i,p-zones[i].center.xyz,zones[i].radius.xyz)*zones[i].low.w;}
    var value=0.;
    var a=zones[i].path[0];
    for(var k=1u;k<13u;k++){
        let b=zones[i].path[k];
        let line=b.xyz-a.xyz;
        let t=clamp(dot(p-a.xyz,line)/max(dot(line,line),0.000001),0.,1.);
        let at=mix(a,b,t);
        let r=zones[i].radius.xyz+spread*(f32(k-1u)+t)/12.;
        value=max(value,at.w*shape(i,p-at.xyz,r));
        a=b;
    }
    return value;
}
fn medium_at(p:vec3f)->vec4f{
    var total=vec4f(0.);
    if u.grid.w>0. {total=environmental(p);}
    for(var i=0u;i<u32(u.forward.w);i++){
        if any(p<zones[i].low.xyz) || any(p>zones[i].high.xyz) {continue;}
        var w=envelope(i,p);
        if w<=0. {continue;}
        let mode=u32(zones[i].center.w);
        let optical=zones[i].optics;
        let color=zones[i].color;
        let scatter=color.xyz*optical.w;
        let air=velocity(i,p);
        let vapor=zones[i].motion.w;
        if vapor>=0. {w*=vapor*condensed(vapor,p.y,length(air));}
        let mask=min(w,1.);
        switch mode {
            case 2u: {total*=mix(1.,color.w,mask);}
            case 3u: {total*=1.-mask;}
            case 4u: {total*=mix(1.,min(1.,color.w/max(0.000001,total.w)),mask);}
            case 5u: {total=vec4f(mix(total.xyz,scatter*total.w,mask),total.w);}
            default: {
                let k=color.w*wisps(p,air,optical.z,optical.y);
                if mode==1u {total*=1.-mask;}
                total+=vec4f(scatter,1.)*(w*k);
            }
        }
    }
    return total;
}
@compute @workgroup_size(8,8,1)
fn integrate(@builtin(global_invocation_id) id:vec3u) {
    let n=textureDimensions(volume);
    if any(id.xy>=n.xy){return;}
    let xy=(vec2f(id.xy)+0.5)/vec2f(n.xy)*2.-1.;
    let ray=u.forward.xyz+u.right.xyz*xy.x-u.up.xyz*xy.y;
    let dl=length(ray);
    let cos_theta=dot(ray/dl,u.sun.xyz);
    let phase=0.58+0.85*pow(max(0.,cos_theta),8.);
    let lighting=vec3f(u.sun.w)+phase*u.light.xyz;
    var sum=vec4f(0.);
    var start=0.;
    textureStore(volume,vec3u(id.xy,0),sum);
    for(var k=1u;k<n.z;k++){
        let t=f32(k)/f32(n.z-1u);
        let end=u.eye.w*t*t;
        if sum.w<0.9995{
            let p=u.eye.xyz+ray*((start+end)*0.5);
            let m=medium_at(p);
            if m.w>0.000001{
                let alpha=1.-exp(-m.w*dl*(end-start));
                sum+=vec4f(lighting*m.xyz/m.w,1.)*((1.-sum.w)*alpha);
            }
        }
        textureStore(volume,vec3u(id.xy,k),sum);
        start=end;
    }
}
@vertex fn vs(@builtin(vertex_index) i:u32)->@builtin(position) vec4f{
    let xy=vec2f(f32((i<<1u)&2u),f32(i&2u));
    return vec4f(xy*2.-1.,0.,1.);
}
@fragment fn fs(@builtin(position) p:vec4f)->@location(0) vec4f{
    let depth=textureLoad(surface_depth,vec2i(p.xy),0);
    let z=u.depth.y/(u.depth.x-depth);
    let f=sqrt(clamp(z/u.eye.w,0.,1.));
    let w=(0.5+f*(u.depth.w-1.))/u.depth.w;
    return textureSampleLevel(integrated,linear_sampler,vec3f(p.xy/vec2f(u.right.w,u.up.w),w),0.);
}
