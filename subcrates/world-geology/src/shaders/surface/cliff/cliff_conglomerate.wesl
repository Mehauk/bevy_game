import world_geology::shaders::surface::cliff::families::{cliff_base, cliff_clasts};
import bevy_shader_kit::shaders::noise::fbm2d::fbm_2d;
import world_geology::shaders::surface::detail::{SurfaceDetail, aa_delta, grain_fade};
import world_geology::shaders::shading::triplanar::{cliff_projection, triplanar_blend};

fn conglomerate_height(p: vec2<f32>, fine: f32) -> f32 {
    let clasts = cliff_clasts(p, 1.6, 0.35, 1.0, 0.36);
    let matrix = fbm_2d(p * 12.0, 4);
    return clasts * 0.55 + matrix * 0.15 * fine + 0.2;
}

fn conglomerate_surface(p: vec2<f32>) -> SurfaceDetail {
    let delta = aa_delta(p, 0.05);
    let fine = grain_fade(p, 12.0);
    let h = conglomerate_height(p, fine);
    let hx = conglomerate_height(p + vec2<f32>(delta, 0.0), fine);
    let hz = conglomerate_height(p + vec2<f32>(0.0, delta), fine);
    var d = cliff_base(h, hx, hz, delta);
    let clasts = cliff_clasts(p, 1.6, 0.35, 1.0, 0.36);
    d.tone = mix(0.5, clasts, 0.8);
    d.mask = clasts;
    d.roughness = 0.8;
    d.sparkle = 0.1 * fine;
    d.porosity = 0.5;
    return d;
}

fn cliff_conglomerate(pos: vec3<f32>, normal: vec3<f32>) -> SurfaceDetail {
    let projection = cliff_projection(pos, normal, 4.0);
    return triplanar_blend(projection, conglomerate_surface(projection.xz), conglomerate_surface(projection.xy), conglomerate_surface(projection.zy));
}
