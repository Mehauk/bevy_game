import package::shaders::surface::cliff::families::{cliff_base, cliff_crystals, cliff_veins};
import package::shaders::noise::fbm2d::warped_fbm_2d;
import package::shaders::surface::detail::{SurfaceDetail, aa_delta, detail_mix, grain_fade};
import package::shaders::math::triplanar::cliff_projection;

fn marble_veins(p: vec2<f32>) -> f32 {
    let warp = warped_fbm_2d(p * 0.6, 0.7, 1.3) - 0.5;
    let q = p + warp * 1.6;
    let seams = cliff_veins(q, 1.0, 0.055);
    let sparse = smoothstep(0.38, 0.6, warped_fbm_2d(p * 0.35 + vec2<f32>(11.0, 5.0), 0.6, 1.0));
    return seams * sparse;
}

fn marble_height(p: vec2<f32>, fine: f32) -> f32 {
    let folded = warped_fbm_2d(p * 0.7, 0.6, 1.1);
    let veins = marble_veins(p);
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
    d.mask = marble_veins(p);
    d.roughness = 0.35;
    d.sparkle = 0.3 * fine;
    d.porosity = 0.15;
    return d;
}

fn cliff_marble(pos: vec3<f32>, normal: vec3<f32>) -> SurfaceDetail {
    let projection = cliff_projection(pos, normal, 4.0);
    let xz = marble_surface(projection.xz);
    let xy = marble_surface(projection.xy);
    let zy = marble_surface(projection.zy);
    let side = detail_mix(xy, zy, projection.weight_zy / max(projection.weight_xy + projection.weight_zy, 1.0e-5));
    return detail_mix(xz, side, 1.0 - projection.weight_xz);
}
