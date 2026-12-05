import package::shaders::surface::cliff::families::{cliff_base, cliff_foliation};
import package::shaders::noise::fbm2d::ridged_fbm_2d;
import package::shaders::surface::detail::{SurfaceDetail, aa_delta, grain_fade};
import package::shaders::math::triplanar::cliff_coords;

fn schist_height(p: vec2<f32>, fine: f32) -> f32 {
    let platy = cliff_foliation(p, 8.0, 0.5, 9.0);
    let wrinkle = ridged_fbm_2d(p * 2.0, 4);
    return platy * 0.3 + wrinkle * 0.2 + 0.35;
}

fn cliff_schist(pos: vec3<f32>, normal: vec3<f32>) -> SurfaceDetail {
    let p = cliff_coords(pos, normal);
    let delta = aa_delta(p, 0.04);
    let fine = grain_fade(p, 9.0);
    let h = schist_height(p, fine);
    let hx = schist_height(p + vec2<f32>(delta, 0.0), fine);
    let hz = schist_height(p + vec2<f32>(0.0, delta), fine);
    var d = cliff_base(h, hx, hz, delta);
    d.tone = mix(0.5, cliff_foliation(p, 8.0, 0.5, 9.0), 0.8);
    d.mask = cliff_foliation(p, 8.0, 0.5, 9.0);
    d.roughness = 0.65;
    d.sparkle = 0.5 * fine;
    d.porosity = 0.4;
    return d;
}
