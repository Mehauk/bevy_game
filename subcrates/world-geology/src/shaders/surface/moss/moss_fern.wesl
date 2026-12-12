import bevy_shader_kit::shaders::noise::cellular2d::cellular_2d;
import bevy_shader_kit::shaders::noise::value2d::value_noise_2d;
import world_geology::shaders::surface::detail::{SurfaceDetail, aa_delta, blend_fade, grain_fade, rot2, slope_from_heights};

const FERN_PATCH: f32 = 1.7;
const FERN_RIB: f32 = 9.0;

fn fern_frond(q: vec2<f32>) -> f32 {
    let c = cellular_2d(q);
    let s = rot2(q - c.point, -(c.cell_hash - 0.5) * 3.14159);
    let spine = 1.0 - smoothstep(0.0, 0.55, abs(s.y));
    let leaflet = sin(s.x * FERN_RIB) * 0.5 + 0.5;
    return spine * pow(leaflet, 1.8);
}

fn fern_height(p: vec2<f32>, rib_fade: f32) -> f32 {
    return fern_frond(p * FERN_PATCH) * 0.55 + value_noise_2d(p * 2.0) * 0.1 * rib_fade;
}

fn moss_fern(p: vec2<f32>) -> SurfaceDetail {
    let delta = aa_delta(p, 0.04);
    let rib_fade = grain_fade(p, FERN_RIB);
    let patch_fade = grain_fade(p, FERN_PATCH);
    let h = fern_height(p, rib_fade);
    let hx = fern_height(p + vec2<f32>(delta, 0.0), rib_fade);
    let hz = fern_height(p + vec2<f32>(0.0, delta), rib_fade);
    let frond = fern_frond(p * FERN_PATCH);
    var d: SurfaceDetail;
    d.normal = slope_from_heights(h, hx, hz, delta) * blend_fade(p, FERN_PATCH);
    d.height = mix(0.5, h, blend_fade(p, FERN_PATCH));
    d.ao = mix(1.0, 1.0 - 0.45 * (1.0 - frond), patch_fade);
    d.tone = mix(0.5, frond, patch_fade);
    d.mask = mix(0.0, frond, patch_fade);
    d.roughness = 0.86;
    d.sparkle = 0.0;
    d.porosity = 0.72;
    return d;
}
