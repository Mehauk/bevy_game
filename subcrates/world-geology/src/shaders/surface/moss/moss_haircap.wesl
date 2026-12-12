import bevy_shader_kit::shaders::noise::cellular2d::cellular_2d;
import bevy_shader_kit::shaders::noise::value2d::value_noise_2d;
import world_geology::shaders::surface::detail::{SurfaceDetail, aa_delta, blend_fade, grain_fade, rot2, slope_from_heights};

const HAIRCAP_TUFT: f32 = 4.5;
const HAIRCAP_SHOOT: f32 = 18.0;

fn haircap_shoot(q: vec2<f32>) -> f32 {
    let c = cellular_2d(q);
    let local = q - c.point;
    let angle = atan2(local.y, local.x);
    let star = 0.55 + 0.45 * cos(angle * 5.0 + c.cell_hash * 6.28318);
    return 1.0 - smoothstep(0.0, 0.5 * star, length(local));
}

fn haircap_height(p: vec2<f32>, shoot_fade: f32) -> f32 {
    let shoot = haircap_shoot(p * HAIRCAP_TUFT);
    let fine = value_noise_2d(rot2(p, 0.9) * HAIRCAP_SHOOT);
    return pow(shoot, 1.6) * 0.6 + fine * 0.08 * shoot_fade;
}

fn moss_haircap(p: vec2<f32>) -> SurfaceDetail {
    let delta = aa_delta(p, 0.04);
    let shoot_fade = grain_fade(p, HAIRCAP_SHOOT);
    let tuft_fade = grain_fade(p, HAIRCAP_TUFT);
    let h = haircap_height(p, shoot_fade);
    let hx = haircap_height(p + vec2<f32>(delta, 0.0), shoot_fade);
    let hz = haircap_height(p + vec2<f32>(0.0, delta), shoot_fade);
    let shoot = haircap_shoot(p * HAIRCAP_TUFT);
    var d: SurfaceDetail;
    d.normal = slope_from_heights(h, hx, hz, delta) * blend_fade(p, HAIRCAP_TUFT);
    d.height = mix(0.5, h, blend_fade(p, HAIRCAP_TUFT));
    d.ao = mix(1.0, 1.0 - 0.5 * (1.0 - shoot), tuft_fade);
    d.tone = mix(0.5, shoot, tuft_fade);
    d.mask = mix(0.0, smoothstep(0.72, 0.95, shoot), tuft_fade);
    d.roughness = 0.88;
    d.sparkle = 0.0;
    d.porosity = 0.78;
    return d;
}
