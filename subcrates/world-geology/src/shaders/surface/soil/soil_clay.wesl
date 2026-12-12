import bevy_shader_kit::shaders::noise::value2d::value_noise_2d;
import world_geology::shaders::surface::detail::{SurfaceDetail, aa_delta, blend_fade, grain_fade, slope_from_heights};
import world_geology::shaders::surface::soil::soil_common::{soil_cracks, soil_grains};

const CLAY_PLASTIC: f32 = 1.6;
const CLAY_CRACK: f32 = 2.5;
const CLAY_GRAIN: f32 = 24.0;
const CLAY_MOTTLE: f32 = 5.0;

fn clay_height(p: vec2<f32>, crack: f32, crack_fade: f32) -> f32 {
    let plastic = value_noise_2d(p * CLAY_PLASTIC) * 0.6 + value_noise_2d(p * 4.3) * 0.22;
    let grain = soil_grains(p, CLAY_GRAIN) * 0.05 * grain_fade(p, CLAY_GRAIN);
    return plastic * 0.5 + grain - crack * 0.3 * crack_fade;
}

fn soil_clay(p: vec2<f32>) -> SurfaceDetail {
    let delta = aa_delta(p, 0.008);
    let crack = soil_cracks(p, CLAY_CRACK, 0.05);
    let crack_fade = grain_fade(p, CLAY_CRACK);
    let h = clay_height(p, crack, crack_fade);
    let hx = clay_height(p + vec2<f32>(delta, 0.0), crack, crack_fade);
    let hz = clay_height(p + vec2<f32>(0.0, delta), crack, crack_fade);
    var d: SurfaceDetail;
    d.normal = slope_from_heights(h, hx, hz, delta) * blend_fade(p, CLAY_PLASTIC);
    d.height = mix(0.5, h, blend_fade(p, CLAY_PLASTIC));
    d.ao = mix(1.0, 1.0 - 0.7 * crack * crack_fade, crack_fade);
    d.tone = mix(0.5, 0.5 + (soil_grains(p, CLAY_MOTTLE) - 0.5) * 0.34, crack_fade);
    d.mask = crack * crack_fade;
    d.roughness = 0.74;
    d.sparkle = 0.0;
    d.porosity = 0.7;
    return d;
}
