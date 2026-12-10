import package::shaders::math::field2d::WorldField;

struct ClipmapLevelParams {
    scale_factor: vec4<f32>,
    viewer_pos: vec2<f32>,
    alpha_offset: vec2<f32>,
    one_over_width: vec2<f32>,
    spacing: f32,
    texture_size: f32,
    normal_size: f32,
    morph_off: f32,
    skirt_drop: f32,
}

struct ClipmapUpdateParams {
    grid_origin: vec2<i32>,
    coarse_origin: vec2<i32>,
    rect: vec4<i32>,
    level: u32,
    direct: u32,
    texture_size: u32,
    normal_size: u32,
    spacing: f32,
    residual_gain: f32,
    pad: vec2<f32>,
    height_field: WorldField,
    control_field: WorldField,
}

struct ClipmapNormalParams {
    grid_origin: vec2<i32>,
    coarse_origin: vec2<i32>,
    rect: vec4<i32>,
    spacing: f32,
    coarse_spacing: f32,
    normal_size: f32,
    pad: f32,
}

fn clipmap_mod(value: i32, size: i32) -> i32 {
    return ((value % size) + size) % size;
}

fn clipmap_wrap(index: vec2<i32>, origin: vec2<i32>, size: i32) -> vec2<i32> {
    return vec2<i32>(
        clipmap_mod(index.x - origin.x, size),
        clipmap_mod(index.y - origin.y, size),
    );
}

fn clipmap_morph_alpha(params: ClipmapLevelParams, world_xz: vec2<f32>) -> f32 {
    let dx = abs(world_xz.x - params.viewer_pos.x) - params.alpha_offset.x;
    let dz = abs(world_xz.y - params.viewer_pos.y) - params.alpha_offset.y;
    let ax = clamp(dx * params.one_over_width.x, 0.0, 1.0);
    let az = clamp(dz * params.one_over_width.y, 0.0, 1.0);
    return max(ax, az) * (1.0 - params.morph_off);
}
