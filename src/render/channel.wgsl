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
        for(var j=0u;j<3u;j++){
            let w=max(0.,weights[j]-0.005);
            if w>0. {
                let tile=channel_tile(planes[j],fp,0,metric.xy);
                color+=w*tile.color;
                rise+=w*tile.response.y;
                total+=w;
            }
        }
        color/=total;
        let mottling=meadow_wave_noise((q.xz+q.y*vec2<f32>(0.66,-0.53))*1.37);
        let weather=stone_weathering(q,p,u32(round(p.x))+317u,fp,mottling);
        let tone=mix(vec3<f32>(0.69,0.82,0.96),vec3<f32>(1.06,1.01,0.96),p.y);
        let grey=dot(color.rgb,vec3<f32>(0.2126,0.7152,0.0722));
        let mineral=mix(color.rgb,vec3<f32>(grey),0.58)*tone;
        let chips=weather.x;
        let joint=weather.y;
        let albedo=mineral*(0.95+0.94*mottling)*(1.+0.88*chips)*(1.-0.72*joint)
            +vec3<f32>(0.11,0.117,0.12)*smoothstep(0.15,0.54,chips);
        let height=rise/total+metric.y*(0.055*chips-0.18*joint);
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
