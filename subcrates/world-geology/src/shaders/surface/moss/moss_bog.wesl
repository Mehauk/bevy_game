import bevy_shader_kit::shaders::noise::cellular2d::cellular_2d;
import bevy_shader_kit::shaders::noise::value2d::value_noise_2d;
import world_geology::shaders::surface::detail::{SurfaceDetail, aa_delta, blend_fade, grain_fade, rot2, slope_from_heights};

const BOG_HUMMOCK: f32 = 1.6;
const BOG_FUZZ: f32 = 22.0;

fn bog_mound(q: vec2<f32>) -> f32 {
    let c = cellular_2d(q);
    let local = q - c.point;
    let angle = atan2(local.y, local.x);
    let star = 0.6 + 0.4 * cos(angle * 6.0 + c.cell_hash * 6.28318);
    return 1.0 - smoothstep(0.0, 0.45 * star, length(local));
}

fn bog_hollow(q: vec2<f32>) -> f32 {
    return smoothstep(0.25, 0.7, cellular_2d(q).f2 - cellular_2d(q).f1);
}

fn bog_height(p: vec2<f32>, fuzz_fade: f32) -> f32 {
    let q = p * BOG_HUMMOCK;
    let fuzz = value_noise_2d(rot2(p, 1.1) * BOG_FUZZ);
    return bog_mound(q) * 0.6 - (1.0 - bog_hollow(q)) * 0.15 + fuzz * 0.05 * fuzz_fade;
}

fn moss_bog(p: vec2<f32>) -> SurfaceDetail {
    let delta = aa_delta(p, 0.05);
    let fuzz_fade = grain_fade(p, BOG_FUZZ);
    let hummock_fade = grain_fade(p, BOG_HUMMOCK);
    let h = bog_height(p, fuzz_fade);
    let hx = bog_height(p + vec2<f32>(delta, 0.0), fuzz_fade);
    let hz = bog_height(p + vec2<f32>(0.0, delta), fuzz_fade);
    let mound = bog_mound(p * BOG_HUMMOCK);
    var d: SurfaceDetail;
    d.normal = slope_from_heights(h, hx, hz, delta) * blend_fade(p, BOG_HUMMOCK);
    d.height = mix(0.5, h, blend_fade(p, BOG_HUMMOCK));
    d.ao = mix(1.0, 1.0 - 0.6 * (1.0 - mound), hummock_fade);
    d.tone = mix(0.5, mound, hummock_fade);
    d.mask = mix(0.0, mound, hummock_fade);
    d.roughness = 0.92;
    d.sparkle = 0.0;
    d.porosity = 0.95;
    return d;
}
