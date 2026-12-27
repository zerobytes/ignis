@group(0) @binding(20) var channel_tiles:texture_2d_array<f32>;

// Metric coordinates, filtered identically for colour, roughness, occlusion and height.
fn channel_tile(p:vec2<f32>,fp:f32,layer:i32,metric:vec2<f32>)->SurfaceSample {
    let uv=p/metric.x;
    let lod=log2(max(1.,fp*f32(textureDimensions(channel_tiles,0).x)/metric.x));
    let color=textureSampleLevel(channel_tiles,fixed_sampler,uv,layer,lod);
    let mask=textureSampleLevel(channel_tiles,fixed_sampler,uv,layer+1,lod);
    let linear=pow((color.rgb+0.055)/1.055,vec3<f32>(2.4));
    let albedo=linear*(0.38+0.62*mask.g);
    return SurfaceSample(vec4<f32>(albedo,color.a),vec4<f32>(1.,(mask.r-0.5)*metric.y,1.,1.),vec4<f32>(0.));
}

fn mapped_channel(v:VertexOut,fp:f32)->SurfaceSample {
    let p=v.material_projection_weights.yz;
    let metric=globals.channel_metric;
    let n=normalize(v.normal);
    if v.chart0.w>3.5 {
        let q=v.chart1.xyz+vec3<f32>(fract(round(p.x)*vec3<f32>(0.071,0.137,0.387)))*metric.x;
        let weights=n*n*n*n;
        let planes=array<vec2<f32>,3>(q.zy,q.xz,q.xy);
        var color=vec4<f32>(0.);
        var rise=0.;
        var total=0.;
        var grain=0.;
        let seed=u32(round(p.x))+317u;
        for(var j=0u;j<3u;j++){
            let w=max(0.,weights[j]-0.005);
            if w>0. {
                let tile=channel_tile(planes[j],fp,0,metric.xy);
                // Project mineral grains in the same planes as the maps.
                // A single oblique projection streaks across steep faces.
                let cell=planes[j];
                let salt=seed+109u*j;
                grain+=w*(0.92*(marble_noise(cell,47,salt,fp)-0.5)
                    +0.72*(marble_noise(cell,88,salt+1u,fp)-0.5));
                color+=w*tile.color;
                rise+=w*tile.response.y;
                total+=w;
            }
        }
        color/=total;
        let mottling=meadow_wave_noise((q.xz+q.y*vec2<f32>(0.66,-0.53))*1.37);
        let weather=stone_weathering(q,p,seed,fp,mottling);
        let tone=mix(vec3<f32>(0.69,0.82,0.96),vec3<f32>(1.06,1.01,0.96),p.y);
        let grey=dot(color.rgb,vec3<f32>(0.2126,0.7152,0.0722));
        let mineral=mix(color.rgb,vec3<f32>(grey),0.58)*tone;
        let chips=grain/total;
        let joint=0.45*weather.y;
        let albedo=mineral*(1.03+0.84*mottling)*(1.+0.76*chips)*(1.-0.72*joint)
            +vec3<f32>(0.11,0.117,0.12)*smoothstep(0.15,0.54,chips);
        let height=rise/total+metric.y*(0.042*chips-0.13*joint);
        return SurfaceSample(vec4<f32>(albedo,color.w),vec4<f32>(1.,height,1.,1.),vec4<f32>(0.));
    }
    let field=meadow_wave_noise(p*0.49);
    let grain=meadow_wave_noise(p*3.25);
    let cover=smoothstep(0.01,0.96,v.chart0.x+0.21*(grain-0.5));
    let steep=1.-smoothstep(0.48,0.85,abs(dot(n,ambient_up())));
    let bare=smoothstep(0.08,0.93,max(steep,v.chart0.y)+0.35*(grain-0.5));
    let gravel=smoothstep(0.,0.82,v.chart0.z+0.37*(field-0.5));
    // Blend independently rotated patches so the same large cobble never
    // repeats in rows. The same mixture applies to the relief.
    let a=channel_tile(p,fp,2,metric.zw);
    let b=channel_tile(vec2<f32>(0.8*p.x-0.6*p.y,0.6*p.x+0.8*p.y),fp,2,metric.zw);
    var bed_sample=sample_mix(a,b,smoothstep(0.32,0.68,field+0.18*(grain-0.5)));
    let coarse=0.29+0.71*gravel;
    let sand=vec3<f32>(0.29,0.20,0.115)*(0.55+0.6*grain+0.25*field);
    bed_sample.color=vec4<f32>(mix(sand,bed_sample.color.rgb,coarse),bed_sample.color.w);
    bed_sample.response.y*=coarse;
    if bare>0. {bed_sample=sample_mix(bed_sample,channel_tile(p,fp,0,metric.xy),bare);}
    bed_sample.response.x=cover;
    bed_sample.response.y*=cover;
    return bed_sample;
}

// One offset/count per spatial cell followed by pairs of obstacle records.
// In a moving character frame the obstacles and water share world coordinates.
@group(0) @binding(21) var<storage,read> river_grid:ProceduralData;
fn river_wake(world:vec3<f32>,p:vec2<f32>,flow:vec2<f32>,foot:f32)->Wake {
    var wake=Wake(flow,vec2<f32>(0.),0.);
    let distance_fade=1.-smoothstep(60.,94.,length(world.xz));
    if distance_fade<=0. || globals.water_projection.z==0. {return wake;}
    let cell=vec2<u32>(floor(world.xz/6.)+16.);
    let span=river_grid.items[cell.y*32u+cell.x];
    let basis=transpose(mat2x2<f32>(globals.film_x.xz,globals.film_z.xz));
    let time=globals.film_water.y;
    var foam=0.;
    var turbulence=0.;
    for(var j=0u;j<u32(span.y);j++){
        let index=u32(span.x)+2u*j;
        let body=river_grid.items[index];
        let r=body.z;
        let delta=basis*(world.xz-body.xy);
        if dot(delta,delta)>56.25*r*r {continue;}
        let motion=river_grid.items[index+1u];
        let relative=flow-basis*motion.xy;
        let speed=length(relative);
        if speed<0.02 {continue;}
        let axis=relative/speed;
        let across=vec2<f32>(-axis.y,axis.x);
        let u=dot(delta,axis)/r;
        let v=dot(delta,across)/r;
        let d=length(delta)/r;
        let amount=body.w*distance_fade*(1.-smoothstep(5.,7.5,d))
            *(1.-smoothstep((0.65+0.48*abs(u))*r+0.08,(2.2+0.92*abs(u))*r+0.28,abs(world.y-motion.z)));
        if amount<=0. {continue;}
        // Potential flow around a cylinder. Cancel radial velocity at the
        // upstream face, accelerate along both flanks and shelter the lee.
        let radial=delta/max(0.001,length(delta));
        let side=amount/max(1.,d*d);
        let travel=max(u,0.);
        // Fixed time frequency across each wake avoids spatial phase jumps
        // as the speed varies down a reach. The clock wraps every 600 s.
        let frequency=clamp(round(60./r),30.,240.)/100.;
        let phase=travel*4.6-time*6.2831853*frequency;
        let swing=0.34*sin(phase*0.5)*smoothstep(0.,3.,u);
        let lee=smoothstep(0.,1.,u)*(1.-smoothstep(0.1,1.2+0.12*travel,abs(v-swing)));
        wake.flow+=side*(relative-2.*radial*dot(relative,radial))-0.72*amount*lee*relative;
        let activity=sqrt(amount)*smoothstep(0.02,0.55,speed);
        let distortion=meadow_wave_noise(delta*5.4+vec2<f32>(sin(phase),cos(phase))*0.45)-0.5;
        let crest=1.-smoothstep(0.03,0.46,abs(d-1.04+0.46*distortion));
        let arms=1.-smoothstep(0.04,0.51+0.065*travel,abs(abs(v-swing)-0.92-0.13*travel+0.39*distortion));
        let trail=arms*smoothstep(0.,1.3,u)*(1.-smoothstep(2.,7.,u));
        let eddy=lee*(0.58+0.42*cos(phase+v*2.));
        wake.slope+=activity*(0.17*crest*radial+across*(0.11*trail*sign(v)+0.105*eddy*sin(phase)));
        turbulence+=activity*(crest+trail+0.85*eddy);
        foam+=activity*(0.28+0.72*smoothstep(0.35,2.1,speed))*
            (0.60*crest*(1.-smoothstep(-0.15,0.9,u))+0.75*trail+0.55*eddy);
    }
    if turbulence>0. {
        // Advect broken highlights with the deflected current.
        let motion=wake.flow*min(1.,2.6/max(0.001,length(wake.flow)));
        let swirls=current_ripples(p,motion,1.7)/max(0.28,length(motion));
        let phase=fract(time*3.);
        let other=fract(phase+0.5);
        let q=p+0.022*swirls;
        let grain=mix(meadow_wave_noise((q-motion*((phase-0.5)/3.))*31.),
                      meadow_wave_noise((q-motion*((other-0.5)/3.))*31.),
                      smoothstep(0.,0.5,abs(phase-0.5)));
        let breakup=0.56*mix(0.5,grain,meadow_fade(0.032,foot))
            +0.44*meadow_wave_noise(q*7.+0.33*swirls);
        wake.slope+=0.096*min(1.,turbulence)*swirls;
        wake.foam=min(0.82,foam)*(0.08+0.88*smoothstep(0.36,0.74,breakup));
    }
    return wake;
}
