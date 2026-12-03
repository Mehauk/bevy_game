import package::shaders::noise::hash::hash21;
import package::shaders::noise::value2d::value_noise_2d;
import package::shaders::surface::detail::{SurfaceDetail, rot2, grain_fade, slope_from_heights};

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

fn fine_height(p: vec2<f32>) -> f32 {
    let grain = value_noise_2d(rot2(p, 0.7) * FINE_GRAIN);
    return fine_ripples(p) * 0.7 + grain * 0.06;
}

fn shell_speck(p: vec2<f32>) -> f32 {
    let cell = floor(p * 13.0);
    let center = cell + vec2<f32>(hash21(cell), hash21(cell + vec2<f32>(4.0, 9.0)));
    let dist = length(p * 13.0 - center);
    let present = step(0.82, hash21(cell + vec2<f32>(2.0, 6.0)));
    return smoothstep(0.22, 0.05, dist) * present;
}

fn sand_fine(p: vec2<f32>) -> SurfaceDetail {
    let delta = 0.05;
    let h = fine_height(p);
    let hx = fine_height(p + vec2<f32>(delta, 0.0));
    let hz = fine_height(p + vec2<f32>(0.0, delta));
    let fade = grain_fade(p, FINE_GRAIN);
    var d: SurfaceDetail;
    d.normal = slope_from_heights(h, hx, hz, delta, fade);
    d.height = h;
    d.ao = 1.0 - (1.0 - smoothstep(0.15, 0.75, h)) * 0.18;
    d.tone = mix(value_noise_2d(p * 0.35), shell_speck(p), 0.5);
    return d;
}
