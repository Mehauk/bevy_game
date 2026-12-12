import bevy_shader_kit::shaders::noise::fbm2d::warped_fbm_2d;
import bevy_shader_kit::shaders::noise::hash::hash21;
import world_geology::shaders::surface::detail::{SurfaceDetail, aa_delta, blend_fade, grain_fade, slope_from_heights};
import world_geology::shaders::surface::soil::soil_common::soil_fibres;

const PEAT_MAT: f32 = 1.3;
const PEAT_FIBRE: f32 = 5.5;
const PEAT_ROOT: f32 = 1.9;

fn peaty_height(p: vec2<f32>, fibre_fade: f32) -> f32 {
    let mat = warped_fbm_2d(p * PEAT_MAT, 0.9, 0.7);
    let fibre = max(soil_fibres(p, PEAT_FIBRE, 0.4), soil_fibres(p, PEAT_FIBRE * 0.8, -0.9));
    let root = step(0.86, hash21(floor(p * PEAT_ROOT))) * 0.2;
    return mat * 0.4 + fibre * 0.22 * fibre_fade + root;
}

fn soil_peaty(p: vec2<f32>) -> SurfaceDetail {
    let delta = aa_delta(p, 0.07);
    let fibre_fade = grain_fade(p, PEAT_FIBRE);
    let mat_fade = grain_fade(p, PEAT_MAT);
    let h = peaty_height(p, fibre_fade);
    let hx = peaty_height(p + vec2<f32>(delta, 0.0), fibre_fade);
    let hz = peaty_height(p + vec2<f32>(0.0, delta), fibre_fade);
    var d: SurfaceDetail;
    d.normal = slope_from_heights(h, hx, hz, delta) * blend_fade(p, PEAT_MAT);
    d.height = mix(0.5, h, blend_fade(p, PEAT_MAT));
    d.ao = mix(1.0, 1.0 - 0.55 * (1.0 - smoothstep(0.15, 0.7, h)), mat_fade);
    d.tone = mix(0.5, warped_fbm_2d(p * 0.7, 1.2, 0.5), mat_fade);
    d.mask = mix(0.0, step(0.86, hash21(floor(p * PEAT_ROOT))), mat_fade);
    d.roughness = 0.94;
    d.sparkle = 0.0;
    d.porosity = 0.9;
    return d;
}
