import package::shaders::noise::hash::hash21;
import package::shaders::noise::value2d::value_noise_2d;
import package::shaders::noise::cellular2d::cellular_2d;
import package::shaders::surface::detail::{SurfaceDetail, rot2, grain_fade, slope_from_heights};

const COARSE_GRAIN: f32 = 26.0;

fn coarse_height(p: vec2<f32>) -> f32 {
    let warp = value_noise_2d(p * 0.4) - 0.5;
    let q = p + vec2<f32>(warp * 0.8, warp * 0.5);
    let clump = cellular_2d(q * 11.0);
    let grain = cellular_2d(rot2(p, 1.1) * COARSE_GRAIN);
    let dome = 1.0 - smoothstep(0.0, 0.75, clump.f1);
    let small = 1.0 - smoothstep(0.0, 0.8, grain.f1);
    let ripple = sin(dot(q, vec2<f32>(2.4, 0.8)) + warp * 4.0) * 0.5 + 0.5;
    return dome * 0.5 + small * 0.22 + ripple * 0.16;
}

fn sand_coarse(p: vec2<f32>) -> SurfaceDetail {
    let delta = 0.03;
    let h = coarse_height(p);
    let hx = coarse_height(p + vec2<f32>(delta, 0.0));
    let hz = coarse_height(p + vec2<f32>(0.0, delta));
    let fade = grain_fade(p, COARSE_GRAIN);
    let grain = cellular_2d(rot2(p, 1.1) * COARSE_GRAIN);
    var d: SurfaceDetail;
    d.normal = slope_from_heights(h, hx, hz, delta, fade);
    d.height = h;
    d.ao = 1.0 - 0.55 * smoothstep(0.35, 0.95, grain.f1);
    d.tone = mix(grain.cell_hash, pow(hash21(floor(p * 40.0)), 5.0), 0.25);
    return d;
}
