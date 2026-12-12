import world_geology::shaders::surface::cliff::families::{cliff_base, cliff_foliation};
import bevy_shader_kit::shaders::noise::fbm2d::ridged_fbm_2d;
import world_geology::shaders::surface::detail::{SurfaceDetail, aa_delta, grain_fade};
import world_geology::shaders::shading::triplanar::{cliff_projection, triplanar_blend};

fn schist_height(p: vec2<f32>, fine: f32) -> f32 {
    let platy = cliff_foliation(p, 8.0, 0.5, 9.0);
    let wrinkle = ridged_fbm_2d(p * 2.0, 4);
    return platy * 0.3 + wrinkle * 0.2 + 0.35;
}

fn schist_surface(p: vec2<f32>) -> SurfaceDetail {
    let delta = aa_delta(p, 0.04);
    let fine = grain_fade(p, 9.0);
    let h = schist_height(p, fine);
    let hx = schist_height(p + vec2<f32>(delta, 0.0), fine);
    let hz = schist_height(p + vec2<f32>(0.0, delta), fine);
    var d = cliff_base(h, hx, hz, delta);
    let platy = cliff_foliation(p, 8.0, 0.5, 9.0);
    d.tone = mix(0.5, platy, 0.8);
    d.mask = platy;
    d.roughness = 0.65;
    d.sparkle = 0.5 * fine;
    d.porosity = 0.4;
    return d;
}

fn cliff_schist(pos: vec3<f32>, normal: vec3<f32>) -> SurfaceDetail {
    let projection = cliff_projection(pos, normal, 4.0);
    return triplanar_blend(projection, schist_surface(projection.xz), schist_surface(projection.xy), schist_surface(projection.zy));
}
