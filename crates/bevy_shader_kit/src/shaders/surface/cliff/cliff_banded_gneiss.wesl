import package::shaders::surface::cliff::families::{cliff_base};
import package::shaders::noise::fbm2d::{fbm_2d, warped_fbm_2d};
import package::shaders::surface::detail::{SurfaceDetail, aa_delta, detail_mix, grain_fade};
import package::shaders::math::triplanar::cliff_projection;

fn banded_gneiss_height(p: vec2<f32>, fine: f32) -> f32 {
    let bent = warped_fbm_2d(p * 0.45, 0.7, 1.3);
    let band = sin((p.y * 4.0 + (bent - 0.5) * 2.5) * 3.14159);
    let sharp = pow(abs(band), 0.4);
    return sharp * 0.35 + fbm_2d(p * 14.0, 3) * 0.1 * fine + 0.35;
}

fn banded_gneiss_surface(p: vec2<f32>) -> SurfaceDetail {
    let delta = aa_delta(p, 0.05);
    let fine = grain_fade(p, 14.0);
    let h = banded_gneiss_height(p, fine);
    let hx = banded_gneiss_height(p + vec2<f32>(delta, 0.0), fine);
    let hz = banded_gneiss_height(p + vec2<f32>(0.0, delta), fine);
    var d = cliff_base(h, hx, hz, delta);
    d.tone = sin((p.y * 4.0 + (warped_fbm_2d(p * 0.45, 0.7, 1.3) - 0.5) * 2.5) * 3.14159) * 0.5 + 0.5;
    d.mask = step(0.0, sin((p.y * 4.0 + (warped_fbm_2d(p * 0.45, 0.7, 1.3) - 0.5) * 2.5) * 3.14159));
    d.roughness = 0.5;
    d.sparkle = 0.35 * fine;
    d.porosity = 0.15;
    return d;
}

fn cliff_banded_gneiss(pos: vec3<f32>, normal: vec3<f32>) -> SurfaceDetail {
    let projection = cliff_projection(pos, normal, 4.0);
    let flat = banded_gneiss_surface(projection.flat);
    let side = banded_gneiss_surface(projection.side);
    return detail_mix(flat, side, projection.side_weight);
}
