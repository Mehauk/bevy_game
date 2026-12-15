import bevy_shader_kit::shaders::noise::noise3d::sample_noise_3d_exact;
import world_geology::shaders::shading::triplanar::{
    TriplanarBump, triplanar_tangent_bump,
};

const GEOLOGY_CELLS_PER_TILE: f32 = 16.0;
const GEOLOGY_SAND_ROUGHNESS: f32 = 0.85;
const GEOLOGY_ROCK_ROUGHNESS: f32 = 0.72;
const GEOLOGY_SLOPE_LOW: f32 = 0.65;
const GEOLOGY_SLOPE_HIGH: f32 = 0.85;
const GEOLOGY_SLOPE_NOISE: f32 = 0.25;
const GEOLOGY_PATCH_FREQUENCY: f32 = 0.04;
const GEOLOGY_STRATA_FREQUENCY: f32 = 0.35;
const GEOLOGY_STRATA_WARP_FREQUENCY: f32 = 0.02;
const GEOLOGY_STRATA_WARP_GAIN: f32 = 3.0;
const GEOLOGY_GRAIN_FREQUENCY: f32 = 1.2;
const GEOLOGY_GRAIN_EPS_METRES: f32 = 0.25;
const GEOLOGY_GRAIN_GAIN: f32 = 0.5;
const GEOLOGY_DETAIL_NEAR_METRES: f32 = 60.0;
const GEOLOGY_DETAIL_FAR_METRES: f32 = 180.0;

const GEOLOGY_SILT_LIGHT: vec3<f32> = vec3<f32>(0.33, 0.31, 0.27);
const GEOLOGY_SILT_DARK: vec3<f32> = vec3<f32>(0.23, 0.22, 0.20);
const GEOLOGY_STONE_LIGHT: vec3<f32> = vec3<f32>(0.28, 0.26, 0.25);
const GEOLOGY_STONE_DARK: vec3<f32> = vec3<f32>(0.11, 0.12, 0.15);

struct GeologyShade {
    albedo: vec3<f32>,
    normal: vec3<f32>,
    roughness: f32,
    occlusion: f32,
}

fn geology_cell(
    volume: texture_3d<f32>,
    p: vec3<f32>,
    cells_per_metre: f32,
    channel: i32,
) -> f32 {
    return sample_noise_3d_exact(
        volume,
        p * (cells_per_metre / GEOLOGY_CELLS_PER_TILE),
        channel,
    );
}

fn geology_detail_fade(distance: f32) -> f32 {
    return 1.0 - smoothstep(GEOLOGY_DETAIL_NEAR_METRES, GEOLOGY_DETAIL_FAR_METRES, distance);
}

fn geology_grain_height(v0: texture_3d<f32>, v2: texture_3d<f32>, p: vec3<f32>) -> f32 {
    return geology_cell(v0, p, GEOLOGY_GRAIN_FREQUENCY, 0) +
        0.5 * geology_cell(v2, p, GEOLOGY_GRAIN_FREQUENCY * 2.03, 1);
}

fn geology_grain_gradient(
    v0: texture_3d<f32>,
    v2: texture_3d<f32>,
    world: vec3<f32>,
) -> vec3<f32> {
    let eps = GEOLOGY_GRAIN_EPS_METRES;
    return vec3<f32>(
        geology_grain_height(v0, v2, world + vec3<f32>(eps, 0.0, 0.0)) -
            geology_grain_height(v0, v2, world - vec3<f32>(eps, 0.0, 0.0)),
        geology_grain_height(v0, v2, world + vec3<f32>(0.0, eps, 0.0)) -
            geology_grain_height(v0, v2, world - vec3<f32>(0.0, eps, 0.0)),
        geology_grain_height(v0, v2, world + vec3<f32>(0.0, 0.0, eps)) -
            geology_grain_height(v0, v2, world - vec3<f32>(0.0, 0.0, eps)),
    ) / (2.0 * eps);
}

fn geology_strata(v1: texture_3d<f32>, world: vec3<f32>) -> f32 {
    let warp = geology_cell(v1, world, GEOLOGY_STRATA_WARP_FREQUENCY, 0) * GEOLOGY_STRATA_WARP_GAIN;
    return 0.5 + 0.5 * sin(world.y * GEOLOGY_STRATA_FREQUENCY + warp);
}

fn geology_surface_shade(
    v0: texture_3d<f32>,
    v1: texture_3d<f32>,
    v2: texture_3d<f32>,
    v3: texture_3d<f32>,
    world: vec3<f32>,
    normal: vec3<f32>,
    detail_fade: f32,
    occlusion: f32,
) -> GeologyShade {
    let grain = geology_grain_gradient(v0, v2, world) * (GEOLOGY_GRAIN_GAIN * detail_fade);
    let bumped = triplanar_tangent_bump(
        TriplanarBump(
            vec2<f32>(grain.y, grain.z),
            vec2<f32>(grain.z, grain.x),
            vec2<f32>(grain.x, grain.y),
        ),
        normal,
    );
    let patch_noise = 0.5 + 0.5 * geology_cell(v2, world, GEOLOGY_PATCH_FREQUENCY, 2);
    let sediment = smoothstep(
        GEOLOGY_SLOPE_LOW,
        GEOLOGY_SLOPE_HIGH,
        normal.y + (patch_noise - 0.5) * GEOLOGY_SLOPE_NOISE,
    );
    let stone = mix(GEOLOGY_STONE_DARK, GEOLOGY_STONE_LIGHT, geology_strata(v1, world));
    let silt = mix(GEOLOGY_SILT_DARK, GEOLOGY_SILT_LIGHT, patch_noise);
    return GeologyShade(
        mix(stone, silt, sediment),
        bumped,
        mix(GEOLOGY_ROCK_ROUGHNESS, GEOLOGY_SAND_ROUGHNESS, sediment),
        occlusion,
    );
}
