import bevy_shader_kit::shaders::noise::cellular2d::cellular_2d;
import bevy_shader_kit::shaders::noise::fbm2d::warped_fbm_2d;
import bevy_shader_kit::shaders::noise::value2d::value_noise_2d;
import world_geology::shaders::surface::detail::{SurfaceDetail, aa_delta, blend_fade, grain_fade, rot2, slope_from_heights};

const SHEET_PILLOW: f32 = 2.6;
const SHEET_FUZZ: f32 = 26.0;

fn sheet_height(p: vec2<f32>, fuzz_fade: f32) -> f32 {
    let pillow = 1.0 - smoothstep(0.0, 0.62, cellular_2d(p * SHEET_PILLOW).f1);
    let lobes = warped_fbm_2d(p * SHEET_PILLOW * 0.8, 1.0, 0.6);
    let fuzz = value_noise_2d(rot2(p, 0.5) * SHEET_FUZZ);
    return pillow * 0.45 + lobes * 0.2 + fuzz * 0.06 * fuzz_fade;
}

fn moss_sheet(p: vec2<f32>) -> SurfaceDetail {
    let delta = aa_delta(p, 0.05);
    let fuzz_fade = grain_fade(p, SHEET_FUZZ);
    let pillow_fade = grain_fade(p, SHEET_PILLOW);
    let h = sheet_height(p, fuzz_fade);
    let hx = sheet_height(p + vec2<f32>(delta, 0.0), fuzz_fade);
    let hz = sheet_height(p + vec2<f32>(0.0, delta), fuzz_fade);
    var d: SurfaceDetail;
    d.normal = slope_from_heights(h, hx, hz, delta) * blend_fade(p, SHEET_PILLOW);
    d.height = mix(0.5, h, blend_fade(p, SHEET_PILLOW));
    d.ao = mix(1.0, 1.0 - 0.4 * (1.0 - smoothstep(0.1, 0.65, h)), pillow_fade);
    d.tone = mix(0.5, warped_fbm_2d(p * 0.6, 0.9, 0.5), pillow_fade);
    d.mask = mix(0.0, smoothstep(0.5, 0.9, h), pillow_fade);
    d.roughness = 0.9;
    d.sparkle = 0.0;
    d.porosity = 0.8;
    return d;
}
