import package::shaders::surface::cliff::families::{cliff_base, cliff_crystals, cliff_foliation};
import package::shaders::noise::fbm2d::warped_fbm_2d;
import package::shaders::surface::detail::{SurfaceDetail, aa_delta, detail_mix, grain_fade};
import package::shaders::math::triplanar::cliff_projection;

fn gneiss_height(p: vec2<f32>, fine: f32) -> f32 {
    let bands = cliff_foliation(p, 3.0, 0.7, 4.0);
    let folded = warped_fbm_2d(p * 0.5, 0.8, 0.9);
    let sugar = cliff_crystals(p, 10.0, 1.2, 0.3);
    return bands * 0.3 + folded * 0.2 + sugar * 0.12 * fine + 0.3;
}

fn gneiss_surface(p: vec2<f32>) -> SurfaceDetail {
    let delta = aa_delta(p, 0.05);
    let fine = grain_fade(p, 10.0);
    let h = gneiss_height(p, fine);
    let hx = gneiss_height(p + vec2<f32>(delta, 0.0), fine);
    let hz = gneiss_height(p + vec2<f32>(0.0, delta), fine);
    var d = cliff_base(h, hx, hz, delta);
    d.tone = mix(0.5, cliff_foliation(p, 3.0, 0.7, 4.0), 0.75);
    d.mask = 1.0 - cliff_foliation(p, 3.0, 0.7, 4.0);
    d.roughness = 0.6;
    d.sparkle = 0.3 * fine;
    d.porosity = 0.2;
    return d;
}

fn cliff_gneiss(pos: vec3<f32>, normal: vec3<f32>) -> SurfaceDetail {
    let projection = cliff_projection(pos, normal, 4.0);
    let flat = gneiss_surface(projection.flat);
    let side = gneiss_surface(projection.side);
    return detail_mix(flat, side, projection.side_weight);
}
