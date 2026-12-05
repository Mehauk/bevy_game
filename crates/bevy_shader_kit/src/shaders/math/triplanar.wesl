struct CliffProjection {
    flat: vec2<f32>,
    side: vec2<f32>,
    side_weight: f32,
}

fn triplanar_weights(world_normal: vec3<f32>, sharpness: f32) -> vec3<f32> {
    let n = pow(abs(world_normal), vec3<f32>(max(sharpness, 1.0e-2)));
    let total = max(n.x + n.y + n.z, 1.0e-5);
    return n / total;
}

fn cliff_projection(world_pos: vec3<f32>, world_normal: vec3<f32>, sharpness: f32) -> CliffProjection {
    let w = triplanar_weights(world_normal, sharpness);
    let sides = max(w.x + w.z, 1.0e-5);
    var p: CliffProjection;
    p.flat = world_pos.xz;
    p.side = (world_pos.xy * w.z + world_pos.zy * w.x) / sides;
    p.side_weight = clamp(1.0 - w.y, 0.0, 1.0);
    return p;
}

fn cliff_coords(world_pos: vec3<f32>, world_normal: vec3<f32>) -> vec2<f32> {
    let p = cliff_projection(world_pos, world_normal, 4.0);
    return mix(p.flat, p.side, p.side_weight);
}
