import package::shaders::noise::hash::hash21;

fn cellular_feature(cell: vec2<f32>) -> vec2<f32> {
    return cell + vec2<f32>(hash21(cell), hash21(cell + vec2<f32>(37.2, 11.7)));
}

fn cellular_seams_2d(p: vec2<f32>, width: f32) -> f32 {
    let cell = floor(p);
    var nearest = 1.0e9;
    var second = 1.0e9;
    for (var j: i32 = -1; j <= 1; j = j + 1) {
        for (var i: i32 = -1; i <= 1; i = i + 1) {
            let feature = cellular_feature(cell + vec2<f32>(f32(i), f32(j)));
            let d = length(feature - p);
            if (d < nearest) {
                second = nearest;
                nearest = d;
            } else if (d < second) {
                second = d;
            }
        }
    }
    return 1.0 - smoothstep(0.0, max(width, 1.0e-3), second - nearest);
}
