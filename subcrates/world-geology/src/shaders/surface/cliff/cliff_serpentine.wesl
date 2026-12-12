import world_geology::shaders::surface::cliff::families::{cliff_base, cliff_foliation, cliff_veins};
import world_geology::shaders::surface::detail::{SurfaceDetail, aa_delta, grain_fade};
import world_geology::shaders::shading::triplanar::{cliff_projection, triplanar_blend};

fn serpentine_height(p: vec2<f32>, fine: f32) -> f32 {
    let slick = cliff_foliation(p, 5.0, 0.9, 6.0);
    let mesh = cliff_veins(p, 2.4, 0.04);
    return slick * 0.35 + mesh * 0.12 + 0.35;
}

fn serpentine_surface(p: vec2<f32>) -> SurfaceDetail {
    let delta = aa_delta(p, 0.05);
    let fine = grain_fade(p, 6.0);
    let h = serpentine_height(p, fine);
    let hx = serpentine_height(p + vec2<f32>(delta, 0.0), fine);
    let hz = serpentine_height(p + vec2<f32>(0.0, delta), fine);
    var d = cliff_base(h, hx, hz, delta);
    d.tone = mix(0.5, cliff_foliation(p, 5.0, 0.9, 6.0), 0.75);
    d.mask = cliff_veins(p, 2.4, 0.04);
    d.roughness = 0.5;
    d.sparkle = 0.15;
    d.porosity = 0.35;
    return d;
}

fn cliff_serpentine(pos: vec3<f32>, normal: vec3<f32>) -> SurfaceDetail {
    let projection = cliff_projection(pos, normal, 4.0);
    return triplanar_blend(projection, serpentine_surface(projection.xz), serpentine_surface(projection.xy), serpentine_surface(projection.zy));
}
