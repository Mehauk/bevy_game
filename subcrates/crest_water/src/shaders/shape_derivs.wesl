struct LodTransform {
    origin: vec3<f32>,
    texel_size: f32,
    extent: f32,
    lod_index: f32,
    pad: f32,
}

struct LodUniforms {
    lods: array<LodTransform, 8>,
    lod_count: u32,
    resolution: u32,
    time: f32,
    water_level: f32,
}

@group(0) @binding(0)
var waves_tex: texture_2d_array<f32>;

@group(0) @binding(1)
var out_derivs: texture_storage_2d_array<rg32float, write>;

@group(0) @binding(2)
var<uniform> lods: LodUniforms;

@compute @workgroup_size(8, 8, 1)
fn shape_derivs(@builtin(global_invocation_id) gid: vec3<u32>) {
    let lod = gid.z;
    if (lod >= lods.lod_count || gid.x >= lods.resolution || gid.y >= lods.resolution) {
        return;
    }
    let layer = i32(lod);
    let res_i = i32(lods.resolution);
    let x = i32(gid.x);
    let y = i32(gid.y);
    let xp = min(x + 1, res_i - 1);
    let xm = max(x - 1, 0);
    let yp = min(y + 1, res_i - 1);
    let ym = max(y - 1, 0);
    let texel = lods.lods[lod].texel_size;
    let hx = textureLoad(waves_tex, vec2<i32>(xp, y), layer, 0).y
        - textureLoad(waves_tex, vec2<i32>(xm, y), layer, 0).y;
    let hy = textureLoad(waves_tex, vec2<i32>(x, yp), layer, 0).y
        - textureLoad(waves_tex, vec2<i32>(x, ym), layer, 0).y;
    let denom = 2.0 * texel;
    textureStore(out_derivs, vec2<i32>(x, y), layer, vec4<f32>(hx / denom, hy / denom, 0.0, 0.0));
}
