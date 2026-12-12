import world_geology::shaders::surface::cliff::families::{cliff_base, cliff_grain, cliff_veins};
import bevy_shader_kit::shaders::noise::fbm2d::warped_fbm_2d;
import world_geology::shaders::surface::detail::{SurfaceDetail, aa_delta, grain_fade};
import world_geology::shaders::shading::triplanar::{cliff_projection, triplanar_blend};

fn marble_veins(p: vec2<f32>) -> f32 {
    let warp = warped_fbm_2d(p * 0.6, 0.7, 1.3) - 0.5;
    let q = p + warp * 1.6;
    let seams = cliff_veins(q, 1.0, 0.055);
    let sparse = smoothstep(0.38, 0.6, warped_fbm_2d(p * 0.35 + vec2<f32>(11.0, 5.0), 0.6, 1.0));
    return seams * sparse;
}

fn marble_height(p: vec2<f32>, fine: f32) -> f32 {
    let folded = warped_fbm_2d(p * 0.7, 0.6, 1.1);
    let veins = marble_veins(p);
    let sugar = cliff_grain(p, 24.0);
    return folded * 0.3 + sugar * 0.015 * fine + veins * 0.08 + 0.35;
}

fn marble_surface(p: vec2<f32>) -> SurfaceDetail {
    let delta = aa_delta(p, 0.04);
    let fine = grain_fade(p, 20.0);
    let h = marble_height(p, fine);
    let hx = marble_height(p + vec2<f32>(delta, 0.0), fine);
    let hz = marble_height(p + vec2<f32>(0.0, delta), fine);
    var d = cliff_base(h, hx, hz, delta);
    let folded = warped_fbm_2d(p * 0.7, 0.6, 1.1);
    let veins = marble_veins(p);
    d.tone = mix(0.5, folded, 0.7) - veins * 0.25;
    d.mask = veins;
    d.roughness = 0.35;
    d.sparkle = 0.04 * fine;
    d.porosity = 0.15;
    return d;
}

fn cliff_marble(pos: vec3<f32>, normal: vec3<f32>) -> SurfaceDetail {
    let projection = cliff_projection(pos, normal, 4.0);
    return triplanar_blend(projection, marble_surface(projection.xz), marble_surface(projection.xy), marble_surface(projection.zy));
}
