struct WorldField {
    bounds_min: vec2<f32>,
    inv_size: vec2<f32>,
}

fn field2d_pos(tex: texture_2d<f32>, field: WorldField, world_xz: vec2<f32>) -> vec2<f32> {
    let size = vec2<f32>(textureDimensions(tex));
    let uv = (world_xz - field.bounds_min) * field.inv_size;
    return clamp(uv * size - vec2<f32>(0.5), vec2<f32>(0.0), size - vec2<f32>(1.0));
}

fn field2d_sample_r(tex: texture_2d<f32>, field: WorldField, world_xz: vec2<f32>) -> f32 {
    let size = vec2<f32>(textureDimensions(tex));
    let last = vec2<i32>(i32(size.x) - 1, i32(size.y) - 1);
    let pos = field2d_pos(tex, field, world_xz);
    let x0 = i32(pos.x);
    let y0 = i32(pos.y);
    let x1 = min(x0 + 1, last.x);
    let y1 = min(y0 + 1, last.y);
    let fx = pos.x - f32(x0);
    let fy = pos.y - f32(y0);
    let near = mix(
        textureLoad(tex, vec2<i32>(x0, y0), 0).r,
        textureLoad(tex, vec2<i32>(x1, y0), 0).r,
        fx,
    );
    let far = mix(
        textureLoad(tex, vec2<i32>(x0, y1), 0).r,
        textureLoad(tex, vec2<i32>(x1, y1), 0).r,
        fx,
    );
    return mix(near, far, fy);
}

fn field2d_sample_rgba(tex: texture_2d<f32>, field: WorldField, world_xz: vec2<f32>) -> vec4<f32> {
    let size = vec2<f32>(textureDimensions(tex));
    let last = vec2<i32>(i32(size.x) - 1, i32(size.y) - 1);
    let pos = field2d_pos(tex, field, world_xz);
    let x0 = i32(pos.x);
    let y0 = i32(pos.y);
    let x1 = min(x0 + 1, last.x);
    let y1 = min(y0 + 1, last.y);
    let fx = pos.x - f32(x0);
    let fy = pos.y - f32(y0);
    let near = mix(
        textureLoad(tex, vec2<i32>(x0, y0), 0),
        textureLoad(tex, vec2<i32>(x1, y0), 0),
        fx,
    );
    let far = mix(
        textureLoad(tex, vec2<i32>(x0, y1), 0),
        textureLoad(tex, vec2<i32>(x1, y1), 0),
        fx,
    );
    return mix(near, far, fy);
}

fn field2d_sample_rg(tex: texture_2d<f32>, field: WorldField, world_xz: vec2<f32>) -> vec2<f32> {
    return field2d_sample_rgba(tex, field, world_xz).rg;
}

fn field2d_load_rgba(tex: texture_2d<f32>, field: WorldField, world_xz: vec2<f32>) -> vec4<f32> {
    let size = vec2<f32>(textureDimensions(tex));
    let last = vec2<i32>(i32(size.x) - 1, i32(size.y) - 1);
    let uv = (world_xz - field.bounds_min) * field.inv_size;
    let cell = clamp(vec2<i32>(floor(uv * size)), vec2<i32>(0, 0), last);
    return textureLoad(tex, cell, 0);
}

fn field2d_min_g(tex: texture_2d<f32>, field: WorldField, world_xz: vec2<f32>) -> f32 {
    let size = vec2<f32>(textureDimensions(tex));
    let last = vec2<i32>(i32(size.x) - 1, i32(size.y) - 1);
    let pos = field2d_pos(tex, field, world_xz);
    let x0 = i32(pos.x);
    let y0 = i32(pos.y);
    let x1 = min(x0 + 1, last.x);
    let y1 = min(y0 + 1, last.y);
    return min(
        min(
            textureLoad(tex, vec2<i32>(x0, y0), 0).g,
            textureLoad(tex, vec2<i32>(x1, y0), 0).g,
        ),
        min(
            textureLoad(tex, vec2<i32>(x0, y1), 0).g,
            textureLoad(tex, vec2<i32>(x1, y1), 0).g,
        ),
    );
}
