import bevy_shader_kit::shaders::noise::hash::hash21;
import world_geology::shaders::surface::detail::{SurfaceDetail, aa_delta, blend_fade, grain_fade, slope_from_heights};
import world_geology::shaders::surface::soil::soil_common::{soil_crumb, soil_crumb_field, soil_grains};

const LOAM_CLOD: f32 = 1.8;
const LOAM_SPECK: f32 = 20.0;

fn loamy_height(p: vec2<f32>, speck_fade: f32) -> f32 {
    let clods = soil_crumb(soil_crumb_field(p, LOAM_CLOD), 0.3);
    let specks = step(0.9, hash21(floor(p * LOAM_SPECK))) * 0.06 * speck_fade;
    return clods * 0.45 + soil_grains(p, 12.0) * 0.12 + specks;
}

fn soil_loamy(p: vec2<f32>) -> SurfaceDetail {
    let delta = aa_delta(p, 0.05);
    let clod_fade = grain_fade(p, LOAM_CLOD);
    let speck_fade = grain_fade(p, LOAM_SPECK);
    let h = loamy_height(p, speck_fade);
    let hx = loamy_height(p + vec2<f32>(delta, 0.0), speck_fade);
    let hz = loamy_height(p + vec2<f32>(0.0, delta), speck_fade);
    var d: SurfaceDetail;
    d.normal = slope_from_heights(h, hx, hz, delta) * blend_fade(p, LOAM_CLOD);
    d.height = mix(0.5, h, blend_fade(p, LOAM_CLOD));
    d.ao = mix(1.0, 1.0 - 0.45 * (1.0 - smoothstep(0.05, 0.55, h)), clod_fade);
    d.tone = mix(0.5, soil_grains(p, 3.1), clod_fade);
    d.mask = mix(0.0, soil_crumb(soil_crumb_field(p, LOAM_CLOD), 0.3), clod_fade);
    d.roughness = 0.88;
    d.sparkle = 0.12;
    d.porosity = 0.75;
    return d;
}
