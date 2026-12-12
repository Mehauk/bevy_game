import bevy_shader_kit::shaders::noise::value2d::value_noise_2d;
import bevy_shader_kit::shaders::noise::cellular2d::cellular_2d;
import world_geology::shaders::surface::detail::{SurfaceDetail, aa_delta, rot2, grain_fade, blend_fade, slope_from_heights};

const TURF_CLUMP: f32 = 3.2;
const TURF_BLADE: f32 = 22.0;

fn turf_height(p: vec2<f32>, blade_fade: f32) -> f32 {
    let clump = cellular_2d(p * TURF_CLUMP);
    let tuft = 1.0 - smoothstep(0.0, 0.6, clump.f1);
    let blades = value_noise_2d(rot2(p, 0.9) * TURF_BLADE);
    let mat = value_noise_2d(p * 0.7);
    return tuft * 0.5 + blades * 0.22 * blade_fade + mat * 0.12;
}

fn grass_turf(p: vec2<f32>) -> SurfaceDetail {
    let delta = aa_delta(p, 0.05);
    let blade_fade = grain_fade(p, TURF_BLADE);
    let clump_fade = grain_fade(p, TURF_CLUMP);
    let h = turf_height(p, blade_fade);
    let hx = turf_height(p + vec2<f32>(delta, 0.0), blade_fade);
    let hz = turf_height(p + vec2<f32>(0.0, delta), blade_fade);
    let clump = cellular_2d(p * TURF_CLUMP);
    var d: SurfaceDetail;
    d.normal = slope_from_heights(h, hx, hz, delta) * blend_fade(p, TURF_CLUMP);
    d.height = mix(0.5, h, blend_fade(p, TURF_CLUMP));
    d.ao = mix(1.0, 1.0 - 0.3 * (1.0 - smoothstep(0.1, 0.6, h)), clump_fade);
    d.tone = mix(0.5, mix(value_noise_2d(p * 0.9), clump.cell_hash, 0.4), clump_fade);
    d.mask = mix(0.0, step(0.72, clump.cell_hash), clump_fade);
    d.roughness = 0.78;
    d.sparkle = 0.0;
    d.porosity = 0.62;
    return d;
}
