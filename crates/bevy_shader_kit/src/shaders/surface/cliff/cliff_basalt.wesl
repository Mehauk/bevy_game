import package::shaders::surface::cliff::families::{cliff_base, cliff_column_joints, cliff_columns, cliff_flecks};
import package::shaders::surface::detail::{SurfaceDetail, aa_delta, detail_mix, grain_fade};
import package::shaders::math::triplanar::cliff_projection;

fn basalt_height(p: vec2<f32>, fine: f32) -> f32 {
    let columns = cliff_columns(p, 2.2, 3.0);
    let joints = cliff_column_joints(p, 2.2, 0.06);
    let vesicles = cliff_flecks(p, 14.0, 0.88);
    return columns * 0.4 - joints * 0.25 - vesicles * 0.1 * fine + 0.4;
}

fn basalt_surface(p: vec2<f32>) -> SurfaceDetail {
    let delta = aa_delta(p, 0.05);
    let fine = grain_fade(p, 14.0);
    let h = basalt_height(p, fine);
    let hx = basalt_height(p + vec2<f32>(delta, 0.0), fine);
    let hz = basalt_height(p + vec2<f32>(0.0, delta), fine);
    var d = cliff_base(h, hx, hz, delta);
    d.tone = mix(0.5, cliff_columns(p, 2.2, 3.0), 0.6);
    d.mask = cliff_flecks(p, 14.0, 0.88);
    d.roughness = 0.88;
    d.sparkle = 0.0;
    d.porosity = 0.7;
    return d;
}

fn cliff_basalt(pos: vec3<f32>, normal: vec3<f32>) -> SurfaceDetail {
    let projection = cliff_projection(pos, normal, 4.0);
    let xz = basalt_surface(projection.xz);
    let xy = basalt_surface(projection.xy);
    let zy = basalt_surface(projection.zy);
    let side = detail_mix(xy, zy, projection.weight_zy / max(projection.weight_xy + projection.weight_zy, 1.0e-5));
    return detail_mix(xz, side, 1.0 - projection.weight_xz);
}
