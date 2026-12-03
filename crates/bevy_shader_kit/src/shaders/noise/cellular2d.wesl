import package::shaders::noise::hash::hash21;

fn cellular_feature(cell: vec2<f32>) -> vec2<f32> {
    return cell + vec2<f32>(hash21(cell), hash21(cell + vec2<f32>(37.2, 11.7)));
}

struct Cellular {
    f1: f32,
    f2: f32,
    cell: vec2<f32>,
    cell_hash: f32,
}

fn cellular_2d(p: vec2<f32>) -> Cellular {
    let grid = floor(p);
    var f1 = 1.0e9;
    var f2 = 1.0e9;
    var nearest = vec2<f32>(0.0);
    for (var j: i32 = -1; j <= 1; j = j + 1) {
        for (var i: i32 = -1; i <= 1; i = i + 1) {
            let cell = grid + vec2<f32>(f32(i), f32(j));
            let feature = cellular_feature(cell);
            let d = length(feature - p);
            if (d < f1) {
                f2 = f1;
                f1 = d;
                nearest = cell;
            } else if (d < f2) {
                f2 = d;
            }
        }
    }
    var out: Cellular;
    out.f1 = f1;
    out.f2 = f2;
    out.cell = nearest;
    out.cell_hash = hash21(nearest);
    return out;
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
