import package::shaders::surface::cliff::families::{cliff_base, cliff_clasts};
import package::shaders::noise::fbm2d::fbm_2d;
import package::shaders::surface::detail::{SurfaceDetail, aa_delta, detail_mix, grain_fade};
import package::shaders::math::triplanar::cliff_projection;

fn breccia_height(p: vec2<f32>, fine: f32) -> f32 {
    let shards = cliff_clasts(p, 2.0, 0.15, 0.15, 0.52);
    let matrix = fbm_2d(p * 14.0, 3);
    return shards * 0.25 + matrix * 0.15 * fine + 0.3;
}

fn breccia_surface(p: vec2<f32>) -> SurfaceDetail {
    let delta = aa_delta(p, 0.05);
    let fine = grain_fade(p, 14.0);
    let h = breccia_height(p, fine);
    let hx = breccia_height(p + vec2<f32>(delta, 0.0), fine);
    let hz = breccia_height(p + vec2<f32>(0.0, delta), fine);
    var d = cliff_base(h, hx, hz, delta);
    d.tone = mix(0.4, 0.6, cliff_clasts(p, 2.0, 0.15, 0.15, 0.52));
    d.mask = cliff_clasts(p, 2.0, 0.15, 0.15, 0.52);
    d.roughness = 0.78;
    d.sparkle = 0.08 * fine;
    d.porosity = 0.45;
    return d;
}

fn cliff_breccia(pos: vec3<f32>, normal: vec3<f32>) -> SurfaceDetail {
    let projection = cliff_projection(pos, normal, 4.0);
    let xz = breccia_surface(projection.xz);
    let xy = breccia_surface(projection.xy);
    let zy = breccia_surface(projection.zy);
    let side = detail_mix(xy, zy, projection.weight_zy / max(projection.weight_xy + projection.weight_zy, 1.0e-5));
    return detail_mix(xz, side, 1.0 - projection.weight_xz);
}
