import package::shaders::noise::hash::hash21;
import package::shaders::noise::cellular2d::cellular_2d;
import package::shaders::surface::detail::{SurfaceDetail, grain_fade, slope_from_heights};

const GRITTY_FACET: f32 = 22.0;

fn gritty_height(p: vec2<f32>) -> f32 {
    let c = cellular_2d(p * GRITTY_FACET);
    let tilt = vec2<f32>(hash21(c.cell), hash21(c.cell + vec2<f32>(7.3, 2.1))) - 0.5;
    let local = p * GRITTY_FACET - c.cell;
    let facet = dot(local, tilt) * 0.12;
    let edge = c.f2 - c.f1;
    let crease = 1.0 - smoothstep(0.0, 0.16, edge);
    let dome = 1.0 - smoothstep(0.0, 0.55, c.f1);
    return 0.5 + facet + dome * 0.22 - crease * 0.34;
}

fn sand_gritty(p: vec2<f32>) -> SurfaceDetail {
    let delta = 0.02;
    let h = gritty_height(p);
    let hx = gritty_height(p + vec2<f32>(delta, 0.0));
    let hz = gritty_height(p + vec2<f32>(0.0, delta));
    let fade = grain_fade(p, GRITTY_FACET);
    let c = cellular_2d(p * GRITTY_FACET);
    let edge = c.f2 - c.f1;
    var d: SurfaceDetail;
    d.normal = slope_from_heights(h, hx, hz, delta, fade);
    d.height = h;
    d.ao = 0.3 + 0.7 * smoothstep(0.0, 0.3, edge);
    d.tone = mix(c.cell_hash, hash21(c.cell + vec2<f32>(3.7, 9.1)), 0.5);
    return d;
}
