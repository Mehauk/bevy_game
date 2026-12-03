import package::shaders::noise::hash::hash21;
import package::shaders::noise::value2d::value_noise_2d;
import package::shaders::noise::cellular2d::{Cellular, cellular_2d};
import package::shaders::surface::detail::SurfaceDetail;

const SMOOTH_STONE: f32 = 0.45;

fn smooth_present(c: Cellular, density: f32) -> f32 {
    return step(hash21(c.cell * 1.7), clamp(density, 0.0, 1.0));
}

fn smooth_height(p: vec2<f32>, density: f32) -> f32 {
    let c = cellular_2d(p * SMOOTH_STONE);
    let present = smooth_present(c, density);
    let radius = 0.5 + hash21(c.cell + vec2<f32>(3.1, 5.7)) * 0.3;
    let dome = 1.0 - smoothstep(0.0, radius, c.f1);
    let wobble = value_noise_2d(p * 2.0) * 0.05;
    let ground = value_noise_2d(p * 1.3) * 0.06;
    return present * (dome * dome * 0.75 + wobble) + ground;
}

fn rocks_smooth(p: vec2<f32>, density: f32) -> SurfaceDetail {
    let delta = 0.15;
    let h = smooth_height(p, density);
    let hx = smooth_height(p + vec2<f32>(delta, 0.0), density);
    let hz = smooth_height(p + vec2<f32>(0.0, delta), density);
    let c = cellular_2d(p * SMOOTH_STONE);
    var d: SurfaceDetail;
    d.normal = vec2<f32>(hx - h, hz - h) / delta;
    d.height = h;
    d.ao = 1.0 - 0.5 * smooth_present(c, density) * smoothstep(0.45, 0.95, c.f1);
    d.tone = c.cell_hash;
    return d;
}
