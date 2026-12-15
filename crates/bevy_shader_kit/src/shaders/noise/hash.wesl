fn hash21_i(cell: vec2<i32>) -> f32 {
    var h = (bitcast<u32>(cell.x) * 0x9E3779B1u) ^ (bitcast<u32>(cell.y) * 0x85EBCA77u);
    h = (h ^ (h >> 16u)) * 0x7FEB352Du;
    h = (h ^ (h >> 15u)) * 0x846CA68Bu;
    h = h ^ (h >> 16u);
    return f32(h >> 8u) / 16777216.0;
}

fn hash21(p: vec2<f32>) -> f32 {
    return hash21_i(vec2<i32>(floor(p)));
}
