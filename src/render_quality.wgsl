struct Params {
    // exposure, spatial AA, temporal AA this frame, history valid
    settings: vec4<f32>,
    // width, height
    size: vec4<f32>,
    // Inverse of this frame's jittered view projection (matches the depth).
    inverse_vp: mat4x4<f32>,
    // Previous frame's unjittered view projection (what the history holds).
    previous_vp: mat4x4<f32>,
    // This frame's unjittered view projection: its w is the view depth the
    // history keeps for the next frame's comparison.
    current_vp: mat4x4<f32>,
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
fn to_ycocg(c:vec3<f32>)->vec3<f32> {
    return vec3(dot(c,vec3(.25,.5,.25)),dot(c,vec3(.5,0.,-.5)),dot(c,vec3(-.25,.5,-.25)));
}
fn from_ycocg(c:vec3<f32>)->vec3<f32> {
    return vec3(c.x+c.y-c.z,c.x+c.z,c.x-c.y-c.z);
}
// History read with a 5-tap Catmull-Rom filter: bilinear reads soften the
// image a little every frame and, while the view moves, that softening piles
// up into a smear trailing behind the motion.
fn history_at(uv:vec2<f32>)->vec3<f32> {
    let size=params.size.xy;
    let position=uv*size;
    let center=floor(position-0.5)+0.5;
    let f=position-center;
    let w0=f*(-0.5+f*(1.-0.5*f));
    let w1=1.+f*f*(-2.5+1.5*f);
    let w2=f*(0.5+f*(2.-1.5*f));
    let w3=f*f*(-0.5+0.5*f);
    let w12=w1+w2;
    let t0=(center-1.)/size;
    let t3=(center+2.)/size;
    let t12=(center+w2/w12)/size;
    var c=textureSampleLevel(history,linear_clamp,vec2(t12.x,t0.y),0.).rgb*(w12.x*w0.y);
    c+=textureSampleLevel(history,linear_clamp,vec2(t0.x,t12.y),0.).rgb*(w0.x*w12.y);
    c+=textureSampleLevel(history,linear_clamp,t12,0.).rgb*(w12.x*w12.y);
    c+=textureSampleLevel(history,linear_clamp,vec2(t3.x,t12.y),0.).rgb*(w3.x*w12.y);
    c+=textureSampleLevel(history,linear_clamp,vec2(t12.x,t3.y),0.).rgb*(w12.x*w3.y);
    let total=w12.x*w0.y+w0.x*w12.y+w12.x*w12.y+w3.x*w12.y+w12.x*w3.y;
    return max(c/total,vec3(0.));
}
// Temporal antialiasing: every frame the camera is offset by a different
// sub-pixel amount, and the history (reprojected through the depth to where
// this point was last frame) accumulates those samples. Sub-pixel needles and
// blades resolve to their coverage instead of a shimmering dot pattern.
// Reprojection follows the nearest surface around the pixel, so silhouettes
// carry their own motion, and the history is clipped toward the colour spread
// of this frame's 3x3 neighbourhood: what moved, swayed in the wind or was
// just revealed does not leave a trail. The history keeps each pixel's view
// depth too: where the surface found there last frame is not the one this
// pixel shows now (a blade that swept past, a trunk the eye stepped beside),
// its colour is dropped instead of smeared over the new surface.
// Returns the colour and this pixel's view depth for the next frame.
fn temporal(p:vec2<i32>)->vec4<f32> {
    let c=hdr(p);
    let size_i=vec2<i32>(params.size.xy);
    let size=params.size.xy;
    let uv=(vec2<f32>(p)+vec2(0.5))/size;
    let own_z=textureLoad(depths,clamp(p,vec2(0),size_i-vec2(1)),0);
    let own_h=params.inverse_vp*vec4<f32>(uv.x*2.-1.,1.-uv.y*2.,min(own_z,0.9999999),1.);
    let own_world=own_h.xyz/own_h.w;
    let own_depth=(params.current_vp*vec4<f32>(own_world,1.)).w;
    if params.settings.w<0.5 {return vec4(c,own_depth);}
    var m1=vec3(0.);var m2=vec3(0.);
    var lo=vec3(1e9);var hi=vec3(-1e9);
    var z=1.;var nearest=p;
    for(var y=-1;y<=1;y+=1) { for(var x=-1;x<=1;x+=1) {
        let q=p+vec2(x,y);
        let t=to_ycocg(weighted(hdr(q)));
        m1+=t;m2+=t*t;lo=min(lo,t);hi=max(hi,t);
        let d=textureLoad(depths,clamp(q,vec2(0),size_i-vec2(1)),0);
        if d<z {z=d;nearest=q;}
    }}
    let mean=m1/9.;
    let sigma=sqrt(max(m2/9.-mean*mean,vec3(0.)));
    let near_uv=(vec2<f32>(nearest)+vec2(0.5))/size;
    let h=params.inverse_vp*vec4<f32>(near_uv.x*2.-1.,1.-near_uv.y*2.,min(z,0.9999999),1.);
    let q=params.previous_vp*vec4<f32>(h.xyz/h.w,1.);
    if q.w<=0. {return vec4(c,own_depth);}
    let previous=vec2<f32>(q.x/q.w*0.5+0.5,0.5-q.y/q.w*0.5)+(uv-near_uv);
    if any(previous<vec2(0.)) || any(previous>vec2(1.)) {return vec4(c,own_depth);}
    // The depth this pixel's surface had from last frame's eye, against the
    // nearest depth the history holds around where it was.
    let expected=(params.previous_vp*vec4<f32>(own_world,1.)).w;
    let at=vec2<i32>(previous*size);
    var held=1e9;
    for(var y=-1;y<=1;y+=1) { for(var x=-1;x<=1;x+=1) {
        let d=textureLoad(history,clamp(at+vec2(x,y),vec2(0),size_i-vec2(1)),0).a;
        held=select(held,d,abs(d-expected)<abs(held-expected));
    }}
    let mismatch=abs(held-expected)/max(expected,0.05);
    let trust=1.-smoothstep(0.1,0.3,mismatch);
    // Variance box, kept inside the min/max box, then clip the history along
    // the line to the neighbourhood mean (a clamp per channel shifts hue).
    // Moving, the history has been resampled and its surfaces have swayed:
    // trust it less and clip it tighter, so nothing trails behind the step.
    let motion=length((previous-uv)*size);
    let moving=clamp(motion/8.,0.,1.);
    let gamma=mix(1.25,1.0,moving);
    let box_lo=max(mean-sigma*gamma,lo);
    let box_hi=min(mean+sigma*gamma,hi);
    var past=to_ycocg(weighted(history_at(previous)));
    let extent=max((box_hi-box_lo)*0.5,vec3(1e-5));
    let centre=(box_hi+box_lo)*0.5;
    let offset=past-centre;
    let scaled=abs(offset/extent);
    let worst=max(scaled.x,max(scaled.y,scaled.z));
    if worst>1. {past=centre+offset/worst;}
    // Faster response while the view moves: less blur from resampling.
    let alpha=mix(mix(0.08,0.25,moving),1.,1.-trust);
    let current=to_ycocg(weighted(c));
    return vec4(unweighted(max(from_ycocg(mix(past,current,alpha)),vec3(0.))),own_depth);
}
@fragment fn fs_main(@builtin(position) pos:vec4<f32>)->Out {
    let p=vec2<i32>(pos.xy);
    var out:Out;
    if params.settings.z<0.5 {
        out.display=vec4(spatial(p),1.);
        out.history=vec4(hdr(p),0.);
        return out;
    }
    let resolved=temporal(p);
    out.history=resolved;
    out.display=vec4(tonemap(resolved.rgb),1.);
    return out;
}
