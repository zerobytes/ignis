struct CompactControl { eye:vec3<f32>, blocks:u32, ranges:array<vec4<u32>,6>, organs:array<vec4<u32>,6>, arena:vec4<u32> };
@group(1) @binding(6) var<storage,read_write> scratch_roots:array<u32>;
@group(1) @binding(7) var<storage,read_write> block_counts:array<vec4<u32>>;
@group(1) @binding(8) var<storage,read_write> output_roots:array<u32>;
struct DrawArgs { count:u32, instances:u32, first:u32, base:i32, first_instance:u32, candidates:u32, heavy_low:u32, heavy_high:u32 };
@group(1) @binding(9) var<storage,read_write> draw_args:array<DrawArgs>;
@group(1) @binding(10) var<storage,read> organ_ids:array<vec2<u32>>;
@group(1) @binding(11) var<uniform> compact:CompactControl;
// Fail open around numerical boundaries. The original vertex shader remains
// authoritative for retained occurrences; removing an entire hidden occurrence
// cannot change triangle order, depth ties, coverage, materials or wind.
fn possibly_visible(block:vec4<u32>,plant:u32,organ:u32)->bool {
    let side=field.grid.z;
    let lx=plant%side;let lz=plant/side;
    var root_id=block.x*side*side+plant;
    let cell=vec2<i32>(round(field.metric.xy/field.metric.z))+vec2<i32>(i32(block.y*side+lx),i32(block.z*side+lz));
    if field.domain.y>0u {root_id=field_hash(bitcast<u32>(cell.x)^(bitcast<u32>(cell.y)*0x9e3779b9u)^field.domain.x);}
    let seed=field_hash(root_id^(organ*0x9e3779b9u));let h2=field_hash(seed^0x85ebca6bu);
    let uv=vec2<f32>(f32(seed&65535u),f32(seed>>16u))/65536.0;
    let xz=field.metric.xy+(vec2<f32>(vec2<u32>(block.y*side+lx,block.z*side+lz))+uv)*field.metric.z;
    var excluded=false;
    if (field.grid.w&2u)!=0u {
        let q=(xz-field.metric.xy)/field.metric.z;
        let error=vec2<f32>(0.000002)*(abs(xz)+abs(field.metric.xy)+vec2<f32>(field.metric.z))/field.metric.z;
        if any(error>=vec2<f32>(0.25)) || any(abs(q-round(q))<=error) {return true;}
        let p=vec2<u32>(clamp(floor(q),vec2<f32>(0.0),vec2<f32>(field.grid.xy*side-vec2<u32>(1u))));
        let k=((p.y/side)*field.grid.x+p.x/side)*side*side+(p.y%side)*side+p.x%side;
        excluded=(planting_mask[k/32u]&(1u<<(k%32u)))==0u;
    }
    if field.exclusion.y>0u {excluded=excluded || excluded_organ(cell,organ);}
    var base=vec3<f32>(xz.x,terrain_height(xz)-0.002,xz.y);
    if field.domain.y>0u {base=(field.transform*vec4<f32>(base,1.0)).xyz;}
    let d=distance(base,compact.eye);
    let metric=d/max(field.metric.w,1.0);
    if !(metric>=0.0 && metric<1000000.0) {return true;}
    let choice=f32(h2&65535u)/65536.0;
    var selected=0u;
    for(var i=0u;i<5u;i+=1u) {
        let t=threshold(i);let blend=field.profile[1].y;
        let probability=smoothstep(t*(1.0-blend),t*(1.0+blend),metric);
        if abs(choice-probability)<0.002 {return true;}
        if choice<probability {selected=i+1u;}
    }
    var hidden=selected!=block.w;
    if field.domain.y>0u {
        if organ==field.domain.z && f32(field_hash(h2^0xc8013ea4u)&65535u)/65536.0>=field.shape[1].z {excluded=true;}
        let fade=smoothstep(field.shape[1].x,field.shape[1].y,d);
        let sample=f32(field_hash(h2^0xad90777du)&65535u)/65536.0;
        if abs(sample-fade)<0.002 {return true;}
        if sample<fade {hidden=true;}
    }
    return !hidden && !excluded;
}
var<workgroup> prefix_flags:array<u32,256>;
var<workgroup> local_roots:array<u32,256>;
var<workgroup> heavy_values:array<vec2<u32>,256>;
fn add_wide(a:vec2<u32>,b:vec2<u32>)->vec2<u32> {let low=a.x+b.x;return vec2<u32>(low,a.y+b.y+select(0u,1u,low<a.x));}
@compute @workgroup_size(256) fn select_roots(@builtin(workgroup_id) group:vec3<u32>,@builtin(local_invocation_index) lane:u32) {
    let b=group.x;
    if b>=compact.blocks {return;}
    let block=field_commands[b];let organs=compact.organs[block.w];
    let cache=organs.w!=0xffffffffu;
    let occurrence=b*256u+lane;
    let mask_base=compact.arena.y+occurrence*compact.arena.z;
    if cache {for(var word=0u;word<compact.arena.z;word+=1u) {output_roots[mask_base+word]=0u;}}
    var keep=false;var heavy=0u;var bits=0u;
    for(var i=0u;i<organs.y;i+=1u) {
        let organ=organ_ids[organs.x+i];
        let visible=possibly_visible(block,lane,organ.x);
        keep=keep || visible;
        var safe=false;
        if cache {safe=output_roots[organs.w+1u+organ.x]!=0u;}
        if visible || !safe {heavy+=organ.y;}
        if cache {
            if visible {bits|=1u<<(i%32u);}
            if i%32u==31u || i+1u==organs.y {output_roots[mask_base+i/32u]=bits;bits=0u;}
        } else if keep {heavy=field.levels[block.w].y;break;}
    }
    if !keep {heavy=0u;}
    let own=select(0u,1u,keep);prefix_flags[lane]=own;heavy_values[lane]=vec2<u32>(heavy,0u);
    workgroupBarrier();
    for(var stride=1u;stride<256u;stride*=2u) {
        var add=0u;var heavy_add=vec2<u32>(0u);
        if lane>=stride {add=prefix_flags[lane-stride];heavy_add=heavy_values[lane-stride];}
        workgroupBarrier();prefix_flags[lane]+=add;heavy_values[lane]=add_wide(heavy_values[lane],heavy_add);workgroupBarrier();
    }
    if keep {local_roots[prefix_flags[lane]-1u]=lane;}
    if lane==255u {block_counts[b]=vec4<u32>(prefix_flags[lane],0u,heavy_values[lane]);}
    workgroupBarrier();
    // Four local root identities fit losslessly in one32-bit word.
    if lane<64u {
        let p=lane*4u;var word=0u;
        for(var j=0u;j<4u;j+=1u) {if p+j<prefix_flags[255] {word|=local_roots[p+j]<<(j*8u);}}
        scratch_roots[b*64u+lane]=word;
    }
}
@compute @workgroup_size(1) fn prefix_blocks(@builtin(global_invocation_id) id:vec3<u32>) {
    let level=id.x;if level>=6u {return;}
    let r=compact.ranges[level];var count=0u;var heavy=vec2<u32>(0u);
    for(var b=r.x;b<r.x+r.y;b+=1u) {let record=block_counts[b];block_counts[b].y=count;count+=record.x;heavy=add_wide(heavy,record.zw);}
    draw_args[level]=DrawArgs(r.w,count,r.z,i32(compact.organs[level].z),0u,r.y*256u,heavy.x,heavy.y);
}
@compute @workgroup_size(256) fn scatter_roots(@builtin(workgroup_id) group:vec3<u32>,@builtin(local_invocation_index) lane:u32) {
    let b=group.x;if b>=compact.blocks {return;}
    let record=block_counts[b];if lane>=record.x {return;}
    let local=(scratch_roots[b*64u+lane/4u]>>((lane%4u)*8u))&255u;
    let level=field_commands[b].w;
    let destination=compact.ranges[level].x*256u+record.y+lane;
    output_roots[compact.arena.x+destination]=b*256u+local;
}
