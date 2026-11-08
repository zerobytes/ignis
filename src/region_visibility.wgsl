override dispatch_limit:u32=65535u;
struct Params { vp:mat4x4<f32>, view:vec4<f32>, config:vec4<u32>, metric:f32, leaves:u32, index_stride:u32, batch:u32 };
struct Instance {world:mat4x4<f32>,color:vec3<f32>,material:u32};
struct Region {lo:vec3<f32>,first:u32,hi:vec3<f32>,count:u32};
@group(0) @binding(0) var<uniform> p:Params;
@group(0) @binding(1) var depth:texture_depth_2d;
@group(0) @binding(2) var<storage,read> source:array<Instance>;
@group(0) @binding(3) var<storage,read> regions:array<Region>;
@group(0) @binding(4) var<storage,read_write> indices:array<u32>;
@group(0) @binding(5) var<storage,read_write> args:array<u32>;
@group(0) @binding(6) var fine:texture_2d<f32>;
@group(0) @binding(7) var coarse:texture_2d_array<f32>;
@group(0) @binding(8) var<storage,read> object_args:array<u32>;
fn subtree(index:u32)->vec4<u32> {
    let first=index*256u;let count=min(256u,p.leaves-first);
    let levels=32u-countLeadingZeros(count-1u);
    return vec4<u32>(index*511u,levels,first,count);
}
@group(0) @binding(9) var<storage,read_write> jobs:array<vec4<u32>>;
@group(0) @binding(10) var<storage,read_write> offsets:array<vec4<u32>>;
@group(0) @binding(11) var<storage,read> source_indices:array<u32>;
fn original_index(corner:u32)->u32 {
    if p.index_stride==2u { return (source_indices[corner/2u]>>((corner%2u)*16u))&65535u; }
    if p.index_stride==4u { return source_indices[corner]; }
    return corner;
}
fn visible(r:Region, m:mat4x4<f32>, magnitude:mat4x4<f32>)->bool {
    var lo=vec2<f32>(1e30);var hi=vec2<f32>(-1e30);var nearest=0.0;
    for(var k=0u;k<8u;k++) {
        let point=vec3<f32>(select(r.lo.x,r.hi.x,(k&1u)!=0u),select(r.lo.y,r.hi.y,(k&2u)!=0u),select(r.lo.z,r.hi.z,(k&4u)!=0u));
        let q=m*vec4<f32>(point,1.0);
        let error=(magnitude*vec4<f32>(abs(point),1.0))*(64.0*0.00000011920928955078125);
        if !(q.w>error.w && q.z>error.z) {return true;}
        nearest=max(nearest,p.metric/(q.w-error.w));
        for(var sign=-1.0;sign<=1.0;sign+=2.0) {
            let denominator=q.w+sign*error.w;
            lo=min(lo,(q.xy-error.xy)/denominator);hi=max(hi,(q.xy+error.xy)/denominator);
        }
    }
    if !(nearest>0.0 && nearest<1.0) {return true;}
    let lower=vec2<f32>(lo.x*.5+.5,.5-hi.y*.5)*p.view.xy-vec2<f32>(2.0);
    let upper=vec2<f32>(hi.x*.5+.5,.5-lo.y*.5)*p.view.xy+vec2<f32>(2.0);
    // Large/invalid/near-plane projections retain source. Bounds are not coverage.
    if any(lower>upper) {return true;}
    var tile=16.0;
    var mip=0u;
    if tile==16.0 {
        let span=max(upper.x-lower.x,upper.y-lower.y);
        mip=min(u32(max(0.0,ceil(log2(max(1.0,span/16.0))))),textureNumLayers(coarse)-1u);
        tile=16.0*f32(1u<<mip);
    }
    let scale=1u<<mip;
    var size=vec2<i32>((textureDimensions(coarse)+scale-1u)/scale);
    if tile==1.0 {size=vec2<i32>(textureDimensions(depth));}
    if tile==4.0 {size=vec2<i32>(textureDimensions(fine));}
    let a=clamp(vec2<i32>(floor(lower/tile)),vec2<i32>(0),size-1);
    let b=clamp(vec2<i32>(floor(upper/tile)),vec2<i32>(0),size-1);
    let candidate=p.view.z-p.view.w*nearest;
    for(var y=a.y;y<=b.y;y++) {for(var x=a.x;x<=b.x;x++) {
        var d=0.0;
        if tile==1.0 {d=textureLoad(depth,vec2<i32>(x,y),0);}
        else if tile==4.0 {d=textureLoad(fine,vec2<i32>(x,y),0).x;}
        else {d=textureLoad(coarse,vec2<i32>(x,y),i32(mip),0).x;}
        // One uncovered tile already proves that this bound cannot be rejected.
        let occluder=p.view.z-p.view.w*d;
        let tied=select(candidate<=occluder+0.00000048,candidate>=occluder-0.00000048,p.view.w<0.0);
        if nearest*1.00001>=d || tied {return true;}
    }}
    return false;
}
// Reuse current-frame object compaction before scheduling any subtrees. Fully
// rejected objects dispatch no regional work, independent of mesh complexity.
@compute @workgroup_size(1) fn prepare_roots() {
    let at=p.config.y*5u;
    args[at]=p.config.z;args[at+1u]=object_args[p.batch*8u+1u];args[at+2u]=1u;
}
// A workgroup cooperatively visits a subtree breadth-first. Hidden parents
// suppress all child bound loads/projections; there is no source-face scan.
var<workgroup> node_visible:array<u32,511>;
@compute @workgroup_size(64) fn traverse(@builtin(workgroup_id) group:vec3<u32>,@builtin(local_invocation_index) lane:u32) {
    let root=subtree(group.x);let world=source[p.config.x+group.y].world;
    let m=p.vp*world;
    let magnitude=mat4x4<f32>(abs(p.vp[0]),abs(p.vp[1]),abs(p.vp[2]),abs(p.vp[3]))
        *mat4x4<f32>(abs(world[0]),abs(world[1]),abs(world[2]),abs(world[3]));
    let capacity=1u<<root.y;
    for(var width=1u;width<=256u;width*=2u) {
        let first=width-1u;
        for(var item=lane;item<width;item+=64u) {
            if width>capacity {continue;}
            let index=first+item;var keep=0u;
            var parent=1u;if index>0u {parent=node_visible[(index-1u)/2u];}
            if parent!=0u {
                let r=regions[root.x+index];
                if r.count!=0xffffffffu {keep=select(0u,1u,visible(r,m,magnitude));}
            }
            node_visible[index]=keep;
        }
        workgroupBarrier();
    }
    // Only one lane emits source-order intervals. Classification is parallel;
    // this small integer prefix has at most256 entries and no shared scan races.
    if lane==0u {
        var leaves=0u;var vertices=0u;
        for(var item=0u;item<root.w;item+=1u) {
            if node_visible[capacity-1u+item]==0u {continue;}
            let r=regions[root.x+capacity-1u+item];
            jobs[group.y*p.leaves+root.z+leaves]=vec4<u32>(r.first,r.count,vertices,0u);
            leaves+=1u;vertices+=r.count;
        }
        offsets[group.y*p.config.z+group.x]=vec4<u32>(leaves,vertices,0u,0u);
    }
}
// Prefix only roots, not faces. Draw arguments and the scatter dispatch remain
// entirely on the GPU. Source intervals are emitted in their original order.
@compute @workgroup_size(1) fn prefix_roots() {
    var global_jobs=0u;
    let instances=object_args[p.batch*8u+1u];
    for(var instance=0u;instance<p.config.y;instance+=1u) {
        let a=instance*5u;
        args[a]=0u;args[a+1u]=1u;args[a+2u]=instance*p.config.w;
        args[a+3u]=0u;args[a+4u]=0u;
        if instance>=instances {continue;}
        var vertices=0u;
        for(var root=0u;root<p.config.z;root+=1u) {
            let task=instance*p.config.z+root;let record=offsets[task];
            offsets[task]=vec4<u32>(global_jobs,vertices,record.x,record.y);
            global_jobs+=record.x;vertices+=record.y;
        }
        args[a]=vertices;
    }
    let dispatch=p.config.y*5u;
    let columns=min(dispatch_limit,256u);
    args[dispatch]=min(global_jobs,columns);args[dispatch+1u]=(global_jobs+columns-1u)/columns;args[dispatch+2u]=1u;
}
@compute @workgroup_size(64) fn scatter_visible(@builtin(workgroup_id) group:vec3<u32>,@builtin(local_invocation_index) lane:u32) {
    // A two-dimensional indirect grid avoids a one-dimensional leaf-count cap.
    let job_id=group.x+group.y*min(dispatch_limit,256u);
    let tasks=object_args[p.batch*8u+1u]*p.config.z;
    let last=offsets[tasks-1u];if job_id>=last.x+last.z {return;}
    // Upper-bound lookup handles empty roots/instances without reading stale jobs.
    var lo=0u;var hi=tasks;
    while lo<hi {
        let mid=lo+(hi-lo)/2u;
        if offsets[mid].x<=job_id {lo=mid+1u;} else {hi=mid;}
    }
    let task=lo-1u;let record=offsets[task];
    let instance=task/p.config.z;let root=subtree(task%p.config.z);
    let job=jobs[instance*p.leaves+root.z+job_id-record.x];
    let index=lane*3u;if index>=job.y {return;}
    let destination=instance*p.config.w+record.y+job.z+index;
    indices[destination]=original_index(job.x+index);
    indices[destination+1u]=original_index(job.x+index+1u);
    indices[destination+2u]=original_index(job.x+index+2u);
}
