import bevy_shader_kit::shaders::noise::hash::hash21;
import bevy_shader_kit::shaders::noise::value2d::value_noise_2d;
import world_geology::shaders::surface::detail::grain_fade;

const STONE_GRAIN: f32 = 26.0;
const STONE_RELIEF: f32 = 2.0;
const STONE_STEP: f32 = 0.1;

fn stone_relief(cell_scale: f32) -> f32 {
    return STONE_RELIEF / max(cell_scale, 1.0e-3);
}

fn stone_radius(cell: vec2<f32>, smallest: f32, widest: f32) -> f32 {
    return smallest + hash21(cell + vec2<f32>(3.1, 5.7)) * widest;
}

fn stone_present(cell: vec2<f32>, density: f32, seed: f32) -> f32 {
    return step(hash21(cell * seed), clamp(density, 0.0, 1.0));
}

fn stone_footprint(f1: f32, radius: f32) -> f32 {
    return 1.0 - smoothstep(radius * 0.86, radius, f1);
}

fn stone_delta(cell_scale: f32) -> f32 {
    return STONE_STEP / max(cell_scale, 1.0e-3);
}

fn stone_tone(p: vec2<f32>, cell: vec2<f32>, stone_scale: f32, spread: f32) -> f32 {
    let seed = cell * 3.7 + vec2<f32>(1.3, 9.1);
    let base = 0.5 + (hash21(seed) - 0.5) * spread;
    let patches = (value_noise_2d(p * stone_scale * 2.3 + seed) - 0.5) * 0.14;
    let grain = (value_noise_2d(p * STONE_GRAIN + seed) - 0.5) * 0.08 * grain_fade(p, STONE_GRAIN);
    return clamp(base + patches + grain, 0.0, 1.0);
}
