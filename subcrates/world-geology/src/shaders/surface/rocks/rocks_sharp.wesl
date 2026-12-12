import bevy_shader_kit::shaders::noise::cellular2d::{Cellular, cellular_2d};
import bevy_shader_kit::shaders::noise::hash::hash21;
import bevy_shader_kit::shaders::noise::value2d::value_noise_2d;
import world_geology::shaders::surface::detail::{SurfaceDetail, aa_delta, blend_fade, grain_fade, slope_from_heights};
import world_geology::shaders::surface::rocks::rocks_stone::{stone_delta, stone_present, stone_relief, stone_tone};

const SHARP_FACET: f32 = 4.5;
const SHARP_CHIP: f32 = 7.5;

fn sharp_present(c: Cellular, density: f32) -> f32 {
    return stone_present(c.cell, density, 1.3);
}

fn sharp_tilt(c: Cellular) -> vec2<f32> {
    return vec2<f32>(
        hash21(c.cell + vec2<f32>(4.1, 7.7)),
        hash21(c.cell + vec2<f32>(2.9, 0.7)),
    ) - vec2<f32>(0.5);
}

fn sharp_height(p: vec2<f32>, density: f32, chip_fade: f32) -> f32 {
    let c = cellular_2d(p * SHARP_FACET);
    let present = sharp_present(c, density);
    let relief = stone_relief(SHARP_FACET);
    let local = p * SHARP_FACET - c.cell;
    let facet = dot(local, sharp_tilt(c)) * relief * 0.65;
    let core = 1.0 - smoothstep(0.0, 0.52, c.f1);
    let bevel = 1.0 - smoothstep(0.0, 0.2, c.f2 - c.f1);
    let chip = (value_noise_2d(p * SHARP_CHIP) - 0.5) * relief * 0.2 * chip_fade;
    let ground = value_noise_2d(p * 1.4) * 0.05;
    return present * (core * relief + facet - bevel * relief * 0.35 + chip) + ground;
}

fn rocks_sharp(p: vec2<f32>, density: f32) -> SurfaceDetail {
    let delta = aa_delta(p, stone_delta(SHARP_FACET));
    let facet_fade = grain_fade(p, SHARP_FACET);
    let chip_fade = grain_fade(p, SHARP_CHIP);
    let h = sharp_height(p, density, chip_fade);
    let hx = sharp_height(p + vec2<f32>(delta, 0.0), density, chip_fade);
    let hz = sharp_height(p + vec2<f32>(0.0, delta), density, chip_fade);
    let c = cellular_2d(p * SHARP_FACET);
    let present = sharp_present(c, density);
    var d: SurfaceDetail;
    d.normal = slope_from_heights(h, hx, hz, delta) * blend_fade(p, SHARP_FACET);
    d.height = mix(0.5, h, blend_fade(p, SHARP_FACET));
    d.ao = mix(1.0, 1.0 - 0.6 * present * smoothstep(0.0, 0.24, c.f2 - c.f1), facet_fade);
    d.tone = mix(0.5, stone_tone(p, c.cell, SHARP_FACET, 0.45), facet_fade);
    d.mask = mix(0.0, present, facet_fade);
    d.roughness = 0.76;
    d.sparkle = 0.06;
    d.porosity = 0.3;
    return d;
}
