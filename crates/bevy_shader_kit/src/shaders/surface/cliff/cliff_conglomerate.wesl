import package::shaders::surface::cliff::families::{cliff_base, cliff_clasts};
import package::shaders::noise::fbm2d::fbm_2d;
import package::shaders::surface::detail::{SurfaceDetail, aa_delta, detail_mix, grain_fade};
import package::shaders::math::triplanar::cliff_projection;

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
    d.tone = mix(0.5, cliff_clasts(p, 1.6, 0.35, 1.0, 0.36), 0.8);
    d.mask = cliff_clasts(p, 1.6, 0.35, 1.0, 0.36);
    d.roughness = 0.8;
    d.sparkle = 0.1 * fine;
    d.porosity = 0.5;
    return d;
}

fn cliff_conglomerate(pos: vec3<f32>, normal: vec3<f32>) -> SurfaceDetail {
    let projection = cliff_projection(pos, normal, 4.0);
    let xz = conglomerate_surface(projection.xz);
    let xy = conglomerate_surface(projection.xy);
    let zy = conglomerate_surface(projection.zy);
    let side = detail_mix(xy, zy, projection.weight_zy / max(projection.weight_xy + projection.weight_zy, 1.0e-5));
    return detail_mix(xz, side, 1.0 - projection.weight_xz);
}
