import package::shaders::surface::cliff::families::{cliff_base, cliff_crystals, cliff_flecks, cliff_patches};
import package::shaders::noise::fbm2d::fbm_2d;
import package::shaders::surface::detail::{SurfaceDetail, aa_delta, grain_fade};
import package::shaders::math::triplanar::{cliff_projection, triplanar_blend};

fn calico_height(p: vec2<f32>, fine: f32) -> f32 {
    let patches = cliff_crystals(p, 3.4, 1.6, 0.2);
    let crystals = cliff_crystals(p, 9.0, 1.25, 0.6);
    let grain = fbm_2d(p * 16.0, 3);
    return patches * 0.22 + crystals * 0.22 + grain * 0.1 * fine + 0.3;
}

fn calico_surface(p: vec2<f32>) -> SurfaceDetail {
    let delta = aa_delta(p, 0.05);
    let fine = grain_fade(p, 16.0);
    let h = calico_height(p, fine);
    let hx = calico_height(p + vec2<f32>(delta, 0.0), fine);
    let hz = calico_height(p + vec2<f32>(0.0, delta), fine);
    var d = cliff_base(h, hx, hz, delta);
    let patches = cliff_patches(p, 1.8);
    let crystals = cliff_crystals(p, 9.0, 1.25, 0.6);
    let darks = cliff_flecks(p, 26.0, 0.88);
    d.tone = mix(0.5, patches, 0.65) + (crystals - 0.5) * 0.25 - darks * 0.25;
    d.mask = patches;
    d.roughness = 0.74;
    d.sparkle = 0.2 * fine;
    d.porosity = 0.3;
    return d;
}

fn cliff_calico(pos: vec3<f32>, normal: vec3<f32>) -> SurfaceDetail {
    let projection = cliff_projection(pos, normal, 4.0);
    return triplanar_blend(projection, calico_surface(projection.xz), calico_surface(projection.xy), calico_surface(projection.zy));
}
