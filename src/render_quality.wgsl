struct Params {
    // exposure, spatial AA, temporal AA this frame, history valid
    settings: vec4<f32>,
    // width, height
    size: vec4<f32>,
    // Inverse of this frame's jittered view projection (matches the depth).
    inverse_vp: mat4x4<f32>,
    // Previous frame's unjittered view projection (what the history holds).
    previous_vp: mat4x4<f32>,
};
@group(0) @binding(0) var source: texture_2d<f32>;
@group(0) @binding(1) var<uniform> params: Params;
@group(0) @binding(2) var depths: texture_depth_2d;
@group(0) @binding(3) var history: texture_2d<f32>;
@group(0) @binding(4) var linear_clamp: sampler;
struct Out {
    @location(0) display: vec4<f32>,
    @location(1) history: vec4<f32>,
};
@vertex fn vs_main(@builtin(vertex_index) id:u32)->@builtin(position) vec4<f32> {
    let p=array<vec2<f32>,3>(vec2(-1.,-1.),vec2(3.,-1.),vec2(-1.,3.));
    return vec4(p[id],0.,1.);
}
fn hdr(p:vec2<i32>)->vec3<f32> {
    let size=vec2<i32>(textureDimensions(source));
    return max(textureLoad(source,clamp(p,vec2(0),size-vec2(1)),0).rgb*params.settings.x,vec3(0.));
}
// Compact fitted filmic curve; not an implementation of the full ACES pipeline.
fn tonemap(x0:vec3<f32>)->vec3<f32> {
    let x=max(x0,vec3(0.));
    return clamp((x*(2.51*x+vec3(0.03)))/(x*(2.43*x+vec3(0.59))+vec3(0.14)),vec3(0.),vec3(1.));
}
fn display(p:vec2<i32>)->vec3<f32> {return tonemap(hdr(p));}
fn luma(c:vec3<f32>)->f32 {return dot(c,vec3(.2126,.7152,.0722));}
// Bright samples weigh less while blending (x / (1 + luma)), so a lone
// highlight does not flicker or smear; `unweighted` inverts it.
fn weighted(c:vec3<f32>)->vec3<f32> {return c/(1.+luma(c));}
fn unweighted(t:vec3<f32>)->vec3<f32> {return t/max(1.-luma(t),1e-4);}
// Edge-directed spatial reconstruction in display-linear color. No history/ghosting.
fn spatial(p:vec2<i32>)->vec3<f32> {
    let c=display(p);
    if params.settings.y==0. {return c;}
    let n=display(p+vec2(0,-1));let s=display(p+vec2(0,1));
    let e=display(p+vec2(1,0));let w=display(p+vec2(-1,0));
    let lc=luma(c);let ln=luma(n);let ls=luma(s);let le=luma(e);let lw=luma(w);
    let hi=max(lc,max(max(ln,ls),max(le,lw)));let lo=min(lc,min(min(ln,ls),min(le,lw)));
    let span=hi-lo;
    if span<max(.025,hi*.125) {return c;}
    let horizontal=abs(ln+ls-2.*lc);let vertical=abs(le+lw-2.*lc);
    let neighbors=select((n+s)*.5,(e+w)*.5,vertical>horizontal);
    let subpixel=clamp(abs((ln+ls+le+lw)*.25-lc)/max(span,.0001),0.,1.);
    return mix(c,neighbors,subpixel*subpixel*.65);
}
// Temporal antialiasing: every frame the camera is offset by a different
// sub-pixel amount, and the history (reprojected through the depth to where
// this point was last frame) accumulates those samples. Sub-pixel needles and
// blades resolve to their coverage instead of a shimmering dot pattern. The
// history is clamped to this frame's 3x3 neighbourhood, so moving or newly
// revealed surfaces never smear.
fn temporal(p:vec2<i32>)->vec3<f32> {
    let c=hdr(p);
    if params.settings.w<0.5 {return c;}
    var lo=vec3(1e9);var hi=vec3(-1e9);
    for(var y=-1;y<=1;y+=1) { for(var x=-1;x<=1;x+=1) {
        let t=weighted(hdr(p+vec2(x,y)));
        lo=min(lo,t);hi=max(hi,t);
    }}
    let size=params.size.xy;
    let uv=(vec2<f32>(p)+vec2(0.5))/size;
    let z=min(textureLoad(depths,p,0),0.9999999);
    let h=params.inverse_vp*vec4<f32>(uv.x*2.-1.,1.-uv.y*2.,z,1.);
    let q=params.previous_vp*vec4<f32>(h.xyz/h.w,1.);
    if q.w<=0. {return c;}
    let previous=vec2<f32>(q.x/q.w*0.5+0.5,0.5-q.y/q.w*0.5);
    if any(previous<vec2(0.)) || any(previous>vec2(1.)) {return c;}
    let past=clamp(weighted(textureSampleLevel(history,linear_clamp,previous,0.).rgb),lo,hi);
    // Faster response while the view moves: less blur from resampling.
    let motion=length((previous-uv)*size);
    let alpha=mix(0.1,0.3,clamp(motion/16.,0.,1.));
    return unweighted(mix(past,weighted(c),alpha));
}
@fragment fn fs_main(@builtin(position) pos:vec4<f32>)->Out {
    let p=vec2<i32>(pos.xy);
    var out:Out;
    if params.settings.z<0.5 {
        out.display=vec4(spatial(p),1.);
        out.history=vec4(hdr(p),1.);
        return out;
    }
    let resolved=temporal(p);
    out.history=vec4(resolved,1.);
    out.display=vec4(tonemap(resolved),1.);
    return out;
}
