import world_geology::shaders::clipmap::clipmap_types::{
    ClipmapNormalParams, clipmap_mod, clipmap_wrap,
};

@group(0) @binding(0)
var normals_out: texture_storage_2d<rgba8unorm, write>;

@group(0) @binding(1)
var elevation_fine: texture_2d<f32>;

@group(0) @binding(2)
var elevation_coarse: texture_2d<f32>;

@group(0) @binding(3)
var<uniform> params: ClipmapNormalParams;

fn sample_z(tex: texture_2d<f32>, index: vec2<f32>, origin: vec2<f32>) -> f32 {
    let n = f32(textureDimensions(tex).x);
    let clamped = clamp(index, origin, origin + vec2<f32>(n - 2.0));
    let base = floor(clamped);
    let frac = clamped - base;
    let size = i32(n);
    let x0 = clipmap_mod(i32(base.x), size);
    let y0 = clipmap_mod(i32(base.y), size);
    let x1 = clipmap_mod(i32(base.x) + 1, size);
    let y1 = clipmap_mod(i32(base.y) + 1, size);
    let a = textureLoad(tex, vec2<i32>(x0, y0), 0).r;
    let b = textureLoad(tex, vec2<i32>(x1, y0), 0).r;
    let c = textureLoad(tex, vec2<i32>(x0, y1), 0).r;
    let d = textureLoad(tex, vec2<i32>(x1, y1), 0).r;
    return mix(mix(a, b, frac.x), mix(c, d, frac.x), frac.y);
}

@compute @workgroup_size(8, 8)
fn compute_clipmap_normals(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= u32(params.rect.z) || gid.y >= u32(params.rect.w)) {
        return;
    }
    let u = params.rect.x + i32(gid.x);
    let v = params.rect.y + i32(gid.y);
    let fine_index = vec2<f32>(f32(u), f32(v)) * 0.5;
    let step_x = vec2<f32>(0.5, 0.0);
    let step_z = vec2<f32>(0.0, 0.5);
    let hx = sample_z(elevation_fine, fine_index + step_x, params.fine_origin)
        - sample_z(elevation_fine, fine_index - step_x, params.fine_origin);
    let hz = sample_z(elevation_fine, fine_index + step_z, params.fine_origin)
        - sample_z(elevation_fine, fine_index - step_z, params.fine_origin);
    let fine_normal = normalize(vec3<f32>(-hx, params.spacing, -hz));
    var coarse_normal = fine_normal;
    if (params.coarse_spacing != params.spacing) {
        let coarse_index = fine_index * 0.5;
        let cx = sample_z(elevation_coarse, coarse_index + step_x, params.coarse_origin)
            - sample_z(elevation_coarse, coarse_index - step_x, params.coarse_origin);
        let cz = sample_z(elevation_coarse, coarse_index + step_z, params.coarse_origin)
            - sample_z(elevation_coarse, coarse_index - step_z, params.coarse_origin);
        coarse_normal = normalize(vec3<f32>(-cx, params.coarse_spacing, -cz));
    }
    let packed = vec4<f32>(
        fine_normal.x * 0.5 + 0.5,
        fine_normal.z * 0.5 + 0.5,
        coarse_normal.x * 0.5 + 0.5,
        coarse_normal.z * 0.5 + 0.5,
    );
    let texel = clipmap_wrap(vec2<i32>(u, v), i32(params.normal_size));
    textureStore(normals_out, vec2<u32>(u32(texel.x), u32(texel.y)), packed);
}
