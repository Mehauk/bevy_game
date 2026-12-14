@group(0) @binding(0)
var mip_out: texture_storage_2d<rgba8unorm, write>;

@group(0) @binding(1)
var mip_in: texture_2d<f32>;

@compute @workgroup_size(8, 8)
fn compute_clipmap_mips(@builtin(global_invocation_id) gid: vec3<u32>) {
    let in_w = u32(textureDimensions(mip_in).x);
    let in_h = u32(textureDimensions(mip_in).y);
    let out_w = max(1u, in_w >> 1u);
    let out_h = max(1u, in_h >> 1u);
    if (gid.x >= out_w || gid.y >= out_h) {
        return;
    }
    let x0 = (gid.x * 2u) % in_w;
    let x1 = (gid.x * 2u + 1u) % in_w;
    let y0 = (gid.y * 2u) % in_h;
    let y1 = (gid.y * 2u + 1u) % in_h;
    let a = textureLoad(mip_in, vec2<i32>(i32(x0), i32(y0)), 0);
    let b = textureLoad(mip_in, vec2<i32>(i32(x1), i32(y0)), 0);
    let c = textureLoad(mip_in, vec2<i32>(i32(x0), i32(y1)), 0);
    let d = textureLoad(mip_in, vec2<i32>(i32(x1), i32(y1)), 0);
    textureStore(mip_out, vec2<u32>(gid.x, gid.y), (a + b + c + d) * 0.25);
}
