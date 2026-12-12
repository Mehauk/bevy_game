import bevy_shader_kit::shaders::noise::hash::hash21;
import bevy_shader_kit::shaders::noise::value2d::value_noise_2d;
import bevy_shader_kit::shaders::noise::cellular2d::cellular_2d;
import world_geology::shaders::surface::detail::{SurfaceDetail, aa_delta, rot2, grain_fade, blend_fade, slope_from_heights};

const COARSE_GRAIN: f32 = 26.0;

fn coarse_height(p: vec2<f32>, ridges: f32, grain: f32) -> f32 {
    let warp = value_noise_2d(p * 0.4) - 0.5;
    let q = p + vec2<f32>(warp * 0.8, warp * 0.5);
    let clump = cellular_2d(q * 11.0);
    let grit = cellular_2d(rot2(p, 1.1) * COARSE_GRAIN);
    let dome = 1.0 - smoothstep(0.0, 0.75, clump.f1);
    let small = 1.0 - smoothstep(0.0, 0.8, grit.f1);
    let ripple = sin(dot(q, vec2<f32>(2.4, 0.8)) + warp * 4.0) * 0.5 + 0.5;
    return dome * 0.5 + small * 0.22 * grain + ripple * 0.16 * ridges;
}

fn sand_coarse(p: vec2<f32>, ridges: f32) -> SurfaceDetail {
    let delta = aa_delta(p, 0.03);
    let grain = grain_fade(p, COARSE_GRAIN);
    let clump_fade = blend_fade(p, 11.0);
    let h = coarse_height(p, ridges, grain);
    let hx = coarse_height(p + vec2<f32>(delta, 0.0), ridges, grain);
    let hz = coarse_height(p + vec2<f32>(0.0, delta), ridges, grain);
    let grit = cellular_2d(rot2(p, 1.1) * COARSE_GRAIN);
    var d: SurfaceDetail;
    d.normal = slope_from_heights(h, hx, hz, delta) * clump_fade;
    d.height = mix(0.5, h, blend_fade(p, 11.0));
    d.ao = mix(1.0, 1.0 - 0.55 * smoothstep(0.35, 0.95, grit.f1), grain);
    let sparkle = hash21(floor(p * 40.0));
    let glint = pow(sparkle, 5.0);
    d.tone = mix(0.5, mix(grit.cell_hash, glint, 0.25), grain);
    d.mask = mix(0.0, glint * sparkle, grain);
    d.roughness = 0.86;
    d.sparkle = 0.3;
    d.porosity = 0.55;
    return d;
}
