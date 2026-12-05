import package::shaders::noise::hash::hash21;

fn cellular_feature(cell: vec2<f32>) -> vec2<f32> {
    return cell + vec2<f32>(hash21(cell), hash21(cell + vec2<f32>(37.2, 11.7)));
}

struct Cellular {
    f1: f32,
    f2: f32,
    cell: vec2<f32>,
    point: vec2<f32>,
    cell_hash: f32,
}

fn cellular_2d(p: vec2<f32>) -> Cellular {
    let grid = floor(p);
    var f1 = 1.0e9;
    var f2 = 1.0e9;
    var nearest = vec2<f32>(0.0);
    var closest = vec2<f32>(0.0);
    for (var j: i32 = -1; j <= 1; j = j + 1) {
        for (var i: i32 = -1; i <= 1; i = i + 1) {
            let cell = grid + vec2<f32>(f32(i), f32(j));
            let feature = cellular_feature(cell);
            let d = length(feature - p);
            if (d < f1) {
                f2 = f1;
                f1 = d;
                nearest = cell;
                closest = feature;
            } else if (d < f2) {
                f2 = d;
            }
        }
    }
    var out: Cellular;
    out.f1 = f1;
    out.f2 = f2;
    out.cell = nearest;
    out.point = closest;
    out.cell_hash = hash21(nearest);
    return out;
}

struct CellularAniso {
    f1: f32,
    f2: f32,
    cell: vec2<f32>,
    cell_hash: f32,
    local: vec2<f32>,
    aspect: f32,
    angle: f32,
}

fn cellular_aniso_2d(p: vec2<f32>, stretch: f32, angle: f32) -> CellularAniso {
    let grid = floor(p);
    var f1 = 1.0e9;
    var f2 = 1.0e9;
    var nearest = vec2<f32>(0.0);
    var best_local = vec2<f32>(0.0);
    var best_aspect = 1.0;
    var best_angle = 0.0;
    for (var j: i32 = -1; j <= 1; j = j + 1) {
        for (var i: i32 = -1; i <= 1; i = i + 1) {
            let cell = grid + vec2<f32>(f32(i), f32(j));
            let feature = cellular_feature(cell);
            let offset = p - feature;
            let tilt = angle + (hash21(cell + vec2<f32>(9.1, 4.3)) * 2.0 - 1.0) * 3.14159;
            let aspect = max(mix(stretch, 1.0, hash21(cell + vec2<f32>(1.7, 6.1))), 1.0);
            let c = cos(tilt);
            let s = sin(tilt);
            let along = (offset.x * c + offset.y * s) / aspect;
            let across = -offset.x * s + offset.y * c;
            let d = length(vec2<f32>(along, across));
            if (d < f1) {
                f2 = f1;
                f1 = d;
                nearest = cell;
                best_local = vec2<f32>(along, across);
                best_aspect = aspect;
                best_angle = tilt;
            } else if (d < f2) {
                f2 = d;
            }
        }
    }
    var out: CellularAniso;
    out.f1 = f1;
    out.f2 = f2;
    out.cell = nearest;
    out.cell_hash = hash21(nearest);
    out.local = best_local;
    out.aspect = best_aspect;
    out.angle = best_angle;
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
