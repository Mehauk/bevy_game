import package::shaders::surface::cliff::families::{cliff_base, cliff_crystals, cliff_veins};
import package::shaders::noise::fbm2d::warped_fbm_2d;
import package::shaders::surface::detail::{SurfaceDetail, aa_delta, detail_mix, grain_fade};
import package::shaders::math::triplanar::cliff_projection;

fn marble_height(p: vec2<f32>, fine: f32) -> f32 {
    let folded = warped_fbm_2d(p * 0.7, 0.6, 1.1);
    let veins = cliff_veins(p, 1.1, 0.05);
    let sugar = cliff_crystals(p, 13.0, 1.0, 0.7);
    return folded * 0.3 + sugar * 0.15 * fine + veins * 0.08 + 0.35;
}

fn marble_surface(p: vec2<f32>) -> SurfaceDetail {
    let delta = aa_delta(p, 0.04);
    let fine = grain_fade(p, 13.0);
    let h = marble_height(p, fine);
    let hx = marble_height(p + vec2<f32>(delta, 0.0), fine);
    let hz = marble_height(p + vec2<f32>(0.0, delta), fine);
    var d = cliff_base(h, hx, hz, delta);
    d.tone = mix(0.5, warped_fbm_2d(p * 0.7, 0.6, 1.1), 0.7);
    d.mask = cliff_veins(p, 1.1, 0.05);
    d.roughness = 0.35;
    d.sparkle = 0.3 * fine;
    d.porosity = 0.15;
    return d;
}

fn cliff_marble(pos: vec3<f32>, normal: vec3<f32>) -> SurfaceDetail {
    let projection = cliff_projection(pos, normal, 4.0);
    let flat = marble_surface(projection.flat);
    let side = marble_surface(projection.side);
    return detail_mix(flat, side, projection.side_weight);
}
