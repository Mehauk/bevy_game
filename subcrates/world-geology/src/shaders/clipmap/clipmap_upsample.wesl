import world_geology::shaders::clipmap::clipmap_types::{ClipmapUpdateParams, clipmap_wrap};
import bevy_shader_kit::shaders::math::field2d::{field2d_sample_r, field2d_sample_rgba};
import bevy_shader_kit::shaders::noise::value2d::value_noise_2d;
import world_geology::shaders::voxel::density::{
    DENSITY_DETAIL_AMPLITUDE, FlatSpotZone, density_detail, density_warp, flat_spot_blend,
};
import world_geology::shaders::voxel::mc_types::MAX_FLAT_SPOTS;

@group(0) @binding(0)
var elevation_out: texture_storage_2d<rg32float, write>;

@group(0) @binding(1)
var elevation_coarse: texture_2d<f32>;

@group(0) @binding(2)
var height_map: texture_2d<f32>;

@group(0) @binding(3)
var control_map: texture_2d<f32>;

@group(0) @binding(4)
var<uniform> params: ClipmapUpdateParams;

@group(0) @binding(5)
var volume0: texture_3d<f32>;

@group(0) @binding(6)
var volume1: texture_3d<f32>;

@group(0) @binding(7)
var volume2: texture_3d<f32>;

@group(0) @binding(8)
var volume3: texture_3d<f32>;

@group(0) @binding(9)
var<uniform> flat_spots: array<FlatSpotZone, MAX_FLAT_SPOTS>;

fn coarse_at(cx: i32, cz: i32) -> f32 {
    let n = i32(params.texture_size);
    let texel = clipmap_wrap(vec2<i32>(cx, cz), n);
    return textureLoad(elevation_coarse, texel, 0).r;
}

fn four_point(p0: f32, p1: f32, p2: f32, p3: f32) -> f32 {
    return (-p0 + 9.0 * p1 + 9.0 * p2 - p3) * (1.0 / 16.0);
}

fn row_four_point(cx: i32, cz: i32) -> f32 {
    return four_point(
        coarse_at(cx - 1, cz),
        coarse_at(cx, cz),
        coarse_at(cx + 1, cz),
        coarse_at(cx + 2, cz),
    );
}

fn coarse_morph(cx: i32, cz: i32, px: i32, pz: i32) -> f32 {
    let c00 = coarse_at(cx, cz);
    if (px == 0 && pz == 0) {
        return c00;
    }
    if (pz == 0) {
        return 0.5 * (c00 + coarse_at(cx + 1, cz));
    }
    if (px == 0) {
        return 0.5 * (c00 + coarse_at(cx, cz + 1));
    }
    return 0.5 * (c00 + coarse_at(cx + 1, cz + 1));
}

fn height_average(world_xz: vec2<f32>, footprint: f32) -> f32 {
    var sum = 0.0;
    for (var i: i32 = 0; i < 4; i = i + 1) {
        for (var j: i32 = 0; j < 4; j = j + 1) {
            let fx = f32(i) / 3.0 - 0.5;
            let fz = f32(j) / 3.0 - 0.5;
            sum += field2d_sample_r(height_map, params.height_field, world_xz + vec2<f32>(fx, fz) * footprint);
        }
    }
    return sum / 16.0;
}

fn flat_spot_height(
    spots: array<FlatSpotZone, MAX_FLAT_SPOTS>,
    count: u32,
    ws: vec3<f32>,
    value: f32,
) -> f32 {
    var height = value;
    for (var index: u32 = 0u; index < count; index = index + 1u) {
        height = mix(height, spots[index].height, flat_spot_blend(spots[index], ws));
    }
    return height;
}

@compute @workgroup_size(8, 8)
fn upsample_clipmap(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= u32(params.rect.z) || gid.y >= u32(params.rect.w)) {
        return;
    }
    let absolute = vec2<i32>(params.rect.x + i32(gid.x), params.rect.y + i32(gid.y));
    let world = vec2<f32>(f32(absolute.x), f32(absolute.y)) * params.spacing;
    let cx = absolute.x >> 1;
    let cz = absolute.y >> 1;
    let px = absolute.x - cx * 2;
    let pz = absolute.y - cz * 2;
    var zf: f32 = 0.0;
    var zc: f32 = 0.0;
    if (params.direct != 0u) {
        let base = height_average(world, params.spacing);
        let control = field2d_sample_rgba(control_map, params.control_field, world);
        let surface = vec3<f32>(world.x, base, world.y);
        let warped = surface + density_warp(volume0, volume1, volume2, volume3, surface, control.b);
        let detail = density_detail(volume0, volume1, volume2, volume3, warped, params.spacing) * control.g * control.a * DENSITY_DETAIL_AMPLITUDE;
        zf = flat_spot_height(flat_spots, params.flat_spot_count, surface, base + detail);
        if (textureDimensions(elevation_coarse).x > 1u) {
            zc = coarse_morph(cx, cz, px, pz);
        } else {
            zc = zf;
        }
    } else {
        let c00 = coarse_at(cx, cz);
        if (px == 0 && pz == 0) {
            zf = c00;
        } else if (pz == 0) {
            zf = four_point(coarse_at(cx - 1, cz), c00, coarse_at(cx + 1, cz), coarse_at(cx + 2, cz));
        } else if (px == 0) {
            zf = four_point(coarse_at(cx, cz - 1), c00, coarse_at(cx, cz + 1), coarse_at(cx, cz + 2));
        } else {
            let r0 = row_four_point(cx, cz - 1);
            let r1 = row_four_point(cx, cz);
            let r2 = row_four_point(cx, cz + 1);
            let r3 = row_four_point(cx, cz + 2);
            zf = four_point(r0, r1, r2, r3);
        }
        zc = coarse_morph(cx, cz, px, pz);
        let control = field2d_sample_rgba(control_map, params.control_field, world);
        let detail = (value_noise_2d(world / (params.spacing * 4.0)) - 0.5) * 2.0;
        zf = zf + detail * control.g * params.spacing * params.residual_gain;
    }
    let texel = clipmap_wrap(absolute, i32(params.texture_size));
    textureStore(elevation_out, vec2<u32>(u32(texel.x), u32(texel.y)), vec4<f32>(zf, zc - zf, 0.0, 0.0));
}
