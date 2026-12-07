import package::shaders::surface::cliff::families::{cliff_base, cliff_crystals, cliff_patches};
import package::shaders::noise::fbm2d::fbm_2d;
import package::shaders::surface::detail::{SurfaceDetail, aa_delta, detail_mix, grain_fade};
import package::shaders::math::triplanar::cliff_projection;

fn calico_height(p: vec2<f32>, fine: f32) -> f32 {
    let patches = cliff_crystals(p, 3.4, 1.6, 0.2);
    let grain = fbm_2d(p * 16.0, 3);
    return patches * 0.35 + grain * 0.15 * fine + 0.35;
}

fn calico_surface(p: vec2<f32>) -> SurfaceDetail {
    let delta = aa_delta(p, 0.05);
    let fine = grain_fade(p, 16.0);
    let h = calico_height(p, fine);
    let hx = calico_height(p + vec2<f32>(delta, 0.0), fine);
    let hz = calico_height(p + vec2<f32>(0.0, delta), fine);
    var d = cliff_base(h, hx, hz, delta);
    d.tone = mix(0.5, cliff_patches(p, 1.2), 0.8);
    d.mask = cliff_patches(p, 1.2);
    d.roughness = 0.74;
    d.sparkle = 0.2 * fine;
    d.porosity = 0.3;
    return d;
}

fn cliff_calico(pos: vec3<f32>, normal: vec3<f32>) -> SurfaceDetail {
    let projection = cliff_projection(pos, normal, 4.0);
    let xz = calico_surface(projection.xz);
    let xy = calico_surface(projection.xy);
    let zy = calico_surface(projection.zy);
    let side = detail_mix(xy, zy, projection.weight_zy / max(projection.weight_xy + projection.weight_zy, 1.0e-5));
    return detail_mix(xz, side, 1.0 - projection.weight_xz);
}
