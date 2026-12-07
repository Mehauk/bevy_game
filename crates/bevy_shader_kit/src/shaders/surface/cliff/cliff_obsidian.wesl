import package::shaders::surface::cliff::families::{cliff_base, cliff_conchoidal};
import package::shaders::noise::value2d::value_noise_2d;
import package::shaders::surface::detail::{SurfaceDetail, aa_delta, detail_mix, grain_fade};
import package::shaders::math::triplanar::cliff_projection;

fn obsidian_height(p: vec2<f32>, fine: f32) -> f32 {
    let shells = cliff_conchoidal(p, 0.9);
    let rip = value_noise_2d(p * 6.0);
    return shells * 0.45 + rip * 0.06 * fine + 0.3;
}

fn obsidian_surface(p: vec2<f32>) -> SurfaceDetail {
    let delta = aa_delta(p, 0.05);
    let fine = grain_fade(p, 6.0);
    let h = obsidian_height(p, fine);
    let hx = obsidian_height(p + vec2<f32>(delta, 0.0), fine);
    let hz = obsidian_height(p + vec2<f32>(0.0, delta), fine);
    var d = cliff_base(h, hx, hz, delta);
    d.tone = mix(0.5, cliff_conchoidal(p, 0.9), 0.6);
    d.mask = 1.0 - smoothstep(0.15, 0.75, cliff_conchoidal(p, 0.9));
    d.roughness = 0.2;
    d.sparkle = 0.5;
    d.porosity = 0.05;
    return d;
}

fn cliff_obsidian(pos: vec3<f32>, normal: vec3<f32>) -> SurfaceDetail {
    let projection = cliff_projection(pos, normal, 4.0);
    let flat = obsidian_surface(projection.flat);
    let side = obsidian_surface(projection.side);
    return detail_mix(flat, side, projection.side_weight);
}
