@group(0) @binding(0) var source: texture_2d<f32>;
@group(0) @binding(1) var<uniform> settings: vec4<f32>;
@vertex fn vs_main(@builtin(vertex_index) id:u32)->@builtin(position) vec4<f32> {
    let p=array<vec2<f32>,3>(vec2(-1.,-1.),vec2(3.,-1.),vec2(-1.,3.));
    return vec4(p[id],0.,1.);
}
// Compact fitted filmic curve; not an implementation of the full ACES pipeline.
fn display(p:vec2<i32>)->vec3<f32> {
    let size=vec2<i32>(textureDimensions(source));
    let x=max(textureLoad(source,clamp(p,vec2(0),size-vec2(1)),0).rgb*settings.x,vec3(0.));
    return clamp((x*(2.51*x+vec3(0.03)))/(x*(2.43*x+vec3(0.59))+vec3(0.14)),vec3(0.),vec3(1.));
}
fn luma(c:vec3<f32>)->f32 {return dot(c,vec3(.2126,.7152,.0722));}
// Edge-directed spatial reconstruction in display-linear color. No history/ghosting.
@fragment fn fs_main(@builtin(position) pos:vec4<f32>)->@location(0) vec4<f32> {
    let p=vec2<i32>(pos.xy);let c=display(p);
    if settings.y==0. {return vec4(c,1.);}
    let n=display(p+vec2(0,-1));let s=display(p+vec2(0,1));
    let e=display(p+vec2(1,0));let w=display(p+vec2(-1,0));
    let lc=luma(c);let ln=luma(n);let ls=luma(s);let le=luma(e);let lw=luma(w);
    let hi=max(lc,max(max(ln,ls),max(le,lw)));let lo=min(lc,min(min(ln,ls),min(le,lw)));
    let span=hi-lo;
    if span<max(.025,hi*.125) {return vec4(c,1.);}
    let horizontal=abs(ln+ls-2.*lc);let vertical=abs(le+lw-2.*lc);
    let neighbors=select((n+s)*.5,(e+w)*.5,vertical>horizontal);
    let subpixel=clamp(abs((ln+ls+le+lw)*.25-lc)/max(span,.0001),0.,1.);
    return vec4(mix(c,neighbors,subpixel*subpixel*.65),1.);
}
