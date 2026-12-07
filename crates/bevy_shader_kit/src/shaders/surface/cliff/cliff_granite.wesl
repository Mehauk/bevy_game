import package::shaders::surface::cliff::families::{cliff_base, cliff_crystals, cliff_flecks};
import package::shaders::noise::fbm2d::fbm_2d;
import package::shaders::surface::detail::{SurfaceDetail, aa_delta, detail_mix, grain_fade};
import package::shaders::math::triplanar::cliff_projection;

fn granite_height(p: vec2<f32>, fine: f32) -> f32 {
    let crystals = cliff_crystals(p, 7.5, 1.35, 0.4);
    let matrix = fbm_2d(p * 22.0, 3);
    return crystals * 0.32 + matrix * 0.2 * fine + 0.15;
}

fn granite_surface(p: vec2<f32>) -> SurfaceDetail {
    let delta = aa_delta(p, 0.05);
    let fine = grain_fade(p, 22.0);
    let h = granite_height(p, fine);
    let hx = granite_height(p + vec2<f32>(delta, 0.0), fine);
    let hz = granite_height(p + vec2<f32>(0.0, delta), fine);
    var d = cliff_base(h, hx, hz, delta);
    d.tone = mix(0.5, cliff_crystals(p, 7.5, 1.35, 0.4), 0.42);
    d.mask = cliff_flecks(p, 30.0, 0.93);
    d.roughness = 0.72;
    d.sparkle = 0.35 * fine;
    d.porosity = 0.25;
    return d;
}

fn cliff_granite(pos: vec3<f32>, normal: vec3<f32>) -> SurfaceDetail {
    let projection = cliff_projection(pos, normal, 4.0);
    let xz = granite_surface(projection.xz);
    let xy = granite_surface(projection.xy);
    let zy = granite_surface(projection.zy);
    let side = detail_mix(xy, zy, projection.weight_zy / max(projection.weight_xy + projection.weight_zy, 1.0e-5));
    return detail_mix(xz, side, 1.0 - projection.weight_xz);
}
