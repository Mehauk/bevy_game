struct WorldField {
    bounds_min: vec2<f32>,
    inv_size: vec2<f32>,
}

@group(constants::MATERIAL_BIND_GROUP) @binding(114)
var<uniform> terrain_field: WorldField;

@group(constants::MATERIAL_BIND_GROUP) @binding(115)
var terrain_height_map: texture_2d<f32>;

fn terrain_texel(ix: i32, iy: i32) -> vec2<f32> {
    return textureLoad(terrain_height_map, vec2<i32>(ix, iy), 0).rg;
}

fn terrain_pos(world_xz: vec2<f32>) -> vec2<f32> {
    let size = vec2<f32>(textureDimensions(terrain_height_map));
    let uv = (world_xz - terrain_field.bounds_min) * terrain_field.inv_size;
    return clamp(uv * size - vec2<f32>(0.5), vec2<f32>(0.0), size - vec2<f32>(1.0));
}

fn terrain_height_at(world_xz: vec2<f32>) -> f32 {
    let size = vec2<f32>(textureDimensions(terrain_height_map));
    let last = vec2<i32>(i32(size.x) - 1, i32(size.y) - 1);
    let pos = terrain_pos(world_xz);
    let x0 = i32(pos.x);
    let y0 = i32(pos.y);
    let x1 = min(x0 + 1, last.x);
    let y1 = min(y0 + 1, last.y);
    let fx = pos.x - f32(x0);
    let fy = pos.y - f32(y0);
    let near = mix(terrain_texel(x0, y0).x, terrain_texel(x1, y0).x, fx);
    let far = mix(terrain_texel(x0, y1).x, terrain_texel(x1, y1).x, fx);
    return mix(near, far, fy);
}

fn terrain_spill_at(world_xz: vec2<f32>) -> f32 {
    let size = vec2<f32>(textureDimensions(terrain_height_map));
    let last = vec2<i32>(i32(size.x) - 1, i32(size.y) - 1);
    let pos = terrain_pos(world_xz);
    let x0 = i32(pos.x);
    let y0 = i32(pos.y);
    let x1 = min(x0 + 1, last.x);
    let y1 = min(y0 + 1, last.y);
    return min(
        min(terrain_texel(x0, y0).y, terrain_texel(x1, y0).y),
        min(terrain_texel(x0, y1).y, terrain_texel(x1, y1).y),
    );
}

fn terrain_gradient_at(world_xz: vec2<f32>) -> vec2<f32> {
    let size = vec2<f32>(textureDimensions(terrain_height_map));
    let step = vec2<f32>(1.0 / max(terrain_field.inv_size.x * size.x, 1.0), 1.0 / max(terrain_field.inv_size.y * size.y, 1.0));
    let dh = vec2<f32>(
        terrain_height_at(world_xz + vec2<f32>(step.x, 0.0)) - terrain_height_at(world_xz - vec2<f32>(step.x, 0.0)),
        terrain_height_at(world_xz + vec2<f32>(0.0, step.y)) - terrain_height_at(world_xz - vec2<f32>(0.0, step.y)),
    );
    return dh / (2.0 * step);
}
