const TRIPLANAR_TIGHT_FLOOR: f32 = 0.2;
const TRIPLANAR_TIGHT_SHARPNESS: f32 = 7.0;
const TRIPLANAR_BUMP_CENTER: f32 = 0.5;

struct TriplanarCoords {
    along_x: vec2<f32>,
    along_y: vec2<f32>,
    along_z: vec2<f32>,
}

struct TriplanarBump {
    along_x: vec2<f32>,
    along_y: vec2<f32>,
    along_z: vec2<f32>,
}

fn triplanar_weights_tight(world_normal: vec3<f32>) -> vec3<f32> {
    let shifted = abs(world_normal) - vec3<f32>(TRIPLANAR_TIGHT_FLOOR);
    let sharpened = max(shifted * TRIPLANAR_TIGHT_SHARPNESS, vec3<f32>(0.0));
    let total = max(sharpened.x + sharpened.y + sharpened.z, 1.0e-5);
    return sharpened / total;
}

fn triplanar_coords(world_pos: vec3<f32>, scale: f32) -> TriplanarCoords {
    var coords: TriplanarCoords;
    coords.along_x = world_pos.yz * scale;
    coords.along_y = world_pos.zx * scale;
    coords.along_z = world_pos.xy * scale;
    return coords;
}

fn triplanar_bump_sample(value: f32) -> f32 {
    return value * TRIPLANAR_BUMP_CENTER;
}

fn triplanar_bump_along_x(bump: vec2<f32>) -> vec3<f32> {
    return vec3<f32>(0.0, bump.x, bump.y);
}

fn triplanar_bump_along_y(bump: vec2<f32>) -> vec3<f32> {
    return vec3<f32>(bump.y, 0.0, bump.x);
}

fn triplanar_bump_along_z(bump: vec2<f32>) -> vec3<f32> {
    return vec3<f32>(bump.x, bump.y, 0.0);
}

fn triplanar_tangent_bump(bump: TriplanarBump, world_normal: vec3<f32>) -> vec3<f32> {
    let weights = triplanar_weights_tight(world_normal);
    let blended = triplanar_bump_along_x(bump.along_x) * weights.x +
        triplanar_bump_along_y(bump.along_y) * weights.y +
        triplanar_bump_along_z(bump.along_z) * weights.z;
    return normalize(world_normal + blended);
}
