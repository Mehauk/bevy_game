import world_geology::shaders::surface::cliff::families::{cliff_base, cliff_grain};
import bevy_shader_kit::shaders::noise::fbm2d::warped_fbm_2d;
import world_geology::shaders::surface::detail::{SurfaceDetail, aa_delta, grain_fade};
import world_geology::shaders::shading::triplanar::{cliff_projection, triplanar_blend};

fn banded_gneiss_height(p: vec2<f32>, fine: f32) -> f32 {
    let bent = warped_fbm_2d(p * 0.45, 0.7, 1.3);
    let band = sin((p.y * 4.0 + (bent - 0.5) * 2.5) * 3.14159);
    let sharp = pow(abs(band), 0.4);
    return sharp * 0.35 + cliff_grain(p, 14.0) * 0.1 * fine + 0.35;
}

fn banded_gneiss_surface(p: vec2<f32>) -> SurfaceDetail {
    let delta = aa_delta(p, 0.05);
    let fine = grain_fade(p, 14.0);
    let h = banded_gneiss_height(p, fine);
    let hx = banded_gneiss_height(p + vec2<f32>(delta, 0.0), fine);
    let hz = banded_gneiss_height(p + vec2<f32>(0.0, delta), fine);
    var d = cliff_base(h, hx, hz, delta);
    let band = sin((p.y * 4.0 + (warped_fbm_2d(p * 0.45, 0.7, 1.3) - 0.5) * 2.5) * 3.14159);
    d.tone = band * 0.5 + 0.5;
    d.mask = step(0.0, band);
    d.roughness = 0.5;
    d.sparkle = 0.35 * fine;
    d.porosity = 0.15;
    return d;
}

fn cliff_banded_gneiss(pos: vec3<f32>, normal: vec3<f32>) -> SurfaceDetail {
    let projection = cliff_projection(pos, normal, 4.0);
    return triplanar_blend(projection, banded_gneiss_surface(projection.xz), banded_gneiss_surface(projection.xy), banded_gneiss_surface(projection.zy));
}
