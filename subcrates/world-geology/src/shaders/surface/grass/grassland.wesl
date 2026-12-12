import bevy_shader_kit::shaders::noise::cellular2d::cellular_2d;
import bevy_shader_kit::shaders::noise::fbm2d::fbm_2d;
import bevy_shader_kit::shaders::noise::value2d::value_noise_2d;
import world_geology::shaders::surface::detail::{SurfaceDetail, aa_delta, blend_fade, grain_fade, rot2, slope_from_heights};

const MEADOW_SPREAD: f32 = 0.35;
const BLADE_CLUSTER: f32 = 6.0;
const BLADE: f32 = 26.0;

fn grassland_height(p: vec2<f32>, blade_fade: f32) -> f32 {
    let density = fbm_2d(p * MEADOW_SPREAD, 4);
    let tuft = 1.0 - smoothstep(0.0, 0.55, cellular_2d(rot2(p, 0.35) * BLADE_CLUSTER).f1);
    let blades = value_noise_2d(rot2(p, 0.9) * BLADE);
    let thatch = value_noise_2d(p * 1.3);
    return density * 0.25 + tuft * 0.35 + blades * 0.15 * blade_fade + thatch * 0.08;
}

fn grassland(p: vec2<f32>) -> SurfaceDetail {
    let delta = aa_delta(p, 0.05);
    let blade_fade = grain_fade(p, BLADE);
    let cluster_fade = grain_fade(p, BLADE_CLUSTER);
    let h = grassland_height(p, blade_fade);
    let hx = grassland_height(p + vec2<f32>(delta, 0.0), blade_fade);
    let hz = grassland_height(p + vec2<f32>(0.0, delta), blade_fade);
    let density = fbm_2d(p * MEADOW_SPREAD, 4);
    var d: SurfaceDetail;
    d.normal = slope_from_heights(h, hx, hz, delta) * blend_fade(p, BLADE_CLUSTER);
    d.height = mix(0.5, h, blend_fade(p, BLADE_CLUSTER));
    d.ao = mix(1.0, 1.0 - 0.4 * (1.0 - smoothstep(0.15, 0.7, h)), cluster_fade);
    d.tone = mix(0.5, density, cluster_fade);
    d.mask = mix(0.0, 1.0 - smoothstep(0.35, 0.6, density), cluster_fade);
    d.roughness = 0.85;
    d.sparkle = 0.0;
    d.porosity = 0.7;
    return d;
}
