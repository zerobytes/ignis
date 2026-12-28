// Camera frustum cache of cumulative in-scattered radiance and 1 - transmission.
// Source coordinates, plume trajectories and humidity masks remain world-space.
struct Params {
    eye:vec4f, right:vec4f, up:vec4f, forward:vec4f, depth:vec4f,
    sun:vec4f, light:vec4f, grid:vec4f, fog:vec4f, climate:vec4f,
    bank:vec4f, breeze:vec4f, transport:vec4f, slots:array<vec4f,2>,
    clouds:vec4f, options:vec4f, solar:vec4f, shadow_projection:mat4x4f,
    across:vec4f, vertical:vec4f, toward:vec4f, origin:vec4f, previous:vec4f, wake:vec4f,
    slices:vec4f,
}
struct Medium {
    center:vec4f, radius:vec4f, color:vec4f, optics:vec4f, motion:vec4f,
    low:vec4f, high:vec4f, path:array<vec4f,13>, flow:array<vec4f,27>, bank:vec4f, detail:vec4f,
}
@group(0) @binding(0) var<uniform> u:Params;
@group(0) @binding(1) var<storage,read> zones:array<Medium>;
@group(0) @binding(2) var<storage,read> ground:array<vec4f>;
@group(0) @binding(3) var volume:texture_storage_3d<rgba16float,write>;
@group(0) @binding(4) var integrated:texture_3d<f32>;
@group(0) @binding(5) var linear_sampler:sampler;
@group(0) @binding(6) var surface_depth:texture_depth_2d;

@group(0) @binding(18) var<storage,read> air_tiles:array<vec4f>;
fn air_row(i:u32)->vec4f {return air_tiles[i];}
@group(0) @binding(11) var cloud_lut:texture_3d<f32>;
@group(0) @binding(12) var periodic:sampler;
@group(0) @binding(13) var solar_depth:texture_depth_2d;
@group(0) @binding(14) var solar_compare:sampler_comparison;
@group(0) @binding(15) var transmission:texture_3d<f32>;
@group(0) @binding(16) var last_transmission:texture_3d<f32>;
@group(0) @binding(17) var light_field:texture_storage_3d<rgba8unorm,write>;
@group(0) @binding(19) var cloud_coverage:texture_3d<f32>;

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
// Each source owns one world-locked atlas slice. RGB stores concentration at
// three levels above the ground, A carries the ground offset into integration.
// Dense layers reuse RGB for depth and two components of optical displacement.
@group(0) @binding(7) var past:texture_2d_array<f32>;
@group(0) @binding(8) var present_bank:texture_2d_array<f32>;
@group(0) @binding(9) var<storage,read> terrain:array<vec4f>;
@group(0) @binding(10) var next_bank:texture_storage_2d_array<rgba16float,write>;

fn surface(cell:vec2i,slot:u32)->vec4f {
    let c=vec2u(clamp(cell,vec2i(0),vec2i(127)));
    return terrain[c.x+128u*(c.y+128u*slot)];
}
fn bank_noise(p:vec3f)->f32 {
    // Wrap only the advected pattern, never the underlying density or terrain.
    let a=vec3i(floor(p));
    let b=(a+vec3i(1))&vec3i(255);
    let c=a&vec3i(255);
    let f=fract(p);
    let t=f*f*(3.-2.*f);
    return mix(
        mix(mix(hash(c),hash(vec3i(b.x,c.yz)),t.x),
            mix(hash(vec3i(c.x,b.y,c.z)),hash(vec3i(b.xy,c.z)),t.x),t.y),
        mix(mix(hash(vec3i(c.xy,b.z)),hash(vec3i(b.x,c.y,b.z)),t.x),
            mix(hash(vec3i(c.x,b.yz)),hash(b),t.x),t.y),t.z);
}
fn concentration(v:vec3f,h:f32)->f32 {
    let t=clamp(h*3.-0.5,0.,2.);
    return mix(mix(v.x,v.y,min(t,1.)),v.z,max(t-1.,0.));
}
@compute @workgroup_size(8,8,1)
fn advance(@builtin(global_invocation_id) id:vec3u) {
    let i=u32(u.slots[id.z/4u][id.z%4u]);
    let b=zones[i].bank;
    let d=zones[i].detail;
    let center=zones[i].center.xyz;
    let r=zones[i].radius.xyz;
    let span=zones[i].high.xz-zones[i].low.xz;
    let cell=vec2i(id.xy);
    let uv=(vec2f(id.xy)+0.5)/128.;
    let pos=zones[i].low.xz+uv*span;
    let step=span/128.;
    let ground_here=surface(cell,id.z);
    if zones[i].path[0].w<0. {
        if zones[i].path[0].y>0. {
            textureStore(next_bank,cell,i32(id.z),vec4f(zones[i].path[0].x,0.,0.,ground_here.x));
            return;
        }
        // Advect deviations from the bank's continuous mean displacement.
        // The CPU supplies velocity in m/s. The two history channels hold
        // metres, interpolated between updates without a periodic reset.
        let dt=u.transport.y;
        let current=ground_here.yz;
        let upstream=uv-current*dt/span;
        var displacement=vec2f(0.);
        if dt>0. && ground_here.x>0.001 {
            let old=textureSampleLevel(past,linear_sampler,upstream,i32(id.z),0.);
            let carry=select(0.,1.,all(upstream>=vec2f(0.)) && all(upstream<=vec2f(1.)));
            let residual=current-zones[i].flow[13].xz;
            // Relax shear along characteristics before it can fold the pattern.
            let keep=exp(-dt*mix(2.2,0.85,d.y));
            displacement=keep*(old.yz*carry+residual*dt);
        }
        textureStore(next_bank,cell,i32(id.z),vec4f(ground_here.x,displacement,ground_here.w));
        return;
    }
    let dx=surface(cell+vec2i(1,0),id.z)-surface(cell-vec2i(1,0),id.z);
    let dz=surface(cell+vec2i(0,1),id.z)-surface(cell-vec2i(0,1),id.z);
    let dt=u.transport.y;
    let optics=zones[i].optics;
    let scale=optics.z;
    let q=(pos-center.xz)/scale-d.zw;
    let curl=vec2f(bank_noise(vec3f(q,2.7)),bank_noise(vec3f(q,8.1)))-0.5;
    let warp=q+1.65*d.x*curl;
    let body=bank_noise(vec3f(warp,0.5));
    let slope=vec2f(dx.x,dz.x)/(2.*step);
    let base=shape(i,vec3f(pos.x-center.x,0.,pos.y-center.z),r)*zones[i].low.w;
    var density=vec3f(0.);
    for(var l=0u;l<3u;l++){
        let h=(f32(l)+0.5)/3.;
        let p=vec3f(pos.x,center.y+ground_here.x+(2.*h-1.)*r.y,pos.y);
        var correction=vec3f(0.);
        if all(p.xz>=u.wake.xy) && all(p.xz<u.wake.zw) {
            correction=air_column(p,0u).xyz*zones[i].flow[13].w;
        }
        let air=velocity(i,p)+correction;
        let speed=length(air.xz);
        let dir=air.xz/max(speed,0.001);
        let crosswind=vec2f(-dir.y,dir.x);
        let resistance=ground_here[l+1u];
        // Divert flow at obstructed edges. The downwind wake slows the
        // current and increases transverse shear as the wind strengthens.
        let ahead=vec2i(round(dir*2.));
        let wake=surface(cell-ahead,id.z)[l+1u];
        let blocker=surface(cell+ahead,id.z)[l+1u];
        let grad=vec2f(dx[l+1u],dz[l+1u]);
        let side=dot(grad,crosswind);
        // Where the fine field already resolves deflection, retain the
        // solid mask but fade out the coarse obstacle estimate.
        let coarse=1.-smoothstep(0.,0.2,length(correction));
        let deflect=coarse*(-side*(0.55+blocker)+wake*curl.y*d.x);
        let eddies=vec2f(-curl.y,curl.x)*d.x*(0.14+speed*0.46);
        let v=(air.xz*(0.60+0.55*h+coarse*(0.22*abs(side)-0.42*wake))+crosswind*speed*deflect+eddies
            -slope*b.w*2.)*(1.-resistance);
        let upstream=uv-v*dt/span;
        let old=textureSampleLevel(past,linear_sampler,upstream,i32(id.z),0.);
        let up=air.y+zones[i].high.w-b.w+curl.x*d.x*(0.3+speed*0.15);
        let dh=(ground_here.x-old.w-up*dt)/(2.*r.y);
        var carried=concentration(old.xyz,h+dh);
        if any(upstream<vec2f(0.)) || any(upstream>vec2f(1.)) {carried=0.;}
        // In calm pockets diffusion gradually fills gaps between trunks.
        let diffusion=(1.-smoothstep(0.3,2.5,speed))*(1.-0.7*d.y);
        if diffusion>0. && dt>0. {
            let radius=clamp(0.34/step,vec2f(0.25),vec2f(1.))/128.;
            let off=select(vec2f(radius.x,0.),vec2f(0.,radius.y),u.transport.z>0.);
            let left=textureSampleLevel(past,linear_sampler,upstream-off,i32(id.z),0.);
            let right=textureSampleLevel(past,linear_sampler,upstream+off,i32(id.z),0.);
            carried=mix(carried,0.5*(left[l]+right[l]),min(0.5,dt*3.*diffusion));
        }
        // Suppress tunneling across a solid wall.
        let mid=vec2i((upstream+uv)*64.);
        let wall=surface(mid,id.z)[l+1u];
        carried*=1.-smoothstep(0.7,1.,wall);
        let detail=bank_noise(vec3f(warp*2.,f32(l)*0.74+3.));
        let cloud=mix(detail,body,0.35+0.55*d.y);
        let pockets=mix(1.,0.13+1.95*smoothstep(0.26,0.76,cloud),optics.y);
        let top=mix(1.,0.28+0.98*cloud, optics.y);
        var source=base*pockets*(1.-smoothstep(top-0.33,top+0.20,h));
        if zones[i].motion.w>=0. {
            let vapor=zones[i].motion.w;
            source*=vapor*condensed(vapor,p.y,length(air));
        }
        let decay=exp(-dt/b.z);
        let gain=1.-exp(-dt/b.y);
        let mass=carried*decay*(1.-gain*base)+gain*source;
        // Exponential source recovery and independent dissipation. Warm
        // starts seed an already established bank at the current clock.
        density[l]=select(mass,source,dt==0.)*(1.-smoothstep(0.72,1.,resistance));
    }
    textureStore(next_bank,cell,i32(id.z),vec4f(density,ground_here.x));
}
// Three correlated scales, with the same erosion in camera and sun rays.
// Integer harmonics keep the 256-cell wind phase wrap seamless.
fn cloud_response(coord:vec3f)->vec2f {
    let c=u.clouds;
    let large=textureSampleLevel(cloud_lut,periodic,coord,0.);
    let warp=(large.rga-0.5)*0.083;
    let small=textureSampleLevel(cloud_lut,periodic,coord*2.+warp,0.);
    let grain=textureSampleLevel(cloud_lut,periodic,coord*4.+warp*1.7,0.);
    let lobes=mix(large.g,small.g,c.x);
    let billow=0.49*lobes+0.33*large.r+0.18*small.r;
    let erosion=c.z*mix(small.a,grain.g,0.68);
    let edge=billow+0.32*(erosion-c.z*0.53);
    let threshold=0.27+0.35*c.y;
    let width=mix(0.31,0.115,u.options.x);
    let cores=smoothstep(threshold-width,threshold+width,edge);
    let threads=c.w*(1.-smoothstep(0.02,0.22,small.b))*smoothstep(0.26,0.57,large.r);
    let veil=0.045+0.26*(1.-c.y);
    let weight=veil+(1.8+0.7*c.y)*cores+0.47*threads*(1.-cores);
    return vec2f(mix(1.,weight,u.options.x),edge);
}
// The first level uses the original periodic pattern. Each subsequent level
// samples the centre of eight children, averaging *after* the density curve.
// Bindings 11 and 17 here refer to the source and destination mip views.
@compute @workgroup_size(4,4,4)
fn filter_cloud(@builtin(global_invocation_id) id:vec3u) {
    let n=textureDimensions(light_field);
    if any(id>=n) {return;}
    let coord=(vec3f(id)+0.5)/vec3f(n);
    var value:vec4f;
    if textureDimensions(cloud_lut,0).x==n.x {
        let shape=cloud_response(coord);
        value=vec4f(shape.x*0.25,shape.y,0.,1.);
    }else{
        value=textureSampleLevel(cloud_lut,periodic,coord,0.);
    }
    textureStore(light_field,id,value);
}
fn cloud_shape(q:vec2f,y:f32,footprint:f32)->vec2f {
    let coord=vec3f(q.x,y,q.y)/8.;
    let texels=footprint*(f32(textureDimensions(cloud_coverage,0).x)/8.);
    if texels<=0.5 {return cloud_response(coord);}
    let lod=log2(max(1.,texels*1.35));
    let filtered=textureSampleLevel(cloud_coverage,periodic,coord,lod).rg*vec2f(4.,1.);
    if texels>=1.25 {return filtered;}
    return mix(cloud_response(coord),filtered,smoothstep(0.5,1.25,texels));
}
// Integral of the centred cubic B-spline. Convolving the column with
// this kernel distributes even a sub-slice layer over adjacent samples.
// Its translates sum to one, so moving a thin layer across slice centres
// does not alternate between a missing sample and a whole opaque slice.
fn column_cdf(x:f32)->f32 {
    let a=min(abs(x),2.);
    let q=2.-a;
    let tail=select(q*q*q*q/24.,0.5-a*(2./3.-a*a*(1./3.-a*0.125)),a<1.);
    return select(tail,1.-tail,x>=0.);
}
fn bank_at(uv:vec2f,slot:i32,blend:f32)->vec4f {
    let current=textureSampleLevel(present_bank,linear_sampler,uv,slot,0.);
    if blend>=1. {return current;}
    return mix(textureSampleLevel(past,linear_sampler,uv,slot,0.),current,blend);
}
// Return extinction weight and relative scattering.
fn transported(i:u32,p:vec3f,blend:f32,segment:vec3f,width:f32)->vec2f{
    let slot=i32(zones[i].bank.x)-1;
    let extent=zones[i].high.xz-zones[i].low.xz;
    let uv=(p.xz-zones[i].low.xz)/extent;
    let levels=bank_at(uv,slot,blend);
    if zones[i].path[0].w<0. {
        // The footprint is the change in height over the actual ray step.
        // Account for terrain slope, including on grazing rays. Both history
        // slices use the same ground. Keep distant empty samples cheap.
        let above=p.y-levels.w;
        let reach=2.5*(abs(segment.y)+length(segment.xz));
        if above< -0.06-reach || above>2.9*levels.x+reach {return vec2f(0.);}
        let duv=segment.xz/(zones[i].high.xz-zones[i].low.xz);
        let g0=textureSampleLevel(present_bank,linear_sampler,uv-0.5*duv,slot,0.).w;
        let g1=textureSampleLevel(present_bank,linear_sampler,uv+0.5*duv,slot,0.).w;
        let dy=segment.y-(g1-g0);
        let footprint=max(abs(dy),0.0001);
        if levels.x<0.001 || above< -0.06-2.*footprint || above>2.9*levels.x+2.*footprint {return vec2f(0.);}
        let depth=levels.x;
        let opt=zones[i].optics;
        // Sample the moving detail near the crossing, even when the
        // midpoint of this step is in the air or below the floor.
        let thin=smoothstep(0.12,0.65,footprint/depth);
        let offset=thin*clamp((0.45*depth-above)*sign(dy)/footprint,-1.8,1.8);
        let rel=(p.xz+segment.xz*offset-zones[i].center.xz-levels.yz)/opt.z-zones[i].detail.zw;
        let height=above+dy*offset;
        let v=height/opt.z;
        var cloud=vec2f(1.,0.5);
        var relief=0.;
        var shade=1.;
        if u.options.x>=0. {
            // A broad crest moves with the small billows. Its height is a
            // column property, independent of which slice samples the top.
            // The half-frequency octave also tiles at the 256-cell wrap.
            let coord=vec3f(rel.x,3.7,rel.y)/16.;
            let crest=textureSampleLevel(cloud_lut,periodic,coord,0.);
            let ridge=0.68*crest.r+0.32*crest.g;
            let amount=opt.y*u.options.x;
            relief=(smoothstep(0.23,0.74,ridge)-0.45)*1.65*amount;
            // The upper wisps lean downwind. Bound the tilt during gusts.
            let wind=zones[i].flow[13].xz;
            let tilt=wind*(0.70*max(v,0.)/(2.+length(wind)));
            cloud=cloud_shape(rel-tilt+(crest.ga-0.5)*zones[i].detail.x,v*1.6,width/opt.z);
            if u.options.z>0. {
                // Estimate exposure on the light-facing slope using the same
                // moving crest. Modulate scattering only, never extinction.
                let ahead=textureSampleLevel(cloud_lut,periodic,coord+vec3f(u.sun.x,0.,u.sun.z)*0.043,0.);
                let slope=ridge-(0.68*ahead.r+0.32*ahead.g);
                let exposure=clamp(0.86+0.33*relief+1.45*slope,0.42,1.32);
                shade=mix(1.,exposure,amount*u.solar.y);
            }
        }else{
            let k=bank_noise(vec3f(rel,v));
            cloud=vec2f(k*1.8,k);
        }
        let h=above/depth;
        let top=clamp(1.+relief+opt.y*(cloud.y-0.5)*0.86,0.20,2.25);
        let edge=min(uv,vec2f(1.)-uv);
        let fade=smoothstep(0.,0.04,min(edge.x,edge.y));
        let profile=smoothstep(-0.06,0.015,above)*(1.-smoothstep(top*0.52,top*1.28,h));
        // The original soft top integrates to 0.90 times its height.
        let inv=1./footprint;
        let coverage=column_cdf(above*inv)-column_cdf((above-depth*top*0.90)*inv);
        return vec2f(fade*mix(profile,coverage,thin)*mix(1.,cloud.x,opt.y),shade);
    }
    // Clip long steps to a shallow fog column. A midpoint alone can miss
    // the entire column between two samples, especially on the low tier.
    let thickness=2.*zones[i].radius.y;
    let mid=(p.y-levels.w-zones[i].center.y)/thickness+0.5;
    let step=segment.y/thickness;
    let span=abs(step);
    if mid< -0.16-0.5*span || mid>1.25+0.5*span {return vec2f(0.);}
    let thin=smoothstep(0.20,0.80,span);
    let lo=max(-0.08,mid-0.5*span);
    let hi=min(0.88,mid+0.5*span);
    let height=mix(mid,0.5*(lo+hi),thin);
    let offset=(height-mid)*sign(step)/max(span,0.00001);
    let optics=zones[i].optics;
    let d=zones[i].detail;
    let crossing=segment.xz*offset;
    let q=(p.xz+crossing-zones[i].center.xz)/optics.z-d.zw;
    // A thin bank may lie several metres from the slice midpoint. Match
    // its transported density to the detail at the crossing. Only spread
    // the taps when the projected spacing approaches an atlas cell.
    let at=uv+crossing/extent;
    let spacing=width/extent*vec2f(textureDimensions(present_bank,0));
    var mass=levels.xyz;
    if max(spacing.x,spacing.y)>0.5 {
        let radius=min(width/extent*0.52,vec2f(1.)/vec2f(textureDimensions(present_bank,0)))
            *smoothstep(vec2f(0.5),vec2f(1.1),spacing);
        let other=vec2f(radius.x,-radius.y);
        mass=0.25*(bank_at(at+radius,slot,blend).xyz+bank_at(at-radius,slot,blend).xyz
                  +bank_at(at+other,slot,blend).xyz+bank_at(at-other,slot,blend).xyz);
    }else if thin>0. {
        mass=bank_at(at,slot,blend).xyz;
    }
    var h=height;
    var modulation=1.;
    if u.options.x>=0. {
        let detail=cloud_shape(q,(height-0.5)*thickness/optics.z,width/optics.z);
        h-=clamp((detail.y-0.47)*0.70,-0.16,0.16)*optics.y;
        modulation=mix(1.,detail.x,optics.y);
    }else{
        let n=bank_noise(vec3f(q*2.,height*2.));
        h+=(n-0.5)*0.34*optics.y;
        modulation=mix(1.,0.35+1.3*n,optics.y);
    }
    let edge=min(uv,vec2f(1.)-uv);
    let fade=smoothstep(0.,0.045,min(edge.x,edge.y));
    let profile=smoothstep(-0.16,0.,height)*(1.-smoothstep(0.68,1.08,h));
    let coverage=max(0.,hi-lo)/max(span,0.00001);
    return vec2f(concentration(mass,h)*fade*mix(profile,coverage,thin)*modulation,1.);
}
fn medium_at(point:vec3f,blend:f32,segment:vec3f,width:f32)->vec4f{
    var p=point;
    var wake_scale=1.;
    if all(p.xz>=u.wake.xy) && all(p.xz<u.wake.zw) {
        let w=air_column(p,1u);
        p-=vec3f(w.x,0.,w.y);
        wake_scale=max(0.025,1.+w.z);
    }
    var total=vec4f(0.);
    if u.grid.w>0. {total=environmental(p);}
    for(var i=0u;i<u32(u.forward.w);i++){
        if zones[i].bank.x>0. {
            if any(p.xz<zones[i].low.xz) || any(p.xz>zones[i].high.xz) {continue;}
            let bank=transported(i,p,blend,segment,width);
            if u32(zones[i].center.w)==1u {total*=1.-min(1.,bank.x);}
            total+=vec4f(zones[i].color.xyz*zones[i].optics.w*bank.y,1.)*(zones[i].color.w*bank.x);
            continue;
        }
        if any(p<zones[i].low.xyz) || any(p>zones[i].high.xyz) {continue;}
        var w=envelope(i,p);
        if w<=0. {continue;}
        let mode=u32(zones[i].center.w);
        let optical=zones[i].optics;
        let color=zones[i].color;
        let scatter=color.xyz*optical.w;
        var correction=vec3f(0.);
        if all(p.xz>=u.wake.xy) && all(p.xz<u.wake.zw) {
            correction=air_column(p,0u).xyz*zones[i].flow[13].w;
        }
        let air=velocity(i,p)+correction;
        let vapor=zones[i].motion.w;
        if vapor>=0. {w*=vapor*condensed(vapor,p.y,length(air));}
        let mask=min(w,1.);
        switch mode {
            case 2u: {total*=mix(1.,color.w,mask);}
            case 3u: {total*=1.-mask;}
            case 4u: {total*=mix(1.,min(1.,color.w/max(0.000001,total.w)),mask);}
            case 5u: {total=vec4f(mix(total.xyz,scatter*total.w,mask),total.w);}
            default: {
                // In a descending plume the visible billows must fall too.
                var drift=air;
                if zones[i].motion.z>=0. {drift.y+=zones[i].high.w;}
                let k=color.w*wisps(p,drift,optical.z,optical.y);
                if mode==1u {total*=1.-mask;}
                total+=vec4f(scatter,1.)*(w*k);
            }
        }
    }
    return total*wake_scale;
}
// One march per sunlight column, shared across the entire view. Store
// direct and wider-lobe transmission halfway through the current cell.
@compute @workgroup_size(8,8,1)
fn illuminate(@builtin(global_invocation_id) id:vec3u) {
    let dims=textureDimensions(light_field);
    if any(id.xy>=dims.xy) {return;}
    let uv=(vec2f(id.xy)+0.5)/vec2f(dims.xy)-0.5;
    let plane=u.origin.xyz+u.across.xyz*(uv.x*u.across.w)+u.vertical.xyz*(uv.y*u.vertical.w);
    let ds=u.toward.w/f32(dims.z);
    var tau=0.;
    for(var k=0u;k<dims.z;k++){
        let p=plane+u.toward.xyz*(0.5*u.toward.w-(f32(k)+0.5)*ds);
        let mass=medium_at(p,1.,-u.toward.xyz*ds,u.across.w/f32(dims.x)).w*ds*u.solar.y;
        let mid=tau+mass*0.5;
        textureStore(light_field,vec3u(id.xy,k),vec4f(exp(-mid),exp(-mid*0.30),0.,1.));
        tau+=mass;
    }
}
fn light_uv(q:vec3f)->vec3f {
    return vec3f(dot(q,u.across.xyz)/u.across.w,dot(q,u.vertical.xyz)/u.vertical.w,
        -dot(q,u.toward.xyz)/u.toward.w)+0.5;
}
fn light_weight(uvw:vec3f)->f32 {
    let edge=abs(uvw-0.5);
    return 1.-smoothstep(0.39,0.5,max(max(edge.x,edge.y),edge.z));
}
fn shadow_tap(q:vec3f)->f32 {
    return textureSampleCompareLevel(solar_depth,solar_compare,q.xy,q.z-u.options.y);
}
// A single midpoint stamps the same silhouette into successive depth slices.
// Average only occluder visibility along the projected ray, including its depth
// slope. Split coincident taps continuously so panning cannot switch patterns.
fn segment_visibility(center:vec3f,delta:vec3f,span:f32)->f32 {
    let edge=max(abs(center.x-0.5),abs(center.y-0.5));
    if edge>=0.5 || center.z<0. || center.z>1. {return 1.;}
    var lit=1.;
    if span<=1. {
        lit=shadow_tap(center);
    }else{
        let pair=delta*(0.25*smoothstep(1.,2.,span));
        if span<=2. {
            lit=0.5*(shadow_tap(center-pair)+shadow_tap(center+pair));
        }else{
            let split=delta*(0.125*smoothstep(2.,4.,span));
            lit=0.25*(shadow_tap(center-pair-split)+shadow_tap(center-pair+split)
                     +shadow_tap(center+pair-split)+shadow_tap(center+pair+split));
        }
    }
    return mix(1.,lit,(1.-smoothstep(0.46,0.5,edge))*u.solar.x);
}
fn sunlight(p:vec3f,phase:f32,vis:f32)->vec3f {
    var tr=vec2f(1.);
    if u.options.w>0. {
        let cur=light_uv(p-u.origin.xyz);
        let prev=light_uv(p-u.previous.xyz);
        let a=mix(vec2f(1.),textureSampleLevel(last_transmission,linear_sampler,prev,0.).rg,light_weight(prev));
        let b=mix(vec2f(1.),textureSampleLevel(transmission,linear_sampler,cur,0.).rg,light_weight(cur));
        tr=mix(a,b,u.transport.w);
    }
    let bounce=u.solar.z*tr.y*(1.-tr.x*vis)*0.58;
    return vec3f(u.sun.w)*(0.48+0.52*tr.y)+u.light.xyz*(phase*tr.x*vis+bounce);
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
    let directional=phase+u.solar.w*(0.22+1.75*pow(max(cos_theta,0.),4.));
    // Directional shadows are orthographic. Project the camera ray just once.
    let shadows=u.options.z>0. && u.options.y>=0. && u.solar.x>0.;
    let to_uv=vec3f(0.5,-0.5,1.);
    let origin=u.shadow_projection[3].xyz*to_uv+vec3f(0.5,0.5,0.);
    let slope=(u.shadow_projection*vec4f(ray,0.)).xyz*to_uv;
    let texels=length(slope.xy*vec2f(textureDimensions(solar_depth)));
    var sum=vec4f(0.);
    let scale=1./(1.+dot(u.slices.xy,xy));
    var start=u.slices.z*u.slices.z*scale;
    textureStore(volume,vec3u(id.xy,0),sum);
    for(var k=1u;k<n.z;k++){
        let t=f32(k)/f32(n.z-1u);
        let root=u.slices.z+u.slices.w*t;
        let end=root*root*scale;
        if sum.w<0.9995{
            let mid=(start+end)*0.5;
            let p=u.eye.xyz+ray*mid;
            let m=medium_at(p,u.transport.x,ray*(end-start),mid*u.eye.w);
            if m.w>0.000001{
                let alpha=1.-exp(-m.w*dl*(end-start));
                var irradiance=lighting;
                if u.options.z>0. {
                    var vis=1.;
                    if shadows {
                        vis=segment_visibility(origin+slope*mid,slope*(end-start),texels*(end-start));
                    }
                    irradiance=sunlight(p,directional,vis);
                }
                sum+=vec4f(irradiance*m.xyz/m.w,1.)*((1.-sum.w)*alpha);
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
    let uv=p.xy/vec2f(u.right.w,u.up.w);
    let projected=z*(1.+dot(u.slices.xy,uv*2.-1.));
    let f=clamp((sqrt(max(0.,projected))-u.slices.z)/u.slices.w,0.,1.);
    let w=(0.5+f*(u.depth.w-1.))/u.depth.w;
    return textureSampleLevel(integrated,linear_sampler,vec3f(uv,w),0.);
}
