import package::shaders::surface::cliff::families::{cliff_base, cliff_column_joints, cliff_flecks};
import package::shaders::noise::fbm2d::fbm_2d;
import package::shaders::surface::detail::{SurfaceDetail, aa_delta, grain_fade};
import package::shaders::math::triplanar::{cliff_projection, triplanar_blend};

fn basalt_height(p: vec2<f32>, fine: f32) -> f32 {
    let joints = cliff_column_joints(p, 3.5, 0.06);
    let vesicles = cliff_flecks(p, 14.0, 0.88);
    let grain = fbm_2d(p * 18.0, 3);
    return -joints * 0.1 - vesicles * 0.1 * fine + grain * 0.03 * fine + 0.4;
}

fn basalt_surface(p: vec2<f32>) -> SurfaceDetail {
    let delta = aa_delta(p, 0.05);
    let fine = grain_fade(p, 14.0);
    let h = basalt_height(p, fine);
    let hx = basalt_height(p + vec2<f32>(delta, 0.0), fine);
    let hz = basalt_height(p + vec2<f32>(0.0, delta), fine);
    var d = cliff_base(h, hx, hz, delta);
    let joints = cliff_column_joints(p, 3.5, 0.06);
    let grain = fbm_2d(p * 18.0, 3);
    d.tone = mix(0.45, grain, 0.15) - joints * 0.1;
    d.mask = cliff_flecks(p, 14.0, 0.88);
    d.roughness = 0.88;
    d.sparkle = 0.0;
    d.porosity = 0.7;
    return d;
}

fn cliff_basalt(pos: vec3<f32>, normal: vec3<f32>) -> SurfaceDetail {
    let projection = cliff_projection(pos, normal, 4.0);
    return triplanar_blend(projection, basalt_surface(projection.xz), basalt_surface(projection.xy), basalt_surface(projection.zy));
}
