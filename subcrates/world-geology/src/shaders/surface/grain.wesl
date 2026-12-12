import bevy_shader_kit::shaders::noise::value2d::value_noise_2d;
import world_geology::shaders::surface::detail::rot2;

fn grain_noise(p: vec2<f32>, scale: f32) -> f32 {
    let q = rot2(p, 0.7) * scale;
    return value_noise_2d(q) * 0.6 + value_noise_2d(q * 3.7 + vec2<f32>(4.1, 8.3)) * 0.4;
}