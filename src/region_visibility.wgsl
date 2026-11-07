struct Params { vp:mat4x4<f32>, view:vec4<f32>, config:vec4<u32>, depth:vec4<f32> };
struct Instance {world:mat4x4<f32>,color:vec3<f32>,material:u32};
struct Region {lo:vec3<f32>,first:u32,hi:vec3<f32>,count:u32};
struct Args {count:u32,instances:u32,first:u32,base:u32,instance:u32};
@group(0) @binding(0) var<uniform> p:Params;
@group(0) @binding(1) var depth:texture_depth_2d;
@group(0) @binding(2) var<storage,read> source:array<Instance>;
@group(0) @binding(3) var<storage,read> regions:array<Region>;
@group(0) @binding(4) var<storage,read_write> indices:array<u32>;
@group(0) @binding(5) var<storage,read_write> args:array<Args>;
@group(0) @binding(6) var fine:texture_2d<f32>;
@group(0) @binding(7) var coarse:texture_2d<f32>;
@group(0) @binding(8) var<storage,read> face_regions:array<u32>;
@group(0) @binding(9) var<storage,read_write> flags:array<u32>;
@group(0) @binding(10) var<storage,read_write> ranks:array<u32>;
@group(0) @binding(11) var<storage,read_write> offsets:array<u32>;
fn visible(r:Region, world:mat4x4<f32>)->bool {
    let m=p.vp*world;
    let magnitude=mat4x4<f32>(abs(p.vp[0]),abs(p.vp[1]),abs(p.vp[2]),abs(p.vp[3]))
        *mat4x4<f32>(abs(world[0]),abs(world[1]),abs(world[2]),abs(world[3]));
    var lo=vec2<f32>(1e30);var hi=vec2<f32>(-1e30);var nearest=0.0;
    for(var k=0u;k<8u;k++) {
        let point=vec3<f32>(select(r.lo.x,r.hi.x,(k&1u)!=0u),select(r.lo.y,r.hi.y,(k&2u)!=0u),select(r.lo.z,r.hi.z,(k&4u)!=0u));
        let q=m*vec4<f32>(point,1.0);
        let error=(magnitude*vec4<f32>(abs(point),1.0))*(64.0*0.00000011920928955078125);
        if !(q.w>error.w && q.z>error.z) {return true;}
        nearest=max(nearest,p.depth.x/(q.w-error.w));
        for(var sign=-1.0;sign<=1.0;sign+=2.0) {
            let denominator=q.w+sign*error.w;
            lo=min(lo,(q.xy-error.xy)/denominator);hi=max(hi,(q.xy+error.xy)/denominator);
        }
    }
    if !(nearest>0.0 && nearest<1.0) {return true;}
    let lower=vec2<f32>(lo.x*.5+.5,.5-hi.y*.5)*p.view.xy-vec2<f32>(2.0);
    let upper=vec2<f32>(hi.x*.5+.5,.5-lo.y*.5)*p.view.xy+vec2<f32>(2.0);
    // Large/invalid/near-plane projections retain source. Bounds are not coverage.
    if any(lower>upper) || any(upper-lower>vec2<f32>(128.0)) {return true;}
    var tile=16.0;
    if all(upper-lower<=vec2<f32>(16.0)){tile=1.0;}
    else if p.depth.y>0.0 && all(upper-lower<=vec2<f32>(64.0)){tile=4.0;}
    var size=vec2<i32>(textureDimensions(coarse));
    if tile==1.0 {size=vec2<i32>(textureDimensions(depth));}
    if tile==4.0 {size=vec2<i32>(textureDimensions(fine));}
    let a=clamp(vec2<i32>(floor(lower/tile)),vec2<i32>(0),size-1);
    let b=clamp(vec2<i32>(floor(upper/tile)),vec2<i32>(0),size-1);
    let candidate=p.view.z-p.view.w*nearest;
    for(var y=a.y;y<=b.y;y++) {for(var x=a.x;x<=b.x;x++) {
        var d=0.0;
        if tile==1.0 {d=textureLoad(depth,vec2<i32>(x,y),0);}
        else if tile==4.0 {d=textureLoad(fine,vec2<i32>(x,y),0).x;}
        else {d=textureLoad(coarse,vec2<i32>(x,y),0).x;}
        // One uncovered tile already proves that this bound cannot be rejected.
        let occluder=p.view.z-p.view.w*d;
        let tied=select(candidate<=occluder+0.00000048,candidate>=occluder-0.00000048,p.view.w<0.0);
        if nearest*1.00001>=d || tied {return true;}
    }}
    return false;
}
var<workgroup> parent_visible:u32;
@compute @workgroup_size(64) fn classify(@builtin(global_invocation_id) id:vec3<u32>,@builtin(workgroup_id) group:vec3<u32>,@builtin(local_invocation_index) lane:u32){
    let world=source[p.config.x+id.y].world;
    if lane==0u {
        parent_visible=select(0u,1u,visible(regions[p.config.z+group.x],world));
    }
    workgroupBarrier();
    if id.x>=p.config.z{return;}
    // A rejected parent avoids projection and depth queries for every child.
    if parent_visible==0u {flags[id.y*p.config.z+id.x]=0u;return;}
    flags[id.y*p.config.z+id.x]=select(0u,1u,visible(regions[id.x],world));
}
var<workgroup> scan:array<u32,128>;
var<workgroup> total:u32;
@compute @workgroup_size(128) fn scan_faces(@builtin(workgroup_id) group:vec3<u32>,@builtin(local_invocation_index) lane:u32){
    let face=group.x*128u+lane;let faces=p.config.w/3u;
    var yes=0u;if face<faces {yes=flags[group.y*p.config.z+face_regions[face]];}
    scan[lane]=yes;workgroupBarrier();
    for(var shift=1u;shift<128u;shift*=2u){
        var before=0u;if lane>=shift{before=scan[lane-shift];}
        workgroupBarrier();scan[lane]+=before;workgroupBarrier();
    }
    if face<faces {ranks[group.y*faces+face]=select(0xffffffffu,scan[lane]-1u,yes!=0u);}
    if lane==127u {offsets[group.y*u32(p.depth.z)+group.x]=scan[lane];}
}
@compute @workgroup_size(64) fn scan_blocks(@builtin(workgroup_id) group:vec3<u32>,@builtin(local_invocation_index) lane:u32){
    let blocks=u32(p.depth.z);if lane==0u{total=0u;}workgroupBarrier();
    for(var block=0u;block<blocks;block+=64u){
        let index=block+lane;var count=0u;if index<blocks{count=offsets[group.x*blocks+index];}
        scan[lane]=count;workgroupBarrier();
        for(var shift=1u;shift<64u;shift*=2u){
            var before=0u;if lane>=shift{before=scan[lane-shift];}
            workgroupBarrier();scan[lane]+=before;workgroupBarrier();
        }
        let prefix=scan[lane]-count;
        if index<blocks{offsets[group.x*blocks+index]=total+prefix;}
        workgroupBarrier();if lane==63u{total+=scan[lane];}workgroupBarrier();
    }
    if lane==0u{args[group.x]=Args(total*3u,1u,group.x*p.config.w,0u,0u);}
}
@compute @workgroup_size(128) fn scatter(@builtin(workgroup_id) group:vec3<u32>,@builtin(local_invocation_index) lane:u32){
    let face=group.x*128u+lane;let faces=p.config.w/3u;if face>=faces{return;}
    let rank=ranks[group.y*faces+face];if rank==0xffffffffu{return;}
    let base=group.y*p.config.w+(offsets[group.y*u32(p.depth.z)+group.x]+rank)*3u;
    indices[base]=face*3u;indices[base+1u]=face*3u+1u;indices[base+2u]=face*3u+2u;
}
