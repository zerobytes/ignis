// Frustum culling of retained instance batches. Each job is one chunk of a
// batch; it keeps the chunk's camera- and light-visible instances, in order,
// and writes their indirect draw arguments.
struct Instance { world:mat4x4<f32>, color:vec3<f32>, material:u32 };
struct Job { start:u32, count:u32, vertices:u32, indexed:u32, lo:vec4<f32>, hi:vec4<f32> };
struct Args { count:u32, instances:u32, first:u32, base:u32, instance:u32, a:u32, b:u32, c:u32 };
struct View { camera:mat4x4<f32>, shadow:mat4x4<f32>, flags:vec4<u32> };
@group(0) @binding(0) var<uniform> view:View;
@group(0) @binding(1) var<storage,read> source:array<Instance>;
@group(0) @binding(2) var<storage,read> jobs:array<Job>;
@group(0) @binding(3) var<storage,read_write> camera_out:array<Instance>;
@group(0) @binding(4) var<storage,read_write> shadow_out:array<Instance>;
@group(0) @binding(5) var<storage,read_write> args:array<Args>;

fn row(m:mat4x4<f32>, i:u32)->vec4<f32> { return vec4<f32>(m[0][i],m[1][i],m[2][i],m[3][i]); }
// Conservative AABB-against-clip-volume test; invalid math fails open.
fn inside(clip:mat4x4<f32>, center:vec3<f32>, half:vec3<f32>)->bool {
    let r0=row(clip,0u); let r1=row(clip,1u); let r2=row(clip,2u); let r3=row(clip,3u);
    let planes=array<vec4<f32>,6>(r3+r0,r3-r0,r3+r1,r3-r1,r2,r3-r2);
    for(var i=0; i<6; i++) {
        let p=planes[i];
        let support=dot(p.xyz,center)+p.w+dot(abs(p.xyz),half);
        let margin=0.00001*(dot(abs(p.xyz),abs(center)+half)+abs(p.w)+1.0);
        if support==support && support< -margin { return false; }
    }
    return true;
}
var<workgroup> camera_flags:array<u32,64>;
var<workgroup> shadow_flags:array<u32,64>;
var<workgroup> camera_count:u32;
var<workgroup> shadow_count:u32;
@compute @workgroup_size(64) fn main(@builtin(workgroup_id) g:vec3<u32>, @builtin(local_invocation_index) lane:u32) {
    let index=g.x+g.y*65535u;
    if index>=arrayLength(&jobs) { return; }
    let job=jobs[index];
    if lane==0u { camera_count=0u; shadow_count=0u; }
    workgroupBarrier();
    let local_center=(job.lo.xyz+job.hi.xyz)*0.5;
    let local_half=(job.hi.xyz-job.lo.xyz)*0.5;
    for(var block=0u; block<job.count; block+=64u) {
        let n=block+lane;
        var seen=false;
        var lit=false;
        var item:Instance;
        if n<job.count {
            item=source[job.start+n];
            let m=item.world;
            let center=(m*vec4<f32>(local_center,1.0)).xyz;
            let half=abs(m[0].xyz)*local_half.x+abs(m[1].xyz)*local_half.y+abs(m[2].xyz)*local_half.z;
            seen=inside(view.camera,center,half);
            lit=view.flags.x!=0u && inside(view.shadow,center,half);
        }
        camera_flags[lane]=select(0u,1u,seen);
        shadow_flags[lane]=select(0u,1u,lit);
        workgroupBarrier();
        var camera_prefix=0u;
        var shadow_prefix=0u;
        for(var i=0u; i<lane; i++) { camera_prefix+=camera_flags[i]; shadow_prefix+=shadow_flags[i]; }
        if seen { camera_out[job.start+camera_count+camera_prefix]=item; }
        if lit { shadow_out[job.start+shadow_count+shadow_prefix]=item; }
        workgroupBarrier();
        if lane==63u {
            camera_count+=camera_prefix+camera_flags[lane];
            shadow_count+=shadow_prefix+shadow_flags[lane];
        }
        workgroupBarrier();
    }
    if lane==0u {
        args[index]=Args(job.vertices,camera_count,0u,0u,0u,0u,0u,0u);
        args[arrayLength(&jobs)+index]=Args(job.vertices,shadow_count,0u,0u,0u,0u,0u,0u);
    }
}
