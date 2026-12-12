import world_geology::shaders::surface::cliff::families::{cliff_base, cliff_conchoidal};
import bevy_shader_kit::shaders::noise::value2d::value_noise_2d;
import world_geology::shaders::surface::detail::{SurfaceDetail, aa_delta, grain_fade};
import world_geology::shaders::shading::triplanar::{cliff_projection, triplanar_blend};

fn obsidian_height(p: vec2<f32>, fine: f32) -> f32 {
    let shells = cliff_conchoidal(p, 0.9);
    let rip = value_noise_2d(p * 6.0);
    return shells * 0.18 + rip * 0.04 * fine + 0.3;
}

fn obsidian_surface(p: vec2<f32>) -> SurfaceDetail {
    let delta = aa_delta(p, 0.05);
    let fine = grain_fade(p, 6.0);
    let h = obsidian_height(p, fine);
    let hx = obsidian_height(p + vec2<f32>(delta, 0.0), fine);
    let hz = obsidian_height(p + vec2<f32>(0.0, delta), fine);
    var d = cliff_base(h, hx, hz, delta);
    d.tone = mix(0.5, cliff_conchoidal(p, 0.9), 0.35);
    d.mask = 1.0 - smoothstep(0.15, 0.75, cliff_conchoidal(p, 0.9));
    d.roughness = 0.12;
    d.sparkle = 0.65;
    d.porosity = 0.05;
    return d;
}

fn cliff_obsidian(pos: vec3<f32>, normal: vec3<f32>) -> SurfaceDetail {
    let projection = cliff_projection(pos, normal, 4.0);
    return triplanar_blend(projection, obsidian_surface(projection.xz), obsidian_surface(projection.xy), obsidian_surface(projection.zy));
}
