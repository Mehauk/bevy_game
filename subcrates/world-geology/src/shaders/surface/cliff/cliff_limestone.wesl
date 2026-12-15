import world_geology::shaders::surface::cliff::families::{cliff_base, cliff_bedding, cliff_flecks};
import world_geology::shaders::surface::detail::{SurfaceDetail, aa_delta, grain_fade};
import world_geology::shaders::shading::triplanar::{cliff_projection, triplanar_blend};

fn limestone_height(p: vec2<f32>, fine: f32, bed_fade: f32) -> f32 {
    let beds = cliff_bedding(p, 1.6, 0.4, 2) * bed_fade;
    let pits = cliff_flecks(p, 8.0, 0.86);
    return beds * 0.35 - pits * 0.15 * fine + 0.4;
}

fn limestone_surface(p: vec2<f32>) -> SurfaceDetail {
    let delta = aa_delta(p, 0.05);
    let fine = grain_fade(p, 8.0);
    let bed_fade = grain_fade(p, 1.6);
    let h = limestone_height(p, fine, bed_fade);
    let hx = limestone_height(p + vec2<f32>(delta, 0.0), fine, bed_fade);
    let hz = limestone_height(p + vec2<f32>(0.0, delta), fine, bed_fade);
    var d = cliff_base(h, hx, hz, delta);
    d.tone = mix(0.5, cliff_bedding(p, 1.6, 0.4, 2), 0.6 * bed_fade);
    d.mask = cliff_flecks(p, 8.0, 0.86) * fine;
    d.roughness = 0.8;
    d.sparkle = 0.05 * fine;
    d.porosity = 0.6;
    return d;
}

fn cliff_limestone(pos: vec3<f32>, normal: vec3<f32>) -> SurfaceDetail {
    let projection = cliff_projection(pos, normal, 4.0);
    return triplanar_blend(projection, limestone_surface(projection.xz), limestone_surface(projection.xy), limestone_surface(projection.zy));
}
