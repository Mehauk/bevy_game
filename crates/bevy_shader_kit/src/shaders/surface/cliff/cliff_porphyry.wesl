import package::shaders::surface::cliff::families::{cliff_base, cliff_clasts};
import package::shaders::noise::fbm2d::fbm_2d;
import package::shaders::surface::detail::{SurfaceDetail, aa_delta, detail_mix, grain_fade};
import package::shaders::math::triplanar::cliff_projection;

fn porphyry_height(p: vec2<f32>, fine: f32) -> f32 {
    let ground = fbm_2d(p * 18.0, 3);
    let phenos = cliff_clasts(p, 3.2, 0.72, 0.8, 0.34);
    return ground * 0.18 * fine + phenos * 0.5 + 0.2;
}

fn porphyry_surface(p: vec2<f32>) -> SurfaceDetail {
    let delta = aa_delta(p, 0.05);
    let fine = grain_fade(p, 18.0);
    let h = porphyry_height(p, fine);
    let hx = porphyry_height(p + vec2<f32>(delta, 0.0), fine);
    let hz = porphyry_height(p + vec2<f32>(0.0, delta), fine);
    var d = cliff_base(h, hx, hz, delta);
    d.tone = mix(0.5, cliff_clasts(p, 3.2, 0.72, 0.8, 0.34), 0.8) + (fbm_2d(p * 42.0, 2) - 0.5) * 0.16;
    d.mask = cliff_clasts(p, 3.2, 0.72, 0.8, 0.34);
    d.roughness = 0.6;
    d.sparkle = 0.2 * fine;
    d.porosity = 0.2;
    return d;
}

fn cliff_porphyry(pos: vec3<f32>, normal: vec3<f32>) -> SurfaceDetail {
    let projection = cliff_projection(pos, normal, 4.0);
    let xz = porphyry_surface(projection.xz);
    let xy = porphyry_surface(projection.xy);
    let zy = porphyry_surface(projection.zy);
    let side = detail_mix(xy, zy, projection.weight_zy / max(projection.weight_xy + projection.weight_zy, 1.0e-5));
    return detail_mix(xz, side, 1.0 - projection.weight_xz);
}
