import package::shaders::noise::hash::hash21;
import package::shaders::noise::value2d::value_noise_2d;
import package::shaders::noise::cellular2d::{Cellular, cellular_2d};
import package::shaders::surface::detail::{SurfaceDetail, grain_fade, blend_fade};
import package::shaders::surface::rocks::rocks_stone::{
    stone_delta, stone_footprint, stone_radius, stone_relief, stone_tone,
};

const SMALL_STONE: f32 = 9.0;
const GRIT_FREQ: f32 = 9.5;

fn small_present(c: Cellular, density: f32) -> f32 {
    return step(hash21(c.cell * 2.3), clamp(density, 0.0, 1.0));
}

fn small_height(p: vec2<f32>, density: f32, grit: f32) -> f32 {
    let c = cellular_2d(p * SMALL_STONE);
    let present = small_present(c, density);
    let radius = stone_radius(c.cell, 0.35, 0.25);
    let dome = 1.0 - smoothstep(0.0, radius, c.f1);
    let grit_term = value_noise_2d(rot_grit(p)) * stone_relief(SMALL_STONE) * 0.25;
    let ground = value_noise_2d(p * 3.0) * 0.05;
    return present * (pow(dome, 1.5) * stone_relief(SMALL_STONE) + grit_term * grit) + ground;
}

fn rot_grit(p: vec2<f32>) -> vec2<f32> {
    return vec2<f32>(p.x * 9.0 - p.y * 3.0, p.y * 9.0 + p.x * 3.0);
}

fn rocks_small(p: vec2<f32>, density: f32) -> SurfaceDetail {
    let delta = max(stone_delta(SMALL_STONE), fwidth(p.x) + fwidth(p.y));
    let stone_fade = grain_fade(p, SMALL_STONE);
    let grit_fade = grain_fade(p, GRIT_FREQ);
    let h = small_height(p, density, grit_fade);
    let hx = small_height(p + vec2<f32>(delta, 0.0), density, grit_fade);
    let hz = small_height(p + vec2<f32>(0.0, delta), density, grit_fade);
    let c = cellular_2d(p * SMALL_STONE);
    var d: SurfaceDetail;
    d.normal = vec2<f32>(hx - h, hz - h) / delta * blend_fade(p, SMALL_STONE);
    d.height = mix(0.5, h, blend_fade(p, SMALL_STONE));
    d.ao = mix(1.0, 1.0 - 0.45 * small_present(c, density) * smoothstep(0.3, 0.8, c.f1), stone_fade);
    d.tone = mix(0.5, stone_tone(p, c.cell, SMALL_STONE, 0.4), stone_fade);
    d.mask = mix(0.0, small_present(c, density) * stone_footprint(c.f1, stone_radius(c.cell, 0.35, 0.25)), stone_fade);
    d.roughness = 0.72;
    d.sparkle = 0.04;
    d.porosity = 0.45;
    return d;
}
