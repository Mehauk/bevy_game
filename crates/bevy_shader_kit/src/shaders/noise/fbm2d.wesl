import package::shaders::noise::value2d::value_noise_2d;

const FBM_MAX_OCTAVES: i32 = 6;

fn scrolling_fbm_2d(p: vec2<f32>, time: f32) -> f32 {
    let t = time * 0.12;
    let a = value_noise_2d(p + vec2<f32>(t, t * 0.7));
    let b = value_noise_2d(p * 2.3 - vec2<f32>(t * 0.8, t));
    let c = value_noise_2d(p * 0.5 + vec2<f32>(-t * 0.5, t * 0.4));
    let n = a * 0.55 + b * 0.2 + c * 0.25;
    return clamp((n - 0.4) * 2.8, 0.0, 1.0);
}

fn fbm_2d(p: vec2<f32>, octaves: i32) -> f32 {
    var sum: f32 = 0.0;
    var norm: f32 = 0.0;
    var amp: f32 = 0.5;
    var freq: f32 = 1.0;
    for (var i: i32 = 0; i < FBM_MAX_OCTAVES; i = i + 1) {
        if (i >= octaves) {
            break;
        }
        sum = sum + value_noise_2d(p * freq + vec2<f32>(f32(i) * 3.1, f32(i) * -1.7)) * amp;
        norm = norm + amp;
        amp = amp * 0.5;
        freq = freq * 2.0;
    }
    return sum / max(norm, 1.0e-5);
}

fn warped_fbm_2d(p: vec2<f32>, warp_scale: f32, warp_strength: f32) -> f32 {
    let q = vec2<f32>(
        fbm_2d(p * warp_scale, 3),
        fbm_2d(p * warp_scale + vec2<f32>(5.2, 1.3), 3),
    );
    return fbm_2d(p + (q - vec2<f32>(0.5)) * warp_strength, 4);
}

fn ridged_fbm_2d(p: vec2<f32>, octaves: i32) -> f32 {
    var sum: f32 = 0.0;
    var norm: f32 = 0.0;
    var amp: f32 = 0.5;
    var freq: f32 = 1.0;
    for (var i: i32 = 0; i < FBM_MAX_OCTAVES; i = i + 1) {
        if (i >= octaves) {
            break;
        }
        let ridge = 1.0 - abs(value_noise_2d(p * freq + vec2<f32>(f32(i) * 2.3, f32(i) * 5.9)) * 2.0 - 1.0);
        sum = sum + ridge * ridge * amp;
        norm = norm + amp;
        amp = amp * 0.5;
        freq = freq * 2.13;
    }
    return sum / max(norm, 1.0e-5);
}
