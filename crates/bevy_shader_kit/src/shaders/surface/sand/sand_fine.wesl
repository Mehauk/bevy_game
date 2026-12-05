import package::shaders::noise::hash::hash21;
import package::shaders::noise::value2d::value_noise_2d;
import package::shaders::surface::detail::{SurfaceDetail, rot2, grain_fade, blend_fade, slope_from_heights};

const FINE_GRAIN: f32 = 26.0;

fn fine_ripples(p: vec2<f32>) -> f32 {
    let drift = value_noise_2d(p * 0.03) * 2.0 - 1.0;
    let dir = rot2(vec2<f32>(1.0, 0.0), drift * 0.8);
    let along = dot(p, dir) * 0.55 + drift * 3.0;
    let cross = dot(p, rot2(dir, 1.9)) * 0.33;
    let primary = pow(sin(along * 6.28318) * 0.5 + 0.5, 1.6);
    let secondary = pow(sin(cross * 6.28318 + 1.3) * 0.5 + 0.5, 2.0);
    return primary * 0.7 + secondary * 0.3;
}

fn fine_grain(p: vec2<f32>) -> f32 {
    let a = value_noise_2d(rot2(p, 0.7) * FINE_GRAIN);
    let b = value_noise_2d(rot2(p, -0.9) * FINE_GRAIN * 1.17);
    return mix(a, b, 0.5);
}

fn fine_height(p: vec2<f32>, ridges: f32, grain: f32) -> f32 {
    return fine_ripples(p) * ridges + fine_grain(p) * 0.06 * grain;
}

fn shell_speck(p: vec2<f32>) -> f32 {
    let cell = floor(p * 13.0);
    let center = cell + vec2<f32>(hash21(cell), hash21(cell + vec2<f32>(4.0, 9.0)));
    let dist = length(p * 13.0 - center);
    let present = step(0.82, hash21(cell + vec2<f32>(2.0, 6.0)));
    return smoothstep(0.22, 0.05, dist) * present;
}

fn sand_fine(p: vec2<f32>, ridges: f32) -> SurfaceDetail {
    let delta = max(0.05, fwidth(p.x) + fwidth(p.y));
    let grain = grain_fade(p, FINE_GRAIN);
    let ripple = grain_fade(p, 0.55);
    let h = fine_height(p, ridges, grain);
    let hx = fine_height(p + vec2<f32>(delta, 0.0), ridges, grain);
    let hz = fine_height(p + vec2<f32>(0.0, delta), ridges, grain);
    var d: SurfaceDetail;
    d.normal = slope_from_heights(h, hx, hz, delta) * ripple;
    d.height = mix(0.5, h, blend_fade(p, 0.55));
    d.ao = mix(1.0, 1.0 - (1.0 - smoothstep(0.15, 0.75, h)) * 0.18, ripple);
    d.tone = mix(0.5, mix(value_noise_2d(p * 0.35), shell_speck(p), 0.5), grain);
    d.mask = mix(0.0, shell_speck(p), grain);
    d.roughness = 0.88;
    d.sparkle = 0.5;
    d.porosity = 0.6;
    return d;
}
