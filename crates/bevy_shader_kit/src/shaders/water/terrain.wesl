struct WorldField {
    bounds_min: vec2<f32>,
    inv_size: vec2<f32>,
}

@group(constants::MATERIAL_BIND_GROUP) @binding(114)
var<uniform> terrain_field: WorldField;

@group(constants::MATERIAL_BIND_GROUP) @binding(115)
var terrain_height_map: texture_2d<f32>;

fn terrain_texel(ix: i32, iy: i32) -> f32 {
    return textureLoad(terrain_height_map, vec2<i32>(ix, iy), 0).r;
}

fn terrain_height_at(world_xz: vec2<f32>) -> f32 {
    let size = vec2<f32>(textureDimensions(terrain_height_map));
    let last = vec2<i32>(i32(size.x) - 1, i32(size.y) - 1);
    let uv = (world_xz - terrain_field.bounds_min) * terrain_field.inv_size;
    let pos = clamp(uv * size - vec2<f32>(0.5), vec2<f32>(0.0), size - vec2<f32>(1.0));
    let x0 = i32(pos.x);
    let y0 = i32(pos.y);
    let x1 = min(x0 + 1, last.x);
    let y1 = min(y0 + 1, last.y);
    let fx = pos.x - f32(x0);
    let fy = pos.y - f32(y0);
    let near = mix(terrain_texel(x0, y0), terrain_texel(x1, y0), fx);
    let far = mix(terrain_texel(x0, y1), terrain_texel(x1, y1), fx);
    return mix(near, far, fy);
}
