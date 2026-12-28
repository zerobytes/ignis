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

// Each vertex of a triangular lattice owns one rigid texture frame.
// Neighbours share frames on their common edge, including the height map.
fn bank_patch(p:vec2<f32>,fp:f32,layer:i32,metric:vec2<f32>,cell:vec2<i32>)->SurfaceSample {
    let h=meadow_hash(bitcast<u32>(cell.x)*0x27d4eb2fu ^ bitcast<u32>(cell.y)*0x165667b1u ^ u32(layer+31));
    let shift=unpack2x16unorm(h);
    let angle=f32(meadow_hash(h)&65535u)*0.0000958738;
    let axis=vec2<f32>(cos(angle),sin(angle));
    let q=vec2<f32>(dot(axis,p),dot(vec2<f32>(-axis.y,axis.x),p));
    return channel_tile(q+shift*metric.x,fp,layer,metric);
}

fn bank_material(p:vec2<f32>,fp:f32,layer:i32,metric:vec2<f32>)->SurfaceSample {
    let grid=vec2<f32>(p.x-0.5773503*p.y,1.1547005*p.y)/(0.72*metric.x);
    let cell=vec2<i32>(floor(grid));
    let f=fract(grid);
    let upper=f.x+f.y>1.;
    let t=select(f,1.-f,upper);
    let bary=max(vec3<f32>(1.-t.x-t.y,t),vec3<f32>(0.));
    let w=bary*bary*bary;
    let a=bank_patch(p,fp,layer,metric,cell+select(vec2<i32>(0),vec2<i32>(1),upper));
    let b=bank_patch(p,fp,layer,metric,cell+select(vec2<i32>(1,0),vec2<i32>(0,1),upper));
    let c=bank_patch(p,fp,layer,metric,cell+select(vec2<i32>(0,1),vec2<i32>(1,0),upper));
    // Bias overlaps toward protruding grains to keep pebble edges distinct.
    let heights=vec3<f32>(a.response.y,b.response.y,c.response.y);
    let weights=w*exp2(heights*(3./max(metric.y,0.0001)));
    let k=weights/dot(weights,vec3<f32>(1.));
    return SurfaceSample(a.color*k.x+b.color*k.y+c.color*k.z,
        vec4<f32>(1.,dot(heights,k),1.,1.),vec4<f32>(0.));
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
    var bed_sample=bank_material(p,fp,2,metric.zw);
    let coarse=0.29+0.71*gravel;
    let sand=vec3<f32>(0.29,0.20,0.115)*(0.55+0.6*grain+0.25*field);
    bed_sample.color=vec4<f32>(mix(sand,bed_sample.color.rgb,coarse),bed_sample.color.w);
    bed_sample.response.y*=coarse;
    if bare>0. {bed_sample=sample_mix(bed_sample,bank_material(p,fp,0,metric.xy),bare);}
    bed_sample.response.x=cover;
    bed_sample.response.y*=cover;
    return bed_sample;
}
