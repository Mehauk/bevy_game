import package::shaders::surface::cliff::families::{cliff_base, cliff_cross_beds};
import package::shaders::noise::fbm2d::fbm_2d;
import package::shaders::surface::detail::{SurfaceDetail, aa_delta, detail_mix, grain_fade};
import package::shaders::math::triplanar::cliff_projection;

fn sandstone_height(p: vec2<f32>, fine: f32) -> f32 {
    let beds = cliff_cross_beds(p, 3.0, 0.5);
    let grain = fbm_2d(p * 20.0, 3);
    return beds * 0.4 + grain * 0.15 * fine + 0.2;
}

fn sandstone_surface(p: vec2<f32>) -> SurfaceDetail {
    let delta = aa_delta(p, 0.05);
    let fine = grain_fade(p, 20.0);
    let h = sandstone_height(p, fine);
    let hx = sandstone_height(p + vec2<f32>(delta, 0.0), fine);
    let hz = sandstone_height(p + vec2<f32>(0.0, delta), fine);
    var d = cliff_base(h, hx, hz, delta);
    d.tone = mix(0.5, cliff_cross_beds(p, 3.0, 0.5), 0.7);
    d.mask = 1.0 - smoothstep(0.2, 0.7, cliff_cross_beds(p, 3.0, 0.5));
    d.roughness = 0.85;
    d.sparkle = 0.15 * fine;
    d.porosity = 0.55;
    return d;
}

fn cliff_sandstone(pos: vec3<f32>, normal: vec3<f32>) -> SurfaceDetail {
    let projection = cliff_projection(pos, normal, 4.0);
    let flat = sandstone_surface(projection.flat);
    let side = sandstone_surface(projection.side);
    return detail_mix(flat, side, projection.side_weight);
}
