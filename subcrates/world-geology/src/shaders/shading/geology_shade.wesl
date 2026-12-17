import bevy_shader_kit::shaders::noise::noise3d::{
    sample_noise_3d_filtered, sample_noise_gradient,
};
import world_geology::shaders::shading::triplanar::{
    TriplanarBump, triplanar_tangent_bump,
};

@group(constants::MATERIAL_BIND_GROUP) @binding(105)
var geology_noise_sampler: sampler;

@group(constants::MATERIAL_BIND_GROUP) @binding(106)
var geology_grain_swell: texture_3d<f32>;

@group(constants::MATERIAL_BIND_GROUP) @binding(107)
var geology_grain_broad: texture_3d<f32>;

@group(constants::MATERIAL_BIND_GROUP) @binding(108)
var geology_grain_middle: texture_3d<f32>;

@group(constants::MATERIAL_BIND_GROUP) @binding(109)
var geology_grain_narrow: texture_3d<f32>;

const GEOLOGY_CELLS_PER_TILE: f32 = 16.0;
const GEOLOGY_SAND_ROUGHNESS: f32 = 0.85;
const GEOLOGY_ROCK_ROUGHNESS: f32 = 0.72;
const GEOLOGY_SLOPE_LOW: f32 = 0.65;
const GEOLOGY_SLOPE_HIGH: f32 = 0.85;
const GEOLOGY_SLOPE_NOISE: f32 = 0.25;
const GEOLOGY_SILT_COVERAGE: f32 = 0.56;
const GEOLOGY_PATCH_FREQUENCY: f32 = 0.04;
const GEOLOGY_STRATA_FREQUENCY: f32 = 0.75;
const GEOLOGY_STRATA_PEAK: f32 = 1.15;
const GEOLOGY_STRATA_SHARPNESS: f32 = 4.0;
const GEOLOGY_STRATA_WARP_FREQUENCY: f32 = 0.02;
const GEOLOGY_STRATA_WARP_GAIN: f32 = 1.4;
const GEOLOGY_STRATA_SLOPE_BEND: f32 = 3.3;
const GEOLOGY_STRATA_PINCH_FREQUENCY: f32 = 0.006;
const GEOLOGY_STRATA_PINCH_GAIN: f32 = 0.55;
const GEOLOGY_STRATA_FINE_RATIO: f32 = 3.0;
const GEOLOGY_STRATA_FINE_GAIN: f32 = 0.85;
const GEOLOGY_STRATA_FINE_METRES: f32 = 2.8;
const GEOLOGY_CRUST_FREQUENCY: f32 = 0.03;
const GEOLOGY_CRUST_LEVEL: f32 = 0.42;
const GEOLOGY_CRUST_EDGE: f32 = 0.12;
const GEOLOGY_CRUST_COVERAGE: f32 = 0.55;
const GEOLOGY_CRUST_RAGGED_FREQUENCY: f32 = 0.25;
const GEOLOGY_CRUST_RAGGED_METRES: f32 = 4.0;
const GEOLOGY_CRUST_RAGGED_GAIN: f32 = 0.40;
const GEOLOGY_BAND_FREQUENCY: f32 = 0.165;
const GEOLOGY_BAND_METRES: f32 = 38.0;
const GEOLOGY_BAND_WARP_FREQUENCY: f32 = 0.006;
const GEOLOGY_BAND_WARP_GAIN: f32 = 2.6;
const GEOLOGY_BAND_WIGGLE_FREQUENCY: f32 = 0.02;
const GEOLOGY_BAND_WIGGLE_GAIN: f32 = 0.8;
const GEOLOGY_BAND_PEAK: f32 = 1.15;
const GEOLOGY_BAND_SHARPNESS: f32 = 3.0;
const GEOLOGY_BAND_GAIN: f32 = 0.70;
const GEOLOGY_GRAIN_FREQUENCY: f32 = 2.0;
const GEOLOGY_GRAIN_OCTAVE_RATIO: f32 = 2.03;
const GEOLOGY_GRAIN_SLOPE_CELLS: f32 = 2.0;
const GEOLOGY_GRAIN_GAIN: f32 = 0.55;
const GEOLOGY_GRAIN_FLAT_KEEP: f32 = 0.65;

const GRAIN_ROT_0: mat3x3<f32> = mat3x3<f32>(
    -0.6252788,   0.7732005,  -0.1057708,
     0.7730391,   0.5950916,  -0.2197194,
     0.1069438,   0.2191508,   0.9698123,
);

const GRAIN_ROT_1: mat3x3<f32> = mat3x3<f32>(
     0.7731943,   0.0815666,   0.6289018,
    -0.3086038,   0.9147478,   0.2607685,
     0.5540165,   0.3957063,  -0.7324495,
);

const GRAIN_ROT_2: mat3x3<f32> = mat3x3<f32>(
     0.0694362,   0.2927615,  -0.9536610,
    -0.9518300,   0.3056439,   0.0245258,
    -0.2986608,  -0.9060202,  -0.2998819,
);

const GRAIN_ROT_3: mat3x3<f32> = mat3x3<f32>(
    -0.9495576,   0.1499719,   0.2754068,
     0.1980154,  -0.3942545,   0.8974148,
    -0.2431673,  -0.9066818,  -0.3446706,
);
const CRUST_ROT: mat3x3<f32> = mat3x3<f32>(
     0.3369902,  -0.3284625,   0.8823548,
     0.7193971,   0.6944088,  -0.0162549,
    -0.6073758,   0.6402412,   0.4703039,
);
const GEOLOGY_MIP_NEAR_RATIO: f32 = 0.25;
const GEOLOGY_MIP_FAR_RATIO: f32 = 2.0;

const GEOLOGY_CLIMATE_FREQUENCY: f32 = 0.0016;
const GEOLOGY_ZONE_LOW_Y: f32 = 5.5;
const GEOLOGY_ZONE_HIGH_Y: f32 = 45.0;
const GEOLOGY_ZONE_SPAN: f32 = 12.0;
const GEOLOGY_ZONE_CLIMATE_SWING: f32 = 18.0;
const GEOLOGY_MOSS_COVERAGE: f32 = 0.42;
const GEOLOGY_FROST_COVERAGE: f32 = 0.75;
const GEOLOGY_ELEVATION_LOW_Y: f32 = -18.0;
const GEOLOGY_ELEVATION_HIGH_Y: f32 = 34.0;
const GEOLOGY_ELEVATION_LOW_HUE: vec3<f32> = vec3<f32>(1.06, 1.05, 0.80);
const GEOLOGY_ELEVATION_HIGH_HUE: vec3<f32> = vec3<f32>(0.80, 0.92, 1.22);
const GEOLOGY_SILT_LIGHT: vec3<f32> = vec3<f32>(0.300, 0.262, 0.200);
const GEOLOGY_SILT_DARK: vec3<f32> = vec3<f32>(0.190, 0.165, 0.128);
const GEOLOGY_SILT_BAND: vec3<f32> = vec3<f32>(0.242, 0.176, 0.118);
const GEOLOGY_BAND_AXIS: vec2<f32> = vec2<f32>(0.8321, 0.5546);
const GEOLOGY_ROCK_DEEP: vec3<f32> = vec3<f32>(0.128, 0.140, 0.172);
const GEOLOGY_ROCK_UMBER: vec3<f32> = vec3<f32>(0.160, 0.122, 0.086);
const GEOLOGY_ROCK_SLAB: vec3<f32> = vec3<f32>(0.248, 0.253, 0.258);
const GEOLOGY_ROCK_BED: vec3<f32> = vec3<f32>(0.302, 0.264, 0.198);
const GEOLOGY_ROCK_LICHEN: vec3<f32> = vec3<f32>(0.104, 0.138, 0.116);
const GEOLOGY_ROCK_SAGE: vec3<f32> = vec3<f32>(0.262, 0.292, 0.208);
const GEOLOGY_SOIL_MOSS: vec3<f32> = vec3<f32>(0.132, 0.166, 0.104);
const GEOLOGY_ROCK_FROST: vec3<f32> = vec3<f32>(0.336, 0.356, 0.402);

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
    return sample_noise_3d_filtered(
        volume,
        geology_noise_sampler,
        p * (cells_per_metre / GEOLOGY_CELLS_PER_TILE),
        channel,
    );
}

fn geology_mip_cut(cell_metres: f32, footprint: f32) -> f32 {
    return 1.0 - smoothstep(
        cell_metres * GEOLOGY_MIP_NEAR_RATIO,
        cell_metres * GEOLOGY_MIP_FAR_RATIO,
        footprint,
    );
}

fn geology_grain_octave_slope(
    gradient: texture_3d<f32>,
    world: vec3<f32>,
    rot: mat3x3<f32>,
    cells_per_metre: f32,
    gain: f32,
    footprint: f32,
) -> vec3<f32> {
    let cut = geology_mip_cut(1.0 / cells_per_metre, footprint);
    if (cut <= 0.0) {
        return vec3<f32>(0.0, 0.0, 0.0);
    }
    let eps = GEOLOGY_GRAIN_SLOPE_CELLS / cells_per_metre;
    let scale = gain * cut / (2.0 * eps);
    let spot = rot * world * (cells_per_metre / GEOLOGY_CELLS_PER_TILE);
    let slope = sample_noise_gradient(gradient, geology_noise_sampler, spot);
    return transpose(rot) * slope * scale;
}

fn geology_grain_gradient(world: vec3<f32>, footprint: f32) -> vec3<f32> {
    let step = GEOLOGY_GRAIN_OCTAVE_RATIO;
    let broad = GEOLOGY_GRAIN_FREQUENCY;
    let swell = broad / (step * step);
    let middle = broad * step;
    let narrow = middle * step;
    return geology_grain_octave_slope(geology_grain_swell, world, GRAIN_ROT_0, swell, 1.0, footprint) +
        geology_grain_octave_slope(geology_grain_broad, world, GRAIN_ROT_1, broad, 1.0, footprint) +
        geology_grain_octave_slope(geology_grain_middle, world, GRAIN_ROT_2, middle, 1.0 / step, footprint) +
        geology_grain_octave_slope(geology_grain_narrow, world, GRAIN_ROT_3, narrow, 1.0 / (step * step), footprint);
}

fn geology_strata(
    v1: texture_3d<f32>,
    world: vec3<f32>,
    normal_up: f32,
    footprint: f32,
) -> f32 {
    let warp = geology_cell(v1, world, GEOLOGY_STRATA_WARP_FREQUENCY, 0) * GEOLOGY_STRATA_WARP_GAIN;
    let pinch = 1.0 + geology_cell(v1, world, GEOLOGY_STRATA_PINCH_FREQUENCY, 1) * GEOLOGY_STRATA_PINCH_GAIN;
    let bed = (world.y + normal_up * GEOLOGY_STRATA_SLOPE_BEND) * pinch;
    let phase = bed * GEOLOGY_STRATA_FREQUENCY + warp;
    let coarse = pow(saturate(sin(phase) * GEOLOGY_STRATA_PEAK), GEOLOGY_STRATA_SHARPNESS);
    let parting = pow(
        saturate(sin(phase * GEOLOGY_STRATA_FINE_RATIO) * GEOLOGY_STRATA_PEAK),
        GEOLOGY_STRATA_SHARPNESS,
    ) * geology_mip_cut(GEOLOGY_STRATA_FINE_METRES, footprint);
    return saturate(coarse - parting * GEOLOGY_STRATA_FINE_GAIN);
}

fn geology_crust(v3: texture_3d<f32>, world: vec3<f32>, footprint: f32) -> f32 {
    let spot = CRUST_ROT * world;
    let crust = 0.5 + 0.5 * geology_cell(v3, spot, GEOLOGY_CRUST_FREQUENCY, 0);
    let ragged_cut = geology_mip_cut(GEOLOGY_CRUST_RAGGED_METRES, footprint);
    var ragged = 0.0;
    if (ragged_cut > 0.0) {
        ragged = geology_cell(v3, spot, GEOLOGY_CRUST_RAGGED_FREQUENCY, 2) * ragged_cut;
    }
    let level = GEOLOGY_CRUST_LEVEL + ragged * GEOLOGY_CRUST_RAGGED_GAIN;
    return smoothstep(level, level + GEOLOGY_CRUST_EDGE, crust) * GEOLOGY_CRUST_COVERAGE;
}

fn geology_band(v2: texture_3d<f32>, world: vec3<f32>, footprint: f32) -> f32 {
    let cut = geology_mip_cut(GEOLOGY_BAND_METRES, footprint);
    if (cut <= 0.0) {
        return 0.0;
    }
    let flat = vec3<f32>(world.x, 0.0, world.z);
    let meander = geology_cell(v2, flat, GEOLOGY_BAND_WARP_FREQUENCY, 1) * GEOLOGY_BAND_WARP_GAIN;
    let wiggle = geology_cell(v2, flat, GEOLOGY_BAND_WIGGLE_FREQUENCY, 3) * GEOLOGY_BAND_WIGGLE_GAIN;
    let phase = dot(world.xz, GEOLOGY_BAND_AXIS) * GEOLOGY_BAND_FREQUENCY + meander + wiggle;
    let band = pow(saturate(sin(phase) * GEOLOGY_BAND_PEAK), GEOLOGY_BAND_SHARPNESS);
    return band * cut;
}

fn geology_climate(v0: texture_3d<f32>, world: vec3<f32>) -> f32 {
    return 0.5 + 0.5 * geology_cell(v0, world, GEOLOGY_CLIMATE_FREQUENCY, 3);
}

fn geology_surface_shade(
    v0: texture_3d<f32>,
    v1: texture_3d<f32>,
    v2: texture_3d<f32>,
    v3: texture_3d<f32>,
    world: vec3<f32>,
    normal: vec3<f32>,
    occlusion: f32,
) -> GeologyShade {
    let footprint = length(vec3<f32>(fwidth(world.x), fwidth(world.y), fwidth(world.z)));
    let patch_noise = 0.5 + 0.5 * geology_cell(v2, world, GEOLOGY_PATCH_FREQUENCY, 2);
    let sediment = smoothstep(
        GEOLOGY_SLOPE_LOW,
        GEOLOGY_SLOPE_HIGH,
        normal.y + (patch_noise - 0.5) * GEOLOGY_SLOPE_NOISE,
    );
    let grain = geology_grain_gradient(world, footprint)
        * (GEOLOGY_GRAIN_GAIN * mix(1.0, GEOLOGY_GRAIN_FLAT_KEEP, sediment));
    let bumped = triplanar_tangent_bump(
        TriplanarBump(
            vec2<f32>(grain.y, grain.z),
            vec2<f32>(grain.z, grain.x),
            vec2<f32>(grain.x, grain.y),
        ),
        normal,
    );
    let climate = geology_climate(v0, world);
    let crust = geology_crust(v3, world, footprint);
    let stone = mix(
        mix(
            mix(GEOLOGY_ROCK_DEEP, GEOLOGY_ROCK_UMBER, climate),
            GEOLOGY_ROCK_LICHEN,
            crust,
        ),
        mix(
            mix(GEOLOGY_ROCK_SLAB, GEOLOGY_ROCK_BED, climate),
            GEOLOGY_ROCK_SAGE,
            crust,
        ),
        geology_strata(v1, world, normal.y, footprint),
    );
    let silt = mix(GEOLOGY_SILT_DARK, GEOLOGY_SILT_LIGHT, patch_noise);
    let drift = geology_band(v2, world, footprint) * sediment * GEOLOGY_BAND_GAIN;
    let banded = mix(silt, GEOLOGY_SILT_BAND, drift);
    let ground = mix(stone, banded, sediment * GEOLOGY_SILT_COVERAGE);
    let shift = (climate - 0.5) * GEOLOGY_ZONE_CLIMATE_SWING;
    let lowland = 1.0 - smoothstep(
        GEOLOGY_ZONE_LOW_Y + shift - GEOLOGY_ZONE_SPAN,
        GEOLOGY_ZONE_LOW_Y + shift + GEOLOGY_ZONE_SPAN,
        world.y,
    );
    let summit = smoothstep(
        GEOLOGY_ZONE_HIGH_Y + shift - GEOLOGY_ZONE_SPAN,
        GEOLOGY_ZONE_HIGH_Y + shift + GEOLOGY_ZONE_SPAN,
        world.y,
    );
    let soil = mix(ground, GEOLOGY_SOIL_MOSS, lowland * GEOLOGY_MOSS_COVERAGE * mix(0.3, 1.0, sediment));
    let tinted = mix(soil, GEOLOGY_ROCK_FROST, summit * GEOLOGY_FROST_COVERAGE);
    let elevation = smoothstep(
        GEOLOGY_ELEVATION_LOW_Y + shift,
        GEOLOGY_ELEVATION_HIGH_Y + shift,
        world.y,
    );
    let albedo = tinted * mix(
        GEOLOGY_ELEVATION_LOW_HUE,
        GEOLOGY_ELEVATION_HIGH_HUE,
        elevation,
    );
    return GeologyShade(
        albedo,
        bumped,
        mix(GEOLOGY_ROCK_ROUGHNESS, GEOLOGY_SAND_ROUGHNESS, sediment),
        occlusion,
    );
}
