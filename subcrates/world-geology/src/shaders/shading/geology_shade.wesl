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
const GEOLOGY_STRATA_FREQUENCY: f32 = 0.55;
const GEOLOGY_STRATA_PEAK: f32 = 1.15;
const GEOLOGY_STRATA_SHARPNESS: f32 = 3.0;
const GEOLOGY_STRATA_WARP_FREQUENCY: f32 = 0.02;
const GEOLOGY_STRATA_WARP_GAIN: f32 = 1.0;
const GEOLOGY_GRAIN_FREQUENCY: f32 = 2.0;
const GEOLOGY_GRAIN_OCTAVE_RATIO: f32 = 2.03;
const GEOLOGY_GRAIN_EPS_METRES: f32 = 0.25;
const GEOLOGY_GRAIN_GAIN: f32 = 0.4;
const GEOLOGY_MIP_NEAR_RATIO: f32 = 0.25;
const GEOLOGY_MIP_FAR_RATIO: f32 = 0.5;
const GEOLOGY_DETAIL_NEAR_METRES: f32 = 60.0;
const GEOLOGY_DETAIL_FAR_METRES: f32 = 180.0;

const GEOLOGY_SILT_LIGHT: vec3<f32> = vec3<f32>(0.30, 0.28, 0.25);
const GEOLOGY_SILT_DARK: vec3<f32> = vec3<f32>(0.21, 0.20, 0.18);
const GEOLOGY_STONE_LIGHT: vec3<f32> = vec3<f32>(0.42, 0.40, 0.37);
const GEOLOGY_STONE_DARK: vec3<f32> = vec3<f32>(0.10, 0.10, 0.12);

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

fn geology_mip_cut(cell_metres: f32, footprint: f32) -> f32 {
    return 1.0 - smoothstep(
        cell_metres * GEOLOGY_MIP_NEAR_RATIO,
        cell_metres * GEOLOGY_MIP_FAR_RATIO,
        footprint,
    );
}

fn geology_grain_height(
    v1: texture_3d<f32>,
    v0: texture_3d<f32>,
    v2: texture_3d<f32>,
    v3: texture_3d<f32>,
    p: vec3<f32>,
    footprint: f32,
) -> f32 {
    let step = GEOLOGY_GRAIN_OCTAVE_RATIO;
    let broad = GEOLOGY_GRAIN_FREQUENCY;
    let swell = broad / (step * step);
    let middle = broad * step;
    let narrow = middle * step;
    let swell_gain = 1.0;
    let middle_gain = 1.0 / step;
    let narrow_gain = 1.0 / (step * step);
    return swell_gain * geology_cell(v1, p, swell, 3) * geology_mip_cut(1.0 / swell, footprint) +
        geology_cell(v0, p, broad, 0) * geology_mip_cut(1.0 / broad, footprint) +
        middle_gain * geology_cell(v2, p, middle, 1) * geology_mip_cut(1.0 / middle, footprint) +
        narrow_gain * geology_cell(v3, p, narrow, 2) * geology_mip_cut(1.0 / narrow, footprint);
}

fn geology_grain_gradient(
    v1: texture_3d<f32>,
    v0: texture_3d<f32>,
    v2: texture_3d<f32>,
    v3: texture_3d<f32>,
    world: vec3<f32>,
    footprint: f32,
) -> vec3<f32> {
    let eps = GEOLOGY_GRAIN_EPS_METRES;
    return vec3<f32>(
        geology_grain_height(v1, v0, v2, v3, world + vec3<f32>(eps, 0.0, 0.0), footprint) -
            geology_grain_height(v1, v0, v2, v3, world - vec3<f32>(eps, 0.0, 0.0), footprint),
        geology_grain_height(v1, v0, v2, v3, world + vec3<f32>(0.0, eps, 0.0), footprint) -
            geology_grain_height(v1, v0, v2, v3, world - vec3<f32>(0.0, eps, 0.0), footprint),
        geology_grain_height(v1, v0, v2, v3, world + vec3<f32>(0.0, 0.0, eps), footprint) -
            geology_grain_height(v1, v0, v2, v3, world - vec3<f32>(0.0, 0.0, eps), footprint),
    ) / (2.0 * eps);
}

fn geology_strata(v1: texture_3d<f32>, world: vec3<f32>) -> f32 {
    let warp = geology_cell(v1, world, GEOLOGY_STRATA_WARP_FREQUENCY, 0) * GEOLOGY_STRATA_WARP_GAIN;
    let band = saturate(sin(world.y * GEOLOGY_STRATA_FREQUENCY + warp) * GEOLOGY_STRATA_PEAK);
    return pow(band, GEOLOGY_STRATA_SHARPNESS);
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
    let footprint = length(vec3<f32>(fwidth(world.x), fwidth(world.y), fwidth(world.z)));
    let grain = geology_grain_gradient(v1, v0, v2, v3, world, footprint) * (GEOLOGY_GRAIN_GAIN * detail_fade);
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
