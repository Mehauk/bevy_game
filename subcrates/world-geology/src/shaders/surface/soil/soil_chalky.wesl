import bevy_shader_kit::shaders::noise::cellular2d::cellular_2d;
import bevy_shader_kit::shaders::noise::hash::hash21;
import world_geology::shaders::surface::detail::{SurfaceDetail, aa_delta, blend_fade, grain_fade, slope_from_heights};
import world_geology::shaders::surface::soil::soil_common::soil_grains;

const CHALK_MATRIX: f32 = 9.0;
const CHALK_NODULE: f32 = 1.4;

fn chalk_nodules(p: vec2<f32>) -> f32 {
    let c = cellular_2d(p * CHALK_NODULE);
    let present = step(0.82, hash21(c.cell + vec2<f32>(3.3, 1.1)));
    return present * (1.0 - smoothstep(0.05, 0.3, c.f1));
}

fn chalky_height(p: vec2<f32>, powder_fade: f32) -> f32 {
    return soil_grains(p, CHALK_MATRIX) * 0.2 * powder_fade + chalk_nodules(p) * 0.4;
}

fn soil_chalky(p: vec2<f32>) -> SurfaceDetail {
    let delta = aa_delta(p, 0.04);
    let powder_fade = grain_fade(p, CHALK_MATRIX);
    let nodule_fade = grain_fade(p, CHALK_NODULE);
    let h = chalky_height(p, powder_fade);
    let hx = chalky_height(p + vec2<f32>(delta, 0.0), powder_fade);
    let hz = chalky_height(p + vec2<f32>(0.0, delta), powder_fade);
    var d: SurfaceDetail;
    d.normal = slope_from_heights(h, hx, hz, delta) * blend_fade(p, CHALK_NODULE);
    d.height = mix(0.5, h, blend_fade(p, CHALK_NODULE));
    d.ao = mix(1.0, 1.0 - 0.4 * (1.0 - smoothstep(0.0, 0.5, h)), nodule_fade);
    d.tone = mix(0.5, soil_grains(p, CHALK_MATRIX * 0.6), powder_fade);
    d.mask = mix(0.0, chalk_nodules(p), nodule_fade);
    d.roughness = 0.95;
    d.sparkle = 0.05;
    d.porosity = 0.85;
    return d;
}
