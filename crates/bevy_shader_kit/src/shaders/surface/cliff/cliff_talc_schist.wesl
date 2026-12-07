import package::shaders::surface::cliff::families::{cliff_base, cliff_foliation};
import package::shaders::noise::fbm2d::fbm_2d;
import package::shaders::surface::detail::{SurfaceDetail, aa_delta, detail_mix, grain_fade};
import package::shaders::math::triplanar::cliff_projection;

fn talc_schist_height(p: vec2<f32>, fine: f32) -> f32 {
    let soapy = cliff_foliation(p, 6.0, 1.2, 5.0);
    let silky = fbm_2d(p * 12.0, 3);
    return soapy * 0.22 + silky * 0.1 * fine + 0.4;
}

fn talc_schist_surface(p: vec2<f32>) -> SurfaceDetail {
    let delta = aa_delta(p, 0.04);
    let fine = grain_fade(p, 12.0);
    let h = talc_schist_height(p, fine);
    let hx = talc_schist_height(p + vec2<f32>(delta, 0.0), fine);
    let hz = talc_schist_height(p + vec2<f32>(0.0, delta), fine);
    var d = cliff_base(h, hx, hz, delta);
    d.tone = mix(0.5, cliff_foliation(p, 6.0, 1.2, 5.0), 0.7);
    d.mask = cliff_foliation(p, 6.0, 1.2, 5.0);
    d.roughness = 0.4;
    d.sparkle = 0.25 * fine;
    d.porosity = 0.45;
    return d;
}

fn cliff_talc_schist(pos: vec3<f32>, normal: vec3<f32>) -> SurfaceDetail {
    let projection = cliff_projection(pos, normal, 4.0);
    let xz = talc_schist_surface(projection.xz);
    let xy = talc_schist_surface(projection.xy);
    let zy = talc_schist_surface(projection.zy);
    let side = detail_mix(xy, zy, projection.weight_zy / max(projection.weight_xy + projection.weight_zy, 1.0e-5));
    return detail_mix(xz, side, 1.0 - projection.weight_xz);
}
