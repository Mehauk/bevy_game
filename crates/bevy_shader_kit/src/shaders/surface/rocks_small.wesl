import package::shaders::noise::hash::hash21;
import package::shaders::noise::value2d::value_noise_2d;
import package::shaders::noise::cellular2d::{Cellular, cellular_2d};
import package::shaders::surface::detail::SurfaceDetail;

const SMALL_STONE: f32 = 2.2;

fn small_present(c: Cellular, density: f32) -> f32 {
    return step(hash21(c.cell * 2.3), clamp(density, 0.0, 1.0));
}

fn small_height(p: vec2<f32>, density: f32) -> f32 {
    let c = cellular_2d(p * SMALL_STONE);
    let present = small_present(c, density);
    let radius = 0.35 + hash21(c.cell + vec2<f32>(1.9, 8.3)) * 0.25;
    let dome = 1.0 - smoothstep(0.0, radius, c.f1);
    let grit = value_noise_2d(rot_grit(p)) * 0.04;
    let ground = value_noise_2d(p * 3.0) * 0.05;
    return present * (pow(dome, 1.5) * 0.5 + grit) + ground;
}

fn rot_grit(p: vec2<f32>) -> vec2<f32> {
    return vec2<f32>(p.x * 9.0 - p.y * 3.0, p.y * 9.0 + p.x * 3.0);
}

fn rocks_small(p: vec2<f32>, density: f32) -> SurfaceDetail {
    let delta = 0.04;
    let h = small_height(p, density);
    let hx = small_height(p + vec2<f32>(delta, 0.0), density);
    let hz = small_height(p + vec2<f32>(0.0, delta), density);
    let c = cellular_2d(p * SMALL_STONE);
    var d: SurfaceDetail;
    d.normal = vec2<f32>(hx - h, hz - h) / delta;
    d.height = h;
    d.ao = 1.0 - 0.45 * small_present(c, density) * smoothstep(0.3, 0.8, c.f1);
    d.tone = c.cell_hash;
    return d;
}
