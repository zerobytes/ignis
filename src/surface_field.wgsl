struct FieldVertex { p: vec4<f32>, n: vec4<f32> };
struct FieldSnow {
    axis_x:vec4<f32>, axis_z:vec4<f32>, metric:vec4<f32>, depth:array<vec4<f32>,256>
};
struct FieldParams {metric:vec4<f32>,grid:vec4<u32>,color:vec4<f32>,levels:array<vec4<u32>,6>,profile:array<vec4<f32>,2>,transform:mat4x4<f32>,domain:vec4<u32>,shape:array<vec4<f32>,2>,gradient:vec4<f32>,wind:vec4<u32>,exclusion:vec4<u32>,clumps:array<vec4<f32>,3>,blade_light:vec4<f32>,waves:array<vec4<f32>,2>,contact:array<vec4<f32>,25>,peak:vec4<f32>,snow:FieldSnow,water:array<vec4<u32>,1280>};
struct BladeVertex {root:vec4<f32>,center:vec4<f32>};
@group(1) @binding(0) var<storage,read> field_heights:array<f32>;
@group(1) @binding(1) var<storage,read> field_vertices:array<FieldVertex>;
@group(1) @binding(2) var<uniform> field:FieldParams;
@group(1) @binding(3) var<storage,read> blade_vertices:array<BladeVertex>;
@group(1) @binding(4) var<storage,read> planting_mask:array<u32>;
@group(1) @binding(5) var<storage,read> field_commands:array<vec4<u32>>;
fn field_hash(value:u32)->u32{var x=value;x^=x>>16u;x*=0x7feb352du;x^=x>>15u;x*=0x846ca68bu;return x^(x>>16u);}
fn terrain_at(p:vec2<u32>)->f32{
    let side=field.grid.z;
    return field_heights[((p.y/side)*field.grid.x+p.x/side)*side*side+(p.y%side)*side+p.x%side];
}
fn terrain_height(xz:vec2<f32>)->f32{
    let dimensions=field.grid.xy*field.grid.z;
    let q=(xz-field.metric.xy)/field.metric.z-vec2<f32>(0.5);
    let b=vec2<u32>(clamp(floor(q),vec2<f32>(0.0),vec2<f32>(dimensions-vec2<u32>(2u))));
    let t=clamp(q-vec2<f32>(b),vec2<f32>(0.0),vec2<f32>(1.0));
    let a=terrain_at(b);let c=terrain_at(b+vec2<u32>(1u,0u));let d=terrain_at(b+vec2<u32>(0u,1u));let e=terrain_at(b+vec2<u32>(1u));
    if t.x+t.y<=1.0 {return a+(c-a)*t.x+(d-a)*t.y;}
    return e+(d-e)*(1.0-t.x)+(c-e)*(1.0-t.y);
}
// Nearest tuft centre (Voronoi feature point) around a field position, and its id.
fn tuft_at(xz:vec2<f32>)->vec3<f32>{
    let size=field.clumps[0].x;let q=xz/size;let cell=vec2<i32>(floor(q));
    var best=1e9;var centre=xz;var id=0u;
    for(var j=-1;j<=1;j+=1){for(var i=-1;i<=1;i+=1){
        let c=cell+vec2<i32>(i,j);
        let k=field_hash(bitcast<u32>(c.x)*0x8da6b343u^bitcast<u32>(c.y)*0xd8163841u^field.domain.x);
        let f=(vec2<f32>(c)+vec2<f32>(f32(k&65535u),f32(k>>16u))/65536.0)*size;
        let d=dot(f-xz,f-xz);
        if d<best {best=d;centre=f;id=k;}
    }}
    return vec3<f32>(centre,bitcast<f32>(id));
}
// Smooth value noise in [0,1] for dry and green patches.
// Rolling gust fronts: value noise across and along the wind, periodic over
// 64 wavelengths along it so the CPU can wrap the travelled distance.
fn wave_hash(c:vec2<i32>)->f32{
    let x=bitcast<u32>(((c.x%64)+64)%64);
    return f32(field_hash(x*0x27d4eb2fu^bitcast<u32>(c.y)*0x165667b1u^field.domain.x^0x9e3779b9u)&65535u)/65535.0;
}
fn wave_noise(q:vec2<f32>)->f32{
    let c=vec2<i32>(floor(q));let t=fract(q);let u=t*t*(3.0-2.0*t);
    return mix(mix(wave_hash(c),wave_hash(c+vec2<i32>(1,0)),u.x),mix(wave_hash(c+vec2<i32>(0,1)),wave_hash(c+vec2<i32>(1,1)),u.x),u.y);
}
fn gust_wave(xz:vec2<f32>)->f32{
    let d=field.waves[0].xy;
    let along=(dot(xz,d)-field.waves[0].z)*field.waves[1].x;
    let across=(d.x*xz.y-d.y*xz.x)*field.waves[1].x;
    // Fronts are long across the wind and narrow along it; a finer octave
    // (also periodic over 64 wavelengths) breaks them into gust cells.
    let n=0.65*wave_noise(vec2<f32>(along,across*0.5))+0.35*wave_noise(vec2<f32>(along*2.0+17.0,across*1.3));
    return smoothstep(0.38,0.78,n);
}
fn patch_noise(xz:vec2<f32>)->f32{
    var sum=0.0;var amp=0.5;var q=xz/field.clumps[1].z;
    for(var o=0;o<3;o+=1){
        let c=vec2<i32>(floor(q));let t=fract(q);let u=t*t*(3.0-2.0*t);
        let a=f32(field_hash(bitcast<u32>(c.x)*0x27d4eb2fu^bitcast<u32>(c.y)*0x165667b1u^field.domain.x)&65535u)/65535.0;
        let b=f32(field_hash(bitcast<u32>(c.x+1)*0x27d4eb2fu^bitcast<u32>(c.y)*0x165667b1u^field.domain.x)&65535u)/65535.0;
        let cc=f32(field_hash(bitcast<u32>(c.x)*0x27d4eb2fu^bitcast<u32>(c.y+1)*0x165667b1u^field.domain.x)&65535u)/65535.0;
        let d=f32(field_hash(bitcast<u32>(c.x+1)*0x27d4eb2fu^bitcast<u32>(c.y+1)*0x165667b1u^field.domain.x)&65535u)/65535.0;
        sum+=amp*mix(mix(a,b,u.x),mix(cc,d,u.x),u.y);
        q=q*2.03+vec2<f32>(17.1,9.3);amp*=0.5;
    }
    return sum/0.875;
}
fn threshold(i:u32)->f32{
    if i<4u {return field.profile[0][i];}return field.profile[1].x;
}
// The bend follows the shared world wind grid (render_wind.wgsl) at the
// blade's root. A continuous deformation keeps shared floral collars attached.
// Response r = field.wind.w; the bend saturates at GRASS_BEND_LIMIT (0.45).
fn field_bend(world:vec3<f32>)->vec2<f32>{
    let rotation=mat3x3<f32>(field.transform[0].xyz,field.transform[1].xyz,field.transform[2].xyz);
    let v=transpose(rotation)*wind_at(world);
    let horizontal=v.xz;let r=bitcast<f32>(field.wind.w);let s2=dot(horizontal,horizontal);
    return horizontal*(sqrt(s2)*r/(1.0+s2*r/0.45));
}
// These bits were compiled in authoring. No mesh/plant collision runs in Play.
fn excluded_organ(cell:vec2<i32>,organ:u32)->bool {
    let bit=select(organ,24u,organ==field.domain.z);
    for(var p=0u;p<field.exclusion.y;p+=1u) {
        let h=field.exclusion.x+p*8u;
        let origin=vec2<i32>(bitcast<i32>(planting_mask[h]),bitcast<i32>(planting_mask[h+1u]));
        let size=vec2<u32>(planting_mask[h+2u],planting_mask[h+3u]);
        let local=cell-origin;
        if all(local>=vec2<i32>(0)) && all(vec2<u32>(local)<size) {
            let offset=field.exclusion.x+planting_mask[h+4u]+u32(local.y)*size.x+u32(local.x);
            if (planting_mask[offset]&(1u<<bit))!=0u {return true;}
        }
    }
    return false;
}
// Both the compact selection and the vertex path query the same rooted
// position, before bending. Thickness in metres is independent of albedo.
fn field_snow_cell(p:vec2<u32>)->f32 {
    return field.snow.depth[p.y*8u+p.x/4u][p.x%4u];
}
fn field_snow_depth(base:vec3<f32>)->f32 {
    let m=field.snow.metric;
    let q=vec4<f32>(base,1.);
    let uv=vec2<f32>(dot(q,field.snow.axis_x),dot(q,field.snow.axis_z))/m.z-0.5;
    let half_side=(m.w-1.)*0.5;
    let edge=half_side-max(abs(uv.x-half_side),abs(uv.y-half_side));
    if edge<=0. {return m.x;}
    let i=vec2<u32>(floor(uv));
    let t=fract(uv);
    let a=mix(field_snow_cell(i),field_snow_cell(i+vec2<u32>(1,0)),t.x);
    let b=mix(field_snow_cell(i+vec2<u32>(0,1)),field_snow_cell(i+vec2<u32>(1,1)),t.x);
    return mix(m.x,mix(a,b,t.y),smoothstep(0.,3.,edge));
}
fn field_organ_height(h2:u32,stalk:bool,tuft_id:u32)->f32 {
    let t=f32(field_hash(h2^0xa341316cu)&65535u)/65536.0;
    let limits=select(field.shape[0].xy,field.shape[0].zw,stalk);
    var h=mix(limits.x,limits.y,t);
    if field.clumps[1].w>0.0 {h*=mix(field.clumps[0].y,field.clumps[0].z,f32(field_hash(tuft_id^0x51ed27u)&65535u)/65536.0);}
    return h;
}
fn field_buried(depth:f32,h:f32,stalk:bool)->bool {
    return depth>=h*select(field.peak.x,field.peak.y,stalk)+0.0001;
}
fn field_surface(block:vec4<u32>,vertex:u32,shadow:bool)->VertexOut{
    let level=field.levels[block.w];let side=field.grid.z;let count=side/level.z;
    let plant=vertex/level.y;let lx=plant%count*level.z;let lz=plant/count*level.z;
    let source=block.x*side*side+lz*side+lx;let h=field_hash(source);
    let jitter=vec2<f32>(f32(h&65535u),f32(h>>16u))/65535.0-vec2<f32>(0.5);
    let root=vec3<f32>(field.metric.x+(f32(block.y*side+lx)+0.5+jitter.x*0.9)*field.metric.z,field_heights[source],field.metric.y+(f32(block.z*side+lz)+0.5+jitter.y*0.9)*field.metric.z);
    let v=field_vertices[level.x+vertex%level.y];let angle=f32(field_hash(h)&65535u)/65535.0*6.2831853;let c=cos(angle);let s=sin(angle);
    // Wider sparse representatives approximate far coverage; explicitly experimental.
    let widen=f32(level.z);let local=vec3<f32>(v.p.x*widen,v.p.y,v.p.z*widen);
    var position=root+vec3<f32>(c*local.x-s*local.z,local.y,s*local.x+c*local.z);
    var normal=normalize(vec3<f32>(c*v.n.x-s*v.n.z,v.n.y,s*v.n.x+c*v.n.z));
    var color=field.color.xyz*(0.82+f32(h&255u)/255.0*0.30);
    var hidden=root.y < -900000.0;
    var excluded=false;var wave_crest=0.0;
    var burial=0.;
    var free_height=0.;
    var constrain=false;
    var anchor=vec3<f32>(0.);
    if field.grid.w>0u {
        let aux=blade_vertices[level.x+vertex%level.y];
        var root_id=source;
        if field.domain.y>0u {
            let cell=vec2<i32>(round(field.metric.xy/field.metric.z))+vec2<i32>(i32(block.y*side+lx),i32(block.z*side+lz));
            root_id=field_hash(bitcast<u32>(cell.x)^(bitcast<u32>(cell.y)*0x9e3779b9u)^field.domain.x);
        }
        let seed=field_hash(root_id^(u32(aux.root.w)*0x9e3779b9u));
        let h2=field_hash(seed^0x85ebca6bu);
        let uv=vec2<f32>(f32(seed&65535u),f32(seed>>16u))/65536.0;
        var xz=field.metric.xy+(vec2<f32>(vec2<u32>(block.y*side+lx,block.z*side+lz))+uv*f32(level.z))*field.metric.z;
        let tufted=field.domain.y>0u && field.clumps[1].w>0.0;
        var tuft=vec3<f32>(xz,0.0);var tuft_id=0u;
        if tufted {
            tuft=tuft_at(xz);tuft_id=bitcast<u32>(tuft.z);
            xz=mix(xz,tuft.xy,field.clumps[1].x);
        }
        let base=vec3<f32>(xz.x,terrain_height(xz)-0.002,xz.y);
        if (field.grid.w&2u)!=0u {
            let cell=vec2<u32>(clamp(floor((xz-field.metric.xy)/field.metric.z),vec2<f32>(0.0),vec2<f32>(field.grid.xy*side-vec2<u32>(1u))));
            let k=((cell.y/side)*field.grid.x+cell.x/side)*side*side+(cell.y%side)*side+cell.x%side;
            excluded=(planting_mask[k/32u]&(1u<<(k%32u)))==0u;
        }
        if field.exclusion.y>0u {
            let cell=vec2<i32>(round(field.metric.xy/field.metric.z))+vec2<i32>(i32(block.y*side+lx),i32(block.z*side+lz));
            excluded=excluded || excluded_organ(cell,u32(aux.root.w));
        }
        var world_base=base;
        if field.domain.y>0u {world_base=(field.transform*vec4<f32>(base,1.0)).xyz;}
        let metric=distance(world_base,globals.view_position.xyz)/max(field.metric.w,1.0);
        let choice=f32(h2&65535u)/65536.0;
        var selected=0u;
        for(var i=0u;i<5u;i+=1u){
            let t=threshold(i);let blend=field.profile[1].y;
            if choice<smoothstep(t*(1.0-blend),t*(1.0+blend),metric) {selected=i+1u;}
        }
        hidden=!shadow && selected!=block.w;
        let ideal=field.color.w*f32(level.z*level.z)/f32(max(level.w,1u));
        var width=min(8.0,min(ideal,max(1.0,0.8*metric/field.profile[1].z)));
        if field.domain.y>0u {width=1.0;}
        var p=(aux.center.xyz-aux.root.xyz)+(v.p.xyz-aux.center.xyz)*width;
        if field.domain.y>0u {
            let stalk=u32(aux.root.w)==field.domain.z;
            let organ_height=field_organ_height(h2,stalk,tuft_id);
            if field.snow.metric.x>0. {
                burial=field_snow_depth(world_base);
                free_height=max(organ_height-burial,0.);
                if field_buried(burial,organ_height,stalk) {
                    // Fallback, non-compacted and shadow paths skip all wind,
                    // contact and colour work for this hidden organ.
                    var buried:VertexOut;
                    buried.clip=vec4<f32>(2.,2.,2.,1.);
                    buried.world=vec3<f32>(0.,-1000000.,0.);
                    return buried;
                }
            }
            p.y*=organ_height/aux.center.w;
            if stalk && f32(field_hash(h2^0xc8013ea4u)&65535u)/65536.0>=field.shape[1].z {excluded=true;}
            let fade=smoothstep(field.shape[1].x,field.shape[1].y,distance(world_base,globals.view_position.xyz));
            if f32(field_hash(h2^0xad90777du)&65535u)/65536.0<fade {hidden=true;}
            // Whole plants past the horizon limit, so the planet fragment
            // entry needs no discard and keeps hidden-surface removal.
            if outside_horizon(world_base) {hidden=true;}
        }
        var angle2=f32(h2>>16u)/65536.0*6.2831853;
        // Blades of one tuft face roughly the same way.
        if tufted {angle2=f32(tuft_id>>16u)/65536.0*6.2831853+(angle2-3.14159265)*0.3;}
        let c2=cos(angle2);let s2=sin(angle2);
        position=base+vec3<f32>(c2*p.x-s2*p.z,p.y,s2*p.x+c2*p.z);
        normal=normalize(vec3<f32>(c2*v.n.x-s2*v.n.z,v.n.y,s2*v.n.x+c2*v.n.z));
        if tufted && !hidden && !excluded {
            // Tips fan out from the tuft centre.
            var out_dir=xz-tuft.xy;let r=length(out_dir);
            let spin=f32(field_hash(tuft_id^0x2c1b3c6du)&65535u)/65536.0*6.2831853;
            out_dir=select(vec2<f32>(cos(spin),sin(spin)),out_dir/max(r,1e-4),r>1e-3);
            let h=max(position.y-base.y,0.0);let k=field.clumps[0].w*h*h/max(field.shape[0].y,0.05);
            position+=vec3<f32>(out_dir.x*k,-0.35*k*k/max(h,0.05),out_dir.y*k);
        }
        let touch=globals.contact[1].x>0.0 && field.domain.y>0u && all(abs(world_base)<vec3<f32>(2.5));
        // The static tuft shape crosses the snow at its undisturbed position.
        // Only the length above this support contributes to wind or contact.
        let h=max(position.y-base.y-burial,0.0);
        let hydraulic=field.domain.y>0u && field.peak.z>0. && globals.runoff_levels[0].w>0.;
        if (field.wind.z>0u || touch || hydraulic) && !hidden && !excluded && (burial==0. || h>0.) {
            var bend=vec2<f32>(0.0);
            var current=vec2<f32>(0.);
            var air=1.;
            var submerged=0.;
            if hydraulic && h>0. {
                let root=vec4<f32>(world_base,1.);
                let coord=vec2<f32>(dot(root,globals.film_x),dot(root,globals.film_z))+globals.film_origin.xy;
                let water=blade_water(coord);
                if water.z>0.001 {
                    // Integrate curvature from the snow line to this vertex.
                    // A submerged segment carries its slope into the free tip.
                    submerged=min(1.,water.z/h);
                    air=1.-submerged;
                    let impulse=water.xy-1.6*local_slope(coord);
                    let flow=globals.film_x.xyz*impulse.x+globals.film_z.xyz*impulse.y;
                    let v=vec2<f32>(dot(field.transform[0].xyz,flow),dot(field.transform[2].xyz,flow));
                    let speed=length(v);
                    current=v*(0.42*speed/(0.12+speed*speed));
                    if field.exclusion.y>0u && bitcast<f32>(field.wind.w)<=0. {current=vec2<f32>(0.);}
                }
            }
            if field.wind.z>0u && air>0. {
                bend=field_bend(world_base);
                if field.waves[1].y>0.0 || field.waves[1].z>0.0 {
                    let crest=gust_wave(xz);
                    bend+=field.waves[0].xy*(field.waves[1].y*crest);
                    // Single blades flutter across the wind, harder in a gust.
                    let phase=f32(h2&1023u)/1023.0*6.2831853;
                    let flutter=field.waves[1].z*(0.4+crest)*sin(field.waves[0].w*(7.0+f32((h2>>10u)&7u))+phase)*h;
                    bend+=vec2<f32>(-field.waves[0].y,field.waves[0].x)*flutter;
                    wave_crest=crest*select(1.,smoothstep(0.,0.15,h),burial>0.);
                }
            }
            let wind_bend=bend;
            bend=mix(current,wind_bend,air*air);
            wave_crest*=air*air;
            var pressed=0.0;
            if touch {
                let response=field.contact[min(u32(aux.root.w),24u)].xy;
                constrain=response.x>0. && h>0.002;
                anchor=world_base;
                // The terrain plane represents the top of the snow. Keep both
                // contact samples within the exposed part of a short tip.
                let rotation=mat3x3<f32>(field.transform[0].xyz,field.transform[1].xyz,field.transform[2].xyz);
                let reach=select(1.,min(1.,free_height/0.43),burial>0.);
                let offset=0.19*reach*reach;
                let low=plant_contact(world_base+rotation*vec3<f32>(0.0,0.13*reach,0.0),response.y);
                let mid=plant_contact(world_base+rotation*vec3<f32>(offset*bend.x,0.43*reach,offset*bend.y),response.y);
                let load=mix(mid,low,smoothstep(-0.06,0.06,low.w-mid.w));
                let push=(transpose(rotation)*load.xyz).xz;
                pressed=response.x*smoothstep(0.0,0.39,load.w);
                let direction=push/max(length(push),0.035);
                // Prepared exclusion masks only reserve the wind envelope.
                var amplitude=1.12;
                if field.exclusion.y>0u {
                    amplitude=select(0.0,0.45,bitcast<f32>(field.wind.w)>0.0);
                }
                bend=mix(bend,direction*amplitude,pressed);
            }
            // Keep the same stiffness scale as snow rises. Both h²/H and
            // its slope 2h/H vanish where the blade emerges.
            let ratio=h/max(field.shape[0].y,0.05);
            let compliance=mix(ratio,min(ratio,0.94),pressed);
            position+=vec3<f32>(bend.x*h*compliance,-0.5*dot(bend,bend)*h*compliance*compliance,bend.y*h*compliance);
            // Slope uses the first power of exposed length. Preserve the
            // existing body-contact correction on top of the fluid response.
            let slope=bend+(wind_bend-current)*(air*submerged*(1.-pressed));
            normal.y-=dot(normal.xz,slope)*2.0*compliance;
            normal=normalize(normal);
        }
        let height=clamp((v.p.y-aux.root.y)/field.profile[1].w,0.0,1.0);
        color=field.color.xyz*aux.center.w*(0.94+f32(seed&255u)/255.0*0.12)*mix(0.68,1.06,sqrt(height));
        if field.domain.y>0u && v.p.w>0.0 {
            let rgb=u32(v.p.w);
            color=vec3<f32>(f32((rgb>>16u)&255u),f32((rgb>>8u)&255u),f32(rgb&255u))/255.0;
            color*=0.94+f32(seed&255u)/255.0*0.12;
            if u32(aux.root.w)!=field.domain.z {
                let along=clamp(v.n.w,0.0,1.0);
                if field.gradient.w>0.0 {
                    color=mix(field.gradient.xyz,color,smoothstep(0.0,1.0,along));
                } else {
                    let height=clamp((v.p.y-aux.root.y)/aux.center.w,0.0,1.0);
                    color*=mix(0.70,1.08,sqrt(height));
                }
            }
        }
        if tufted {
            // Dry patches: tips turn first, then whole blades where it is driest.
            let n=patch_noise(xz)+(f32(field_hash(tuft_id^0x7a3d1u)&65535u)/65536.0-0.5)*0.25;
            let dry=smoothstep(1.0-field.clumps[1].y-0.12,1.0-field.clumps[1].y+0.12,n);
            let along=clamp((position.y-base.y)/max(field.shape[0].y,0.05),0.0,1.0);
            let tone=0.88+f32(field_hash(tuft_id^0x3b9u)&255u)/255.0*0.24;
            color=mix(color*tone,field.clumps[2].xyz*mix(0.75,1.05,along),dry*mix(0.45,1.0,along));
        }
        // A bent crest turns the blades' lit, paler side toward the sky.
        let lift=clamp((position.y-base.y-burial)/max(field.shape[0].y,0.05),0.0,1.0);
        color*=1.0+field.waves[1].w*wave_crest*(0.4+0.6*lift);
        color=mix(color,vec3<f32>(dot(color,vec3<f32>(0.3,0.5,0.2))),field.waves[1].w*wave_crest*0.25);
    }
    if excluded {position.y=-1000000.0;hidden=true;}
    if field.domain.y>0u {
        position=(field.transform*vec4<f32>(position,1.0)).xyz;
        // Resolve body exclusion at the height actually shown on screen.
        if burial>0. {position-=field.transform[1].xyz*burial;}
        if constrain {position=plant_boundary(anchor,position);}
        normal=normalize((field.transform*vec4<f32>(normal,0.0)).xyz);
    }
    var out:VertexOut;out.clip=globals.view_projection*vec4<f32>(position,1.0);out.world=position;
    out.normal=normal;
    out.color=color;out.rest=position;out.material=0u;out.material_projection_weights=abs(out.normal);if hidden {out.clip=vec4<f32>(2.0,2.0,2.0,1.0);}return out;
}
// Same regional coordinates and transition weights as runoff_at. Decode
// depth in metres before interpolation so the shoreline stays continuous.
fn blade_water_cell(level:u32,p:vec2<u32>)->vec3<f32>{
    let i=level*1024u+p.y*32u+p.x;
    let word=field.water[i/4u][i%4u];
    if word==0u {return vec3<f32>(0.);}
    let velocity=(vec2<f32>(f32((word>>16u)&255u),f32(word>>24u))-128.)/31.;
    return vec3<f32>(velocity,f32(word&65535u)*0.001);
}
fn blade_water(p:vec2<f32>)->vec3<f32>{
    var sum=vec3<f32>(0.);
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
        let a=mix(blade_water_cell(l,i),blade_water_cell(l,i+vec2<u32>(1,0)),t.x);
        let b=mix(blade_water_cell(l,i+vec2<u32>(0,1)),blade_water_cell(l,i+vec2<u32>(1,1)),t.x);
        sum+=w*mix(a,b,t.y);
        left-=w;
        if left<=0. {break;}
    }
    return sum;
}
@vertex fn vs_field(@location(0) block:vec4<u32>,@builtin(vertex_index) vertex:u32)->VertexOut{return field_surface(block,vertex,false);}
@vertex fn vs_field_shadow(@location(0) block:vec4<u32>,@builtin(vertex_index) vertex:u32)->ShadowOut{let v=field_surface(block,vertex,true);var out:ShadowOut;out.clip=globals.shadow_projection*vec4<f32>(v.world,1.0);out.rest=v.rest;out.material=0u;if v.world.y < -900000.0 {out.clip=vec4<f32>(2.0,2.0,2.0,1.0);}return out;}
@fragment fn fs_field(in:VertexOut,@builtin(front_facing)front:bool)->@location(0)vec4<f32>{
    // Native botanical blades are closed skins. Their near-coincident back
    // skins must not compete with the visible front skin in the depth buffer.
    if field.domain.y>0u && !front {discard;}
    var v=in;if !front {v.normal=-v.normal;}
    let color=shade_surface_with_map(v,true,-1.,false,field.domain.y>0u).color;
    if outside_horizon(in.world){discard;}
    return vec4<f32>(color,1.0);
}
// Planet grass: closed blade skins are back-face culled by the pipeline and
// the horizon limit is applied per plant in the vertex stage. No discard here.
@fragment fn fs_field_front(in:VertexOut)->@location(0)vec4<f32>{
    return vec4<f32>(shade_surface_with_map(in,true,-1.,false,true).color,1.0);
}
// Planet grass from generated levels: thin laminae are single sheets shaded
// on whichever side faces the camera.
@fragment fn fs_field_sheet(in:VertexOut,@builtin(front_facing)front:bool)->@location(0)vec4<f32>{
    var v=in;if !front {v.normal=-v.normal;}
    let blade_light=field.blade_light.x>0.0 || field.blade_light.y>0.0;
    var sun_map=-1.;
    if blade_light {sun_map=visibility(in.world);}
    var color=shade_surface_with_map(v,true,sun_map,true,true).color;
    if blade_light {
        // Thin blades: sun seen through them, and a waxy sheen off them.
        let l=-normalize(globals.light.xyz);let e=normalize(globals.view_position.xyz-in.world);
        let lit=sun_map*(1.0-globals.light.w);
        let through=pow(clamp(dot(-e,l),0.0,1.0),3.0)*(0.4+0.6*clamp(dot(-normalize(v.normal),l)*0.5+0.5,0.0,1.0));
        let h=normalize(l+e);
        let sheen=pow(max(dot(normalize(v.normal),h),0.0),28.0)*max(dot(normalize(v.normal),l),0.0);
        color+=globals.direct_light.xyz*lit*(in.color*vec3<f32>(1.1,1.2,0.75)*through*field.blade_light.x+vec3<f32>(sheen*field.blade_light.y));
    }
    return vec4<f32>(color,1.0);
}

// The index list is stored once per template. Instance identity selects a
// planting slot inside the existing spatial block, without expanded indices.
fn shared_field_surface(occurrence:u32,template_vertex:u32,shadow:bool)->VertexOut {
    let slots=field.grid.z*field.grid.z;
    let block=field_commands[occurrence/slots];
    let vertex=template_vertex+(occurrence%slots)*field.levels[block.w].y;
    return field_surface(block,vertex,shadow);
}
@vertex fn vs_field_shared(@builtin(instance_index) occurrence:u32,
    @builtin(vertex_index) template_vertex:u32)->VertexOut {
    return shared_field_surface(occurrence,template_vertex,false);
}
@vertex fn vs_field_shared_shadow(@builtin(instance_index) occurrence:u32,
    @builtin(vertex_index) template_vertex:u32)->ShadowOut {
    let v=shared_field_surface(occurrence,template_vertex,true);
    var out:ShadowOut;out.clip=globals.shadow_projection*vec4<f32>(v.world,1.0);
    out.rest=v.rest;out.material=0u;
    if v.world.y < -900000.0 {out.clip=vec4<f32>(2.0,2.0,2.0,1.0);}
    return out;
}

// A single cutout per coarse terrain sample, oriented along the local grade.
struct MeadowVertex {
    @builtin(position) clip:vec4<f32>,
    @location(0) world:vec3<f32>,
    @location(1) uv:vec2<f32>,
    @location(2) tint:vec3<f32>,
}
@vertex fn vs_meadow(@location(0) data:vec4<u32>, @builtin(vertex_index) vertex:u32)->MeadowVertex {
    var out:MeadowVertex;
    out.clip=vec4<f32>(2.,2.,2.,1.);
    let base=bitcast<vec3<f32>>(data.xyz);
    let root=(field.transform*vec4<f32>(base,1.)).xyz;
    let projected=globals.view_projection*vec4<f32>(root,1.);
    if projected.w<=0. || any(abs(projected.xy)>vec2<f32>(projected.w*1.18+8.)) {return out;}
    let eye=globals.view_position.xyz-root;
    let d=length(eye);
    let end=field.shape[1].y;
    let weight=smoothstep(field.shape[1].x*0.72,end*0.9,d)*(1.-smoothstep(end*1.75,end*2.75,d));
    let seed=field_hash(data.x^field_hash(data.z));
    let gain=smoothstep(0.,0.28,weight-0.72*f32(seed&255u)/255.);
    if gain<=0. || dot(eye,eye)<0.01 {return out;}
    let up=field.transform[1].xyz;
    let right=cross(up,eye);
    if dot(right,right)<0.0001 {return out;}
    let dir=normalize(right);
    let across=vec2<f32>(dot(dir,field.transform[0].xyz),dot(dir,field.transform[2].xyz));
    let grade=unpack2x16snorm(data.w)*4.;
    let uv=array<vec2<f32>,6>(vec2<f32>(0.,0.),vec2<f32>(1.,0.),vec2<f32>(1.,1.),
        vec2<f32>(0.,0.),vec2<f32>(1.,1.),vec2<f32>(0.,1.))[vertex];
    let jitter=unpack2x16snorm(field_hash(seed))*0.56;
    let offset=jitter+across*(uv.x-0.5)*(1.8+0.8*f32((seed>>8u)&255u)/255.);
    var h=mix(field.shape[0].x,field.shape[0].y,f32(seed>>16u)/65535.);
    if field.snow.metric.x>0. {h-=field_snow_depth(root);}
    if h<=0. {return out;}
    var bend=vec2<f32>(0.);
    if field.wind.z>0u {bend=field_bend(root);}
    if field.peak.z>0. && globals.runoff_levels[0].w>0. {
        let r=vec4<f32>(root,1.);
        let water=blade_water(vec2<f32>(dot(r,globals.film_x),dot(r,globals.film_z))+globals.film_origin.xy);
        bend*=1.-smoothstep(0.,h,water.z);
    }
    let tip=offset+bend*uv.y*h;
    let y=dot(grade,offset)+mix(-0.23,h*gain,uv.y);
    out.world=(field.transform*vec4<f32>(base+vec3<f32>(tip.x,y,tip.y),1.)).xyz;
    out.clip=globals.view_projection*vec4<f32>(out.world,1.);
    out.uv=uv;
    let normal=normalize(up-grade.x*field.transform[0].xyz-grade.y*field.transform[2].xyz);
    let diffuse=max(0.,dot(normal,-normalize(globals.light.xyz)));
    var tint=globals.planet_space.xyz;
    if globals.grass_far[0].w>0. {
        let share=globals.grass_far[0].w;
        let patchiness=meadow_patch(base.xz,0.25);
        tint=mix(tint,globals.grass_far[0].xyz*0.9,smoothstep(0.88-share,1.12-share,patchiness)*0.75);
    }
    out.tint=tint*(0.8+0.4*f32(seed&255u)/255.)*(0.5+0.5*diffuse);
    return out;
}
@fragment fn fs_meadow(in:MeadowVertex)->@location(0)vec4<f32>{
    let light=vec3<f32>(globals.light.w)+(1.-globals.light.w)*visibility(in.world)*globals.direct_light.xyz;
    let u=in.uv.x*24.;
    let strand=f32(field_hash(u32(floor(u)))&255u)/255.;
    let top=0.64+0.36*strand-0.22*abs(fract(u)-0.5);
    let edge=abs(in.uv.x-0.5)*2.;
    let color=atmosphere_surface(in.tint*light*(0.24+0.72*in.uv.y),in.world);
    if outside_horizon(in.world) || in.uv.y>top-0.42*edge*edge || strand<0.09 {discard;}
    return vec4<f32>(color,1.);
}
