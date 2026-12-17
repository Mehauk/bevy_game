import world_geology::shaders::voxel::mc_types::GeologyParams;
import bevy_shader_kit::shaders::noise::noise3d::{
    FBM_NINE_WEIGHT_SUM, LOW_OCTAVE_ROT_0, LOW_OCTAVE_ROT_1, sample_noise_3d_exact,
};

const DENSITY_CELLS_PER_TILE: f32 = 16.0;
const DENSITY_WARP_MED_RATIO: f32 = 4.4;
const DENSITY_WARP_LOW_OFFSET: f32 = 20.0;
const DENSITY_WARP_MED_OFFSET: f32 = 2.5;
const DENSITY_FLOOR_RAMP: f32 = 0.25;
const DENSITY_CAVE_WIDTH: f32 = 0.35;
const DENSITY_CAVE_DEPTH: f32 = 26.0;
const DENSITY_CAVE_LIP: f32 = 1.0;
const DENSITY_CAVE_ROOF: f32 = 6.0;
const DENSITY_RIDGE_BROAD_WEIGHT: f32 = 0.6666667;
const DENSITY_RIDGE_NARROW_WEIGHT: f32 = 0.3333333;
const DENSITY_TERRACE_TAU: f32 = 6.28318530718;
const DENSITY_DETAIL_NYQUIST_NEAR: f32 = 2.0;
const DENSITY_DETAIL_NYQUIST_FAR: f32 = 3.0;
const DENSITY_RIDGE_FREQUENCY: f32 = 0.061;
const DENSITY_RIDGE_BIAS: f32 = 0.5;
const DENSITY_RIDGE_WEIGHT: f32 = 0.7;
const DENSITY_RIDGE_COARSE_FREQUENCY: f32 = 0.03;
const DENSITY_RIDGE_COARSE_GAIN: f32 = 0.4;
const DENSITY_RELIEF_AMPLITUDE: f32 = 48.0;
const DENSITY_RELIEF_FREQUENCY: f32 = 0.008;
const DENSITY_RELIEF_RATIO: f32 = 4.0;
const DENSITY_RELIEF_BROAD_WEIGHT: f32 = 0.45;
const DENSITY_RELIEF_MIDDLE_WEIGHT: f32 = 0.55;
const DENSITY_RELIEF_PLANE_Y: f32 = 0.0;
const DENSITY_RELIEF_SHARPNESS: f32 = 2.0;
const DENSITY_RELIEF_CREASE: f32 = 0.5;
const DENSITY_RELIEF_VALLEY: f32 = 0.35;
const DENSITY_RELIEF_RIDGE_GAIN: f32 = 2.0;

const DETAIL_ROT_0: mat3x3<f32> = mat3x3<f32>(
     0.4015832,  -0.5989673,   0.6927980,
     0.2084531,   0.7964012,   0.5677081,
    -0.8917838,  -0.0835661,   0.4446779,
);

const DETAIL_ROT_1: mat3x3<f32> = mat3x3<f32>(
     0.5617035,  -0.5510870,   0.6170837,
     0.7857435,   0.5888594,  -0.1893456,
     0.2590297,  -0.5912256,  -0.7637774,
);

const DETAIL_ROT_2: mat3x3<f32> = mat3x3<f32>(
    -0.1643005,  -0.9749958,  -0.1496278,
     0.2906248,   0.0971085,  -0.9518966,
     0.9426254,  -0.1998826,   0.2674030,
);

const RIDGE_ROT_FINE: mat3x3<f32> = mat3x3<f32>(
    -0.2524637,   0.8731502,   0.4169781,
    -0.9675460,  -0.2326169,  -0.0987120,
    -0.0108058,   0.4283667,  -0.9035404,
);

const RIDGE_ROT_COARSE: mat3x3<f32> = mat3x3<f32>(
     0.4140097,  -0.0975464,   0.9050307,
    -0.0558433,  -0.9950906,  -0.0817075,
     0.9085579,  -0.0167122,  -0.4174245,
);

const CAVE_ROT: mat3x3<f32> = mat3x3<f32>(
     0.1671123,  -0.7008533,  -0.6934538,
     0.5560698,   0.6478022,  -0.5207098,
     0.8141621,  -0.2985917,   0.4979790,
);

const DENSITY_RUGGED_FREQUENCY: f32 = 0.055;
const DENSITY_RUGGED_SPAN: f32 = 0.62;
const DENSITY_RUGGED_SHARPNESS: f32 = 0.6;
const DENSITY_RUGGED_DETAIL: f32 = 0.5;

const RUGGED_ROT: mat3x3<f32> = mat3x3<f32>(
    -0.6146127,   0.0693708,  -0.7857728,
    -0.7767407,   0.1204990,   0.6181860,
    -0.1375689,  -0.9902867,   0.0201771,
);

fn density_cell(
    volume: texture_3d<f32>,
    p: vec3<f32>,
    cells_per_metre: f32,
    channel: i32,
) -> f32 {
    return sample_noise_3d_exact(
        volume,
        p * (cells_per_metre / DENSITY_CELLS_PER_TILE),
        channel,
    );
}

fn density_warp(
    v0: texture_3d<f32>,
    v1: texture_3d<f32>,
    v2: texture_3d<f32>,
    v3: texture_3d<f32>,
    ws: vec3<f32>,
    params: GeologyParams,
) -> vec3<f32> {
    let low_freq = params.warp_freq;
    let med_freq = params.warp_freq * DENSITY_WARP_MED_RATIO;
    let low = vec3<f32>(
        density_cell(v1, ws, low_freq, 2),
        density_cell(v2, ws, low_freq, 2),
        density_cell(v3, ws, low_freq, 2),
    );
    let medium = vec3<f32>(
        density_cell(v0, ws, med_freq, 3),
        density_cell(v1, ws, med_freq, 3),
        density_cell(v2, ws, med_freq, 3),
    );
    let offset = (low * DENSITY_WARP_LOW_OFFSET + medium * DENSITY_WARP_MED_OFFSET)
        * params.warp_strength;
    return vec3<f32>(offset.x, 0.0, offset.z);
}

fn density_terraces(ws_y: f32, params: GeologyParams) -> f32 {
    let wave = 0.5 - 0.5 * cos(DENSITY_TERRACE_TAU * ws_y / params.terrace_step);
    return wave * params.terrace_strength * params.terrace_step;
}

fn density_floor(ws_y: f32, params: GeologyParams) -> f32 {
    return saturate((params.hard_floor_y - ws_y) * DENSITY_FLOOR_RAMP) * params.hard_floor_weight;
}

fn density_ceiling_fade(ws_y: f32, params: GeologyParams) -> f32 {
    return 1.0 - smoothstep(params.ceiling_y, params.ceiling_y + params.ceiling_fade, ws_y);
}

fn ridged_3d(
    broad: texture_3d<f32>,
    narrow: texture_3d<f32>,
    p: vec3<f32>,
    frequency: f32,
) -> f32 {
    let wide = abs(density_cell(broad, p, frequency, 3));
    let tight = abs(density_cell(narrow, p, frequency * 2.03, 3));
    return 1.0 - (wide * DENSITY_RIDGE_BROAD_WEIGHT + tight * DENSITY_RIDGE_NARROW_WEIGHT);
}

fn density_cave_carve(
    v0: texture_3d<f32>,
    v1: texture_3d<f32>,
    v2: texture_3d<f32>,
    v3: texture_3d<f32>,
    warped: vec3<f32>,
    params: GeologyParams,
) -> f32 {
    let vein = ridged_3d(v3, v0, CAVE_ROT * warped, params.cave_freq);
    let carved = smoothstep(params.cave_threshold, params.cave_threshold + DENSITY_CAVE_WIDTH, vein);
    return carved * params.cave_strength;
}

fn density_cave_gate(rock: f32) -> f32 {
    let ceiling = smoothstep(
        DENSITY_CAVE_ROOF - DENSITY_CAVE_LIP,
        DENSITY_CAVE_ROOF + DENSITY_CAVE_LIP,
        rock,
    );
    let floor = 1.0 - smoothstep(DENSITY_CAVE_ROOF, DENSITY_CAVE_DEPTH, rock);
    return ceiling * floor;
}

fn detail_octave_gain(frequency: f32, voxel_size: f32) -> f32 {
    return smoothstep(
        DENSITY_DETAIL_NYQUIST_NEAR * voxel_size,
        DENSITY_DETAIL_NYQUIST_FAR * voxel_size,
        1.0 / frequency,
    );
}

fn density_detail(
    v0: texture_3d<f32>,
    v1: texture_3d<f32>,
    v2: texture_3d<f32>,
    v3: texture_3d<f32>,
    p: vec3<f32>,
    voxel_size: f32,
) -> f32 {
    var sum = 0.0;
    sum += 0.001953125 * detail_octave_gain(4.03, voxel_size) * density_cell(v0, p, 4.03, 0);
    sum += 0.00390625 * detail_octave_gain(1.96, voxel_size) * density_cell(v1, p, 1.96, 0);
    sum += 0.0078125 * detail_octave_gain(1.01, voxel_size) * density_cell(v2, p, 1.01, 0);
    sum += 0.015625 * detail_octave_gain(0.49, voxel_size) * density_cell(v3, p, 0.49, 0);
    sum += 0.03125 * detail_octave_gain(0.25, voxel_size) * density_cell(v0, DETAIL_ROT_0 * p, 0.25, 1);
    sum += 0.0625 * detail_octave_gain(0.123, voxel_size) * density_cell(v1, DETAIL_ROT_1 * p, 0.123, 1);
    sum += 0.125 * detail_octave_gain(0.061, voxel_size) * density_cell(v2, DETAIL_ROT_2 * p, 0.061, 1);
    sum += 0.25 * detail_octave_gain(0.031, voxel_size) * density_cell(v3, LOW_OCTAVE_ROT_0 * p, 0.031, 1);
    sum += 0.5 * detail_octave_gain(0.015, voxel_size) * density_cell(v0, LOW_OCTAVE_ROT_1 * p, 0.015, 2);
    return sum / FBM_NINE_WEIGHT_SUM;
}

fn density_detail_light(
    v0: texture_3d<f32>,
    v1: texture_3d<f32>,
    v2: texture_3d<f32>,
    v3: texture_3d<f32>,
    p: vec3<f32>,
    voxel_size: f32,
) -> f32 {
    var sum = 0.0;
    sum += 0.125 * detail_octave_gain(0.061, voxel_size) * density_cell(v2, DETAIL_ROT_2 * p, 0.061, 1);
    sum += 0.25 * detail_octave_gain(0.031, voxel_size) * density_cell(v3, LOW_OCTAVE_ROT_0 * p, 0.031, 1);
    sum += 0.5 * detail_octave_gain(0.015, voxel_size) * density_cell(v0, LOW_OCTAVE_ROT_1 * p, 0.015, 2);
    return sum / FBM_NINE_WEIGHT_SUM;
}

fn density_ridges(
    v1: texture_3d<f32>,
    v2: texture_3d<f32>,
    warped: vec3<f32>,
    voxel_size: f32,
) -> f32 {
    let flat = vec3<f32>(warped.x, DENSITY_RELIEF_PLANE_Y, warped.z);
    let fine = ridged_3d(v1, v2, RIDGE_ROT_FINE * flat, DENSITY_RIDGE_FREQUENCY) - DENSITY_RIDGE_BIAS;
    let coarse = ridged_3d(v2, v1, RIDGE_ROT_COARSE * flat, DENSITY_RIDGE_COARSE_FREQUENCY) - DENSITY_RIDGE_BIAS;
    return (fine + coarse * DENSITY_RIDGE_COARSE_GAIN)
        * detail_octave_gain(DENSITY_RIDGE_FREQUENCY, voxel_size);
}

fn density_middle_crease(value: f32) -> f32 {
    let creased = value * (1.0 + DENSITY_RELIEF_CREASE - DENSITY_RELIEF_CREASE * value * value);
    let valley = min(creased, 0.0);
    return creased + DENSITY_RELIEF_VALLEY * valley * (1.0 + valley);
}

fn density_relief(
    v3: texture_3d<f32>,
    v0: texture_3d<f32>,
    warped: vec3<f32>,
) -> f32 {
    let flat = vec3<f32>(warped.x, DENSITY_RELIEF_PLANE_Y, warped.z);
    let broad_at = LOW_OCTAVE_ROT_1 * flat;
    let middle_at = LOW_OCTAVE_ROT_0 * flat;
    let broad = density_cell(
        v0,
        broad_at,
        DENSITY_RELIEF_FREQUENCY,
        2,
    );
    let middle = (ridged_3d(
        v3,
        v3,
        middle_at,
        DENSITY_RELIEF_FREQUENCY * DENSITY_RELIEF_RATIO,
    ) - DENSITY_RIDGE_BIAS) * DENSITY_RELIEF_RIDGE_GAIN;
    return (density_middle_crease(broad) * DENSITY_RELIEF_BROAD_WEIGHT
        + middle * DENSITY_RELIEF_MIDDLE_WEIGHT)
        * DENSITY_RELIEF_AMPLITUDE;
}

fn density_relief_sharp(raw: f32) -> f32 {
    let unit = clamp(raw / DENSITY_RELIEF_AMPLITUDE, -1.0, 1.0);
    return sign(unit) * pow(abs(unit), DENSITY_RELIEF_SHARPNESS) * DENSITY_RELIEF_AMPLITUDE;
}

fn density_ruggedness(v0: texture_3d<f32>, warped: vec3<f32>) -> f32 {
    let spot = RUGGED_ROT * warped;
    let planar = vec3<f32>(spot.x, DENSITY_RELIEF_PLANE_Y, spot.z);
    let bias = density_cell(v0, planar, DENSITY_RUGGED_FREQUENCY, 0);
    return 1.0 + DENSITY_RUGGED_SPAN * sign(bias) * pow(abs(bias), DENSITY_RUGGED_SHARPNESS);
}

fn density_compose(
    detail: f32,
    ws: vec3<f32>,
    warped: vec3<f32>,
    voxel_size: f32,
    params: GeologyParams,
    v0: texture_3d<f32>,
    v1: texture_3d<f32>,
    v2: texture_3d<f32>,
    v3: texture_3d<f32>,
) -> f32 {
    let fade = density_ceiling_fade(ws.y, params);
    let rugged = density_ruggedness(v0, warped);
    var density = params.surface_level - ws.y;
    density += density_relief_sharp(density_relief(v3, v0, warped)) * rugged * fade;
    density += detail * params.detail_amplitude
        * mix(DENSITY_RUGGED_DETAIL, 1.0, clamp(rugged, 0.0, 1.0)) * fade;
    density += density_ridges(v1, v2, warped, voxel_size) * params.detail_amplitude * DENSITY_RIDGE_WEIGHT * rugged * fade;
    density -= density_terraces(ws.y, params) * fade;
    density -= density_cave_carve(v0, v1, v2, v3, warped, params) * density_cave_gate(density);
    density += density_floor(ws.y, params);
    return density;
}

fn density_full(
    v0: texture_3d<f32>,
    v1: texture_3d<f32>,
    v2: texture_3d<f32>,
    v3: texture_3d<f32>,
    ws: vec3<f32>,
    voxel_size: f32,
    params: GeologyParams,
) -> f32 {
    let warped = ws + density_warp(v0, v1, v2, v3, ws, params);
    let detail = density_detail(v0, v1, v2, v3, warped, voxel_size);
    return density_compose(detail, ws, warped, voxel_size, params, v0, v1, v2, v3);
}

fn density_light(
    v0: texture_3d<f32>,
    v1: texture_3d<f32>,
    v2: texture_3d<f32>,
    v3: texture_3d<f32>,
    ws: vec3<f32>,
    voxel_size: f32,
    params: GeologyParams,
) -> f32 {
    let warped = ws + density_warp(v0, v1, v2, v3, ws, params);
    let detail = density_detail_light(v0, v1, v2, v3, warped, voxel_size);
    return density_compose(detail, ws, warped, voxel_size, params, v0, v1, v2, v3);
}
