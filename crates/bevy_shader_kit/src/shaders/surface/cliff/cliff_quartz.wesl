import package::shaders::surface::cliff::families::{cliff_base, cliff_conchoidal, cliff_crystals};
import package::shaders::surface::detail::{SurfaceDetail, aa_delta, detail_mix, grain_fade};
import package::shaders::math::triplanar::cliff_projection;

fn quartz_height(p: vec2<f32>, fine: f32) -> f32 {
    let sugary = cliff_crystals(p, 11.0, 1.0, 0.0);
    let shells = cliff_conchoidal(p, 1.2);
    return sugary * 0.4 + shells * 0.3 + 0.2;
}

fn quartz_surface(p: vec2<f32>) -> SurfaceDetail {
    let delta = aa_delta(p, 0.04);
    let fine = grain_fade(p, 11.0);
    let h = quartz_height(p, fine);
    let hx = quartz_height(p + vec2<f32>(delta, 0.0), fine);
    let hz = quartz_height(p + vec2<f32>(0.0, delta), fine);
    var d = cliff_base(h, hx, hz, delta);
    d.tone = mix(0.5, cliff_crystals(p, 11.0, 1.0, 0.0), 0.8);
    d.mask = 1.0 - smoothstep(0.2, 0.8, cliff_conchoidal(p, 1.2));
    d.roughness = 0.45;
    d.sparkle = 0.6 * fine;
    d.porosity = 0.12;
    return d;
}

fn cliff_quartz(pos: vec3<f32>, normal: vec3<f32>) -> SurfaceDetail {
    let projection = cliff_projection(pos, normal, 4.0);
    let flat = quartz_surface(projection.flat);
    let side = quartz_surface(projection.side);
    return detail_mix(flat, side, projection.side_weight);
}
