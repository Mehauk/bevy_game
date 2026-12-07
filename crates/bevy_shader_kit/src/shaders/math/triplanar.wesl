import package::shaders::surface::detail::{SurfaceDetail, detail_mix};

struct CliffProjection {
    xz: vec2<f32>,
    xy: vec2<f32>,
    zy: vec2<f32>,
    weight_xz: f32,
    weight_xy: f32,
    weight_zy: f32,
}

fn triplanar_weights(world_normal: vec3<f32>, sharpness: f32) -> vec3<f32> {
    let n = pow(abs(world_normal), vec3<f32>(max(sharpness, 1.0e-2)));
    let total = max(n.x + n.y + n.z, 1.0e-5);
    return n / total;
}

fn cliff_projection(world_pos: vec3<f32>, world_normal: vec3<f32>, sharpness: f32) -> CliffProjection {
    let w = triplanar_weights(world_normal, sharpness);
    var p: CliffProjection;
    p.xz = world_pos.xz;
    p.xy = world_pos.xy;
    p.zy = world_pos.zy;
    p.weight_xz = w.y;
    p.weight_xy = w.z;
    p.weight_zy = w.x;
    return p;
}

fn triplanar_blend(projection: CliffProjection, xz: SurfaceDetail, xy: SurfaceDetail, zy: SurfaceDetail) -> SurfaceDetail {
    let side = detail_mix(xy, zy, projection.weight_zy / max(projection.weight_xy + projection.weight_zy, 1.0e-5));
    return detail_mix(xz, side, 1.0 - projection.weight_xz);
}
