import bevy_shader_kit::shaders::noise::value2d::value_noise_2d;
import world_geology::shaders::surface::detail::{SurfaceDetail, blend_fade, slope_from_heights};

const STRIATION_SPACING: f32 = 9.0;
const STRATA_FREQUENCY: f32 = 1.6;

fn striation_height(p: vec2<f32>, flow: vec2<f32>) -> f32 {
    let along = dot(p, flow);
    let across = dot(p, vec2<f32>(-flow.y, flow.x));
    let meander = value_noise_2d(vec2<f32>(along * 0.08, across * 0.6)) - 0.5;
    let grooves = sin((across + meander * 1.5) * STRIATION_SPACING) * 0.5 + 0.5;
    return pow(grooves, 2.2);
}

fn rock_score(p: vec2<f32>, base: SurfaceDetail, hardness: f32, drainage: f32, flow: vec2<f32>, strength: f32) -> SurfaceDetail {
    var d = base;
    let channel = smoothstep(0.35, 0.75, drainage) * smoothstep(0.45, 0.8, hardness) * clamp(strength, 0.0, 1.0);
    if (channel <= 0.01 || length(flow) <= 0.05) {
        return d;
    }
    let dir = normalize(flow);
    let delta = 0.08;
    let h = striation_height(p, dir);
    let hx = striation_height(p + vec2<f32>(delta, 0.0), dir);
    let hz = striation_height(p + vec2<f32>(0.0, delta), dir);
    let slope = slope_from_heights(h, hx, hz, delta) * blend_fade(p, 1.5);
    d.normal = d.normal + slope * channel * 0.5;
    d.height = mix(d.height, d.height - h * 0.3, channel);
    d.ao = mix(d.ao, d.ao * (1.0 - 0.45 * (1.0 - h)), channel);
    d.tone = mix(d.tone, h, channel * 0.4);
    return d;
}

fn strata_height(p: vec2<f32>, world_y: f32) -> f32 {
    let tilt = dot(p, vec2<f32>(0.13, 0.07));
    let phase = world_y * STRATA_FREQUENCY + tilt + value_noise_2d(p * 0.2) * 0.8;
    return sin(phase) * 0.5 + 0.5;
}

fn cliff_strata(p: vec2<f32>, world_y: f32, base: SurfaceDetail, hardness: f32, steepness: f32) -> SurfaceDetail {
    var d = base;
    let band = smoothstep(0.55, 0.95, hardness) * smoothstep(0.35, 0.7, steepness);
    if (band <= 0.01) {
        return d;
    }
    let delta = 0.1;
    let h = strata_height(p, world_y);
    let hx = strata_height(p + vec2<f32>(delta, 0.0), world_y);
    let hz = strata_height(p + vec2<f32>(0.0, delta), world_y);
    let slope = slope_from_heights(h, hx, hz, delta) * blend_fade(p, 0.5);
    d.normal = d.normal + slope * band * 0.6;
    d.height = mix(d.height, d.height + h * 0.2, band);
    d.ao = mix(d.ao, 1.0 - 0.5 * (1.0 - h), band);
    d.tone = mix(d.tone, h, band * 0.5);
    return d;
}
