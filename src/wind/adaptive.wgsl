// Same open-addressed directory and bilinear node layout as adaptive::Atlas.
// Channels 0 and 1 are velocity correction and integrated displacement/pressure.
fn air_column(p:vec3f, channel:u32)->vec4f {
    let key=vec2i(floor(p.xz*0.5));
    var addr=((u32(key.x)*73856093u)^(u32(key.y)*19349663u))&1023u;
    for(var probe=0u;probe<=256u;probe++){
        let entry=air_row(addr);
        if entry.w==0. {break;}
        if all(vec2i(entry.xy)==key) {
            let n=u32(entry.w);
            let loc=fract(p.xz*0.5)*entry.w;
            let a=min(vec2u(loc),vec2u(n-1u));
            let f=loc-vec2f(a);
            let stride=2u*(n+1u);
            let i=u32(entry.z)+a.y*stride+2u*a.x;
            let j=i+stride;
            let v=mix(mix(air_row(i),air_row(i+2u),f.x),mix(air_row(j),air_row(j+2u),f.x),f.y);
            let w=mix(mix(air_row(i+1u),air_row(i+3u),f.x),mix(air_row(j+1u),air_row(j+3u),f.x),f.y);
            let weight=clamp(1.-2.*(abs(p.y-v.w)-w.w),0.,1.);
            return select(v,w,channel==1u)*weight;
        }
        addr=(addr+1u)&1023u;
    }
    return vec4f(0.);
}
