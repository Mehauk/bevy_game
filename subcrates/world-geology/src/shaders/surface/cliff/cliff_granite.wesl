import world_geology::shaders::surface::cliff::families::{cliff_base, cliff_crystals, cliff_flecks, cliff_grain};
import bevy_shader_kit::shaders::noise::fbm2d::fbm_2d;
import world_geology::shaders::surface::detail::{SurfaceDetail, aa_delta, grain_fade};
import world_geology::shaders::shading::triplanar::{cliff_projection, triplanar_blend};

fn granite_warp(p: vec2<f32>) -> vec2<f32> {
    let q = vec2<f32>(
        fbm_2d(p * 1.6, 3),
        fbm_2d(p * 1.6 + vec2<f32>(5.2, 1.3), 3),
    );
    return p + (q - vec2<f32>(0.5)) * 0.18;
}

fn granite_height(p: vec2<f32>, fine: f32) -> f32 {
    let w = granite_warp(p);
    let crystals = cliff_crystals(w, 9.0, 1.35, 0.4);
    let matrix = fbm_2d(w * 22.0, 3);
    return crystals * 0.08 + matrix * 0.1 * fine + 0.15;
}

fn granite_surface(p: vec2<f32>) -> SurfaceDetail {
    let delta = aa_delta(p, 0.05);
    let fine = grain_fade(p, 22.0);
    let w = granite_warp(p);
    let h = granite_height(p, fine);
    let hx = granite_height(p + vec2<f32>(delta, 0.0), fine);
    let hz = granite_height(p + vec2<f32>(0.0, delta), fine);
    var d = cliff_base(h, hx, hz, delta);
    let mica = cliff_flecks(w, 34.0, 0.82);
    d.tone = mix(0.5, cliff_grain(w, 40.0), 0.3) - mica * 0.35;
    d.mask = mica;
    d.roughness = 0.72;
    d.sparkle = 0.15 * fine;
    d.porosity = 0.25;
    return d;
}

fn cliff_granite(pos: vec3<f32>, normal: vec3<f32>) -> SurfaceDetail {
    let projection = cliff_projection(pos, normal, 4.0);
    return triplanar_blend(projection, granite_surface(projection.xz), granite_surface(projection.xy), granite_surface(projection.zy));
}
