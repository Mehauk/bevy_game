import world_geology::shaders::surface::detail::{SurfaceDetail, detail_mix};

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

fn triplanar_bump_mix(procedural: TriplanarBump, baked: TriplanarBump, weight: f32) -> TriplanarBump {
    return TriplanarBump(
        mix(procedural.along_x, baked.along_x, weight),
        mix(procedural.along_y, baked.along_y, weight),
        mix(procedural.along_z, baked.along_z, weight),
    );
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
