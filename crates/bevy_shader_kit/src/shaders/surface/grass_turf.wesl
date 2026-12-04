import package::shaders::noise::value2d::value_noise_2d;
import package::shaders::noise::cellular2d::cellular_2d;
import package::shaders::surface::detail::{SurfaceDetail, rot2, grain_fade, slope_from_heights};

const TURF_CLUMP: f32 = 3.2;
const TURF_BLADE: f32 = 22.0;

fn turf_height(p: vec2<f32>) -> f32 {
    let clump = cellular_2d(p * TURF_CLUMP);
    let tuft = 1.0 - smoothstep(0.0, 0.6, clump.f1);
    let blades = value_noise_2d(rot2(p, 0.9) * TURF_BLADE);
    let mat = value_noise_2d(p * 0.7);
    return tuft * 0.5 + blades * 0.22 + mat * 0.12;
}

fn grass_turf(p: vec2<f32>) -> SurfaceDetail {
    let delta = max(0.05, fwidth(p.x) + fwidth(p.y));
    let h = turf_height(p);
    let hx = turf_height(p + vec2<f32>(delta, 0.0));
    let hz = turf_height(p + vec2<f32>(0.0, delta));
    let fade = grain_fade(p, TURF_BLADE);
    let clump = cellular_2d(p * TURF_CLUMP);
    var d: SurfaceDetail;
    d.normal = slope_from_heights(h, hx, hz, delta, fade);
    d.height = h;
    d.ao = 1.0 - 0.3 * (1.0 - smoothstep(0.1, 0.6, h));
    d.tone = mix(value_noise_2d(p * 0.9), clump.cell_hash, 0.4);
    return d;
}
