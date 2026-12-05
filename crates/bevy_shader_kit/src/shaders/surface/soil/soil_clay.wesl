import package::shaders::noise::value2d::value_noise_2d;
import package::shaders::surface::detail::{SurfaceDetail, aa_delta, blend_fade, grain_fade, slope_from_heights};
import package::shaders::surface::soil::soil_common::soil_cracks;

const CLAY_PLASTIC: f32 = 1.6;
const CLAY_CRACK: f32 = 0.35;

fn clay_height(p: vec2<f32>, crack: f32, crack_fade: f32) -> f32 {
    let plastic = value_noise_2d(p * CLAY_PLASTIC) * 0.6 + value_noise_2d(p * 4.3) * 0.22;
    return plastic * 0.5 - crack * 0.3 * crack_fade;
}

fn soil_clay(p: vec2<f32>) -> SurfaceDetail {
    let delta = aa_delta(p, 0.06);
    let crack = soil_cracks(p, CLAY_CRACK, 0.04);
    let crack_fade = grain_fade(p, CLAY_CRACK);
    let h = clay_height(p, crack, crack_fade);
    let hx = clay_height(p + vec2<f32>(delta, 0.0), crack, crack_fade);
    let hz = clay_height(p + vec2<f32>(0.0, delta), crack, crack_fade);
    var d: SurfaceDetail;
    d.normal = slope_from_heights(h, hx, hz, delta) * blend_fade(p, CLAY_PLASTIC);
    d.height = mix(0.5, h, blend_fade(p, CLAY_PLASTIC));
    d.ao = mix(1.0, 1.0 - 0.7 * crack * crack_fade, crack_fade);
    d.tone = mix(0.5, value_noise_2d(p * 0.8), crack_fade);
    d.mask = crack * crack_fade;
    d.roughness = 0.65;
    d.sparkle = 0.0;
    d.porosity = 0.7;
    return d;
}
