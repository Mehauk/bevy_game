import package::shaders::noise::cellular2d::{Cellular, cellular_2d, cellular_seams_2d};
import package::shaders::noise::hash::hash21;
import package::shaders::noise::value2d::value_noise_2d;
import package::shaders::surface::detail::rot2;

fn soil_grains(p: vec2<f32>, scale: f32) -> f32 {
    let q = rot2(p, 0.7) * scale;
    return value_noise_2d(q) * 0.6 + value_noise_2d(q * 3.7 + vec2<f32>(4.1, 8.3)) * 0.4;
}

fn soil_crumb_field(p: vec2<f32>, scale: f32) -> Cellular {
    return cellular_2d(p * scale);
}

fn soil_crumb(c: Cellular, threshold: f32) -> f32 {
    let present = smoothstep(threshold - 0.28, threshold + 0.28, hash21(c.cell * 3.1));
    let radius = 0.95 + hash21(c.cell + vec2<f32>(1.3, 8.9)) * 0.35;
    let dome = 1.0 - smoothstep(0.0, radius, c.f1);
    return mix(0.4, 1.0, dome) * mix(0.55, 1.0, present);
}

fn soil_cracks(p: vec2<f32>, scale: f32, width: f32) -> f32 {
    let footprint = (fwidth(p.x) + fwidth(p.y)) * scale;
    return cellular_seams_2d(p * scale, max(width + footprint * 0.7, 1.0e-3));
}

fn soil_fibres(p: vec2<f32>, scale: f32, angle: f32) -> f32 {
    let along = dot(rot2(p, -angle), vec2<f32>(1.0, 0.0)) * scale;
    let streak = sin(along * 6.28318) * 0.5 + 0.5;
    return pow(streak, 2.5) * (0.6 + 0.4 * value_noise_2d(p * scale * 0.5));
}

fn soil_pores(p: vec2<f32>, scale: f32, threshold: f32) -> f32 {
    let cell = floor(p * scale);
    return step(threshold, hash21(cell + vec2<f32>(6.7, 2.3)));
}
