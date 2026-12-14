import bevy_shader_kit::shaders::noise::fbm2d::fbm_2d;
import bevy_shader_kit::shaders::noise::value2d::value_noise_2d;

const CLIMATE_NOISE_OCTAVES: i32 = 3;
const CLIMATE_PATCH_WEIGHT: f32 = 0.65;
const CLIMATE_RAPID_WEIGHT: f32 = 0.2;
const CLIMATE_RAPID_Y_FREQUENCY: f32 = 0.08;
const CLIMATE_RAPID_Y_SEED: f32 = 7.31;

struct ClimateLut {
    elevation_span: vec2<f32>,
    noise_frequency: f32,
    slope_bias: f32,
}

fn climate_altitude(climate: ClimateLut, ws_y: f32) -> f32 {
    let span = max(climate.elevation_span.y - climate.elevation_span.x, 1.0e-3);
    return saturate((ws_y - climate.elevation_span.x) / span);
}

fn climate_blend_u(patch_noise: f32, rapid_noise: f32, normal_y: f32, slope_bias: f32) -> f32 {
    return saturate(
        patch_noise * CLIMATE_PATCH_WEIGHT
            + rapid_noise * CLIMATE_RAPID_WEIGHT
            + normal_y * slope_bias,
    );
}

fn climate_u(climate: ClimateLut, ws: vec3<f32>, world_normal: vec3<f32>, patch_fade: f32) -> f32 {
    let patch_noise = fbm_2d(ws.xz * climate.noise_frequency, CLIMATE_NOISE_OCTAVES) * patch_fade;
    let rapid_noise = value_noise_2d(vec2<f32>(ws.y * CLIMATE_RAPID_Y_FREQUENCY, CLIMATE_RAPID_Y_SEED));
    return climate_blend_u(patch_noise, rapid_noise, world_normal.y, climate.slope_bias);
}

fn climate_albedo(
    lut: texture_2d<f32>,
    lut_sampler: sampler,
    climate: ClimateLut,
    ws: vec3<f32>,
    world_normal: vec3<f32>,
    patch_fade: f32,
) -> vec3<f32> {
    let u = climate_u(climate, ws, world_normal, patch_fade);
    let v = climate_altitude(climate, ws.y);
    return textureSampleLevel(lut, lut_sampler, vec2<f32>(u, v), 0.0).rgb;
}
