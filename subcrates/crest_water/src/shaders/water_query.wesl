struct LodTransform {
    origin: vec3<f32>,
    texel_size: f32,
    extent: f32,
    lod_index: f32,
    pad: f32,
}

struct WaterQueryUniforms {
    lods: array<LodTransform, 8>,
    count: u32,
    resolution: u32,
    lod_count: u32,
    pad: u32,
}

@group(0) @binding(0)
var waves_tex: texture_2d_array<f32>;

@group(0) @binding(1)
var flow_tex: texture_2d_array<f32>;

@group(0) @binding(2)
var depth_tex: texture_2d_array<f32>;

@group(0) @binding(3)
var out_animated: texture_storage_2d<rgba32float, write>;

@group(0) @binding(4)
var out_flow: texture_storage_2d<rgba32float, write>;

@group(0) @binding(5)
var out_depth: texture_storage_2d<rgba32float, write>;

@group(0) @binding(6)
var<uniform> uni: WaterQueryUniforms;

@group(0) @binding(7)
var<storage, read> points: array<vec4<f32>>;

fn bilinear(tex: texture_2d_array<f32>, uv: vec2<f32>, res: i32, layer: i32) -> vec4<f32> {
    var t = clamp(uv, vec2<f32>(0.0), vec2<f32>(1.0)) * f32(res) - vec2<f32>(0.5);
    t = max(t, vec2<f32>(0.0));
    let t0 = floor(t);
    let i0 = vec2<i32>(i32(t0.x), i32(t0.y));
    let i1 = min(i0 + vec2<i32>(1, 1), vec2<i32>(res - 1, res - 1));
    let f = t - t0;
    let a = textureLoad(tex, i0, layer, 0);
    let b = textureLoad(tex, vec2<i32>(i1.x, i0.y), layer, 0);
    let c = textureLoad(tex, vec2<i32>(i0.x, i1.y), layer, 0);
    let d = textureLoad(tex, i1, layer, 0);
    return mix(mix(a, b, f.x), mix(c, d, f.x), f.y);
}

fn lod_for(world_xz: vec2<f32>) -> u32 {
    for (var lod: u32 = 0u; lod < uni.lod_count; lod = lod + 1u) {
        let t = uni.lods[lod];
        let uv = (world_xz - t.origin.xz) / max(t.extent, 0.0001);
        if (uv.x >= 0.0 && uv.x <= 1.0 && uv.y >= 0.0 && uv.y <= 1.0) {
            return lod;
        }
    }
    return uni.lod_count - 1u;
}

fn waves_at_lod(pos: vec2<f32>, lod: u32) -> vec4<f32> {
    let t = uni.lods[lod];
    let uv = (pos - t.origin.xz) / max(t.extent, 0.0001);
    return bilinear(waves_tex, uv, i32(uni.resolution), i32(lod));
}

@compute @workgroup_size(8, 1, 1)
fn water_query(@builtin(global_invocation_id) gid: vec3<u32>) {
    let index = gid.x;
    if (index >= uni.count) {
        return;
    }
    let pos = points[index].xy;
    let res = i32(uni.resolution);
    let lod = lod_for(pos);
    let t = uni.lods[lod];
    let d = waves_at_lod(pos, lod);
    let texel = max(t.texel_size, 0.0001);
    let dx = waves_at_lod(pos + vec2<f32>(texel, 0.0), lod).y - waves_at_lod(pos - vec2<f32>(texel, 0.0), lod).y;
    let dz = waves_at_lod(pos + vec2<f32>(0.0, texel), lod).y - waves_at_lod(pos - vec2<f32>(0.0, texel), lod).y;
    let normal = normalize(vec3<f32>(-dx, 2.0 * texel, -dz));

    let uv = (pos - t.origin.xz) / max(t.extent, 0.0001);
    let flow = bilinear(flow_tex, uv, res, i32(lod));
    let depth = bilinear(depth_tex, uv, res, i32(lod));

    let p = vec2<i32>(i32(index), 0);
    textureStore(out_animated, p, vec4<f32>(d.x, d.y, d.z, d.w));
    textureStore(out_flow, p, vec4<f32>(flow.x, flow.y, 0.0, 0.0));
    textureStore(out_depth, p, vec4<f32>(depth.x, normal.x, normal.y, normal.z));
}
