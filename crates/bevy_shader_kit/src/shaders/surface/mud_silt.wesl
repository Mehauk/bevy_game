import package::shaders::noise::hash::hash21;
import package::shaders::noise::value2d::value_noise_2d;
import package::shaders::surface::detail::{SurfaceDetail, rot2};

fn mud_height(p: vec2<f32>) -> f32 {
    let flow = value_noise_2d(rot2(p, 0.4) * 0.8) * 0.6 + value_noise_2d(p * 2.2) * 0.25;
    let cell = floor(p * 3.0);
    let feature = cell + vec2<f32>(hash21(cell), hash21(cell + vec2<f32>(5.0, 2.0)));
    let pit = (1.0 - smoothstep(0.0, 0.35, length(p * 3.0 - feature))) * step(0.78, hash21(cell + vec2<f32>(1.0, 7.0)));
    return flow * 0.5 - pit * 0.25;
}

fn mud_silt(p: vec2<f32>) -> SurfaceDetail {
    let delta = 0.08;
    let h = mud_height(p);
    let hx = mud_height(p + vec2<f32>(delta, 0.0));
    let hz = mud_height(p + vec2<f32>(0.0, delta));
    var d: SurfaceDetail;
    d.normal = vec2<f32>(hx - h, hz - h) / delta * 0.6;
    d.height = h;
    d.ao = 1.0 - 0.4 * (1.0 - smoothstep(0.0, 0.3, h));
    d.tone = value_noise_2d(p * 1.7);
    return d;
}
