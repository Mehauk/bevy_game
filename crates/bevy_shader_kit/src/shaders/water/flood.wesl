import package::shaders::water::terrain::WorldField;

const FLOOD_FEATHER_DEPTH: f32 = 0.05;
const FLOOD_HIDE_DEPTH: f32 = 0.05;

@group(constants::MATERIAL_BIND_GROUP) @binding(117)
var<uniform> flood_field: WorldField;

@group(constants::MATERIAL_BIND_GROUP) @binding(116)
var flood_depth_map: texture_2d<f32>;

fn flood_texel(ix: i32, iy: i32) -> f32 {
    return textureLoad(flood_depth_map, vec2<i32>(ix, iy), 0).r;
}

fn flood_depth_at(world_xz: vec2<f32>) -> f32 {
    let size = vec2<f32>(textureDimensions(flood_depth_map));
    let last = vec2<i32>(i32(size.x) - 1, i32(size.y) - 1);
    let uv = (world_xz - flood_field.bounds_min) * flood_field.inv_size;
    let pos = clamp(uv * size - vec2<f32>(0.5), vec2<f32>(0.0), size - vec2<f32>(1.0));
    let x0 = i32(pos.x);
    let y0 = i32(pos.y);
    let x1 = min(x0 + 1, last.x);
    let y1 = min(y0 + 1, last.y);
    let fx = pos.x - f32(x0);
    let fy = pos.y - f32(y0);
    let near = mix(flood_texel(x0, y0), flood_texel(x1, y0), fx);
    let far = mix(flood_texel(x0, y1), flood_texel(x1, y1), fx);
    return mix(near, far, fy);
}

fn flood_fade(depth: f32) -> f32 {
    return smoothstep(0.0, FLOOD_FEATHER_DEPTH, depth);
}

fn flood_surface_y(ground: f32, depth: f32) -> f32 {
    return ground + depth - FLOOD_HIDE_DEPTH * (1.0 - flood_fade(depth));
}
