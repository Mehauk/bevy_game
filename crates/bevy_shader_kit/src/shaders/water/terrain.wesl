struct WorldField {
    bounds_min: vec2<f32>,
    inv_size: vec2<f32>,
}

@group(constants::MATERIAL_BIND_GROUP) @binding(114)
var<uniform> terrain_field: WorldField;

@group(constants::MATERIAL_BIND_GROUP) @binding(115)
var terrain_height_map: texture_2d<f32>;

fn terrain_height_at(world_xz: vec2<f32>) -> f32 {
    let size = vec2<f32>(textureDimensions(terrain_height_map));
    let uv = (world_xz - terrain_field.bounds_min) * terrain_field.inv_size;
    let texel = clamp(uv * size, vec2<f32>(0.0), size - vec2<f32>(1.0));
    return textureLoad(terrain_height_map, vec2<i32>(texel), 0).r;
}
